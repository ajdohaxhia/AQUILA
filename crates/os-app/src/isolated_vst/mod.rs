//! An opt-in stereo VST3 insert. Only its helper loads the processor. Two 128-frame
//! quanta allow one child block to finish while the host collects the next one.
pub(crate) mod child;
mod protocol;
#[cfg(test)]
mod tests;
use os_engine::TransportInfo;
use os_host::{Descriptor, HostedEffect, Instrument, ParamEvent, ParamInfo, Plugin, SharedPlugin};
use protocol::{Automation, Midi, N, Reply, Request};
use os_engine::instrument::MidiEvent;
use std::{
    ffi::c_void,
    io::{BufReader, BufWriter},
    os::windows::process::CommandExt,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};

pub(crate) const VISIBILITY: &str = "visible-isolated-vst3";
type Answer = Result<(Reply, Vec<u8>), String>;
struct Block {
    seq: u64,
    channels: [[f32; N]; 4],
    song: Option<TransportInfo>,
    params: Vec<Automation>,
    keyed: bool,
    midi: Vec<Midi>,
    capture_midi: bool,
}
impl Default for Block {
    fn default() -> Self {
        Self {
            seq: 0,
            channels: [[0.; N]; 4],
            song: None,
            params: Vec::with_capacity(64),
            keyed: false,
            midi: Vec::new(),
            capture_midi: false,
        }
    }
}
enum Work {
    Audio(Box<Block>),
    Control(Request, Vec<u8>, Instant, mpsc::Sender<Answer>),
}
#[derive(Clone)]
struct Link(mpsc::SyncSender<Work>);
impl Link {
    fn start(
        &self,
        request: Request,
        data: Vec<u8>,
        wait: Duration,
    ) -> Result<mpsc::Receiver<Answer>, String> {
        let (tx, rx) = mpsc::channel();
        self.0
            .try_send(Work::Control(request, data, Instant::now() + wait, tx))
            .map_err(|_| "Isolated insert is busy".to_owned())?;
        Ok(rx)
    }
    fn call(&self, request: Request, data: Vec<u8>, wait: Duration) -> Answer {
        self.start(request, data, wait)?
            .recv_timeout(wait)
            .map_err(|_| "Isolated insert did not reply in time".to_owned())?
    }
}

struct Endpoint {
    link: Link,
    result: mpsc::Receiver<Box<Block>>,
    child: Child,
}
impl Drop for Endpoint {
    fn drop(&mut self) {
        // This is the single helper created for this insert. A vendor hang cannot hold project close.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Endpoint {
    fn new(desc: &Descriptor) -> Result<Self, String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        #[cfg(test)]
        let exe = std::env::var_os("ML_TEST_ISOLATION_APP")
            .map(std::path::PathBuf::from)
            .unwrap_or(exe);
        Self::with_exe(desc, &exe)
    }
    fn with_exe(desc: &Descriptor, exe: &std::path::Path) -> Result<Self, String> {
        let mut child = Command::new(exe)
            .arg("--vst3-insert-worker")
            .arg(&desc.path)
            .arg(&desc.id)
            .creation_flags(0x08000000)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        let mut reader = BufReader::new(child.stdout.take().unwrap());
        let mut writer = BufWriter::new(child.stdin.take().unwrap());
        let (tx, rx) = mpsc::sync_channel(4);
        let (done, result) = mpsc::channel();
        std::thread::spawn(move || {
            let mut raw = Vec::with_capacity(N * 16);
            while let Ok(item) = rx.recv() {
                match item {
                    Work::Control(req, data, expiry, reply) => {
                        if Instant::now() >= expiry {
                            continue;
                        }
                        let result = protocol::write(&mut writer, &req, &data)
                            .and_then(|_| protocol::read::<Reply>(&mut reader));
                        let fatal = result.is_err();
                        let result = result.map_err(|e| e.to_string()).and_then(
                            |(mut head, data)| match head.error.take() {
                                Some(e) => Err(e),
                                None => Ok((head, data)),
                            },
                        );
                        let _ = reply.send(result);
                        if fatal {
                            break;
                        }
                    }
                    Work::Audio(mut block) => {
                        raw.clear();
                        let count = if block.keyed { 4 } else { 2 };
                        for &v in block.channels[..count].iter().flatten() {
                            raw.extend_from_slice(&v.to_le_bytes());
                        }
                        let req = Request::Audio {
                            song: block.song,
                            params: std::mem::take(&mut block.params),
                            keyed: block.keyed,
                            midi: std::mem::take(&mut block.midi),
                            capture_midi: block.capture_midi,
                        };
                        let result = protocol::write(&mut writer, &req, &raw)
                            .and_then(|_| protocol::read::<Reply>(&mut reader));
                        if let Request::Audio { mut params, .. } = req {
                            params.clear();
                            block.params = params;
                        }
                        let Ok((head, data)) = result else {
                            break;
                        };
                        block.midi = head.midi;
                        if head.error.is_some() || data.len() != N * 8 {
                            break;
                        }
                        for (dst, s) in block.channels[..2]
                            .iter_mut()
                            .flatten()
                            .zip(data.chunks_exact(4))
                        {
                            let v = f32::from_le_bytes(s.try_into().unwrap());
                            *dst = if v.is_finite() { v } else { 0. };
                        }
                        if done.send(block).is_err() {
                            break;
                        }
                    }
                }
            }
        });
        Ok(Self {
            link: Link(tx),
            result,
            child,
        })
    }
}
struct Insert {
    desc: Descriptor,
    io: Endpoint,
    metadata: Reply,
    revision: u64,
    poll: Option<mpsc::Receiver<Answer>>,
    params: Vec<(ParamInfo, f64)>,
    edits: Vec<ParamEvent>,
    saved: Mutex<Option<Vec<u8>>>,
    view: Arc<Mutex<Option<(u32, u32)>>>,
    late: bool,
    rate: u32,
    offline: bool,
    failed: bool,
    song: Option<TransportInfo>,
    sequence: u64,
    filled: usize,
    staging: Box<Block>,
    spare: Vec<Box<Block>>,
    output: [[f32; N]; 2],
    previous: [[f32; N]; 2],
    points: Vec<Automation>,
    midi_points: Vec<Midi>,
    midi_playing: Vec<Midi>,
    midi_emitted: Vec<MidiEvent>,
    capture_midi: bool,
}
pub(crate) fn create(desc: &Descriptor) -> Result<SharedPlugin, String> {
    let insert = build(desc)?;
    Ok(os_host::share(
        insert,
        os_host::guard::module_named(std::path::Path::new("ML Studio isolated VST3 proxy")),
    ))
}

