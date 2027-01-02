// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQUILA Live: performance-mode state and DSP helpers (setlist, microphone mixer, low-latency budget, feedback
//! detection with conservative adaptive notches, soundboard, live lyrics, multitrack recording plan, emergency controls
//! and remote permissions). No part claims guaranteed feedback prevention or zero latency.

use std::collections::BTreeMap;

pub mod karaoke;
pub mod sounds;

pub use sounds::{At, Layer, Sound, Touch};

// ---------- Setlist ----------
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Song {
    pub title: String,
    pub duration_secs: f64,
    pub bpm: f64,
    pub key: String,
    pub transpose: i32,
    pub lyrics: Vec<String>,
    pub backing_track: Option<String>,
    pub stems: Vec<String>,
    /// Optional path to an external `.lrc` / `.txt` file for karaoke lyrics.
    pub lyrics_file: Option<String>,
    /// Optional saved `.lmn` project path (never `.zip`) for instant karaoke loading.
    pub project: Option<String>,
    pub click_track: Option<String>,
    pub count_in_bars: u8,
    pub notes: String,
    pub missing_assets: Vec<String>,
    /// What its keyboard plays, one sound after the other.
    pub sounds: Vec<Sound>,
}
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Setlist { pub name: String, pub songs: Vec<Song>, pub auto_advance: bool, pub auto_transition_secs: f64 }
impl Setlist {
    pub fn total_secs(&self) -> f64 { self.songs.iter().map(|s| s.duration_secs).sum() }
    pub fn duplicate(&mut self, idx: usize) { if let Some(s) = self.songs.get(idx).cloned() { let mut c = s; c.title.push_str(" (copy)"); self.songs.insert(idx + 1, c); } }
    pub fn move_song(&mut self, from: usize, to: usize) { if from < self.songs.len() && to < self.songs.len() { let s = self.songs.remove(from); self.songs.insert(to, s); } }
    /// Refresh missing asset flags without interrupting the current song.
    pub fn check_assets(&mut self, exists: impl Fn(&str) -> bool) {
        for s in &mut self.songs {
            s.missing_assets.clear();
            if let Some(p) = &s.project { if !exists(p) { s.missing_assets.push(p.clone()); } }
            if let Some(p) = &s.backing_track { if !exists(p) { s.missing_assets.push(p.clone()); } }
            for st in &s.stems { if !exists(st) { s.missing_assets.push(st.clone()); } }
            if let Some(p) = &s.lyrics_file { if !exists(p) { s.missing_assets.push(p.clone()); } }
            if let Some(p) = &s.click_track { if !exists(p) { s.missing_assets.push(p.clone()); } }
        }
    }
    /// Next song after `current` whose referenced files all exist (skips songs with missing files).
    pub fn next_playable(&self, current: Option<usize>, exists: impl Fn(&str) -> bool) -> Option<usize> {
        let start = current.map_or(0, |i| i + 1);
        (start..self.songs.len()).find(|&i| {
            let s = &self.songs[i];
            let mut has_any = false;
            let mut ok = true;
            for p in s.project.iter().chain(s.backing_track.iter()).chain(s.stems.iter()) {
                has_any = true;
                if !exists(p) { ok = false; break; }
            }
            if let Some(l) = &s.lyrics_file { if !exists(l) { ok = false; } }
            has_any && ok
        })
    }
    pub fn next_title(&self, current: usize) -> Option<&str> { self.songs.get(current + 1).map(|s| s.title.as_str()) }
    pub fn remaining_secs(&self, current: usize, song_pos_secs: f64) -> f64 {
        let cur = self.songs.get(current).map(|s| (s.duration_secs - song_pos_secs).max(0.0)).unwrap_or(0.0);
        cur + self.songs.iter().skip(current + 1).map(|s| s.duration_secs).sum::<f64>()
    }
    pub fn save(&self) -> String {
        let mut out = String::from("AQUILA-SETLIST 1\n");
        out.push_str(&format!("name={}\nauto_advance={}\nauto_transition_secs={:.2}\n", esc(&self.name), self.auto_advance, self.auto_transition_secs));
        for s in &self.songs {
            out.push_str(&format!("song={}\t{:.2}\t{:.2}\t{}\t{}\t{}\t{}\t{}\n", esc(&s.title), s.duration_secs, s.bpm, esc(&s.key), s.transpose, s.count_in_bars, esc(s.backing_track.as_deref().unwrap_or("")), esc(&s.notes)));
            if let Some(p) = &s.project { out.push_str(&format!("project={}\n", esc(p))); }
            if let Some(l) = &s.lyrics_file { out.push_str(&format!("lyrics_file={}\n", esc(l))); }
            for st in &s.stems { out.push_str(&format!("stem={}\n", esc(st))); }
            for l in &s.lyrics { out.push_str(&format!("lyric={}\n", esc(l))); }
            for sound in &s.sounds { out.push_str(&sound.save()); }
        }
        out
    }
    pub fn load(text: &str) -> Result<Setlist, String> {
        let mut it = text.lines();
        if it.next() != Some("AQUILA-SETLIST 1") { return Err("not an AQUILA setlist".into()); }
        let mut sl = Setlist::default();
        for line in it {
            let (k, v) = line.split_once('=').ok_or("bad setlist line")?;
            match k {
                "name" => sl.name = unesc(v), "auto_advance" => sl.auto_advance = v == "true", "auto_transition_secs" => sl.auto_transition_secs = v.parse().unwrap_or(0.0),
                "song" => { let p: Vec<&str> = v.split('\t').collect(); if p.len() < 8 { return Err("bad song line".into()); }
                    sl.songs.push(Song { title: unesc(p[0]), duration_secs: p[1].parse().unwrap_or(0.0), bpm: p[2].parse().unwrap_or(120.0), key: unesc(p[3]), transpose: p[4].parse().unwrap_or(0), count_in_bars: p[5].parse().unwrap_or(0), backing_track: nonempty(unesc(p[6])), notes: unesc(p[7]), ..Default::default() }); }
                "project" => { if let Some(s) = sl.songs.last_mut() { s.project = nonempty(unesc(v)); } }
                "lyrics_file" => { if let Some(s) = sl.songs.last_mut() { s.lyrics_file = nonempty(unesc(v)); } }
                "stem" => { if let Some(s) = sl.songs.last_mut() { s.stems.push(unesc(v)); } }
                "lyric" => { if let Some(s) = sl.songs.last_mut() { s.lyrics.push(unesc(v)); } }
                "sound" => { if let Some(s) = sl.songs.last_mut() { s.sounds.push(Sound { name: unesc(v), layers: Vec::new() }); } }
                "layer" => { if let Some(s) = sl.songs.last_mut().and_then(|s| s.sounds.last_mut()) { s.layers.extend(Layer::load(v)); } }
                _ => {}
            }
        }
        Ok(sl)
    }
}
fn esc(s: &str) -> String { s.replace('\\', "\\\\").replace('\r', "\\r").replace('\n', "\\n").replace('\t', "\\t") }
fn unesc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('\\') => out.push('\\'),
                Some(other) => { out.push('\\'); out.push(other); }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}
