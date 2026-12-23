// SPDX-License-Identifier: GPL-3.0-or-later
//! Tempo-synced modulation for the native ML MIDI Out instrument.
use crate::{
    app::State,
    params::PCmd,
    playlist::{Cmd, Mark, PItem},
};
use os_engine::instrument::TransportInfo;
use os_host::ParamInfo;

pub(crate) const VISIBILITY: &str = "visible_midi-out-tempo-lfo";
pub(super) const PARAMS: usize = 6;
const ENABLED: usize = 1;
const CC: usize = 2;
const SPEED: usize = 3;
const DELAY: usize = 4;
const DEPTH: usize = 5;
// Channel mode messages (120–127) are commands, not continuous controllers.
const LAST_CC: u8 = 119;
const SPEEDS: [(&str, f64); 10] = [
    ("4 whole notes", 16.),
    ("2 whole notes", 8.),
    ("Whole note", 4.),
    ("Half note", 2.),
    ("Quarter note", 1.),
    ("Eighth note", 0.5),
    ("Eighth-note triplet", 1. / 3.),
    ("Sixteenth note", 0.25),
    ("Sixteenth-note triplet", 1. / 6.),
    ("Thirty-second note", 0.125),
];
const DELAYS: [(&str, f64); 8] = [
    ("Off", 0.),
    ("¼ beat", 0.25),
    ("½ beat", 0.5),
    ("1 beat", 1.),
    ("2 beats", 2.),
    ("4 beats", 4.),
    ("8 beats", 8.),
    ("16 beats", 16.),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Settings {
    enabled: bool,
    cc: u8,
    speed: u8,
    delay: u8,
    depth: u8,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: false,
            cc: 1,
            speed: 4,
            delay: 0,
            depth: 100,
        }
    }
}

impl Settings {
    pub(super) fn save(self, channel: u8) -> Vec<u8> {
        if self == Self::default() {
            vec![1, channel]
        } else {
            vec![
                2,
                channel,
                u8::from(self.enabled),
                self.cc,
                self.speed,
                self.delay,
                self.depth,
            ]
        }
    }

    pub(super) fn load(state: &[u8]) -> Option<(u8, Self)> {
        match *state {
            [1, channel @ 0..=15] => Some((channel, Self::default())),
            [
                2,
                channel @ 0..=15,
                enabled @ 0..=1,
                cc @ 0..=LAST_CC,
                speed,
                delay,
                depth @ 0..=100,
            ] if usize::from(speed) < SPEEDS.len() && usize::from(delay) < DELAYS.len() => Some((
                channel,
                Self {
                    enabled: enabled != 0,
                    cc,
                    speed,
                    delay,
                    depth,
                },
            )),
            _ => None,
        }
    }

    pub(super) fn value(self, index: usize) -> Option<f64> {
        let value = match index {
            ENABLED => u8::from(self.enabled),
            CC => self.cc,
            SPEED => self.speed,
            DELAY => self.delay,
            DEPTH => self.depth,
            _ => return None,
        };
        Some(normalized(index, value))
    }

    pub(super) fn set(&mut self, index: usize, value: f64) -> bool {
        let value = plain(index, value);
        match index {
            ENABLED => self.enabled = value != 0,
            CC => self.cc = value,
            SPEED => self.speed = value,
            DELAY => self.delay = value,
            DEPTH => self.depth = value,
            _ => return false,
        }
        true
    }
}

fn steps(index: usize) -> u8 {
    match index {
        ENABLED => 1,
        CC => LAST_CC,
        SPEED => SPEEDS.len() as u8 - 1,
        DELAY => DELAYS.len() as u8 - 1,
        DEPTH => 100,
        _ => 1,
    }
}

fn normalized(index: usize, value: u8) -> f64 {
    f64::from(value) / f64::from(steps(index))
}

fn plain(index: usize, value: f64) -> u8 {
    (value.clamp(0.0, 1.0) * f64::from(steps(index))).round() as u8
}

pub(super) fn param_info(index: usize) -> Option<ParamInfo> {
    let name = match index {
        ENABLED => "Enabled",
        CC => "Controller",
        SPEED => "Speed",
        DELAY => "Delay",
        DEPTH => "Depth",
        _ => return None,
    };
    Some(ParamInfo {
        id: index as u32,
        name: name.into(),
        group: "Tempo-synced LFO".into(),
        unit: String::new(),
        min: 0.,
        max: f64::from(steps(index)),
        default: Settings::default().value(index)?,
        steps: steps(index).into(),
        automatable: false,
        read_only: false,
        hidden: false,
        bypass: false,
        enumerated: index != DEPTH,
    })
}

pub(super) fn param_text(index: usize, value: f64) -> Option<String> {
    let value = plain(index, value);
    Some(match index {
        ENABLED => {
            if value == 0 {
                "Off".into()
            } else {
                "On".into()
            }
        }
        CC if value == 1 => "CC1 Modulation".into(),
        CC => format!("CC {value}"),
        SPEED => SPEEDS[usize::from(value)].0.into(),
        DELAY => DELAYS[usize::from(value)].0.into(),
        DEPTH => format!("{value}%"),
        _ => return None,
    })
}

