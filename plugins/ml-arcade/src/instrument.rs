// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Instrument instance that delegates to the original SWTD Audio processor and editor.

use crate::{HostedSynth, Patch, Synth};
use os_engine::instrument::{MidiEvent, TransportInfo};
use os_host::{
    Descriptor, EditorAction, EditorJob, EditorLayoutJob, EditorSession, Format, HostedEffect,
    Instrument, Kind, Library, Menu, ParamEvent, ParamInfo, ParamTextJob, ParamValuesJob, Plugin,
    SharedPlugin, UiJob,
};
use std::ffi::c_void;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

pub const EMPTY_STATE: &[u8] = b"MLAR\x00";
const PARAMETERS_PER_SYNTH: usize = 768;

pub fn descriptor(path: std::path::PathBuf) -> Descriptor {
    Descriptor {
        format: Format::Native,
        id: crate::NAME.into(),
        name: crate::NAME.into(),
        vendor: "ML Studio".into(),
        version: "1".into(),
        features: vec!["Instrument".into(), "Synth".into()],
        kind: Kind::Instrument,
        path,
    }
}

pub struct Factory(pub Descriptor);

impl Library for Factory {
    fn path(&self) -> &Path {
        &self.0.path
    }

    fn plugins(&self) -> &[Descriptor] {
        std::slice::from_ref(&self.0)
    }

    fn create(self: Arc<Self>, id: &str) -> Result<SharedPlugin, String> {
        if id != self.0.id {
            return Err("Unknown ML Arcade instrument".into());
        }
        Ok(Instance::new(self.0.clone(), Vec::new()).share())
    }
}

/// A snapshot for the browser. The original controller stays with its VST3.
#[derive(Clone, Debug)]
pub struct Status {
    pub synth: Option<&'static Synth>,
    pub playing: bool,
    pub message: Option<String>,
}

pub struct Instance {
    desc: Descriptor,
    sources: Vec<Arc<dyn Library>>,
    active: Option<HostedSynth>,
    pending: Option<Patch>,
    message: Option<String>,
    offline: bool,
    midi_routed: bool,
    bend_range: u32,
}

impl Instance {
    pub fn new(desc: Descriptor, sources: Vec<Arc<dyn Library>>) -> Self {
        Self {
            desc,
            sources,
            active: None,
            pending: None,
            message: None,
            offline: false,
            midi_routed: false,
            bend_range: 2,
        }
    }

    pub fn share(self) -> SharedPlugin {
        Arc::new(Mutex::new(self))
    }

    pub fn select(&mut self, synth: &'static Synth, rate: u32) -> Result<(), String> {
        let saved = self
            .pending
            .as_ref()
            .filter(|patch| patch.synth_id == synth.id);
        let prepared = self.prepare(synth, saved, rate)?;
        self.install(prepared);
        Ok(())
    }

    fn prepare(
        &self,
        synth: &'static Synth,
        patch: Option<&Patch>,
        rate: u32,
    ) -> Result<HostedSynth, String> {
        let library = self.sources.iter().find(|source| {
            source
                .plugins()
                .iter()
                .any(|d| synth.matches(d) && patch.is_none_or(|p| p.child_uid == d.uid()))
        });
        let Some(library) = library else {
            return Err(format!(
                "{} is unavailable. Install {} and rescan plug-ins.",
                synth.ml_name, synth.upstream_name
            ));
        };
        HostedSynth::prepare(synth, library.clone(), rate, patch)
    }

    fn install(&mut self, synth: HostedSynth) {
        if let Ok(mut child) = synth.plugin.lock() {
            child.set_offline(self.offline);
            child.set_midi_output(self.midi_routed);
            child.set_bend_range(self.bend_range);
        }
        self.active = Some(synth);
        self.pending = None;
        self.message = None;
    }

    fn child(&self) -> Option<MutexGuard<'_, dyn Plugin + 'static>> {
        self.active.as_ref()?.plugin.lock().ok()
    }

    fn parameter_base(&self) -> Option<usize> {
        Some(usize::from(self.active.as_ref()?.synth.parameter_bank) * PARAMETERS_PER_SYNTH)
    }

    fn child_parameter(&self, index: usize) -> Option<usize> {
        index
            .checked_sub(self.parameter_base()?)
            .filter(|&i| i < PARAMETERS_PER_SYNTH)
    }

    fn saved_state(&self, wait: Option<Duration>) -> Option<Vec<u8>> {
        if let Some(active) = &self.active {
            let child = self.child()?;
            let state = match wait {
                Some(wait) => child.save_project_state(wait),
                None => child.save_state(),
            }?;
            return active.wrap_state(state).write().ok();
        }
        match &self.pending {
            Some(patch) => patch.write().ok(),
            None => Some(EMPTY_STATE.to_vec()),
        }
    }
}