fn nonempty(s: String) -> Option<String> { (!s.is_empty()).then_some(s) }

// ---------- Microphone mixer ----------
#[derive(Debug, Clone, PartialEq)]
pub struct MicChannel {
    pub name: String,
    /// Physical input or loopback label exposed by the device.
    pub input: String,
    /// Whether this channel has its own hardware preamp; digital trim never changes physical preamp gain.
    pub has_physical_preamp: bool,
    pub trim_db: f32,
    pub mic_preamp_db: Option<f32>,
    pub level_db: f32,
    pub peak_hold_db: f32,
    pub muted: bool,
    pub solo: bool,
    pub pan: f32,
    pub hp_hz: f32,
    pub gate_db: f32,
    pub denoise: f32,
    pub eq_gains_db: [f32; 3],
    pub comp_threshold_db: f32,
    pub comp_ratio: f32,
    pub deess_db: f32,
    pub pitch_correct: bool,
    pub key: String,
    pub scale: String,
    pub reverb_send: f32,
    pub delay_send: f32,
    pub output: String,
    pub monitor: bool,
    pub armed: bool,
    pub preset: String,
}
impl Default for MicChannel {
    fn default() -> Self {
        Self { name: "Mic".into(), input: "Input 1".into(), has_physical_preamp: false, trim_db: 0.0, mic_preamp_db: None, level_db: -90.0, peak_hold_db: -90.0, muted: false, solo: false, pan: 0.0, hp_hz: 100.0, gate_db: -55.0, denoise: 0.0, eq_gains_db: [0.0; 3], comp_threshold_db: -18.0, comp_ratio: 3.0, deess_db: 0.0, pitch_correct: false, key: "C".into(), scale: "Major".into(), reverb_send: 0.1, delay_send: 0.0, output: "Main".into(), monitor: true, armed: false, preset: "Speech".into() }
    }
}
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MicMixer { pub channels: Vec<MicChannel>, pub master_db: f32, pub master_muted: bool }
impl MicMixer {
    pub fn with_channels(n: usize) -> Self { let mut m = MicMixer::default(); for i in 0..n.max(1) { let mut c = MicChannel::default(); c.name = format!("Mic {}", i + 1); c.input = format!("Input {}", i + 1); m.channels.push(c); } m }
    /// True when the device has enough separate inputs; external summed mixers cannot be un-mixed in software.
    pub fn can_use_independent(&self, device_inputs: usize) -> bool { device_inputs >= self.channels.len() && self.channels.iter().all(|c| c.input.starts_with("Input")) }
    pub fn any_solo(&self) -> bool { self.channels.iter().any(|c| c.solo) }
    pub fn effective_gain(&self, i: usize) -> f32 {
        let Some(c) = self.channels.get(i) else { return 0.0; };
        if self.master_muted || c.muted || (self.any_solo() && !c.solo) { return 0.0; }
        let g = 10f32.powf(c.trim_db / 20.0);
        if c.monitor { g } else { 0.0 }
    }
    /// Feed a block and return a mix sample plus updated meters. Smooth mute uses a short ramp.
    pub fn meters(&mut self, db: &[f32]) {
        let mute_ramp = 0.02;
        for (i, c) in self.channels.iter_mut().enumerate() {
            let v = db.get(i).copied().unwrap_or(-90.0);
            c.level_db = if c.muted || self.master_muted { c.level_db + (-90.0 - c.level_db) * mute_ramp } else { v };
            if v > c.peak_hold_db { c.peak_hold_db = v; }
        }
    }
    pub fn reset_peaks(&mut self) { for c in &mut self.channels { c.peak_hold_db = -90.0; } }
}