pub(super) fn menu(s: &State, row: usize) -> PItem {
    let value = |index| {
        crate::params::param_value(s, row, index)
            .or_else(|| Settings::default().value(index))
            .unwrap_or_default()
    };
    let item = |index, option| {
        let v = normalized(index, option);
        PItem::new(
            param_text(index, v).unwrap_or_default(),
            Cmd::Param(PCmd::Set(row, index, v)),
        )
        .mark(Mark::Radio((value(index) - v).abs() < 1e-6))
    };
    let sub = |label, index, choices| {
        PItem::sub(
            format!(
                "{label} · {}",
                param_text(index, value(index)).unwrap_or_default()
            ),
            choices,
        )
    };
    let controllers = (0..=LAST_CC)
        .step_by(16)
        .map(|from| {
            let to = (from + 15).min(LAST_CC);
            PItem::sub(
                format!("CC {from}–{to}"),
                (from..=to).map(|cc| item(CC, cc)).collect(),
            )
        })
        .collect();
    let enabled = value(ENABLED) >= 0.5;
    PItem::sub(
        "Tempo-synced LFO",
        vec![
            PItem::new(
                "Enabled",
                Cmd::Param(PCmd::Set(row, ENABLED, if enabled { 0. } else { 1. })),
            )
            .mark(Mark::Check(enabled)),
            sub("Controller", CC, controllers),
            sub(
                "Speed",
                SPEED,
                (0..=steps(SPEED)).map(|k| item(SPEED, k)).collect(),
            ),
            sub(
                "Delay",
                DELAY,
                (0..=steps(DELAY)).map(|k| item(DELAY, k)).collect(),
            ),
            sub(
                "Depth",
                DEPTH,
                (0..=100).step_by(5).map(|k| item(DEPTH, k)).collect(),
            ),
        ],
    )
}

#[derive(Default)]
pub(super) struct Playback {
    pub(super) transport: Option<TransportInfo>,
    last: Option<(u8, u8)>,
    next_frame: u64,
    previous_end: Option<u64>,
}

impl Playback {
    pub(super) fn refresh(&mut self) {
        self.previous_end = None;
    }

    pub(super) fn release(&mut self) -> Option<u8> {
        self.refresh();
        self.last
            .take()
            .and_then(|(cc, value)| (value != 0).then_some(cc))
    }

    pub(super) fn process(
        &mut self,
        settings: Settings,
        rate: u32,
        frames: usize,
        mut send: impl FnMut(u32, u8, u8),
    ) {
        if frames == 0 {
            return;
        }
        let section = self
            .transport
            .take()
            .filter(|info| info.playing && settings.enabled && settings.depth != 0);
        let Some(info) = section else {
            if let Some(cc) = self.release() {
                send(0, cc, 0);
            }
            return;
        };
        if self.last.is_some_and(|(cc, _)| cc != settings.cc)
            && let Some(cc) = self.release()
        {
            send(0, cc, 0);
        }
        let end = info.frame.saturating_add(frames as u64);
        if self.previous_end != Some(info.frame) {
            self.next_frame = info.frame;
            self.last = None;
        }
        self.previous_end = Some(end);
        let period = SPEEDS[usize::from(settings.speed)].1;
        let delay = DELAYS[usize::from(settings.delay)].1;
        let origin = info.looping.map_or(0.0, |(start, _)| start);
        let frames_per_beat = info.frames_per_beat(rate.max(1));
        let depth = f64::from(settings.depth) * 1.27;
        // Up to 200 controller updates a second, without resending the same quantized MIDI value.
        let interval = u64::from((rate / 200).max(1));
        while self.next_frame < end {
            let offset = self.next_frame - info.frame;
            let beat = info.beats + offset as f64 / frames_per_beat - origin - delay;
            let phase = (beat.max(0.) / period).fract() * std::f64::consts::TAU;
            let value = (depth * 0.5 * (1.0 - phase.cos())).round() as u8;
            if self.last != Some((settings.cc, value)) {
                send(offset as u32, settings.cc, value);
                self.last = Some((settings.cc, value));
            }
            self.next_frame = self.next_frame.saturating_add(interval);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn midi_out_lfo_delay_and_tempo_change_preserve_grid_phase() {
        let settings = Settings {
            enabled: true,
            delay: 3,
            depth: 50,
            ..Settings::default()
        };
        let info = TransportInfo {
            playing: true,
            tempo: 120.,
            frame: 0,
            beats: 0.,
            bar_start: 0.,
            bar: 0,
            numerator: 4,
            denominator: 4,
            looping: None,
        };
        let mut clock = Playback::default();
        let mut send = |clock: &mut Playback, info, frames| {
            clock.transport = Some(info);
            let mut cc = Vec::new();
            clock.process(settings, 48000, frames, |offset, number, value| {
                cc.push((offset, number, value))
            });
            cc
        };
        assert_eq!(send(&mut clock, info, 24000), [(0, 1, 0)]);
        let faster = send(
            &mut clock,
            TransportInfo {
                frame: 24000,
                beats: 1.0,
                ..info
            },
            6000,
        );
        assert!(faster.last().is_some_and(|&(_, _, v)| v >= 27 && v < 32));
        let slower = send(
            &mut clock,
            TransportInfo {
                frame: 30000,
                beats: 1.25,
                tempo: 60.,
                ..info
            },
            12001,
        );
        assert!(
            !slower
                .iter()
                .any(|&(offset, _, value)| offset < 1000 && value > 37)
        );
        assert_eq!(
            slower.last().map(|&(_, cc, value)| (cc, value)),
            Some((1, 64))
        );
        let stopped = send(
            &mut clock,
            TransportInfo {
                playing: false,
                ..info
            },
            500,
        );
        assert_eq!(stopped, [(0, 1, 0)]);
        assert!(
            send(
                &mut clock,
                TransportInfo {
                    playing: false,
                    ..info
                },
                500
            )
            .is_empty()
        );
        let looped = TransportInfo {
            frame: 144000,
            beats: 6.,
            looping: Some((6., 10.)),
            ..info
        };
        assert_eq!(send(&mut clock, looped, 12000), [(0, 1, 0)]);
    }
}
