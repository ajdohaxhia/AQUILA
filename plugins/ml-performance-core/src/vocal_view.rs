// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use lemon_small_fx::view::{Hit, Model, Target, ViewState};
use os_dsp::snaptune::PitchFrame;
use os_ui::{Canvas, Color, Font, Rect};

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

pub const SIZE: (u32, u32) = (828, 500);
pub const LEARN: Rect = Rect::new(616., 265., 88., 30.);
pub const APPLY: Rect = Rect::new(710., 265., 84., 30.);

const PAPER: Color = Color::rgb(0xeeeef8);
const DIM: Color = Color::rgb(0xa6a7c3);
const FRAME: Color = Color::rgb(0x36374d);
const INPUT: Color = Color::rgb(0xf8ab91);
const OUTPUT: Color = Color::rgb(0xbab0ff);
const TARGET: Color = Color::rgb(0x78859f);
const SMALL: Font = Font::new(12);
const LABEL: Font = Font::new(11).bold();
const VALUE: Font = Font::new(13).bold();
const NOTES: [&str; 12] = [
    "C", "C♯", "D", "E♭", "E", "F", "F♯", "G", "A♭", "A", "B♭", "B",
];
const HISTORY: usize = 90;
const STALE: Duration = Duration::from_millis(220);

#[derive(Default)]
pub(super) struct PitchDisplay {
    pub active: AtomicBool,
    pub latency_us: AtomicU32,
    word: AtomicU64,
}

impl PitchDisplay {
    pub fn publish(&self, pitch: PitchFrame) {
        // One atomic publishes a coherent analysis hop. Quantization is one cent.
        let sequence = (self.word.load(Relaxed) >> 36).wrapping_add(1);
        let note = |value: f32| (value.clamp(0., 127.) * 100.).round() as u64;
        let points = if pitch.voiced() {
            note(pitch.input)
                | (note(pitch.output) << 14)
                | (((pitch.target + 1).clamp(0, 128) as u64) << 28)
        } else {
            0
        };
        self.word.store((sequence << 36) | points, Relaxed);
    }

    pub fn clear(&self) {
        self.word.store(0, Relaxed);
    }
}

#[derive(Clone, Copy)]
struct Pitch {
    input: f32,
    tuned: f32,
    target: i32,
}
impl Pitch {
    fn decode(word: u64) -> Option<Self> {
        let target = ((word >> 28) & 255) as i32 - 1;
        (target >= 0).then(|| Self {
            input: (word & 0x3fff) as f32 * 0.01,
            tuned: ((word >> 14) & 0x3fff) as f32 * 0.01,
            target,
        })
    }
}

#[derive(Default)]
pub(super) struct History {
    trail: VecDeque<Option<Pitch>>,
    latest: u64,
    seen_at: Option<Instant>,
    current: Option<Pitch>,
    result: u32,
    visible: bool,
    advanced: bool,
    latency_us: u32,
    params: [i32; 6],
}

impl History {
    pub fn pending(
        &self,
        display: &PitchDisplay,
        result: u32,
        visible: bool,
        advanced: bool,
        params: [i32; 6],
    ) -> bool {
        if result != self.result
            || visible != self.visible
            || advanced != self.advanced
            || self.latency_us != display.latency_us.load(Relaxed)
            || self.params != params
        {
            return true;
        }
        let word = display.word.load(Relaxed);
        visible
            && ((word != self.latest && (Pitch::decode(word).is_some() || !self.trail.is_empty()))
                || (self.current.is_some() && self.seen_at.is_some_and(|at| at.elapsed() >= STALE)))
    }

    pub fn update(
        &mut self,
        display: &PitchDisplay,
        result: u32,
        visible: bool,
        advanced: bool,
        params: [i32; 6],
    ) {
        self.result = result;
        self.advanced = advanced;
        self.params = params;
        self.latency_us = display.latency_us.load(Relaxed);
        let word = display.word.load(Relaxed);
        if !visible || !self.visible || word == 0 {
            self.trail.clear();
            self.current = None;
            self.seen_at = None;
        }
        if visible && self.visible && word != 0 && word != self.latest {
            self.current = Pitch::decode(word);
            self.seen_at = Some(Instant::now());
            if self.current.is_some() || !self.trail.is_empty() {
                if self.trail.len() == HISTORY {
                    self.trail.pop_front();
                }
                self.trail.push_back(self.current);
                if self.trail.iter().all(Option::is_none) {
                    self.trail.clear();
                }
            }
        } else if self.current.is_some() && self.seen_at.is_some_and(|at| at.elapsed() >= STALE) {
            self.current = None;
            self.trail.push_back(None);
            if self.trail.len() > HISTORY {
                self.trail.pop_front();
            }
        }
        self.latest = word;
        self.visible = visible;
    }
}

