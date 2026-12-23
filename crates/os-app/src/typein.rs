// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! "Enter value...": the value box of the knob and parameter menus. It is the playlist's inline text box
//! (`EditTarget::TypeIn`) drawn as FL's value box, reading the text in the knob's own unit or as a normalized value.
//!
// spec: ui/type-in-value.md

use crate::app::State;
use crate::knobs::KnobId;
use crate::playlist::EditTarget;

/// What a value box sets.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Target {
    SampleTempo(usize),
    Knob(KnobId),
    /// A mixer track's volume fader (0..1, the fader law; spec: ui/mixer.md §4).
    Fader(u16),
    /// A plugin parameter: hosted key, parameter index.
    Param(usize, usize),
    /// A mixer track's input latency (`true`) or output latency setting, typed in a unit (spec: audio/track-io.md
    /// §2.6).
    Latency(u16, bool, LatUnit),
    /// The mixer track box of the channel on rack row `.0`, typed as a track number, 0 or "Master" for the master (Lemon
    /// Studio's design: spec ui/type-in-value.md "AQUILA").
    RackTrack(usize),
    /// The mute LED of the channel on rack row `.0`: "On" (playing) or "Off" (muted) (Lemon Studio's design, as above).
    RackLed(usize),
    /// The wet (`true`) or dry level of member `.2` (its id) of the container in slot `.1` of mixer track `.0`, as a
    /// percent (Lemon Studio's design: `crate::container`).
    Member(u16, u8, u32, bool),
    /// Parameter `.3` of member `.2` (its id) of the container in slot `.1` of mixer track `.0`: a plugin parameter
    /// named by what a project keeps, for remote control links (`crate::params::link_target`).
    MemberParam(u16, u8, u32, usize),
    /// The project tempo, typed in BPM (10-522; spec: ui/tempo-menu.md).
    Tempo,
}

/// `t` as the session's own target (`os_session::typein::Target`): the same box. AQUILA's `SampleTempo` has no
/// session target (a sample's tempo is the interface's), `None`.
/// The session's knob for an interface knob: `None` for the ones only the interface has (`Varispeed`, `ChanPitch`, `Strip`).
fn knob_to_session(k: crate::knobs::KnobId) -> Option<os_session::knob_id::KnobId> {
    use crate::knobs::KnobId as A;
    use os_session::knob_id::KnobId as S;
    Some(match k {
        A::MasterVol => S::MasterVol,
        A::MasterPitch => S::MasterPitch,
        A::MixPan(t) => S::MixPan(t),
        A::MixSep(t) => S::MixSep(t),
        A::SlotMix(t, s) => S::SlotMix(t, s),
        A::Send(a, b) => S::Send(a, b),
        A::ChanVol(c) => S::ChanVol(c),
        A::ChanPan(c) => S::ChanPan(c),
        A::Swing => S::Swing,
        A::Eq(t, b, s) => S::Eq(t, b, s),
        A::MidiOut(i, k) => S::MidiOut(i, k),
        A::Member(t, s, id, w) => S::Member(t, s, id, w),
        _ => return None,
    })
}

/// The interface's knob for a session knob.
fn knob_from_session(k: os_session::knob_id::KnobId) -> crate::knobs::KnobId {
    use crate::knobs::KnobId as A;
    use os_session::knob_id::KnobId as S;
    match k {
        S::MasterVol => A::MasterVol,
        S::MasterPitch => A::MasterPitch,
        S::MixPan(t) => A::MixPan(t),
        S::MixSep(t) => A::MixSep(t),
        S::SlotMix(t, s) => A::SlotMix(t, s),
        S::Send(a, b) => A::Send(a, b),
        S::ChanVol(c) => A::ChanVol(c),
        S::ChanPan(c) => A::ChanPan(c),
        S::Swing => A::Swing,
        S::Eq(t, b, s) => A::Eq(t, b, s),
        S::MidiOut(i, k) => A::MidiOut(i, k),
        S::Member(t, s, id, w) => A::Member(t, s, id, w),
        _ => A::MasterVol,
    }
}

