// SPDX-License-Identifier: GPL-3.0-or-later
//! Windows VST3 instruments added from the picker have a Win32 UI thread of
//! their own. The instrument is initialized and controlled on that STA. The
//! audio engine still renders the original instance in process.
#[cfg(test)]
mod tests;

use super::{Available, activate_with_state, create_instrument};
use os_engine::TransportInfo;
use os_engine::instrument::{GeneratedNote, MidiEvent, NoteLevels};
use os_host::{
    Descriptor, EditorAction, EditorLayout, HostedEffect, Instrument, ParamEvent, ParamInfo,
    Plugin, SharedPlugin,
};
use std::ffi::c_void;
use std::sync::{
    Arc, Mutex, Weak,
    atomic::{AtomicUsize, Ordering},
    mpsc,
};
use std::time::{Duration, Instant};

const CONTROL_WAIT: Duration = Duration::from_millis(100);
const EDITOR_WAIT: Duration = Duration::from_secs(3);
const LOAD_WAIT: Duration = Duration::from_secs(90);
static STARTING: AtomicUsize = AtomicUsize::new(0);

struct Starting;
impl Drop for Starting {
    fn drop(&mut self) {
        STARTING.fetch_sub(1, Ordering::AcqRel);
    }
}

type Job = Box<dyn FnOnce(&SharedPlugin) + Send>;
#[derive(Clone)]
pub(super) struct Owner(Arc<mpsc::SyncSender<Job>>);

impl Owner {
    fn request<T: Send + 'static>(
        &self,
        wait: Duration,
        job: impl FnOnce(&SharedPlugin) -> T + Send + 'static,
    ) -> Option<mpsc::Receiver<T>> {
        let (send, receive) = mpsc::channel();
        let expires = Instant::now() + wait;
        self.0
            .try_send(Box::new(move |plugin| {
                if Instant::now() < expires {
                    let _ = send.send(job(plugin));
                }
            }))
            .ok()?;
        Some(receive)
    }

    fn call<T: Send + 'static>(
        &self,
        wait: Duration,
        job: impl FnOnce(&SharedPlugin) -> T + Send + 'static,
    ) -> Option<T> {
        self.request(wait, job)?.recv_timeout(wait).ok()
    }

    fn control<T: Send + 'static>(
        &self,
        wait: Duration,
        job: impl FnOnce(&mut dyn Plugin) -> T + Send + 'static,
    ) -> Option<T> {
        self.call(wait, move |p| p.lock().ok().map(|mut p| job(&mut *p)))?
    }

    #[cfg(plugin_windows)]
    pub(super) fn request_project_state(
        &self,
        proxy: &SharedPlugin,
        lock_deadline: Instant,
        reply_deadline: Instant,
    ) -> Option<mpsc::Receiver<Option<Vec<u8>>>> {
        let proxy = Arc::downgrade(proxy);
        self.request(
            reply_deadline.saturating_duration_since(Instant::now()),
            move |native| {
                let proxy = proxy.upgrade()?;
                // Reserve the instance just as the synchronous save does, so the
                // renderer defers audio while the owner serializes the state.
                let mut reservation = loop {
                    match proxy.try_lock() {
                        Ok(lock) => break lock,
                        Err(std::sync::TryLockError::WouldBlock)
                            if Instant::now() < lock_deadline =>
                        {
                            std::thread::sleep(Duration::from_millis(1));
                        }
                        _ => return None,
                    }
                };
                reservation.idle();
                let remaining = reply_deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    return None;
                }
                native.try_lock().ok()?.save_project_state(remaining)
            },
        )
    }

    // A vendor editor can synchronously message its host HWND while attaching
    // or detaching. Service sent messages only, leaving ordinary window events
    // for the host's outer event loop.
    fn editor<T: Send + 'static>(
        &self,
        job: impl FnOnce(&SharedPlugin) -> T + Send + 'static,
    ) -> Option<T> {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            MSG, PM_NOREMOVE, PM_QS_SENDMESSAGE, PeekMessageW,
        };
        let deadline = Instant::now() + EDITOR_WAIT;
        let reply = self.request(EDITOR_WAIT, job)?;
        loop {
            match reply.recv_timeout(
                Duration::from_millis(4).min(deadline.saturating_duration_since(Instant::now())),
            ) {
                Ok(value) => return Some(value),
                Err(mpsc::RecvTimeoutError::Disconnected) => return None,
                Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() >= deadline => return None,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    let mut msg: MSG = unsafe { std::mem::zeroed() };
                    unsafe {
                        PeekMessageW(
                            &mut msg,
                            std::ptr::null_mut(),
                            0,
                            0,
                            PM_NOREMOVE | PM_QS_SENDMESSAGE,
                        );
                    }
                }
            }
        }
    }
}

