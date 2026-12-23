// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Windows x64 host-side adapter to the pinned Carla 2.5.10 host-plugin DLL.
//! ABI declarations follow Carla's GPL-2.0-or-later CarlaNative.h and CarlaHost.h
//! (Filipe Coelho and contributors, upstream tag v2.5.10).

use std::ffi::{CStr, CString, c_char, c_void};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::null_mut;
use std::sync::{
    Arc, Mutex, OnceLock,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::time::{Duration, Instant};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use os_engine::{HostedEffect, Instrument, TransportInfo};
use os_host::{Descriptor, ParamInfo, Plugin, SharedPlugin};
use os_vst2::state::Saved;

type Handle = *mut c_void;
type EngineCallback = unsafe extern "C" fn(Handle, u32, u32, i32, i32, i32, f32, *const c_char);

struct CallbackState {
    editor:Arc<AtomicBool>,
    graph:Mutex<Option<Graph>>,
}
#[derive(Default)]
struct Graph { plugin:Option<u32>, ports:Vec<(u32,u32,i32)> }
unsafe extern "C" fn callback(
    context: Handle,
    action: u32,
    group: u32,
    value: i32,
    flags: i32,
    _: i32,
    _: f32,
    _: *const c_char,
) {
    const UI_STATE_CHANGED: u32 = 12;
    let state=unsafe {&*context.cast::<CallbackState>()};
    if matches!(action,20|24) {
        if let Ok(mut slot)=state.graph.lock() {
            if let Some(g)=slot.as_mut() {
                if action==20 && flags==0 {g.plugin=Some(group);}
                if action==24 {g.ports.push((group,value as u32,flags));}
            }
        }
    }
    if action == UI_STATE_CHANGED {
        state.editor.store(value > 0, Ordering::Release);
        os_host::wake();
    }
}
type Dispatch = unsafe extern "C" fn(Handle, i32, i32, isize, Handle, f32) -> isize;
// Some legacy plug-ins process the block size they were configured with,
// even when the host supplies fewer frames. Keep the bridge on one quantum.
const FRAMES: usize = 256;
// Carla's fixed buffers and chunks, plus short MIDI messages passed directly to the plug-in.
const BRIDGE_OPTIONS: u32 = 0x001 | 0x008 | 0x010 | 0x020 | 0x040 | 0x080 | 0x100 | 0x200;
const MAX_EVENTS: usize = 512;

#[repr(C)]
#[derive(Default)]
struct Beats {
    valid: bool,
    bar: i32,
    beat: i32,
    tick: f64,
    bar_start_tick: f64,
    beats_per_bar: f32,
    beat_type: f32,
    ticks_per_beat: f64,
    bpm: f64,
}

#[repr(C)]
#[derive(Default)]
struct Time {
    playing: bool,
    frame: u64,
    microseconds: u64,
    beats: Beats,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Midi {
    time: u32,
    port: u8,
    size: u8,
    data: [u8; 4],
}

struct Clock {
    rate: u32,
    offline: bool,
    time: Time,
    midi_output: Mutex<Option<Vec<Midi>>>,
}
unsafe extern "C" fn buffer(_: Handle) -> u32 {
    FRAMES as u32
}
unsafe extern "C" fn rate(clock: Handle) -> f64 {
    unsafe { f64::from((*clock.cast::<Clock>()).rate) }
}
unsafe extern "C" fn offline(clock: Handle) -> bool {
    unsafe { (*clock.cast::<Clock>()).offline }
}
unsafe extern "C" fn time(clock: Handle) -> *const Time {
    unsafe { &(*clock.cast::<Clock>()).time }
}
unsafe extern "C" fn midi_out(clock: Handle, midi: *const Midi) -> bool {
    unsafe {
        let Some(midi) = midi.as_ref() else { return false };
        let Ok(mut output) = (*clock.cast::<Clock>()).midi_output.lock() else { return false };
        let Some(output) = output.as_mut() else { return false };
        if midi.port != 0 || !matches!(midi.size, 2 | 3) || midi.time >= FRAMES as u32 || output.len() >= MAX_EVENTS {
            return false;
        }
        output.push(*midi);
        true
    }
}
unsafe extern "C" fn host_dispatch(
    _: Handle,
    _: i32,
    _: i32,
    _: isize,
    _: Handle,
    _: f32,
) -> isize {
    0
}

#[repr(C)]
struct Host {
    clock: Handle,
    resource_dir: *const c_char,
    name: *const c_char,
    parent: usize,
    buffer: unsafe extern "C" fn(Handle) -> u32,
    rate: unsafe extern "C" fn(Handle) -> f64,
    offline: unsafe extern "C" fn(Handle) -> bool,
    time: unsafe extern "C" fn(Handle) -> *const Time,
    midi_out: unsafe extern "C" fn(Handle, *const Midi) -> bool,
    ui_callbacks: [Handle; 6],
    dispatch: Dispatch,
}

#[repr(C)]
struct Native {
    metadata: [u32; 9],
    strings: [*const c_char; 4],
    instantiate: unsafe extern "C" fn(*const Host) -> Handle,
    cleanup: unsafe extern "C" fn(Handle),
    parameter_and_editor: [Handle; 13],
    activate: unsafe extern "C" fn(Handle),
    deactivate: unsafe extern "C" fn(Handle),
    process: unsafe extern "C" fn(Handle, *mut *mut f32, *mut *mut f32, u32, *const Midi, u32),
    state: [Handle; 2],
    dispatch: Dispatch,
}

#[repr(C)]
struct Info {
    kind: u32,
    category: u32,
    hints: u32,
    available: u32,
    enabled: u32,
}
#[repr(C)]
struct Parameter {
    name: *const c_char,
    symbol: *const c_char,
    unit: *const c_char,
}

macro_rules! functions {
    ($($name:ident: $ty:ty),+ $(,)?) => {
        struct Api { _library: libloading::Library, $( $name: $ty ),+ }
        impl Api {
            fn load(runtime: &Path) -> Result<Self, String> {
                super::setup::verify_runtime(runtime)?;
                let library = unsafe { os_host::load_module(&runtime.join(super::setup::DLL))? };
                $(let $name = *unsafe { library.get::<$ty>(concat!(stringify!($name), "\0").as_bytes()) }
                    .map_err(|err| format!("Carla API {}: {err}", stringify!($name)))?;)+
                Ok(Self { _library: library, $($name),+ })
            }
        }
    };
}

functions! {
    carla_get_native_patchbay64_plugin: unsafe extern "C" fn() -> *const Native,
    carla_patchbay_refresh: unsafe extern "C" fn(Handle,bool)->bool,
    carla_patchbay_connect: unsafe extern "C" fn(Handle,bool,u32,u32,u32,u32)->bool,
    carla_get_native_rack_plugin: unsafe extern "C" fn() -> *const Native,
    carla_create_native_plugin_host_handle: unsafe extern "C" fn(*const Native, Handle) -> Handle,
    carla_host_handle_free: unsafe extern "C" fn(Handle),
    carla_set_engine_callback: unsafe extern "C" fn(Handle, Option<EngineCallback>, Handle),
    carla_set_engine_option: unsafe extern "C" fn(Handle, u32, i32, *const c_char),
    carla_add_plugin: unsafe extern "C" fn(Handle, u32, u32, *const c_char, *const c_char, *const c_char, i64, Handle, u32) -> bool,
    carla_get_last_error: unsafe extern "C" fn(Handle) -> *const c_char,
    carla_get_plugin_info: unsafe extern "C" fn(Handle, u32) -> *const Info,
    carla_set_active: unsafe extern "C" fn(Handle, u32, bool),
    carla_get_program_count: unsafe extern "C" fn(Handle, u32) -> u32,
    carla_get_current_program_index: unsafe extern "C" fn(Handle, u32) -> i32,
    carla_get_program_name: unsafe extern "C" fn(Handle, u32, u32) -> *const c_char,
    carla_set_program: unsafe extern "C" fn(Handle, u32, u32),
    carla_get_parameter_count: unsafe extern "C" fn(Handle, u32) -> u32,
    carla_get_parameter_info: unsafe extern "C" fn(Handle, u32, u32) -> *const Parameter,
    carla_get_current_parameter_value: unsafe extern "C" fn(Handle, u32, u32) -> f32,
    carla_set_parameter_value: unsafe extern "C" fn(Handle, u32, u32, f32),
    carla_prepare_for_save: unsafe extern "C" fn(Handle, u32),
    carla_get_chunk_data: unsafe extern "C" fn(Handle, u32) -> *const c_char,
    carla_set_chunk_data: unsafe extern "C" fn(Handle, u32, *const c_char),
    carla_get_plugin_latency: unsafe extern "C" fn(Handle, u32) -> u32,
    carla_show_custom_ui: unsafe extern "C" fn(Handle, u32, bool),
    carla_juce_init: unsafe extern "C" fn(),
    carla_juce_idle: unsafe extern "C" fn(),
}

fn string(ptr: *const c_char) -> String {
    if ptr.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(ptr) }
        .to_string_lossy()
        .into_owned()
}

fn carla_path(path: &Path) -> Result<CString, String> {
    let original = path.to_string_lossy();
    if !original.is_ascii() {
        // Carla 2.5.10's Windows bridge can fail to start or load a DLL
        // through paths with accents. Keep the alias inside Carla; the scan
        // cache and project continue to identify the original path.
        use windows_sys::Win32::Storage::FileSystem::GetShortPathNameW;
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let capacity = unsafe { GetShortPathNameW(wide.as_ptr(), null_mut(), 0) };
        if capacity != 0 {
            let mut short = vec![0; capacity as usize];
            let len = unsafe { GetShortPathNameW(wide.as_ptr(), short.as_mut_ptr(), capacity) };
            if len != 0 && len < capacity && short[..len as usize].iter().all(|&unit| unit < 128) {
                let alias: Vec<u8> = short[..len as usize].iter().map(|&unit| unit as u8).collect();
                return CString::new(alias).map_err(|err| err.to_string());
            }
        }
    }
    CString::new(original.as_bytes()).map_err(|err| err.to_string())
}

struct Engine {
    callbacks:Box<CallbackState>,
    output_count:usize,
    api: Arc<Api>,
    native: &'static Native,
    instance: Handle,
    engine: Handle,
    _host: Box<Host>,
    _resources: CString,
    clock: Box<Clock>,
    active: bool,
    editor: Arc<AtomicBool>,
}

// The allocated descriptor, host callbacks and clock remain valid for the engine lifetime.
// Each instance is serialized by the mutex shared between the UI and its processing worker.
unsafe impl Send for Engine {}

impl Engine {
    fn new(runtime: &Path, desc: &Descriptor) -> Result<Self, String> {
        static API: OnceLock<Arc<Api>> = OnceLock::new();
        let api = match API.get() {
            Some(api) => api.clone(),
            None => {
                let api = Arc::new(Api::load(runtime)?);
                unsafe {
                    (api.carla_juce_init)();
                }
                API.get_or_init(|| api).clone()
            }
        };
        let resources = carla_path(runtime)?;
        let path = carla_path(&desc.path)?;
        let id = u32::from_str_radix(&desc.id, 16).map_err(|err| err.to_string())? as i32;
        let mut clock = Box::new(Clock {
            rate: 48000,
            offline: false,
            time: Time::default(),
            midi_output: Mutex::new(None),
        });
        let host = Box::new(Host {
            clock: (&mut *clock as *mut Clock).cast(),
            resource_dir: resources.as_ptr(),
            name: c"ML Studio".as_ptr(),
            parent: 0,
            buffer,
            rate,
            offline,
            time,
            midi_out,
            ui_callbacks: [null_mut(); 6],
            dispatch: host_dispatch,
        });
        unsafe {
            let output_count=desc.features.iter().find_map(|s|s.strip_prefix("audio-outputs:")?.parse::<usize>().ok()).unwrap_or(2).clamp(1,64);
            let patch=desc.kind==os_host::Kind::Instrument && output_count>2;
            let native = (if patch{api.carla_get_native_patchbay64_plugin}else{api.carla_get_native_rack_plugin})()
                .as_ref()
                .ok_or("Carla has no rack descriptor")?;
            let instance = (native.instantiate)(&*host);
            if instance.is_null() {
                return Err("Carla could not initialize the bridge host".into());
            }
            let engine = (api.carla_create_native_plugin_host_handle)(native, instance);
            let editor = Arc::new(AtomicBool::new(false));
            let result = Self {
                api,
                native,
                instance,
                engine,
                callbacks:Box::new(CallbackState{editor:editor.clone(),graph:Mutex::new(None)}),
                output_count:if patch{output_count}else{2},
                _host: host,
                _resources: resources,
                clock,
                active: false,
                editor,
            };
            if engine.is_null() {
                return Err("Carla could not create the bridge engine".into());
            }
            (result.api.carla_set_engine_callback)(
                engine,
                Some(callback),
                (&*result.callbacks as *const CallbackState).cast_mut().cast(),
            );
            (result.api.carla_set_engine_option)(engine, 20, 0, result._resources.as_ptr());
            (result.api.carla_set_engine_option)(engine, 21, 0, result._resources.as_ptr());
            if !(result.api.carla_add_plugin)(
                engine,
                3,
                5,
                path.as_ptr(),
                null_mut(),
                null_mut(),
                i64::from(id),
                null_mut(),
                BRIDGE_OPTIONS,
            ) {
                return Err(format!(
                    "Carla could not load {}: {}",
                    desc.name,
                    string((result.api.carla_get_last_error)(engine))
                ));
            }
            if patch {result.connect_outputs()?;}
            Ok(result)
        }
    }

    fn connect_outputs(&self)->Result<(),String>{
        *self.callbacks.graph.lock().unwrap()=Some(Graph::default());
        unsafe {(self.api.carla_patchbay_refresh)(self.engine,false);}
        let graph=self.callbacks.graph.lock().unwrap().take().ok_or("No bridge routing graph")?;
        let plugin=graph.plugin.ok_or("Bridge could not locate the instrument in its routing graph")?;
        let ports=|plugin_node:bool, flags:i32|{
            let mut v:Vec<_>=graph.ports.iter().filter(|p|(p.0==plugin)==plugin_node && p.2==flags).map(|p|(p.0,p.1)).collect();
            v.sort_unstable();v.dedup();v
        };
        let outputs=ports(true,2);let dest=ports(false,3);
        let midi=ports(false,8);let inputs=ports(true,9);
        let connect=|(a,b):(u32,u32),(c,d):(u32,u32)| unsafe {(self.api.carla_patchbay_connect)(self.engine,false,a,b,c,d)};
        if outputs.len()<self.output_count || dest.len()<self.output_count || midi.is_empty() || inputs.is_empty(){
            return Err("Bridge did not expose the requested audio and MIDI ports".into());
        }
        if !connect(midi[0],inputs[0]) || !(0..self.output_count).all(|i|connect(outputs[i],dest[i])){
            return Err("Bridge could not connect the instrument outputs".into())
        }
        if let (Some(&source), Some(&dest)) = (ports(true, 8).first(), ports(false, 9).first()) {
            let _ = connect(source, dest);
        }
        Ok(())
    }
    fn activate(&mut self, rate: u32) {
        if self.active && self.clock.rate == rate {
            return;
        }
        unsafe {
            if self.active {
                (self.native.deactivate)(self.instance);
            }
            if self.clock.rate != rate {
                self.clock.rate = rate;
                (self.native.dispatch)(self.instance, 2, 0, 0, null_mut(), rate as f32);
            }
            (self.native.activate)(self.instance);
            (self.api.carla_set_active)(self.engine, 0, true);
        }
        self.active = true;
    }

    fn set_offline(&mut self, offline: bool) {
        if self.clock.offline == offline {
            return;
        }
        self.clock.offline = offline;
        unsafe {
            (self.native.dispatch)(self.instance, 3, 0, isize::from(offline), null_mut(), 0.0);
        }
    }

    fn handle_block(&mut self, block: &mut Block) {
        self.activate(block.rate);
        self.set_offline(block.offline);
        self.clock.time = block
            .song
            .as_ref()
            .map(|song| {
                let unit = f64::from(song.denominator.max(1)) / 4.0;
                let beat = (song.beats - song.bar_start).max(0.0) * unit;
                Time {
                    playing: song.playing,
                    frame: song.frame,
                    microseconds: song.frame.saturating_mul(1_000_000)
                        / u64::from(block.rate.max(1)),
                    beats: Beats {
                        valid: true,
                        bar: song.bar.saturating_add(1),
                        beat: beat.floor() as i32 + 1,
                        tick: beat.fract() * 960.0,
                        bar_start_tick: song.bar_start * unit * 960.0,
                        beats_per_bar: f32::from(song.numerator),
                        beat_type: f32::from(song.denominator),
                        ticks_per_beat: 960.0,
                        bpm: song.tempo * unit,
                    },
                }
            })
            .unwrap_or_default();
        for &(id, value) in &block.params {
            unsafe {
                (self.api.carla_set_parameter_value)(self.engine, 0, id, value);
            }
        }
        let mut input = [block.silence.as_mut_ptr();64];
        input[0]=block.input[0].as_mut_ptr();input[1]=block.input[1].as_mut_ptr();
        let mut output=[std::ptr::null_mut();64];
        for (ptr,ch) in output.iter_mut().zip(&mut block.output){*ptr=ch.as_mut_ptr();}
        if block.capture_midi {
            block.midi_output.clear();
            *self.clock.midi_output.lock().unwrap() = Some(std::mem::take(&mut block.midi_output));
        }
        unsafe {
            (self.native.process)(
                self.instance,
                input.as_mut_ptr(),
                output.as_mut_ptr(),
                block.frames as u32,
                block.events.as_ptr(),
                block.events.len() as u32,
            );
        }
        if block.capture_midi {
            block.midi_output = self.clock.midi_output.lock().unwrap().take().unwrap_or_default();
        }
    }

    fn save_chunk(&self) -> Option<Vec<u8>> {
        unsafe {
            (self.api.carla_prepare_for_save)(self.engine, 0);
            let encoded = string((self.api.carla_get_chunk_data)(self.engine, 0));
            let chunk = STANDARD
                .decode(encoded)
                .ok()
                .filter(|bytes| !bytes.is_empty())?;
            let state = os_vst2::fxp::parse(&chunk)
                .and_then(|mut bank| bank.programs.pop().map(|(_, state)| state))
                .unwrap_or(Saved::Chunk(chunk));
            Some(state.to_bytes())
        }
    }

    fn info(&self) -> (bool, bool) {
        unsafe { (self.api.carla_get_plugin_info)(self.engine, 0).as_ref() }
            .map_or((false, false), |info| {
                (info.hints & 8 != 0, info.enabled & 8 != 0)
            })
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        unsafe {
            if self.active {
                (self.native.deactivate)(self.instance);
            }
            if !self.engine.is_null() {
                (self.api.carla_host_handle_free)(self.engine);
            }
            (self.native.cleanup)(self.instance);
        }
    }
}

struct Block {
    capture_midi: bool,
    midi_output: Vec<Midi>,
    input: [[f32; FRAMES]; 2],
    output:Vec<[f32;FRAMES]>,
    silence:[f32;FRAMES],
    events: Vec<Midi>,
    params: Vec<(u32, f32)>,
    frames: usize,
    rate: u32,
    offline: bool,
    song: Option<TransportInfo>,
}

struct BufferedAudio {
    // Each position is read as output before being reused for current input.
    channels: [[f32; FRAMES]; 2],
    filled: usize,
    rate: u32,
    song: Option<TransportInfo>,
    events: Vec<Midi>,
    params: Vec<(u32, f32)>,
}

impl Default for BufferedAudio {
    fn default() -> Self {
        Self {
            channels: [[0.; FRAMES]; 2],
            filled: 0,
            rate: 0,
            song: None,
            events: Vec::with_capacity(MAX_EVENTS),
            params: Vec::with_capacity(MAX_EVENTS),
        }
    }
}

impl BufferedAudio {
    fn clear(&mut self) {
        self.channels = [[0.; FRAMES]; 2];
        self.finish_block();
    }

    fn finish_block(&mut self) {
        self.filled = 0;
        self.events.clear();
        self.params.clear();
        self.song = None;
    }
}

enum Work {
    Audio(Box<Block>),
    SaveChunk(mpsc::Sender<Option<Vec<u8>>>),
    Stop,
}

// The bridged plugin owns a separate native window. Carla serializes its
// engine calls with its worker; the DAW's outer DSP mutex is independent.
struct BridgeEditor {
    engine: Arc<Mutex<Engine>>,
    visible: Arc<AtomicBool>,
    supported: bool,
    requests: Mutex<EditorRequests>,
}

#[derive(Default)]
struct EditorRequests {
    pending: Option<bool>,
    last_sent: Option<Instant>,
}

impl EditorRequests {
    // Let Carla's remote message loop settle between visibility changes.
    const INTERVAL: Duration = Duration::from_millis(80);

    fn request(&mut self, show: bool) {
        self.pending = Some(show);
    }

    fn take_ready(&mut self, now: Instant) -> Option<bool> {
        if self.last_sent.is_some_and(|sent| now.duration_since(sent) < Self::INTERVAL) {
            return None;
        }
        let show = self.pending.take()?;
        self.last_sent = Some(now);
        Some(show)
    }
}

#[cfg(test)]
#[test]
fn bridged_editor_queue_keeps_the_latest_click_during_contention_and_rapid_toggles() {
    let start = Instant::now();
    let mut requests = EditorRequests::default();
    requests.request(true);
    assert_eq!(requests.take_ready(start), Some(true));
    // Audio owns the engine while the user clicks. The UI can keep accepting
    // changes without trying to send show/hide pairs to the remote plugin.
    for i in 0..100 {
        requests.request(i % 2 == 1);
        assert_eq!(requests.take_ready(start + Duration::from_millis(10)), None);
    }
    let ready = start + EditorRequests::INTERVAL;
    assert_eq!(requests.take_ready(ready), Some(true));
    assert_eq!(requests.take_ready(ready), None);
    requests.request(false);
    assert_eq!(requests.take_ready(ready + EditorRequests::INTERVAL), Some(false));
    requests.request(true);
    assert_eq!(requests.take_ready(ready + EditorRequests::INTERVAL * 2), Some(true));
}

impl BridgeEditor {
    fn perform(&self, action: os_host::EditorAction) -> Result<(u32, u32), String> {
        let show = match action {
            os_host::EditorAction::Open { .. } if !self.supported =>
                return Err("The plug-in has no native editor".into()),
            os_host::EditorAction::Open { parent, .. } if !parent.is_null() =>
                return Err("32-bit plug-in editors open in their own window".into()),
            os_host::EditorAction::Open { .. } => true,
            os_host::EditorAction::Close => false,
        };
        if !self.supported { return Ok((0, 0)); }
        self.requests.lock().map_err(|_| "Carla editor queue is unavailable")?.request(show);
        os_host::wake();
        Ok((0, 0))
    }

    fn idle(&self) {
        if let Ok(engine) = self.engine.try_lock() {
            // Read native close callbacks before applying newer host intent.
            unsafe { (engine.api.carla_juce_idle)(); }
            let request = self.requests.lock().ok().and_then(|mut requests| requests.take_ready(Instant::now()));
            if let Some(show) = request {
                self.visible.store(show, Ordering::Release);
                unsafe { (engine.api.carla_show_custom_ui)(engine.engine, 0, show); }
            }
        }
    }
}

struct Bridge {
    midi_output_routed: bool,
    midi_emitted: Vec<os_engine::instrument::MidiEvent>,
    midi_delayed: Vec<Midi>,
    desc: Descriptor,
    engine: Arc<Mutex<Engine>>,
    work: mpsc::SyncSender<Work>,
    worker: Option<std::thread::JoinHandle<()>>,
    result: mpsc::Receiver<Box<Block>>,
    block: Option<Box<Block>>,
    audio: BufferedAudio,
    aux:os_host::instrument_outputs::InstrumentOutputs,
    aux_block:Vec<[f32;FRAMES]>,
    events: Vec<Midi>,
    parameters: Vec<(u32, f32)>,
    song: Option<TransportInfo>,
    offline: bool,
    failed: bool,
    waiting_since: Option<Instant>,
    editor: Arc<BridgeEditor>,
    ui_prepared: bool,
    chunks: bool,
    latency: u32,
    param_info: Vec<ParamInfo>,
}

pub(super) fn create(runtime: &Path, desc: Descriptor) -> Result<SharedPlugin, String> {
    let engine = Engine::new(runtime, &desc)?;
    let (has_editor, chunks) = engine.info();
    let editor = engine.editor.clone();
    let latency = unsafe { (engine.api.carla_get_plugin_latency)(engine.engine, 0) };
    let param_info = (0..unsafe { (engine.api.carla_get_parameter_count)(engine.engine, 0) }
        .min(65536))
        .map(|id| {
            let info =
                unsafe { (engine.api.carla_get_parameter_info)(engine.engine, 0, id).as_ref() };
            ParamInfo {
                id,
                name: info.map_or_else(|| format!("Parameter {}", id + 1), |p| string(p.name)),
                unit: info.map_or_else(String::new, |p| string(p.unit)),
                group: String::new(),
                min: 0.0,
                max: 1.0,
                default: f64::from(unsafe {
                    (engine.api.carla_get_current_parameter_value)(engine.engine, 0, id)
                }),
                steps: 0,
                automatable: true,
                read_only: false,
                hidden: false,
                bypass: false,
                enumerated: false,
            }
        })
        .collect();
    let ports=engine.output_count;
    let mut aux=os_host::instrument_outputs::InstrumentOutputs::default();
    aux.configure(ports.saturating_sub(2).div_ceil(2),FRAMES);
    let engine = Arc::new(Mutex::new(engine));
    let worker_engine = engine.clone();
    let (work, jobs) = mpsc::sync_channel::<Work>(1);
    let (done, result) = mpsc::sync_channel(1);
    let worker = std::thread::Builder::new()
        .name("Carla VST2 audio".into())
        .spawn(move || {
            while let Ok(job) = jobs.recv() {
                let Ok(mut engine) = worker_engine.lock() else {
                    break;
                };
                match job {
                    Work::Audio(mut block) => {
                        engine.handle_block(&mut block);
                        drop(engine);
                        if done.send(block).is_err() {
                            break;
                        }
                    }
                    Work::SaveChunk(reply) => {
                        let state = engine.save_chunk();
                        drop(engine);
                        let _ = reply.send(state);
                    }
                    Work::Stop => break,
                }
            }
        })
        .map_err(|err| format!("Could not start the Carla audio worker: {err}"))?;
    let block = Box::new(Block {
        capture_midi: false,
        midi_output: Vec::new(),
        input: [[0.; FRAMES]; 2],
        output: vec![[0.;FRAMES];if ports>2 {64}else{2}],silence:[0.;FRAMES],
        events: Vec::with_capacity(MAX_EVENTS),
        params: Vec::with_capacity(MAX_EVENTS),
        frames: 0,
        rate: 48000,
        offline: false,
        song: None,
    });
    Ok(Arc::new(Mutex::new(Bridge {
        midi_output_routed: false,
        midi_emitted: Vec::new(),
        midi_delayed: Vec::new(),
        desc,
        editor: Arc::new(BridgeEditor { engine: engine.clone(), visible: editor, supported: has_editor, requests: Mutex::default() }),
        ui_prepared: false,
        engine,
        work,
        worker: Some(worker),
        result,
        block: Some(block),
        audio: BufferedAudio::default(),
        aux,aux_block:vec![[0.;FRAMES];ports.saturating_sub(2)],
        events: Vec::with_capacity(MAX_EVENTS),
        parameters: Vec::with_capacity(MAX_EVENTS),
        song: None,
        offline: false,
        failed: false,
        waiting_since: None,

        chunks,
        latency,
        param_info,
    })))
}

impl Drop for Bridge {
    fn drop(&mut self) {
        if self.work.try_send(Work::Stop).is_err() {
            return;
        }
        let Some(worker) = self.worker.take() else {
            return;
        };
        let deadline = Instant::now() + Duration::from_millis(100);
        while !worker.is_finished() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
        if worker.is_finished() {
            // An idle worker releases its Engine reference before the UI
            // tears down the Carla instance and its child process.
            let _ = worker.join();
        }
    }
}

impl Bridge {
    fn queue_param(&mut self, id: u32, value: f64) {
        if (id as usize) < self.param_info.len() && self.parameters.len() < MAX_EVENTS {
            self.parameters.push((id, value.clamp(0., 1.) as f32));
        }
    }

    fn render(&mut self, rate: u32, left: &mut [f32], right: &mut [f32], effect: bool) {
        self.midi_emitted.clear();
        if !effect {self.aux.begin(left.len());}
        let song = self.song.take();
        if self.audio.rate != rate {
            self.audio.clear();
            self.aux_block.fill([0.;FRAMES]);
            self.midi_delayed.clear();
            self.audio.rate = rate;
        }
        let mut offset = 0;
        while offset < left.len().min(right.len()) {
            let begin = self.audio.filled;
            if begin == 0 {
                self.audio.song = song.map(|clock| clock.advanced(offset as u64, rate));
            }
            let count = (FRAMES - begin).min(left.len().min(right.len()) - offset);
            let end = offset + count;
            if self.midi_output_routed {
                self.midi_emitted.extend(self.midi_delayed.iter()
                    .filter(|event| (begin..begin + count).contains(&(event.time as usize)))
                    .map(|event| os_engine::instrument::MidiEvent {
                        offset: offset as u32 + event.time - begin as u32,
                        bytes: [event.data[0], event.data[1], if event.size == 3 { event.data[2] } else { 0 }],
                    }));
            }
            for event in &self.events {
                if self.audio.events.len() == MAX_EVENTS {
                    break;
                }
                if (offset..end).contains(&(event.time as usize)) {
                    self.audio.events.push(Midi {
                        time: begin as u32 + event.time - offset as u32,
                        ..*event
                    });
                }
            }
            let remaining = MAX_EVENTS - self.audio.params.len();
            self.audio.params.extend(self.parameters.drain(..self.parameters.len().min(remaining)));
            for (input, channel) in [&mut left[offset..end], &mut right[offset..end]]
                .into_iter()
                .zip(&mut self.audio.channels)
            {
                for (sample, delayed) in input.iter_mut().zip(&mut channel[begin..begin + count]) {
                    let next = if effect { *sample } else { 0.0 };
                    *sample = *delayed;
                    *delayed = next;
                }
            }
            for (port, pair) in self.aux_block.chunks(2).enumerate() {
                self.aux.route(port,offset,(&pair[0][begin..begin+count],&pair[pair.len()-1][begin..begin+count]),
                    (&mut left[offset..end],&mut right[offset..end]));
            }
            self.audio.filled += count;
            if self.audio.filled == FRAMES {
                self.render_quantum();
                self.audio.finish_block();
            }
            offset = end;
        }
        self.events.clear();
        self.parameters.clear();
    }

    fn render_quantum(&mut self) {
        self.aux_block.fill([0.;FRAMES]);
        self.midi_delayed.clear();
        let mut missed_block = false;
        if let Some(since) = self.waiting_since {
            match self.result.try_recv() {
                Ok(block) => {
                    self.block = Some(block);
                    self.waiting_since = None;
                    missed_block = true;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    self.failed = since.elapsed() >= Duration::from_secs(1);
                    return;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.failed = true;
                    return;
                }
            }
        }
        let Some(mut block) = self.block.take() else {
            return;
        };
        block.frames = FRAMES;
        block.capture_midi = self.midi_output_routed;
        block.rate = self.audio.rate;
        block.offline = self.offline;
        block.song = self.audio.song;
        block.input.copy_from_slice(&self.audio.channels);
        block.output.fill([0.;FRAMES]);
        block.events.clear();
        if missed_block {
            for channel in 0..16 {
                block.events.push(Midi {
                    time: 0,
                    port: 0,
                    size: 3,
                    data: [0xb0 | channel, 120, 0, 0],
                });
            }
        }
        block.events.extend(self.audio.events.iter().take(MAX_EVENTS - block.events.len()));
        block.params.clear();
        block.params.extend_from_slice(&self.audio.params);
        if self.work.try_send(Work::Audio(block)).is_err() {
            self.failed = true;
            return;
        }
        let timeout = if self.offline {
            Duration::from_secs(3)
        } else {
            Duration::from_secs_f64((FRAMES as f64 / f64::from(self.audio.rate.max(1))).clamp(0.003, 0.025))
        };
        match self.result.recv_timeout(timeout) {
            Ok(mut block) => {
                std::mem::swap(&mut self.midi_delayed, &mut block.midi_output);
                for (dest, output) in self.audio.channels.iter_mut().zip(&block.output) {
                    for (sample, &value) in dest.iter_mut().zip(output) {
                        *sample = if value.is_finite() { value } else { 0.0 };
                    }
                }
                for (dest,source) in self.aux_block.iter_mut().zip(block.output.iter().skip(2)) {
                    for (d,s) in dest.iter_mut().zip(source) {*d=if s.is_finite(){*s}else{0.};}
                }
                self.block = Some(block);
            }
            Err(mpsc::RecvTimeoutError::Timeout) if !self.offline => {
                self.waiting_since = Some(Instant::now());
            }
            Err(_) => {
                self.failed = true;
            }
        }
    }
}

impl Instrument for Bridge {
    fn set_midi_output(&mut self, routed: bool) { self.midi_output_routed = routed; }
    fn take_midi_output(&mut self, visit: &mut dyn FnMut(os_engine::instrument::MidiEvent)) {
        self.midi_emitted.drain(..).for_each(visit);
    }
    fn route_midi(&mut self, event: os_engine::instrument::MidiEvent) {
        self.midi(event.offset, event.bytes);
    }
    fn set_split_outputs(&mut self,split:bool){self.aux.split=split;}
    fn extra_outputs(&self)->usize{self.aux.count()}
    fn extra_output(&mut self,port:usize,l:&mut[f32],r:&mut[f32])->bool{self.aux.read(port,l,r)}
    fn note_on(&mut self, offset: u32, key: u8, velocity: f32) {
        self.midi(
            offset,
            [
                0x90,
                key.min(127),
                (velocity * 127.).round().clamp(1., 127.) as u8,
            ],
        );
    }
    fn note_off(&mut self, offset: u32, key: u8) {
        self.midi(offset, [0x80, key.min(127), 0]);
    }
    fn midi(&mut self, time: u32, bytes: [u8; 3]) {
        if self.events.len() < MAX_EVENTS {
            let size = if matches!(bytes[0] & 0xf0, 0xc0 | 0xd0) {
                2
            } else {
                3
            };
            self.events.push(Midi {
                time,
                port: 0,
                size,
                data: [bytes[0], bytes[1], bytes[2], 0],
            });
        }
    }
    fn process(&mut self, rate: u32, left: &mut [f32], right: &mut [f32]) {
        self.render(rate, left, right, false);
    }
    fn active(&self) -> bool {
        !self.failed
    }
    fn transport(&mut self, song: &TransportInfo) {
        self.song = Some(*song);
    }
    fn param(&mut self, _: u32, id: u32, value: f64) {
        self.queue_param(id, value);
    }
    fn tick_params(&self) -> bool {
        true
    }
    fn reported_delay(&self) -> u32 {
        self.latency.saturating_add(FRAMES as u32)
    }
    fn reset(&mut self) {
        self.audio.clear();
        self.aux_block.fill([0.;FRAMES]);
        self.midi_emitted.clear();
        self.midi_delayed.clear();
        self.events.clear();
        self.parameters.clear();
        for channel in 0..16 {
            self.midi(0, [0xb0 | channel, 120, 0]);
        }
    }
}

impl HostedEffect for Bridge {
    fn route_midi_fx(&mut self, event: os_engine::instrument::MidiEvent) {
        os_engine::Instrument::route_midi(self, event);
    }
    fn set_midi_output_fx(&mut self, routed: bool) {
        os_engine::Instrument::set_midi_output(self, routed);
    }
    fn take_midi_output_fx(&mut self, visit: &mut dyn FnMut(os_engine::instrument::MidiEvent)) {
        os_engine::Instrument::take_midi_output(self, visit);
    }

    fn process_fx(&mut self, rate: u32, left: &mut [f32], right: &mut [f32]) {
        self.render(rate, left, right, true);
    }
    fn param_fx(&mut self, _: u32, id: u32, value: f64) {
        self.queue_param(id, value);
    }
    fn tick_params_fx(&self) -> bool {
        true
    }
    fn transport_fx(&mut self, song: &TransportInfo) {
        self.song = Some(*song);
    }
    fn reset_fx(&mut self) {
        self.reset();
    }
    fn reported_delay_fx(&self) -> u32 {
        self.latency.saturating_add(FRAMES as u32)
    }
}

impl Plugin for Bridge {
    fn desc(&self) -> &Descriptor {
        &self.desc
    }
    fn activate(&mut self, rate: u32) -> bool {
        if let Ok(mut engine) = self.engine.try_lock() {
            engine.activate(rate);
            return true;
        }
        false
    }
    fn take_ui_job(&mut self) -> Option<os_host::UiJob> {
        let editor = self.editor.clone();
        self.ui_prepared = true;
        Some(Box::new(move || editor.idle()))
    }

    fn idle(&mut self) {
        if !std::mem::take(&mut self.ui_prepared) { self.editor.idle(); }
    }
    fn latency(&self) -> u32 {
        self.latency.saturating_add(FRAMES as u32)
    }
    fn stopped(&self) -> Option<u32> {
        self.failed.then_some(0x00000102)
    }
    fn set_offline(&mut self, offline: bool) {
        if self.offline != offline {
            self.reset();
            self.offline = offline;
            if let Ok(mut engine) = self.engine.try_lock() {
                engine.set_offline(offline);
            }
        }
    }
    fn has_editor(&self) -> bool { self.editor.supported }
    fn editor_open(&self) -> bool { self.editor.visible.load(Ordering::Acquire) }
    fn editor_session(&mut self) -> Option<os_host::EditorSession> {
        let editor = Arc::downgrade(&self.editor);
        Some(Box::new(move |action| {
            editor.upgrade().ok_or("Bridged plugin was removed")?.perform(action)
        }))
    }
    fn open_editor(&mut self, parent: Handle, scale: f32) -> Result<(u32, u32), String> {
        self.editor.perform(os_host::EditorAction::Open { parent, scale })
    }
    fn editor_size(&self) -> Option<(u32, u32)> { None }
    fn close_editor(&mut self) { let _ = self.editor.perform(os_host::EditorAction::Close); }
    fn programs(&self) -> Vec<(u32, u32, String)> {
        let Ok(engine) = self.engine.try_lock() else {
            return Vec::new();
        };
        let count = unsafe { (engine.api.carla_get_program_count)(engine.engine, 0) };
        (0..count.min(16384))
            .map(|i| {
                let name =
                    string(unsafe { (engine.api.carla_get_program_name)(engine.engine, 0, i) });
                (
                    0,
                    i,
                    if name.is_empty() {
                        format!("Program {}", i + 1)
                    } else {
                        name
                    },
                )
            })
            .collect()
    }
    fn select_program(&mut self, _: u32, index: u32) -> bool {
        let Ok(engine) = self.engine.try_lock() else {
            return false;
        };
        unsafe {
            if index >= (engine.api.carla_get_program_count)(engine.engine, 0) {
                return false;
            }
            (engine.api.carla_set_program)(engine.engine, 0, index);
        }
        true
    }
    fn param_count(&self) -> usize {
        self.param_info.len()
    }
    fn param_info(&self, index: usize) -> Option<ParamInfo> {
        self.param_info.get(index).cloned()
    }
    fn param_value(&self, id: u32) -> Option<f64> {
        self.param_info.get(id as usize)?;
        let engine = self.engine.try_lock().ok()?;
        Some(f64::from(unsafe {
            (engine.api.carla_get_current_parameter_value)(engine.engine, 0, id)
        }))
    }
    fn set_param(&mut self, id: u32, value: f64) -> bool {
        if self.param_info.get(id as usize).is_none() {
            return false;
        }
        let Ok(engine) = self.engine.try_lock() else {
            return false;
        };
        unsafe {
            (engine.api.carla_set_parameter_value)(
                engine.engine,
                0,
                id,
                value.clamp(0., 1.) as f32,
            );
        }
        true
    }
    fn save_state(&self) -> Option<Vec<u8>> {
        self.save_project_state(Duration::from_secs(2))
    }
    fn save_project_state(&self, wait: Duration) -> Option<Vec<u8>> {
        if self.waiting_since.is_some() && wait < Duration::from_secs(2) { return None; }
        if self.chunks {
            let (reply, state) = mpsc::channel();
            self.work.try_send(Work::SaveChunk(reply)).ok()?;
            // Carla can wait up to a minute on a stalled plug-in. Let the project
            // save use its existing snapshot if the worker cannot reply promptly.
            return state.recv_timeout(wait).ok().flatten();
        }
        let engine = self.engine.try_lock().ok()?;
        unsafe {
            let values = (0..self.param_info.len())
                .map(|i| (engine.api.carla_get_current_parameter_value)(engine.engine, 0, i as u32))
                .collect();
            let index = (engine.api.carla_get_current_program_index)(engine.engine, 0);
            Some(
                Saved::Params {
                    program: (index >= 0).then_some(index),
                    values,
                }
                .to_bytes(),
            )
        }
    }
    fn load_state(&mut self, data: &[u8]) -> bool {
        let Some(state) = Saved::parse(data, self.chunks) else {
            return false;
        };
        let Ok(engine) = self.engine.try_lock() else {
            return false;
        };
        unsafe {
            match state {
                Saved::Chunk(chunk) if self.chunks && !chunk.is_empty() => {
                    let encoded = CString::new(STANDARD.encode(chunk)).expect("base64 has no NUL");
                    (engine.api.carla_set_chunk_data)(engine.engine, 0, encoded.as_ptr());
                }
                Saved::Params { program, values } => {
                    if let Some(program) = program.filter(|p| *p >= 0) {
                        (engine.api.carla_set_program)(engine.engine, 0, program as u32);
                    }
                    for (i, value) in values.into_iter().take(self.param_info.len()).enumerate() {
                        (engine.api.carla_set_parameter_value)(engine.engine, 0, i as u32, value);
                    }
                }
                _ => return false,
            }
        }
        true
    }
}

#[cfg(test)]
#[test]
#[ignore = "requires the installed Carla runtime and fixed-block 32-bit fixture"]
fn legacy_vst2_fixed_quantum_preserves_note_and_audio_order() {
    let runtime = std::path::PathBuf::from(std::env::var_os("ML_CARLA_TEST_RUNTIME").unwrap());
    let path = std::path::PathBuf::from(std::env::var_os("ML_CARLA_STRICT_FIXTURE").unwrap());
    let desc = Descriptor {
        format: os_host::Format::Vst2,
        id: "4C4D5832".into(),
        name: "Bridge Test Synth".into(),
        vendor: "ML Studio test".into(),
        version: String::new(),
        features: vec![os_host::VST2_X86.into()],
        kind: os_host::Kind::Instrument,
        path,
    };
    let instance = create(&runtime, desc).unwrap();
    let mut plug = instance.lock().unwrap();
    assert_eq!(plug.reported_delay(), FRAMES as u32);
    // Drive the render path deterministically without a Windows audio-device clock.
    plug.set_offline(true);
    for rate in [44100, 48000, 96000] {
        assert!(plug.activate(rate));
        Instrument::reset(&mut *plug);
        let mut pcm = Vec::new();
        let mut position = 0;
        for chunk in [17, 91, 151, 61, 384, 127, 777] {
            if position == 0 {
                plug.note_on(11, 60, 1.0);
            }
            if position == 259 {
                plug.note_off(24, 60);
            }
            let mut left = vec![0.0; chunk];
            let mut right = vec![0.0; chunk];
            Instrument::process(&mut *plug, rate, &mut left, &mut right);
            assert_eq!(left, right);
            pcm.extend_from_slice(&left);
            position += chunk;
        }
        assert!(pcm[..FRAMES].iter().all(|&x| x == 0.0));
        assert!(pcm[FRAMES..].iter().all(|&x| x.abs() < 0.5), "fixed-block plug-in returned corruption at {rate}");
        assert!(pcm[FRAMES..FRAMES + 256].iter().any(|&x| x > 0.01), "note audio lost at {rate}");
        assert!(pcm[FRAMES + 512..].iter().all(|&x| x <= 0.0), "note-off lost at {rate}");
    }
}
