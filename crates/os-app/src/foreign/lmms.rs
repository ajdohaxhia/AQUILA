// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! LMMS song exchange. File structure and units follow the GPL-2.0-or-later LMMS sources:
//! DataFile, Track, MidiClip/Pattern, SampleClip, AutomationClip/AutomationPattern, and
//! the TripleOscillator, AudioFileProcessor and sf2_player instrument state writers.
//! <https://github.com/LMMS/lmms>
use super::{MAX_BYTES, PPQ, Result, Session};
use os_model::{
    AutoMode, AutoPoint, ChannelKind, ChannelSound, ClipSource, Note, SampleFx, target,
};
use roxmltree::Node;
use std::{
    collections::BTreeMap,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

const TICKS_PER_BEAT: f64 = 48.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Units {
    Volume,
    Pan,
    Tempo,
    Pitch,
    MainPitch,
}
impl Units {
    fn normalized(self, value: f64) -> f64 {
        match self {
            Self::Volume => value / 100.0,
            Self::Pan => (value + 100.0) / 200.0,
            Self::Tempo => (value - 10.0) / 512.0,
            Self::Pitch => (value + 4800.0) / 9600.0,
            Self::MainPitch => (value + 12.0) / 24.0,
        }
        .clamp(0.0, 1.0)
    }
}

type Targets = BTreeMap<u32, (u32, Units)>;

fn name<'a>(node: Node<'a, '_>, fallback: &'a str) -> &'a str {
    node.attribute("name")
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(fallback)
}

fn child<'a, 'input>(node: Node<'a, 'input>, tag: &str) -> Option<Node<'a, 'input>> {
    node.children().find(|node| node.has_tag_name(tag))
}

fn number(node: Node<'_, '_>, key: &str, fallback: f64) -> f64 {
    node.attribute(key)
        .or_else(|| child(node, key)?.attribute("value"))
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite())
        .unwrap_or(fallback)
}

fn flag(node: Node<'_, '_>, key: &str) -> bool {
    node.attribute(key) == Some("true") || number(node, key, 0.0) != 0.0
}

fn tempo(header: Option<Node<'_, '_>>) -> f64 {
    header
        .map_or(140.0, |head| number(head, "bpm", 140.0))
        .clamp(10.0, 522.0)
}

fn beat(node: Node<'_, '_>, key: &str) -> f64 {
    number(node, key, 0.0) / TICKS_PER_BEAT
}

fn model_id(node: Node<'_, '_>, key: &str) -> Option<u32> {
    child(node, key)?.attribute("id")?.parse().ok()
}

fn link(targets: &mut Targets, node: Node<'_, '_>, key: &str, dest: u32, units: Units) {
    if let Some(id) = model_id(node, key) {
        targets.insert(id, (dest, units));
    }
}

fn settings(s: &mut Session, header: Option<Node<'_, '_>>, targets: &mut Targets) {
    let Some(header) = header else { return };
    let numerator = number(header, "timesig_numerator", 4.0);
    let denominator = number(header, "timesig_denominator", 4.0);
    if (1.0..=32.0).contains(&numerator) && [1., 2., 4., 8., 16.].contains(&denominator) {
        s.project.bar = Some((numerator as u16, (16.0 / denominator) as u16));
        s.project.bar_as_signature = Some(true);
    } else {
        s.report
            .push("LMMS time signature is outside the supported range.".into());
    }
    s.project.main_volume = Some(
        (128.0 * number(header, "mastervol", 100.0))
            .round()
            .clamp(0.0, 16000.0) as u16,
    );
    s.project.main_pitch = Some(
        (100.0 * number(header, "masterpitch", 0.0))
            .round()
            .clamp(-1200.0, 1200.0) as i16,
    );
    link(targets, header, "bpm", target::TEMPO, Units::Tempo);
    link(
        targets,
        header,
        "masterpitch",
        target::MAIN_PITCH,
        Units::MainPitch,
    );
}

fn read_xml(path: &Path, compressed: bool) -> Result<String> {
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    if file.metadata().map_err(|e| e.to_string())?.len() > MAX_BYTES {
        return Err("LMMS project exceeds the import size limit.".into());
    }
    let mut xml = String::new();
    if compressed {
        // Qt qCompress stores the uncompressed size as four big-endian bytes before zlib.
        let mut bytes = [0; 4];
        file.read_exact(&mut bytes).map_err(|e| e.to_string())?;
        let expected = u64::from(u32::from_be_bytes(bytes));
        if expected == 0 || expected > MAX_BYTES {
            return Err("Invalid or oversized compressed LMMS project.".into());
        }
        flate2::read::ZlibDecoder::new(file)
            .take(expected + 1)
            .read_to_string(&mut xml)
            .map_err(|e| e.to_string())?;
        if xml.len() as u64 != expected {
            return Err("Compressed LMMS project size does not match the header.".into());
        }
    } else {
        file.take(MAX_BYTES + 1)
            .read_to_string(&mut xml)
            .map_err(|e| e.to_string())?;
        if xml.len() as u64 > MAX_BYTES {
            return Err("LMMS project exceeds the import size limit.".into());
        }
    }
    // Normal LMMS files include this empty declaration. Leave other DTDs subject to
    // the XML library's default rejection of DTDs and entity definitions.
    Ok(xml.replacen("<!DOCTYPE lmms-project>", "", 1))
}

