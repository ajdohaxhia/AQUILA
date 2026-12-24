// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Three-band upward and downward compression. The detector and gain curves
//! are adapted from Rui-727/OTT (MIT). See THIRD-PARTY-NOTICES.txt.

use crate::{Fx, Unit};
use lemon_small_fx::view::{Hit, Model, Target};
use lemon_small_fx::{Card, Control, Mark, Setting, Spec, editor::Extension, params::FxParams};
use ml_mix_core::split::Splitter;
use nih_plug::prelude::{ClapFeature, GuiContext};
use os_ui::{Canvas, Color, Font, Rect, kit::lemon};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU32, Ordering},
};
use std::time::{Duration, Instant};

pub const NAME: &str = "ML OTT";
pub const ID: &str = "com.mlstudio.mlott";
pub const VISIBILITY: &str = "visible_ml-ott";

pub type MLOtt = Fx<Ott>;
os_plugkit::linked_clap_entry!(MLOtt);

const fn setting(
    id: &'static str,
    name: &'static str,
    range: (i32, i32),
    start: i32,
    magnet: Option<i32>,
) -> Setting {
    Setting {
        id,
        name,
        range,
        start,
        magnet,
    }
}

const fn global_knob(id: &'static str, cx: f32, bipolar: bool) -> Control {
    Control::Knob {
        id,
        cx,
        cy: 60.,
        r: 18.,
        caption: "",
        bipolar,
    }
}

static SPEC: Spec = Spec {
    name: NAME,
    word: "OTT",
    about: "Three-band upward and downward compression.",
    settings: &[
        setting("depth", "Depth", (0, 100), 100, None),
        setting("time", "Time", (10, 200), 100, Some(100)),
        setting("input", "Input", (-240, 240), 52, Some(0)),
        setting("output", "Output", (-240, 240), 0, Some(0)),
        setting("upward", "Upward", (0, 100), 100, None),
        setting("downward", "Downward", (0, 100), 100, None),
        setting(
            "low-threshold",
            "Low Threshold",
            (-600, 0),
            -300,
            Some(-300),
        ),
        setting("low-gain", "Low Gain", (-240, 240), 30, Some(0)),
        setting(
            "mid-threshold",
            "Mid Threshold",
            (-600, 0),
            -300,
            Some(-300),
        ),
        setting("mid-gain", "Mid Gain", (-240, 240), 10, Some(0)),
        setting(
            "high-threshold",
            "High Threshold",
            (-600, 0),
            -300,
            Some(-300),
        ),
        setting("high-gain", "High Gain", (-240, 240), 30, Some(0)),
    ],
    studio_settings: 0,
    version: None,
    any_version: false,
    fields: &[],
    tail: &[],
    blank: None,
    locate: None,
    size: (472, 320),
    cards: &[
        Card {
            x0: 12.,
            x1: 460.,
            y0: 14.,
            y1: 104.,
            heading: "",
        },
        Card {
            x0: 12.,
            x1: 460.,
            y0: 112.,
            y1: 230.,
            heading: "",
        },
        Card {
            x0: 12.,
            x1: 460.,
            y0: 238.,
            y1: 278.,
            heading: "",
        },
    ],
    controls: &[
        global_knob("depth", 68., false),
        global_knob("time", 180., false),
        global_knob("input", 292., true),
        global_knob("output", 404., true),
    ],
    display: None,
    mark: Mark {
        x: 460.,
        y: 298.,
        anchor: 1.,
        stacked: false,
    },
    hint: Some(Rect::new(12., 286., 280., 24.)),
    labels: &[
        (68., 24., "Depth"),
        (180., 24., "Time"),
        (292., 24., "In Gain"),
        (404., 24., "Out Gain"),
    ],
    text: |index, value| {
        if percent(index) {
            format!("{value}%")
        } else {
            format!("{:+.1} dB", f64::from(value) / 10.)
        }
    },
    parse: |index, text| {
        let value: f64 = text
            .split_whitespace()
            .next()?
            .trim_end_matches('%')
            .parse()
            .ok()?;
        value
            .is_finite()
            .then(|| (value * if percent(index) { 1. } else { 10. }).round() as i32)
    },
    sound: |_, _| unreachable!(),
    rings: true,
};

fn percent(index: usize) -> bool {
    matches!(index, 0 | 1 | 4 | 5)
}

fn gain(db: f64) -> f64 {
    (db * (std::f64::consts::LN_10 / 20.)).exp()
}