fn build(desc: &Descriptor) -> Result<Insert, String> {
    let io = Endpoint::new(desc)?;
    let (mut metadata, _) = io
        .link
        .call(Request::Info, vec![], Duration::from_secs(12))?;
    let params = metadata.params.take().unwrap_or_default();
    Ok(Insert {
        desc: desc.clone(),
        revision: metadata.revision,
        params,
        io,
        metadata,
        poll: None,
        edits: vec![],
        saved: Mutex::new(None),
        view: Arc::default(),
        late: false,
        rate: 48000,
        offline: false,
        failed: false,
        song: None,
        sequence: 0,
        filled: 0,
        staging: Box::default(),
        spare: (0..3).map(|_| Box::default()).collect(),
        output: [[0.; N]; 2],
        previous: [[0.; N]; 2],
        points: Vec::with_capacity(64),
        midi_points: Vec::new(),
        midi_playing: Vec::new(),
        midi_emitted: Vec::new(),
        capture_midi: false,
    })
}
const CONTROL: Duration = Duration::from_secs(3);
impl Insert {
    fn accept(&mut self, mut block: Box<Block>, expected: Option<u64>) -> bool {
        let matched = Some(block.seq) == expected;
        if matched {
            self.output.copy_from_slice(&block.channels[..2]);
            std::mem::swap(&mut self.midi_playing, &mut block.midi);
        }
        block.params.clear();
        block.midi.clear();
        self.spare.push(block);
        matched
    }
    fn finish(&mut self) {
        let expected = self.sequence.checked_sub(1);
        self.output = self.previous;
        self.midi_playing.clear();
        self.previous.copy_from_slice(&self.staging.channels[..2]);
        let mut got = false;
        while let Ok(block) = self.io.result.try_recv() {
            self.late = false;
            got |= self.accept(block, expected);
        }
        if !got && expected.is_some() && self.spare.len() < 3 && !self.failed {
            if self.offline {
                let deadline = Instant::now() + Duration::from_secs(10);
                loop {
                    match self
                        .io
                        .result
                        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                    {
                        Ok(block) => {
                            if self.accept(block, expected) {
                                break;
                            }
                        }
                        Err(_) => {
                            self.failed = true;
                            break;
                        }
                    }
                }
            } else if !self.late {
                // A Windows timed channel wait can sleep an entire scheduler tick.
                // Allow a short handoff for a healthy helper. A late helper gets no more audio-thread time.
                let budget =
                    Duration::from_secs_f64((N as f64 / self.rate.max(1) as f64 / 8.).min(0.00035));
                let deadline = Instant::now() + budget;
                while !got && Instant::now() < deadline {
                    match self.io.result.try_recv() {
                        Ok(block) => got = self.accept(block, expected),
                        Err(mpsc::TryRecvError::Disconnected) => {
                            self.failed = true;
                            break;
                        }
                        Err(mpsc::TryRecvError::Empty) => std::hint::spin_loop(),
                    }
                }
                self.late = !got;
            }
        }
        if !self.failed
            && let Some(spare) = self.spare.pop()
        {
            self.staging.seq = self.sequence;
            self.staging.capture_midi = self.capture_midi;
            let block = std::mem::replace(&mut self.staging, spare);
            if let Err(e) = self.io.link.0.try_send(Work::Audio(block)) {
                let item = match e {
                    mpsc::TrySendError::Full(v) => v,
                    mpsc::TrySendError::Disconnected(v) => {
                        self.failed = true;
                        v
                    }
                };
                if let Work::Audio(block) = item {
                    self.spare.push(block);
                }
            }
        }
        self.staging.params.clear();
        self.staging.midi.clear();
        self.staging.keyed = false;
        self.sequence = self.sequence.wrapping_add(1);
        self.filled = 0;
    }
    fn render(
        &mut self,
        rate: u32,
        left: &mut [f32],
        right: &mut [f32],
        key: Option<(&[f32], &[f32])>,
    ) {
        self.midi_emitted.clear();
        let total = left.len().min(right.len());
        let mut offset = 0;
        while offset < total {
            let begin = self.filled;
            let n = (N - begin).min(total - offset);
            if begin == 0 {
                self.staging.song = self.song.map(|clock| clock.advanced(offset as u64, rate));
            }
            for &(at, id, v) in &self.points {
                if (offset..offset + n).contains(&(at as usize)) {
                    self.staging
                        .params
                        .push(((begin + at as usize - offset) as u32, id, v));
                }
            }
            for &(at, bytes) in &self.midi_points {
                if (offset..offset + n).contains(&(at as usize)) && self.staging.midi.len() < 1024 {
                    self.staging.midi.push(((begin + at as usize - offset) as u32, bytes));
                }
            }
            if self.capture_midi {
                self.midi_emitted.extend(self.midi_playing.iter()
                    .filter(|(at, _)| (begin..begin + n).contains(&(*at as usize)))
                    .map(|&(at, bytes)| MidiEvent { offset: offset as u32 + at - begin as u32, bytes }));
            }
            for j in 0..n {
                let t = begin + j;
                let k = offset + j;
                self.staging.channels[0][t] = left[k];
                self.staging.channels[1][t] = right[k];
                self.staging.channels[2][t] =
                    key.and_then(|(l, _)| l.get(k)).copied().unwrap_or(0.);
                self.staging.channels[3][t] =
                    key.and_then(|(_, r)| r.get(k)).copied().unwrap_or(0.);
                left[k] = self.output[0][t];
                right[k] = self.output[1][t];
            }
            self.staging.keyed |= key.is_some();
            self.filled += n;
            offset += n;
            if self.filled == N {
                self.finish();
            }
        }
        self.points.clear();
        self.midi_points.clear();
    }
    fn clear_audio(&mut self) {
        self.sequence = self.sequence.wrapping_add(10);
        self.filled = 0;
        self.staging.params.clear();
        self.staging.keyed = false;
        self.points.clear();
        self.previous = [[0.; N]; 2];
        self.output = self.previous;
        self.midi_points.clear();
        self.staging.midi.clear();
        self.midi_playing.clear();
        self.midi_emitted.clear();
    }
    fn update(&mut self, mut head: Reply) {
        self.revision = head.revision;
        if let Some(list) = head.params.take() {
            self.params = list;
        }
        for event in &head.events {
            if let ParamEvent::Value(id, v) | ParamEvent::Sync(id, v) = *event
                && let Some((_, value)) = self.params.iter_mut().find(|(p, _)| p.id == id)
            {
                *value = v;
            }
        }
        if let Some(size) = head.size
            && let Ok(mut view) = self.view.try_lock()
            && view.is_some()
        {
            *view = Some(size);
        }
        self.edits.append(&mut head.events);
        self.metadata = head;
    }
}
impl Instrument for Insert {
    fn note_on(&mut self, _: u32, _: u8, _: f32) {}
    fn note_off(&mut self, _: u32, _: u8) {}
    fn process(&mut self, _: u32, l: &mut [f32], r: &mut [f32]) {
        l.fill(0.);
        r.fill(0.);
    }
}
impl HostedEffect for Insert {
    fn route_midi_fx(&mut self, event: MidiEvent) {
        if self.midi_points.len() < 1024 {
            self.midi_points.push((event.offset, event.bytes));
        }
    }
    fn set_midi_output_fx(&mut self, routed: bool) {
        self.capture_midi = routed;
    }
    fn take_midi_output_fx(&mut self, visit: &mut dyn FnMut(MidiEvent)) {
        self.midi_emitted.drain(..).for_each(visit);
    }
    fn process_fx(&mut self, rate: u32, l: &mut [f32], r: &mut [f32]) {
        self.render(rate, l, r, None);
    }
    fn process_fx_keyed(&mut self, rate: u32, l: &mut [f32], r: &mut [f32], key: (&[f32], &[f32])) {
        self.render(rate, l, r, Some(key));
    }
    fn reported_delay_fx(&self) -> u32 {
        self.latency()
    }
    fn param_fx(&mut self, off: u32, index: u32, value: f64) {
        self.points.push((off, index, value));
    }
    fn transport_fx(&mut self, info: &TransportInfo) {
        self.song = Some(*info);
    }
    fn reset_fx(&mut self) {
        self.clear_audio();
        let _ = self.io.link.start(Request::Reset, vec![], CONTROL);
    }
}
impl Plugin for Insert {
    fn desc(&self) -> &Descriptor {
        &self.desc
    }
    fn activate(&mut self, rate: u32) -> bool {
        if let Ok((reply, _)) = self.io.link.call(Request::Activate(rate), vec![], CONTROL) {
            self.update(reply);
            self.rate = rate;
            true
        } else {
            false
        }
    }
    fn idle(&mut self) {
        if self.io.child.try_wait().ok().flatten().is_some() {
            self.failed = true;
            return;
        }
        if let Some(rx) = &self.poll {
            match rx.try_recv() {
                Ok(Ok((head, _))) => {
                    self.poll = None;
                    self.update(head);
                }
                Ok(Err(_)) | Err(mpsc::TryRecvError::Disconnected) => self.poll = None,
                Err(mpsc::TryRecvError::Empty) => return,
            }
        }
        self.poll = self
            .io
            .link
            .start(
                Request::Poll(self.revision),
                vec![],
                Duration::from_millis(100),
            )
            .ok();
    }
    fn has_editor(&self) -> bool {
        self.metadata.editor
    }
    fn editor_open(&self) -> bool {
        self.view.lock().is_ok_and(|v| v.is_some())
    }
    fn editor_session(&mut self) -> Option<os_host::EditorSession> {
        let link = self.io.link.clone();
        let view = Arc::downgrade(&self.view);
        Some(Box::new(move |action| {
            let view = view.upgrade().ok_or("Isolated insert was removed")?;
            match action {
                os_host::EditorAction::Open { parent, scale } => {
                    let (reply, _) =
                        link.call(Request::Open(parent as usize, scale), vec![], CONTROL)?;
                    let size = reply
                        .size
                        .ok_or("Isolated editor did not return its size")?;
                    *view.lock().map_err(|_| "Editor state unavailable")? = Some(size);
                    Ok(size)
                }
                os_host::EditorAction::Close => {
                    let result = link.call(Request::Close, vec![], Duration::from_millis(250));
                    *view.lock().map_err(|_| "Editor state unavailable")? = None;
                    result.map(|_| (0, 0))
                }
            }
        }))
    }
    fn open_editor(&mut self, parent: *mut c_void, scale: f32) -> Result<(u32, u32), String> {
        self.editor_session().unwrap()(os_host::EditorAction::Open { parent, scale })
    }
    fn editor_size(&self) -> Option<(u32, u32)> {
        *self.view.lock().ok()?
    }
    fn close_editor(&mut self) {
        if self.editor_open() {
            let _ = self.editor_session().unwrap()(os_host::EditorAction::Close);
        }
    }
    fn save_state(&self) -> Option<Vec<u8>> {
        self.capture(CONTROL)
            .or_else(|| self.saved.lock().ok()?.clone())
    }
    fn save_project_state(&self, wait: Duration) -> Option<Vec<u8>> {
        self.capture(wait)
    }
    fn load_state(&mut self, data: &[u8]) -> bool {
        if self
            .io
            .link
            .call(Request::Load, data.to_vec(), CONTROL)
            .is_err()
        {
            return false;
        }
        *self.saved.lock().unwrap() = Some(data.to_vec());
        self.revision = u64::MAX;
        true
    }
    fn latency(&self) -> u32 {
        self.metadata.latency.saturating_add(2 * N as u32)
    }
    fn param_count(&self) -> usize {
        self.params.len()
    }
    fn param_info(&self, index: usize) -> Option<ParamInfo> {
        Some(self.params.get(index)?.0.clone())
    }
    fn param_value(&self, id: u32) -> Option<f64> {
        self.params.iter().find(|(p, _)| p.id == id).map(|p| p.1)
    }
    fn param_text(&self, id: u32, v: f64) -> Option<String> {
        self.io
            .link
            .call(Request::Text(id, v), vec![], Duration::from_millis(20))
            .ok()?
            .0
            .text
    }
    fn param_revision(&self) -> u64 {
        self.revision
    }
    fn set_param(&mut self, id: u32, v: f64) -> bool {
        if self
            .io
            .link
            .call(Request::Set(id, v), vec![], Duration::from_millis(50))
            .is_err()
        {
            return false;
        }
        if let Some((_, value)) = self.params.iter_mut().find(|(p, _)| p.id == id) {
            *value = v;
        }
        true
    }
    fn take_param_events(&mut self) -> Vec<ParamEvent> {
        std::mem::take(&mut self.edits)
    }
    fn set_offline(&mut self, on: bool) {
        if self.offline != on {
            self.offline = on;
            self.clear_audio();
            let _ = self.io.link.call(Request::Offline(on), vec![], CONTROL);
        }
    }
    fn stopped(&self) -> Option<u32> {
        self.failed.then_some(1)
    }
}
impl Insert {
    fn capture(&self, wait: Duration) -> Option<Vec<u8>> {
        let (_, data) = self.io.link.call(Request::Save, vec![], wait).ok()?;
        *self.saved.lock().ok()? = Some(data.clone());
        Some(data)
    }
}