fn asset(project: &Path, source: &str) -> PathBuf {
    let generic = source.replace('\\', "/");
    let portable = Path::new(&generic);
    if portable.is_absolute() {
        return portable.to_path_buf();
    }
    let relative = [
        "local:",
        "factorysample:",
        "usersample:",
        "usersoundfont:",
        "defaultsoundfont:",
    ]
    .iter()
    .find_map(|prefix| generic.strip_prefix(prefix))
    .unwrap_or(&generic);
    project.parent().unwrap_or(Path::new("")).join(relative)
}

fn soundfont(s: &mut Session, row: usize, file: &Path, node: Node<'_, '_>, label: &str) {
    let bank = number(node, "bank", 0.0).clamp(0.0, 16383.0) as u16;
    let program = number(node, "patch", 0.0).clamp(0.0, 127.0) as u8;
    let path = node
        .attribute("src")
        .filter(|v| !v.is_empty())
        .map(|source| {
            let path = asset(file, source);
            if !path.is_file() {
                s.report.push(format!(
                    "{label}: locate SoundFont {source} in ML Pure Player."
                ));
            }
            path
        });
    if path.is_none() {
        s.report.push(format!("{label}: select the original SoundFont in ML Pure Player. The source LMMS used its default SoundFont."));
    }
    let player = crate::plugins::Plugins::arranger_player(48_000);
    let Some(plugin) = player.available.first() else {
        s.report
            .push(format!("{label}: ML Pure Player is unavailable."));
        return;
    };
    let state = ml_pure_player::soundfont_state(bank, program, path.as_deref());
    let reference = crate::project_plugins::plugin_ref(&plugin.desc, state);
    let c = &mut s.project.channels[row];
    c.plugin = Some(os_flp::wrapper::WRAPPER.into());
    c.plugin_state = Some(os_flp::wrapper::encode(None, &reference));
    if flag(node, "reverbOn") || flag(node, "chorusOn") || number(node, "gain", 1.0) != 1.0 {
        s.report.push(format!(
            "{label}: review SF2 gain, reverb and chorus settings."
        ));
    }
}

fn sampler(s: &mut Session, row: usize, file: &Path, node: Node<'_, '_>, label: &str) {
    let c = &mut s.project.channels[row];
    c.kind = ChannelKind::Sampler;
    c.plugin = None;
    let start = number(node, "sframe", 0.0).clamp(0.0, 1.0);
    let end = number(node, "eframe", 1.0).clamp(start, 1.0);
    c.sound.fx.start_bits = start.to_bits();
    c.sound.fx.length_bits = if end > start {
        ((end - start) / (1.0 - start)).to_bits()
    } else {
        0
    };
    if flag(node, "reversed") {
        c.sound.fx.flags |= SampleFx::REVERSE;
    }
    let loops = number(node, "looped", 0.0) as i32;
    c.sound.sampler_flags = Some(if loops > 0 { ChannelSound::USE_LOOP } else { 0 });
    c.sound.fx.ping_pong = loops == 2;
    if number(node, "lframe", start) != start
        || flag(node, "stutter")
        || number(node, "amp", 100.0) != 100.0
    {
        s.report.push(format!(
            "{label}: review sample loop start, retrigger and gain settings."
        ));
    }
    if let Some(sample) = node.attribute("src").filter(|v| !v.is_empty()) {
        let path = asset(file, sample);
        if !path.is_file() {
            s.report.push(format!("{label}: locate sample {sample}."));
        }
        c.sample_path = Some(path.to_string_lossy().into_owned());
    } else {
        s.report.push(format!(
            "{label}: export the sample from LMMS and load it in ML Sampler."
        ));
    }
}

fn trio(s: &mut Session, row: usize, node: Node<'_, '_>, label: &str) {
    use lemon_3x_osc::params as p;
    let defs = p::defs();
    let mut state = p::default_state();
    let mut approximated = false;
    let mut gain = [0.0; 3];
    for osc in 0..3 {
        let val = |key: &str, default| number(node, &format!("{key}{osc}"), default);
        let base = p::osc(osc);
        let mut set = |param: usize, value: f64| {
            let clamped = value
                .round()
                .clamp(f64::from(defs[param].min), f64::from(defs[param].max));
            p::set_field(&mut state, param + 1, p::encode(param, clamped as i32));
        };
        let wave = match val("wavetype", 0.0) as i32 {
            0 => 0, // sine
            1 => 1, // triangle
            2 => 3, // saw
            3 => 2, // square
            4 => 4, // rounded saw
            6 => 5, // noise
            _ => {
                approximated = true;
                0
            }
        };
        set(base + p::SHAPE, f64::from(wave));
        set(base + p::PAN, val("pan", 0.0) * 0.64);
        set(base + p::COARSE, val("coarse", -(osc as f64) * 12.0));
        let left = val("finel", 0.0);
        let right = val("finer", 0.0);
        set(base + p::FINE, (left + right) / 2.0);
        set(base + p::DETUNE, (left - right) / 2.0);
        set(base + p::PHASE, val("stphdetun", 0.0) * (128.0 / 360.0));
        gain[osc] = val("vol", 33.0).clamp(0.0, 100.0);
        approximated |= val("phoffset", 0.0) != 0.0
            || osc < 2 && number(node, &format!("modalgo{}", osc + 1), 2.0) != 2.0;
    }
    // Trio's oscillator 2 mix attenuates oscillator 1. Use oscillator 1's
    // native level field to recover its original volume independently.
    let scale = (gain[0] + gain[1]).max(100.0);
    let mix = |part: f64, sum: f64| {
        if sum > 0.0 {
            (128.0 * part / sum).round() as i32
        } else {
            0
        }
    };
    p::set_field(&mut state, p::MIX2 + 1, mix(gain[1], scale));
    p::set_field(&mut state, p::MIX3 + 1, mix(gain[2], scale));
    state.extend(b"OENV");
    let osc1 = mix(gain[0], scale - gain[1]);
    for (i, def) in defs[p::COUNT..].iter().enumerate() {
        state.extend(if i == 0 { osc1 } else { def.default }.to_le_bytes());
    }
    let c = &mut s.project.channels[row];
    c.plugin = Some(crate::osc3::FILE_NAME.into());
    c.plugin_state = Some(state);
    if approximated || scale > 100.0 {
        s.report.push(format!("{label}: ML Trio approximates TripleOscillator. Review oscillator modulation, custom waves, phase and levels."));
    }
}