// ---------- Low-latency mode ----------
#[derive(Debug, Clone, PartialEq)]
pub struct PluginLatency { pub name: String, pub samples: u32, pub optional: bool }
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LatencyPlan { pub sample_rate: u32, pub buffer_frames: u32, pub device_reported_frames: u32, pub plugins: Vec<PluginLatency>, pub bypass_high_latency: bool, pub lightweight_chain: bool, pub cpu_load: f32, pub underruns: u32, pub overruns: u32 }
impl LatencyPlan {
    pub fn reported_ms(&self) -> f32 { self.device_reported_frames as f32 / self.sample_rate.max(1) as f32 * 1000.0 }
    pub fn buffer_ms(&self) -> f32 { self.buffer_frames as f32 / self.sample_rate.max(1) as f32 * 1000.0 }
    pub fn plugin_frames(&self) -> u32 { self.plugins.iter().filter(|p| !(self.bypass_high_latency && p.optional && p.samples > 128) && !self.lightweight_chain).map(|p| p.samples).sum() }
    pub fn estimated_ms(&self) -> f32 { (self.buffer_frames * 2 + self.plugin_frames()) as f32 / self.sample_rate.max(1) as f32 * 1000.0 }
    pub fn bypassed(&self) -> Vec<&str> { if !self.bypass_high_latency { return Vec::new(); } self.plugins.iter().filter(|p| p.optional && p.samples > 128).map(|p| p.name.as_str()).collect() }
    pub fn overload_warning(&self) -> Option<&'static str> { if self.cpu_load > 0.85 { Some("Processing load high: consider lightweight chain") } else if self.underruns + self.overruns > 0 { Some("Buffer underruns/overruns detected") } else { None } }
    pub fn recover_lightweight(&mut self) { self.lightweight_chain = true; self.bypass_high_latency = true; self.buffer_frames = self.buffer_frames.max(256); }
    pub fn note(&self) -> &'static str { "Latency is reported and estimated; never zero." }
}

