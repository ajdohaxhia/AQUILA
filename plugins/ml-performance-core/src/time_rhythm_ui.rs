// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::{time_rhythm::*, time_rhythm_files as files};
use lemon_small_fx::{
    editor::{Btn, Mods},
    view::{Hit, Model, ViewState},
};
use os_engine::sample::Sample;
use os_ui::{Canvas, Rect};
use std::{
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering::Relaxed},
        mpsc,
    },
};

#[path = "time_rhythm_view.rs"]
mod view;
pub(crate) use view::{CLASSIC, OPEN, background, open};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Pattern,
    Modulation,
    Effects,
}

#[derive(Clone, Copy)]
enum Field {
    Length,
    Rate,
    Clock,
    Swing,
    Action,
    Shape,
    Morph,
    Level,
    Ratchets,
    Offset,
    Crossover(usize),
    BandLane,
    Cutoff,
    Resonance,
    Pan,
    Gain,
    Size,
    Pitch,
    Scatter,
    Edge,
    Filter,
    Grit,
    GateDepth,
    BandMix,
    Chaos,
    CompTime,
    CompOut,
    CompBand(usize),
    HeatMode,
    HeatMix,
    Bias,
    DelayFeel,
    DelayTone,
    RoomSize,
    Decay,
    Damp,
    Pre,
    ShimmerPitch,
    Route(bool),
    Depth(bool),
    LfoShape,
    LfoRate,
    LfoPhase,
    Compressor,
    Drive,
    Delay,
    DelayRate,
    Feedback,
    Shift,
    Reverb,
    Shimmer,
}

const RATE_NAMES: &[&str] = &["1/64", "1/32", "1/16", "1/8", "1/4", "1/2", "1 bar"];
const LFO_RATES: &[&str] = &[
    "1/64", "1/32", "1/16", "1/8", "1/4", "1/2", "1 bar", "2 bars", "4 bars",
];
const ACTION_NAMES: &[&str] = &["Gate", "Repeat", "Reverse", "Grain"];
const SHAPE_NAMES: &[&str] = &["Hold", "Rise", "Fall", "Tent", "Pulse", "Sine", "Dip"];
const ROUTE_NAMES: &[&str] = &[
    "Off",
    "Cutoff",
    "Resonance",
    "Pan",
    "Gain",
    "Grain pitch",
    "Grain size",
    "Scatter",
    "Drive",
    "Delay",
    "Reverb",
    "Mix",
    "Gate depth",
    "Band mix",
    "Grit",
    "Chaos",
    "Feedback",
    "Dynamics",
    "Shimmer",
    "LFO 1 rate",
    "LFO 2 rate",
    "LFO 3 rate",
    "LFO 4 rate",
];