pub fn to_session(t: Target) -> Option<os_session::typein::Target> {
    use os_session::typein::Target as S;
    use os_session::typein::LatUnit as L;
    Some(match t {
        Target::SampleTempo(_) => return None,
        Target::Knob(k) => S::Knob(knob_to_session(k)?),
        Target::Fader(n) => S::Fader(n),
        Target::Param(key, i) => S::Param(key, i),
        Target::Latency(n, out, u) => S::Latency(n, out, match u { LatUnit::Ms => L::Ms, LatUnit::Samples => L::Samples, LatUnit::Beats => L::Beats }),
        Target::RackTrack(r) => S::RackTrack(r),
        Target::RackLed(r) => S::RackLed(r),
        Target::Member(m, k, id, w) => S::Member(m, k, id, w),
        Target::MemberParam(m, k, id, i) => S::MemberParam(m, k, id, i),
        Target::Tempo => S::Tempo,
    })
}

/// `t` as the interface's own target: every session target is one of AQUILA's.
pub fn from_session(t: os_session::typein::Target) -> Target {
    use os_session::typein::Target as S;
    use os_session::typein::LatUnit as L;
    match t {
        S::Knob(k) => Target::Knob(knob_from_session(k)),
        S::Fader(n) => Target::Fader(n),
        S::Param(key, i) => Target::Param(key, i),
        S::Latency(n, out, u) => Target::Latency(n, out, match u { L::Ms => LatUnit::Ms, L::Samples => LatUnit::Samples, L::Beats => LatUnit::Beats }),
        S::RackTrack(r) => Target::RackTrack(r),
        S::RackLed(r) => Target::RackLed(r),
        S::Member(m, k, id, w) => Target::Member(m, k, id, w),
        S::MemberParam(m, k, id, i) => Target::MemberParam(m, k, id, i),
        S::Tempo => Target::Tempo,
    }
}

/// A member's parameter as the hosted instance's (`Target::Param`), while its effect is loaded.
fn resolved(s: &State, t: Target) -> Option<Target> {
    match t {
        Target::MemberParam(m, k, id, i) => Some(Target::Param(crate::container::member_key(s, crate::container::place_key(m, k), id)?, i)),
        t => Some(t),
    }
}

/// The units a latency setting is typed in: Set in ms / samples / beats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LatUnit {
    Ms,
    Samples,
    Beats,
}

impl LatUnit {
    pub fn name(self) -> &'static str {
        match self {
            LatUnit::Ms => "ms",
            LatUnit::Samples => "samples",
            LatUnit::Beats => "beats",
        }
    }

    /// Milliseconds per unit: a sample at the device's rate (44.1 kHz with none open), a beat at the project's tempo.
    fn ms(self, s: &State) -> f64 {
        match self {
            LatUnit::Ms => 1.0,
            LatUnit::Samples => 1000.0 / f64::from(crate::device::rate().unwrap_or(44100).max(1)),
            LatUnit::Beats => 60000.0 / s.tempo.max(1.0),
        }
    }
}

/// The range a latency setting takes, in ms (OS).
pub const LATENCY_MAX_MS: f64 = 1000.0;

/// Clicks on the box's parts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TiAct {
    /// The field (does nothing: the box is modal).
    Field,
    /// A mode button: `true` = normalized ("A").
    Mode(bool),
    Accept,
    Close,
}

/// Box size and the corner offset from the mouse (spec §1, §2).
pub const W: f32 = 244.0;
pub const W_PLAIN: f32 = 202.0;
pub const H: f32 = 51.0;
const CORNER: f32 = 10.0;

/// How the value mode reads and writes a knob (spec §4, §6, §8).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Unit {
    /// "Centered", "30% right"; "left" is the negative side.
    Pan,
    /// "Original", "40% merged"; "separated" is the negative side.
    Sep,
    /// dB through the control's gain law.
    Db(Law),
    /// A percent of the knob (OS: swing, mix level).
    Percent,
    /// Master pitch: A4 in Hz.
    Hz,
    /// No value mode (plugin parameters, OS).
    Plain,
    /// A latency setting in its unit (no value mode).
    Latency,
    /// A rack row's mixer track box: "Master", "Bus 7" (no value mode).
    Track,
    /// A rack row's mute LED: "On" / "Off" (no value mode).
    Switch,
    /// The tempo in BPM (no value mode).
    Bpm,
}

/// The gain laws of the dB controls (spec: audio/gain-laws.md).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Law {
    Channel,
    Main,
    Fader,
    ConsolePreamp,
}