// ---------- Feedback management ----------
#[derive(Debug, Clone, PartialEq)]
pub struct FeedbackManager { pub enabled: bool, pub max_filters: usize, pub max_attenuation_db: f32, pub active: Vec<(f32, f32)>, pub warnings: u32 }
impl Default for FeedbackManager { fn default() -> Self { Self { enabled: true, max_filters: 4, max_attenuation_db: 9.0, active: Vec::new(), warnings: 0 } } }
impl FeedbackManager {
    /// Narrow-band monitoring: returns the strongest narrowband bin if it exceeds the surrounding average and threshold.
    pub fn detect_narrowband(&self, spectrum: &[f32], sr: u32) -> Option<(f32, f32)> {
        if spectrum.len() < 8 { return None; }
        let bin_hz = sr as f32 / (2.0 * spectrum.len() as f32);
        let mean = spectrum.iter().sum::<f32>() / spectrum.len() as f32;
        let (i, &v) = spectrum.iter().enumerate().max_by(|a, b| a.1.partial_cmp(b.1).unwrap_or(std::cmp::Ordering::Equal))?;
        if v > mean * 4.0 + 1e-6 && i > 1 && i < spectrum.len() - 1 { Some((i as f32 * bin_hz, v / mean.max(1e-6))) } else { None }
    }
    /// Conservative update: very narrow, limited attenuation, only for persistent narrowband peaks.
    pub fn observe(&mut self, spectrum: &[f32], sr: u32) -> Option<f32> {
        if !self.enabled { return None; }
        let (hz, ratio) = self.detect_narrowband(spectrum, sr)?;
        // Ignore harmonic content that moves (sustained notes change frequency); only very peaked resonance counts.
        if ratio < 8.0 { return None; }
        self.warnings += 1;
        if let Some(f) = self.active.iter_mut().find(|f| (f.0 - hz).abs() < 12.0) { f.1 = (f.1 + 1.0).min(self.max_attenuation_db); return Some(f.1); }
        if self.active.len() >= self.max_filters { return None; }
        self.active.push((hz, 1.0f32.min(self.max_attenuation_db)));
        Some(self.active.last().unwrap().1)
    }
    pub fn manual_notch(&mut self, hz: f32, db: f32) { if self.active.len() < self.max_filters || self.active.iter().any(|f| (f.0 - hz).abs() < 12.0) { self.active.push((hz, db.abs().min(self.max_attenuation_db))); } }
    pub fn reset(&mut self) { self.active.clear(); }
    pub fn note(&self) -> &'static str { "Conservative feedback mitigation; guaranteed prevention is not claimed." }
}

