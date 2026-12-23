// SPDX-License-Identifier: GPL-3.0-or-later
//! Transactional note properties, reached by double-clicking an existing note.

use std::time::Instant;

use crate::{
    app::{Action, App, Drag, State, Ui},
    dialog::{Body, DHit, Field, Modal, TextTarget, text},
    piano,
};
use os_model::Note;
use os_ui::{Color, Font, Rect};
use winit::keyboard::{Key, NamedKey};

pub(crate) const DIALS_VISIBILITY: &str = "visible_piano-note-property-dials";

const VELOCITY: usize = 0;
const PAN: usize = 1;
const RELEASE: usize = 2;
const PITCH: usize = 3;
const CUTOFF: usize = 4;
const RESONANCE: usize = 5;
const GROUP: usize = 6;
const DURATION: usize = 7;
const LABELS: [&str; 8] = [
    "Velocity", "Pan", "Release", "Fine pitch", "Cutoff", "Resonance", "Color group", "Duration",
];
const EXPRESSION_FIELDS: [usize; 3] = [VELOCITY, PAN, RELEASE];
const EXTRA_FIELDS: [usize; 3] = [CUTOFF, RESONANCE, GROUP];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Dial(Dial),
    More,
    Slide,
    Porta,
    Reset,
    Apply,
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dial {
    Duration,
    Pitch,
}

