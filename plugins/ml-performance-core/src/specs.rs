// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use lemon_small_fx::{Card, Control, Mark, Setting, Spec};
pub static VOCAL: Spec = Spec {
    name: "ML Vocal Tune",
    word: "VOCAL TUNE",
    about: "ML Studio Vocal Tune. See included source notices.",
    settings: &[
        Setting {
            id: "amount",
            name: "Amount",
            range: (0, 1000),
            start: 750,
            magnet: None,
        },
        Setting {
            id: "key",
            name: "Key",
            range: (0, 11),
            start: 0,
            magnet: None,
        },
        Setting {
            id: "scale",
            name: "Scale",
            range: (0, 12),
            start: 0,
            magnet: None,
        },
        Setting {
            id: "voice",
            name: "Voice",
            range: (0, 1),
            start: 0,
            magnet: None,
        },
        Setting {
            id: "mix",
            name: "Mix",
            range: (0, 1000),
            start: 1000,
            magnet: None,
        },
        Setting {
            id: "output",
            name: "Output",
            range: (-240, 120),
            start: 0,
            magnet: None,
        },
    ],
    studio_settings: 6,
    version: None,
    any_version: false,
    fields: &[],
    tail: &[],
    size: crate::vocal_view::SIZE,
    cards: &[],
    controls: &[],
    display: None,
    mark: Mark { x: 18., y: 17., anchor: 0., stacked: false },
    hint: None,
    labels: &[],
    text: vocal_text,
    parse: vocal_parse,
    sound: |_, _| unreachable!(),
    rings: true,
    blank: None,
    locate: None,
};
fn vocal_text(k: usize, v: i32) -> String {
    match k {
        0 => format!("{:.1}%", v as f64 / 10.),
        1 => [
            "C", "C# / Db", "D", "D# / Eb", "E", "F", "F# / Gb", "G", "G# / Ab", "A", "A# / Bb",
            "B",
        ][v.clamp(0, 11) as usize]
            .into(),
        2 => [
            "Chromatic",
            "Major",
            "Minor",
            "Harmonic minor",
            "Melodic minor",
            "Major pentatonic",
            "Minor pentatonic",
            "Blues",
            "Dorian",
            "Phrygian",
            "Lydian",
            "Mixolydian",
            "Locrian",
        ][v.clamp(0, 12) as usize]
            .into(),
        3 => ["Low / mid", "High"][v.clamp(0, 1) as usize].into(),
        4 => format!("{:.1}%", v as f64 / 10.),
        5 => format!("{:+.1} dB", v as f64 / 10.),
        _ => String::new(),
    }
}
fn vocal_parse(k: usize, t: &str) -> Option<i32> {
    let t = t.trim();
    let v = match k {
        0 => (t.trim_end_matches('%').trim().parse::<f64>().ok()? * 10.).round() as i32,
        1 => [
            "C", "C# / Db", "D", "D# / Eb", "E", "F", "F# / Gb", "G", "G# / Ab", "A", "A# / Bb",
            "B",
        ]
        .iter()
        .position(|s| s.eq_ignore_ascii_case(t))? as i32,
        2 => [
            "Chromatic",
            "Major",
            "Minor",
            "Harmonic minor",
            "Melodic minor",
            "Major pentatonic",
            "Minor pentatonic",
            "Blues",
            "Dorian",
            "Phrygian",
            "Lydian",
            "Mixolydian",
            "Locrian",
        ]
        .iter()
        .position(|s| s.eq_ignore_ascii_case(t))? as i32,
        3 => ["Low / mid", "High"]
            .iter()
            .position(|s| s.eq_ignore_ascii_case(t))? as i32,
        4 => (t.trim_end_matches('%').trim().parse::<f64>().ok()? * 10.).round() as i32,
        5 => (t.trim_end_matches("dB").trim().parse::<f64>().ok()? * 10.).round() as i32,
        _ => return None,
    };
    let s = VOCAL.settings.get(k)?;
    Some(v.clamp(s.range.0, s.range.1))
}
const LEGACY_TIME: &[Setting] = &[
        Setting {
            id: "cycle",
            name: "Cycle",
            range: (0, 4),
            start: 4,
            magnet: None,
        },
        Setting {
            id: "mode",
            name: "Mode",
            range: (0, 1),
            start: 0,
            magnet: None,
        },
        Setting {
            id: "repeats",
            name: "Repeats",
            range: (2, 8),
            start: 4,
            magnet: None,
        },
        Setting {
            id: "smooth",
            name: "Smooth",
            range: (0, 1000),
            start: 100,
            magnet: None,
        },
        Setting {
            id: "mix",
            name: "Mix",
            range: (0, 1000),
            start: 1000,
            magnet: None,
        },
        Setting {
            id: "output",
            name: "Output",
            range: (-240, 120),
            start: 0,
            magnet: None,
        },
        Setting {
            id: "step0",
            name: "Step 1",
            range: (0, 1000),
            start: 1000,
            magnet: None,
        },
        Setting {
            id: "step1",
            name: "Step 2",
            range: (0, 1000),
            start: 0,
            magnet: None,
        },
        Setting {
            id: "step2",
            name: "Step 3",
            range: (0, 1000),
            start: 1000,
            magnet: None,
        },
        Setting {
            id: "step3",
            name: "Step 4",
            range: (0, 1000),
            start: 0,
            magnet: None,
        },
        Setting {
            id: "step4",
            name: "Step 5",
            range: (0, 1000),
            start: 1000,
            magnet: None,
        },
        Setting {
            id: "step5",
            name: "Step 6",
            range: (0, 1000),
            start: 0,
            magnet: None,
        },
        Setting {
            id: "step6",
            name: "Step 7",
            range: (0, 1000),
            start: 1000,
            magnet: None,
        },
        Setting {
            id: "step7",
            name: "Step 8",
            range: (0, 1000),
            start: 0,
            magnet: None,
        },
        Setting {
            id: "step8",
            name: "Step 9",
            range: (0, 1000),
            start: 1000,
            magnet: None,
        },
        Setting {
            id: "step9",
            name: "Step 10",
            range: (0, 1000),
            start: 0,
            magnet: None,
        },
        Setting {
            id: "step10",
            name: "Step 11",
            range: (0, 1000),
            start: 1000,
            magnet: None,
        },
        Setting {
            id: "step11",
            name: "Step 12",
            range: (0, 1000),
            start: 0,
            magnet: None,
        },
        Setting {
            id: "step12",
            name: "Step 13",
            range: (0, 1000),
            start: 1000,
            magnet: None,
        },
        Setting {
            id: "step13",
            name: "Step 14",
            range: (0, 1000),
            start: 0,
            magnet: None,
        },
        Setting {
            id: "step14",
            name: "Step 15",
            range: (0, 1000),
            start: 1000,
            magnet: None,
        },
        Setting {
            id: "step15",
            name: "Step 16",
            range: (0, 1000),
            start: 0,
            magnet: None,
        },
    ];
