// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Picture fitting and source-frame stepping adapted from DAWvid by Jon Waterschoot
//! (1ba1c57c1f1fc4fef327060966580af424bbb6bd). See DAWvid-LICENSE.txt.
mod appearance;
use nih_plug::prelude::*;
use nih_plug_egui::{create_egui_editor, egui, resizable_window::paint_resize_corner, EguiState};
use serde::{Deserialize, Serialize};
use std::any::Any;
use std::sync::{Arc, LazyLock, Mutex, Weak};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

pub const NAME: &str = "ML Video Player";
pub const ID: &str = "de.michaellane.ml-video-player";
pub const VISIBILITY: &str = "visible_plugin-video-player";
pub const WIDTH: usize = 640;
pub const HEIGHT: usize = 360;

#[derive(Default, Clone)]
pub struct Picture {
    pub pixels: Option<Arc<[u32]>>,
    pub title: String,
    pub seconds: f64,
    pub end: f64,
    pub fps: f64,
    pub playing: bool,
    pub audio: Option<bool>,
    pub volume: Option<ClipVolume>,
    pub message: String,
}

#[derive(Clone, Copy)]
pub struct ClipVolume {
    pub clip: u64,
    pub db: i8,
    pub minimum: i8,
    pub maximum: i8,
}

pub enum Request {
    Import,
    Toggle,
    ToggleSound,
    SetVolume { clip: u64, db: i8 },
    Step(i8),
    Seek(f64),
}

#[derive(Default)]
struct Bridge {
    windows: Vec<Weak<EguiState>>,
    picture: Picture,
    requests: Vec<Request>,
}

// Only the app UI and plugin editor touch the bridge. The host mixes the source soundtrack.
static BRIDGE: LazyLock<Mutex<Bridge>> = LazyLock::new(Default::default);

pub fn monitoring() -> bool {
    let mut bridge = BRIDGE.lock().unwrap();
    bridge.windows.retain(|w| w.strong_count() != 0);
    let visible = bridge
        .windows
        .iter()
        .filter_map(Weak::upgrade)
        .any(|w| w.is_open());
    if !visible && bridge.picture.pixels.is_some() {
        bridge.picture = Picture::default();
    }
    visible
}

pub fn publish(picture: Picture) {
    BRIDGE.lock().unwrap().picture = picture;
}
pub fn take_requests() -> Vec<Request> {
    std::mem::take(&mut BRIDGE.lock().unwrap().requests)
}
fn request(cmd: Request) {
    let mut bridge = BRIDGE.lock().unwrap();
    if matches!(cmd, Request::Seek(_)) && matches!(bridge.requests.last(), Some(Request::Seek(_))) {
        bridge.requests.pop();
    }
    if bridge.requests.len() < 64 {
        bridge.requests.push(cmd);
    }
}

#[derive(Params)]
struct PlayerParams {
    #[persist = "window-size"]
    window: Arc<Mutex<WindowSize>>,
}

// Keep the size field used by earlier EguiState saves.
#[derive(Clone, Copy, Serialize, Deserialize)]
struct WindowSize {
    size: (u32, u32),
}

impl WindowSize {
    fn sane(self) -> (u32, u32) {
        (self.size.0.clamp(360, 2560), self.size.1.clamp(230, 1600))
    }
}
struct VideoPlayer {
    params: Arc<PlayerParams>,
}
impl Default for VideoPlayer {
    fn default() -> Self {
        let window = Arc::new(Mutex::new(WindowSize { size: (640, 440) }));
        Self {
            params: Arc::new(PlayerParams { window }),
        }
    }
}

#[derive(Default)]
struct Monitor {
    palette: Option<Arc<os_theme::Palette>>,
    source: Option<Arc<[u32]>>,
    texture: Option<egui::TextureHandle>,
    volume_drag: Option<ClipVolume>,
}

struct VideoEditor {
    window: Arc<Mutex<WindowSize>>,
    scale: AtomicU32,
}