fn unit(t: Target) -> Unit {
    match t {
        Target::Knob(KnobId::ChanPan(_) | KnobId::MixPan(_)) => Unit::Pan,
        Target::Knob(KnobId::MixSep(_)) => Unit::Sep,
        Target::Knob(KnobId::ChanVol(_)) => Unit::Db(Law::Channel),
        Target::Knob(KnobId::MasterVol) => Unit::Db(Law::Main),
        Target::Knob(KnobId::ConsolePreamp(_) | KnobId::StandardPreamp(_)) => Unit::Db(Law::ConsolePreamp),
        Target::Knob(KnobId::Send(..)) | Target::Fader(_) => Unit::Db(Law::Fader),
        Target::Knob(KnobId::Swing | KnobId::SlotMix(..) | KnobId::Strip(..) | KnobId::Member(..)) | Target::Member(..) => Unit::Percent,
        Target::Knob(KnobId::MasterPitch) => Unit::Hz,
        // The equaliser's settings take the plain 0..1 position for now.
        Target::SampleTempo(_) | Target::Param(..) | Target::MemberParam(..) | Target::Knob(KnobId::Varispeed | KnobId::ChanPitch(_) | KnobId::Eq(..) | KnobId::Strum(_) | KnobId::Arp(_) | KnobId::PianoDlg(_) | KnobId::AutoLfo(..) | KnobId::MidiOut(..) | KnobId::NoteProp(_)) => Unit::Plain,
        Target::Latency(..) => Unit::Latency,
        Target::RackTrack(_) => Unit::Track,
        Target::RackLed(_) => Unit::Switch,
        Target::Tempo => Unit::Bpm,
    }
}

/// The value-mode button's label and its name in the hint ("Enter value as: <name>"), when the box has the two
/// mode buttons (spec §3).
pub fn mode_button(t: Target) -> Option<(&'static str, &'static str)> {
    match unit(t) {
        Unit::Pan | Unit::Sep => Some(("C", "Centered")),
        Unit::Db(_) => Some(("dB", "dB")),
        Unit::Percent => Some(("%", "%")),
        Unit::Hz | Unit::Plain | Unit::Latency | Unit::Track | Unit::Switch | Unit::Bpm => None,
    }
}

pub fn width(t: Target) -> f32 {
    if mode_button(t).is_some() { W } else { W_PLAIN }
}

/// The mode a box opens in: the remembered one, or the only one it has.
fn opening_norm(t: Target, remembered: bool) -> bool {
    match unit(t) {
        Unit::Hz | Unit::Latency | Unit::Track | Unit::Switch | Unit::Bpm => false,
        Unit::Plain => true,
        _ => remembered,
    }
}

/// The caption under the field (spec §6, §7).
pub fn caption(s: &State, t: Target) -> String {
    match t {
        Target::SampleTempo(_) => return "Source tempo (BPM, 20-400)".into(),
<<<<<<< HEAD
        Target::Knob(KnobId::MasterPitch) => "Master pitch (Hz)".into(),
        Target::Tempo => "Tempo (BPM)".into(),
        _ => format!("Value for {}", target_name(s, t)),
    }
}

/// What a target is called: "Bus 1 - Volume", "Channel volume", a plugin parameter's name (`crate::remote::label`
/// names the owner of every kind).
pub fn target_name(s: &State, t: Target) -> String {
    match t {
||||||| 1e1823b5
        Target::Knob(KnobId::MasterPitch) => return "Master pitch (Hz)".into(),
=======
        Target::Knob(KnobId::MasterPitch) => return "Master pitch (Hz)".into(),
        Target::Knob(KnobId::Varispeed) => return "Varispeed (0–1 or 220–880 Hz)".into(),
>>>>>>> ml-new
        Target::Knob(k @ (KnobId::MixPan(m) | KnobId::MixSep(m) | KnobId::SlotMix(m, _))) => {
            let label = if let KnobId::MixSep(_) = k { "Stereo separation".to_string() } else { knob_label(s, k) };
            format!("{} - {label}", crate::mixer::name(s, m))
        }
        Target::Knob(k) => knob_label(s, k),
        Target::Fader(m) => format!("{} - Volume", crate::mixer::name(s, m)),
        Target::Param(key, index) => crate::params::param_name(s, key, index).unwrap_or_else(|| format!("Parameter {}", index + 1)),
        Target::Latency(m, input, u) => format!("{} - {} latency ({})", crate::mixer::name(s, m), if input { "Input" } else { "Track" }, u.name()),
        Target::RackTrack(_) => "Target mixer track".into(),
        Target::SampleTempo(_) => "Source tempo".into(),
        Target::RackLed(_) => "Channel on / off".into(),
        Target::Tempo => "Tempo".into(),
        Target::Member(m, k, id, wet) => crate::container::level_name(s, m, k, id, wet),
        Target::MemberParam(.., i) => match resolved(s, t) {
            Some(p @ Target::Param(..)) => target_name(s, p),
            _ => format!("Parameter {}", i + 1),
        },
    }
}