#[derive(Clone, Copy)]
struct ImportedInstrument {
    channel: u16,
    key_offset: f64,
}

fn soundfont_key_offset(track: Node<'_, '_>) -> f64 {
    let version = track.document().root_element().attribute("creatorversion");
    let modern_keys = version.and_then(|v| {
        let mut parts = v.split('.');
        Some((parts.next()?.parse::<u32>().ok()?, parts.next()?.parse::<u32>().ok()?))
    }).is_some_and(|version| version >= (1, 3));
    // Both LMMS SF2 players treat the track's base note as concert A (MIDI 69).
    // LMMS 1.2 used 57 by default in its internal note numbering.
    let default_base = if modern_keys { 69.0 } else { 57.0 };
    69.0 - number(track, "basenote", default_base)
}

fn instrument(
    s: &mut Session,
    row: u16,
    file: &Path,
    track: Node<'_, '_>,
    node: Node<'_, '_>,
    targets: &mut Targets,
) -> Result<ImportedInstrument> {
    let label = name(track, "Instrument");
    let index = s.channel(row, label)?;
    let c = &mut s.project.channels[index];
    let channel = c.index;
    let mut key_offset = 12.0;
    c.kind = ChannelKind::Plugin;
    c.plugin = Some(crate::osc3::FILE_NAME.into());
    c.enabled = !flag(track, "muted");
    c.volume = (number(node, "vol", 100.0) / 100.0).clamp(0.0, 1.0);
    c.pan = (number(node, "pan", 0.0) / 100.0).clamp(-1.0, 1.0);
    c.pitch_cents = number(node, "pitch", 0.0).clamp(-4800.0, 4800.0) as i32;
    c.misc.main_pitch = number(node, "usemasterpitch", 1.0) != 0.0;
    c.misc.pitch_range = number(node, "pitchrange", 2.0).clamp(1.0, 48.0) as u8;
    link(
        targets,
        node,
        "vol",
        target::channel(channel, target::CHANNEL_VOLUME),
        Units::Volume,
    );
    link(
        targets,
        node,
        "pan",
        target::channel(channel, target::CHANNEL_PAN),
        Units::Pan,
    );
    link(
        targets,
        node,
        "pitch",
        target::channel(channel, target::CHANNEL_PITCH),
        Units::Pitch,
    );
    if let Some(plugin) = child(node, "instrument") {
        let plugin_name = name(plugin, "Unknown instrument");
        let (key, p) = (
            plugin_name.to_ascii_lowercase(),
            child(plugin, plugin_name).unwrap_or(plugin),
        );
        match key.as_str() {
            "tripleoscillator" => trio(s, index, p, label),
            "sf2player" | "sf2_player" => {
                key_offset = soundfont_key_offset(node);
                soundfont(s, index, file, p, label);
            }
            "audiofileprocessor" => {
                s.project.channels[index].misc.root =
                    (number(node, "basenote", 57.0) + 12.0).clamp(0.0, 127.0) as u8;
                sampler(s, index, file, p, label);
            }
            _ => s.report.push(format!(
                "{label}: replace unsupported LMMS instrument {plugin_name}."
            )),
        }
    } else {
        s.report.push(format!(
            "{label}: choose the original instrument or a replacement."
        ));
    }
    if child(node, "eldata").is_some_and(|env| {
        flag(env, "fwet")
            || env.children().any(|e| {
                e.is_element() && (number(e, "amt", 0.0) != 0.0 || number(e, "lamt", 0.0) != 0.0)
            })
    }) {
        s.report.push(format!(
            "{label}: review the original instrument envelopes, LFOs and filter."
        ));
    }
    Ok(ImportedInstrument { channel, key_offset })
}