fn panel(c: &mut Canvas, r: Rect, top: u32, bottom: u32) {
    c.fill_rect_gradient(r, Color::rgb(top), Color::rgb(bottom), 12.);
    c.stroke_rrect(r, 12., 1., FRAME);
}

fn note_name(note: i32) -> String {
    format!(
        "{}{}",
        NOTES[note.rem_euclid(12) as usize],
        note.div_euclid(12) - 1
    )
}

fn legend(c: &mut Canvas, x: f32, y: f32, tone: Color, label: &str) {
    c.fill_rrect(Rect::new(x, y + 6., 12., 3.), 1.5, tone);
    c.text(SMALL, x + 17., y, DIM, label);
}

fn pitch_graph(c: &mut Canvas, history: &History) {
    panel(c, Rect::new(18., 75., 566., 254.), 0x222334, 0x181926);
    c.text(VALUE, 34., 89., PAPER, "Pitch history");
    legend(c, 334., 89., INPUT, "Input");
    legend(c, 408., 89., OUTPUT, "Tuned");
    legend(c, 487., 89., TARGET, "Target");

    let plot = Rect::new(66., 117., 500., 176.);
    c.fill_rrect(plot, 6., Color::rgb(0x11131f));
    let mut bounds = history
        .trail
        .iter()
        .flatten()
        .map(|p| p.target as f32)
        .fold(None, |bounds: Option<(f32, f32)>, pitch| {
            Some(bounds.map_or((pitch, pitch), |(lo, hi)| (lo.min(pitch), hi.max(pitch))))
        })
        .unwrap_or((54., 66.));
    let centre = ((bounds.0 + bounds.1) / 2.).round();
    let radius = ((bounds.1 - bounds.0) / 2. + 2.).clamp(6., 18.).ceil();
    bounds = (centre - radius, centre + radius);
    let at = |note: f32| plot.bottom() - (note - bounds.0) * plot.h / (bounds.1 - bounds.0);
    for note in (bounds.0 as i32 + 1)..bounds.1 as i32 {
        let y = at(note as f32).round();
        let labeled = note % if radius > 9. { 6 } else { 3 } == 0;
        let color = if labeled { 0x303349 } else { 0x202235 };
        c.fill_rect(Rect::new(plot.x, y, plot.w, 1.), Color::rgb(color));
        if labeled {
            c.text_right(SMALL, 57., y - 7., DIM, &note_name(note));
        }
    }
    for i in 1..6 {
        let x = plot.x + i as f32 * plot.w / 6.;
        c.fill_rect(Rect::new(x, plot.y, 1., plot.h), Color::rgb(0x222438));
    }

    let dx = (plot.w - 8.) / (HISTORY - 1) as f32;
    c.push_clip(plot);
    let mut previous: Option<(f32, Pitch)> = None;
    for (index, pitch) in history.trail.iter().enumerate() {
        let x = plot.right() - 4. - (history.trail.len() - 1 - index) as f32 * dx;
        if let Some(p) = pitch {
            let target = at(p.target as f32);
            if let Some((past_x, past)) = previous {
                if past.target == p.target {
                    c.line(past_x, target, x, target, 4., TARGET.with_alpha(119));
                }
                c.line(past_x, at(past.input), x, at(p.input), 1.6, INPUT);
                c.line(past_x, at(past.tuned), x, at(p.tuned), 2., OUTPUT);
            } else {
                c.fill_circle(x, at(p.tuned), 2., OUTPUT);
            }
            previous = Some((x, *p));
        } else {
            previous = None;
        }
    }
    if let Some((x, p)) = previous {
        let y = at(p.tuned);
        c.fill_circle(x, y, 5., OUTPUT.with_alpha(77));
        c.fill_circle(x, y, 2.3, PAPER);
    }
    if history.trail.is_empty() {
        c.text_center(VALUE, plot, DIM, "Play a vocal to see its pitch");
    }
    c.pop_clip();
    c.text(SMALL, 66., 302., DIM, "Earlier");
    c.text_right(SMALL, 565., 302., DIM, "Now");
}

fn pill(c: &mut Canvas, rect: Rect, label: &str, active: bool, hover: bool) {
    let fill = if active {
        0xcebfff
    } else if hover {
        0x393651
    } else {
        0x252638
    };
    c.fill_rrect(rect, 5., Color::rgb(fill));
    c.stroke_rrect(rect, 5., 1., if active { OUTPUT } else { FRAME });
    c.text_center(
        LABEL,
        rect,
        if active { Color::rgb(0x211638) } else { PAPER },
        label,
    );
}

