// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Linux desktop colors are a presentation layer over the user's saved appearance.
use os_theme::{Color, FlTheme, Palette};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scheme {
    Dark,
    Light,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Preference {
    scheme: Option<Scheme>,
    accent: Option<Color>,
}

impl Preference {
    fn accent(rgb: [f64; 3]) -> Option<Color> {
        rgb.iter().all(|v| (0.0..=1.0).contains(v)).then(|| {
            let [r, g, b] = rgb.map(|v| (v * 255.).round() as u8);
            Color { r, g, b, a: 255 }
        })
    }

    fn palette(self, manual: &Palette) -> Option<Palette> {
        if self == Self::default() {
            return None;
        }
        let accent = self.accent.unwrap_or(manual.accent);
        let mut palette = if let Some(scheme) = self.scheme {
            let mut theme = FlTheme::dark();
            if scheme == Scheme::Light {
                theme.surface.saturation = -256.;
                theme.surface.lightness = 157.;
                theme.text_color = Some(Color::rgb(0x252525));
            }
            theme.selected = Some(accent);
            let mut palette = os_theme::design::palette(manual.style.design, Some(&theme));
            palette.appearance = manual.appearance;
            palette.style = manual.style;
            palette.waves.clone_from(&manual.waves);
            palette.wallpaper.clone_from(&manual.wallpaper);
            palette.pl_lines = manual.pl_lines;
            palette.pr_lines = manual.pr_lines;
            palette
        } else {
            manual.clone()
        };

        // Include accent tokens used by themed controls in addition to the theme's key color.
        let previous = palette.accent;
        if previous != accent {
            for color in [
                &mut palette.accent_dim,
                &mut palette.playhead,
                &mut palette.velocity,
                &mut palette.velocity_dot,
            ] {
                *color = os_theme::fl::rekey(*color, previous, accent);
            }
            palette.accent = accent;
            if let Some(retint) = &mut palette.xf.retint {
                retint.accent = Some(accent);
            } else if let Some(design) = &mut palette.xf.design {
                design.accent = accent;
            } else {
                palette.xf.accent = Some((Palette::default().accent, accent));
            }
        }
        Some(palette)
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use ashpd::desktop::settings::{
        ACCENT_COLOR_SCHEME_KEY, APPEARANCE_NAMESPACE, COLOR_SCHEME_KEY, ColorScheme, Settings,
    };
    use futures_lite::{StreamExt, future};
    use std::{
        sync::{Arc, mpsc},
        time::Duration,
    };

    const KEY: &str = "follow_linux_desktop_appearance";
    pub(crate) const LABEL: &str = "Follow Linux desktop appearance";

    pub(crate) fn enabled() -> bool {
        crate::settings_file::flag(KEY, false)
    }
    pub(crate) fn toggle() {
        crate::settings_file::set_flag(KEY, !enabled());
    }

    #[derive(Default)]
    pub(crate) struct Runtime {
        watcher: Option<Watcher>,
        preference: Preference,
        cached: Option<(Palette, Arc<Palette>)>,
        regular: Option<(Palette, Arc<Palette>)>,
        published: bool,
    }

    impl Runtime {
        pub(crate) fn poll(&mut self) -> bool {
            let next = if enabled() && !cfg!(test) {
                self.watcher
                    .get_or_insert_with(Watcher::start)
                    .updates
                    .try_iter()
                    .last()
            } else {
                self.watcher = None;
                Some(Preference::default())
            };
            let Some(next) = next.filter(|&next| next != self.preference) else {
                return false;
            };
            self.preference = next;
            self.cached = None;
            self.regular = None;
            true
        }

        pub(crate) fn palette(&mut self, manual: &Palette) -> Option<Arc<Palette>> {
            if self.preference == Preference::default() {
                if std::mem::take(&mut self.published) {
                    os_theme::set_current(manual);
                }
                return None;
            }
            let palette = cached(&mut self.cached, self.preference, manual)?;
            if !self.published || os_theme::current().as_ref() != palette.as_ref() {
                os_theme::set_current(&palette);
                self.published = true;
            }
            Some(palette)
        }

        pub(crate) fn regular_palette(&mut self, manual: &Palette) -> Option<Arc<Palette>> {
            cached(&mut self.regular, self.preference, manual)
        }
    }

    fn cached(
        cache: &mut Option<(Palette, Arc<Palette>)>,
        preference: Preference,
        manual: &Palette,
    ) -> Option<Arc<Palette>> {
        if preference == Preference::default() {
            return None;
        }
        if cache.as_ref().is_none_or(|(base, _)| base != manual) {
            *cache = preference
                .palette(manual)
                .map(|p| (manual.clone(), Arc::new(p)));
        }
        cache.as_ref().map(|(_, palette)| palette.clone())
    }

    struct Watcher {
        updates: mpsc::Receiver<Preference>,
        _stop: async_channel::Sender<()>,
    }

    impl Watcher {
        fn start() -> Self {
            let (out, updates) = mpsc::channel();
            let (stop, canceled) = async_channel::bounded(1);
            let _ = std::thread::Builder::new()
                .name("desktop-appearance".into())
                .spawn(move || {
                    future::block_on(future::race(
                        async move {
                            let _ = canceled.recv().await;
                        },
                        async move {
                            let mut last = Preference::default();
                            loop {
                                let _ = watch(&out, &mut last).await;
                                publish(&out, &mut last, Preference::default());
                                async_io::Timer::after(Duration::from_secs(15)).await;
                            }
                        },
                    ));
                });
            Self {
                updates,
                _stop: stop,
            }
        }
    }

    async fn watch(out: &mpsc::Sender<Preference>, last: &mut Preference) -> ashpd::Result<()> {
        let settings = Settings::new().await?;
        // Subscribe first so a desktop setting change during the initial read is also observed.
        let stream = settings.receive_setting_changed().await?;
        let mut stream = std::pin::pin!(stream);
        publish(out, last, read(&settings).await);
        while let Some(change) = stream.next().await {
            if change.namespace() == APPEARANCE_NAMESPACE
                && matches!(change.key(), COLOR_SCHEME_KEY | ACCENT_COLOR_SCHEME_KEY)
            {
                publish(out, last, read(&settings).await);
            }
        }
        Ok(())
    }

    async fn read(settings: &Settings<'_>) -> Preference {
        let scheme = match settings.color_scheme().await.ok() {
            Some(ColorScheme::PreferDark) => Some(Scheme::Dark),
            Some(ColorScheme::PreferLight) => Some(Scheme::Light),
            _ => None,
        };
        let accent = settings
            .accent_color()
            .await
            .ok()
            .and_then(|color| Preference::accent([color.red(), color.green(), color.blue()]));
        Preference { scheme, accent }
    }

    fn publish(out: &mpsc::Sender<Preference>, last: &mut Preference, next: Preference) {
        if *last != next {
            *last = next;
            if out.send(next).is_ok() {
                os_clap::wake();
            }
        }
    }
}

#[cfg(target_os = "linux")]
pub(crate) use linux::{LABEL, Runtime, enabled, toggle};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_appearance_overlays_light_dark_and_accent_independent_of_theme() {
        let accent = Preference::accent([0.2, 0.4, 0.6]).unwrap();
        assert_eq!(accent, Color::rgb(0x336699));
        assert!(Preference::accent([f64::NAN, 1., 0.]).is_none());
        assert!(Preference::accent([0., 0., 1.1]).is_none());
        let manual = os_theme::ml_smooth::palette().clone();
        assert!(Preference::default().palette(&manual).is_none());
        let light = Preference {
            scheme: Some(Scheme::Light),
            accent: Some(accent),
        }
        .palette(&manual)
        .unwrap();
        let dark = Preference {
            scheme: Some(Scheme::Dark),
            accent: None,
        }
        .palette(&manual)
        .unwrap();
        assert!(light.toolbar.hsl().2 > 0.5 && light.text.hsl().2 < light.toolbar.hsl().2);
        assert!(dark.toolbar.hsl().2 < 0.5 && dark.text.hsl().2 > dark.toolbar.hsl().2);
        assert_eq!(light.accent, accent);
        assert_eq!(dark.accent, manual.accent);
        assert_eq!(light.style, manual.style);
        assert_eq!(light.appearance, manual.appearance);
        assert_eq!(light.wallpaper, manual.wallpaper);
        let accent_only = Preference {
            scheme: None,
            accent: Some(accent),
        }
        .palette(&manual)
        .unwrap();
        assert_eq!(accent_only.toolbar, manual.toolbar);
        assert_eq!(accent_only.accent, accent);
        assert_eq!(manual, *os_theme::ml_smooth::palette());
    }
}