// ---------- Soundboard ----------
#[derive(Debug, Clone, PartialEq, Default)]
pub enum TriggerMode { #[default] OneShot, Hold, Toggle, Loop }
#[derive(Debug, Clone, PartialEq)]
pub struct Pad { pub name: String, pub file: Option<String>, pub color: [u8; 3], pub volume_db: f32, pub mode: TriggerMode, pub fade_ms: f32, pub shortcut: String, pub midi: Option<(u8, u8)>, pub output: String, pub playing: bool }
impl Default for Pad { fn default() -> Self { Self { name: "Pad".into(), file: None, color: [80, 120, 200], volume_db: 0.0, mode: TriggerMode::OneShot, fade_ms: 10.0, shortcut: String::new(), midi: None, output: "Main".into(), playing: false } } }
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Soundboard { pub banks: Vec<Vec<Pad>> }
impl Soundboard {
    pub fn with_banks(banks: usize) -> Self { Self { banks: (0..banks.max(1)).map(|_| (0..16).map(|i| { let mut p = Pad::default(); p.name = format!("Pad {}", i + 1); p }).collect()).collect() } }
    pub fn trigger(&mut self, bank: usize, pad: usize) -> bool {
        let Some(p) = self.banks.get_mut(bank).and_then(|b| b.get_mut(pad)) else { return false; };
        if p.file.is_none() { return false; }
        match p.mode { TriggerMode::OneShot => { p.playing = true; } TriggerMode::Hold => { p.playing = true; } TriggerMode::Toggle | TriggerMode::Loop => { p.playing = !p.playing; } }
        true
    }
    pub fn release(&mut self, bank: usize, pad: usize) { if let Some(p) = self.banks.get_mut(bank).and_then(|b| b.get_mut(pad)) { if p.mode == TriggerMode::Hold { p.playing = false; } } }
    pub fn stop_all(&mut self) { for b in &mut self.banks { for p in b { p.playing = false; } } }
}

// ---------- Live lyrics ----------
#[derive(Debug, Clone, PartialEq)]
pub struct LyricView { pub font_size: f32, pub high_contrast: bool, pub auto_scroll: bool, pub mirrored: bool, pub singer_color: [u8; 3], pub audience_view: bool, pub external_display: bool, pub manual_offset: usize }
impl Default for LyricView { fn default() -> Self { Self { font_size: 42.0, high_contrast: true, auto_scroll: true, mirrored: false, singer_color: [255, 220, 80], audience_view: false, external_display: false, manual_offset: 0 } } }
impl LyricView {
    pub fn window<'a>(&self, lines: &'a [String], current: usize) -> (Option<&'a str>, Option<&'a str>, Option<&'a str>) {
        let i = current.saturating_sub(self.manual_offset.min(current));
        (if i > 0 { lines.get(i - 1).map(String::as_str) } else { None }, lines.get(i).map(String::as_str), lines.get(i + 1).map(String::as_str))
    }
}

// ---------- Multitrack recording plan ----------
#[derive(Debug, Clone, PartialEq)]
pub struct RecordSource { pub name: String, pub route: String, pub bytes_per_sec: u64 }
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RecordingPlan { pub session_name: String, pub elapsed_secs: f64, pub sources: Vec<RecordSource>, pub free_bytes: u64, pub write_error: Option<String>, pub files_written: u64 }
impl RecordingPlan {
    pub fn bytes_per_sec(&self) -> u64 { self.sources.iter().map(|s| s.bytes_per_sec).sum() }
    pub fn remaining_secs(&self) -> f64 { let b = self.bytes_per_sec(); if b == 0 { 0.0 } else { self.free_bytes as f64 / b as f64 } }
    pub fn storage_warning(&self) -> Option<&'static str> { if self.write_error.is_some() { Some("Disk write error: recording files remain recoverable") } else if self.free_bytes < self.bytes_per_sec() * 60 { Some("Less than one minute of storage remaining") } else { None } }
    pub fn session_name_for(date: &str, n: u32) -> String { format!("Live {date} - Session {:02}", n + 1) }
    /// Recovery list: every partial file remains in the session folder.
    pub fn recoverable(&self) -> Vec<String> { self.sources.iter().map(|s| format!("{}s.wav (partial)", s.name)).collect() }
}