fn notes(
    s: &mut Session,
    label: &str,
    instrument: ImportedInstrument,
    clip: Node<'_, '_>,
) -> Result<(Vec<Note>, f64)> {
    let mut notes = Vec::new();
    let mut end = 0.0_f64;
    let mut has_note_expression = false;
    for n in clip.children().filter(|n| n.has_tag_name("note")) {
        let pos = beat(n, "pos");
        let len = beat(n, "len");
        let vel = number(n, "vol", 100.0);
        if pos < 0.0 || len == 0.0 || vel <= 0.0 {
            continue;
        }
        let len = if len < 0.0 { 0.25 } else { len };
        if (pos + len) * PPQ >= f64::from(u32::MAX) {
            return Err("LMMS note exceeds the supported position or length.".into());
        }
        let key = number(n, "key", 48.0) + instrument.key_offset;
        if !(0.0..=127.0).contains(&key) {
            s.report.push(format!(
                "{label}: skipped a note outside the MIDI pitch range."
            ));
            continue;
        }
        has_note_expression |= n.children().any(|node| node.is_element());
        end = end.max(pos + len);
        if notes.len() == 1_000_000 {
            return Err("LMMS clip exceeds the note limit.".into());
        }
        notes.push(Note {
            key: key as u16,
            length: (len * PPQ).round().max(1.0) as u32,
            velocity: (vel * 1.27).round().clamp(1.0, 127.0) as u8,
            pan: ((number(n, "pan", 0.0) + 100.0) * 0.64)
                .round()
                .clamp(0.0, 128.0) as u8,
            ..Note::step(instrument.channel, (pos * PPQ).round() as u32)
        });
    }
    if has_note_expression {
        s.report.push(format!(
            "{label}: review LMMS note-specific detune and expression."
        ));
    }
    Ok((notes, end))
}

fn is_midi(node: &Node<'_, '_>) -> bool {
    node.has_tag_name("pattern") || node.has_tag_name("midiclip")
}

fn midi(s: &mut Session, row: u16, label: &str, instrument: ImportedInstrument, clip: Node<'_, '_>) -> Result<()> {
    let at = beat(clip, "pos");
    let original_len = beat(clip, "len");
    let (notes, end) = notes(s, label, instrument, clip)?;
    let len = if original_len > 0.0 {
        original_len
    } else {
        end
    };
    if len <= 0.0 || at < 0.0 {
        return Ok(());
    }
    let label = name(clip, label);
    s.pattern(row, label, at, len, notes)?;
    s.project.arrangements[0]
        .clips
        .last_mut()
        .expect("pending pattern clip")
        .muted = flag(clip, "muted") || flag(clip, "mute");
    Ok(())
}

// Each Beat/Bassline lane indexes a column in LMMS's pattern editor. A song
// clip repeats that column's multi-instrument sequence over its visible span.
struct BeatPattern {
    notes: Vec<Note>,
    length: f64,
}

fn beat_patterns(
    s: &mut Session,
    file: &Path,
    beats: &[(u16, Node<'_, '_>)],
    targets: &mut Targets,
) -> Result<()> {
    let (numerator, steps) = s.project.bar();
    let bar = f64::from(numerator) * f64::from(steps) / 4.0;
    let Some(editor) = beats.iter().find_map(|&(_, track)| {
        let beat = child(track, "bbtrack").or_else(|| child(track, "patterntrack"))?;
        child(beat, "trackcontainer")
    }) else {
        for &(_, track) in beats {
            s.report.push(format!(
                "{}: LMMS beat pattern editor data is missing.",
                name(track, "Beat/Bassline")
            ));
        }
        return Ok(());
    };
    let mut columns = BTreeMap::<usize, BeatPattern>::new();
    for track in editor.children().filter(|n| n.has_tag_name("track")) {
        let label = name(track, "Beat instrument");
        let Some(settings) = child(track, "instrumenttrack") else {
            s.report.push(format!(
                "{label}: convert Beat/Bassline sample or automation tracks in LMMS."
            ));
            continue;
        };
        let row = beats.first().map_or(0, |&(row, _)| row);
        let source = instrument(s, row, file, track, settings, targets)?;
        for (index, clip) in track.children().filter(is_midi).enumerate() {
            if flag(clip, "muted") || flag(clip, "mute") {
                continue;
            }
            let slot = if clip.has_attribute("pos") {
                (beat(clip, "pos") / bar).round() as usize
            } else {
                index
            };
            if slot >= beats.len() {
                continue;
            }
            let (mut notes, end) = notes(s, label, source, clip)?;
            let length = beat(clip, "len").max(end).max(bar);
            let col = columns.entry(slot).or_insert_with(|| BeatPattern {
                notes: Vec::new(),
                length: bar,
            });
            col.length = col.length.max(length);
            if col.notes.len() + notes.len() > 1_000_000 {
                return Err("LMMS beat pattern exceeds the note limit.".into());
            }
            col.notes.append(&mut notes);
        }
    }

    for (slot, (row, track)) in beats.iter().copied().enumerate() {
        let label = name(track, "Beat/Bassline");
        let Some(mut pattern) = columns.remove(&slot) else {
            continue;
        };
        pattern.notes.sort_by_key(|note| note.position);
        pattern.length = (pattern.length / bar).ceil() * bar;
        let mut source = None;
        for clip in track
            .children()
            .filter(|n| n.has_tag_name("bbtco") || n.has_tag_name("patternclip"))
        {
            let at = beat(clip, "pos");
            let total = beat(clip, "len");
            if at < 0.0 || total <= 0.0 {
                continue;
            }
            let repetitions = (total / pattern.length).ceil();
            if repetitions > 16_384.0 || (at + total) * PPQ > f64::from(u32::MAX - 1) {
                return Err(
                    "LMMS beat arrangement exceeds the supported clip limit or duration.".into(),
                );
            }
            let muted = flag(clip, "muted") || flag(clip, "mute");
            for repetition in 0..repetitions as u32 {
                if s.project.arrangements[0].clips.len() >= 16_384 {
                    return Err("LMMS beat arrangement exceeds the clip limit.".into());
                }
                let offset = f64::from(repetition) * pattern.length;
                let len = pattern.length.min(total - offset);
                if len <= 0.0 {
                    continue;
                }
                if let Some(source) = source {
                    s.clip(row, name(clip, label), at + offset, len, source, 0.0)?;
                } else {
                    s.pattern(
                        row,
                        label,
                        at + offset,
                        len,
                        std::mem::take(&mut pattern.notes),
                    )?;
                    let p = s.project.patterns.last_mut().expect("pending beat pattern");
                    p.length = Some((pattern.length * PPQ).round() as u32);
                    source = Some(ClipSource::Pattern(p.number));
                }
                s.project.arrangements[0]
                    .clips
                    .last_mut()
                    .expect("pending beat clip")
                    .muted = muted;
            }
        }
        if source.is_none() {
            // Keep an editable named pattern even if the beat isn't used in the song.
            s.pattern(row, label, 0.0, pattern.length, pattern.notes)?;
            s.project
                .patterns
                .last_mut()
                .expect("pending beat pattern")
                .length = Some((pattern.length * PPQ).round() as u32);
            s.project.arrangements[0].clips.pop();
        }
    }
    Ok(())
}