impl Editor for VideoEditor {
    fn spawn(&self, parent: ParentWindowHandle, context: Arc<dyn GuiContext>) -> Box<dyn Any + Send> {
        let (width, height) = self.size();
        let window = EguiState::from_size(width, height);
        BRIDGE.lock().unwrap().windows.push(Arc::downgrade(&window));
        let size = self.window.clone();
        let gui = context.clone();
        // Every native child has its own renderer and texture handles.
        let editor = create_egui_editor(window, Monitor::default(), |_ctx, _| {
            #[cfg(windows)]
            os_theme::editor_preview::install(_ctx);
        }, move |ctx, _, monitor| {
            let picture = BRIDGE.lock().unwrap().picture.clone();
            let palette = os_theme::editor_palette();
            if monitor.palette.as_ref().is_none_or(|previous| !Arc::ptr_eq(previous, &palette)) {
                ctx.set_visuals(appearance::visuals(&palette));
                ctx.request_repaint();
                monitor.palette = Some(palette.clone());
            }
            egui::CentralPanel::default().show(ctx, |ui| {
                let clip = ui.clip_rect();
                let mut content = ui.new_child(egui::UiBuilder::new().max_rect(clip).layout(*ui.layout()));
                monitor.draw(&mut content, &picture, &palette);
                let corner = egui::Vec2::splat(ui.visuals().resize_corner_size);
                let response = ui.interact(egui::Rect::from_min_size(clip.max - corner, corner), ui.id().with("resize"), egui::Sense::drag());
                if let Some(pointer) = response.interact_pointer_pos().filter(|_| response.dragged()) {
                    let desired = pointer - clip.min + 0.5 * corner;
                    let proposed = WindowSize { size: (desired.x.round() as u32, desired.y.round() as u32) }.sane();
                    resize(&size, proposed, || gui.request_resize(), |(w,h)| {
                        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(w as f32, h as f32)));
                    });
                }
                paint_resize_corner(&content, &response);
            });
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }).expect("video player editor");
        let scale = self.scale.load(Relaxed);
        if scale != 0 { editor.set_scale_factor(f32::from_bits(scale)); }
        editor.spawn(parent, context)
    }

    fn size(&self) -> (u32, u32) { self.window.lock().unwrap().sane() }

    fn set_scale_factor(&self, factor: f32) -> bool {
        if !factor.is_finite() || factor <= 0.0 { return false; }
        self.scale.store(factor.to_bits(), Relaxed);
        true
    }

    fn param_value_changed(&self, _: &str, _: f32) {}
    fn param_modulation_changed(&self, _: &str, _: f32) {}
    fn param_values_changed(&self) {}
}