impl Dial {
    fn field(self) -> usize {
        match self {
            Self::Duration => DURATION,
            Self::Pitch => PITCH,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct DialDrag {
    dial: Dial,
    origin: f32,
    value: u32,
    step: u32,
}

pub struct Form {
    pattern: u16,
    channel: u16,
    original: Vec<(usize, Note)>,
    anchor_index: usize,
    anchor: Note,
    bpm: f64,
    seconds_per_tick: f64,
    default_length: u32,
    max_length: u32,
    fields: [Field; 8],
    focus: Option<usize>,
    more: bool,
    slide: bool,
    porta: bool,
    message: String,
}

impl Form {
    pub(crate) fn focus_field(&mut self, index: usize) -> Option<&mut Field> {
        let field = self.fields.get_mut(index)?;
        self.focus = Some(index);
        self.message.clear();
        Some(field)
    }

    fn baseline(&self) -> [u32; 8] {
        let n = self.anchor;
        [
            n.velocity.into(), n.pan.into(), n.release.into(), n.fine_pitch.into(),
            n.mod_x.into(), n.mod_y.into(), u32::from(n.group & 15) + 1, self.default_length,
        ]
    }

    fn format(&self, field: usize, value: u32) -> String {
        match field {
            DURATION => {
                let seconds = value as f64 * self.seconds_per_tick;
                // Use milliseconds when they can represent this note without losing its tick.
                let rounded = (seconds * 1000.0).round() / 1000.0;
                if (rounded / self.seconds_per_tick).round() == f64::from(value) {
                    format!("{seconds:.3}")
                } else {
                    format!("{seconds:.6}")
                }
            }
            PITCH => match os_engine::laws::fine_pitch_cents(value as u8) {
                0 => "0".into(),
                cents => format!("{cents:+}"),
            },
            _ => value.to_string(),
        }
    }

    fn parse(&self, field: usize) -> Option<u32> {
        let input = self.fields[field].text.trim();
        let baseline = self.baseline()[field];
        if input == self.format(field, baseline) {
            return Some(baseline);
        }
        match field {
            DURATION => {
                let seconds: f64 = input.replace(',', ".").parse().ok()?;
                let ticks = (seconds / self.seconds_per_tick).round();
                (seconds.is_finite() && seconds > 0.0 && ticks <= self.max_length as f64)
                    .then_some(ticks.max(1.0) as u32)
                    .filter(|&ticks| ticks <= self.max_length)
            }
            PITCH => {
                let cents: f64 = input.replace(',', ".").parse().ok()?;
                (-1200.0..=1200.0).contains(&cents)
                    .then_some(((cents / 10.0).round() as i32 + 120) as u32)
            }
            _ => {
                let value: u32 = input.parse().ok()?;
                let range = match field {
                    GROUP => 1..=16,
                    CUTOFF | RESONANCE => 0..=255,
                    _ => 0..=128,
                };
                range.contains(&value).then_some(value)
            }
        }
    }

    fn select_field(&mut self, field: usize) {
        if let Some(field) = self.focus_field(field) {
            field.select_all();
        }
    }

    fn reset(&mut self) {
        for (i, value) in self.baseline().into_iter().enumerate() {
            let formatted = self.format(i, value);
            self.fields[i].set(&formatted);
        }
        self.slide = self.anchor.slide();
        self.porta = self.anchor.porta();
        self.message.clear();
    }

    fn dial_value(&self, dial: Dial) -> u32 {
        self.parse(dial.field()).unwrap_or(self.baseline()[dial.field()])
    }

    fn dial_step(&self, dial: Dial, fine: bool) -> u32 {
        match dial {
            Dial::Duration if !fine => (0.01 / self.seconds_per_tick).round().max(1.0) as u32,
            _ => 1,
        }
    }

    fn dial_adjust(&mut self, dial: Dial, from: u32, delta: i64) {
        let (min, max) = match dial {
            Dial::Duration => (1, self.max_length),
            Dial::Pitch => (0, 240),
        };
        if delta == 0 || min > max {
            return;
        }
        let value = (i64::from(from) + delta).clamp(i64::from(min), i64::from(max)) as u32;
        let index = dial.field();
        let formatted = self.format(index, value);
        self.fields[index].set(&formatted);
        self.select_field(index);
    }
}

fn form(app: &mut App) -> Option<&mut Form> {
    match &mut app.state.dialogs.last_mut()?.body {
        Body::NoteProperties(f) => Some(f),
        _ => None,
    }
}

/// A newly drawn note does not count as the first click of a properties gesture.
pub fn double_click(app: &mut App, i: usize) -> bool {
    let s = &mut app.state;
    let Some(&note) = piano::notes(s).get(i) else { return false };
    if Some(note.channel) != piano::channel(s) {
        return false;
    }
    let now = Instant::now();
    let at = app.mouse;
    let double = s.piano.properties_click.take().is_some_and(|(pattern, index, old, then, xy)| {
        pattern == s.pattern && index == i && old == note && now.duration_since(then).as_millis() < 400
            && (xy.0 - at.0).abs() <= 4.0 && (xy.1 - at.1).abs() <= 4.0
    });
    if double {
        open(app, i);
    } else {
        s.piano.properties_click = Some((s.pattern, i, note, now, at));
    }
    double
}

pub fn open(app: &mut App, i: usize) {
    let s = &mut app.state;
    let Some(&anchor) = piano::notes(s).get(i) else { return };
    let selected = s.piano.selection(s.pattern, Some(anchor.channel));
    let ids = if selected.contains(&i) { selected } else { vec![i] };
    let original: Vec<_> = ids.into_iter().filter_map(|index| {
        let note = *piano::notes(s).get(index)?;
        (note.channel == anchor.channel).then_some((index, note))
    }).collect();
    let max_length = original.iter().map(|(_, note)| u32::MAX - note.position).min().unwrap_or(0);
    let bpm = s.tempo.max(1.0);
    let mut draft = Form {
        pattern: s.pattern,
        channel: anchor.channel,
        original,
        anchor_index: i,
        anchor,
        bpm,
        seconds_per_tick: 60.0 / (bpm * f64::from(s.project.ppq.max(1))),
        default_length: piano::shown_len(s, &anchor),
        max_length,
        fields: std::array::from_fn(|_| Field::default()),
        focus: None,
        more: false,
        slide: anchor.slide(),
        porta: anchor.porta(),
        message: String::new(),
    };
    draft.reset();
    s.piano.properties_click = None;
    s.dialogs.push(Modal::new(Body::NoteProperties(draft)));
    app.drag = None;
    app.hold = None;
    app.modal_changed();
}

pub fn command(app: &mut App, command: Command) {
    let fine = app.shift;
    let y = app.mouse.1;
    let Some(f) = form(app) else { return };
    match command {
        Command::Cancel => {
            app.state.dialogs.pop();
            app.drag = None;
            app.modal_changed();
            return;
        }
        Command::Apply => {
            apply(app);
            return;
        }
        Command::Dial(dial) => {
            f.select_field(dial.field());
            app.drag = Some(Drag::NotePropertyDial(DialDrag {
                dial, origin: y, value: f.dial_value(dial), step: f.dial_step(dial, fine),
            }));
        }
        Command::More => {
            f.more = !f.more;
            if !f.more && f.focus.is_some_and(|i| EXTRA_FIELDS.contains(&i)) {
                f.focus = None;
            }
        }
        Command::Slide => f.slide = !f.slide,
        Command::Porta => f.porta = !f.porta,
        Command::Reset => f.reset(),
    }
    app.invalidate();
}

fn apply(app: &mut App) {
    let Some(f) = form(app) else { return };
    let mut values = [0; 8];
    for (i, value) in values.iter_mut().enumerate() {
        let Some(parsed) = f.parse(i) else {
            f.more |= EXTRA_FIELDS.contains(&i);
            f.select_field(i);
            f.message = match i {
                DURATION => "Enter a positive duration that fits the timeline.".into(),
                PITCH => "Enter fine pitch from −1200 to +1200 cents.".into(),
                _ => format!("Check {}.", LABELS[i].to_lowercase()),
            };
            app.invalidate();
            return;
        };
        *value = parsed;
    }
    let Some(Modal { body: Body::NoteProperties(f), .. }) = app.state.dialogs.pop() else { return };
    app.drag = None;
    let s = &mut app.state;
    if s.pattern != f.pattern || piano::channel(s) != Some(f.channel)
        || !f.original.iter().all(|(i, n)| piano::notes(s).get(*i) == Some(n))
    {
        s.message = Some("Notes changed. Reopen Note properties.".into());
        app.modal_changed();
        return;
    }

    let base = f.baseline();
    let slide = f.slide != f.anchor.slide();
    let porta = f.porta != f.anchor.porta();
    if values != base || slide || porta {
        piano::snapshot_as(s, "Edit note properties");
        for (i, _) in f.original {
            let n = &mut piano::pattern_mut(s).notes[i];
            if values[VELOCITY] != base[VELOCITY] { n.velocity = values[VELOCITY] as u8; }
            if values[PAN] != base[PAN] { n.pan = values[PAN] as u8; }
            if values[RELEASE] != base[RELEASE] { n.release = values[RELEASE] as u8; }
            if values[PITCH] != base[PITCH] { n.fine_pitch = values[PITCH] as u8; }
            if values[CUTOFF] != base[CUTOFF] { n.mod_x = values[CUTOFF] as u8; }
            if values[RESONANCE] != base[RESONANCE] { n.mod_y = values[RESONANCE] as u8; }
            if values[GROUP] != base[GROUP] { n.group = (n.group & 0xf0) | ((values[GROUP] - 1) as u8); }
            if values[DURATION] != base[DURATION] { n.length = values[DURATION]; }
            if slide { n.set_slide(f.slide); }
            if porta { n.set_porta(f.porta); }
            if i == f.anchor_index {
                let updated = *n;
                s.piano.last_controls = Some(updated);
                if updated.length > 0 { s.piano.last_len = updated.length; }
            }
        }
        s.piano.dirty = true;
        piano::finish_edit(s);
    }
    app.modal_changed();
}

pub(crate) fn wheel(app: &mut App, dy: f32, fine: bool) -> bool {
    if dy == 0.0 || !matches!(app.state.dialogs.last().map(|m| &m.body), Some(Body::NoteProperties(_))) {
        return false;
    }
    if !crate::workspace_visibility::shown(DIALS_VISIBILITY) { return false; }
    let dial = match app.top_hit(app.mouse.0, app.mouse.1).map(|hit| &hit.action) {
        Some(Action::Dlg(DHit::NoteProperties(Command::Dial(dial)))) => *dial,
        Some(Action::Dlg(DHit::TextCaret(TextTarget::NoteProperty(DURATION), _))) => Dial::Duration,
        Some(Action::Dlg(DHit::TextCaret(TextTarget::NoteProperty(PITCH), _))) => Dial::Pitch,
        _ => return false,
    };
    if !matches!(app.drag, Some(Drag::NotePropertyDial(_))) && let Some(f) = form(app) {
        let step = i64::from(f.dial_step(dial, fine));
        f.dial_adjust(dial, f.dial_value(dial), if dy > 0.0 { step } else { -step });
        app.invalidate();
    }
    true
}

pub(crate) fn drag(app: &mut App, drag: DialDrag, y: f32) {
    let delta = ((drag.origin - y) * crate::prefs::control_drag() / 3.0).trunc() as i64;
    if let Some(f) = form(app) && (delta != 0 || f.dial_value(drag.dial) != drag.value) {
        // Moving back to the starting point restores the draft after a drag.
        let value = f.dial_value(drag.dial);
        f.dial_adjust(drag.dial, value, i64::from(drag.value) + delta * i64::from(drag.step) - i64::from(value));
        app.invalidate();
    }
}

pub fn key(app: &mut App, key: &Key, ctrl: bool, alt: bool) {
    let shift = app.shift;
    match key {
        Key::Named(NamedKey::Escape) => command(app, Command::Cancel),
        Key::Named(NamedKey::Enter) => command(app, Command::Apply),
        Key::Named(NamedKey::Tab) => {
            if let Some(f) = form(app) {
                let fields = [DURATION, PITCH, VELOCITY, PAN, RELEASE, CUTOFF, RESONANCE, GROUP];
                let order = &fields[..if f.more { fields.len() } else { 2 + EXPRESSION_FIELDS.len() }];
                let index = f.focus.and_then(|focus| order.iter().position(|&i| i == focus));
                let next = match (shift, index) {
                    (false, Some(i)) => (i + 1) % order.len(),
                    (true, Some(i)) => (i + order.len() - 1) % order.len(),
                    (false, None) => 0,
                    (true, None) => order.len() - 1,
                };
                f.select_field(order[next]);
            }
        }
        Key::Named(NamedKey::ArrowUp | NamedKey::ArrowDown) if !ctrl && !alt => {
            if let Some(f) = form(app) {
                let dial = match f.focus {
                    Some(DURATION) => Dial::Duration,
                    Some(PITCH) => Dial::Pitch,
                    _ => return,
                };
                let step = i64::from(f.dial_step(dial, shift));
                let direction = if matches!(key, Key::Named(NamedKey::ArrowUp)) { 1 } else { -1 };
                f.dial_adjust(dial, f.dial_value(dial), step * direction);
            }
        }
        _ => {
            if let Some(f) = form(app) && let Some(i) = f.focus {
                f.fields[i].key_limited(key, ctrl, alt, shift, 20);
                f.message.clear();
            }
        }
    }
    app.invalidate();
}

pub fn paint(ui: &mut Ui, s: &State, modal: &Modal, f: &Form) {
    let compact = s.screen.1 < 430.0;
    let (hero_h, top, gap) = if compact { (68.0, 48.0, 8.0) } else { (88.0, 62.0, 12.0) };
    let extra_h = if f.more { 79.0 + gap } else { 0.0 };
    let panel_h = top + hero_h + 51.0 + 30.0 + 48.0 + 3.0 * gap + extra_h;
    let r = crate::views::dialog::place(s, modal, (s.screen.0 - 12.0).clamp(240.0, 488.0), panel_h);
    let t = ui.t;
    let base = t.window_body.mix(t.sunken_dark, 0.45);
    let face = base.mix(t.text, 0.05);
    let edge = base.mix(t.text, 0.16);
    let secondary = t.text.mix(base, 0.26);
    let accent = t.accent;

    ui.c.fill_rrect(r.outset(5.0), 18.0, Color::rgb(0).with_alpha(65));
    ui.c.fill_rrect(r, 14.0, base);
    ui.c.stroke_rrect(r, 14.0, 1.0, edge);
    ui.hit(r, Action::Dlg(DHit::Body), "");
    ui.hit(Rect::new(r.x, r.y, r.w - 42.0, top), Action::Dlg(DHit::Caption), "Drag to move");

    let inset = if r.w < 380.0 { 12.0 } else { 18.0 };
    let x = r.x + inset;
    let width = r.w - 2.0 * inset;
    let header_y = r.y + if compact { 10.0 } else { 15.0 };
    let tile = Rect::new(x, header_y, 38.0, 34.0);
    ui.c.fill_rrect(tile, 9.0, base.mix(accent, 0.18));
    let name = crate::views::piano::key_name(i32::from(f.anchor.key));
    ui.c.text_center(Font::new(13).bold(), tile, t.text, &name);
    ui.c.text(Font::new(17).bold(), tile.right() + 10.0, header_y - 1.0, t.text, "Note properties");
    let subtitle = if f.original.len() == 1 {
        format!("{} BPM", f.bpm)
    } else {
        format!("{} notes selected  ·  {} BPM", f.original.len(), f.bpm)
    };
    ui.c.text_clip(Font::new(11), tile.right() + 10.0, header_y + 21.0, r.w - inset - 91.0,
        secondary, &subtitle);
    let close = Rect::new(r.right() - 38.0, header_y, 26.0, 26.0);
    if ui.hit(close, Action::Dlg(DHit::Close), "Close (Esc)") {
        ui.c.fill_rrect(close, 6.0, face.mix(t.text, 0.09));
    }
    crate::icons::draw(ui.c, crate::icons::Icon::Close, close.inset(7.0), secondary);

    let mut y = r.y + top;
    let half = (width - gap) * 0.5;
    let dials = crate::workspace_visibility::shown(DIALS_VISIBILITY);
    for (i, dial) in [Dial::Duration, Dial::Pitch].into_iter().enumerate() {
        let card = Rect::new(x + i as f32 * (half + gap), y, half, hero_h);
        hero(ui, card, f, dial, dials, face, edge);
    }

    y += hero_h + gap;
    properties(ui, Rect::new(x, y, width, 51.0), f, EXPRESSION_FIELDS, face, edge);
    y += 51.0 + gap;
    let more = Rect::new(x, y, width, 30.0);
    let hot = hit(ui, more, Command::More, "Show or hide cutoff, resonance, color group and glide options");
    ui.c.fill_rrect(more, 7.0, if hot { face.mix(t.text, 0.08) } else { face });
    ui.c.text(Font::new(12).bold(), more.x + 10.0, more.y + 7.0, t.text, "More properties");
    let (cx, cy) = (more.right() - 15.0, more.cy());
    let dy = if f.more { -2.5 } else { 2.5 };
    ui.c.line(cx - 4.0, cy - dy, cx, cy + dy, 1.3, secondary);
    ui.c.line(cx, cy + dy, cx + 4.0, cy - dy, 1.3, secondary);

    y += 30.0 + gap;
    if f.more {
        properties(ui, Rect::new(x, y, width, 47.0), f, EXTRA_FIELDS, face, edge);
        for (i, (label, on, command)) in [
            ("Slide / glide", f.slide, Command::Slide),
            ("Portamento", f.porta, Command::Porta),
        ].into_iter().enumerate() {
            let rect = Rect::new(x + i as f32 * (half + gap), y + 51.0, half, 28.0);
            let hovered = hit(ui, rect, command, label);
            ui.c.fill_rrect(rect, 7.0, if hovered || on { face.mix(accent, 0.14) } else { face });
            ui.c.stroke_circle(rect.x + 12.0, rect.cy(), 4.0, 1.0, if on { accent } else { secondary });
            if on {
                ui.c.fill_circle(rect.x + 12.0, rect.cy(), 2.0, accent);
            }
            ui.c.text(Font::new(11), rect.x + 22.0, rect.y + 7.0, t.text, label);
        }
        y += extra_h;
    }

    ui.c.line(x, y, x + width, y, 1.0, edge);
    let status = if !f.message.is_empty() {
        f.message.as_str()
    } else if dials && r.w >= 395.0 {
        "Drag or scroll a dial. Click a value to type."
    } else {
        "Click a value to type."
    };
    ui.c.text_clip(Font::new(10), x + 2.0, y + 6.0, width - 4.0,
        if f.message.is_empty() { secondary } else { t.text }, status);
    let action_y = y + 20.0;
    let reset = Rect::new(x, action_y, 53.0, 25.0);
    let cancel = Rect::new(x + width - 144.0, action_y, 62.0, 25.0);
    let apply = Rect::new(x + width - 76.0, action_y, 76.0, 25.0);
    button(ui, reset, "Reset", Command::Reset, base, t.text);
    button(ui, cancel, "Cancel", Command::Cancel, face, t.text);
    button(ui, apply, "Apply", Command::Apply, accent, os_ui::kit::lemon::ink_on(accent));
}

fn hit(ui: &mut Ui, r: Rect, command: Command, hint: &'static str) -> bool {
    ui.hit(r, Action::Dlg(DHit::NoteProperties(command)), hint)
}

fn button(ui: &mut Ui, r: Rect, label: &'static str, command: Command, background: Color, text: Color) {
    let hot = hit(ui, r, command, label);
    ui.c.fill_rrect(r, 6.0, if hot { background.mix(text, 0.12) } else { background });
    ui.c.text_center(Font::new(12).bold(), r, text, label);
}

fn hero(ui: &mut Ui, r: Rect, f: &Form, dial: Dial, dials: bool, face: Color, edge: Color) {
    let t = ui.t;
    let i = dial.field();
    let show_dial = dials && r.w >= 120.0;
    ui.c.fill_rrect(r, 10.0, face);
    ui.c.stroke_rrect(r, 10.0, 1.0, edge);
    let left = r.x + if show_dial { if r.w < 165.0 { 46.0 } else { 66.0 } } else { 10.0 };
    let duration = matches!(dial, Dial::Duration);
    let unit = if duration { "s" } else { "cents" };
    let hint = if duration {
        "Drag or scroll to change duration. Hold Shift for single ticks."
    } else {
        "Drag or scroll to change fine pitch in 10-cent steps."
    };
    // The card can be scrubbed even when the cursor is over the label or range.
    let hot = dials && hit(ui, r, Command::Dial(dial), hint);
    if show_dial {
        dial_face(ui, r, f, dial, hot, edge);
    }
    let top = r.y + (r.h - 54.0) * 0.5;
    let w = (r.right() - left - 8.0).max(1.0);
    ui.c.text_clip(Font::new(12).bold(), left, top, w, t.text, LABELS[i]);
    let field = Rect::new(left, top + 17.0, w.min(137.0), 24.0);
    field_box(ui, field, f, i, unit, if r.w < 165.0 { 13 } else { 16 }, edge);
    let detail = if duration {
        if f.anchor.length == 0 { "Step length" } else { "At project tempo" }
    } else if w < 86.0 {
        "±1200 cents"
    } else {
        "−1200 to +1200"
    };
    ui.c.text_clip(Font::new(10), left, top + 43.0, w, t.text.mix(face, 0.26), detail);
}

fn dial_face(ui: &mut Ui, card: Rect, f: &Form, dial: Dial, hot: bool, edge: Color) {
    let radius = if card.w < 165.0 { 15.0 } else { 22.0 };
    let cx = card.x + radius + if card.w < 165.0 { 9.0 } else { 12.0 };
    let cy = card.cy();
    let start = std::f32::consts::FRAC_PI_2 + 0.60;
    let sweep = std::f32::consts::TAU - 1.20;
    let value = f.dial_value(dial) as f32;
    let (zero, normalized): (f32, f32) = match dial {
        Dial::Duration => {
            let seconds = value * f.seconds_per_tick as f32;
            (0.0, seconds / (seconds + 0.45))
        }
        Dial::Pitch => (0.5, (value / 240.0).clamp(0.0, 1.0)),
    };
    let accent = if hot { ui.t.accent.mix(ui.t.text, 0.17) } else { ui.t.accent };
    ui.c.fill_circle(cx, cy, radius - 5.0, ui.t.sunken_dark.mix(ui.t.text, if hot { 0.13 } else { 0.08 }));
    ui.c.stroke_circle(cx, cy, radius - 5.0, 1.0, edge);
    ui.c.arc(cx, cy, radius, start, sweep, 2.0, edge);
    let arc_start = zero.min(normalized);
    let arc_length = (normalized - zero).abs();
    if arc_length > 0.001 {
        ui.c.arc(cx, cy, radius, start + sweep * arc_start, sweep * arc_length, 2.5, accent);
    }
    let angle = start + sweep * normalized;
    ui.c.fill_circle(cx + radius * angle.cos(), cy + radius * angle.sin(), 2.3, accent);
    ui.c.line(
        cx + (radius - 13.0) * angle.cos(), cy + (radius - 13.0) * angle.sin(),
        cx + (radius - 7.0) * angle.cos(), cy + (radius - 7.0) * angle.sin(), 1.5, accent,
    );
}

fn properties(ui: &mut Ui, r: Rect, f: &Form, fields: [usize; 3], face: Color, edge: Color) {
    let t = ui.t;
    ui.c.fill_rrect(r, 8.0, face);
    ui.c.stroke_rrect(r, 8.0, 1.0, edge);
    let width = r.w / 3.0;
    for (col, i) in fields.into_iter().enumerate() {
        let x = r.x + width * col as f32;
        if col != 0 {
            ui.c.line(x, r.y + 8.0, x, r.bottom() - 8.0, 1.0, edge);
        }
        let field = Rect::new(x + 7.0, r.y + 20.0, width - 14.0, r.h - 25.0);
        ui.c.text_clip(Font::new(11), field.x + 2.0, r.y + 4.0, field.w, t.text.mix(face, 0.23), LABELS[i]);
        let unit = if i == PAN && field.w >= 90.0 { "/ 128" } else { "" };
        field_box(ui, field, f, i, unit, 13, edge);
    }
}

fn field_box(ui: &mut Ui, rect: Rect, f: &Form, i: usize, unit: &str, size: u8, edge: Color) {
    let t = ui.t;
    let focused = f.focus == Some(i);
    let hint = match i {
        VELOCITY | RELEASE => "Type a value from 0 to 128",
        PAN => "Type pan from 0 (left) to 128 (right). 64 is center.",
        CUTOFF | RESONANCE => "Type a value from 0 to 255",
        GROUP => "Type a color group from 1 to 16",
        DURATION => "Type duration in seconds",
        _ => "Type fine pitch in cents",
    };
    let hovered = rect.contains(ui.mouse.0, ui.mouse.1);
    let background = t.sunken_dark.mix(t.text, if hovered || focused { 0.09 } else { 0.04 });
    ui.c.fill_rrect(rect, 5.0, background);
    ui.c.stroke_rrect(rect, 5.0, 1.0, if focused { t.accent } else { edge });
    let font = Font::new(size.into()).bold();
    let unit_font = Font::new(10);
    let unit_w = if unit.is_empty() { 0.0 } else { ui.c.text_width(unit_font, unit) + 5.0 };
    let inner = Rect::new(rect.x + 6.0, rect.y, (rect.w - 12.0 - unit_w).max(1.0), rect.h);
    let origin = text::paint(ui, inner, &f.fields[i], focused, font, t.text, t.accent.with_alpha(80), "");
    text::carets(ui, rect, &f.fields[i], font, origin,
        |pos| Action::Dlg(DHit::TextCaret(TextTarget::NoteProperty(i), pos)), hint);
    if !unit.is_empty() {
        ui.c.text_center(unit_font, Rect::new(rect.right() - unit_w - 4.0, rect.y, unit_w, rect.h),
            t.text.mix(background, 0.25), unit);
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::{app::Win,playlist as pl};
    fn app()->App{let mut a=App::new(None);a.state.project=crate::app::test_project();a.state.selected_channel=0;a.state.z=vec![Win::PianoRoll];a}
    fn click_note(a:&mut App,c:&mut os_ui::Canvas,i:usize){a.paint(c,None);let h=a.hits.iter().find(|h|h.action==Action::PianoNote(i)).unwrap();let r=h.rect;a.mouse_move(r.x+5.,r.cy());a.mouse_down();a.mouse_up();}
    #[test]
    fn note_workflow_double_click_properties_selected_apply_cancel_and_undo(){
        let mut a=app();let n=Note{length:96,key:60,..Note::step(0,0)};let mut other=n;other.position=192;other.velocity=33;other.key=64;
        piano::pattern_mut(&mut a.state).notes=vec![n,other,Note{channel:1,position:384,..n}];a.state.piano.select(a.state.pattern,0,vec![0,1]);
        let before=piano::notes(&a.state).to_vec();let mut canvas=os_ui::Canvas::new(1280,800,1.).unwrap();
        click_note(&mut a,&mut canvas,0);assert!(a.state.dialogs.is_empty());
        click_note(&mut a,&mut canvas,0);assert!(a.modal_open());assert!(a.drag.is_none()&&a.hold.is_none());
        assert_eq!(form(&mut a).unwrap().original.len(),2);
        command(&mut a, Command::More);
        a.paint(&mut canvas,None);let rect=a.hits.iter().find(|h|h.action==Action::Dlg(DHit::NoteProperties(Command::Slide))).unwrap().rect;
        a.mouse_move(rect.cx(),rect.cy());a.mouse_down();a.mouse_up();
        form(&mut a).unwrap().select_field(GROUP);
        key(&mut a,&Key::Character("6".into()),false,false);
        a.paint(&mut canvas,None);if let Some(out)=std::env::var_os("LEMON_NOTE_PROPERTIES_PREVIEW"){canvas.pixmap.save_png(out).unwrap();}
        assert!(form(&mut a).unwrap().slide);command(&mut a,Command::Apply);assert!(!a.modal_open());
        for i in 0..2{let got=piano::notes(&a.state)[i];assert!(got.slide(),"note {i}: {got:?}; message {:?}",a.state.message);assert_eq!(got.group&15,5);assert_eq!(got.position,before[i].position);assert_eq!(got.velocity,before[i].velocity);}
        assert_eq!(piano::notes(&a.state)[2],before[2]);assert_eq!(a.state.piano.last_controls.unwrap().group&15,5);
        crate::history::undo(&mut a.state);assert_eq!(piano::notes(&a.state),before);
        open(&mut a,0);command(&mut a,Command::Porta);key(&mut a,&Key::Named(NamedKey::Escape),false,false);assert_eq!(piano::notes(&a.state),before);
    }
    #[test]
    fn note_workflow_duration_and_pitch_dials_type_save_and_reopen() {
        let mut app = app();
        app.state.tempo = 120.0;
        app.state.project.tempo = Some(120.0);
        app.state.project.ppq = 96;
        let original = Note { length: 24, key: 60, ..Note::step(0, 0) };
        piano::pattern_mut(&mut app.state).notes.push(original);
        let mut canvas = os_ui::Canvas::new(1024, 768, 1.0).unwrap();
        click_note(&mut app, &mut canvas, 0);
        click_note(&mut app, &mut canvas, 0);
        assert_eq!(form(&mut app).unwrap().fields[DURATION].text, "0.125");
        app.paint(&mut canvas, None);
        let duration = app.hits.iter().find(|h| {
            h.action == Action::Dlg(DHit::NoteProperties(Command::Dial(Dial::Duration)))
        }).unwrap().rect;
        app.mouse_move(duration.x + 24.0, duration.cy());
        app.wheel(0.0, 1.0, false, false);
        assert_eq!(form(&mut app).unwrap().dial_value(Dial::Duration), 26);
        app.wheel(0.0, -1.0, true, false);
        assert_eq!(form(&mut app).unwrap().dial_value(Dial::Duration), 25);
        app.mouse_down();
        app.mouse_move(duration.x + 24.0, duration.cy() - 9.0);
        assert_eq!(form(&mut app).unwrap().dial_value(Dial::Duration), 31);
        app.mouse_move(duration.x + 24.0, duration.cy());
        app.mouse_up();
        assert_eq!(form(&mut app).unwrap().dial_value(Dial::Duration), 25);
        assert_eq!(piano::notes(&app.state), &[original]);

        app.key(&Key::Character("0,5".into()), false, false);
        app.key(&Key::Named(NamedKey::Tab), false, false);
        assert_eq!(form(&mut app).unwrap().focus, Some(PITCH));
        app.key(&Key::Character("-1201".into()), false, false);
        app.key(&Key::Named(NamedKey::Enter), false, false);
        assert!(app.modal_open());
        assert!(form(&mut app).unwrap().message.contains("1200"));
        app.key(&Key::Character("+375".into()), false, false);
        app.paint(&mut canvas, None);
        if let Some(path) = std::env::var_os("ML_NOTE_PROPERTIES_MAIN") {
            canvas.pixmap.save_png(path).unwrap();
        }
        app.key(&Key::Named(NamedKey::Enter), false, false);
        assert!(!app.modal_open());
        let changed = Note { length: 96, fine_pitch: 158, ..original };
        assert_eq!(piano::notes(&app.state), &[changed]);
        assert_eq!(crate::history::undo(&mut app.state), Some("Edit note properties"));
        assert_eq!(piano::notes(&app.state), &[original]);
        assert_eq!(crate::history::redo(&mut app.state), Some("Edit note properties"));
        assert_eq!(piano::notes(&app.state), &[changed]);
        let folder = tempfile::tempdir().unwrap();
        let project = folder.path().join("Note properties.lmn");
        app.save_copy(project.clone()).unwrap().unwrap();
        let saved = os_flp::FlpFile::parse(&std::fs::read(project).unwrap()).unwrap();
        let reopened = os_flp::project::load(&saved).unwrap();
        assert!(reopened.patterns.iter().any(|p| p.notes == [changed]));
    }

    #[test]
    fn note_workflow_visibility_reset_and_legacy_step() {
        let mut app = app();
        app.state.project.ppq = 96;
        let original = Note::step(0, 0);
        piano::pattern_mut(&mut app.state).notes.push(original);
        open(&mut app, 0);
        let mut canvas = os_ui::Canvas::new(720, 720, 2.0).unwrap();
        app.paint(&mut canvas, None);
        let top_action = |app: &App, command| {
            app.hits.iter().find(|h| h.action == Action::Dlg(DHit::NoteProperties(command))).unwrap().rect
        };
        let more = top_action(&app, Command::More);
        app.mouse_move(more.cx(), more.cy());
        app.mouse_down();
        app.mouse_up();
        app.paint(&mut canvas, None);
        let dialog = app.state.dialogs.last().unwrap().rect.get();
        let apply = top_action(&app, Command::Apply);
        assert!(dialog.bottom() <= app.state.screen.1 && dialog.right() <= app.state.screen.0);
        assert!(dialog.contains(apply.cx(), apply.cy()));
        assert!(app.hits.iter().any(|h| h.action == Action::Dlg(DHit::NoteProperties(Command::Slide))));
        if let Some(path) = std::env::var_os("ML_NOTE_PROPERTIES_COMPACT") {
            canvas.pixmap.save_png(path).unwrap();
        }

        crate::workspace_visibility::toggle(DIALS_VISIBILITY);
        app.paint(&mut canvas, None);
        assert!(!app.hits.iter().any(|h| matches!(h.action, Action::Dlg(DHit::NoteProperties(Command::Dial(_))))));
        let field = app.hits.iter().find(|h| {
            matches!(h.action, Action::Dlg(DHit::TextCaret(TextTarget::NoteProperty(DURATION), _)))
        }).unwrap().rect;
        app.mouse_move(field.cx(), field.cy());
        app.mouse_down();
        app.mouse_up();
        app.key(&Key::Character("a".into()), true, false);
        app.key(&Key::Character("0.75".into()), false, false);
        assert_eq!(form(&mut app).unwrap().fields[DURATION].text, "0.75");
        let reset = top_action(&app, Command::Reset);
        app.mouse_move(reset.cx(), reset.cy());
        app.mouse_down();
        app.mouse_up();
        assert_eq!(form(&mut app).unwrap().dial_value(Dial::Duration), 24);
        app.key(&Key::Named(NamedKey::Enter), false, false);
        assert_eq!(piano::notes(&app.state), &[original]);
        assert_eq!(crate::history::undo(&mut app.state), None);
    }

    #[test]
    fn note_workflow_new_note_and_drag_do_not_open_properties(){
        let mut a=app();let mut canvas=os_ui::Canvas::new(1280,800,1.).unwrap();a.paint(&mut canvas,None);
        let g=piano::Geom::new(&a.state,a.hits.iter().find(|h|h.action==Action::PianoGrid).unwrap().rect);
        a.mouse_move(g.x_of(96.)+4.,g.y_of(60)+4.);a.mouse_down();a.mouse_up();assert_eq!(piano::notes(&a.state).len(),1);assert!(!a.modal_open());
        click_note(&mut a,&mut canvas,0);assert!(!a.modal_open(),"the creation click must not open properties on the next press");
        // A changed note from a drag is no longer the first press of a double-click.
        piano::pattern_mut(&mut a.state).notes[0].position+=96;click_note(&mut a,&mut canvas,0);assert!(!a.modal_open());
        open(&mut a,0);form(&mut a).unwrap().fields[6].set("17");command(&mut a,Command::Apply);assert!(a.modal_open());assert!(!form(&mut a).unwrap().message.is_empty());command(&mut a,Command::Cancel);
    }
    #[test]
    fn note_workflow_clicking_existing_notes_switches_placement_type() {
        use crate::piano_tools::{self, NCmd};

        let mut app = app();
        let normal = Note { length: 48, key: 60, ..Note::step(0, 0) };
        let mut glide = Note { position: 96, ..normal };
        glide.set_slide(true);
        let mut porta = Note { position: 192, ..normal };
        porta.set_porta(true);
        piano::pattern_mut(&mut app.state).notes = vec![normal, glide, porta];
        let mut canvas = os_ui::Canvas::new(1280, 800, 1.).unwrap();
        let place = |app: &mut App, canvas: &mut os_ui::Canvas, tick: f32| {
            app.paint(canvas, None);
            let g = app.piano_geom().unwrap();
            app.mouse_move(g.x_of(tick) + 3., g.y_of(60) + 4.);
            app.mouse_down();
            app.mouse_up();
            *piano::notes(&app.state).last().unwrap()
        };

        piano_tools::run(&mut app, NCmd::DrawSlide);
        assert!(place(&mut app, &mut canvas, 288.).slide());

        click_note(&mut app, &mut canvas, 0);
        let drawn = place(&mut app, &mut canvas, 384.);
        assert!(!drawn.slide() && !drawn.porta());

        click_note(&mut app, &mut canvas, 1);
        let drawn = place(&mut app, &mut canvas, 480.);
        assert!(drawn.slide() && !drawn.porta());

        app.ctrl = true;
        click_note(&mut app, &mut canvas, 2);
        app.ctrl = false;
        let drawn = place(&mut app, &mut canvas, 576.);
        assert!(drawn.porta() && !drawn.slide());

        assert_eq!(&piano::notes(&app.state)[..3], &[normal, glide, porta]);
    }

    #[test]
    fn note_workflow_playlist_held_ctrl_b_repeats_and_respects_focus_and_undo(){
        let mut a=app();a.state.z=vec![Win::Playlist];let bar=pl::bar(&a.state);
        pl::arr_mut(&mut a.state).clips=vec![os_model::Clip::new(0,bar,1,os_model::ClipSource::Pattern(1))];a.state.playlist.sel=vec![0];
        for i in 0..4{a.repeat=i>0;a.key(&Key::Character("b".into()),true,false);}
        a.repeat=false;assert_eq!(pl::clips(&a.state).len(),5);assert_eq!(pl::clips(&a.state).iter().map(|c|c.position).collect::<Vec<_>>(),vec![0,bar,bar*2,bar*3,bar*4]);assert_eq!(a.state.playlist.sel,vec![4]);
        crate::history::undo(&mut a.state);assert_eq!(pl::clips(&a.state).len(),4);
        a.state.z.push(Win::ChannelRack);a.repeat=true;a.key(&Key::Character("b".into()),true,false);assert_eq!(pl::clips(&a.state).len(),4);
        a.state.z=vec![Win::Playlist];piano::pattern_mut(&mut a.state).notes.push(Note::step(0,0));open(&mut a,0);assert!(a.modal_open());a.key(&Key::Character("b".into()),true,false);assert_eq!(pl::clips(&a.state).len(),4);command(&mut a,Command::Cancel);
        a.state.playlist.edit=Some(pl::TextEdit{target:pl::EditTarget::TrackName(0),text:"Vocal".into(),at:(0.,0.),sel:false,editor:Default::default()});
        a.key(&Key::Character("b".into()),true,false);assert_eq!(pl::clips(&a.state).len(),4);a.state.playlist.edit=None;
        a.repeat=false;a.state.playlist.sel=vec![0];a.state.project.playlist_loop=Some((0,bar*2));
        for i in 0..2{a.repeat=i>0;a.key(&Key::Character("b".into()),true,false);}
        assert_eq!(pl::clips(&a.state).last().unwrap().position,bar*4);assert_eq!(a.state.project.playlist_loop,Some((bar*4,bar*6)));
    }
}