/// The knob's hint text up to its colon ("Channel volume").
fn knob_label(s: &State, k: KnobId) -> String {
    let text = s.knob_text(k);
    text.split_once(':').map_or(text.clone(), |(a, _)| a.to_string())
}

/// The gain at position `n` (spec: audio/gain-laws.md).
fn gain(l: Law, n: f64) -> f64 {
    match l {
        Law::Main => f64::from(os_dsp::level::curve((n / 0.8) as f32)),
        Law::Fader => os_engine::laws::fader_gain(n),
        Law::ConsolePreamp => 10f64.powf((n - 0.5) * 48.0 / 20.0),
        Law::Channel => os_engine::laws::channel_gain(n),
    }
}

/// The position 0..1 whose gain is `g` (the laws rise monotonically), clamped to the knob's range.
fn position_for_gain(k: Law, g: f64) -> f64 {
    if g <= 0.0 {
        return 0.0;
    }
    if g >= gain(k, 1.0) {
        return 1.0;
    }
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..60 {
        let mid = (lo + hi) / 2.0;
        if gain(k, mid) < g { lo = mid } else { hi = mid }
    }
    (lo + hi) / 2.0
}

pub(crate) fn get(s: &State, t: Target) -> Option<f64> {
    match t {
        Target::SampleTempo(_) => Some(s.tempo),
        Target::Knob(k) => Some(f64::from(s.knob(k))),
        Target::Fader(m) => Some(crate::mixer::track(s, m)?.volume.unwrap_or(0.8)),
        Target::Param(key, index) => crate::params::edit_value(s, key, index),
        Target::Latency(m, input, _) => crate::mixer::track(s, m).map(|t| f64::from(if input { t.latency_in } else { t.latency_out })),
        Target::RackTrack(r) => s.project.channels.get(r).map(|c| f64::from(c.mixer_track)),
        Target::RackLed(r) => s.project.channels.get(r).map(|c| if c.enabled { 1.0 } else { 0.0 }),
        Target::Tempo => Some(s.tempo),
        Target::Member(m, k, id, wet) => crate::container::level(s, m, k, id, wet).map(f64::from),
        Target::MemberParam(..) => match resolved(s, t)? {
            p @ Target::Param(..) => get(s, p),
            _ => None,
        },
    }
}

pub(crate) fn set(s: &mut State, t: Target, v: f64) {
    let locked = match t {
        Target::Fader(track) => crate::mixer::locked(s, track),
        Target::Knob(id) => crate::mixer::locked_knob(s, id),
        Target::Param(key, _) => crate::mixer::locked_effect(s, key),
        _ => false,
    };
    if locked { s.message = Some(crate::mixer::LOCK_MESSAGE.into()); return; }
    match t {
        Target::SampleTempo(row) => s.sample_tempo_requests.push((row,(v*1000.).round() as u32)),
        Target::Knob(k) => {
            crate::history::knob(s, k, false);
            s.set_knob(k, v as f32);
            s.params.record_edits.push(t);
        }
        Target::Fader(m) => crate::control::knob_edit(s, crate::history::MIXER_VOLUME, crate::control::command::Region::Track(m), |s| {
            if let Some(t) = crate::mixer::track_mut(s, m) {
                t.volume = Some(v.clamp(0.0, 1.0));
                s.params.record_edits.push(Target::Fader(m));
                s.mixer.level_edits.insert(m);
            }
        }),
        Target::Param(key, index) => {
            let before = crate::params::edit_value(s, key, index);
            if crate::params::set_param_value(s, key, index, v) {
<<<<<<< HEAD
                crate::control::param_set(s, key, index, before, v);
||||||| 1e1823b5
                crate::history::param(s, key, index, before, v);
=======
                crate::plugin_modulation::base::set(s,key,index,v);
                crate::history::param(s, key, index, before, v);
>>>>>>> ml-new
                s.params.record_edits.push(t);
            } else {
                s.message = Some("The plugin did not take the value".into());
            }
        }
        // `v` is in the box's unit.
        Target::Latency(m, input, u) => crate::mixer::set_latency(s, m, input, (v * u.ms(s)).clamp(-LATENCY_MAX_MS, LATENCY_MAX_MS) as f32),
        // One undo step, as the box's own menu commands.
        Target::RackTrack(r) => {
            let track = v.round().clamp(0.0, f64::from(crate::mixer::max_insert(&s.project))) as u16;
            if s.project.channels.get(r).is_some_and(|c| c.mixer_track != track) {
                crate::control::edit(s, "Channel mixer track", crate::control::command::Region::Channel(r), |s| {
                    if let Some(c) = s.project.channels.get_mut(r) {
                        c.mixer_track = track;
                    }
                });
                s.piano.dirty = true;
            }
        }
        Target::RackLed(r) => {
            if s.project.channels.get(r).is_some_and(|c| c.enabled != (v >= 0.5)) {
                crate::rack::toggle_mute(s, r);
            }
        }
        Target::Member(m, k, id, wet) => crate::container::set_level(s, m, k, id, wet, v.clamp(0.0, 1.0) as f32),
        Target::MemberParam(..) => match resolved(s, t) {
            Some(p @ Target::Param(..)) => set(s, p, v),
            _ => s.message = Some("This effect is not loaded (its plugin was not found)".into()),
        },
        Target::Tempo => set_tempo(s, v),
    }
}

