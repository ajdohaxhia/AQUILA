// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! One indexed grid for painting and editing. Round each absolute line once, never a repeated delta.
use crate::app::State;
use crate::piano_tools::NCmd;
use crate::playlist::{Cmd, EditTarget, Mark, PItem, Snap};
use crate::snap::EditorSnap;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app::App, piano_snap, playlist as pl, snap};
    use winit::keyboard::{Key, NamedKey};

    #[test]
    fn named_grid_and_swing_presets_share_the_menu_and_preserve_project_timing() {
        crate::prefs::set_text(PRESETS_SETTING, "[]");
        let mut app = App::new(None);
        *app.state.project = crate::app::test_project();
        let preset = |action| Cmd::Grid(Control::Preset(action));
        let save = |app: &mut App, value, name: &str| {
            pl::run(app, preset(PresetAction::Save(value)));
            app.key(&Key::Character(name.into()), false, false);
            app.key(&Key::Named(NamedKey::Enter), false, false);
        };
        Control::Main.commit(&mut app.state, "1/80");
        save(&mut app, PresetValue::Division(1, 80), "Five per step");
        Control::Swing.commit(&mut app.state, "-30");
        save(&mut app, PresetValue::Swing(-30), "Early swing");
        app.state.project.swing = Some(64);
        save(&mut app, PresetValue::ChannelSwing(64), "Half swing");
        let mut reopened = App::new(None);
        *reopened.state.project = app.state.project.clone();
        let original = reopened.state.project.clone();
        for popup in [snap::menu(&reopened.state, 0., 0.), pl::snap_menu(&reopened.state, 0., 0.),
            piano_snap::snap_menu(&reopened.state, 0., 0.)] {
            let find = |label| popup.items.iter().position(|item| item.label == label).unwrap();
            let index = find("Five per step (1/80)");
            assert_eq!(find("1/6 step") + 1, index);
            assert_eq!(find("1/4 step"), index + 1);
        }
        Control::Swing.commit(&mut reopened.state, "0");
        let menu = pl::snap_menu(&reopened.state, 0., 0.);
        let entry = menu.items.iter().find(|item| item.label.starts_with("Five per step")).unwrap();
        pl::run(&mut reopened, entry.cmd.clone());
        assert_eq!(reopened.state.playlist.snap, EditorSnap::Grid(Snap::Custom(1, 80)));
        let swings = menu.items.iter().find(|item| item.label == "Swing presets").unwrap();
        pl::run(&mut reopened, swings.children[0].cmd.clone());
        assert_eq!(reopened.state.global_snap.swing, -30);
        assert_eq!(reopened.state.project, original);

        reopened.state.project.swing = Some(16);
        let rack = crate::rack::knob_menu(&reopened.state, crate::knobs::KnobId::Swing, None, 0., 0.);
        let rack_swing = rack.items.iter().find(|item| item.label == "Swing presets").unwrap();
        assert_eq!(rack_swing.children[0].label, "Half swing (50%)");
        pl::run(&mut reopened, rack_swing.children[0].cmd.clone());
        assert_eq!(reopened.state.project.swing, Some(64));

        pl::run(&mut reopened, preset(PresetAction::Remove(PresetValue::Division(1, 80))));
        assert!(presets().iter().all(|p| p.value != PresetValue::Division(1, 80)));
        assert_eq!(reopened.state.playlist.snap, EditorSnap::Grid(Snap::Custom(1, 80)));
        crate::prefs::set_text(PRESETS_SETTING, "[]");
    }

    #[test]
    fn swung_lines_match_both_editors() {
        use crate::app::Win;
        let mut app = App::new(None);
        *app.state.project = crate::app::test_project();
        app.state.startup_layout_pending = false;
        app.state.show_browser = false;
        app.state.playlist_bar_w = 384.;
        app.state.piano.px_per_beat = 96.;
        app.state.playlist.snap = EditorSnap::Main;
        app.state.piano.snap = EditorSnap::Main;
        app.state.global_snap.set(Snap::Step);
        pl::arr_mut(&mut app.state);
        let mut canvas = os_ui::Canvas::new(1500, 900, 1.).unwrap();
        for win in [Win::Playlist, Win::PianoRoll] {
            app.state.z = vec![win];
            app.state.wins[win.slot().unwrap()].maxed = true;
            for (swing, tick) in [(0, 24), (50, 30), (-50, 18)] {
                app.state.global_snap.swing = swing;
                app.invalidate();
                app.paint(&mut canvas, None);
                let (x, y) = if win == Win::Playlist {
                    let g = pl::PGeom::new(&app.state, app.pl_grid().unwrap());
                    (g.x_of(tick as f32), g.grid.y + 14.)
                } else {
                    let g = app.piano_geom().unwrap();
                    (g.x_of(tick as f32), g.grid.y + g.row * 2.5)
                };
                let pixel = |d: i32| {
                    canvas
                        .pixmap
                        .pixel((x.floor() as i32 + d) as u32, y.floor() as u32)
                };
                assert!((-1..=1).any(|d| pixel(d) != pixel(3)), "{win:?} at {tick}");
                if swing != 0 {
                    assert_eq!(
                        pixel(24 - tick),
                        pixel(3),
                        "straight subdivision still visible"
                    );
                }
            }
        }
    }

    #[test]
    fn detailed_grid_fraction_swing_and_absolute() {
        let mut app = App::new(None);
        *app.state.project = crate::app::test_project();
        app.state.playlist_bar_w = 384.;
        app.state.playlist.snap = EditorSnap::Main;
        app.state.piano.snap = EditorSnap::Main;
        let before = app.state.project.clone();
        let popup = snap::menu(&app.state, 0., 0.);
        let custom = popup
            .items
            .iter()
            .find(|i| i.cmd == Cmd::Grid(Control::Main))
            .unwrap();
        pl::run(&mut app, custom.cmd.clone());
        app.key(&Key::Character("7".into()), false, false);
        app.key(&Key::Named(NamedKey::Enter), false, false);
        let s = &mut app.state;
        let rect = os_ui::Rect::new(0., 0., 1200., 500.);
        let g = pl::PGeom::new(s, rect);
        let p = crate::piano::Geom::new(s, rect);
        assert_eq!(pl::grid_snap(s), Snap::Custom(1, 28));
        let grid = piano_snap::detail(s).unwrap();
        assert_eq!(
            grid.lines(0, 97, 1.).collect::<Vec<_>>(),
            [0, 14, 27, 41, 55, 69, 82, 96]
        );
        for tick in grid.lines(100000, 120000, 1.) {
            assert_eq!(pl::snap_place(s, &g, tick as f32, false), tick);
            assert_eq!(piano_snap::place_note(s, &p, tick as f32, false), tick);
            assert_eq!(grid.snap(tick.into(), true), tick);
        }
        Control::Main.commit(s, "1/16");
        Control::Swing.commit(s, "50%");
        let g = pl::PGeom::new(s, rect);
        assert_eq!(pl::snap_round(s, &g, 27., false), 30);
        assert_eq!(piano_snap::place(s, &p, 27., false), 30);
        assert_eq!(pl::snap_delta(s, &g, 3, 26., false), 30);
        Control::Relative.run(s, (0., 0.));
        assert_eq!(pl::snap_delta(s, &g, 3, 26., false), 27);
        assert_eq!(piano_snap::delta(s, &p, 3, 26., false, &[]), 27);
        assert_eq!(pl::snap_delta(s, &g, 3, 26., true), 26);
        Control::Swing.commit(s, "96");
        Control::Main.commit(s, "2/0");
        assert_eq!(s.global_snap.swing, 50);
        assert_eq!(pl::grid_snap(s), Snap::Custom(1, 16));
        let file = snap::Saved {
            global: s.global_snap,
            piano: s.piano.snap,
            playlist: s.playlist.snap,
        };
        assert_eq!(snap::parse(&snap::text(&file)), file);
        assert_eq!(s.project, before);
        crate::workspace_visibility::toggle(VISIBILITY);
        assert!(
            !pl::snap_menu(s, 0., 0.)
                .items
                .iter()
                .any(|i| matches!(i.cmd, Cmd::Grid(_)))
        );
        assert_eq!(pl::snap_round(s, &g, 27., false), 30);
    }
}