impl Instrument for Instance {
    fn note_on(&mut self, offset: u32, key: u8, velocity: f32) {
        if let Some(mut child) = self.child() {
            child.note_on(offset, key, velocity);
        }
    }

    fn note_off(&mut self, offset: u32, key: u8) {
        if let Some(mut child) = self.child() {
            child.note_off(offset, key);
        }
    }

    fn choke(&mut self, offset: u32, key: u8) {
        if let Some(mut child) = self.child() {
            child.choke(offset, key);
        }
    }

    fn midi(&mut self, offset: u32, bytes: [u8; 3]) {
        if let Some(mut child) = self.child() {
            child.midi(offset, bytes);
        }
    }

    fn route_midi(&mut self, event: MidiEvent) {
        if let Some(mut child) = self.child() {
            child.route_midi(event);
        }
    }

    fn set_midi_output(&mut self, enabled: bool) {
        self.midi_routed = enabled;
        if let Some(mut child) = self.child() {
            child.set_midi_output(enabled);
        }
    }

    fn take_midi_output(&mut self, visit: &mut dyn FnMut(MidiEvent)) {
        if let Some(mut child) = self.child() {
            child.take_midi_output(visit);
        }
    }

    fn draw_pitch(&mut self, offset: u32, key: u8, base: f32, semitones: f32, range: u8) {
        if let Some(mut child) = self.child() {
            child.draw_pitch(offset, key, base, semitones, range);
        }
    }

    fn set_bend_range(&mut self, semitones: u32) {
        self.bend_range = semitones;
        if let Some(mut child) = self.child() {
            child.set_bend_range(semitones);
        }
    }

    fn key_based_note_releases(&self) -> bool {
        self.child()
            .is_some_and(|child| child.key_based_note_releases())
    }

    fn transport(&mut self, info: &TransportInfo) {
        if let Some(mut child) = self.child() {
            child.transport(info);
        }
    }

    fn process(&mut self, rate: u32, left: &mut [f32], right: &mut [f32]) {
        if let Some(mut child) = self.child() {
            child.process(rate, left, right);
        } else {
            left.fill(0.);
            right.fill(0.);
        }
    }

    fn param(&mut self, offset: u32, index: u32, value: f64) {
        if let Some(i) = self.child_parameter(index as usize)
            && let Some(mut child) = self.child()
        {
            child.param(offset, i as u32, value);
        }
    }

    fn reset(&mut self) {
        if let Some(mut child) = self.child() {
            child.reset();
        }
    }

    fn active(&self) -> bool {
        self.child().is_some_and(|child| child.active())
    }

    fn voices(&self) -> usize {
        self.child().map_or(0, |child| child.voices())
    }

    fn reported_delay(&self) -> u32 {
        self.child().map_or(0, |child| child.reported_delay())
    }
}

impl HostedEffect for Instance {
    fn process_fx(&mut self, _: u32, _: &mut [f32], _: &mut [f32]) {}
}

impl Plugin for Instance {
    fn desc(&self) -> &Descriptor {
        &self.desc
    }

    fn host_extension(&self) -> Option<Arc<dyn std::any::Any + Send + Sync>> {
        Some(Arc::new(Status {
            synth: self
                .active
                .as_ref()
                .map(|active| active.synth)
                .or_else(|| crate::find(&self.pending.as_ref()?.synth_id)),
            playing: self.active.is_some(),
            message: self.message.clone(),
        }))
    }

    fn activate(&mut self, rate: u32) -> bool {
        if let Some(mut child) = self.child() {
            return child.activate(rate);
        }
        if let Some(patch) = &self.pending
            && let Some(synth) = crate::find(&patch.synth_id)
        {
            match self.prepare(synth, Some(patch), rate) {
                Ok(prepared) => self.install(prepared),
                Err(message) => self.message = Some(message),
            }
        }
        true
    }

    fn idle(&mut self) {
        if let Some(mut child) = self.child() {
            child.idle();
        }
    }

    fn idle_audio_state(&mut self) {
        if let Some(mut child) = self.child() {
            child.idle_audio_state();
        }
    }

    fn take_ui_job(&mut self) -> Option<UiJob> {
        self.child()?.take_ui_job()
    }

    fn has_editor(&self) -> bool {
        self.child().is_some_and(|p| p.has_editor())
    }

    fn editor_open(&self) -> bool {
        self.child().is_some_and(|p| p.editor_open())
    }

    fn editor_size(&self) -> Option<(u32, u32)> {
        self.child()?.editor_size()
    }

    fn editor_resizable(&self) -> bool {
        self.child().is_some_and(|p| p.editor_resizable())
    }

    fn editor_session(&mut self) -> Option<EditorSession> {
        self.child()?.editor_session()
    }

    fn editor_job(&mut self, action: EditorAction) -> Option<EditorJob> {
        self.child()?.editor_job(action)
    }

