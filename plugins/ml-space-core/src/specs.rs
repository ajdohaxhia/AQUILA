// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use lemon_small_fx::{Card, Control, Mark, Setting, Spec};
pub static CONVOLVER: Spec = Spec {
    name: "ML Space",
    word: "SPACE",
    about: "ML Studio Convolver. See included third-party notices.",
    settings: &[
        Setting {
            id: "mix",
            name: "Mix",
            range: (0, 1000),
            start: 250,
            magnet: None,
        },
        Setting {
            id: "predelay",
            name: "Pre-delay",
            range: (0, 2500),
            start: 0,
            magnet: None,
        },
        Setting {
            id: "lowcut",
            name: "Low cut",
            range: (0, 1000),
            start: 0,
            magnet: None,
        },
        Setting {
            id: "highcut",
            name: "High cut",
            range: (1000, 20000),
            start: 20000,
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
    studio_settings: 5,
    version: None,
    any_version: false,
    fields: &[],
    tail: &[],
    size: (640, 400),
    cards: &[
        Card {
            x0: 8.,
            x1: 126.,
            y0: 28.,
            y1: 152.,
            heading: "MIX",
        },
        Card {
            x0: 134.,
            x1: 252.,
            y0: 28.,
            y1: 152.,
            heading: "PRE-DELAY",
        },
        Card {
            x0: 260.,
            x1: 378.,
            y0: 28.,
            y1: 152.,
            heading: "LOW CUT",
        },
        Card {
            x0: 386.,
            x1: 504.,
            y0: 28.,
            y1: 152.,
            heading: "HIGH CUT",
        },
        Card {
            x0: 512.,
            x1: 630.,
            y0: 28.,
            y1: 152.,
            heading: "OUTPUT",
        },
    ],
    controls: &[
        Control::Knob {
            id: "mix",
            cx: 67.,
            cy: 85.,
            r: 24.,
            caption: "",
            bipolar: false,
        },
        Control::Knob {
            id: "predelay",
            cx: 193.,
            cy: 85.,
            r: 24.,
            caption: "",
            bipolar: false,
        },
        Control::Knob {
            id: "lowcut",
            cx: 319.,
            cy: 85.,
            r: 24.,
            caption: "",
            bipolar: false,
        },
        Control::Knob {
            id: "highcut",
            cx: 445.,
            cy: 85.,
            r: 24.,
            caption: "",
            bipolar: false,
        },
        Control::Knob {
            id: "output",
            cx: 571.,
            cy: 85.,
            r: 24.,
            caption: "",
            bipolar: true,
        },
    ],
    display: None,
    mark: Mark {
        x: 624.,
        y: 382.,
        anchor: 1.,
        stacked: false,
    },
    hint: None,
    labels: &[],
    text: convolver_text,
    parse: convolver_parse,
    sound: |_, _| unreachable!(),
    rings: true,
    blank: None,
    locate: None,
};
fn convolver_text(k: usize, v: i32) -> String {
    match k {
        0 => format!("{:.1}%", v as f64 / 10.),
        1 => format!("{:.1} ms", v as f64 / 10.),
        2 => {
            if v == 0 {
                "Off".into()
            } else {
                format!("{v} Hz")
            }
        }
        3 => {
            if v == 0 {
                "Off".into()
            } else {
                format!("{v} Hz")
            }
        }
        4 => format!("{:+.1} dB", v as f64 / 10.),
        _ => String::new(),
    }
}
fn convolver_parse(k: usize, s: &str) -> Option<i32> {
    if k == 2 && s.trim().eq_ignore_ascii_case("off") {
        return Some(0);
    }
    let v = s
        .trim()
        .split_whitespace()
        .next()?
        .trim_end_matches('%')
        .parse::<f64>()
        .ok()?;
    if !v.is_finite() {
        return None;
    }
    let scale = match k {
        0 | 1 | 4 => 10.,
        _ => 1.,
    };
    let setting = CONVOLVER.settings.get(k)?;
    Some(((v * scale).round() as i32).clamp(setting.range.0, setting.range.1))
}
const fn param(id: &'static str, name: &'static str, min: i32, max: i32, start: i32) -> Setting {
    Setting {
        id,
        name,
        range: (min, max),
        start,
        magnet: if min < 0 { Some(0) } else { None },
    }
}

pub static VOCODER: Spec = Spec {
    name: "ML Vocoder",
    word: "VOCODER",
    about: "ML Studio Vocoder. See included third-party notices.",
    settings: &[
        Setting {
            id: "carrier",
            name: "Carrier",
            range: (0, 1),
            start: 0,
            magnet: None,
        },
        Setting {
            id: "note",
            name: "Note",
            range: (24, 96),
            start: 48,
            magnet: None,
        },
        Setting {
            id: "bands",
            name: "Bands",
            range: (0, 1),
            start: 1,
            magnet: None,
        },
        Setting {
            id: "response",
            name: "Response",
            range: (50, 1000),
            start: 160,
            magnet: None,
        },
        Setting {
            id: "tone",
            name: "Resonance",
            range: (0, 1000),
            start: 550,
            magnet: None,
        },
        Setting {
            id: "shift",
            name: "Formant",
            range: (0, 1000),
            start: 667,
            magnet: None,
        },
        Setting {
            id: "sibilance",
            name: "Sibilance",
            range: (0, 1000),
            start: 250,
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
        param("engine", "Engine", 0, 2, 1),
        param("source", "Internal source", 0, 2, 0),
        param("resolution", "Studio bands", 0, 1, 0),
        param("attack", "Attack", 1, 150, 8),
        param("release", "Release", 5, 800, 120),
        param("formant", "Formant shift", -120, 120, 0),
        param("clarity", "Clarity", 0, 100, 35),
        param("width", "Width", 0, 200, 100),
        param("freeze", "Freeze", 0, 1, 0),
        param("wave", "Waveform", 0, 3, 0),
        param("unison", "Unison", 1, 5, 1),
        param("detune", "Detune", 0, 50, 12),
        param("sub", "Sub", 0, 100, 0),
        param("noise", "Noise", 0, 100, 0),
        param("chord", "Chord", 0, 17, 0),
        param("key", "Key", 0, 11, 0),
        param("scale", "Scale", 0, 4, 0),
        param("inv", "Inversion", 0, 2, 0),
        param("glide", "Glide", 0, 500, 0),
        param("drive", "Drive", 0, 100, 0),
        param("chorus", "Chorus", 0, 100, 0),
        param("delay", "Delay", 0, 100, 0),
        param("reverb", "Reverb", 0, 100, 0),
        param("bypass", "Bypass", 0, 1, 0),
        param("remap", "Band shift", -16, 16, 0),
        param("morph", "Wheel morph", 0, 100, 0),
        param("band1", "Band 1", -240, 120, 0),
        param("band2", "Band 2", -240, 120, 0),
        param("band3", "Band 3", -240, 120, 0),
        param("band4", "Band 4", -240, 120, 0),
        param("band5", "Band 5", -240, 120, 0),
        param("band6", "Band 6", -240, 120, 0),
        param("band7", "Band 7", -240, 120, 0),
        param("band8", "Band 8", -240, 120, 0),
        param("band9", "Band 9", -240, 120, 0),
        param("band10", "Band 10", -240, 120, 0),
        param("band11", "Band 11", -240, 120, 0),
        param("band12", "Band 12", -240, 120, 0),
        param("band13", "Band 13", -240, 120, 0),
        param("band14", "Band 14", -240, 120, 0),
        param("band15", "Band 15", -240, 120, 0),
        param("band16", "Band 16", -240, 120, 0),
        param("band17", "Band 17", -240, 120, 0),
        param("band18", "Band 18", -240, 120, 0),
        param("band19", "Band 19", -240, 120, 0),
        param("band20", "Band 20", -240, 120, 0),
        param("band21", "Band 21", -240, 120, 0),
        param("band22", "Band 22", -240, 120, 0),
        param("band23", "Band 23", -240, 120, 0),
        param("band24", "Band 24", -240, 120, 0),
        param("band25", "Band 25", -240, 120, 0),
        param("band26", "Band 26", -240, 120, 0),
        param("band27", "Band 27", -240, 120, 0),
        param("band28", "Band 28", -240, 120, 0),
        param("band29", "Band 29", -240, 120, 0),
        param("band30", "Band 30", -240, 120, 0),
        param("band31", "Band 31", -240, 120, 0),
        param("band32", "Band 32", -240, 120, 0),
    ],
    studio_settings: 67,
    version: None,
    any_version: false,
    fields: &[],
    tail: &[],
    size: (1008, 672),
    cards: &[],
    controls: &[],
    display: None,
    mark: Mark {
        x: 624.,
        y: 436.,
        anchor: 1.,
        stacked: false,
    },
    hint: None,
    labels: &[],
    text: vocoder_text,
    parse: vocoder_parse,
    sound: |_, _| unreachable!(),
    rings: true,
    blank: None,
    locate: None,
};
pub(crate) fn choices(k: usize) -> &'static [&'static str] {
    match k {
        9 => &["Classic", "Studio", "Spectral"],
        10 => &["Fixed", "MIDI", "Follow"],
        11 => &["32", "64"],
        17 | 32 => &["Off", "On"],
        18 => &["Saw", "Pulse", "Triangle", "Bright"],
        23 => &[
            "Off",
            "In-key triad",
            "In-key 7th",
            "Major",
            "Minor",
            "Diminished",
            "Augmented",
            "Sus 2",
            "Sus 4",
            "Major 7",
            "Minor 7",
            "Dominant 7",
            "Half-dim 7",
            "Add 9",
            "Minor add 9",
            "Major 9",
            "Minor 9",
            "Power fifth",
        ],
        24 => &[
            "C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B",
        ],
        25 => &["Major", "Minor", "Dorian", "Mixolydian", "Harm. minor"],
        26 => &["Root", "1st", "2nd"],
        _ => &[],
    }
}
fn vocoder_text(k: usize, v: i32) -> String {
    if let Some(name) = choices(k).get(v as usize) {
        return (*name).into();
    }
    match k {
        0 => {
            if v == 0 {
                "Internal".into()
            } else {
                "Sidechain".into()
            }
        }
        1 => format!(
            "{}{}",
            [
                "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"
            ][(v % 12) as usize],
            v / 12 - 1
        ),
        2 => {
            if v == 0 {
                "8".into()
            } else {
                "16".into()
            }
        }
        3 => format!("{:.1}%", v as f64 / 10.),
        4 => format!("{:.1}%", v as f64 / 10.),
        5 => format!("{:.1}%", v as f64 / 10.),
        6 => format!("{:.1}%", v as f64 / 10.),
        7 => format!("{:.1}%", v as f64 / 10.),
        8 | 35.. => format!("{:+.1} dB", v as f64 / 10.),
        12 | 13 | 27 => format!("{v} ms"),
        14 => format!("{:+.1} st", v as f32 / 10.),
        20 => format!("{v} ct"),
        15 | 16 | 21 | 22 | 28..=31 | 34 => format!("{v}%"),
        _ => v.to_string(),
    }
}
fn vocoder_parse(k: usize, s: &str) -> Option<i32> {
    if let Some(i) = choices(k)
        .iter()
        .position(|v| v.eq_ignore_ascii_case(s.trim()))
    {
        return Some(i as i32);
    }
    if k == 0 {
        return match s.trim().to_lowercase().as_str() {
            "internal" | "0" => Some(0),
            "sidechain" | "1" => Some(1),
            _ => None,
        };
    }
    if k == 2 {
        return match s.trim() {
            "8" => Some(0),
            "16" => Some(1),
            _ => None,
        };
    }
    if k == 1 {
        let upper = s.trim().to_uppercase();
        for n in 24..=96 {
            if vocoder_text(1, n) == upper {
                return Some(n);
            }
        }
    }
    let v = s
        .trim()
        .split_whitespace()
        .next()?
        .trim_end_matches('%')
        .parse::<f64>()
        .ok()?;
    if !v.is_finite() {
        return None;
    }
    let scale = match k {
        3..=8 | 14 | 35.. => 10.,
        _ => 1.,
    };
    let setting = VOCODER.settings.get(k)?;
    Some(((v * scale).round() as i32).clamp(setting.range.0, setting.range.1))
}