enum Value<'a> {
    Unsigned(&'a mut u8, i32, i32, &'static str),
    Signed(&'a mut i8, i32, i32, &'static str),
    Hertz(&'a mut u16, i32, i32),
    Seconds(&'a mut u16),
    Choice(&'a mut u8, &'static [&'static str]),
    Shape(&'a mut Shape),
    Action(&'a mut Action),
    Route(&'a mut Target),
}
impl Value<'_> {
    fn get(&self) -> i32 {
        match self {
            Self::Unsigned(v, ..) | Self::Choice(v, _) => i32::from(**v),
            Self::Signed(v, ..) => i32::from(**v),
            Self::Hertz(v, ..) | Self::Seconds(v) => i32::from(**v),
            Self::Shape(v) => **v as i32,
            Self::Action(v) => **v as i32,
            Self::Route(v) => **v as i32,
        }
    }
    fn options(&self) -> Option<&'static [&'static str]> {
        match self {
            Self::Choice(_, options) => Some(options),
            Self::Shape(_) => Some(SHAPE_NAMES),
            Self::Action(_) => Some(ACTION_NAMES),
            Self::Route(_) => Some(ROUTE_NAMES),
            _ => None,
        }
    }
    fn bounds(&self) -> (i32, i32) {
        match self {
            Self::Unsigned(_, min, max, _)
            | Self::Signed(_, min, max, _)
            | Self::Hertz(_, min, max) => (*min, *max),
            Self::Seconds(_) => (20, 1200),
            _ => (0, self.options().map_or(0, |all| all.len() - 1) as i32),
        }
    }
    fn label(&self) -> String {
        let value = self.get();
        if let Some(options) = self.options() {
            return options[value as usize].into();
        }
        match self {
            Self::Unsigned(_, _, _, unit) | Self::Signed(_, _, _, unit) => format!("{value}{unit}"),
            Self::Hertz(..) => format!("{value} Hz"),
            Self::Seconds(_) => format!("{:.1} s", value as f32 / 100.),
            _ => String::new(),
        }
    }
    fn set(&mut self, value: i32) {
        let (min, max) = self.bounds();
        let value = value.clamp(min, max);
        match self {
            Self::Unsigned(v, ..) | Self::Choice(v, _) => **v = value as u8,
            Self::Signed(v, ..) => **v = value as i8,
            Self::Hertz(v, ..) | Self::Seconds(v) => **v = value as u16,
            Self::Shape(v) => **v = Shape::ALL[value as usize],
            Self::Action(v) => **v = Action::ALL[value as usize],
            Self::Route(v) => **v = Target::ALL[value as usize],
        }
    }
}

impl Field {
    fn bind<'a>(self, patch: &'a mut Patch, state: &Local) -> Value<'a> {
        if let Self::Route(lfo) | Self::Depth(lfo) = self {
            let source = if lfo { LANES + state.lfo } else { state.lane };
            let route = patch.route(source, state.route_slot);
            return if matches!(self, Self::Route(_)) {
                Value::Route(&mut route.target)
            } else {
                Value::Signed(&mut route.depth, -100, 100, "%")
            };
        }
        let lane = &mut patch.lanes[state.lane];
        let step = &mut lane.steps[state.step];
        let global_tone = patch.global_filter
            && matches!(
                self,
                Self::Filter | Self::Cutoff | Self::Resonance | Self::Grit
            );
        let band = &mut patch.bands[if global_tone { 0 } else { state.band }];
        let lfo = &mut patch.lfos[state.lfo];
        let fx = &mut patch.fx;
        use Value::{Choice, Hertz, Signed as S, Unsigned as U};
        match self {
            Self::Length => U(&mut lane.length, 1, 16, ""),
            Self::Rate => Choice(&mut lane.rate, RATE_NAMES),
            Self::Clock => Choice(&mut lane.clock, &["Straight", "Triplet", "Dotted"]),
            Self::Swing => S(&mut lane.swing, -45, 45, "%"),
            Self::Action => Value::Action(&mut step.action),
            Self::Shape => Value::Shape(&mut step.shape),
            Self::Morph => U(&mut step.morph, 0, 100, "%"),
            Self::Level => U(&mut step.level, 0, 100, "%"),
            Self::Ratchets => U(&mut step.ratchets, 1, 8, ""),
            Self::Offset => S(&mut step.offset, -35, 35, ""),
            Self::Crossover(0) => Hertz(&mut patch.crossover[0], 40, 2000),
            Self::Crossover(_) => {
                let min = patch.crossover[0] + 100;
                Hertz(&mut patch.crossover[1], i32::from(min), 12000)
            }
            Self::BandLane => Choice(
                &mut band.lane,
                &[
                    "Lane 1", "Lane 2", "Lane 3", "Lane 4", "Lane 5", "Lane 6", "Lane 7", "Lane 8",
                ],
            ),
            Self::Cutoff => U(&mut band.cutoff, 0, 100, "%"),
            Self::Resonance => U(&mut band.resonance, 0, 100, "%"),
            Self::Pan => S(&mut band.pan, -100, 100, ""),
            Self::Gain => S(&mut band.gain, -100, 48, ""),
            Self::Size => U(&mut band.grain_size, 0, 100, "%"),
            Self::Pitch => S(&mut band.grain_pitch, -24, 24, " st"),
            Self::Scatter => U(&mut band.scatter, 0, 100, "%"),
            Self::Edge => U(&mut band.edge, 0, 100, "%"),
            Self::Route(_) | Self::Depth(_) => unreachable!(),
            Self::Filter => Choice(&mut band.filter, FILTERS),
            Self::Grit => U(&mut band.grit, 0, 100, "%"),
            Self::GateDepth => U(&mut band.depth, 0, 100, "%"),
            Self::BandMix => U(&mut band.mix, 0, 100, "%"),
            Self::Chaos => U(&mut patch.chaos_amount, 0, 100, "%"),
            Self::CompTime => U(&mut fx.comp_time, 0, 100, "%"),
            Self::CompOut => S(&mut fx.comp_out, -60, 24, ""),
            Self::CompBand(i) => U(&mut fx.comp_bands[i], 0, 100, "%"),
            Self::HeatMode => Choice(&mut fx.heat_mode, HEAT_MODES),
            Self::HeatMix => U(&mut fx.heat_mix, 0, 100, "%"),
            Self::Bias => S(&mut fx.bias, -50, 50, "%"),
            Self::DelayFeel => Choice(&mut fx.delay_feel, &["Straight", "Triplet", "Dotted"]),
            Self::DelayTone => U(&mut fx.delay_tone, 0, 100, "%"),
            Self::RoomSize => U(&mut fx.room_size, 0, 100, "%"),
            Self::Decay => Value::Seconds(&mut fx.decay),
            Self::Damp => U(&mut fx.damp, 0, 100, "%"),
            Self::Pre => U(&mut fx.pre, 0, 250, " ms"),
            Self::ShimmerPitch => S(&mut fx.shimmer_pitch, -24, 24, " st"),
            Self::LfoShape => Value::Shape(&mut lfo.shape),
            Self::LfoRate => Choice(&mut lfo.rate, LFO_RATES),
            Self::LfoPhase => U(&mut lfo.phase, 0, 100, "%"),
            Self::Compressor => U(&mut fx.compressor, 0, 100, "%"),
            Self::Drive => U(&mut fx.drive, 0, 100, "%"),
            Self::Delay => U(&mut fx.delay, 0, 100, "%"),
            Self::DelayRate => Choice(&mut fx.delay_rate, RATE_NAMES),
            Self::Feedback => U(&mut fx.feedback, 0, 90, "%"),
            Self::Shift => S(&mut fx.shift, -24, 24, ""),
            Self::Reverb => U(&mut fx.reverb, 0, 100, "%"),
            Self::Shimmer => U(&mut fx.shimmer, 0, 100, "%"),
        }
    }
    fn modulation(self) -> Option<Target> {
        use Field::*;
        Some(match self {
            Cutoff => Target::Cutoff,
            Resonance => Target::Resonance,
            Pan => Target::Pan,
            Gain => Target::Gain,
            Pitch => Target::GrainPitch,
            Size => Target::GrainSize,
            Scatter => Target::Scatter,
            Drive => Target::Drive,
            Delay => Target::Delay,
            Reverb => Target::Reverb,
            Grit => Target::Grit,
            GateDepth => Target::Depth,
            BandMix => Target::BandMix,
            Chaos => Target::Chaos,
            Feedback => Target::Feedback,
            Compressor => Target::Compressor,
            Shimmer => Target::Shimmer,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy)]
enum Command {
    Page(Page),
    Lane(usize),
    Step(usize),
    Toggle(usize),
    Band(usize),
    Lfo(usize),
    Field(Field),
    Pick(Field, i32),
    PresetMenu,
    Preset(usize),
    Copy,
    Paste,
    Vary(bool),
    Undo,
    Redo,
    Split(usize),
    Repeat(usize),
    BandControls,
    ChaosMenu,
    ChaosScope(usize),
    RouteSlot,
    FxToggle(usize),
    GlobalFilter,
    Bypass,
    Solo,
    Bipolar(bool),
    Upward,
    Import,
    Midi(bool),
    Bounce,
    Capture,
    CaptureWave,
    ExportMenu,
    RouteHandle(usize),
    #[cfg(windows)]
    DragWave,
}
#[derive(Clone, Copy)]
struct Region(Rect, Command);
#[derive(Clone, Copy)]
enum Menu {
    Field(Field, Rect),
    Preset(Rect),
    Chaos(Rect),
    Export(Rect),
}
#[derive(Clone, Copy)]
enum Drag {
    #[cfg(windows)]
    File {
        command: Command,
        start: (f32, f32),
    },
    Number {
        field: Field,
        y: f32,
        value: i32,
    },
    Step {
        index: usize,
        start: (f32, f32),
        mode: StepGesture,
        hover: usize,
    },
    Length {
        rect: Rect,
    },
    Route {
        lane: usize,
        x: f32,
        y: f32,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StepGesture {
    Pending,
    Morph,
    Ratchets,
    Timing,
    Copy,
}

struct Imported {
    sample: Arc<Sample>,
    waveform: [f32; files::POINTS],
}
enum Job {
    Import(usize, Lane, Result<(Imported, Lane), String>),
    Export(Result<String, String>),
}
struct Local {
    page: Page,
    lane: usize,
    step: usize,
    band: usize,
    lfo: usize,
    route_slot: usize,
    sound_controls: bool,
    capture_armed: bool,
    capture_ready: bool,
    #[cfg(windows)]
    saved_capture: Option<std::path::PathBuf>,
    #[cfg(windows)]
    pending_drag: Option<std::path::PathBuf>,
    mod_preview: [f32; Target::ALL.len()],
    menu: Option<Menu>,
    drag: Option<(Drag, Patch)>,
    regions: Vec<Region>,
    clipboard: Option<Lane>,
    history: Vec<Patch>,
    epoch: u64,
    redo: Vec<Patch>,
    job: Option<mpsc::Receiver<Job>>,
    imported: Option<Imported>,
    status: String,
    output: [i32; 2],
}
impl Default for Local {
    fn default() -> Self {
        Self {
            page: Page::Pattern,
            lane: 0,
            step: 0,
            band: 0,
            lfo: 0,
            route_slot: 0,
            sound_controls: false,
            capture_armed: false,
            capture_ready: false,
            #[cfg(windows)]
            saved_capture: None,
            #[cfg(windows)]
            pending_drag: None,
            mod_preview: [0.; Target::ALL.len()],
            menu: None,
            drag: None,
            regions: Vec::new(),
            clipboard: None,
            history: Vec::new(),
            redo: Vec::new(),
            epoch: 0,
            job: None,
            imported: None,
            status: String::new(),
            output: [1000, 0],
        }
    }
}
impl Local {
    fn edit(&mut self, shared: &Shared, before: Patch, patch: Patch) {
        if patch != before {
            shared.replace(patch);
            self.remember(shared, before);
        }
    }
    fn remember(&mut self, shared: &Shared, before: Patch) {
        if before == shared.read() {
            return;
        }
        if self.history.len() >= 48 {
            self.history.remove(0);
        }
        self.history.push(before);
        self.redo.clear();
        shared.mark_edit(&before);
    }
    fn undo(&mut self, shared: &Shared, redo: bool) {
        let (from, to) = if redo {
            (&mut self.redo, &mut self.history)
        } else {
            (&mut self.history, &mut self.redo)
        };
        if let Some(patch) = from.pop() {
            let before = shared.read();
            to.push(before);
            shared.replace(patch);
            shared.mark_edit(&before);
        }
    }
}

pub(crate) struct RhythmEditor {
    shared: Arc<Shared>,
    local: Mutex<Local>,
    drawn: AtomicU32,
}
impl RhythmEditor {
    pub fn new(shared: Arc<Shared>) -> Self {
        Self {
            shared,
            local: Mutex::new(Local::default()),
            drawn: AtomicU32::new(0),
        }
    }
    pub fn pending(&self) -> bool {
        let local = self.local.lock().unwrap();
        local.job.is_some()
            || local.capture_ready != self.shared.capture.ready()
            || (self.shared.display.load(Relaxed)
                && self.shared.frame.load(Relaxed) != self.drawn.load(Relaxed))
    }
    pub fn close(&self) {
        self.release(true);
        self.shared.display.store(false, Relaxed);
        self.shared.capture.set_armed(false);
        let mut local = self.local.lock().unwrap();
        local.menu = None;
        local.page = Page::Pattern;
    }
    pub fn dragging(&self) -> bool {
        self.local.lock().unwrap().drag.is_some()
    }

    fn drain(&self, local: &mut Local) {
        let Some(job) = &local.job else {
            return;
        };
        let job = match job.try_recv() {
            Ok(job) => job,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                local.status = "The file operation stopped".into();
                local.job = None;
                return;
            }
        };
        local.job = None;
        match job {
            Job::Import(index, original, Ok((imported, lane))) => {
                let before = self.shared.read();
                if original != before.lanes[index] || !before.enabled {
                    local.status =
                        "Lane changed during import. Import the audio again to apply it.".into();
                    return;
                }
                let mut patch = before;
                patch.lanes[index] = lane;
                local.status = format!("Extracted rhythm into Lane {}", index + 1);
                local.imported = Some(imported);
                local.edit(&self.shared, before, patch);
            }
            Job::Import(_, _, Err(error)) | Job::Export(Err(error)) => local.status = error,
            Job::Export(Ok(message)) => local.status = message,
        }
    }
    pub fn import(&self, path: &Path) {
        let mut local = self.local.lock().unwrap();
        if local.job.is_some() {
            return;
        }
        let index = local.lane;
        let lane = self.shared.read().lanes[index];
        let path = path.to_owned();
        let (sender, receiver) = mpsc::channel();
        local.job = Some(receiver);
        local.status = "Finding transients in the audio...".into();
        std::thread::spawn(move || {
            let result = files::import(&path, lane).map(|(sample, lane, waveform)| {
                (
                    Imported {
                        sample: Arc::new(sample),
                        waveform,
                    },
                    lane,
                )
            });
            let _ = sender.send(Job::Import(index, lane, result));
        });
    }
    fn dialog(&self, command: Command) {
        match command {
            Command::Import => {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("Audio loops", files::EXTENSIONS)
                    .pick_file()
                {
                    self.import(&path);
                }
            }
            Command::Midi(notes) => {
                if let Some(path) = rfd::FileDialog::new()
                    .set_file_name(if notes {
                        "Rhythm.mid"
                    } else {
                        "Rhythm CC1.mid"
                    })
                    .add_filter("MIDI", &["mid"])
                    .save_file()
                {
                    let mut local = self.local.lock().unwrap();
                    let lane = self.shared.read().lanes[local.lane];
                    let (tempo, bar) = self.tempo();
                    local.status = std::fs::write(path, files::midi(&lane, tempo, bar, notes))
                        .map_or_else(
                            |error| format!("Could not save MIDI ({error})"),
                            |_| "MIDI saved".into(),
                        );
                }
            }
            Command::CaptureWave => {
                let Some(sample) = self.shared.capture.snapshot() else {
                    return;
                };
                if let Some(path) = rfd::FileDialog::new()
                    .set_file_name("Time Shaper Capture.wav")
                    .add_filter("WAV", &["wav"])
                    .save_file()
                {
                    {
                        let mut local = self.local.lock().unwrap();
                        match files::write_wave(&path, &sample) {
                            Ok(()) => {
                                local.status = "Captured audio saved".into();
                                #[cfg(windows)]
                                {
                                    local.saved_capture = Some(path);
                                }
                            }
                            Err(error) => local.status = format!("Could not save WAV ({error})"),
                        }
                    }
                }
            }
            Command::Bounce => {
                let mut local = self.local.lock().unwrap();
                if local.job.is_some() {
                    return;
                }
                let Some(imported) = &local.imported else {
                    local.status = "Import an audio loop before bouncing a WAV".into();
                    return;
                };
                let (sample, lane, output) = (imported.sample.clone(), local.lane, local.output);
                drop(local);
                if let Some(path) = rfd::FileDialog::new()
                    .set_file_name("Time Shaper.wav")
                    .add_filter("WAV", &["wav"])
                    .save_file()
                {
                    let (tempo, bar) = self.tempo();
                    let patch = self.shared.read();
                    let (sender, receiver) = mpsc::channel();
                    let mut local = self.local.lock().unwrap();
                    local.job = Some(receiver);
                    local.status = "Rendering the imported audio...".into();
                    std::thread::spawn(move || {
                        let result = files::bounce(&path, &sample, patch, lane, tempo, bar, output)
                            .map_or_else(
                                |error| Err(format!("Could not save WAV ({error})")),
                                |_| Ok("WAV saved".into()),
                            );
                        let _ = sender.send(Job::Export(result));
                    });
                }
            }
            _ => {}
        }
    }
    fn tempo(&self) -> (f64, f64) {
        (
            f64::from(f32::from_bits(self.shared.bpm.load(Relaxed))),
            f64::from(f32::from_bits(self.shared.bar.load(Relaxed))),
        )
    }

    pub fn lane_launch(&self, x: f32, y: f32) -> Option<usize> {
        let mut local = self.local.lock().unwrap();
        if local.page != Page::Pattern || local.menu.is_some() || self.shared.read().multiband {
            return None;
        }
        let Region(_, Command::Lane(lane)) = local
            .regions
            .iter()
            .rev()
            .find(|region| region.0.contains(x, y))
            .copied()?
        else {
            return None;
        };
        local.lane = lane;
        local.step = 0;
        Some(lane)
    }

    pub fn gesture(&self, x: f32, y: f32, button: Btn, mods: Mods, double: bool) -> bool {
        let mut local = self.local.lock().unwrap();
        #[cfg(windows)]
        if button == Btn::Left
            && local.page == Page::Pattern
            && let Some(Region(_, command @ (Command::Midi(_) | Command::DragWave))) = local
                .regions
                .iter()
                .rev()
                .find(|r| r.0.contains(x, y))
                .copied()
        {
            local.menu = None;
            local.drag = Some((
                Drag::File {
                    command,
                    start: (x, y),
                },
                self.shared.read(),
            ));
            return true;
        }
        if local.menu.is_some() {
            return false;
        }
        let hovered = local
            .regions
            .iter()
            .rev()
            .find(|region| region.0.contains(x, y))
            .map(|region| region.1);
        if button == Btn::Left {
            let before = self.shared.read();
            let mut patch = before;
            if mods.shift && matches!(hovered, Some(Command::Vary(_))) {
                for lane in 0..LANES {
                    patch.vary(lane, 0, true);
                }
                for lfo in 0..LFO_COUNT {
                    patch.vary(lfo, 1, true);
                }
                patch.vary(0, 2, true);
                local.status = "Randomized all lanes, LFOs, and effects".into();
                local.edit(&self.shared, before, patch);
                return true;
            }
            if mods.alt
                && let Some(Command::Lane(destination)) = hovered
                && destination != local.lane
            {
                patch.lanes[destination] = before.lanes[local.lane];
                local.lane = destination;
                local.status = format!("Saved a copy to Lane {}", destination + 1);
                local.edit(&self.shared, before, patch);
                return true;
            }
            if (double || mods.ctrl)
                && let Some(Command::Field(field)) = hovered
                && let Some(target) = field.modulation()
                && let Some(slot) =
                    (0..4).find(|&slot| patch.route(local.lane, slot).target == target)
            {
                let route = patch.route(local.lane, slot);
                if double {
                    *route = Route::default();
                } else {
                    route.bipolar = !route.bipolar;
                }
                local.edit(&self.shared, before, patch);
                return true;
            }
        }
        if local.page != Page::Pattern {
            return false;
        }
        if button == Btn::Left && view::LENGTH.contains(x, y) {
            let before = self.shared.read();
            local.drag = Some((Drag::Length { rect: view::LENGTH }, before));
            drop(local);
            return self.moved(x, y);
        }
        let region = local
            .regions
            .iter()
            .rev()
            .find(|r| r.0.contains(x, y))
            .copied();
        let index = match region {
            Some(Region(_, Command::Step(i))) => i,
            Some(Region(_, Command::Repeat(i) | Command::Toggle(i))) if button == Btn::Right => i,
            _ => return false,
        };
        let before = self.shared.read();
        local.step = index;
        if button == Btn::Right {
            let mut patch = before;
            let step = &mut patch.lanes[local.lane].steps[index];
            step.ratchets = step.ratchets % 8 + 1;
            local.edit(&self.shared, before, patch);
        } else if button == Btn::Left {
            let mode = if mods.alt {
                StepGesture::Copy
            } else if mods.shift {
                StepGesture::Timing
            } else {
                StepGesture::Pending
            };
            if !double {
                local.drag = Some((
                    Drag::Step {
                        index,
                        start: (x, y),
                        mode,
                        hover: index,
                    },
                    before,
                ));
            }
        } else {
            return false;
        }
        true
    }

    pub fn click(&self, x: f32, y: f32) -> bool {
        let mut local = self.local.lock().unwrap();
        let mut before = self.shared.read();
        let mut patch = before;
        let Some(Region(rect, command)) = local
            .regions
            .iter()
            .rev()
            .find(|region| region.0.contains(x, y))
            .copied()
        else {
            return local.menu.take().is_some();
        };
        let menu_open = local.menu.take().is_some();
        if menu_open
            && !matches!(
                command,
                Command::Pick(_, _)
                    | Command::Preset(_)
                    | Command::ChaosScope(_)
                    | Command::Bounce
                    | Command::CaptureWave
                    | Command::Midi(_)
            )
        {
            return true;
        }
        match command {
            Command::Page(page) => local.page = page,
            Command::Lane(lane) => {
                local.lane = lane;
                local.step = 0;
            }
            Command::Step(index) => local.step = index,
            Command::Toggle(index) => {
                local.step = index;
                let step = &mut patch.lanes[local.lane].steps[index];
                step.on = !step.on;
            }
            Command::Band(index) => local.band = index,
            Command::Repeat(index) => {
                local.step = index;
                let step = &mut patch.lanes[local.lane].steps[index];
                step.action = step.action.next();
            }
            Command::Lfo(index) => local.lfo = index,
            Command::Field(field) => {
                let value = field.bind(&mut before, &local);
                if value.options().is_some() {
                    local.menu = Some(Menu::Field(field, rect));
                } else {
                    local.drag = Some((
                        Drag::Number {
                            field,
                            y,
                            value: value.get(),
                        },
                        before,
                    ));
                }
            }
            Command::Pick(field, value) => field.bind(&mut patch, &local).set(value),
            Command::PresetMenu => local.menu = Some(Menu::Preset(rect)),
            Command::Preset(index) => {
                patch.lanes[local.lane] = preset(index);
                local.step = 0;
            }
            Command::Copy => {
                local.clipboard = Some(patch.lanes[local.lane]);
                local.status = "Lane copied".into();
            }
            Command::Paste => {
                if let Some(lane) = local.clipboard {
                    patch.lanes[local.lane] = lane;
                }
            }
            Command::Vary(false) if local.page == Page::Pattern => patch.randomize_lane(local.lane),
            Command::Vary(chaos) => patch.vary(
                if local.page == Page::Modulation {
                    local.lfo
                } else {
                    local.lane
                },
                match local.page {
                    Page::Pattern => 0,
                    Page::Modulation => 1,
                    Page::Effects => 2,
                },
                chaos,
            ),
            Command::Undo | Command::Redo => {
                local.undo(&self.shared, matches!(command, Command::Redo));
                return true;
            }
            Command::Split(count) => {
                patch.set_bands(count);
                local.band = local.band.min(count - 1);
            }
            Command::BandControls => local.sound_controls = !local.sound_controls,
            Command::ExportMenu => local.menu = Some(Menu::Export(rect)),
            #[cfg(windows)]
            Command::DragWave => {
                local.status = "Drag this pad to drop the saved WAV".into();
            }
            Command::Capture => self.shared.capture.set_armed(!self.shared.capture.armed()),
            Command::ChaosMenu => local.menu = Some(Menu::Chaos(rect)),
            Command::ChaosScope(index) => {
                patch.chaos_scope ^= 1 << index;
                local.menu = Some(Menu::Chaos(view::CHAOS_SCOPE));
            }
            Command::RouteSlot => local.route_slot = (local.route_slot + 1) % 4,
            Command::FxToggle(kind) => {
                let flag = match kind {
                    0 => &mut patch.fx.ott,
                    1 => &mut patch.fx.auto_time,
                    2 => &mut patch.fx.heat,
                    3 => &mut patch.fx.ping,
                    4 => &mut patch.fx.freq,
                    _ => &mut patch.fx.gated_room,
                };
                *flag = !*flag;
            }
            Command::GlobalFilter => patch.global_filter = !patch.global_filter,
            Command::Bypass => patch.bands[local.band].bypass = !patch.bands[local.band].bypass,
            Command::Solo => patch.bands[local.band].solo = !patch.bands[local.band].solo,
            Command::Upward => patch.fx.upward = !patch.fx.upward,
            Command::Bipolar(lfo) => {
                let route = patch.route(
                    if lfo { LANES + local.lfo } else { local.lane },
                    local.route_slot,
                );
                route.bipolar = !route.bipolar;
            }
            Command::RouteHandle(lane) => local.drag = Some((Drag::Route { lane, x, y }, before)),
            Command::Import | Command::Midi(_) | Command::Bounce | Command::CaptureWave => {
                drop(local);
                self.dialog(command);
                return true;
            }
        }
        patch.sanitize();
        local.edit(&self.shared, before, patch);
        true
    }
    pub fn moved(&self, x: f32, y: f32) -> bool {
        let mut local = self.local.lock().unwrap();
        let Some((drag, before)) = local.drag else {
            return false;
        };
        match drag {
            #[cfg(windows)]
            Drag::File { command, start } => {
                if (x - start.0).abs().max((y - start.1).abs()) < 6. {
                    return true;
                }
                local.drag = None;
                match command {
                    Command::Midi(notes) => {
                        let (tempo, bar) = self.tempo();
                        let lane = self.shared.read().lanes[local.lane];
                        match files::midi_for_drag(&files::midi(&lane, tempo, bar, notes)) {
                            Ok(file) => local.pending_drag = Some(file),
                            Err(error) => {
                                local.status = format!("Could not prepare MIDI ({error})")
                            }
                        }
                    }
                    Command::DragWave => {
                        local.pending_drag =
                            local.saved_capture.clone().filter(|file| file.is_file());
                        if local.pending_drag.is_none() {
                            local.status = "Save the captured WAV first".into();
                        }
                    }
                    _ => {}
                }
            }
            Drag::Number {
                field,
                y: start,
                value,
            } => {
                let current = self.shared.read();
                let mut patch = current;
                let mut setting = field.bind(&mut patch, &local);
                let (low, high) = setting.bounds();
                setting.set(
                    value + ((start - y) * ((high - low) as f32 / 100.).max(0.1)).round() as i32,
                );
                patch.sanitize();
                if patch != current {
                    self.shared.replace(patch);
                }
            }
            Drag::Route { lane, .. } => {
                if y >= 49. && y < 75. {
                    if (224. ..321.).contains(&x) {
                        local.page = Page::Effects;
                    } else if (16. ..113.).contains(&x) {
                        local.page = Page::Pattern;
                    }
                }
                local.drag = Some((Drag::Route { lane, x, y }, before));
            }
            Drag::Length { rect } => {
                let mut patch = before;
                patch.lanes[local.lane].length =
                    (((x - rect.x) / rect.w * STEPS as f32).ceil() as u8).clamp(1, STEPS as u8);
                self.shared.replace(patch);
            }
            Drag::Step {
                index,
                start,
                mut mode,
                ..
            } => {
                let dx = x - start.0;
                let dy = start.1 - y;
                if mode == StepGesture::Pending && dx.abs().max(dy.abs()) >= 4. {
                    mode = if dx.abs() >= dy.abs() {
                        StepGesture::Ratchets
                    } else {
                        StepGesture::Morph
                    };
                }
                let hover = (0..STEPS)
                    .find(|i| view::step_rect(*i).contains(x, y))
                    .unwrap_or(index);
                local.drag = Some((
                    Drag::Step {
                        index,
                        start,
                        mode,
                        hover,
                    },
                    before,
                ));
                let mut patch = before;
                let step = &mut patch.lanes[local.lane].steps[index];
                match mode {
                    StepGesture::Morph => {
                        let value = ((step.shape as i32 * 100 + i32::from(step.morph))
                            + (dy * 5.).round() as i32)
                            .clamp(0, Shape::ALL.len() as i32 * 100 - 1);
                        step.shape = Shape::ALL[(value / 100) as usize];
                        step.morph = (value % 100) as u8;
                    }
                    StepGesture::Ratchets => {
                        step.ratchets =
                            (i32::from(step.ratchets) + (dx / 11.).round() as i32).clamp(1, 8) as u8
                    }
                    StepGesture::Timing => {
                        step.offset =
                            (i32::from(step.offset) + (dx * 1.2) as i32).clamp(-35, 35) as i8
                    }
                    _ => return true,
                }
                self.shared.replace(patch);
            }
        }
        true
    }
    #[cfg(windows)]
    pub fn take_file_drag(&self) -> Option<std::path::PathBuf> {
        self.local.lock().unwrap().pending_drag.take()
    }
    pub fn release(&self, cancel: bool) -> bool {
        let mut local = self.local.lock().unwrap();
        let Some((drag, before)) = local.drag.take() else {
            return cancel && local.menu.take().is_some();
        };
        #[cfg(windows)]
        if let Drag::File { command, .. } = drag {
            drop(local);
            if !cancel && matches!(command, Command::Midi(_)) {
                self.dialog(command);
            }
            return true;
        }
        if cancel {
            if !matches!(drag, Drag::Route { .. }) {
                self.shared.replace(before);
            }
            return true;
        }
        if let Drag::Step {
            index, mode, hover, ..
        } = drag
        {
            let mut patch = self.shared.read();
            let lane = &mut patch.lanes[local.lane];
            if mode == StepGesture::Pending {
                lane.steps[index].on = !lane.steps[index].on;
            }
            if mode == StepGesture::Copy && hover != index {
                lane.steps[hover] = lane.steps[index];
                local.step = hover;
            }
            self.shared.replace(patch);
        }
        if let Drag::Route { lane, x, y } = drag {
            let target = if view::MIX.contains(x, y) {
                Some(Target::Mix)
            } else {
                local
                    .regions
                    .iter()
                    .find_map(|Region(rect, cmd)| match cmd {
                        Command::Field(field) if rect.contains(x, y) => field.modulation(),
                        _ => None,
                    })
            };
            if let Some(target) = target {
                let mut patch = self.shared.read();
                let slot = (0..4)
                    .find(|&i| patch.route(lane, i).target == target)
                    .or_else(|| (0..4).find(|&i| patch.route(lane, i).target == Target::None));
                let Some(slot) = slot else {
                    local.status = "This lane already has four routes".into();
                    return true;
                };
                let route = patch.route(lane, slot);
                route.target = target;
                if route.depth == 0 {
                    route.depth = 50;
                }
                self.shared.replace(patch);
                local.status = format!("Lane {} → {}", lane + 1, target.name());
            } else if view::lane_rect(lane).contains(x, y) {
                local.lane = lane;
                local.page = Page::Modulation;
            }
        }
        local.remember(&self.shared, before);
        true
    }
    pub fn wheel(&self, x: f32, y: f32, notches: f32) -> bool {
        if !os_plugkit::control_input::turning() { return false; }
        let mut local = self.local.lock().unwrap();
        if local.menu.is_some() {
            return false;
        }
        let command = local
            .regions
            .iter()
            .rev()
            .find(|r| r.0.contains(x, y))
            .map(|r| r.1);
        if let Some(Command::Step(i) | Command::Repeat(i) | Command::Toggle(i)) = command {
            let before = self.shared.read();
            let mut patch = before;
            let step = &mut patch.lanes[local.lane].steps[i];
            step.ratchets = (i32::from(step.ratchets) + notches.signum() as i32).clamp(1, 8) as u8;
            local.step = i;
            local.edit(&self.shared, before, patch);
            return true;
        }
        let Some(Command::Field(field)) = command else {
            return false;
        };
        let before = self.shared.read();
        let mut patch = before;
        let mut setting = field.bind(&mut patch, &local);
        let (low, high) = setting.bounds();
        setting.set(setting.get() + notches.signum() as i32 * ((high - low) / 50).max(1));
        patch.sanitize();
        local.edit(&self.shared, before, patch);
        true
    }
    pub fn render(&self, c: &mut Canvas, model: &dyn Model, state: &ViewState) -> Vec<Hit> {
        let mut local = self.local.lock().unwrap();
        let epoch = self.shared.epoch();
        if epoch != local.epoch {
            local.epoch = epoch;
            local.history.clear();
            local.redo.clear();
            local.drag = None;
            local.menu = None;
            local.band = local.band.min(self.shared.read().band_count() - 1);
        }
        self.drain(&mut local);
        local.output = [
            model.plain("mix").round() as i32,
            model.plain("output").round() as i32,
        ];
        local.capture_armed = self.shared.capture.armed();
        local.capture_ready = self.shared.capture.ready();
        let animated = os_plugkit::visibility::time_shaper_visuals();
        local.mod_preview = std::array::from_fn(|i| {
            if animated {
                f32::from_bits(self.shared.modulation[i].load(Relaxed))
            } else {
                0.
            }
        });
        self.shared.display.store(animated, Relaxed);
        self.drawn.store(self.shared.frame.load(Relaxed), Relaxed);
        let phase = if animated {
            self.shared.phase[local.lane].load(Relaxed) as usize
        } else {
            usize::MAX
        };
        let meters = std::array::from_fn(|i| {
            if animated {
                f32::from_bits(self.shared.peak[i].load(Relaxed))
            } else {
                0.
            }
        });
        let wave = animated.then(|| {
            let start = self.shared.wave_cursor.load(Relaxed) as usize;
            std::array::from_fn(|index| {
                f32::from_bits(self.shared.wave[(start + index) % SCOPE_POINTS].load(Relaxed))
            })
        });
        view::render(
            c,
            model,
            state,
            &mut local,
            self.shared.read(),
            phase,
            meters,
            wave.as_ref(),
        )
    }
}