    fn editor_layout_job(&mut self, size: Option<(u32, u32)>) -> Option<EditorLayoutJob> {
        self.child()?.editor_layout_job(size)
    }

    fn open_editor(&mut self, parent: *mut c_void, scale: f32) -> Result<(u32, u32), String> {
        self.child()
            .ok_or("Select a synth in ML Arcade first")?
            .open_editor(parent, scale)
    }

    fn resize_editor(&mut self, width: u32, height: u32) -> Option<(u32, u32)> {
        self.child()?.resize_editor(width, height)
    }

    fn close_editor(&mut self) {
        if let Some(mut child) = self.child() {
            child.close_editor();
        }
    }

    fn save_state(&self) -> Option<Vec<u8>> {
        self.saved_state(None)
    }

    fn save_project_state(&self, wait: Duration) -> Option<Vec<u8>> {
        self.saved_state(Some(wait))
    }

    fn load_state(&mut self, bytes: &[u8]) -> bool {
        if bytes.is_empty() || bytes == EMPTY_STATE {
            // Preset installation prepares a fresh instance. Retain the playing child
            // if a caller sends the empty payload directly to an open instrument.
            if self.active.is_some() {
                return false;
            }
            self.pending = None;
            self.message = None;
            return true;
        }
        let Ok(patch) = Patch::read(bytes) else {
            return false;
        };
        if let Some(active) = &self.active {
            // In-place state updates and plugin undo must retain the original controller.
            if active.synth.id != patch.synth_id || !active.matches_patch(&patch) {
                return false;
            }
            return self
                .child()
                .is_some_and(|mut child| child.load_state(&patch.state));
        }
        self.pending = Some(patch);
        self.message = None;
        true
    }

    fn latency(&self) -> u32 {
        self.child().map_or(0, |p| p.latency())
    }

    fn set_offline(&mut self, offline: bool) {
        self.offline = offline;
        if let Some(mut child) = self.child() {
            child.set_offline(offline);
        }
    }

    fn param_revision(&self) -> u64 {
        self.child().map_or(0, |p| p.param_revision())
    }

    fn param_count(&self) -> usize {
        match (self.parameter_base(), self.child()) {
            (Some(base), Some(child)) => base + child.param_count().min(PARAMETERS_PER_SYNTH),
            _ => 0,
        }
    }

    fn param_info(&self, index: usize) -> Option<ParamInfo> {
        let index = self.child_parameter(index)?;
        self.child()?.param_info(index)
    }

    fn param_value(&self, id: u32) -> Option<f64> {
        self.child()?.param_value(id)
    }

    fn param_text(&self, id: u32, value: f64) -> Option<String> {
        self.child()?.param_text(id, value)
    }

    fn param_text_job(&self, id: u32, value: f64) -> Option<ParamTextJob> {
        self.child()?.param_text_job(id, value)
    }

    fn param_values_job(&self) -> Option<ParamValuesJob> {
        self.child()?.param_values_job()
    }

    fn param_values_job_range(&self, range: std::ops::Range<usize>) -> Option<ParamValuesJob> {
        let base = self.parameter_base()?;
        let mut child_range = range.start.saturating_sub(base)..range.end.saturating_sub(base);
        let child = self.child()?;
        let count = child.param_count().min(PARAMETERS_PER_SYNTH);
        child_range.start = child_range.start.min(count);
        child_range.end = child_range.end.min(count);
        if child_range.is_empty() {
            return Some(Box::new(Vec::new));
        }
        child.param_values_job_range(child_range)
    }

    fn set_param(&mut self, id: u32, value: f64) -> bool {
        self.child().is_some_and(|mut p| p.set_param(id, value))
    }

    fn take_param_events(&mut self) -> Vec<ParamEvent> {
        self.child()
            .map_or_else(Vec::new, |mut p| p.take_param_events())
    }

    fn take_automation_requests(&mut self) -> Vec<u32> {
        self.child()
            .map_or_else(Vec::new, |mut p| p.take_automation_requests())
    }

    fn programs(&self) -> Vec<(u32, u32, String)> {
        self.child().map_or_else(Vec::new, |p| p.programs())
    }

    fn select_program(&mut self, selector: u32, index: u32) -> bool {
        self.child()
            .is_some_and(|mut p| p.select_program(selector, index))
    }

    fn mpe_support(&self) -> u8 {
        self.child().map_or(0, |p| p.mpe_support())
    }

    fn take_menu(&mut self) -> Option<Menu> {
        self.child()?.take_menu()
    }

    fn menu_done(&mut self, id: u64, pick: Option<usize>) {
        if let Some(mut p) = self.child() {
            p.menu_done(id, pick);
        }
    }

    fn stopped(&self) -> Option<u32> {
        self.child()?.stopped()
    }
}