fn audio(s: &mut Session, file: &Path, row: u16, label: &str, clip: Node<'_, '_>) -> Result<()> {
    let Some(source) = clip.attribute("src").filter(|s| !s.is_empty()) else {
        s.report.push(format!(
            "{label}: export embedded or recorded audio from LMMS, then place it on this track."
        ));
        return Ok(());
    };
    let len = beat(clip, "len");
    if len <= 0.0 {
        s.report
            .push(format!("{label}: audio clip has no saved duration."));
        return Ok(());
    }
    let path = asset(file, source);
    if !path.is_file() {
        s.report.push(format!("{label}: locate audio {source}."));
    }
    let at = beat(clip, "pos");
    let off = beat(clip, "off");
    let offset_ms = -off.min(0.0) * 60_000.0 / s.project.tempo.unwrap_or(140.0);
    if off >= len {
        return Ok(());
    }
    // A positive source-relative offset moves the audible start later within the clip.
    s.audio(
        row,
        name(clip, label),
        path,
        at + off.max(0.0),
        len - off.max(0.0),
        offset_ms,
    )?;
    let last = s.project.arrangements[0]
        .clips
        .last_mut()
        .expect("pending audio clip");
    last.muted = flag(clip, "muted") || flag(clip, "mute");
    if flag(clip, "reversed") {
        s.report
            .push(format!("{label}: review reversed audio clips."));
    }
    Ok(())
}

fn automation(
    s: &mut Session,
    track: usize,
    label: &str,
    clip: Node<'_, '_>,
    targets: &Targets,
) -> Result<()> {
    let label = name(clip, label);
    let at = beat(clip, "pos").max(0.0);
    let mut raw = BTreeMap::new();
    for point in clip.children().filter(|n| n.has_tag_name("time")) {
        let tick = number(point, "pos", -1.0);
        if !(0.0..=f64::from(u32::MAX / 2)).contains(&tick) {
            continue;
        }
        raw.insert(tick.round() as u32, number(point, "value", 0.0));
    }
    if raw.is_empty() {
        return Ok(());
    }
    let mut mapped = Vec::new();
    let mut unsupported = false;
    for link in clip.children().filter(|n| n.has_tag_name("object")) {
        let mapping = link
            .attribute("id")
            .and_then(|id| id.parse().ok())
            .and_then(|id| targets.get(&id));
        if let Some(&(target, units)) = mapping {
            if !mapped.contains(&(target, units)) {
                mapped.push((target, units));
            }
        } else {
            unsupported = true;
        }
    }
    if unsupported || mapped.is_empty() {
        s.report.push(format!(
            "{label}: some LMMS automation targets require manual linking or replacement."
        ));
    }
    if mapped.is_empty() {
        return Ok(());
    }
    let len = beat(clip, "len")
        .max(f64::from(*raw.last_key_value().expect("automation has points").0) / TICKS_PER_BEAT)
        .max(0.25);
    let row = s.track(track, label)?;
    let prog = number(clip, "prog", 0.0) as i32;
    let mode = if prog == 0 {
        AutoMode::Hold
    } else {
        AutoMode::Single
    };
    if prog >= 2 {
        s.report.push(format!(
            "{label}: smooth LMMS automation was imported as straight segments."
        ));
    }
    let muted = flag(clip, "mute") || flag(clip, "muted");
    // A clip may drive more than one control. Group the targets which share
    // the same numeric range and let ML Studio retain those links in one curve.
    while let Some((target, units)) = mapped.pop() {
        let mut links = vec![target];
        mapped.retain(|&(dest, other_units)| {
            if units == other_units {
                links.push(dest);
                false
            } else {
                true
            }
        });
        let index = s.channel(row, label)?;
        let c = &mut s.project.channels[index];
        c.kind = ChannelKind::Automation;
        c.mixer_track = 0;
        let channel = c.index;
        let first = units.normalized(*raw.first_key_value().expect("automation has points").1);
        let mut a = os_flp::project::new_automation(channel, target, first, len);
        a.targets = links;
        a.points = raw
            .iter()
            .map(|(&tick, &value)| {
                let mut point =
                    AutoPoint::new(f64::from(tick) / TICKS_PER_BEAT, units.normalized(value));
                point.mode = mode;
                point
            })
            .collect();
        if a.points[0].beat > 0.0 {
            a.points.insert(0, AutoPoint::new(0.0, first));
        }
        a.points[0].flag = 0;
        s.project.automations.push(a);
        s.clip(row, label, at, len, ClipSource::Channel(channel), 0.0)?;
        s.project.arrangements[0]
            .clips
            .last_mut()
            .expect("pending automation clip")
            .muted = muted;
    }
    Ok(())
}