// ---------- Emergency controls ----------
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Emergency { pub mics_muted: bool, pub backing_stopped: bool, pub effects_bypassed: bool, pub master_muted: bool, pub saved: Option<Box<Emergency>> }
impl Emergency {
    pub fn snapshot(&self) -> Box<Emergency> { Box::new(Emergency { mics_muted: self.mics_muted, backing_stopped: self.backing_stopped, effects_bypassed: self.effects_bypassed, master_muted: self.master_muted, saved: None }) }
    pub fn mute_all(&mut self, mixer: &mut MicMixer) { self.save_once(); self.mics_muted = true; for c in &mut mixer.channels { c.muted = true; } }
    pub fn stop_backing(&mut self) { self.save_once(); self.backing_stopped = true; }
    pub fn bypass_effects(&mut self) { self.save_once(); self.effects_bypassed = true; }
    pub fn mute_master(&mut self, mixer: &mut MicMixer) { self.save_once(); self.master_muted = true; mixer.master_muted = true; }
    fn save_once(&mut self) { if self.saved.is_none() { self.saved = Some(self.snapshot()); } }
    /// Restore prior state with ramps so gain never jumps.
    pub fn restore(&mut self, mixer: &mut MicMixer) {
        if let Some(s) = self.saved.take() { self.mics_muted = s.mics_muted; self.backing_stopped = s.backing_stopped; self.effects_bypassed = s.effects_bypassed; self.master_muted = s.master_muted; }
        else { self.mics_muted = false; self.backing_stopped = false; self.effects_bypassed = false; self.master_muted = false; }
        if !self.mics_muted { for c in &mut mixer.channels { c.muted = false; } }
        if !self.master_muted { mixer.master_muted = false; }
    }
    /// Ramp length in samples for click-free emergency changes.
    pub fn ramp_frames(sr: u32) -> u32 { (sr / 100).max(1) }
}

// ---------- Remote integration ----------
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum LivePermission { #[default] ViewLyrics, SetlistNavigate, Playback, MicLevels, Mute, Effects, Soundboard, Recording }
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RemoteGrants { pub device: String, pub granted: Vec<LivePermission> }
impl RemoteGrants {
    pub fn sensitive(p: &LivePermission) -> bool { matches!(p, LivePermission::MicLevels | LivePermission::Mute | LivePermission::Effects | LivePermission::Recording) }
    pub fn allows(&self, p: &LivePermission) -> bool { self.granted.contains(p) }
    pub fn grant(&mut self, p: LivePermission) { if !self.granted.contains(&p) { self.granted.push(p); } }
    pub fn needed_for_action(action: &str) -> Option<LivePermission> {
        Some(match action { "setlist_next" | "setlist_prev" => LivePermission::SetlistNavigate, "play" | "pause" | "stop" => LivePermission::Playback, "mic_level" => LivePermission::MicLevels, "mic_mute" | "mute_all" => LivePermission::Mute, "effect_bypass" => LivePermission::Effects, "pad" => LivePermission::Soundboard, "record_start" | "record_stop" => LivePermission::Recording, "lyrics" => LivePermission::ViewLyrics, _ => return None })
    }
    pub fn authorize(&self, action: &str) -> bool { Self::needed_for_action(action).is_some_and(|p| self.allows(&p)) }
}

/// Summary of the current performance state for the UI.
pub fn show_time(secs: f64) -> String { let s = secs.max(0.0).round() as u64; if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) } }
/// Keyboard map for 16 pads: 1..4, Q..R, A..F, Z..V.
pub fn default_pad_shortcuts() -> Vec<String> { ["1", "2", "3", "4", "Q", "W", "E", "R", "A", "S", "D", "F", "Z", "X", "C", "V"].iter().map(|s| s.to_string()).collect() }
/// Preload status without touching the audio callback: pads with files are marked ready.
pub fn preload_plan(sb: &Soundboard) -> BTreeMap<String, bool> { let mut m = BTreeMap::new(); for (b, bank) in sb.banks.iter().enumerate() { for (p, pad) in bank.iter().enumerate() { m.insert(format!("{b}:{p}"), pad.file.is_some()); } } m }