pub(super) struct Pending {
    pub name: String,
    pub index: usize,
    pub owner: Owner,
    pub requested: Option<bool>,
    since: Instant,
    reply: mpsc::Receiver<Result<SharedPlugin, String>>,
}

impl Pending {
    pub fn start(index: usize, available: Available, rate: u32) -> Result<Self, String> {
        STARTING
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |value| {
                (value < 4).then_some(value + 1)
            })
            .map_err(|_| {
                "Four VST3 instruments are still starting. Wait for one of them to finish."
                    .to_owned()
            })?;
        let permit = Starting;
        let name = available.desc.name.clone();
        let (send, reply) = mpsc::channel();
        let (jobs, receive) = mpsc::sync_channel::<Job>(8);
        let owner = Owner(Arc::new(jobs));
        let worker_owner = owner.clone();
        std::thread::Builder::new()
            .name("ML Studio VST3 instrument UI".into())
            .spawn(move || {
                use windows_sys::Win32::System::Com::{
                    COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize,
                };
                let initialized = unsafe {
                    CoInitializeEx(std::ptr::null_mut(), COINIT_APARTMENTTHREADED as u32)
                };
                if initialized < 0 {
                    let _ = send.send(Err("Could not start the VST3 instrument UI thread".into()));
                    return;
                }
                struct Apartment;
                impl Drop for Apartment {
                    fn drop(&mut self) {
                        unsafe { CoUninitialize() }
                    }
                }
                let _apartment = Apartment;
                let made = create_instrument(&available).and_then(|(native, _)| {
                    let metadata = {
                        let mut instance = native
                            .lock()
                            .map_err(|_| "VST3 instrument is unavailable")?;
                        activate_with_state(&mut *instance, &available.desc, rate, None, false)?;
                        Metadata::read(&*instance)
                    };
                    Ok((native, metadata))
                });
                drop(permit);
                let (native, meta) = match made {
                    Ok(value) => value,
                    Err(error) => {
                        let _ = send.send(Err(error));
                        return;
                    }
                };
                let proxy: Arc<Mutex<Threaded>> = Arc::new_cyclic(|this| {
                    Mutex::new(Threaded {
                        native: native.clone(),
                        owner: worker_owner,
                        desc: available.desc,
                        meta,
                        pending_idle: None,
                        pending_layout: None,
                        next_resize: None,
                        edits: Vec::new(),
                        automation: Vec::new(),
                        menu: None,
                        this: this.clone(),
                    })
                });
                let proxy: SharedPlugin = proxy;
                if send.send(Ok(proxy)).is_err() {
                    return;
                }
                loop {
                    crate::device::pump();
                    match receive.recv_timeout(Duration::from_millis(8)) {
                        Ok(job) => job(&native),
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                }
                // The thread's reference outlives the proxy and its renderer calls.
                // Dropping here closes the editor and terminates the native VST3 on its STA.
                drop(native);
            })
            .map_err(|e| format!("Could not start VST3 instrument loader: {e}"))?;
        Ok(Self {
            name,
            index,
            owner,
            requested: None,
            reply,
            since: Instant::now(),
        })
    }

    pub fn poll(&self) -> Option<Result<SharedPlugin, String>> {
        match self.reply.try_recv() {
            Ok(reply) => Some(reply),
            Err(mpsc::TryRecvError::Disconnected) => {
                Some(Err("VST3 instrument loader stopped".into()))
            }
            Err(mpsc::TryRecvError::Empty) if self.since.elapsed() >= LOAD_WAIT => {
                Some(Err(format!(
                    "{} did not finish starting after {} seconds. Click the channel to retry.",
                    self.name,
                    LOAD_WAIT.as_secs()
                )))
            }
            Err(mpsc::TryRecvError::Empty) => None,
        }
    }
}