fn hover(state: &ViewState, r: Rect) -> bool {
    state.pressed.is_none() && state.mouse.is_some_and(|(x, y)| r.contains(x, y))
}

fn readout(c: &mut Canvas, history: &History, state: &ViewState, model: &dyn Model, x: f32) {
    let r = Rect::new(x, 75., 210., 254.);
    panel(c, r, 0x27253d, 0x1e1e2d);
    c.text(
        VALUE,
        x + 16.,
        89.,
        PAPER,
        if history.visible {
            "Target note"
        } else {
            "Tuning"
        },
    );
    if history.visible {
        let current = history.current;
        let target = current.map_or_else(|| "—".into(), |p| note_name(p.target));
        let cents = current.map(|p| ((p.input - p.target as f32) * 100.).round() as i32);
        c.text(Font::new(48).bold(), x + 15., 104., OUTPUT, &target);
        let input = cents.map_or_else(
            || "Waiting for a voiced note".into(),
            |n| format!("Input {n:+} cents"),
        );
        c.text(SMALL, x + 16., 169., DIM, &input);
        let track = Rect::new(x + 17., 193., 176., 5.);
        c.fill_rrect(track, 2.5, Color::rgb(0x3e3a58));
        c.fill_rect(Rect::new(track.cx(), 190., 1., 11.), DIM);
        if let Some(n) = cents {
            let marker = track.cx() + n.clamp(-100, 100) as f32 * 0.84;
            c.fill_circle(marker, track.cy(), 4., INPUT);
        }
        c.text(SMALL, track.x, 206., DIM, "Flat");
        c.text_right(SMALL, track.right(), 206., DIM, "Sharp");
    } else {
        c.text(VALUE, x + 16., 127., PAPER, &model.text("scale"));
        c.text(SMALL, x + 16., 151., DIM, &model.text("key"));
    }
    if history.advanced {
        let learn = Rect::new(x + 16., LEARN.y, LEARN.w, LEARN.h);
        let apply = Rect::new(x + 110., APPLY.y, APPLY.w, APPLY.h);
        pill(
            c,
            learn,
            if history.result == 1 {
                "Cancel"
            } else {
                "Learn key"
            },
            history.result == 1,
            hover(state, learn),
        );
        if history.result >= 2 {
            pill(c, apply, "Apply", true, hover(state, apply));
        }
        let suggestion = history.result.saturating_sub(2);
        let line = match history.result {
            0 => "Play a vocal phrase to learn".into(),
            1 => "Listening for voiced notes…".into(),
            _ => format!(
                "{} {}",
                NOTES[(suggestion % 12) as usize],
                os_dsp::snaptune::SCALES[(suggestion / 12) as usize]
            ),
        };
        c.text_clip(SMALL, x + 16., 305., 178., DIM, &line);
    }
}

struct Controls<'a> {
    c: &'a mut Canvas,
    model: &'a dyn Model,
    state: &'a ViewState,
    hits: Vec<Hit>,
}