/// The tempo display's range in BPM.
pub(crate) const TEMPO_MIN: f64 = 10.0;
pub(crate) const TEMPO_MAX: f64 = 522.0;
/// A new project's tempo: the tempo menu's Set... ▸ Default.
pub(crate) const TEMPO_DEFAULT: f64 = 130.0;

/// Sets the project tempo to `bpm`, kept in the display's range and its thousandths, as one undo step named "Tempo" (as
/// a drag of the display): the tempo menu's typed value, Paste value, Set... and presets (spec: ui/tempo-menu.md).
pub(crate) fn set_tempo(s: &mut State, bpm: f64) {
    // AQUILA keeps the tempo in `State` (not the session's settings region), so the step is its own `Snap::Tempo`,
    // as `App::set_tempo` records it.
    let old = s.tempo;
    set_tempo_now(s, bpm);
    if s.tempo != old {
        crate::history::record(s, crate::control::command::TEMPO, crate::history::Snap::Tempo(old));
        crate::history::done_with(s);
    }
}

/// `set_tempo` without its undo step.
pub(crate) fn set_tempo_now(s: &mut State, bpm: f64) {
    let t = (bpm.clamp(TEMPO_MIN, TEMPO_MAX) * 1000.0).round() / 1000.0;
    if s.tempo != t {
        s.tempo = t;
        s.piano.dirty = true;
    }
}

/// The 0..1 position of a rack row's mixer track box, its LED or the tempo, for Copy value and Paste value (Lemon Studio's design):
/// the track over the highest insert, the LED 0 (off) or 1 (on). `None` for the other targets, which copy their knob.
pub(crate) fn position(s: &State, t: Target) -> Option<f64> {
    let v = get(s, t)?;
    match t {
        Target::RackTrack(_) => Some(v / f64::from(crate::mixer::max_insert(&s.project).max(1))),
        Target::RackLed(_) => Some(v),
        // The tempo's automation value: 10 BPM at 0, 522 at 1 (spec: ui/tempo-menu.md, 97.5 BPM copies as 17 %).
        Target::Tempo => Some(crate::playlist::tempo_value(v)),
        _ => None,
    }
}

/// The value (in the box's unit) of a rack row's mixer track box or LED at position `p` (0..1): the nearest track, or
/// the LED on from one half.
pub(crate) fn at_position(s: &State, t: Target, p: f64) -> f64 {
    let p = p.clamp(0.0, 1.0);
    match t {
        Target::RackTrack(_) => (p * f64::from(crate::mixer::max_insert(&s.project))).round(),
        Target::Tempo => TEMPO_MIN + p * (TEMPO_MAX - TEMPO_MIN),
        _ => if p >= 0.5 { 1.0 } else { 0.0 },
    }
}

/// Sets a rack row's mixer track box or LED to `v`, in the box's unit (its menu's Paste value and Set...).
pub(crate) fn set_value(s: &mut State, t: Target, v: f64) {
    set(s, t, v);
}

/// `v` with at most `places` decimals and no trailing zeros ("0.5", "1", "466.16376151809").
fn short(v: f64, places: usize) -> String {
    let t = format!("{v:.places$}");
    let t = if t.contains('.') { t.trim_end_matches('0').trim_end_matches('.') } else { &t };
    if t == "-0" { "0".into() } else { t.to_string() }
}