// Keep the Win32 parent on the app thread until the STA has finished using it.
// A slow attach must not block the event loop or outlive a destroyed HWND.
#[cfg(plugin_windows)]
pub(super) mod frames {
    use super::*;
    use crate::plugin_window::FrameWindow;
    use std::cell::RefCell;

    pub(crate) struct Opening {
        pub frame: FrameWindow,
        reply: mpsc::Receiver<Result<(u32, u32), String>>,
        since: Instant,
        pub show: bool,
    }

    impl Opening {
        pub(in crate::plugins) fn start(
            owner: &Owner,
            frame: FrameWindow,
            show: bool,
        ) -> Result<Self, String> {
            if CLOSING.with(|list| {
                list.borrow()
                    .iter()
                    .any(|item| item.done.is_none() && Arc::ptr_eq(&item.owner.0, &owner.0))
            }) {
                return Err("The VST3 editor is closing. Click the channel to retry.".into());
            }
            let parent = frame.area() as usize;
            let scale = frame.scale();
            let reply = owner
                .request(LOAD_WAIT, move |native| {
                    super::super::editor_action(
                        native,
                        EditorAction::Open {
                            parent: parent as *mut c_void,
                            scale,
                        },
                    )
                })
                .ok_or("The VST3 editor is busy. Click the channel to retry.")?;
            Ok(Self {
                frame,
                reply,
                since: Instant::now(),
                show,
            })
        }

        pub fn poll(&self) -> Option<Result<(u32, u32), String>> {
            match self.reply.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Empty) if self.since.elapsed() < LOAD_WAIT => None,
                Err(_) => Some(Err(
                    "The VST3 editor did not respond. Click the channel to retry.".into(),
                )),
            }
        }
    }

    struct Closing {
        _frame: FrameWindow,
        owner: Owner,
        done: Option<mpsc::Receiver<()>>,
    }

    impl Closing {
        fn finished(&mut self) -> bool {
            if self.done.is_none() {
                let (send, receive) = mpsc::channel();
                // FIFO with attach and any later reopen. Never expire a detach.
                match self.owner.0.try_send(Box::new(move |native| {
                    let _ = super::super::editor_action(native, EditorAction::Close);
                    let _ = send.send(());
                })) {
                    Ok(()) => self.done = Some(receive),
                    Err(mpsc::TrySendError::Full(_)) => return false,
                    Err(mpsc::TrySendError::Disconnected(_)) => return true,
                }
            }
            !matches!(
                self.done.as_ref().unwrap().try_recv(),
                Err(mpsc::TryRecvError::Empty)
            )
        }
    }

    thread_local! {
        static CLOSING: RefCell<Vec<Closing>> = const { RefCell::new(Vec::new()) };
    }

    pub fn close(owner: &Owner, frame: FrameWindow) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{SW_HIDE, ShowWindowAsync};
        unsafe {
            ShowWindowAsync(frame.hwnd() as _, SW_HIDE);
        }
        let mut closing = Closing {
            _frame: frame,
            owner: owner.clone(),
            done: None,
        };
        if !closing.finished() {
            CLOSING.with(|list| list.borrow_mut().push(closing));
        }
    }

    #[cfg(test)]
    pub fn closing_count() -> usize {
        CLOSING.with(|list| list.borrow().len())
    }

    pub fn sweep() {
        let mut pending = CLOSING.with(|list| std::mem::take(&mut *list.borrow_mut()));
        pending.retain_mut(|item| !item.finished());
        if !pending.is_empty() {
            CLOSING.with(|list| list.borrow_mut().extend(pending));
        }
    }
}

struct Metadata {
    params: Vec<Option<(ParamInfo, f64)>>,
    revision: u64,
    meter: Option<Arc<os_host::Meter>>,
    attention: Option<Arc<os_host::Attention>>,
    editor: bool,
    mpe: u8,
    stopped: Option<u32>,
}