impl Controls<'_> {
    fn choice(&mut self, id: &str, label: &str, value: i32, rect: Rect, show_selected: bool) {
        let selected = show_selected && self.model.plain(id).round() as i32 == value;
        pill(self.c, rect, label, selected, hover(self.state, rect));
        self.hits.push(Hit {
            r: rect,
            t: Target::Choice(id.into(), value),
        });
    }

    fn dial(&mut self, id: &str, label: &str, x: f32, accent: Color, zero: f32) {
        let y = 410.;
        let rect = Rect::new(x - 42., 366., 84., 97.);
        let target = Target::Knob(id.into());
        let pressed = self.state.pressed.as_ref() == Some(&target);
        let norm = self.model.norm(id).clamp(0., 1.);
        let c = &mut self.c;
        c.text_center(LABEL, Rect::new(x - 40., 362., 80., 16.), DIM, label);
        if c.aero_editor() {
            let start = zero.min(norm);
            c.arc(x, y, 28., 2.35, 4.72, 3.5, Color::rgb(0x548aac));
            if (norm - zero).abs() > 0.002 {
                c.arc(x, y, 28., 2.35 + start * 4.72, (norm - zero).abs() * 4.72, 3.5, Color::rgb(0x005398));
            }
            os_ui::aero::dial(c, x, y, 24., norm, pressed || hover(self.state, rect), false);
        } else {
            c.fill_circle(x, y, 29., Color::rgb(0x151625));
            c.arc(x, y, 28., 2.35, 4.72, 3.5, Color::rgb(0x3d3b53));
            let start = zero.min(norm);
            let length = (norm - zero).abs();
            if length > 0.002 {
                c.arc(x, y, 28., 2.35 + start * 4.72, length * 4.72, 3.5, accent);
            }
            c.fill_rect_gradient(
                Rect::new(x - 21., y - 21., 42., 42.),
                if pressed || hover(self.state, rect) {
                    Color::rgb(0x554966)
                } else {
                    Color::rgb(0x3d3c54)
                },
                Color::rgb(0x242437),
                21.,
            );
            let angle = 2.35 + norm * 4.72;
            c.fill_circle(x + angle.cos() * 14., y + angle.sin() * 14., 2.4, accent);
        }
        c.text_center(
            VALUE,
            Rect::new(x - 40., 442., 80., 19.),
            PAPER,
            &self.model.text(id),
        );
        self.hits.push(Hit { r: rect, t: target });
    }

    fn tuning(&mut self) {
        self.c.text(LABEL, 34., 362., DIM, "KEY");
        for (i, label) in NOTES.iter().enumerate() {
            self.choice(
                "key",
                label,
                i as i32,
                Rect::new(34. + 32. * i as f32, 381., 29., 25.),
                true,
            );
        }
        self.c.text(LABEL, 34., 416., DIM, "SCALE");
        let s = self.model.plain("scale").round() as i32;
        self.choice(
            "scale",
            "‹",
            (s + 12) % 13,
            Rect::new(34., 433., 24., 26.),
            false,
        );
        let centre = Rect::new(61., 433., 146., 26.);
        pill(
            self.c,
            centre,
            &self.model.text("scale"),
            false,
            hover(self.state, centre),
        );
        self.hits.push(Hit {
            r: centre,
            t: Target::Knob("scale".into()),
        });
        self.choice(
            "scale",
            "›",
            (s + 1) % 13,
            Rect::new(210., 433., 24., 26.),
            false,
        );
        self.c.text(LABEL, 254., 416., DIM, "VOICE RANGE");
        self.choice(
            "voice",
            "Low / mid",
            0,
            Rect::new(254., 433., 80., 26.),
            true,
        );
        self.choice("voice", "High", 1, Rect::new(338., 433., 77., 26.), true);
    }
}

pub(super) fn paint(
    c: &mut Canvas,
    model: &dyn Model,
    state: &ViewState,
    hint: &str,
    history: &History,
) -> Vec<Hit> {
    c.begin_frame(None);
    c.clear(Color::rgb(0x161624));
    c.fill_rect_gradient(
        Rect::new(0., 0., 828., 67.),
        Color::rgb(0x302942),
        Color::rgb(0x1b1b2c),
        0.,
    );
    c.fill_rect(Rect::new(18., 64., 792., 1.), FRAME);
    let logo = Rect::new(18., 17., 40., 36.);
    c.fill_rect_gradient(logo, Color::rgb(0x544366), Color::rgb(0x39304f), 9.);
    os_ui::kit::lemon::lemon_mark(c, logo.cx(), logo.cy(), 8.0, OUTPUT);
    c.text(Font::new(25).bold(), 70., 19., PAPER, "ML Vocal Tune");
    let badge = Rect::new(631., 22., 179., 28.);
    c.fill_rrect(badge, 8., Color::rgb(0x1e2534));
    c.stroke_rrect(badge, 8., 1., Color::rgb(0x3a5361));
    let green = Color::rgb(0x98e7ca);
    c.fill_circle(646., 36., 3., green);
    let mode = if history.latency_us == 0 {
        "Live".into()
    } else {
        format!("Live  ·  {:.2} ms DSP", history.latency_us as f32 / 1000.)
    };
    c.text(VALUE, 658., 28., green, &mode);

    if history.visible {
        pitch_graph(c, history);
    } else {
        panel(c, Rect::new(18., 75., 566., 254.), 0x222334, 0x181926);
        c.text_center(
            VALUE,
            Rect::new(18., 75., 566., 254.),
            DIM,
            "Pitch display hidden",
        );
    }
    readout(c, history, state, model, 600.);
    let mut ui = Controls {
        c,
        model,
        state,
        hits: vec![Hit {
            r: logo,
            t: Target::Logo,
        }],
    };
    if history.advanced {
        panel(ui.c, Rect::new(18., 346., 414., 127.), 0x242539, 0x1b1c2b);
        panel(ui.c, Rect::new(448., 346., 362., 127.), 0x28253c, 0x1d1d2e);
        ui.tuning();
        ui.dial("amount", "AMOUNT", 510., OUTPUT, 0.);
        ui.dial("mix", "MIX", 629., Color::rgb(0x9fe0dd), 0.);
        ui.dial("output", "OUTPUT", 748., INPUT, 2. / 3.);
    }
    if !hint.is_empty() {
        ui.c.text_clip(SMALL, 20., 480., 788., DIM, hint);
    }
    ui.hits
}