pub(super) fn read(file: &Path, compressed: bool) -> Result<Session> {
    let xml = read_xml(file, compressed)?;
    let document = roxmltree::Document::parse(&xml).map_err(|e| e.to_string())?;
    let root = document.root_element();
    if !root.has_tag_name("lmms-project") {
        return Err("Not an LMMS project.".into());
    }
    let song = child(root, "song").ok_or("Missing LMMS song.")?;
    let tracks = child(song, "trackcontainer").ok_or("Missing LMMS song tracks.")?;
    let header = child(root, "head");
    let mut session = Session::new(tempo(header));
    let mut targets = Targets::new();
    settings(&mut session, header, &mut targets);
    let mut deferred = Vec::new();
    let mut beats = Vec::new();
    let mut solo = false;
    let mut count = 0;
    for (row, track) in tracks
        .children()
        .filter(|n| n.has_tag_name("track"))
        .enumerate()
    {
        let label = name(track, "LMMS track");
        let dest = session.track(row, label)?;
        count = row + 1;
        session.project.arrangements[0].tracks[row].enabled = !flag(track, "muted");
        solo |= flag(track, "solo");
        if let Some(inst) = child(track, "instrumenttrack") {
            let source = instrument(&mut session, dest, file, track, inst, &mut targets)?;
            for clip in track.children().filter(is_midi) {
                midi(&mut session, dest, label, source, clip)?;
            }
        } else if let Some(sample) = child(track, "sampletrack") {
            let start = session.project.channels.len();
            for clip in track
                .children()
                .filter(|n| n.has_tag_name("sampletco") || n.has_tag_name("sampleclip"))
            {
                audio(&mut session, file, dest, label, clip)?;
            }
            for c in &mut session.project.channels[start..] {
                c.volume = (number(sample, "vol", 100.0) / 100.0).clamp(0.0, 1.0);
                c.pan = (number(sample, "pan", 0.0) / 100.0).clamp(-1.0, 1.0);
            }
        } else if child(track, "bbtrack").is_some() || child(track, "patterntrack").is_some() {
            beats.push((dest, track));
        } else if track.children().any(|node| is_automation(&node)) {
            deferred.extend(
                track
                    .children()
                    .filter(is_automation)
                    .map(|clip| (row, label, clip)),
            );
        } else {
            session.report.push(format!(
                "{label}: LMMS track type or beat/bassline arrangement needs manual conversion."
            ));
        }
        if track.descendants().any(|n| n.has_tag_name("effect")) {
            session.report.push(format!(
                "{label}: add replacements for the source track effects."
            ));
        }
    }
    deferred.extend(
        song.children()
            .filter(is_automation)
            .enumerate()
            .map(|(i, clip)| (count + i, "LMMS song automation", clip)),
    );
    if !beats.is_empty() {
        beat_patterns(&mut session, file, &beats, &mut targets)?;
    }
    for (row, label, clip) in deferred {
        automation(&mut session, row, label, clip, &targets)?;
    }
    if solo {
        session
            .report
            .push("Review the original LMMS solo states.".into());
    }
    if child(song, "fxmixer").is_some_and(|m| m.children().filter(|n| n.is_element()).count() > 1)
        || child(song, "fxmixer").is_some_and(|m| m.descendants().any(|n| n.has_tag_name("effect")))
    {
        session
            .report
            .push("LMMS effect chains and Mixer routing require manual setup.".into());
    }
    if session.project.patterns.is_empty() {
        session.project.patterns.push(os_model::Pattern {
            number: 1,
            ..Default::default()
        });
    }
    session.report.insert(0, "Imported LMMS song tracks and supported automation. Save As creates an AQUILA project. Keep the original LMMS project and its media.".into());
    Ok(session)
}

fn is_automation(node: &Node<'_, '_>) -> bool {
    node.has_tag_name("automationpattern") || node.has_tag_name("automationclip")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io::Write};

    const SOURCE: &str = r#"<?xml version="1.0"?>