fn step(rate: f64, seconds: f64) -> f64 {
    -(-1. / (rate * seconds)).exp_m1()
}

#[derive(Default)]
struct Detector {
    power: [f64; 2],
    attack: f64,
    release: f64,
}

impl Detector {
    fn level(&mut self, frame: [f64; 2], rms_step: f64) -> f64 {
        for (power, sample) in self.power.iter_mut().zip(frame) {
            *power += (sample * sample - *power) * rms_step;
        }
        10. * self.power[0].max(self.power[1]).max(1e-20).log10()
    }

    fn envelope(&mut self, target: f64, attack_step: f64, release_step: f64) -> f64 {
        self.release = target.max(self.release + (target - self.release) * release_step);
        self.attack += (self.release - self.attack) * attack_step;
        self.attack
    }
}

// Positive distance past the threshold with a symmetric 6 dB soft knee.
fn knee(distance: f64) -> f64 {
    if distance <= -3. {
        0.
    } else if distance < 3. {
        (distance + 3.).powi(2) / 12.
    } else {
        distance
    }
}

#[derive(Default)]
struct Band {
    down: Detector,
    up: Detector,
}

impl Band {
    fn process(
        &mut self,
        frame: [f64; 2],
        threshold: f64,
        slopes: [f64; 2],
        steps: [f64; 3],
    ) -> (f64, BandReading) {
        let [rms, attack, release] = steps;
        let level = self.down.level(frame, rms);
        let above = level - threshold;
        let down = self
            .down
            .envelope((knee(above) * slopes[0]).min(60.), attack, release);
        let reduction = gain(-down);
        let reduced = frame.map(|sample| sample * reduction);
        let below = threshold - self.up.level(reduced, rms);
        // Fade out near the noise floor to avoid pulling up silence or tails abruptly.
        let gate = ((36. - below) / 12.).clamp(0., 1.);
        let up = self
            .up
            .envelope((knee(below) * slopes[1] * gate).min(24.), attack, release);
        (
            up - down,
            BandReading {
                level: level as f32,
                reduction: down as f32,
                boost: up as f32,
            },
        )
    }
}

fn targets(params: &FxParams, rate: f64) -> [f64; 13] {
    let time = f64::from(params.v(1)) / 100.;
    [
        f64::from(params.v(0)) / 100.,
        gain(f64::from(params.v(2)) / 10.),
        gain(f64::from(params.v(3)) / 10.),
        f64::from(params.v(4)) * 0.0075,
        f64::from(params.v(5)) / 100.,
        f64::from(params.v(6)) / 10.,
        gain(f64::from(params.v(7)) / 10.),
        f64::from(params.v(8)) / 10.,
        gain(f64::from(params.v(9)) / 10.),
        f64::from(params.v(10)) / 10.,
        gain(f64::from(params.v(11)) / 10.),
        step(rate, 0.005 * time),
        step(rate, 0.050 * time),
    ]
}

#[derive(Clone, Copy)]
struct BandReading {
    level: f32,
    reduction: f32,
    boost: f32,
}

impl Default for BandReading {
    fn default() -> Self {
        Self {
            level: -60.,
            reduction: 0.,
            boost: 0.,
        }
    }
}

#[derive(Default)]
struct Meters {
    bands: [[AtomicU32; 3]; 3],
    generation: AtomicU32,
}

impl Meters {
    fn publish(&self, bands: [BandReading; 3]) {
        for (fields, band) in self.bands.iter().zip(bands) {
            for (field, value) in fields.iter().zip([band.level, band.reduction, band.boost]) {
                field.store(value.to_bits(), Ordering::Relaxed);
            }
        }
        self.generation.fetch_add(1, Ordering::Release);
    }

    fn read(&self, band: usize) -> BandReading {
        let [level, reduction, boost] = self.bands[band]
            .each_ref()
            .map(|value| f32::from_bits(value.load(Ordering::Relaxed)));
        BandReading {
            level,
            reduction,
            boost,
        }
    }
}

const BAND_CONTROLS: [(&str, &str, &str); 3] = [
    ("High", "high-threshold", "high-gain"),
    ("Mid", "mid-threshold", "mid-gain"),
    ("Low", "low-threshold", "low-gain"),
];