pub static TIME: Spec = Spec {
    name: "ML Time Shaper",
    word: "TIME SHAPER",
    about: "ML Studio Time Shaper. Includes adaptations from B.Oops and Tilr's TIME-12. See the included source notices.",
    settings: include!(concat!(env!("OUT_DIR"), "/time_settings.rs")),
    studio_settings: crate::time::RHYTHM_LANE + 1,
    version: None,
    any_version: false,
    fields: &[],
    tail: &[],
    size: crate::time_view::SIZE,
    cards: &[],
    controls: &[],
    display: None,
    mark: Mark {
        x: 744.,
        y: 460.,
        anchor: 1.,
        stacked: false,
    },
    hint: None,
    labels: &[],
    text: time_text,
    parse: time_parse,
    sound: |_, _| unreachable!(),
    rings: false,
    blank: None,
    locate: None,
};
fn time_text(k: usize, v: i32) -> String {
    use crate::time::*;
    match k {
        0 => ["1/16", "1/8", "1/4", "1/2", "4 beats"][v.clamp(0, 4) as usize].into(),
        1 => ["Gate", "Repeat"][v.clamp(0, 1) as usize].into(),
        2 | SEQUENCE => v.to_string(),
        5 => format!("{:+.1} dB", f64::from(v) / 10.),
        VOLUME_SLOT | TIME_SLOT => (v + 1).to_string(),
        24 => ["Linear", "Hold", "Smooth"][v.clamp(0, 2) as usize].into(),
        25 => if v == 0 { "Standard" } else { "2 bars" }.into(),
        CLOCK => if v == 0 { "Sync" } else { "Free" }.into(),
        RATE_HZ => format!("{:.2} Hz", f64::from(v) / 100.),
        TRIGGER => ["Run", "MIDI", "Audio"][v.clamp(0, 2) as usize].into(),
        ONE_SHOT => if v == 0 { "Loop" } else { "One shot" }.into(),
        INTERPOLATION => if v == 0 { "Linear" } else { "4-point" }.into(),
        PERFORMANCE => if v == 0 { "Steps" } else { "Performance" }.into(),
        PERFORMANCE_PAD | RHYTHM_LANE => (v + 1).to_string(),
        LAUNCH_SYNC => if v == 0 { "Immediate" } else { "Next bar" }.into(),
        _ => format!("{:.1}%", f64::from(v) / 10.),
    }
}
fn time_parse(k: usize, t: &str) -> Option<i32> {
    use crate::time::*;
    let t = t.trim();
    let setting = TIME.settings.get(k)?;
    let scaled = |unit: &str, scale: f64| {
        let v = t.trim_end_matches(unit).trim().parse::<f64>().ok()?;
        v.is_finite().then_some((v * scale).round() as i32)
    };
    let value = match k {
        0 | 1 | 24 | 25 | CLOCK | TRIGGER | ONE_SHOT | INTERPOLATION | PERFORMANCE | LAUNCH_SYNC => {
            (setting.range.0..=setting.range.1).find(|v| time_text(k, *v).eq_ignore_ascii_case(t))?
        }
        2 | SEQUENCE => t.parse().ok()?,
        VOLUME_SLOT | TIME_SLOT | PERFORMANCE_PAD | RHYTHM_LANE => t.parse::<i32>().ok()?.saturating_sub(1),
        5 => scaled("dB", 10.)?,
        RATE_HZ => scaled("Hz", 100.)?,
        _ => scaled("%", 10.)?,
    };
    Some(value.clamp(setting.range.0, setting.range.1))
}