<!DOCTYPE lmms-project>
<lmms-project creator="LMMS" type="song" version="1.0">
<head timesig_numerator="3" timesig_denominator="4" mastervol="85"><bpm id="20" value="120"/></head>
<song>
  <trackcontainer type="song">
    <track type="5" name="Levels">
      <automationpattern pos="0" len="144" prog="1"><time pos="0" value="25"/><time pos="96" value="75"/><object id="10"/></automationpattern>
    </track>
    <track type="0" name="Triple">
      <instrumenttrack pan="20"><vol value="100" id="10"/>
        <instrument name="tripleoscillator"><tripleoscillator wavetype0="2" coarse1="12" vol0="25" vol1="40" vol2="15" modalgo1="2" modalgo2="2"/></instrument>
      </instrumenttrack>
      <pattern name="Lead" pos="144" len="144"><note pos="24" len="48" key="48" vol="80" pan="-25"/></pattern>
    </track>
    <track type="0" name="Patches">
      <instrumenttrack><instrument name="sf2player"><sf2player src="local:Bank.sf2" patch="21" bank="128"/></instrument></instrumenttrack>
      <pattern name="Bass" pos="0" len="144"><note pos="0" len="24" key="36" vol="100"/></pattern>
    </track>
    <track type="0" name="One shot">
      <instrumenttrack basenote="48"><instrument name="audiofileprocessor"><audiofileprocessor src="local:Hit.wav" sframe="0.125" eframe="0.75" reversed="1"/></instrument></instrumenttrack>
      <pattern name="Hits" pos="144" len="144"><note pos="0" len="12" key="48" vol="100"/></pattern>
    </track>
    <track type="2" name="Audio">
      <sampletrack/>
      <sampletco pos="192" len="48" off="-12" src="Hit.wav"/>
    </track>
    <track type="0" name="Other">
      <instrumenttrack><instrument name="vestige"><vestige/></instrument></instrumenttrack>
      <pattern name="Other" pos="0" len="144"><note pos="0" len="12" key="48" vol="80"/></pattern>
    </track>
  </trackcontainer>
  <automationpattern pos="0" len="288" prog="0"><time pos="0" value="120"/><time pos="144" value="90"/><object id="20"/></automationpattern>