pub const VISIBILITY: &str = "visible_detailed-grid";
pub const PRESETS_VISIBILITY: &str = "visible_grid-and-swing-presets";
const PRESETS_SETTING: &str = "grid_and_swing_presets";

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PresetValue {
    Division(u16, u16),
    Swing(i8),
    ChannelSwing(u8),
}

impl PresetValue {
    fn label(self) -> String {
        match self {
            Self::Division(n, d) => format!("{n}/{d}"),
            Self::Swing(percent) => format!("{percent}%"),
            Self::ChannelSwing(value) => format!("{:.0}%", f32::from(value) * 100.0 / 128.0),
        }
    }

    fn valid(self) -> bool {
        match self {
            Self::Division(n, d) => n > 0 && n <= d && d <= 4096,
            Self::Swing(percent) => (-95..=95).contains(&percent),
            Self::ChannelSwing(value) => value <= 128,
        }
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct Preset {
    name: String,
    value: PresetValue,
}

fn presets() -> Vec<Preset> {
    let mut list: Vec<Preset> = crate::prefs::text(PRESETS_SETTING)
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default();
    list.retain(|p| p.value.valid() && !p.name.trim().is_empty());
    list
}

fn store_presets(list: &[Preset]) {
    if let Ok(json) = serde_json::to_string(list) {
        crate::prefs::set_text(PRESETS_SETTING, &json);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresetScope { Main, Playlist, Piano }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresetAction {
    Save(PresetValue),
    Recall(PresetScope, PresetValue),
    Remove(PresetValue),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Main,
    Playlist,
    Piano,
    Swing,
    Relative,
    Preset(PresetAction),
}

pub fn parse(value: &str) -> Option<Snap> {
    let fraction = value.trim();
    let (n, d) = if let Some((a, b)) = fraction.split_once('/') {
        (a.trim().parse::<u16>().ok()?, b.trim().parse::<u16>().ok()?)
    } else {
        (1, fraction.parse::<u16>().ok()?.checked_mul(4)?)
    };
    (n > 0 && n <= d && d <= 4096).then_some(Snap::Custom(n, d))
}

pub fn label(sn: Snap) -> String {
    match sn {
        Snap::Custom(n, d) => format!("{n}/{d}"),
        _ => sn.label().into(),
    }
}

impl Control {
    fn snap(self, s: &State) -> Snap {
        let main = s.global_snap.now;
        match self {
            Self::Playlist => s.playlist.snap.grid(main),
            Self::Piano => s.piano.snap.grid(main),
            _ => Some(main),
        }
        .unwrap_or(Snap::None)
    }
    pub fn text(self, s: &State) -> String {
        if let Self::Preset(PresetAction::Save(value)) = self {
            return presets().into_iter().find(|p| p.value == value)
                .map_or_else(|| value.label(), |p| p.name);
        }
        if self == Self::Swing {
            return s.global_snap.swing.to_string();
        }
        match self.snap(s) {
            sn @ Snap::Custom(..) => label(sn),
            _ => "1/16".into(),
        }
    }
    pub fn append(self, s: &State, items: &mut Vec<PItem>) {
        if !crate::workspace_visibility::shown(VISIBILITY) {
            return;
        }
        let current = match self.snap(s) {
            sn @ Snap::Custom(..) => format!("Custom division: {}...", label(sn)),
            _ => "Custom division...".into(),
        };
        items.extend([
            PItem::sep(),
            PItem::new(current, Cmd::Grid(self)),
            PItem::new(
                format!("Grid swing: {}%...", s.global_snap.swing),
                Cmd::Grid(Self::Swing),
            ),
            PItem::new("Snap relative to grid", Cmd::Grid(Self::Relative))
                .mark(Mark::Check(!s.global_snap.absolute)),
        ]);
        if crate::workspace_visibility::shown(PRESETS_VISIBILITY) {
            self.append_presets(s, items);
        }
    }

    fn append_presets(self, s: &State, items: &mut Vec<PItem>) {
        let scope = match self {
            Self::Main => PresetScope::Main,
            Self::Playlist => PresetScope::Playlist,
            Self::Piano => PresetScope::Piano,
            _ => return,
        };
        let mut list = presets();
        let selected = self.snap(s);
        let mut divisions = Vec::new();
        let mut swings = Vec::new();
        let mut remove = Vec::new();
        // Compare at a fixed PPQ divisible by all stock subdivisions, independent of the current project.
        let step = |snap: Snap| snap.step(9600);
        list.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        for preset in list {
            if matches!(preset.value, PresetValue::ChannelSwing(_)) { continue; }
            let caption = if preset.name == preset.value.label() { preset.name }
                else { format!("{} ({})", preset.name, preset.value.label()) };
            let recall = Cmd::Grid(Self::Preset(PresetAction::Recall(scope, preset.value)));
            match preset.value {
                PresetValue::Division(n, d) => {
                    let snap = Snap::Custom(n, d);
                    divisions.push((snap, PItem::new(caption.clone(), recall).mark(Mark::Radio(selected == snap))));
                }
                PresetValue::Swing(percent) => swings.push((percent,
                    PItem::new(caption.clone(), recall).mark(Mark::Radio(s.global_snap.swing == percent)))),
                PresetValue::ChannelSwing(_) => unreachable!(),
            }
            remove.push(PItem::new(caption, Cmd::Grid(Self::Preset(PresetAction::Remove(preset.value)))));
        }
        divisions.sort_by(|a, b| step(a.0).total_cmp(&step(b.0)));
        let menu_division = |item: &PItem| match item.cmd {
            Cmd::GlobalSnap(value) | Cmd::Snap(EditorSnap::Grid(value))
            | Cmd::Piano(NCmd::Snap(EditorSnap::Grid(value))) => Some(value),
            Cmd::Grid(Self::Preset(PresetAction::Recall(_, PresetValue::Division(n, d)))) =>
                Some(Snap::Custom(n, d)),
            _ => None,
        };
        for (snap, item) in divisions {
            let after_stock = items.iter().rposition(|item| menu_division(item).is_some())
                .map_or(items.len(), |index| index + 1);
            let index = items.iter().position(|item| menu_division(item).is_some_and(|value|
                !matches!(value, Snap::None | Snap::Line | Snap::Cell) && step(value) > step(snap)))
                .unwrap_or(after_stock);
            items.insert(index, item);
        }
        if let Snap::Custom(n, d) = selected {
            items.push(PItem::new("Save grid preset...", Cmd::Grid(Self::Preset(PresetAction::Save(PresetValue::Division(n, d))))));
        }
        swings.sort_by_key(|(percent, _)| *percent);
        let mut swing_items: Vec<_> = swings.into_iter().map(|(_, item)| item).collect();
        swing_items.push(PItem::new("Save current swing...", Cmd::Grid(Self::Preset(PresetAction::Save(PresetValue::Swing(s.global_snap.swing))))));
        items.push(PItem::sub("Swing presets", swing_items));
        if !remove.is_empty() {
            items.push(PItem::sub("Remove grid or swing preset", remove));
        }
    }

    pub fn channel_swing_presets(s: &State, items: &mut Vec<PItem>) {
        if !crate::workspace_visibility::shown(PRESETS_VISIBILITY) { return; }
        let current = s.project.swing.unwrap_or(0).min(128);
        let mut settings: Vec<_> = presets().into_iter().filter_map(|preset| {
            let PresetValue::ChannelSwing(value) = preset.value else { return None };
            Some((value, preset))
        }).collect();
        settings.sort_by_key(|(value, _)| *value);
        let mut choose = Vec::new();
        let mut remove = Vec::new();
        for (value, preset) in settings {
            let caption = if preset.name == preset.value.label() { preset.name }
                else { format!("{} ({})", preset.name, preset.value.label()) };
            choose.push(PItem::new(caption.clone(), Self::preset_command(PresetAction::Recall(PresetScope::Main, preset.value)))
                .mark(Mark::Radio(value == current)));
            remove.push(PItem::new(caption, Self::preset_command(PresetAction::Remove(preset.value))));
        }
        choose.push(PItem::new("Save current swing...", Self::preset_command(PresetAction::Save(PresetValue::ChannelSwing(current)))));
        if !remove.is_empty() { choose.push(PItem::sub("Remove swing preset", remove)); }
        items.push(PItem::sub("Swing presets", choose));
    }

    fn preset_command(action: PresetAction) -> Cmd { Cmd::Grid(Self::Preset(action)) }

    pub fn run(self, s: &mut State, at: (f32, f32)) -> Option<String> {
        if let Self::Preset(action) = self {
            return match action {
                PresetAction::Save(_) => {
                    crate::playlist::start_edit(s, EditTarget::Grid(self), at);
                    Some("Enter a preset name".into())
                }
                PresetAction::Remove(value) => {
                    let mut list = presets();
                    list.retain(|p| p.value != value);
                    store_presets(&list);
                    Some("Preset removed".into())
                }
                PresetAction::Recall(scope, value) if value.valid() => {
                    if let PresetValue::ChannelSwing(raw) = value {
                        if raw != s.project.swing.unwrap_or(0) {
                            let knob = crate::knobs::KnobId::Swing;
                            crate::rack_controls::snapshot(s, knob, false);
                            s.set_knob(knob, f32::from(raw) / 128.0);
                        }
                        return None;
                    }
                    let control = match (scope, value) {
                        (_, PresetValue::Swing(_)) => Self::Swing,
                        (PresetScope::Main, _) => Self::Main,
                        (PresetScope::Playlist, _) => Self::Playlist,
                        (PresetScope::Piano, _) => Self::Piano,
                    };
                    control.commit(s, &value.label());
                    None
                }
                PresetAction::Recall(_, _) => None,
            };
        }
        if self == Self::Relative {
            s.global_snap.absolute = !s.global_snap.absolute;
            crate::snap::save(s);
            return Some(
                if s.global_snap.absolute {
                    "Move to the nearest grid line"
                } else {
                    "Keep the original grid offset"
                }
                .into(),
            );
        }
        crate::playlist::start_edit(s, EditTarget::Grid(self), at);
        Some(
            if self == Self::Swing {
                "Grid swing: −95 to 95%. Enter 0 for straight timing."
            } else {
                "Type a note fraction (1/16) or divisions per quarter note (7 for septuplets)."
            }
            .into(),
        )
    }
    pub fn commit(self, s: &mut State, value: &str) {
        if let Self::Preset(PresetAction::Save(setting)) = self {
            let name = value.trim();
            if name.is_empty() || name.chars().count() > 48 || !setting.valid() {
                s.message = Some("Enter a preset name of 1–48 characters".into());
                return;
            }
            let mut list = presets();
            list.retain(|p| p.value != setting);
            list.push(Preset { name: name.into(), value: setting });
            store_presets(&list);
            s.message = Some(format!("Saved {name}"));
            return;
        }
        if self == Self::Swing {
            let Some(v) = value
                .trim_end_matches('%')
                .trim()
                .parse::<i8>()
                .ok()
                .filter(|v| (-95..=95).contains(v))
            else {
                s.message = Some("Enter grid swing from -95 to 95%.".into());
                return;
            };
            s.global_snap.swing = v;
        } else {
            let Some(sn) = parse(value) else {
                s.message = Some(
                    "Enter a fraction up to 1 whole note, or divisions per quarter note.".into(),
                );
                return;
            };
            if sn.step(u32::from(s.project.ppq)) < 1. {
                s.message = Some("Increase project PPQ to use a grid finer than one tick.".into());
                return;
            }
            match self {
                Self::Playlist => s.playlist.snap = EditorSnap::Grid(sn),
                Self::Piano => s.piano.snap = EditorSnap::Grid(sn),
                _ => s.global_snap.set(sn),
            }
        }
        crate::snap::save(s);
    }
}

impl Snap {
    pub fn step(self, ppq: u32) -> f64 {
        match self {
            Self::Custom(n, d) => 4. * f64::from(ppq) * f64::from(n) / f64::from(d.max(1)),
            _ => f64::from(self.ticks(ppq, 0.)),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Grid {
    origin: u32,
    step: f64,
    shift: f64,
}

impl Grid {
    pub fn new(snap: Snap, swing: i8, origin: u32, ppq: u32, unit: u32) -> Option<Self> {
        if matches!(snap, Snap::None | Snap::Bar)
            || (swing == 0 && !matches!(snap, Snap::Custom(..)))
        {
            return None;
        }
        let step = if matches!(snap, Snap::Custom(..)) {
            snap.step(ppq)
        } else {
            f64::from(unit)
        }
        .max(1.);
        Some(Self {
            origin,
            step,
            shift: (f64::from(swing) * step / 200.).clamp(1. - step, step - 1.),
        })
    }
    fn line(self, i: u64) -> u32 {
        self.origin.saturating_add(
            (i as f64 * self.step + if i % 2 == 1 { self.shift } else { 0. }).round() as u32,
        )
    }
    fn index(self, t: f64) -> u64 {
        ((t - f64::from(self.origin)) / self.step).floor() as u64
    }
    pub fn snap(self, t: f64, down: bool) -> u32 {
        let i = self.index(t);
        let mut left = self.origin;
        for k in i.saturating_sub(1)..=i.saturating_add(2) {
            let right = self.line(k);
            if f64::from(right) > t {
                return if down || t - f64::from(left) < f64::from(right) - t {
                    left
                } else {
                    right
                };
            }
            left = right;
        }
        left
    }
    pub fn nudge(self, t: u32, left: bool, absolute: bool) -> i64 {
        let from = if absolute {
            t
        } else {
            self.snap(t.into(), false)
        };
        let line = if left {
            self.snap(f64::from(from.saturating_sub(1)), true)
        } else {
            self.next(from)
        };
        i64::from(line) - i64::from(from)
    }
    pub fn next(self, t: u32) -> u32 {
        let i = self.index(t.into());
        (i..=i + 2)
            .map(|k| self.line(k))
            .find(|&v| v > t)
            .unwrap_or(u32::MAX)
    }
    pub fn lines(self, start: u32, end: u32, ppt: f32) -> impl Iterator<Item = u32> {
        // Skip alternate lines at low zoom. Every displayed division is still a real snap target.
        let mut stride = 1u64;
        while (self.step * stride as f64) * f64::from(ppt) < 4. && stride < 1 << 30 {
            stride *= 2;
        }
        let first = self.index(start.into()).saturating_sub(1).div_ceil(stride) * stride;
        (first..=self.index(end.into()) + 2)
            .step_by(stride as usize)
            .map(move |i| self.line(i))
            .filter(move |&t| t >= start && t < end)
    }
}