const AMOUNTS: [(&str, &str, f32, Color); 2] = [
    ("Upward", "upward", 22., BOOST),
    ("Downward", "downward", 245., REDUCTION),
];
const BOOST: Color = Color::rgb(0x58bbb6);
const REDUCTION: Color = Color::rgb(0xdca56a);
const LEVEL: Color = Color::rgb(0x3e6682);
const LABEL: Font = Font::new(11).bold();
const VALUE: Font = Font::new(11);

fn band_rects(index: usize) -> (Rect, Rect, Rect) {
    let y = 133. + index as f32 * 30.;
    (
        Rect::new(68., y, 162., 22.),
        Rect::new(242., y, 118., 22.),
        Rect::new(372., y, 76., 22.),
    )
}

fn amount_rect(x: f32) -> Rect {
    Rect::new(x + 65., 247., 136., 22.)
}

struct Panel {
    meters: Arc<Meters>,
    previous: Mutex<(u32, Instant)>,
}

impl Panel {
    fn signal_active(&self) -> bool {
        let generation = self.meters.generation.load(Ordering::Acquire);
        let mut previous = self.previous.lock().unwrap();
        if previous.0 != generation {
            *previous = (generation, Instant::now());
        }
        generation != 0 && previous.1.elapsed() < Duration::from_millis(300)
    }
}

impl Extension for Panel {
    fn paint(&self, c: &mut Canvas, model: &dyn Model) {
        let feedback = os_plugkit::visibility::stock_signal_visuals();
        let active = feedback && self.signal_active();
        c.text_center(
            LABEL,
            Rect::new(68., 115., 162., 16.),
            lemon::plug::DIM,
            "Level / Threshold",
        );
        c.text_center(
            LABEL,
            Rect::new(372., 115., 76., 16.),
            lemon::plug::DIM,
            "Gain",
        );
        if feedback {
            c.text_center(
                LABEL,
                Rect::new(242., 115., 59., 16.),
                REDUCTION,
                "↓ Reduce",
            );
            c.text_center(LABEL, Rect::new(301., 115., 59., 16.), BOOST, "↑ Boost");
        }

        for (row, (band, threshold, gain)) in BAND_CONTROLS.into_iter().enumerate() {
            let (level, activity, trim) = band_rects(row);
            c.text(LABEL, 22., level.y + 4., lemon::plug::WORDMARK, band);
            lemon::plug_well(c, level, 4.);
            lemon::plug_well(c, trim, 4.);
            let scale = level.inset(4.);
            let reading = if active {
                self.meters.read(2 - row)
            } else {
                BandReading::default()
            };
            let signal = ((reading.level + 60.) / 60.).clamp(0., 1.);
            c.fill_rrect(
                Rect::new(scale.x, scale.y, scale.w * signal, scale.h),
                2.,
                LEVEL,
            );
            let marker = scale.x + model.norm(threshold) * (scale.w - 2.);
            c.fill_rrect(
                Rect::new(marker, level.y + 3., 2., 16.),
                1.,
                lemon::plug::WORDMARK,
            );
            let value = model.text(threshold);
            let width = c.text_width(VALUE, &value) + 10.;
            let text_x = if marker + 5. + width < scale.right() {
                marker + 5.
            } else {
                (marker - width - 4.).max(scale.x)
            };
            let label = Rect::new(text_x, level.y + 3., width, 16.);
            c.fill_rrect(label, 3., lemon::plug::WELL);
            c.text_center(VALUE, label, lemon::plug::WORDMARK, &value);

            if feedback {
                lemon::plug_well(c, activity, 4.);
                let center = activity.cx();
                let reach = activity.w / 2. - 5.;
                let reduce_width = reach * (reading.reduction / 24.).clamp(0., 1.);
                let lift_width = reach * (reading.boost / 24.).clamp(0., 1.);
                c.fill_rrect(
                    Rect::new(center - reduce_width, activity.y + 7., reduce_width, 8.),
                    2.,
                    REDUCTION,
                );
                c.fill_rrect(
                    Rect::new(center + 1., activity.y + 7., lift_width, 8.),
                    2.,
                    BOOST,
                );
                c.fill_rect(
                    Rect::new(center, activity.y + 5., 1., 12.),
                    lemon::plug::DIM,
                );
            }
            c.text_center(VALUE, trim, lemon::plug::WORDMARK, &model.text(gain));
        }

        for (label, id, x, color) in AMOUNTS {
            let control = amount_rect(x);
            c.text(LABEL, x, control.y + 4., lemon::plug::WORDMARK, label);
            lemon::plug_well(c, control, 4.);
            let track = Rect::new(control.x + 5., control.y + 9., 85., 4.);
            c.fill_rrect(track, 2., lemon::plug::TRACK);
            let end = track.x + track.w * model.norm(id);
            c.fill_rrect(Rect::span(track.x, end, track.y, track.bottom()), 2., color);
            c.fill_circle(end, track.cy(), 3., color);
            c.text_center(
                VALUE,
                Rect::new(control.right() - 42., control.y, 40., control.h),
                lemon::plug::WORDMARK,
                &model.text(id),
            );
        }
    }