pub static AMP: Spec = Spec {
    name: "ML Amp",
    word: "AMP",
    about: "ML Studio Amp. See included source notices.",
    settings: &[
        Setting {
            id: "input",
            name: "Input",
            range: (-240, 240),
            start: 0,
            magnet: None,
        },
        Setting {
            id: "output",
            name: "Output",
            range: (-600, 120),
            start: 0,
            magnet: None,
        },
        Setting {
            id: "mix",
            name: "Mix",
            range: (0, 1000),
            start: 1000,
            magnet: None,
        },
        Setting {
            id: "cab",
            name: "Cabinet",
            range: (0, 1),
            start: 1,
            magnet: None,
        },
    ],
    studio_settings: 4,
    version: None,
    any_version: false,
    fields: &[],
    tail: &[],
    size: (760, 398),
    cards: &[
        Card {
            x0: 8.0,
            x1: 186.0,
            y0: 28.0,
            y1: 153.0,
            heading: "INPUT",
        },
        Card {
            x0: 194.0,
            x1: 372.0,
            y0: 28.0,
            y1: 153.0,
            heading: "OUTPUT",
        },
        Card {
            x0: 380.0,
            x1: 558.0,
            y0: 28.0,
            y1: 153.0,
            heading: "MIX",
        },
        Card {
            x0: 566.0,
            x1: 744.0,
            y0: 28.0,
            y1: 153.0,
            heading: "CABINET",
        },
    ],
    controls: &[
        Control::Knob {
            id: "input",
            cx: 97.0,
            cy: 85.0,
            r: 24.,
            caption: "",
            bipolar: true,
        },
        Control::Knob {
            id: "output",
            cx: 283.0,
            cy: 85.0,
            r: 24.,
            caption: "",
            bipolar: true,
        },
        Control::Knob {
            id: "mix",
            cx: 469.0,
            cy: 85.0,
            r: 24.,
            caption: "",
            bipolar: false,
        },
        Control::Choice {
            id: "cab",
            x: 584.0,
            top: 66.0,
            names: &["Off", "On"],
        },
    ],
    display: None,
    mark: Mark {
        x: 744.,
        y: 380.,
        anchor: 1.,
        stacked: false,
    },
    hint: None,
    labels: &[],
    text: amp_text,
    parse: amp_parse,
    sound: |_, _| unreachable!(),
    rings: true,
    blank: None,
    locate: None,
};
fn amp_text(k: usize, v: i32) -> String {
    match k {
        0 => format!("{:+.1} dB", v as f64 / 10.),
        1 => format!("{:+.1} dB", v as f64 / 10.),
        2 => format!("{:.1}%", v as f64 / 10.),
        3 => ["Off", "On"][v.clamp(0, 1) as usize].into(),
        _ => String::new(),
    }
}
fn amp_parse(k: usize, t: &str) -> Option<i32> {
    let t = t.trim();
    let v = match k {
        0 => (t.trim_end_matches("dB").trim().parse::<f64>().ok()? * 10.).round() as i32,
        1 => (t.trim_end_matches("dB").trim().parse::<f64>().ok()? * 10.).round() as i32,
        2 => (t.trim_end_matches('%').trim().parse::<f64>().ok()? * 10.).round() as i32,
        3 => ["Off", "On"]
            .iter()
            .position(|s| s.eq_ignore_ascii_case(t))? as i32,
        _ => return None,
    };
    let s = AMP.settings.get(k)?;
    Some(v.clamp(s.range.0, s.range.1))
}