pub(crate) fn switch(
    app: &mut crate::app::App,
    track: u16,
    slot: u8,
    on: bool,
) -> Result<(), String> {
    use crate::{mixer, plugins, project_plugins};
    use os_flp::wrapper;
    if mixer::locked(&app.state, track) {
        return Err(mixer::LOCK_MESSAGE.into());
    }
    let key = plugins::fx_key(track, slot);
    let current = app
        .plugins
        .hosted
        .get(&key)
        .ok_or("Select a hosted VST3 effect")?;
    let was = current.isolated;
    let desc = app
        .plugins
        .descriptor(key)
        .ok_or("VST3 identity is unavailable")?;
    if desc.format != os_host::Format::Vst3
        || desc.kind != os_host::Kind::Effect
        || project_plugins::is_builtin(&desc)
    {
        return Err("Select an external VST3 insert".into());
    }
    let index = app
        .plugins
        .effects
        .iter()
        .position(|a| a.desc.uid() == desc.uid() && a.desc.path == desc.path)
        .ok_or("VST3 is missing from the catalog")?;
    let mut before = mixer::channel_copy(&app.state, track).ok_or("Mixer track was removed")?;
    let old = before
        .track
        .slots
        .get_mut(usize::from(slot))
        .and_then(Option::as_mut)
        .ok_or("Mixer slot was removed")?;
    let captured = app.plugins.state_for_save(
        key,
        Instant::now() + Duration::from_millis(24),
        Instant::now() + Duration::from_millis(180),
    );
    let state=captured.or_else(||project_plugins::wrapped_slot(old).filter(|r| r.format=="vst3" && r.id.eq_ignore_ascii_case(&desc.id)).map(|r|r.state))
        .filter(|s|!s.is_empty()).ok_or("Could not capture or recover this insert’s state. The existing insert is still running.")?;
    let hosted = app
        .plugins
        .prepare_effect_mode(index, Some(&state), true, on)?;
    let base = (old.name == wrapper::WRAPPER).then_some(old.state.as_slice());
    old.state = wrapper::encode(base, &project_plugins::plugin_ref(&desc, state));
    old.name = wrapper::WRAPPER.into();
    wrapper::set_isolated(&mut old.state, was);
    let mut next = old.clone();
    wrapper::set_isolated(&mut next.state, on);
    if was != on {
        crate::history::record(
            &mut app.state,
            "VST3 process isolation",
            crate::history::Snap::MixerChannel(Box::new(before)),
        );
    }
    app.plugins.drop_key(key);
    app.plugins.hosted.insert(key, hosted);
    mixer::track_mut(&mut app.state, track).unwrap().slots[slot as usize] = Some(next);
    app.transport.set_effects(app.plugins.effects());
    app.state.piano.dirty = true;
    Ok(())
}