    fn parameter_hits(&self, hits: &mut Vec<Hit>) {
        let mut add = |r: Rect, id: &str, travel| {
            hits.push(Hit {
                r,
                t: Target::Horizontal(id.into(), travel),
            })
        };
        for (row, (_, threshold, gain)) in BAND_CONTROLS.into_iter().enumerate() {
            let (level, _, trim) = band_rects(row);
            add(level, threshold, level.w - 10.);
            add(trim, gain, 162.);
        }
        for (_, id, x, _) in AMOUNTS {
            add(amount_rect(x), id, 85.);
        }
    }

    fn click(&self, _: f32, _: f32, _: Option<&Arc<dyn GuiContext>>) -> bool {
        false
    }
}

pub struct Ott {
    rate: f64,
    crossover: [f64; 2],
    rms_step: f64,
    smooth_step: f64,
    smooth: [f64; 13],
    split: Splitter,
    bands: [Band; 3],
    meters: Arc<Meters>,
}

impl Default for Ott {
    fn default() -> Self {
        Self {
            rate: 48000.,
            crossover: [0.; 2],
            rms_step: 0.,
            smooth_step: 0.,
            smooth: [0.; 13],
            split: Splitter::default(),
            bands: Default::default(),
            meters: Arc::new(Meters::default()),
        }
    }
}

impl Unit for Ott {
    const SPEC: &'static Spec = &SPEC;
    const ID: &'static str = ID;
    const CLASS: [u8; 16] = *b"MLStudioOTT00001";
    const CLAP_CATEGORY: ClapFeature = ClapFeature::Compressor;

    fn prepare(&mut self, rate: f32, params: &FxParams) {
        self.rate = f64::from(rate);
        self.crossover = [88.3, 2500.].map(|hz| (std::f64::consts::PI * hz / self.rate).tan());
        self.rms_step = step(self.rate, 0.0025);
        self.smooth_step = step(self.rate, 0.005);
        self.reset(params);
    }

    fn reset(&mut self, params: &FxParams) {
        self.smooth = targets(params, self.rate);
        self.split = Splitter::default();
        for (index, band) in self.bands.iter_mut().enumerate() {
            let power = gain(self.smooth[5 + index * 2]).powi(2);
            *band = Band {
                down: Detector {
                    power: [power; 2],
                    ..Detector::default()
                },
                up: Detector {
                    power: [power; 2],
                    ..Detector::default()
                },
            };
        }
        self.meters.publish([BandReading::default(); 3]);
    }

    fn audio(&mut self, left: &mut [f32], right: &mut [f32], params: &FxParams) {
        let target = targets(params, self.rate);
        let mut meters = [BandReading::default(); 3];
        for (left, right) in left.iter_mut().zip(right) {
            for (value, target) in self.smooth.iter_mut().zip(target) {
                *value += (target - *value) * self.smooth_step;
            }
            let [
                depth,
                input,
                output,
                up,
                down,
                low_threshold,
                low_gain,
                mid_threshold,
                mid_gain,
                high_threshold,
                high_gain,
                attack,
                release,
            ] = self.smooth;
            let dry = [*left, *right].map(|sample| {
                if sample.is_finite() {
                    f64::from(sample)
                } else {
                    0.
                }
            });
            let low_mid = 1. - 1. / 66.7;
            let left_bands = self.split.bands(0, dry[0] * input, self.crossover);
            let right_bands = self.split.bands(1, dry[1] * input, self.crossover);
            let mut wet = [0.; 2];
            for (index, (threshold, makeup, slope)) in [
                (low_threshold, low_gain, low_mid),
                (mid_threshold, mid_gain, low_mid),
                (high_threshold, high_gain, 1.),
            ]
            .into_iter()
            .enumerate()
            {
                let frame = [left_bands[index], right_bands[index]];
                let (change, mut reading) = self.bands[index].process(
                    frame,
                    threshold,
                    [down * slope, up],
                    [self.rms_step, attack, release],
                );
                let scale = gain(change) * makeup;
                wet[0] += frame[0] * scale;
                wet[1] += frame[1] * scale;
                reading.reduction *= depth as f32;
                reading.boost *= depth as f32;
                meters[index] = reading;
            }
            let mix = |channel: usize| {
                let sample = (dry[channel] + (wet[channel] - dry[channel]) * depth) * output;
                if sample.abs() < 1e-30 {
                    0.
                } else {
                    sample as f32
                }
            };
            *left = mix(0);
            *right = mix(1);
        }
        self.meters.publish(meters);
    }

