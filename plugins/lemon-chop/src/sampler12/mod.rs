// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! ML 12 Bit, the banked 12-bit stock instrument.
mod dsp;
mod editor;
pub mod fx;
mod library;
mod media;
mod rj950;
mod s950;

use nih_plug::prelude::*;
use nih_plug_egui::EguiState;
use os_dsp::glide::{Glide, Ramp, plugin_limit};
use serde::{Deserialize, Serialize};
use std::{
    num::NonZeroU32,
    sync::{
        Arc, RwLock,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    },
};

pub const NAME: &str = "ML 12 Bit";
pub const ID: &str = "de.michaellane.ml-12-bit";
pub use os_plugkit::visibility::{ML12_EDITOR_TOOLS, ML12_INSTRUMENT};
pub const VISIBILITY: &str = "visible_plugin-ml-12-bit";
const STATE: &str = "ml-12-bit-document";
const BANK_SIZE: usize = 8;
const PAD_COUNT: usize = BANK_SIZE * 4;
const KEY_RANGE: u8 = 24;
const TRIM_SCALE: f32 = 32768.0;

fn legacy_slice_count() -> usize {
    BANK_SIZE
}

fn read_drums<'de, D: serde::Deserializer<'de>>(d: D) -> Result<[String; PAD_COUNT], D::Error> {
    let mut items = Vec::<String>::deserialize(d)?.into_iter();
    Ok(std::array::from_fn(|_| items.next().unwrap_or_default()))
}

fn read_pads<'de, D: serde::Deserializer<'de>>(d: D) -> Result<[[Pad; PAD_COUNT]; 2], D::Error> {
    let banks = <[Vec<Pad>; 2]>::deserialize(d)?;
    Ok(banks.map(|items| {
        let mut items = items.into_iter();
        std::array::from_fn(|_| items.next().unwrap_or_default())
    }))
}

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Enum)]
enum Engine {
    #[default]
    #[name = "SP-1200"]
    Sp1200,
    #[name = "S950"]
    S950,
}

impl Engine {
    fn name(self) -> &'static str {
        match self {
            Self::Sp1200 => "SP-1200",
            Self::S950 => "S950",
        }
    }

    fn capture_rate(self, rate: f32) -> Option<u32> {
        if self == Self::Sp1200 {
            return None;
        }
        // Reuse the host automation parameter and anchor each hardware default at the same knob position.
        let t = ((rate - dsp::HARDWARE_RATE) / (48_000.0 - dsp::HARDWARE_RATE)).max(0.0);
        let lower = ((dsp::HARDWARE_RATE - rate) / (dsp::HARDWARE_RATE - 4_000.0)).max(0.0);
        Some((32_000.0 + t * 16_000.0 - lower * 24_500.0).round() as u32)
    }
}

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
enum Mode {
    #[default]
    Drum,
    Chop,
    Instrument,
}
impl Mode {
    fn index(self) -> usize {
        usize::from(self == Self::Chop)
    }
}
#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
enum Assign {
    #[default]
    Mix,
    Tune,
    Filter,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(default)]
struct Pad {
    level: f32,
    tune: f32,
    filter: f32,
    use_s950: bool,
    s950: u8,
    decay: f32,
    attack: Option<f32>,
    output: u8,
    reverse: bool,
}
impl Default for Pad {
    fn default() -> Self {
        Self {
            level: 0.78,
            tune: 0.0,
            filter: 1.0,
            use_s950: false,
            s950: s950::BYPASS,
            decay: 3.0,
            attack: None,
            output: 0,
            reverse: false,
        }
    }
}
impl Pad {
    fn with_shared_attack(mut self, attack: Option<f32>) -> Self {
        self.attack = self.attack.or(attack);
        self
    }

    fn split_output(self, index: usize) -> usize {
        if self.output == 0 {
            index + 1
        } else {
            usize::from(self.output)
        }
    }

    fn checked(mut self) -> Self {
        self.level = self.level.clamp(0.0, 1.0);
        self.tune = self.tune.clamp(-24.0, 24.0);
        self.filter = self.filter.clamp(0.02, 1.0);
        self.s950 = self.s950.min(s950::BYPASS);
        self.decay = self.decay.clamp(0.03, 12.0);
        self.attack = self.attack.map(|seconds| seconds.clamp(0.0, 3.0));
        self.output = self.output.min(PAD_COUNT as u8);
        self
    }
}

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
enum AutoSlice {
    /// Preserve the original bank grid and trigger mapping in older projects.
    #[default]
    Legacy,
    Dull,
    Medium,
    Sharp,
    Off,
}