fn resize(size: &Mutex<WindowSize>, proposed: (u32, u32), request: impl FnOnce() -> bool, apply: impl FnOnce((u32, u32))) {
    let previous = {
        let mut size = size.lock().unwrap();
        if size.sane() == proposed { return; }
        std::mem::replace(&mut *size, WindowSize { size: proposed })
    };
    // The host queries Editor::size during request_resize. Publish the logical size first,
    // and let the viewport perform the conversion to native pixels exactly once.
    if request() { apply(proposed); }
    else { *size.lock().unwrap() = previous; }
}
impl Monitor {
    fn draw(&mut self, ui: &mut egui::Ui, picture: &Picture, palette: &os_theme::Palette) {
        if let Some(pixels) = &picture.pixels {
            if self
                .source
                .as_ref()
                .is_none_or(|last| !Arc::ptr_eq(last, pixels))
            {
                let bytes: Vec<u8> = pixels
                    .iter()
                    .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8])
                    .collect();
                let image = egui::ColorImage::from_rgb([WIDTH, HEIGHT], &bytes);
                if let Some(texture) = &mut self.texture {
                    texture.set(image, egui::TextureOptions::LINEAR);
                } else {
                    self.texture = Some(ui.ctx().load_texture(
                        "reference picture",
                        image,
                        egui::TextureOptions::LINEAR,
                    ));
                }
                self.source = Some(pixels.clone());
            }
        } else {
            self.source = None;
        }
        ui.horizontal(|ui| {
            appearance::brand(ui, palette);
            if appearance::button(ui, palette, "Open video…", false).clicked() {
                request(Request::Import);
            }
            if appearance::button(
                ui,
                palette,
                if picture.playing { "Pause" } else { "Play" },
                picture.playing,
            )
            .clicked()
            {
                request(Request::Toggle);
            }
            if appearance::button(ui, palette, "◀", false)
                .on_hover_text("Previous frame")
                .clicked()
            {
                request(Request::Step(-1));
            }
            if appearance::button(ui, palette, "▶", false)
                .on_hover_text("Next frame")
                .clicked()
            {
                request(Request::Step(1));
            }
            ui.label(format!("{:.3} s", picture.seconds));
        });
        if picture.audio.is_some() || self.volume_drag.is_some() {
            ui.horizontal(|ui| {
                if picture.audio.is_some_and(|audio| {
                    appearance::button(ui, palette, if audio { "Sound on" } else { "Sound off" }, audio).clicked()
                }) {
                    request(Request::ToggleSound);
                }
                if let Some(mut target) = self.volume_drag.or(picture.volume) {
                    let response = ui.push_id(("video-clip-level", target.clip), |ui| {
                        ui.add(egui::DragValue::new(&mut target.db)
                            .range(target.minimum..=target.maximum)
                            .speed(0.35)
                            .prefix("Level ")
                            .suffix(" dB"))
                    }).inner.on_hover_text("Soundtrack level for this clip. Drag or type a value.");
                    if response.drag_started() || response.dragged() {
                        self.volume_drag = Some(target);
                    }
                    if response.drag_stopped() || (response.changed() && self.volume_drag.is_none()) {
                        request(Request::SetVolume { clip: target.clip, db: target.db });
                        self.volume_drag = None;
                    }
                }
            });
        }
        ui.horizontal(|ui| {
            ui.label(if picture.title.is_empty() {
                "Playlist video"
            } else {
                &picture.title
            })
            .on_hover_text(include_str!("../DAWvid-LICENSE.txt"));
            if picture.fps > 0.0 {
                ui.label(format!("{:.3} fps", picture.fps));
            }
        });
        let mut position = picture.seconds;
        let end = picture.end.max(position);
        ui.spacing_mut().slider_width = ui.available_width().max(1.0);
        if ui
            .add_enabled(
                picture.end > 0.0,
                egui::Slider::new(&mut position, 0.0..=end).show_value(false),
            )
            .changed()
        {
            request(Request::Seek(position));
        }
        let (area, _) = ui.allocate_exact_size(ui.available_size(), egui::Sense::hover());
        appearance::bezel(ui, area.shrink(2.), palette);
        let area = area.shrink(4.);
        ui.painter().rect_filled(area, 0.0, egui::Color32::BLACK);
        if let (Some(_), Some(texture)) = (&self.source, &self.texture) {
            let size = egui::vec2(WIDTH as f32, HEIGHT as f32);
            let scale = (area.width() / size.x).min(area.height() / size.y);
            ui.painter().image(
                texture.id(),
                egui::Rect::from_center_size(area.center(), size * scale),
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        } else {
            ui.painter().text(
                area.center(),
                egui::Align2::CENTER_CENTER,
                &picture.message,
                egui::FontId::proportional(14.0),
                ui.visuals().text_color(),
            );
        }
    }
}

impl Plugin for VideoPlayer {
    const NAME: &'static str = NAME;
    const VENDOR: &'static str = "Michael Lane";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
        main_input_channels: NonZeroU32::new(2),
        main_output_channels: NonZeroU32::new(2),
        ..AudioIOLayout::const_default()
    }];
    type SysExMessage = ();
    type BackgroundTask = ();
    fn params(&self) -> Arc<dyn nih_plug::prelude::Params> {
        self.params.clone()
    }
    fn editor(&mut self, _: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        Some(Box::new(VideoEditor { window: self.params.window.clone(), scale: AtomicU32::new(0) }))
    }
    fn process(
        &mut self,
        _: &mut Buffer,
        _: &mut AuxiliaryBuffers,
        _: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        ProcessStatus::Normal
    }
}
impl ClapPlugin for VideoPlayer {
    const CLAP_ID: &'static str = ID;
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Playlist-synchronized video monitor");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::Utility,
        ClapFeature::Stereo,
    ];
}
os_plugkit::linked_clap_entry!(VideoPlayer);

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resize_reports_the_same_new_logical_size_to_host_and_child() {
        let size = Mutex::new(WindowSize { size: (640, 440) });
        resize(&size, (820, 560), || {
            assert_eq!(size.lock().unwrap().sane(), (820, 560));
            true
        }, |child| assert_eq!(child, (820, 560)));
        resize(&size, (600, 390), || false, |_| panic!("host refused resize"));
        assert_eq!(size.lock().unwrap().sane(), (820, 560));
    }
}