impl Metadata {
    fn read(p: &dyn Plugin) -> Self {
        Self {
            params: (0..p.param_count())
                .map(|i| {
                    let info = p.param_info(i)?;
                    let value = p.param_value(info.id).unwrap_or(info.default);
                    Some((info, value))
                })
                .collect(),
            revision: p.param_revision(),
            meter: p.meter(),
            attention: p.attention(),
            editor: p.has_editor(),
            mpe: p.mpe_support(),
            stopped: p.stopped(),
        }
    }
}

struct Idle {
    meta: Option<Metadata>,
    edits: Vec<ParamEvent>,
    automation: Vec<u32>,
    menu: Option<os_host::Menu>,
    stopped: Option<u32>,
}

struct Threaded {
    // Drop the renderer reference before closing the owner's channel.
    native: SharedPlugin,
    owner: Owner,
    desc: Descriptor,
    meta: Metadata,
    pending_idle: Option<mpsc::Receiver<Option<Idle>>>,
    pending_layout: Option<mpsc::Receiver<Option<EditorLayout>>>,
    next_resize: Option<(u32, u32)>,
    this: Weak<Mutex<Threaded>>,
    edits: Vec<ParamEvent>,
    automation: Vec<u32>,
    menu: Option<os_host::Menu>,
}

impl Threaded {
    fn audio<T>(&self, fallback: T, f: impl FnOnce(&mut dyn Plugin) -> T) -> T {
        self.native.try_lock().map_or(fallback, |mut p| f(&mut *p))
    }

    fn apply_idle(&mut self, update: Idle) {
        if let Some(meta) = update.meta {
            self.meta = meta;
        }
        self.meta.stopped = update.stopped;
        for event in &update.edits {
            if let ParamEvent::Value(id, value) | ParamEvent::Sync(id, value) = *event {
                if let Some((_, prior)) = self
                    .meta
                    .params
                    .iter_mut()
                    .flatten()
                    .find(|(p, _)| p.id == id)
                {
                    *prior = value;
                }
            }
        }
        self.edits.extend(update.edits);
        self.automation.extend(update.automation);
        if update.menu.is_some() {
            self.menu = update.menu;
        }
    }

    fn editor(&self, action: EditorAction) -> Result<(u32, u32), String> {
        run_editor(&self.owner, action)
    }
}

fn run_editor(owner: &Owner, action: EditorAction) -> Result<(u32, u32), String> {
    // A raw HWND may be sent as an integer, and is only dereferenced by Win32.
    let open = match action {
        EditorAction::Open { parent, scale } => Some((parent as usize, scale)),
        EditorAction::Close => None,
    };
    owner
        .editor(move |native| {
            let action = open.map_or(EditorAction::Close, |(parent, scale)| EditorAction::Open {
                parent: parent as *mut c_void,
                scale,
            });
            super::editor_action(native, action)
        })
        .ok_or_else(|| "The VST3 editor did not respond".to_owned())?
}