/// The field's text for the box's current value in a mode (spec §3, §6).
pub fn text(s: &State, t: Target, norm: bool) -> String {
    let n = get(s, t).unwrap_or(0.0);
    if let Target::Latency(_, _, u) = t {
        return short(n / u.ms(s), 4);
    }
    if norm {
        return short(n, 4);
    }
    let bipolar = (n - 0.5) * 2.0;
    match unit(t) {
        Unit::Pan => crate::knobs::pan_text(bipolar as f32),
        Unit::Sep => crate::mixer::sep_text(bipolar).trim_start_matches("Stereo separation: ").to_string(),
        Unit::Db(k) => {
            let g = gain(k, n);
            if g > 0.0 { format!("{:.1}dB", 20.0 * g.log10()) } else { "-INFdB".into() }
        }
        Unit::Percent => format!("{:.0}%", n * 100.0),
        Unit::Hz => short(440.0 * 2f64.powf(bipolar), 11),
        Unit::Track => crate::views::rack::insert_name(n as u16),
        Unit::Switch => if n >= 0.5 { "On" } else { "Off" }.into(),
        Unit::Bpm => short(n, 3),
        Unit::Plain | Unit::Latency => short(n, 4),
    }
}

/// A number, optionally ending in "%": (value, had the percent sign). Infinities and NaN are not numbers here.
fn number(word: &str) -> Option<(f64, bool)> {
    let w = word.trim();
    let (w, pct) = match w.strip_suffix('%') {
        Some(rest) => (rest.trim_end(), true),
        None => (w, false),
    };
    let v: f64 = w.parse().ok()?;
    v.is_finite().then_some((v, pct))
}

fn strip_suffix_ci<'a>(text: &'a str, suffix: &str) -> &'a str {
    let n = text.len();
    if n >= suffix.len() && text.is_char_boundary(n - suffix.len()) && text[n - suffix.len()..].eq_ignore_ascii_case(suffix) {
        text[..n - suffix.len()].trim_end()
    } else {
        text
    }
}

fn varispeed_tuning(text: &str) -> Option<u32> {
    let hz_text = strip_suffix_ci(text, "hz");
    if hz_text == text { return None; }
    let (hz, percent) = number(hz_text)?;
    if percent || !(220.0..=880.0).contains(&hz) { return None; }
    Some((hz * 1000.0).round() as u32)
}

/// The knob position (0..1) typed `text` asks for; `None` leaves the value as it is: empty or unreadable text
/// (spec §4, §5, §8; unreadable = unchanged is the OS choice).
pub fn parse(t: Target, norm: bool, text: &str) -> Option<f64> {
    let text = text.trim();
    if matches!(t,Target::SampleTempo(_)){return text.parse::<f64>().ok().filter(|v|v.is_finite() && (20.0..=400.0).contains(v));}
    if text.is_empty() {
        return None;
    }
    let u = unit(t);
    // A latency in its unit, with or without the unit's name after it.
    if let Target::Latency(_, _, lu) = t {
        return number(strip_suffix_ci(text, lu.name())).filter(|(_, pct)| !pct).map(|(v, _)| v);
    }
    if norm || u == Unit::Plain {
        // spec §5: up to 1 = the position, above 1 or with "%" = a percent.
        let (v, pct) = number(text)?;
        return Some(if pct || v > 1.0 { v / 100.0 } else { v }.clamp(0.0, 1.0));
    }
    match u {
        Unit::Pan | Unit::Sep => {
            let (zero, negative) = if u == Unit::Pan { (&["centered", "centred", "center", "centre"][..], "left") } else { (&["original"][..], "separated") };
            let mut words = text.split_whitespace();
            let first = words.next()?;
            if zero.iter().any(|z| first.eq_ignore_ascii_case(z)) {
                return Some(0.5);
            }
            let (v, _) = number(first)?;
            let v = if words.any(|w| w.eq_ignore_ascii_case(negative)) { -v.abs() } else { v };
            Some(0.5 + (v / 100.0).clamp(-1.0, 1.0) / 2.0)
        }
        Unit::Db(k) => {
            let t = strip_suffix_ci(text, "db");
            if t.eq_ignore_ascii_case("-inf") {
                return Some(0.0);
            }
            match number(t)? {
                (_, true) => None,
                (db, false) => Some(position_for_gain(k, 10f64.powf(db / 20.0))),
            }
        }
        Unit::Percent => number(text).map(|(v, _)| (v / 100.0).clamp(0.0, 1.0)),
        Unit::Hz => {
            let (hz, _) = number(strip_suffix_ci(text, "hz"))?;
            (hz > 0.0).then(|| 0.5 + (1200.0 * (hz / 440.0).log2()).clamp(-1200.0, 1200.0) / 2400.0)
        }
        // A track number, with or without "Bus" (or the original's "Insert") before it; "Master" or "M" is 0. Above the
        // last bus: the last.
        Unit::Track => {
            if text.eq_ignore_ascii_case("master") || text.eq_ignore_ascii_case("m") {
                return Some(0.0);
            }
            let prefixed = |p: &str| text.len() >= p.len() && text.is_char_boundary(p.len()) && text[..p.len()].eq_ignore_ascii_case(p);
            let t = if prefixed("insert") { &text[6..] } else if prefixed("bus") { &text[3..] } else { text };
            match number(t)? {
                (_, true) => None,
                (v, false) => Some(v.round().max(0.0)),
            }
        }
        // "On" / "Off" (also "unmute" / "mute", "muted"), or a number: on from 0.5 (from 50 with "%").
        Unit::Switch => {
            let w = text.to_ascii_lowercase();
            match w.as_str() {
                "on" | "unmute" | "unmuted" => Some(1.0),
                "off" | "mute" | "muted" => Some(0.0),
                _ => number(&w).map(|(v, pct)| if (if pct { v / 100.0 } else { v }) >= 0.5 { 1.0 } else { 0.0 }),
            }
        }
        // A number of BPM, with or without "BPM" after it; out of the range: its nearest end.
        Unit::Bpm => match number(strip_suffix_ci(text, "bpm"))? {
            (_, true) => None,
            (v, false) => Some(v.clamp(TEMPO_MIN, TEMPO_MAX)),
        },
        Unit::Plain | Unit::Latency => None,
    }
}