</song>
</lmms-project>"#;

    fn fixture(path: &Path) {
        fs::write(path, SOURCE).unwrap();
        let wav = path.with_file_name("Hit.wav");
        let mut file = File::create(wav).unwrap();
        os_engine::wav::write_f32_stereo(&mut file, 8_000, &vec![0.1; 8_000]).unwrap();
    }

    fn assert_imported(p: &os_model::Project) {
        assert_eq!(p.tempo, Some(120.0));
        assert_eq!(p.bar, Some((3, 4)));
        assert_eq!(p.main_volume, Some(10_880));
        let arrangement = p.arrangement().unwrap();
        assert_eq!(arrangement.clips.len(), 7);
        let lead = p.patterns[0].notes[0];
        assert_eq!(
            (
                lead.key,
                lead.position,
                lead.length,
                lead.velocity,
                lead.pan
            ),
            (60, 48, 96, 102, 48)
        );
        assert!(
            arrangement
                .clips
                .iter()
                .any(|c| c.source == ClipSource::Pattern(1) && c.position == 288)
        );
        let trio = p.channel(lead.channel).unwrap();
        let trio_state = trio.plugin_state.as_deref().unwrap();
        use lemon_3x_osc::params as osc;
        assert_eq!(osc::field(trio_state, osc::SHAPE + 1), 3);
        assert_eq!(osc::field(trio_state, osc::osc(1) + osc::COARSE + 1), 12);
        let sf2 = p
            .channels
            .iter()
            .find(|c| c.name.as_deref() == Some("Patches"))
            .unwrap();
        let reference = crate::project_plugins::wrapped_channel(sf2).unwrap();
        assert_eq!(reference.name, "ML Pure Player");
        let state: serde_json::Value = serde_json::from_slice(&reference.state[8..]).unwrap();
        assert_eq!(state["params"]["bank"]["i32"], 128);
        assert_eq!(state["params"]["program"]["i32"], 21);
        let file: serde_json::Value =
            serde_json::from_str(state["fields"]["pure_soundfont"].as_str().unwrap()).unwrap();
        assert!(file["path"].as_str().unwrap().ends_with("Bank.sf2"));
        let sampler = p
            .channels
            .iter()
            .find(|c| c.name.as_deref() == Some("One shot"))
            .unwrap();
        assert_eq!(sampler.kind, ChannelKind::Sampler);
        assert_eq!(sampler.misc.root, 60);
        let audio = arrangement.clips.iter().find(|c| c.track == 4).unwrap();
        assert_eq!(audio.position, 384);
        assert_eq!(audio.window, Some((125.0, 625.0)));
        let vol = p
            .automations
            .iter()
            .find(|a| {
                a.targets
                    .contains(&target::channel(lead.channel, target::CHANNEL_VOLUME))
            })
            .unwrap();
        assert_eq!(
            vol.points
                .iter()
                .map(|p| (p.beat, p.value))
                .collect::<Vec<_>>(),
            [(0.0, 0.25), (2.0, 0.75)]
        );
        let tempo = p
            .automations
            .iter()
            .find(|a| a.targets.contains(&target::TEMPO))
            .unwrap();
        assert_eq!(tempo.points[1].mode, AutoMode::Hold);
    }

    #[test]
    fn lmms_open_imports_instruments_audio_and_automation_and_saves_native() {
        crate::transport::headless();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Source.mmp");
        fixture(&path);
        let mut app = crate::app::App::new(None);
        app.open(path.clone());
        assert_eq!(
            app.import_report.source.as_ref(),
            Some(&path),
            "{:?}",
            app.state.message
        );
        assert!(app.import_report.protects(&path));
        assert!(
            app.import_report
                .notes
                .iter()
                .any(|line| line.contains("vestige"))
        );
        assert!(
            app.import_report
                .notes
                .iter()
                .any(|line| line.contains("Bank.sf2"))
        );
        assert_imported(&app.state.project);
        // Verify the ordinary native writer and reader with the imported data.
        let saved = dir.path().join("Imported.mls");
        app.save_to(saved.clone());
        assert!(saved.exists(), "{:?}", app.state.message);
        assert_eq!(fs::read_to_string(path).unwrap(), SOURCE);
        let mut reopened = crate::app::App::new(None);
        reopened.open(saved);
        assert_imported(&reopened.state.project);
    }

    #[test]
    fn lmms_soundfont_base_notes_preserve_sounding_midi_keys_on_open_and_reopen() {
        crate::transport::headless();
        let dir = tempfile::tempdir().unwrap();
        for (case, (version, base, expected)) in [("1.2.2", "", 81), ("1.3.0-alpha.2", "", 69),
            ("1.3.0-alpha.2", " basenote=\"57\"", 81), ("1.3.0-alpha.2", " basenote=\"81\"", 57)].into_iter().enumerate()
        {
            let source = format!(r#"<lmms-project creator="LMMS" type="song" creatorversion="{version}">
                <song><trackcontainer><track type="0" name="SoundFont"><instrumenttrack{base}>
                <instrument name="sf2player"><sf2player patch="80"/></instrument></instrumenttrack>
                <pattern pos="0" len="192"><note pos="0" len="48" key="69" vol="100"/></pattern>
                </track></trackcontainer></song></lmms-project>"#);
            let path = dir.path().join("Pitch.mmp");
            fs::write(&path, source.as_bytes()).unwrap();
            let mut app = crate::app::App::new(None);
            app.open(path.clone());
            assert_eq!(app.state.project.patterns[0].notes[0].key, expected, "{version}{base}");
            let saved = dir.path().join(format!("Pitch-{case}.mls"));
            app.save_to(saved.clone());
            let mut reopened = crate::app::App::new(None);
            reopened.open(saved);
            assert_eq!(reopened.state.project.patterns[0].notes[0].key, expected);
            assert_eq!(fs::read(path).unwrap(), source.as_bytes());
        }
    }

    #[test]
    fn lmms_compressed_drop_uses_project_workflow_and_rejects_bad_size() {
        crate::transport::headless();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Drop.MMPZ");
        let mut file = (SOURCE.len() as u32).to_be_bytes().to_vec();
        let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        encoder.write_all(SOURCE.as_bytes()).unwrap();
        file.extend(encoder.finish().unwrap());
        fs::write(&path, &file).unwrap();
        assert!(crate::project_files::is_exchange_project_path(&path));
        let mut app = crate::app::App::new(None);
        app.drop_file_at_plugin(path.clone(), None);
        assert_eq!(
            app.import_report.source.as_ref(),
            Some(&path),
            "{:?}",
            app.state.message
        );
        assert_imported(&app.state.project);
        file[..4].copy_from_slice(&((SOURCE.len() as u32) - 1).to_be_bytes());
        fs::write(&path, file).unwrap();
        assert!(super::read(&path, true).is_err());
    }

    #[test]
    fn lmms_beat_bassline_import_preserves_instrument_steps_and_repeats() {
        let project = r#"<lmms-project type="song"><head bpm="130"/><song><trackcontainer type="song">
          <track type="1" name="Beat 1"><bbtrack><trackcontainer type="bbtrackcontainer">
            <track name="Kick" type="0"><instrumenttrack><instrument name="audiofileprocessor">
              <audiofileprocessor src="local:Kick.wav"/>
            </instrument></instrumenttrack>
              <pattern pos="0" len="192"><note pos="0" len="-192" key="57" vol="100"/></pattern>
              <pattern pos="192" len="192"><note pos="48" len="-192" key="57" vol="100"/></pattern>
            </track>
            <track name="Clap" type="0"><instrumenttrack><instrument name="audiofileprocessor">
              <audiofileprocessor src="local:Clap.wav"/>
            </instrument></instrumenttrack>
              <pattern pos="0" len="192"><note pos="96" len="-192" key="57" vol="100"/></pattern>
            </track>
          </trackcontainer></bbtrack><bbtco pos="0" len="384"/></track>
          <track type="1" name="Beat 2"><bbtrack/><bbtco pos="384" len="192" muted="1"/></track>
        </trackcontainer></song></lmms-project>"#;
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Beat.mmp");
        fs::write(&file, project).unwrap();
        let (p, report) = crate::foreign::read(&file, "mmp").unwrap();
        assert_eq!(p.channels.len(), 2);
        assert!(p.channels.iter().all(|c| c.kind == ChannelKind::Sampler));
        assert!(report.iter().any(|note| note.contains("Kick.wav")));
        let clips = &p.arrangement().unwrap().clips;
        assert_eq!(clips.len(), 3);
        assert_eq!(
            (clips[0].position, clips[1].position, clips[2].position),
            (0, 384, 768)
        );
        assert_eq!(clips[0].source, clips[1].source);
        assert_ne!(clips[1].source, clips[2].source);
        assert!(clips[2].muted);
        assert_eq!(p.patterns[0].length, Some(384));
        assert_eq!(p.patterns[0].notes.len(), 2);
        assert_eq!(p.patterns[0].notes[1].position, 192);
        assert_eq!(p.patterns[1].notes[0].position, 96);
    }
}