impl Instrument for Threaded {
    fn note_on(&mut self, o: u32, k: u8, v: f32) {
        self.audio((), |p| p.note_on(o, k, v));
    }
    fn note_off(&mut self, o: u32, k: u8) {
        self.audio((), |p| p.note_off(o, k));
    }
    fn note_on_from(&mut self, o: u32, k: u8, v: f32, start: f32) {
        self.audio((), |p| p.note_on_from(o, k, v, start));
    }
    fn note_start(&mut self, o: u32, k: u8, v: f32, s: f32, l: NoteLevels) {
        self.audio((), |p| p.note_start(o, k, v, s, l));
    }
    fn voice_start(&mut self, o: u32, k: u8, v: f32, s: f32, l: NoteLevels, id: u32) {
        self.audio((), |p| p.voice_start(o, k, v, s, l, id));
    }
    fn voice_release(&mut self, o: u32, k: u8, id: u32) {
        self.audio((), |p| p.voice_release(o, k, id));
    }
    fn voice_choke(&mut self, o: u32, k: u8, id: u32) {
        self.audio((), |p| p.voice_choke(o, k, id));
    }
    fn voice_tune(&mut self, o: u32, k: u8, id: u32, s: f32) {
        self.audio((), |p| p.voice_tune(o, k, id, s));
    }
    fn voice_pitch(&mut self, o: u32, id: u32, b: f32, s: f32) {
        self.audio((), |p| p.voice_pitch(o, id, b, s));
    }
    fn voice_pitch_supported(&self) -> bool {
        self.audio(false, |p| p.voice_pitch_supported())
    }
    fn tune(&mut self, o: u32, k: u8, s: f32) {
        self.audio((), |p| p.tune(o, k, s));
    }
    fn draw_pitch(&mut self, o: u32, k: u8, b: f32, s: f32, r: u8) {
        self.audio((), |p| p.draw_pitch(o, k, b, s, r));
    }
    fn set_bend_range(&mut self, r: u32) {
        self.audio((), |p| p.set_bend_range(r));
    }
    fn takes_tuning(&self) -> bool {
        self.audio(false, |p| p.takes_tuning())
    }
    fn param(&mut self, o: u32, i: u32, v: f64) {
        self.audio((), |p| p.param(o, i, v));
    }
    fn midi(&mut self, o: u32, b: [u8; 3]) {
        self.audio((), |p| p.midi(o, b));
    }
    fn route_midi(&mut self, e: MidiEvent) {
        self.audio((), |p| p.route_midi(e));
    }
    fn set_midi_output(&mut self, on: bool) {
        self.audio((), |p| p.set_midi_output(on));
    }
    fn take_midi_output(&mut self, f: &mut dyn FnMut(MidiEvent)) {
        self.audio((), |p| p.take_midi_output(f));
    }
    fn set_note_output(&mut self, on: bool) {
        self.audio((), |p| p.set_note_output(on));
    }
    fn take_generated_notes(&mut self, f: &mut dyn FnMut(GeneratedNote)) {
        self.audio((), |p| p.take_generated_notes(f));
    }
    fn muted_audio_clip_frame(&mut self, frame: Option<u64>) {
        self.audio((), |p| p.muted_audio_clip_frame(frame));
    }
    fn transport(&mut self, t: &TransportInfo) {
        self.audio((), |p| p.transport(t));
    }
    fn set_smart_disable(&mut self, on: bool) {
        self.audio((), |p| p.set_smart_disable(on));
    }
    fn set_split_outputs(&mut self, on: bool) {
        self.audio((), |p| p.set_split_outputs(on));
    }
    fn extra_outputs(&self) -> usize {
        self.audio(0, |p| p.extra_outputs())
    }
    fn extra_output(&mut self, i: usize, l: &mut [f32], r: &mut [f32]) -> bool {
        self.audio(false, |p| p.extra_output(i, l, r))
    }
    fn parallel_processing(&self) -> bool {
        self.audio(false, |p| p.parallel_processing())
    }
    fn active(&self) -> bool {
        self.audio(true, |p| p.active())
    }
    fn voices(&self) -> usize {
        self.audio(0, |p| p.voices())
    }
    fn reported_delay(&self) -> u32 {
        self.audio(0, |p| p.reported_delay())
    }
    fn reset(&mut self) {
        self.audio((), |p| p.reset());
    }
    fn process(&mut self, rate: u32, l: &mut [f32], r: &mut [f32]) {
        if let Ok(mut p) = self.native.try_lock() {
            p.process(rate, l, r);
        } else {
            l.fill(0.);
            r.fill(0.);
        }
    }
}

impl HostedEffect for Threaded {
    fn process_fx(&mut self, rate: u32, l: &mut [f32], r: &mut [f32]) {
        self.audio((), |p| p.process_fx(rate, l, r));
    }
}