impl AutoSlice {
    fn label(self) -> &'static str {
        match self {
            Self::Legacy => "Classic",
            Self::Dull => "Dull",
            Self::Medium => "Medium",
            Self::Sharp => "Sharp",
            Self::Off => "Off",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
struct Instrument {
    root: u8,
    pad: Pad,
}

impl Default for Instrument {
    fn default() -> Self {
        Self {
            root: 60,
            pad: Pad::default(),
        }
    }
}

impl Instrument {
    fn root(&self) -> u8 {
        self.root.clamp(KEY_RANGE, 127 - KEY_RANGE)
    }
}

#[derive(Debug, Clone, Copy)]
enum Audition {
    Pad(usize),
    Key(u8),
    Release(u8),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
struct Media {
    kit: usize,
    #[serde(default)]
    shared_kit: bool,
    library_kit: String,
    #[serde(deserialize_with = "read_drums")]
    drums: [String; PAD_COUNT],
    loop_path: String,
    zero_cross: bool,
    sensitivity: f32,
    cuts: Option<Vec<f32>>,
    #[serde(default = "legacy_slice_count")]
    slice_count: usize,
    removed_slices: u32,
    auto_slice: AutoSlice,
    instrument_path: String,
    trim: [[u16; PAD_COUNT]; 2],
    instrument_trim: u16,
}

impl Media {
    fn kit_index(&self, engine: Engine) -> usize {
        let kit = self.kit.min(2);
        if !self.shared_kit && engine == Engine::S950 { 2 - kit } else { kit }
    }
}

impl Default for Media {
    fn default() -> Self {
        Self {
            kit: 0,
            shared_kit: true,
            library_kit: String::new(),
            drums: Default::default(),
            loop_path: String::new(),
            zero_cross: true,
            sensitivity: 0.6,
            cuts: None,
            slice_count: PAD_COUNT,
            removed_slices: 0,
            auto_slice: AutoSlice::Legacy,
            instrument_path: String::new(),
            trim: [[0; PAD_COUNT]; 2],
            instrument_trim: 0,
        }
    }
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
struct EngineBank {
    mode: Mode,
    selected: usize,
    media: Media,
    #[serde(deserialize_with = "read_pads")]
    pads: [[Pad; PAD_COUNT]; 2],
    names: [[String; PAD_COUNT]; 2],
    instrument: Instrument,
    bpm: Option<f32>,
    beats: Option<u16>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
struct Document {
    engine: Engine,
    // Missing in legacy saves, where an untouched pad inherited an engine-specific default.
    #[serde(skip_serializing_if = "Option::is_none")]
    shared_attack: Option<f32>,
    other: EngineBank,
    mode: Mode,
    assign: Assign,
    selected: usize,
    media: Media,
    #[serde(deserialize_with = "read_pads")]
    pads: [[Pad; PAD_COUNT]; 2],
    names: [[String; PAD_COUNT]; 2],
    instrument: Instrument,
    bpm: Option<f32>,
    beats: Option<u16>,
}
impl Document {
    fn switch_engine(&mut self, resonance: f32) {
        // Resolve the audible default once. Explicit pad and instrument attacks still take precedence.
        self.shared_attack.get_or_insert_with(|| dsp::attack_seconds(Pad::default(), self.engine, resonance));
        // Older projects stored factory kit numbers relative to their engine.
        self.media.kit = self.media.kit_index(self.engine);
        self.media.shared_kit = true;
        self.engine = match self.engine {
            Engine::Sp1200 => Engine::S950,
            Engine::S950 => Engine::Sp1200,
        };
    }

    fn restore_legacy_bank(&mut self) {
        std::mem::swap(&mut self.mode, &mut self.other.mode);
        std::mem::swap(&mut self.selected, &mut self.other.selected);
        std::mem::swap(&mut self.media, &mut self.other.media);
        std::mem::swap(&mut self.pads, &mut self.other.pads);
        std::mem::swap(&mut self.names, &mut self.other.names);
        std::mem::swap(&mut self.instrument, &mut self.other.instrument);
        std::mem::swap(&mut self.bpm, &mut self.other.bpm);
        std::mem::swap(&mut self.beats, &mut self.other.beats);
        let saved_engine = if self.engine == Engine::Sp1200 { Engine::S950 } else { Engine::Sp1200 };
        self.media.kit = self.media.kit_index(saved_engine);
        self.media.shared_kit = true;
    }

    fn choose_library_kit(&mut self, kit: library::Kit) {
        self.choose_kit(0);
        self.media.library_kit = kit.name;
        self.media.drums = kit.samples;
    }

    fn load(&mut self, path: &str, target: Option<usize>) {
        if self.mode == Mode::Instrument && target.is_none() {
            self.media.instrument_path = path.into();
            self.media.instrument_trim = 0;
        } else if let Some(pad) = target {
            let pad = pad.min(PAD_COUNT - 1);
            self.mode = Mode::Drum;
            self.selected = pad;
            self.media.drums[pad] = path.into();
            let output = self.pads[0][pad].output;
            self.pads[0][pad] = Pad {
                output,
                ..Pad::default()
            };
            self.names[0][pad].clear();
            self.media.trim[0][pad] = 0;
        } else {
            self.mode = Mode::Chop;
            self.selected = 0;
            self.media.loop_path = path.into();
            self.names[1] = Default::default();
            self.media.trim[1] = [0; PAD_COUNT];
            self.bpm = None;
            self.beats = None;
            self.auto_slice();
        }
    }

    fn slice_edit(&mut self, current: &[f32], remove: Option<usize>, insert: Option<f32>) {
        let active: Vec<_> = current
            .iter()
            .copied()
            .enumerate()
            .filter(|(index, _)| self.media.removed_slices & (1 << index) == 0)
            .collect();
        if let Some(index) = remove
            && (active.len() <= 1 || !active.iter().any(|&(i, _)| i == index))
        {
            return;
        }
        if let Some(at) = insert
            && (active.len() >= PAD_COUNT
                || !(0.0..1.0).contains(&at)
                || active.iter().any(|&(_, time)| (time - at).abs() < 0.00001))
        {
            return;
        }
        let selected = self.selected();
        let mut slots: Vec<_> = active
            .into_iter()
            .filter(|(i, _)| Some(*i) != remove)
            .map(|(i, at)| (at, Some(i)))
            .collect();
        if let Some(at) = insert {
            let at_index = slots.partition_point(|entry| entry.0 < at);
            slots.insert(at_index, (at, None));
            self.selected = at_index;
        } else {
            self.selected = slots
                .iter()
                .position(|&(_, old)| old == Some(selected))
                .unwrap_or_else(|| selected.saturating_sub(1))
                .min(slots.len().saturating_sub(1));
        }
        let mut pads = [Pad::default(); PAD_COUNT];
        let mut trims = [0; PAD_COUNT];
        let mut names: [String; PAD_COUNT] = Default::default();
        for (next, &(_, old)) in slots.iter().enumerate() {
            if let Some(old) = old {
                pads[next] = self.pads[1][old];
                trims[next] = self.media.trim[1][old];
                names[next] = std::mem::take(&mut self.names[1][old]);
            }
        }
        self.pads[1] = pads;
        self.media.trim[1] = trims;
        self.names[1] = names;
        self.media.slice_count = slots.len();
        self.media.cuts = Some(slots.into_iter().map(|(at, _)| at).collect());
        self.media.removed_slices = 0;
    }

    fn selected(&self) -> usize {
        self.selected.min(PAD_COUNT - 1)
    }
    fn bank_start(&self) -> usize {
        self.selected() / BANK_SIZE * BANK_SIZE
    }

    fn auto_slice(&mut self) {
        self.media.cuts = (self.media.auto_slice == AutoSlice::Off).then(|| vec![0.0]);
        self.media.slice_count = if self.media.auto_slice == AutoSlice::Off {
            1
        } else {
            PAD_COUNT
        };
        self.media.removed_slices = 0;
    }

    fn choose_kit(&mut self, kit: usize) {
        self.media.kit = kit;
        self.media.shared_kit = true;
        self.media.library_kit.clear();
        if kit == 1 {
            self.mode = Mode::Chop;
            self.media.loop_path.clear();
            self.bpm = None;
            self.beats = None;
            self.media.trim[1] = [0; PAD_COUNT];
            self.auto_slice();
            self.names[1] = Default::default();
            self.pads[1] = [Pad::default(); PAD_COUNT];
        } else {
            self.mode = Mode::Drum;
            self.media.drums = Default::default();
            self.media.trim[0] = [0; PAD_COUNT];
            self.names[0] = Default::default();
            self.pads[0] = [Pad::default(); PAD_COUNT];
        }
        self.selected = 0;
    }
}

#[derive(Params)]
struct Controls {
    #[persist = "screen"]
    screen: Arc<EguiState>,
    #[persist = "ml-12-bit-document"]
    document: Arc<RwLock<Document>>,
    #[id = "edit"]
    edit: BoolParam,
    #[nested]
    tone: Tone,
}

#[derive(Params)]
struct Tone {
    #[id = "drive"]
    drive: FloatParam,
    #[id = "sample-rate"]
    rate: FloatParam,
    #[id = "crunch"]
    bits: FloatParam,
    #[id = "cutoff"]
    cutoff: FloatParam,
    #[id = "resonance"]
    resonance: FloatParam,
    #[id = "master"]
    master: FloatParam,
    #[id = "classic"]
    classic: BoolParam,
    #[id = "filter-on"]
    filter: BoolParam,
}

impl Default for Controls {
    fn default() -> Self {
        Self {
            screen: EguiState::from_size(editor::WIDTH, editor::HEIGHT),
            document: Arc::new(RwLock::new(Document::default())),
            edit: BoolParam::new("Sampler edit", false).hide().non_automatable(),
            tone: Tone::default(),
        }
    }
}

impl Default for Tone {
    fn default() -> Self {
        Self {
            drive: FloatParam::new("Drive", 2.2, FloatRange::Linear { min: 1.0, max: 6.0 }),
            rate: FloatParam::new(
                "Sample rate",
                dsp::HARDWARE_RATE,
                FloatRange::Skewed {
                    min: 4_000.0,
                    max: 48_000.0,
                    factor: FloatRange::skew_factor(-1.5),
                },
            )
            .with_unit(" Hz"),
            bits: FloatParam::new(
                "Crunch",
                12.0,
                FloatRange::Linear {
                    min: 4.0,
                    max: 16.0,
                },
            )
            .with_unit(" bit"),
            cutoff: FloatParam::new(
                "Cutoff",
                9_200.0,
                FloatRange::Skewed {
                    min: 80.0,
                    max: 18_000.0,
                    factor: FloatRange::skew_factor(-2.5),
                },
            )
            .with_unit(" Hz"),
            resonance: FloatParam::new(
                "Resonance",
                0.10,
                FloatRange::Linear {
                    min: 0.0,
                    max: 0.92,
                },
            ),
            master: FloatParam::new("Master", 0.80, FloatRange::Linear { min: 0.0, max: 1.0 }),
            classic: BoolParam::new("Classic pitch", true),
            filter: BoolParam::new("Output filter", true),
        }
    }
}

struct Shared {
    playable: RwLock<Arc<media::Prepared>>,
    audition: crossbeam_queue::ArrayQueue<Audition>,
    lights: AtomicU32,
    notes: AtomicU64,
    clip: AtomicBool,
}

pub struct Sampler {
    p: Arc<Controls>,
    shared: Arc<Shared>,
    audio: Arc<media::Prepared>,
    pads: [Pad; PAD_COUNT],
    pad_levels: [Glide; PAD_COUNT],
    master_level: Glide,
    mode: Mode,
    engine: Engine,
    root: u8,
    ready: bool,
    voices: [dsp::Voice; 16],
    rate: f32,
    sequence: u64,
}

impl Default for Sampler {
    fn default() -> Self {
        let p = Arc::new(Controls::default());
        let default = media::factory();
        let shared = Arc::new(Shared {
            playable: RwLock::new(default.clone()),
            audition: crossbeam_queue::ArrayQueue::new(64),
            lights: AtomicU32::new(0),
            notes: AtomicU64::new(0),
            clip: AtomicBool::new(false),
        });
        media::start_worker(Arc::downgrade(&p), Arc::downgrade(&shared));
        let master_level = Glide::new(p.tone.master.value());
        Self {
            p,
            shared,
            audio: default,
            pads: Default::default(),
            pad_levels: [Glide::new(Pad::default().level); PAD_COUNT],
            master_level,
            mode: Mode::Drum,
            engine: Engine::Sp1200,
            root: 60,
            ready: true,
            voices: Default::default(),
            rate: 48_000.0,
            sequence: 0,
        }
    }
}

impl Sampler {
    fn strike(&mut self, pad: usize, velocity: f32) {
        self.start(pad, None, velocity);
    }

    fn start(&mut self, pad: usize, note: Option<u8>, velocity: f32) {
        if !self.ready || (self.mode == Mode::Instrument) != note.is_some() {
            return;
        }
        let tune = note.map(|note| i16::from(note) - i16::from(self.root));
        if tune.is_some_and(|tune| tune.abs() > i16::from(KEY_RANGE)) {
            return;
        }
        let Some(r) = self.audio.region(self.mode, pad) else {
            return;
        };
        let voice = if self.engine == Engine::S950 {
            let voices = &mut self.voices[..rj950::VOICES];
            for voice in voices.iter_mut() {
                if note.is_none() && voice.chokes(pad, self.mode == Mode::Chop) {
                    voice.release();
                }
            }
            voices.iter_mut().min_by_key(|voice| voice.priority())
        } else {
            self.voices.iter_mut().min_by_key(|voice| voice.priority())
        };
        if let Some(voice) = voice {
            self.sequence = self.sequence.wrapping_add(1);
            voice.start(r, pad, velocity, self.sequence);
            if let (Some(note), Some(tune)) = (note, tune) {
                voice.play_note(note, tune as f32);
            }
        }
    }

    fn release_note(&mut self, note: u8) {
        for voice in &mut self.voices {
            if voice.active_note() == Some(note) {
                voice.release();
            }
        }
    }

    fn gain_ramps(&mut self, frames: usize) -> ([Ramp; PAD_COUNT], Ramp) {
        let limit = plugin_limit(self.rate as u32);
        let pads =
            std::array::from_fn(|i| self.pad_levels[i].block(self.pads[i].level, frames, limit));
        let master = self
            .master_level
            .block(self.p.tone.master.value(), frames, limit);
        (pads, master)
    }

    fn sync(&mut self) {
        if let Ok(samples) = self.shared.playable.try_read()
            && !Arc::ptr_eq(&samples, &self.audio)
        {
            self.audio = samples.clone();
        }
        let (mut mode, mut engine) = (self.mode, self.engine);
        if let Ok(doc) = self.p.document.try_read() {
            mode = doc.mode;
            engine = doc.engine;
            self.ready = doc.media == self.audio.media && engine == self.audio.engine;
            self.root = doc.instrument.root();
            if mode == Mode::Instrument {
                self.pads[0] = doc.instrument.pad.with_shared_attack(doc.shared_attack).checked();
            } else {
                self.pads = doc.pads[mode.index()].map(|pad| pad.with_shared_attack(doc.shared_attack).checked());
            }
        }
        if self.mode != mode || self.engine != engine {
            self.voices = Default::default();
            self.pad_levels = self.pads.map(|pad| Glide::new(pad.level));
            self.mode = mode;
            self.engine = engine;
        }
    }
}

impl Plugin for Sampler {
    const NAME: &'static str = NAME;
    const VENDOR: &'static str = "ML Studio";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");
    const MIDI_INPUT: MidiConfig = MidiConfig::Basic;
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
        main_input_channels: None,
        main_output_channels: NonZeroU32::new(2),
        aux_output_ports: &[NonZeroU32::new(2).unwrap(); PAD_COUNT],
        ..AudioIOLayout::const_default()
    }];
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.p.clone()
    }
    fn editor(&mut self, _: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        editor::create(self.p.clone(), self.shared.clone())
    }
    fn initialize(
        &mut self,
        _: &AudioIOLayout,
        config: &BufferConfig,
        _: &mut impl InitContext<Self>,
    ) -> bool {
        self.rate = config.sample_rate.max(8000.0);
        // Host project render can send notes before the media worker's first wake-up.
        let doc = self.p.document.read().unwrap().clone();
        let capture_rate = doc.engine.capture_rate(self.p.tone.rate.value());
        if !self.audio.matches(&doc, capture_rate) {
            let audio = Arc::new(media::Prepared::prepare(
                &doc.media,
                doc.engine,
                capture_rate,
                Some(&self.audio),
            ));
            *self.shared.playable.write().unwrap() = audio.clone();
            self.audio = audio;
        }
        self.sync();
        self.pad_levels = self.pads.map(|pad| Glide::new(pad.level));
        self.master_level = Glide::new(self.p.tone.master.value());
        true
    }
    fn reset(&mut self) {
        self.voices = Default::default();
        while self.shared.audition.pop().is_some() {}
        self.shared.lights.store(0, Ordering::Relaxed);
        self.shared.notes.store(0, Ordering::Relaxed);
    }
    fn process(
        &mut self,
        buffer: &mut Buffer,
        aux: &mut AuxiliaryBuffers,
        ctx: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        self.sync();
        while let Some(action) = self.shared.audition.pop() {
            match action {
                Audition::Pad(pad) => self.strike(pad, 1.0),
                Audition::Key(note) => self.start(0, Some(note), 1.0),
                Audition::Release(note) => self.release_note(note),
            }
        }
        let clock = dsp::Clock {
            rate: self.p.tone.rate.value(),
            drive: self.p.tone.drive.value(),
            bits: self.p.tone.bits.value(),
            vintage: self.p.tone.classic.value(),
        };
        let cutoff = self.p.tone.cutoff.value();
        let resonance = self.p.tone.resonance.value();
        let (mut pad_levels, mut master_level) = self.gain_ramps(buffer.samples());
        let mut pads = self.pads;
        let filter = self.p.tone.filter.value();
        let mut event = ctx.next_event();
        let separate = self.mode == Mode::Drum && !aux.outputs.is_empty();
        for port in &mut *aux.outputs {
            for channel in port.as_slice() {
                channel.fill(0.0);
            }
        }
        let mut lit = 0;
        let mut peak: f32 = 0.0;
        for (i, channels) in buffer.iter_samples().enumerate() {
            while let Some(e) = event.filter(|e| e.timing() as usize <= i) {
                match e {
                    NoteEvent::NoteOn { note, velocity, .. }
                        if velocity > 0.0 && self.mode == Mode::Instrument =>
                    {
                        self.start(0, Some(note), velocity);
                    }
                    NoteEvent::NoteOff { note, .. } | NoteEvent::NoteOn { note, .. }
                        if self.mode == Mode::Instrument =>
                    {
                        self.release_note(note)
                    }
                    NoteEvent::NoteOn { note, velocity, .. } if velocity > 0.0 => {
                        if let Some(n) = note
                            .checked_sub(dsp::ROOT_KEY)
                            .filter(|n| usize::from(*n) < PAD_COUNT)
                        {
                            self.strike(usize::from(n), velocity);
                        }
                    }
                    NoteEvent::MidiCC { cc: 120 | 123, .. } => self.voices = Default::default(),
                    _ => {}
                }
                event = ctx.next_event();
            }
            for (pad, level) in pads.iter_mut().zip(&mut pad_levels) {
                pad.level = level.next();
            }
            let mut mixed = 0.0;
            let mut active = 0;
            let mut separated = [0.0; PAD_COUNT];
            for voice in &mut self.voices {
                let (pcm, mask) = voice.run(&pads, &clock, self.rate, cutoff, resonance, filter);
                active |= mask;
                let output = if separate && mask != 0 {
                    let pad = mask.trailing_zeros() as usize;
                    pads[pad].split_output(pad)
                } else {
                    0
                };
                if output != 0 && output <= aux.outputs.len() {
                    separated[output - 1] += pcm;
                } else {
                    mixed += pcm;
                }
            }
            lit = active;
            let gain = master_level.next();
            let pcm = mixed * gain;
            peak = peak.max(pcm.abs());
            let pcm = pcm.clamp(-1.0, 1.0);
            if separate {
                for (port, sum) in aux.outputs.iter_mut().zip(separated) {
                    if sum == 0.0 {
                        continue;
                    }
                    let sample = sum * gain;
                    peak = peak.max(sample.abs());
                    for channel in port.as_slice() {
                        channel[i] = sample.clamp(-1.0, 1.0);
                    }
                }
            }
            for channel in channels {
                *channel = pcm;
            }
        }
        self.shared.lights.store(lit, Ordering::Relaxed);
        let notes = if self.mode == Mode::Instrument {
            let low = self.root - KEY_RANGE;
            self.voices
                .iter()
                .filter_map(|voice| voice.active_note())
                .filter_map(|note| {
                    note.checked_sub(low)
                        .filter(|&offset| offset <= KEY_RANGE * 2)
                })
                .fold(0_u64, |bits, offset| bits | (1 << offset))
        } else {
            0
        };
        self.shared.notes.store(notes, Ordering::Relaxed);
        if peak >= 0.995 {
            self.shared.clip.store(true, Ordering::Relaxed);
        }
        ProcessStatus::KeepAlive
    }
}

impl ClapPlugin for Sampler {
    const CLAP_ID: &'static str = ID;
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("12-bit drum sampler, slicer and pitched sample instrument");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::Instrument,
        ClapFeature::Sampler,
        ClapFeature::Stereo,
    ];
}

os_plugkit::linked_clap_entry!(Sampler);

/// Host Browser drop fallback when no native editor is open.
pub fn with_sample(blob: &[u8], path: &str) -> Option<Vec<u8>> {
    let mut state: serde_json::Value = serde_json::from_slice(blob.get(8..)?).ok()?;
    let fields = state.get_mut("fields")?.as_object_mut()?;
    let mut doc: Document = fields
        .get(STATE)
        .and_then(serde_json::Value::as_str)
        .and_then(|json| serde_json::from_str(json).ok())
        .unwrap_or_default();
    let pad = (doc.mode == Mode::Drum).then(|| doc.selected());
    doc.load(path, pad);
    fields.insert(
        STATE.into(),
        serde_json::Value::String(serde_json::to_string(&doc).ok()?),
    );
    let bytes = serde_json::to_vec(&state).ok()?;
    let mut out = (bytes.len() as u64).to_le_bytes().to_vec();
    out.extend(bytes);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slice_edits_compact_pad_names_settings_and_trim_across_banks() {
        let mut doc = Document::default();
        doc.mode = Mode::Chop;
        let cuts: Vec<_> = (0..10).map(|i| i as f32 / 10.0).collect();
        doc.media.removed_slices = 1 << 2;
        doc.names[1][8] = "Snare tail".into();
        doc.pads[1][8].tune = -7.0;
        doc.media.trim[1][8] = 100;
        doc.selected = 8;
        doc.slice_edit(&cuts, Some(4), None);
        assert_eq!(doc.media.removed_slices, 0);
        assert_eq!(doc.selected(), 6);
        assert_eq!(doc.names[1][6], "Snare tail");
        assert_eq!(doc.pads[1][6].tune, -7.0);
        assert_eq!(doc.media.trim[1][6], 100);
        let cuts = doc.media.cuts.clone().unwrap();
        assert_eq!(cuts, vec![0.0, 0.1, 0.3, 0.5, 0.6, 0.7, 0.8, 0.9]);
        doc.slice_edit(&cuts, None, Some(0.65));
        assert_eq!(doc.media.slice_count, 9);
        assert_eq!(doc.selected(), 5);
        assert_eq!(doc.names[1][7], "Snare tail");
        doc.media.auto_slice = AutoSlice::Off;
        doc.load("new loop.wav", None);
        assert_eq!(doc.media.cuts, Some(vec![0.0]));
        assert_eq!(doc.media.slice_count, 1);
    }

    #[test]
    fn engine_switch_keeps_samples_selection_and_legacy_bank_across_save() {
        let mut doc: Document = serde_json::from_str(
            r#"{"mode":"Drum","selected":3,"media":{"kit":2,"drums":["kick.wav","","","hat.wav","","","",""]}}"#,
        ).unwrap();
        assert_eq!(doc.engine, Engine::Sp1200);
        doc.pads[0][3].s950 = 45;
        let mut original = doc.clone();
        original.media.shared_kit = true;
        doc.switch_engine(0.10);
        assert_eq!(doc.engine, Engine::S950);
        assert_eq!(doc.engine.capture_rate(dsp::HARDWARE_RATE), Some(32_000));
        assert_eq!(doc.media, original.media);
        assert_eq!(doc.selected(), original.selected());
        assert_eq!(doc.pads, original.pads);
        doc.mode = Mode::Chop;
        doc.load("shared-loop.wav", None);
        doc.other.media.loop_path = "older-bank.wav".into();
        let mut reopened: Document =
            serde_json::from_str(&serde_json::to_string(&doc).unwrap()).unwrap();
        assert_eq!(reopened, doc);
        reopened.switch_engine(0.10);
        assert_eq!(reopened.media.loop_path, "shared-loop.wav");
        assert_eq!(reopened.mode, Mode::Chop);
        reopened.restore_legacy_bank();
        assert_eq!(reopened.media.loop_path, "older-bank.wav");
        reopened.restore_legacy_bank();
        reopened.switch_engine(0.10);
        assert_eq!(reopened, doc);
    }


    #[test]
    fn engine_switch_shares_attack_decay_trim_and_mix_in_all_modes() {
        let resonance = 0.62;
        for start in [Engine::Sp1200, Engine::S950] {
            let mut doc = Document {
                engine: start,
                mode: Mode::Instrument,
                selected: 25,
                ..Document::default()
            };
            doc.pads[0][25] = Pad { attack: Some(0.018), decay: 0.46, level: 0.35, ..Pad::default() };
            doc.pads[1][17] = Pad { decay: 1.24, level: 0.67, ..Pad::default() };
            doc.instrument.pad = Pad { attack: Some(0.120), decay: 2.67, level: 0.43, ..Pad::default() };
            doc.media.trim[0][25] = 349;
            doc.media.trim[1][17] = 1740;
            doc.media.instrument_trim = 790;
            doc.other.pads[0][25].level = 0.92;
            doc.other.media.trim[0][25] = 14_000;
            let original = doc.clone();
            let legacy = serde_json::to_string(&doc).unwrap();
            assert!(!legacy.contains("shared_attack"));
            let expected = dsp::attack_seconds(Pad::default(), start, resonance);
            assert_eq!(doc.shared_attack, None);

            doc.switch_engine(resonance);
            assert_ne!(doc.engine, start);
            assert_eq!(doc.shared_attack, Some(expected));
            assert_eq!(doc.pads, original.pads);
            assert_eq!(doc.instrument, original.instrument);
            assert_eq!(doc.media.trim, original.media.trim);
            assert_eq!(doc.media.instrument_trim, original.media.instrument_trim);
            assert_eq!((doc.mode, doc.selected), (Mode::Instrument, 25));

            // Edits made while the other engine is selected use the same pad state.
            doc.pads[1][17].level = 0.29;
            doc.pads[1][17].decay = 0.78;
            doc.media.trim[1][17] = 2_500;
            let undo = doc.clone();
            let serialized = serde_json::to_string(&doc).unwrap();
            assert_eq!(serialized.matches("shared_attack").count(), 1);
            let mut reopened: Document = serde_json::from_str(&serialized).unwrap();
            assert_eq!(reopened, undo);
            let mut sampler = Sampler::default();
            for _ in 0..2 {
                reopened.switch_engine(0.90);
                for (mode, index, attack, decay, mix) in [
                    (Mode::Drum, 25, 0.018, 0.46, 0.35),
                    (Mode::Chop, 17, expected, 0.78, 0.29),
                    (Mode::Instrument, 0, 0.120, 2.67, 0.43),
                ] {
                    reopened.mode = mode;
                    *sampler.p.document.write().unwrap() = reopened.clone();
                    sampler.sync();
                    let pad = sampler.pads[index];
                    assert_eq!(dsp::attack_seconds(pad, reopened.engine, 0.90), attack);
                    assert_eq!((pad.decay, pad.level), (decay, mix));
                }
                assert_eq!(reopened.media.trim[1][17], 2_500);
                assert_eq!(reopened.media.trim[0][25], 349);
                assert_eq!(reopened.media.instrument_trim, 790);
                assert_eq!(reopened.other, original.other);
            }
        }
    }


    #[test]
    fn old_pad_parameters_and_slice_positions_survive_bank_expansion() {
        let defaults = serde_json::to_value(Pad::default()).unwrap();
        let mut pads = vec![vec![defaults; BANK_SIZE]; 2];
        pads[1][7]["tune"] = serde_json::json!(-7.0);
        let mut doc: Document = serde_json::from_value(serde_json::json!({
            "mode": "Chop", "selected": 7, "pads": pads,
            "media": {"cuts": [0.0, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.8], "zero_cross": false}
        }))
        .unwrap();
        assert_eq!(doc.pads[1][7].tune, -7.0);
        assert_eq!(doc.pads[1][31], Pad::default());
        let data = media::Prepared::prepare(&doc.media, doc.engine, None, None);
        let end = data.loop_audio.as_ref().unwrap().sample.frames() as f32;
        assert_eq!(data.region(Mode::Chop, 7).unwrap().start, 0.8 * end);
        assert!(data.region(Mode::Chop, 8).is_none());
        doc.auto_slice();
        doc.media.removed_slices = 1 << 8;
        doc.names[1][31] = "Last chop".into();
        doc.selected = 31;
        let data = media::Prepared::prepare(&doc.media, doc.engine, None, None);
        assert_eq!(doc.bank_start(), 24);
        assert_eq!(data.cuts.len(), 32);
        assert!(data.region(Mode::Chop, 8).is_none());
        assert_eq!(
            data.region(Mode::Chop, 7).unwrap().end,
            data.region(Mode::Chop, 9).unwrap().start
        );
        assert!(data.region(Mode::Chop, 31).is_some());
        assert_eq!(
            serde_json::from_str::<Document>(&serde_json::to_string(&doc).unwrap()).unwrap(),
            doc
        );
    }

    #[test]
    fn same_midi_note_produces_different_nonzero_output_on_both_engines() {
        let doc = Document::default();
        let mut outputs = Vec::new();
        for engine in [Engine::Sp1200, Engine::S950] {
            // Keep the *same* audio in both renderings to isolate the engine.
            let raw = media::Prepared::prepare(&doc.media, Engine::Sp1200, None, None);
            let mut region = raw.region(Mode::Drum, 0).unwrap();
            if let Some(rate) = engine.capture_rate(dsp::HARDWARE_RATE) {
                region.capture = Some(Arc::new(rj950::Capture::new(&region.audio.sample, rate)));
            }
            let mut voice = dsp::Voice::default();
            voice.start(region, 0, 1.0, 1);
            let clock = dsp::Clock {
                rate: dsp::HARDWARE_RATE,
                drive: 1.0,
                bits: 12.,
                vintage: true,
            };
            let render: Vec<_> = (0..4800)
                .map(|_| {
                    voice
                        .run(&doc.pads[0], &clock, 48_000., 9_200., 0.1, true)
                        .0
                })
                .collect();
            assert!(render.iter().all(|s| s.is_finite()));
            assert!(render.iter().any(|s| s.abs() > 0.02));
            outputs.push(render);
        }
        let delta = outputs[0]
            .iter()
            .zip(&outputs[1])
            .map(|(a, b)| (a - b).abs())
            .sum::<f32>();
        assert!(delta > 10.0, "{delta}");
    }

    #[test]
    fn pad_volume_moves_smoothly_in_both_directions_across_audio_blocks() {
        let mut sampler = Sampler::default();
        sampler.pad_levels[0] = Glide::new(1.0);
        sampler.pads[0].level = 0.0;
        let (mut down, _) = sampler.gain_ramps(256);
        assert_eq!(down[0].first(), 1.0);
        assert!(down[0].step() < 0.0 && down[0].step() >= -0.001);
        let last = (0..256).map(|_| down[0].next()).last().unwrap();
        sampler.pads[0].level = 1.0;
        let (up, _) = sampler.gain_ramps(256);
        assert!((up[0].first() - last).abs() <= 0.001);
        assert!(up[0].step() > 0.0 && up[0].step() <= 0.001);
        assert_eq!(up[1].step(), 0.0, "neighboring pad level stays steady");
    }
}