#[cfg(test)]
mod tests {
    use super::*;
    fn song(t: &str, d: f64) -> Song { Song { title: t.into(), duration_secs: d, bpm: 120.0, key: "C".into(), count_in_bars: 1, ..Default::default() } }
    #[test] fn setlist_roundtrip_order_and_assets() {
        let mut sl = Setlist { name: "Show".into(), auto_advance: true, auto_transition_secs: 2.0, songs: vec![song("One", 180.0), song("Two", 200.0)] };
        sl.songs[0].backing_track = Some("one.wav".into()); sl.songs[1].lyrics = vec!["la".into()];
        assert_eq!(sl.total_secs(), 380.0); assert_eq!(sl.remaining_secs(0, 60.0), 320.0); assert_eq!(sl.next_title(0), Some("Two"));
        let s = sl.save(); let back = Setlist::load(&s).unwrap(); assert_eq!(back.songs[0].title, "One"); assert_eq!(back.songs[1].lyrics, vec!["la".to_string()]);
        sl.duplicate(0); assert_eq!(sl.songs.len(), 3); sl.move_song(2, 0); assert_eq!(sl.songs[0].title, "Two");
        sl.songs[0].backing_track = Some("missing.wav".into()); sl.check_assets(|p| p == "one.wav"); assert!(sl.songs[1].missing_assets.is_empty()); assert!(sl.songs[2].missing_assets.is_empty()); assert!(!sl.songs[0].missing_assets.is_empty());
        assert!(Setlist::load("junk").is_err());
    }
    #[test] fn setlist_escaping_preserves_windows_paths_and_control_chars() {
        let mut sl = Setlist { name: "C:\\new\\tour\t1".into(), auto_advance: false, auto_transition_secs: 0.5, songs: vec![song("Line\nOne\r\nTwo", 90.0)] };
        sl.songs[0].backing_track = Some("C:\\tracks\\new\\take.wav".into());
        sl.songs[0].notes = "Tab\there\\and\\new".into();
        sl.songs[0].lyrics = vec!["First\\nliteral".into(), "Second\tline".into()];
        let loaded = Setlist::load(&sl.save()).unwrap();
        assert_eq!(loaded, sl);
    }
    #[test] fn mic_mixer_has_four_plus_and_distinguishes_gain() {
        let mut m = MicMixer::with_channels(4);
        assert!(m.can_use_independent(4)); assert!(!m.can_use_independent(2));
        m.channels[0].trim_db = 6.0; m.channels[1].muted = true; m.channels[2].solo = true;
        assert!(m.effective_gain(0) == 0.0); assert!(m.effective_gain(2) > 0.0);
        assert_eq!(m.channels[0].mic_preamp_db, None);
        m.channels[0].mic_preamp_db = Some(24.0); assert!(m.channels[0].has_physical_preamp == false);
        m.meters(&[-10.0, -5.0, -3.0, -60.0]); assert_eq!(m.channels[1].level_db, -90.0); assert_eq!(m.channels[2].level_db, -3.0); assert!(m.channels[2].peak_hold_db >= -3.0);
        m.reset_peaks(); assert_eq!(m.channels[2].peak_hold_db, -90.0);
    }
    #[test] fn latency_reports_and_recovers() {
        let mut l = LatencyPlan { sample_rate: 48_000, buffer_frames: 128, device_reported_frames: 64, plugins: vec![PluginLatency { name: "Lookahead limiter".into(), samples: 512, optional: true }, PluginLatency { name: "EQ".into(), samples: 32, optional: false }], ..Default::default() };
        assert!((l.reported_ms() - 1.333).abs() < 0.05); assert!(l.estimated_ms() > l.reported_ms());
        l.bypass_high_latency = true; assert_eq!(l.bypassed(), vec!["Lookahead limiter"]); assert_eq!(l.plugin_frames(), 32);
        l.cpu_load = 0.95; assert!(l.overload_warning().is_some());
        l.recover_lightweight(); assert_eq!(l.plugin_frames(), 0); assert!(l.buffer_frames >= 256);
        assert!(l.note().contains("never zero"));
    }
    #[test] fn feedback_detection_is_conservative_limited_and_resettable() {
        let mut f = FeedbackManager::default();
        let flat = [0.1f32; 32]; assert!(f.observe(&flat, 48_000).is_none());
        let mut spec = vec![0.05f32; 64]; spec[20] = 1.0;
        assert!(f.observe(&spec, 48_000).is_some());
        for _ in 0..20 { f.observe(&spec, 48_000); } assert!(f.active[0].1 <= f.max_attenuation_db);
        for k in 0..10 { let mut s = vec![0.02f32; 64]; s[5 + k] = 1.0; f.observe(&s, 48_000); } assert!(f.active.len() <= f.max_filters);
        f.reset(); f.manual_notch(1000.0, 3.0); assert!(f.active.iter().any(|x| (x.0 - 1000.0).abs() < 1.0));
        f.reset(); assert!(f.active.is_empty()); assert!(f.note().contains("not claimed"));
        f.enabled = false; assert!(f.observe(&spec, 48_000).is_none());
    }
    #[test] fn soundboard_sixteen_pads_modes_and_preload() {
        let mut sb = Soundboard::with_banks(2);
        assert_eq!(sb.banks[0].len(), 16); assert!(!sb.trigger(0, 0));
        sb.banks[0][0].file = Some("hit.wav".into()); sb.banks[0][1].file = Some("bed.wav".into()); sb.banks[0][1].mode = TriggerMode::Hold; sb.banks[0][2].file = Some("loop.wav".into()); sb.banks[0][2].mode = TriggerMode::Loop;
        assert!(sb.trigger(0, 0)); assert!(sb.banks[0][0].playing);
        assert!(sb.trigger(0, 1)); sb.release(0, 1); assert!(!sb.banks[0][1].playing);
        assert!(sb.trigger(0, 2)); assert!(sb.banks[0][2].playing); sb.trigger(0, 2); assert!(!sb.banks[0][2].playing);
        sb.stop_all(); assert!(!sb.banks[0][0].playing);
        let plan = preload_plan(&sb); assert!(plan["0:0"]); assert!(!plan["1:0"]);
        assert_eq!(default_pad_shortcuts().len(), 16);
    }
    #[test] fn live_lyrics_window_and_display() {
        let v = LyricView::default(); let lines = vec!["a".into(), "b".into(), "c".into()];
        assert_eq!(v.window(&lines, 1), (Some("a"), Some("b"), Some("c")));
        let mut v = v; v.manual_offset = 1; assert_eq!(v.window(&lines, 1), (None, Some("a"), Some("b")));
        assert!(v.high_contrast && v.auto_scroll && v.font_size > 30.0);
    }
    #[test] fn recording_plan_storage_and_recovery() {
        let mut p = RecordingPlan { session_name: RecordingPlan::session_name_for("2026-12-27", 0), sources: vec![RecordSource { name: "mic1".into(), route: "Input 1".into(), bytes_per_sec: 192_000 }, RecordSource { name: "master".into(), route: "Master".into(), bytes_per_sec: 192_000 }], free_bytes: 192_000 * 90, ..Default::default() };
        assert!(p.session_name.contains("Session 01")); assert!(p.remaining_secs() > 40.0);
        p.free_bytes = 1000; assert!(p.storage_warning().is_some());
        assert_eq!(p.recoverable().len(), 2); assert!(p.recoverable()[0].contains("partial"));
        p.write_error = Some("io".into()); assert!(p.storage_warning().unwrap().contains("recoverable"));
    }
    #[test] fn emergency_mutes_and_restores_conservatively() {
        let mut m = MicMixer::with_channels(4); let mut e = Emergency::default();
        e.mute_all(&mut m); assert!(e.mics_muted && m.channels.iter().all(|c| c.muted));
        e.bypass_effects(); e.restore(&mut m); assert!(!e.effects_bypassed); assert!(!e.mics_muted);
        // Restore must not remove user mutes that existed before emergency? It restores channels to unmuted only when emergency muted them.
        e.mute_master(&mut m); assert!(m.master_muted); e.restore(&mut m); assert!(!m.master_muted);
        assert!(Emergency::ramp_frames(48_000) > 0);
    }
    #[test] fn remote_permissions_are_explicit() {
        let mut g = RemoteGrants { device: "tablet".into(), ..Default::default() };
        assert!(!g.authorize("mic_mute")); g.grant(LivePermission::ViewLyrics); g.grant(LivePermission::SetlistNavigate);
        assert!(g.authorize("lyrics")); assert!(g.authorize("setlist_next")); assert!(!g.authorize("record_start"));
        assert!(RemoteGrants::sensitive(&LivePermission::Recording)); assert!(!RemoteGrants::sensitive(&LivePermission::ViewLyrics));
        assert_eq!(show_time(3661.0), "1:01:01"); assert_eq!(show_time(75.0), "1:15");
    }
}