/// "Enter value...": the box at the mouse (spec §1), its field holding the value in the remembered mode.
pub fn open(s: &mut State, t: Target, mouse: (f32, f32)) {
    let norm = opening_norm(t, s.playlist.typein_norm);
    let w = width(t);
    let at = (
        (mouse.0 + CORNER - w).clamp(0.0, (s.screen.0 - w).max(0.0)),
        (mouse.1 + CORNER - H).clamp(0.0, (s.screen.1 - H).max(0.0)),
    );
    crate::playlist::start_edit(s, EditTarget::TypeIn(t, norm), at);
    if let Some(e) = s.playlist.edit.as_mut() {
        e.sel = true;
    }
}

/// Enter / ✓: set the value from the text and remember the mode (spec §3).
pub fn accept(s: &mut State, t: Target, norm: bool, typed: &str) {
    if t == Target::Knob(KnobId::Varispeed) {
        let value = typed.trim();
        if strip_suffix_ci(value, "hz") != value {
            if let Some(tuning) = varispeed_tuning(value) {
                if s.project.varispeed_tuning_millihz != Some(tuning) {
                    crate::history::knob(s, KnobId::Varispeed, false);
                    s.project.set_varispeed_tuning(tuning);
                    s.piano.dirty = true;
                }
            } else {
                s.message = Some("Enter a reference tuning between 220 and 880 Hz".into());
            }
            return;
        }
    }
    if mode_button(t).is_some() {
        s.playlist.typein_norm = norm;
    }
    // The field as it opened keeps the exact value (no rounding to the shown decimals, OS).
    if !matches!(t,Target::SampleTempo(_)) && typed.trim() == text(s, t, norm).trim() {
        return;
    }
    if let Some(v) = parse(t, norm, typed) {
        set(s, t, v);
    }
}

/// A click on the open box.
pub fn click(s: &mut State, a: TiAct) {
    match a {
        TiAct::Field => {}
        TiAct::Mode(norm) => {
            let Some(EditTarget::TypeIn(t, cur)) = s.playlist.edit.as_ref().map(|e| e.target) else { return };
            if cur != norm && mode_button(t).is_some() {
                let text = text(s, t, norm);
                if let Some(e) = s.playlist.edit.as_mut() {
                    e.target = EditTarget::TypeIn(t, norm);
                    e.text = text;
                    e.sel = true;
                }
            }
        }
        TiAct::Accept => crate::playlist::commit_edit(s),
        TiAct::Close => s.playlist.edit = None,
    }
}