    fn panel(&self, _: Arc<FxParams>) -> Arc<dyn Extension> {
        Arc::new(Panel {
            meters: self.meters.clone(),
            previous: Mutex::new((0, Instant::now())),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lemon_small_fx::{
        Shared,
        editor::{Act, Btn, Logic, Mods},
    };

    #[test]
    fn ott_editor_has_four_knobs_and_edits_band_controls_in_place() {
        let params = Arc::new(FxParams::new(&SPEC));
        let shared = Shared {
            extension: Some(Ott::default().panel(params.clone())),
            ..Shared::default()
        };
        let mut editor = Logic::new(&SPEC, params.clone(), Arc::new(shared), None);
        let mut canvas = Canvas::new(SPEC.size.0, SPEC.size.1, 1.).unwrap();
        editor.paint(&mut canvas, &os_theme::Palette::default());
        let knobs = editor
            .hits
            .iter()
            .filter(|hit| matches!(hit.t, Target::Knob(_)))
            .count();
        let direct = editor
            .hits
            .iter()
            .filter(|hit| matches!(hit.t, Target::Horizontal(_, _)))
            .count();
        assert_eq!((knobs, direct), (4, 8));

        let hit =
            |editor: &Logic, id: &str| editor.hits.iter().find(|hit| hit.t.id() == id).unwrap().r;
        let threshold = hit(&editor, "high-threshold");
        let (x, y) = (threshold.cx(), threshold.cy());
        let before = params.v(10);
        editor.down(x, y, Btn::Left, Mods::default(), false);
        editor.delta(0., 25., Mods::default());
        assert_eq!(
            params.v(10),
            before,
            "the vertical axis leaves a horizontal control alone"
        );
        editor.delta(28., 0., Mods::default());
        editor.up(Btn::Left);
        assert!(params.v(10) > before);
        assert_eq!(params.v(6), -300, "dragging High leaves Low alone");
        editor.down(x, y, Btn::Middle, Mods::default(), false);
        assert_eq!(params.v(10), before);

        let trim = hit(&editor, "mid-gain");
        let acts = editor.down(trim.cx(), trim.cy(), Btn::Left, Mods::default(), true);
        assert!(
            acts.iter()
                .any(|act| matches!(act, Act::TypeIn(id, _, _) if id == "mid-gain"))
        );
        editor.typed("mid-gain", "+3.5 dB");
        assert_eq!(params.v(9), 35);
        let amount = hit(&editor, "downward");
        editor.wheel(amount.cx(), amount.cy(), -1., Mods::default());
        assert!(params.v(5) < 100);
    }

    #[test]
    fn ott_meters_distinguish_signal_reduction_and_boost() {
        let params = FxParams::new(&SPEC);
        let mut effect = Ott::default();
        for (amplitude, lifting) in [(0.01, true), (0.4, false)] {
            effect.prepare(48000., &params);
            for block in 0..96 {
                let mut left: [f32; 256] = std::array::from_fn(|i| {
                    let pos = (block * 256 + i) as f32;
                    amplitude * (pos * std::f32::consts::TAU * 650. / 48000.).sin()
                });
                let mut right = left.map(|sample| sample * 0.7);
                effect.audio(&mut left, &mut right, &params);
            }
            let mid = effect.meters.read(1);
            assert!(mid.level > -50.);
            if lifting {
                assert!(mid.boost > 3. && mid.reduction < 0.1);
            } else {
                assert!(mid.reduction > 10. && mid.reduction > mid.boost * 10.);
            }
        }
        effect.reset(&params);
        let mid = effect.meters.read(1);
        assert_eq!((mid.level, mid.reduction, mid.boost), (-60., 0., 0.));
    }
}