impl Plugin for Threaded {
    fn desc(&self) -> &Descriptor {
        &self.desc
    }
    fn meter(&self) -> Option<Arc<os_host::Meter>> {
        self.meta.meter.clone()
    }
    fn attention(&self) -> Option<Arc<os_host::Attention>> {
        self.meta.attention.clone()
    }
    fn mpe_support(&self) -> u8 {
        self.meta.mpe
    }
    fn stopped(&self) -> Option<u32> {
        self.meta.stopped
    }
    fn has_editor(&self) -> bool {
        self.meta.editor
    }
    fn smart_disable_tail(&self) -> Option<u64> {
        self.audio(None, |plugin| plugin.smart_disable_tail())
    }
    fn advance_silent(&mut self, rate: u32, frames: usize) {
        self.audio((), |plugin| plugin.advance_silent(rate, frames));
    }
    fn activate(&mut self, rate: u32) -> bool {
        self.owner
            .control(EDITOR_WAIT, move |p| p.activate(rate))
            .unwrap_or(false)
    }
    fn idle(&mut self) {
        if let Some(idle) = &self.pending_idle {
            match idle.try_recv() {
                Ok(update) => {
                    self.pending_idle = None;
                    if let Some(update) = update {
                        self.apply_idle(update);
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => self.pending_idle = None,
                Err(mpsc::TryRecvError::Empty) => (),
            }
        }
    }

    fn take_ui_job(&mut self) -> Option<os_host::UiJob> {
        self.idle();
        if self.pending_idle.is_some() {
            return None;
        }
        let revision = self.meta.revision;
        let this = self.this.clone();
        let owner = self.owner.clone();
        let (send, receive) = mpsc::channel();
        self.pending_idle = Some(receive);
        Some(Box::new(move || {
            // The plugin registry runs the job after releasing the instance lock.
            let expires = Instant::now() + CONTROL_WAIT;
            let _ = owner.0.try_send(Box::new(move |native| {
                let read = || {
                    if Instant::now() >= expires {
                        return None;
                    }
                    // Reserve the lock the audio engine already uses to defer a
                    // busy instrument and replay its missed notes.
                    let proxy = this.upgrade()?;
                    let _reservation = proxy.try_lock().ok()?;
                    let mut p = native.try_lock().ok()?;
                    let controller_update = p.take_ui_job();
                    p.idle_audio_state();
                    let update = Idle {
                        meta: (p.param_revision() != revision).then(|| Metadata::read(&*p)),
                        edits: p.take_param_events(),
                        automation: p.take_automation_requests(),
                        menu: p.take_menu(),
                        stopped: p.stopped(),
                    };
                    Some((update, controller_update))
                };
                if let Some((update, controller_update)) = read() {
                    let _ = send.send(Some(update));
                    if let Some(controller_update) = controller_update {
                        controller_update();
                    }
                } else {
                    let _ = send.send(None);
                }
            }));
        }))
    }
    fn editor_session(&mut self) -> Option<os_host::EditorSession> {
        if !self.has_editor() {
            return None;
        }
        let owner = self.owner.clone();
        Some(Box::new(move |action| run_editor(&owner, action)))
    }
    fn editor_open(&self) -> bool {
        self.owner
            .control(CONTROL_WAIT, |p| p.editor_open())
            .unwrap_or(false)
    }
    fn editor_size(&self) -> Option<(u32, u32)> {
        self.owner.control(CONTROL_WAIT, |p| p.editor_size())?
    }
    fn editor_resizable(&self) -> bool {
        self.owner
            .control(CONTROL_WAIT, |p| p.editor_resizable())
            .unwrap_or(false)
    }
    fn editor_layout_job(
        &mut self,
        wanted: Option<(u32, u32)>,
    ) -> Option<os_host::EditorLayoutJob> {
        if wanted.is_some() {
            self.next_resize = wanted;
        }
        let mut layout = None;
        if let Some(reply) = &self.pending_layout {
            match reply.try_recv() {
                Ok(value) => {
                    layout = value;
                    self.pending_layout = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.pending_layout = None,
                Err(mpsc::TryRecvError::Empty) => (),
            }
        }
        if self.pending_layout.is_none() {
            let resize = self.next_resize;
            self.pending_layout = self.owner.request(CONTROL_WAIT, move |native| {
                let job = native.try_lock().ok()?.editor_layout_job(resize)?;
                job()
            });
            if self.pending_layout.is_some() {
                self.next_resize = None;
            }
        }
        // Regular editor polls must leave the app loop free while the plug-in handles messages.
        Some(Box::new(move || layout))
    }
    fn open_editor(&mut self, parent: *mut c_void, scale: f32) -> Result<(u32, u32), String> {
        self.editor(EditorAction::Open { parent, scale })
    }
    fn close_editor(&mut self) {
        let _ = self.editor(EditorAction::Close);
    }
    fn save_state(&self) -> Option<Vec<u8>> {
        self.save_project_state(EDITOR_WAIT)
    }
    fn save_project_state(&self, wait: Duration) -> Option<Vec<u8>> {
        self.owner
            .control(wait, move |p| p.save_project_state(wait))?
    }
    fn load_state(&mut self, data: &[u8]) -> bool {
        let data = data.to_vec();
        let meta = self
            .owner
            .control(EDITOR_WAIT, move |p| {
                p.load_state(&data).then(|| Metadata::read(p))
            })
            .flatten();
        if let Some(meta) = meta {
            self.meta = meta;
            true
        } else {
            false
        }
    }
    fn latency(&self) -> u32 {
        self.audio(0, |p| p.latency())
    }
    fn programs(&self) -> Vec<(u32, u32, String)> {
        self.owner
            .control(CONTROL_WAIT, |p| p.programs())
            .unwrap_or_default()
    }
    fn select_program(&mut self, selector: u32, index: u32) -> bool {
        self.owner
            .control(EDITOR_WAIT, move |p| p.select_program(selector, index))
            .unwrap_or(false)
    }
    fn set_offline(&mut self, on: bool) {
        self.owner.control(EDITOR_WAIT, move |p| p.set_offline(on));
    }
    fn param_revision(&self) -> u64 {
        self.meta.revision
    }
    fn param_count(&self) -> usize {
        self.meta.params.len()
    }
    fn param_info(&self, index: usize) -> Option<ParamInfo> {
        Some(self.meta.params.get(index)?.as_ref()?.0.clone())
    }
    fn param_value(&self, id: u32) -> Option<f64> {
        self.meta
            .params
            .iter()
            .flatten()
            .find(|(p, _)| p.id == id)
            .map(|p| p.1)
    }
    fn param_values_job(&self) -> Option<os_host::ParamValuesJob> {
        self.param_values_job_range(0..self.param_count())
    }
    fn param_values_job_range(
        &self,
        range: std::ops::Range<usize>,
    ) -> Option<os_host::ParamValuesJob> {
        let owner = self.owner.clone();
        Some(Box::new(move || {
            owner
                .call(CONTROL_WAIT, move |native| {
                    let job = native
                        .try_lock()
                        .ok()
                        .and_then(|p| p.param_values_job_range(range));
                    job.map_or_else(Vec::new, |job| job())
                })
                .unwrap_or_default()
        }))
    }
    fn param_text(&self, id: u32, value: f64) -> Option<String> {
        self.owner
            .control(CONTROL_WAIT, move |p| p.param_text(id, value))?
    }
    fn param_text_job(&self, id: u32, value: f64) -> Option<os_host::ParamTextJob> {
        let owner = self.owner.clone();
        Some(Box::new(move || {
            owner.call(CONTROL_WAIT, move |native| {
                let job = native.try_lock().ok()?.param_text_job(id, value)?;
                job()
            })?
        }))
    }
    fn set_param(&mut self, id: u32, value: f64) -> bool {
        if !self
            .owner
            .control(CONTROL_WAIT, move |p| p.set_param(id, value))
            .unwrap_or(false)
        {
            return false;
        }
        if let Some((_, cached)) = self
            .meta
            .params
            .iter_mut()
            .flatten()
            .find(|(p, _)| p.id == id)
        {
            *cached = value;
        }
        true
    }
    fn take_param_events(&mut self) -> Vec<ParamEvent> {
        std::mem::take(&mut self.edits)
    }
    fn take_automation_requests(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.automation)
    }
    fn take_menu(&mut self) -> Option<os_host::Menu> {
        self.menu.take()
    }
    fn menu_done(&mut self, id: u64, pick: Option<usize>) {
        self.owner
            .control(CONTROL_WAIT, move |p| p.menu_done(id, pick));
    }
}