/// Whether the open inline text box is a value box (it is modal, spec §1).
pub fn is_open(s: &State) -> bool {
    matches!(s.playlist.edit.as_ref().map(|e| e.target), Some(EditTarget::TypeIn(..)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varispeed_hz_entry_round_trips_exact_tuning_and_keeps_old_controls() {
        let mut app = crate::app::App::new(None);
        crate::prefs::set_check(&crate::prefs::UNDO_KNOB_TWEAKS, true);
        let target = Target::Knob(KnobId::Varispeed);
        accept(&mut app.state, target, true, "432.125 Hz");
        assert_eq!(app.state.project.varispeed_tuning_millihz, Some(432125));
        assert!((app.state.project.varispeed_ratio() - 432.125 / 440.0).abs() < 1e-12);
        let file = os_flp::project::create(&app.state.project).unwrap();
        let loaded = os_flp::project::load(&file).unwrap();
        assert_eq!(loaded.varispeed_tuning_millihz, Some(432125));
        assert_eq!(loaded.varispeed_ratio(), app.state.project.varispeed_ratio());
        assert!(app.state.knob_text(KnobId::Varispeed).contains("432.125 Hz"));
        accept(&mut app.state, target, true, "20 Hz");
        assert_eq!(app.state.project.varispeed_tuning_millihz, Some(432125));
        accept(&mut app.state, target, true, "0.625");
        assert_eq!(app.state.project.varispeed_cents, 300);
        assert_eq!(app.state.project.varispeed_tuning_millihz, None);
        assert_eq!(crate::history::undo(&mut app.state), Some("Varispeed"));
        assert_eq!(app.state.project.varispeed_tuning_millihz, Some(432125));
        assert_eq!(crate::history::redo(&mut app.state), Some("Varispeed"));
        assert_eq!(app.state.project.varispeed_cents, 300);
        assert_eq!(app.state.project.varispeed_tuning_millihz, None);
    }

    #[test]
    fn pan_words_and_numbers() {
        let t = Target::Knob(KnobId::ChanPan(0));
        let pan = |s: &str| parse(t, false, s).map(|v| ((v - 0.5) * 200.0).round() as i32);
        assert_eq!(pan("50"), Some(50));
        assert_eq!(pan("-25"), Some(-25));
        assert_eq!(pan("150"), Some(100));
        assert_eq!(pan("30%"), Some(30));
        assert_eq!(pan("25% left"), Some(-25));
        assert_eq!(pan("30 LEFT"), Some(-30));
        assert_eq!(pan("-30 right"), Some(-30));
        assert_eq!(pan("30 l"), Some(30));
        assert_eq!(pan("  -45  "), Some(-45));
        assert_eq!(pan("Centered"), Some(0));
        assert_eq!(pan("abc"), None);
        assert_eq!(pan("7abc"), None);
        assert_eq!(pan(""), None);
    }

    #[test]
    fn normalized_mode() {
        let t = Target::Knob(KnobId::ChanVol(0));
        assert_eq!(parse(t, true, "0.5"), Some(0.5));
        assert_eq!(parse(t, true, "75"), Some(0.75));
        assert_eq!(parse(t, true, "30%"), Some(0.3));
        assert_eq!(parse(t, true, "1"), Some(1.0));
        assert_eq!(parse(t, true, "1.5"), Some(0.015));
        assert_eq!(parse(t, true, "-0.5"), Some(0.0));
        assert_eq!(parse(t, true, "-6dB"), None);
    }

    #[test]
    fn decibels_and_hertz() {
        let t = Target::Knob(KnobId::ChanVol(0));
        let n = parse(t, false, "-6 dB").unwrap();
        assert!((20.0 * gain(Law::Channel, n).log10() + 6.0).abs() < 1e-6);
        assert_eq!(parse(t, false, "-6dB"), Some(n));
        assert_eq!(parse(t, false, "3 dB"), Some(1.0));
        assert_eq!(parse(t, false, "-inf"), Some(0.0));
        assert_eq!(parse(t, false, "50%"), None);
        let p = Target::Knob(KnobId::MasterPitch);
        let cents = |s: &str| parse(p, false, s).map(|v| ((v - 0.5) * 2400.0).round() as i32);
        assert_eq!(cents("466.16"), Some(100));
        assert_eq!(cents("880"), Some(1200));
        assert_eq!(cents("100"), Some(-1200));
        assert_eq!(cents("440 Hz"), Some(0));
        assert_eq!(short(466.16376151809, 11), "466.16376151809");
        assert_eq!(short(0.5, 4), "0.5");
        assert_eq!(short(1.0, 4), "1");
    }
}
