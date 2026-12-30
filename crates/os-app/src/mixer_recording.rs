// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Select an input, press Play, and keep the take on its named and colored mixer track.
use crate::app::{App, State};
use crate::capture::Input;
use crate::playlist::{self as pl, Cmd, Mark, PItem, Popup};
use crate::record::Opt;
use os_model::Rgb;
use std::collections::HashMap;

pub(crate) const INPUT_DELAY_VISIBILITY: &str = "visible_mixer-input-delay";

#[derive(Default)]
pub struct Setup {
    pub inputs: HashMap<u16,Input>,
    pub armed: std::collections::BTreeSet<u16>,
    pub live: Vec<Destination>,
    pub(crate) waves: Vec<crate::recording_wave::TakeWave>,
}
#[derive(Clone)]
pub struct Destination {
    /// Keep the chosen lane even if the attached view closes before the file is ready.
    pub attached: bool,
    pub mixer: u16,
    pub row: u16,
    pub start: u32,
    pub length: u32,
    pub name: String,
    pub color: Option<Rgb>,
}
pub fn flag(o: Opt, on: bool) { if o.on()!=on { o.toggle(); } }
pub fn audio_filter() {
    flag(Opt::Audio,true); flag(Opt::Wait,false);
    // Input selection must not erase a deliberately selected combined take.
    if !crate::settings_file::flag("rec_filter_explicit",false) {
        flag(Opt::Notes,false); flag(Opt::Automation,false);
    }
}
pub fn auto_filter() {
    flag(Opt::Audio,false);
    if !crate::settings_file::flag("rec_filter_explicit",false) {
        flag(Opt::Notes,true); flag(Opt::Automation,false);
    } else if !Opt::Notes.on() && !Opt::Automation.on() {
        flag(Opt::Notes,true);
    }
}
pub fn input_menu(s: &State,t: u16,x: f32,y: f32)->Popup {
    use crate::mixer::MCmd;
    let now=s.mixer.recording.inputs.get(&t);
    let mut items=vec![PItem::new("None",Cmd::Mixer(MCmd::RecordInput(t,None))).mark(Mark::Radio(now.is_none()))];
    items.push(PItem::sub("Recording and monitoring", crate::recording_pickup::items(s, t)));
    if now.is_some() && crate::workspace_visibility::shown(INPUT_DELAY_VISIBILITY) {
        let label = format!("Input delay compensation…    {}", input_delay_text(s, t));
        let item = PItem::new(label, Cmd::Mixer(MCmd::EditInputDelay(t)));
        items.push(if s.rec.audio || !s.mixer.recording.live.is_empty() || crate::mixer::locked(s, t) {
            item.off()
        } else {
            item
        });
    }
    let devices = crate::one_click::devices();
    for (device,asio,channels) in &devices {
        for stereo in [false,true] {
            let list:Vec<_>=Input::of(device,*asio,*channels).into_iter().filter(|i|i.stereo==stereo).collect();
            if list.is_empty(){continue;}
            items.push(PItem::head(format!("{device} - {}",if stereo{"stereo"}else{"mono"})));
            for input in list {
                let selected=now==Some(&input);
                items.push(PItem::new(input.label(),Cmd::Mixer(MCmd::RecordInput(t,Some(input)))).mark(Mark::Radio(selected)));
            }
        }
    }
    items.push(PItem::head(format!("{} armed - 32-bit float WAV",s.mixer.recording.armed.len())));
    if devices.iter().all(|(_, _, channels)| *channels == 0) {
        items.push(PItem::new("No audio inputs found: check Settings > Audio",Cmd::Nothing).off());
    }
    Popup{x,y,items,sub:None,scroll:[0;2], cascade: Vec::new()}
}

pub(crate) fn input_delay(s: &State, track: u16, input: &Input) -> i32 {
    if input.device.is_empty() { return 0; }
    crate::mixer::track(s, track).and_then(|m| m.input_delays.get(&input.key()).copied())
        .unwrap_or(0).clamp(-os_model::MAX_INPUT_DELAY_US, os_model::MAX_INPUT_DELAY_US)
}

pub(crate) fn input_delay_text(s: &State, track: u16) -> String {
    let delay = s.mixer.recording.inputs.get(&track).map_or(0, |input| input_delay(s, track, input));
    format!("{:+.3} ms", f64::from(delay) / 1000.0)
}

pub(crate) fn commit_input_delay(s: &mut State, track: u16, text: &str) {
    if s.rec.audio || !s.mixer.recording.live.is_empty() || crate::mixer::locked(s, track) { return; }
    let Some(input) = s.mixer.recording.inputs.get(&track) else { return };
    let Some(mixer) = crate::mixer::track(s, track) else { return };
    let text = text.trim();
    let number = text.strip_suffix("ms").unwrap_or(text).trim();
    let limit = f64::from(os_model::MAX_INPUT_DELAY_US) / 1000.0;
    let Ok(ms) = number.parse::<f64>() else {
        s.message = Some(format!("Enter a delay from −{limit} to +{limit} ms"));
        return;
    };
    if !(-limit..=limit).contains(&ms) {
        s.message = Some(format!("Enter a delay from −{limit} to +{limit} ms"));
        return;
    }
    let key = input.key();
    let before = mixer.input_delays.get(&key).copied();
    let delay = (ms * 1000.0).round() as i32;
    let after = (delay != 0).then_some(delay);
    if before == after { return; }
    crate::history::record(s, "Input delay compensation", crate::history::Snap::InputDelay(track, key.clone(), before));
    write_input_delay(s, track, key, after);
}

pub(crate) fn write_input_delay(s: &mut State, track: u16, key: String, delay: Option<i32>) {
    let Some(mixer) = crate::mixer::track_mut(s, track) else { return };
    if let Some(delay) = delay {
        mixer.input_delays.insert(key, delay);
    } else {
        mixer.input_delays.remove(&key);
    }
}
/// Validate before creating a Playlist-owned mixer insert.
pub(crate) fn check_input(s: &crate::app::State, track: Option<u16>, input: &Input) -> Result<(), &'static str> {
    let recording = &s.mixer.recording;
    if recording.armed.len() >= 64 && !track.is_some_and(|t| recording.armed.contains(&t)) {
        return Err("Up to 64 inputs can be armed together");
    }
    if recording.armed.iter().filter(|&&n| Some(n) != track).any(|n| {
        recording.inputs.get(n).is_some_and(|i| i.device != input.device || i.asio != input.asio)
    }) {
        return Err("Simultaneous recording uses inputs from the same audio interface. Disarm the other device first");
    }
    Ok(())
}

impl App {
    pub(crate) fn set_mixer_input(&mut self,t:u16,input:Option<Input>)->Option<String> {
        if crate::mixer::locked(&self.state, t)
            || crate::mixer::group_locked(&self.state, t) && self.state.mixer.recording.inputs.get(&t) != input.as_ref()
        {
            return Some(crate::mixer::LOCK_MESSAGE.into());
        }
        if self.audio_rec.is_some(){return Some("Stop the current take before changing its input".into());}
        crate::mixer::track(&self.state,t)?;
        self.input_monitor.retry();
        self.state.selected_mixer=t;
        match input {
            Some(i)=> {
                if let Err(message) = check_input(&self.state, Some(t), &i) {
                    return Some(message.into());
                }
                let label=format!("{} - {}",i.device,i.label());
                crate::capture::set_last_input(&i);
                self.state.mixer.recording.inputs.insert(t,i);
                self.set_armed(t,true);
                audio_filter(); self.state.rec.armed=true; self.state.song_mode=true;
                self.invalidate();
                if let Err(e) = self.sync_input_monitor() { return Some(e); }
                let monitoring = crate::recording_pickup::settings(&self.state, t).monitor
                    .audible(self.state.mixer.recording.armed.contains(&t));
                Some(format!("{} ready: {label}. {}. Press Play to record audio",
                    crate::mixer::name(&self.state, t),
                    if monitoring { "Monitoring on" } else { "Monitoring off" }))
            }
            None=> {
                self.state.mixer.recording.inputs.remove(&t);
                self.set_armed(t,false); if self.state.mixer.recording.armed.is_empty() && Opt::Smart.on(){auto_filter();}
                self.invalidate(); self.sync_input_monitor().err()
            }
        }
    }
    /// Record records track `t`, or no more; "Render armed tracks" writes the same ones.
    fn set_armed(&mut self, t: u16, on: bool) {
        let armed = &mut self.state.mixer.recording.armed;
        if on { armed.insert(t); } else { armed.remove(&t); }
        self.arm_tracks(&[t], on);
    }
    /// Arms or disarms `tracks` to record; one without an input asks for it.
    pub(crate) fn arm_to_record(&mut self, tracks: &[u16], on: bool) -> Option<String> {
        tracks.iter().filter(|t| crate::mixer::track(&self.state, **t).is_some()).copied().collect::<Vec<_>>().into_iter()
            .fold(None, |said, t| if self.state.mixer.recording.armed.contains(&t) == on { said } else { self.arm_mixer_disk(t).or(said) })
    }
    pub(crate) fn arm_mixer_disk(&mut self,t:u16)->Option<String> {
        if crate::mixer::locked(&self.state, t) { return Some(crate::mixer::LOCK_MESSAGE.into()); }
        if self.audio_rec.is_some(){return Some("Stop the current take before changing its recording arm".into());}
        if self.state.mixer.recording.armed.contains(&t) {
            self.set_armed(t,false);
            if self.state.mixer.recording.armed.is_empty() && Opt::Smart.on(){auto_filter();}
            self.invalidate(); return self.sync_input_monitor().err();
        }
        if crate::recording_pickup::settings(&self.state,t).point!=os_model::RecordingPoint::External {
            self.set_armed(t,true);audio_filter();self.state.rec.armed=true;self.state.song_mode=true;
            self.invalidate();return self.sync_input_monitor().err();
        }
        match self.state.mixer.recording.inputs.get(&t).cloned() {
            Some(i)=>self.set_mixer_input(t,Some(i)),
            None=>{let(x,y)=self.mouse; self.state.playlist.popup=Some(input_menu(&self.state,t,x,y+10.));self.invalidate();None}
        }
    }
    /// Called before starting the transport, never by selecting an input alone.
    pub(crate) fn prepare_mixer_take(&mut self)->Result<(),String> {
        if !self.state.rec.armed || !Opt::Audio.on(){return Ok(());}
        self.sync_input_monitor()?;
        if self.audio_rec.is_some(){return if self.one_click_starting(){Ok(())}else{Err("The previous audio take is still being saved".into())};}
        let Some(t)=self.state.mixer.recording.armed.first().copied() else{return Ok(())};
        let input=self.state.mixer.recording.inputs.get(&t).cloned().unwrap_or_else(crate::recording_pickup::internal_input);
        let stream=if input.device.is_empty() {None}else if input.asio {
            if let Some(device)=self.transport.opened() {
                if device.host!=crate::device::ASIO || device.name!=input.device || input.first+u16::from(input.stereo)>=device.inputs {
                    return Err("The selected ASIO input is unavailable. Check Settings > Audio and select an input again".into());
                }
            }
            None
        }else if self.input_monitor.rate.is_some() {
            None
        }else{
            let stream=crate::capture::open_input(&input.device)?;
            if input.first+u16::from(input.stereo)>=stream.channels{return Err("The selected input channel is unavailable".into());}
            Some(stream)
        };
        self.state.song_mode=true;
        let start=self.selection_loop().filter(|&(a,b)|self.state.playlist.pos<a||self.state.playlist.pos>=b).map_or(self.state.playlist.pos,|r|r.0);
        let rows=pl::Rows::new(&self.state);
        crate::attached_mixer::clear(&self.state);
        let armed: Vec<u16> = self.state.mixer.recording.armed.iter().copied().collect();
        if armed.len() > 64 { return Err("Up to 64 mixer inputs can be recorded together".into()); }
        let mut free=Vec::new();
        let replace = crate::record::AudioMode::current() == crate::record::AudioMode::ReplaceRecording;
        for &n in &armed {
            if replace {
                free.push(crate::replace_recording::target(&self.state, n, start, &free)?);
                continue;
            }
            let bound=crate::attached_mixer::lane(&self.state,n).filter(|r|!free.contains(r)&&pl::track_info(&self.state,*r).is_none_or(|t|!t.locked&&t.frozen.is_none()));
            let row=bound.or_else(||(0..pl::TRACKS).find(|r|!free.contains(r)&&!self.state.project.instrument_lanes.iter().any(|v|self.state.project.arrangement().is_some_and(|a|v.1==a.number)&&v.2==*r)&&(rows.height(*r)>0. || *r>=rows.count)&&pl::track_info(&self.state,*r).is_none_or(|t|!t.locked&&!t.grouped&&t.frozen.is_none())&&!pl::clips(&self.state).iter().any(|c|c.track==*r)));
            if let Some(row)=row{free.push(row);}
        }
        if free.len()!=armed.len() { return Err("Not enough empty Playlist tracks for the armed inputs".into()); }
        let mut tracks = Vec::new();
        for (t,row) in armed.into_iter().zip(free) {
            let selected=self.state.mixer.recording.inputs.get(&t).cloned().unwrap_or_else(crate::recording_pickup::internal_input);
            if selected.device.is_empty() && crate::recording_pickup::settings(&self.state,t).point==os_model::RecordingPoint::External {return Err("External input only requires an audio input".into());}
            if !selected.device.is_empty() && !input.device.is_empty() && (selected.device!=input.device || selected.asio!=input.asio) { return Err("Armed inputs must use the same audio interface".into()); }
            let channels = if selected.asio { self.transport.opened().map(|d| d.inputs) } else { stream.as_ref().map(|s|s.channels).or_else(||self.input_monitor.channels()) };
            if !selected.device.is_empty() && channels.is_some_and(|n| selected.first+u16::from(selected.stereo)>=n) { return Err(format!("{}: input unavailable",crate::mixer::name(&self.state,t))); }
            let color=crate::mixer::track(&self.state,t).and_then(|m|m.color);
            tracks.push((selected,Destination { attached:crate::attached_mixer::active(&self.state),mixer:t,row,start,length:1,name:crate::mixer::name(&self.state,t),color }));
        }
        let last_row = tracks.iter().map(|(_, destination)| destination.row).max();
        self.begin_mixer_group(tracks,stream)?;
        if let Some(row) = last_row { pl::reveal_track(&mut self.state, row); }
        self.invalidate();Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stack_recordings_play_together_and_comp_mode_can_be_restored() {
        use crate::playlist::{Cmd, Mark};
        use crate::record::{AudioMode, RecCmd};
        use crate::views::menus::{self, OPTIONS_MENU};

        let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        let mut app = App::new(None);
        *app.state.project = crate::app::test_project();
        app.state.project.tempo = Some(120.);
        app.state.tempo = 120.;
        let arrangement = pl::arr_mut(&mut app.state);
        arrangement.clips = vec![os_model::Clip::new(768, 192, 1, os_model::ClipSource::Pattern(1))];
        arrangement.tracks[1].name = Some("Keep this row".into());
        arrangement.tracks[1].enabled = false;
        let set_mode = |app: &mut App, mode| {
            let popup = menus::organized_items(&app.state, OPTIONS_MENU);
            let group = popup.iter().find(|item| item.label == "Recording / transport").unwrap();
            let setting = group.children.iter().find(|item| AudioMode::from_label(&item.label) == Some(mode)).unwrap();
            pl::run(app, setting.cmd.clone());
            assert_eq!(AudioMode::current(), mode);
        };
        assert_eq!(AudioMode::current(), AudioMode::CompTakes);
        set_mode(&mut app, AudioMode::StackRecordings);
        assert_eq!(AudioMode::current(), AudioMode::StackRecordings);
        assert!(menus::bar_model(&app.state)[OPTIONS_MENU].rows.iter().any(|row| {
            row.label == AudioMode::STACK_LABEL && row.mark == menus::Mark::Radio(true) && row.pick.is_some()
        }));
        app.record_menu(10., 10.);
        let menu = &app.state.playlist.popup.as_ref().unwrap().items;
        let audio = menu.iter().find(|item| item.label == "Audio recording").unwrap();
        let modes = &audio.children.iter().find(|item| item.label == "Recording mode").unwrap().children;
        assert_eq!(modes[1].mark, Mark::Radio(true));
        app.state.playlist.popup = None;
        crate::settings_file::set_flag(crate::record::AUDIO_MODE_VISIBILITY, false);
        assert!(!menus::organized_items(&app.state, OPTIONS_MENU).iter().flat_map(|item| &item.children)
            .any(|item| AudioMode::from_label(&item.label).is_some()));
        app.record_menu(10., 10.);
        let audio = app.state.playlist.popup.as_ref().unwrap().items.iter()
            .find(|item| item.label == "Audio recording").unwrap();
        assert!(!audio.children.iter().any(|item| item.label == "Recording mode"));
        assert_eq!(AudioMode::current(), AudioMode::StackRecordings);
        crate::settings_file::set_flag(crate::record::AUDIO_MODE_VISIBILITY, true);
        app.state.playlist.popup = None;

        flag(Opt::Loop, false);
        app.set_mixer_input(1, Some(Input { device: "Test ASIO".into(), asio: true, first: 0, stereo: false }));
        let record = |app: &mut App, level| {
            app.state.playlist.pos = 0;
            app.prepare_mixer_take().unwrap();
            app.transport.pretend_at(0., true);
            app.transport.pretend_seconds(0.);
            app.one_click_tick();
            for _ in 0..10 {
                crate::capture::push_inputs(true, 600, |_, _| level);
            }
            app.transport.stop();
            for _ in 0..500 {
                app.one_click_tick();
                if app.audio_rec.is_none() { break; }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            assert!(app.audio_rec.is_none(), "{:?}", app.state.message);
        };
        let render = |project: &os_model::Project| {
            let mut library = os_engine::sample::SampleLibrary::default();
            os_engine::Engine::new(project, &mut library, 48000, os_engine::PlayMode::Song).render_all(256)
        };
        record(&mut app, 0.125);
        let single = render(&app.state.project);
        record(&mut app, 0.25);
        let before_last = pl::clips(&app.state).to_vec();
        record(&mut app, 0.375);
        let all = render(&app.state.project);
        let sample = 1000 * 2;
        assert!(single[sample].abs() > 0.01);
        assert!((all[sample] / single[sample] - 6.).abs() < 0.01);

        let verify = |state: &crate::app::State| {
            for row in 0..3 {
                let clip = pl::clips(state).iter().find(|clip| clip.track == row).unwrap();
                assert_eq!(clip.position, 0);
                assert!(!clip.muted && pl::track_on(state, row));
                assert!(crate::comping::parent(state, row).is_none());
                let os_model::ClipSource::Channel(channel) = clip.source else { panic!("expected recorded audio") };
                assert_eq!(state.project.channel(channel).unwrap().mixer_track, 1);
            }
            assert!(crate::comping::for_mixer(state, 1).is_none());
            let kept = pl::track_info(state, 3).unwrap();
            assert_eq!(kept.name.as_deref(), Some("Keep this row"));
            assert!(!kept.enabled);
            assert!(pl::clips(state).iter().any(|clip| clip.track == 3 && clip.position == 768));
        };
        verify(&app.state);
        crate::history::undo(&mut app.state).unwrap();
        assert_eq!(pl::clips(&app.state), before_last);
        crate::history::redo(&mut app.state).unwrap();
        verify(&app.state);
        let path = std::env::temp_dir().join("stack-recordings.lmn");
        app.save_to(path.clone());
        let mut reopened = App::new(Some(path));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while reopened.loading() && std::time::Instant::now() < deadline {
            reopened.plugin_tick();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(!reopened.loading());
        verify(&reopened.state);
        assert_eq!(render(&reopened.state.project), all);
        drop(reopened);

        pl::run(&mut app, Cmd::Rec(RecCmd::AudioMode(AudioMode::CompTakes)));
        record(&mut app, 0.5);
        let leader = crate::comping::for_mixer(&app.state, 1).unwrap();
        let take = pl::clips(&app.state).iter().find(|clip| crate::comping::parent(&app.state, clip.track) == Some(leader)).unwrap();
        assert!(take.muted && !pl::track_on(&app.state, take.track));
        assert_eq!(render(&app.state.project), all);
    }

    /// A track armed from its menu is recorded once, and what is said at the end is what happened. "Render armed tracks"
    /// writes the tracks that Record records, however they were armed.
    #[test]
    fn an_armed_track_says_what_was_recorded() {
        let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::new(None);
        *app.state.project = crate::app::test_project();
        (app.state.project.tempo, app.state.tempo) = (Some(120.), 120.);
        app.state.project.data_folder = Some(os_model::DataFolder { choice: os_model::DataFolder::SPECIFIED, folder: dir.path().to_string_lossy().into_owned() });
        let marked = |app: &App| crate::disk_rec_menu::armed_tracks(&app.state);
        // Without an input there is nothing to record yet: it is asked for.
        assert_eq!(app.arm_to_record(&[1, 2], true), None);
        assert!(app.state.playlist.popup.take().is_some() && marked(&app).is_empty());
        for t in [1, 2] { app.state.mixer.recording.inputs.insert(t, Input { device: "Test ASIO".into(), asio: true, first: 0, stereo: false }); }
        app.arm_to_record(&[1, 2], true);
        assert_eq!(marked(&app), [1, 2], "{:?}", app.state.message);
        // Its record button takes one away again.
        app.arm_mixer_disk(2);
        assert_eq!((marked(&app), app.state.mixer.recording.armed.iter().copied().collect::<Vec<_>>()), (vec![1], vec![1]));
        app.prepare_mixer_take().unwrap();
        app.transport.pretend_at(0., true);
        app.transport.pretend_seconds(0.);
        app.record_tick();
        crate::capture::push_inputs(true, 6000, |_, _| 0.25);
        app.record_tick();
        app.transport.stop();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while app.audio_rec.is_some() {
            app.record_tick();
            assert!(std::time::Instant::now() < until, "{:?}", app.state.message);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        app.record_tick();
        assert!(app.track_rec.is_none());
        assert!(app.state.message.as_deref().is_some_and(|m| m.starts_with("Recorded ")), "{:?}", app.state.message);
        assert_eq!(pl::clips(&app.state).len(), 1);
        app.arm_to_record(&[1], false);
        assert!(marked(&app).is_empty());
    }

    #[test]
    fn hardware_input_delay_aligns_two_returns_after_project_reopen() {
        let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        use crate::{mixer::{self, MCmd}, prefs};
        let input = |first| Input { device: "Test ASIO".into(), asio: true, first, stereo: false };
        let mut app = App::new(None);
        *app.state.project = crate::app::test_project();
        pl::arr_mut(&mut app.state).clips.clear();
        app.state.project.tempo = Some(120.0);
        app.state.tempo = 120.0;
        app.state.project.playlist_loop = None;
        flag(Opt::Loop, false);
        prefs::set_number(&prefs::RECORD_OFFSET, prefs::RECORD_OFFSET.default);
        assert!(mixer::run(&mut app, MCmd::EditInputDelay(1)).unwrap().contains("Choose"));

        for (track, channel, value) in [(1, 0, "5 ms"), (2, 1, "+9.0")] {
            app.set_mixer_input(track, Some(input(channel)));
            let menu = input_menu(&app.state, track, 50.0, 100.0);
            assert!(menu.items.iter().any(|item| item.cmd == Cmd::Mixer(MCmd::EditInputDelay(track))));
            assert!(mixer::run(&mut app, MCmd::EditInputDelay(track)).is_none());
            let edit = app.state.playlist.edit.as_mut().unwrap();
            assert!(edit.sel);
            edit.text = value.into();
            pl::commit_edit(&mut app.state);
        }
        assert_eq!(input_delay(&app.state, 1, &input(0)), 5000);
        assert_eq!(input_delay(&app.state, 1, &input(1)), 0);
        let mut stereo = input(0);
        stereo.stereo = true;
        assert_eq!(input_delay(&app.state, 1, &stereo), 0);
        let mut other_device = input(0);
        other_device.device = "Other ASIO".into();
        assert_eq!(input_delay(&app.state, 1, &other_device), 0);
        commit_input_delay(&mut app.state, 1, "NaN");
        assert_eq!(input_delay(&app.state, 1, &input(0)), 5000);
        crate::history::undo(&mut app.state);
        assert_eq!(input_delay(&app.state, 2, &input(1)), 0);
        crate::history::redo(&mut app.state);
        assert_eq!(input_delay(&app.state, 2, &input(1)), 9000);
        crate::settings_file::set_flag(INPUT_DELAY_VISIBILITY, false);
        assert!(!input_menu(&app.state, 1, 0., 0.).items.iter().any(|item| item.cmd == Cmd::Mixer(MCmd::EditInputDelay(1))));
        assert_eq!(input_delay(&app.state, 1, &input(0)), 5000);
        crate::settings_file::set_flag(INPUT_DELAY_VISIBILITY, true);

        let folder = std::env::temp_dir().join(format!("ml-hardware-returns-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("Returns.lmn");
        app.save_to(path.clone());
        assert!(path.is_file(), "{:?}", app.state.message);
        drop(app);
        let mut app = App::new(Some(path));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while app.loading() && std::time::Instant::now() < deadline {
            app.plugin_tick();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(!app.loading(), "finish loading the project before arming inputs");
        assert_eq!(input_delay(&app.state, 1, &input(0)), 5000);
        assert_eq!(input_delay(&app.state, 2, &input(1)), 9000);
        let channel_count = app.state.project.channels.len();
        for (track, channel) in [(1, 0), (2, 1)] {
            app.set_mixer_input(track, Some(input(channel)));
        }
        app.prepare_mixer_take().unwrap();
        assert!(mixer::run(&mut app, MCmd::EditInputDelay(1)).unwrap().contains("Stop"));
        app.transport.pretend_at(0., true);
        app.transport.pretend_seconds(0.);
        app.one_click_tick();
        crate::capture::push_inputs(true, 1800, |channel, frame| match (channel, frame) {
            (0, 360) => 0.25,
            (1, 552) => 0.5,
            _ => 0.0,
        });
        app.transport.stop();
        for _ in 0..500 {
            app.one_click_tick();
            if app.audio_rec.is_none() { break; }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(app.audio_rec.is_none(), "{:?}", app.state.message);
        let project = &app.state.project;
        assert_eq!(pl::clips(&app.state).len(), 2, "{:?}", app.state.message);
        for (track, value) in [(1, 0.25), (2, 0.5)] {
            let take = project.channels.iter().skip(channel_count).find(|c| c.mixer_track == track).unwrap();
            let path = std::path::Path::new(take.sample_path.as_deref().unwrap());
            let sample = os_engine::sample::load_shared(path).unwrap();
            assert_eq!(sample.left.iter().position(|v| v.abs() > 0.001), Some(120));
            assert!((sample.left[120] - value).abs() < 0.001);
        }
        assert!(pl::clips(&app.state).iter().all(|clip| clip.position == 0));
    }

    #[test]
    fn loop_audio_records_three_lanes_without_trimming_away_previous_passes() {
        let _lock=crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e|e.into_inner());
        let mut app = record_three_loop_passes(crate::record::AudioMode::CompTakes, false);
        let p=crate::comping::for_mixer(&app.state,1).unwrap();
        let takes:Vec<_>=pl::clips(&app.state).iter().filter(|c|crate::comping::parent(&app.state,c.track)==Some(p)).collect();
        assert_eq!(takes.len(),2,"{:?}",app.state.message);
        let path=std::path::PathBuf::from(app.state.project.channels.last().unwrap().sample_path.as_ref().unwrap());
        let sample=os_engine::sample::load_shared(&path).unwrap();assert_eq!(sample.frames(),120000);
        assert_eq!(sample.left[0],0.25);assert_eq!(sample.left[50000],0.5);assert_eq!(sample.left[100000],0.75);
        let render=|project:&os_model::Project| {
            let mut library=os_engine::sample::SampleLibrary::default();
            os_engine::Engine::new(project,&mut library,48000,os_engine::PlayMode::Song).render_all(256)
        };
        let before=render(&app.state.project);
        let source=pl::clips(&app.state).iter().position(|c|crate::comping::parent(&app.state,c.track)==Some(p)&&c.window.is_some_and(|w|w.0==1000.)).unwrap();
        app.state.project.playlist_loop=Some((96,144));assert!(crate::comping::choose(&mut app.state,source,true).starts_with("Comp updated"));
        let after=render(&app.state.project);
        let at=25000*2;assert!(before[at].abs()>0.01);assert!((after[at]/before[at]-2.0).abs()<0.01,"chosen source must actually play: before={} after={}",before[at],after[at]);
        let mut without_takes=app.state.project.clone();without_takes.arrangements[0].clips.retain(|c|c.track==p);
        assert_eq!(after,render(&without_takes),"muted source lanes never double playback");
        if let Some(dir)=std::env::var_os("LEMON_COMP_PREVIEW") {
            let dir=std::path::PathBuf::from(dir);std::fs::create_dir_all(&dir).unwrap();
            app.state.z=vec![crate::app::Win::Playlist];app.state.playlist_bar_w=600.;
            let mut canvas=os_ui::Canvas::new(1440,900,1.0).unwrap();app.paint(&mut canvas,None);
            canvas.pixmap.save_png(dir.join("take-lanes.png")).unwrap();
        }
        let _=std::fs::remove_file(path);
    }

    fn record_three_loop_passes(mode: crate::record::AudioMode, attached: bool) -> App {
        let mut app=App::new(None);*app.state.project = crate::app::test_project();app.state.project.tempo=Some(120.);app.state.tempo=120.;
        if attached {
            crate::attached_mixer::toggle(&mut app);
            pl::arr_mut(&mut app.state).attached_order = vec![2, 0, 1];
        }
        app.rec_cmd(crate::record::RecCmd::AudioMode(mode));
        app.state.project.playlist_loop=Some((0,192));flag(Opt::Loop,true);
        app.set_mixer_input(1,Some(Input{device:"Test ASIO".into(),asio:true,first:0,stereo:false}));
        app.prepare_mixer_take().unwrap();app.transport.pretend_at(0.,true);app.transport.pretend_seconds(0.);app.one_click_tick();
        for _ in 0..80 {crate::capture::push_inputs(true,600,|_,_|0.25);}
        app.transport.pretend_at(192.,true);app.transport.pretend_seconds(1.);app.one_click_tick();
        app.transport.pretend_at(0.,true);app.transport.pretend_seconds(0.);app.one_click_tick();
        for _ in 0..80 {crate::capture::push_inputs(true,600,|_,_|0.5);}
        app.transport.pretend_at(192.,true);app.transport.pretend_seconds(1.);app.one_click_tick();
        let wave = &app.state.mixer.recording.waves[0];
        let until = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while wave.columns(48., 1., 1)[0] != Some((0., 0.5)) {
            assert!(std::time::Instant::now() < until, "live waveform must switch to the new pass");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        app.transport.pretend_at(0.,true);app.transport.pretend_seconds(0.);app.one_click_tick();
        for _ in 0..40 {crate::capture::push_inputs(true,600,|_,_|0.75);}
        app.transport.stop();
        for _ in 0..500 {app.one_click_tick();if app.audio_rec.is_none(){break;}std::thread::sleep(std::time::Duration::from_millis(5));}
        assert!(app.audio_rec.is_none(),"{:?}",app.state.message);
        flag(Opt::Loop,false);
        app.rec_cmd(crate::record::RecCmd::AudioMode(crate::record::AudioMode::CompTakes));
        app
    }

    fn punch(app: &mut App, start: u32, blocks: usize, level: f32, cancel: bool) {
        app.state.rec.armed = true;
        app.state.playlist.pos = start;
        app.prepare_mixer_take().unwrap();
        app.transport.pretend_at(f64::from(start), true);
        app.transport.pretend_seconds(f64::from(start) / 192.);
        app.one_click_tick();
        for _ in 0..blocks {
            crate::capture::push_inputs(true, 600, |_, _| level);
        }
        if cancel { app.cancel_audio_replacement(); }
        app.transport.stop();
        for _ in 0..500 {
            app.one_click_tick();
            if app.audio_rec.is_none() { break; }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(app.audio_rec.is_none(), "{:?}", app.state.message);
    }

    fn rendered(app: &App) -> Vec<f32> {
        let mut library = os_engine::sample::SampleLibrary::default();
        os_engine::Engine::new(&app.state.project, &mut library, 48000, os_engine::PlayMode::Song).render_all(256)
    }

    #[test]
    fn replace_recording_menu_punch_undo_reopen() {
        use crate::record::AudioMode;
        use crate::views::menus;
        let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        let mut app = App::new(None);
        *app.state.project = crate::app::test_project();
        app.state.tempo = 120.;
        app.state.project.tempo = Some(120.);
        flag(Opt::Loop, false);
        app.record_menu(10., 10.);
        let menu = app.state.playlist.popup.take().unwrap();
        let audio = menu.items.iter().find(|it| it.label == "Audio recording").unwrap();
        let modes = audio.children.iter().find(|it| it.label == "Recording mode").unwrap();
        assert_eq!(modes.children[2].label, "Replace recording");
        pl::run(&mut app, modes.children[2].cmd.clone());
        assert_eq!(AudioMode::current(), AudioMode::ReplaceRecording);
        assert!(menus::bar_model(&app.state)[menus::OPTIONS_MENU].rows.iter().any(|row| {
            row.label == AudioMode::REPLACE_LABEL && row.mark == menus::Mark::Radio(true)
        }));
        app.set_mixer_input(1, Some(Input { device: "Test ASIO".into(), asio: true, first: 0, stereo: false }));
        punch(&mut app, 0, 80, 0.125, false);
        let before = pl::clips(&app.state).to_vec();
        assert_eq!(before.len(), 1, "{:?}", app.state.message);
        let channels = app.state.project.channels.len();
        let original = rendered(&app);
        punch(&mut app, 48, 40, 0.375, true);
        assert_eq!(pl::clips(&app.state), before);
        assert_eq!(app.state.project.channels.len(), channels);
        punch(&mut app, 48, 40, 0.375, false);
        let after = pl::clips(&app.state).to_vec();
        assert_eq!(after.len(), 3, "{:?}", app.state.message);
        assert!(after.iter().all(|c| c.track == before[0].track));
        assert_eq!((after[0].position, after[0].length, after[0].window), (0, 48, Some((0., 250.))));
        assert_eq!((after[1].position, after[1].length, after[1].window), (144, 48, Some((750., 1000.))));
        assert_eq!((after[2].position, after[2].length), (48, 96));
        let result = rendered(&app);
        for (frame, ratio) in [(6000, 1.), (24000, 3.), (42000, 1.)] {
            assert!(original[2 * frame].abs() > 0.01);
            assert!((result[2 * frame] / original[2 * frame] - ratio).abs() < 0.01);
        }
        crate::history::undo(&mut app.state).unwrap();
        assert_eq!(pl::clips(&app.state), before);
        assert_eq!(app.state.project.channels.len(), channels);
        assert_eq!(rendered(&app), original);
        crate::history::redo(&mut app.state).unwrap();
        assert_eq!(pl::clips(&app.state), after);
        assert_eq!(rendered(&app), result);
        let path = std::env::temp_dir().join("replace-recording.lmn");
        app.save_to(path.clone());
        let mut reopened = App::new(Some(path));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while reopened.loading() && std::time::Instant::now() < deadline {
            reopened.plugin_tick();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(!reopened.loading());
        assert_eq!(rendered(&reopened), result);
        assert_eq!(AudioMode::current(), AudioMode::ReplaceRecording);
        app.rec_cmd(crate::record::RecCmd::AudioMode(AudioMode::CompTakes));
    }

    #[test]
    fn replace_recording_multiple_inputs_one_undo() {
        use crate::record::{AudioMode, RecCmd};
        let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        let mut app = App::new(None);
        *app.state.project = crate::app::test_project();
        app.state.tempo = 120.;
        app.state.project.tempo = Some(120.);
        flag(Opt::Loop, false);
        app.rec_cmd(RecCmd::AudioMode(AudioMode::ReplaceRecording));
        for first in 0..2 {
            app.set_mixer_input(first + 1, Some(Input { device: "Test ASIO".into(), asio: true, first, stereo: false }));
        }
        punch(&mut app, 0, 40, 0.125, false);
        let before = pl::clips(&app.state).to_vec();
        assert_eq!(before.len(), 2, "{:?}", app.state.message);
        assert_ne!(before[0].track, before[1].track);
        punch(&mut app, 0, 40, 0.375, false);
        let after = pl::clips(&app.state).to_vec();
        assert_eq!(after.len(), 2, "{:?}", app.state.message);
        for c in &after {
            assert!(before.iter().any(|old| old.track == c.track && old.source != c.source));
        }
        crate::history::undo(&mut app.state).unwrap();
        assert_eq!(pl::clips(&app.state), before);
        crate::history::redo(&mut app.state).unwrap();
        assert_eq!(pl::clips(&app.state), after);
        app.rec_cmd(RecCmd::AudioMode(AudioMode::CompTakes));
    }

    #[test]
    fn replace_recording_keeps_latest_partial_loop_on_one_lane() {
        let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        let app = record_three_loop_passes(crate::record::AudioMode::ReplaceRecording, true);
        let clips = pl::clips(&app.state);
        assert_eq!(clips.len(), 2, "{:?}", app.state.message);
        assert_eq!(clips[0].track, clips[1].track);
        assert_eq!(clips[0].source, clips[1].source);
        assert_eq!((clips[0].position, clips[0].length, clips[0].window), (0, 96, Some((2000., 2500.))));
        assert_eq!((clips[1].position, clips[1].length, clips[1].window), (96, 96, Some((1500., 2000.))));
        assert!(crate::comping::for_mixer(&app.state, 1).is_none());
        let out = rendered(&app);
        assert!((out[6000 * 2] / out[36000 * 2] - 1.5).abs() < 0.01);
    }

    #[test]
    fn stack_recordings_keep_full_and_partial_loop_passes_adjacent_in_attached_view() {
        let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e|e.into_inner());
        let app = record_three_loop_passes(crate::record::AudioMode::StackRecordings, true);
        let clips = pl::clips(&app.state);
        assert_eq!(clips.len(), 3);
        let projection = crate::attached_mixer::projection(&app.state);
        let rows: Vec<_> = clips.iter().map(|clip| clip.track).collect();
        assert!(projection.order.windows(3).any(|window| window == rows));
        for (i, clip) in clips.iter().enumerate() {
            assert_eq!(clip.position, 0);
            assert_eq!(clip.window, Some((1000. * i as f64, if i == 2 { 2500. } else { 1000. * (i + 1) as f64 })));
            assert!(!clip.muted && pl::track_on(&app.state, clip.track));
            assert_eq!(crate::attached_mixer::owner(&app.state, clip.track), Some(1));
            assert_eq!(clip.source, clips[0].source);
        }
        assert!(crate::comping::for_mixer(&app.state, 1).is_none());
    }

    #[test]
    fn simultaneous_inputs_stay_separate_aligned_and_restore_routes() {
        let _lock=crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e|e.into_inner());
        let mut app=App::new(None); app.state.session.project=crate::locked::Locked::new(crate::app::test_project());
        let before=app.state.project.channels.len();
        let mut paths=Vec::new();
        for (t,first,stereo) in [(1,0,false),(2,1,false),(3,0,true)] {
            let m=crate::mixer::track_mut(&mut app.state,t).unwrap();
            m.name=Some(format!("Input {t}"));m.color=Some(Rgb::new(t as u8*50,80,130));
            app.set_mixer_input(t,Some(Input{device:"Test ASIO".into(),asio:true,first,stereo}));
        }
        assert_eq!(app.state.mixer.recording.armed.len(),3);
        assert!(!crate::capture::capture().on(),"arming does not record");
        // A different device must not silently replace any of the armed inputs.
        let error=app.set_mixer_input(4,Some(Input{device:"Other".into(),asio:true,first:0,stereo:false})).unwrap();
        assert!(error.contains("same audio interface"));assert_eq!(app.state.mixer.recording.armed.len(),3);
        for take in 0..2 {
            app.state.rec.armed=true;
            app.prepare_mixer_take().unwrap();
            assert_eq!(app.state.mixer.recording.live.len(),3);
            let rows:std::collections::BTreeSet<_>=app.state.mixer.recording.live.iter().map(|d|d.row).collect();
            assert_eq!(rows.len(),3);
            app.transport.pretend_at(0.,true);app.one_click_tick();
            // Reject an unrelated system callback, then record two distinguishable input signals.
            crate::capture::push_inputs(false,64,|_,_|9.0);
            for block in 0..8 {
                crate::capture::push_inputs(true,600,|ch,f| if ch==0 {(block*600+f) as f32/10000.}else{-0.375});
            }
            let waves = &app.state.mixer.recording.waves;
            assert_eq!(waves.len(), 3);
            let until = std::time::Instant::now() + std::time::Duration::from_secs(2);
            loop {
                let read = |i: usize| waves[i].columns(8.0, 0.5, 1)[0];
                if let (Some(left), Some(right), Some(stereo)) = (read(0), read(1), read(2)) {
                    assert!(left.0 == 0.0 && left.1 > 0.0);
                    assert_eq!(right, (-0.375, 0.0));
                    assert_eq!(stereo, (-0.375, left.1));
                    break;
                }
                assert!(std::time::Instant::now() < until, "missing a recording input waveform");
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            if take==0 {app.transport.stop();} else {app.state.rec.armed=false;}
            for _ in 0..500 {app.one_click_tick();if app.audio_rec.is_none(){break;}std::thread::sleep(std::time::Duration::from_millis(5));}
            assert!(app.audio_rec.is_none(),"{:?}",app.state.message);
            assert!(app.state.mixer.recording.live.is_empty());
            assert!(!crate::capture::capture().on());
            for (offset,t) in (1..=3).enumerate() {
                let c=&app.state.project.channels[before+take*3+offset];
                assert_eq!(c.mixer_track,t);
                assert_eq!(c.color,crate::mixer::track(&app.state,t).unwrap().color);
                let path=std::path::PathBuf::from(c.sample_path.as_ref().unwrap());
                assert!(!paths.contains(&path),"each take has a unique path");
                let sample=os_engine::sample::load_shared(&path).unwrap();
                assert_eq!(sample.frames(),4800);
                for f in [0,599,600,4799] {
                    let left=if t==2 {-0.375}else{f as f32/10000.};
                    let right=if t==1 {left}else{-0.375};
                    assert!((sample.left[f]-left).abs()<1e-6);
                    assert!((sample.right[f]-right).abs()<1e-6);
                }
                paths.push(path);
            }
            let groups=app.state.project.arrangement().unwrap().tracks.iter().filter(|t|t.comp.is_some()).count();
            assert_eq!(groups,if take==0 {0}else{3});
            assert_eq!(pl::clips(&app.state).len(),(take+1)*3,"no duplicate first takes");
            app.transport.stop();
        }
        let bytes=os_flp::project::create(&app.state.project).unwrap().to_bytes().unwrap();
        let back=os_flp::project::load(&os_flp::FlpFile::parse(&bytes).unwrap()).unwrap();
        for (a,b) in app.state.project.channels.iter().skip(before).zip(back.channels.iter().skip(before)) {assert_eq!(a.mixer_track,b.mixer_track);assert_eq!(a.color,b.color);}
        for p in paths {let _=std::fs::remove_file(p);}
        app.arm_mixer_disk(2);assert!(!app.state.mixer.recording.armed.contains(&2));assert_eq!(app.state.mixer.recording.armed.len(),2);
    }

    #[test]
    fn combined_audio_and_notes_take_preserves_both_on_separate_rows() {
        use crate::{record::Extra, step_edit::Src};
        let _lock=crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e|e.into_inner());
        for assigned_lane in [false,true] {
            let mut app=App::new(None);app.state.session.project=crate::locked::Locked::new(crate::app::test_project());
            pl::arr_mut(&mut app.state).clips.clear();
            app.state.project.patterns[0].notes.clear();
            app.state.pattern=1;
            if assigned_lane {
                app.state.project.channels[0].kind=os_model::ChannelKind::Plugin;
                app.state.project.channels[0].plugin=Some("Sytrus".into());
                assert!(app.route_instrument_lane(0,10));
            }
            crate::settings_file::set_flag("rec_filter_explicit",false);
            flag(Opt::Notes,true);flag(Opt::Audio,false);flag(Opt::Automation,false);
            // Choose both through the actual record menu, then select the input.
            pl::run(&mut app,pl::Cmd::Record(Opt::Audio));
            assert!(Opt::Notes.on()&&Opt::Audio.on());
            app.set_mixer_input(1,Some(Input{device:"Test ASIO".into(),asio:true,first:0,stereo:false}));
            app.toggle_record();app.toggle_record();
            assert!(app.state.rec.armed&&Opt::Notes.on()&&Opt::Audio.on());
            app.prepare_mixer_take().unwrap();
            let audio_row=app.state.mixer.recording.live[0].row;
            assert!(Opt::Notes.on(),"starting audio must preserve the notes filter");
            app.transport.pretend_at(0.,true);app.one_click_tick();
            app.record_down_with(Src::Midi(60),60,100,Extra::default());
            crate::capture::capture().push(4800,|_,_|0.25);
            app.transport.pretend_at(96.,true);app.record_up_with(Src::Midi(60),None);
            app.end_take();app.transport.stop();
            for _ in 0..400 {app.one_click_tick();if app.audio_rec.is_none(){break;}std::thread::sleep(std::time::Duration::from_millis(5));}
            assert!(app.audio_rec.is_none(),"{:?}",app.state.message);
            let pattern=app.state.pattern;
            assert!(app.state.project.pattern(pattern).unwrap().notes.iter().any(|n|n.key==60&&n.length>0));
            let midi=pl::clips(&app.state).iter().find(|c|c.source==os_model::ClipSource::Pattern(pattern)).unwrap();
            assert_ne!(midi.track,audio_row);
            if assigned_lane {assert_eq!(midi.track,crate::smart_recording::instrument_lane(&app.state).unwrap().0);}
            let row=app.state.project.channels.len()-1;
            assert!(app.state.rack.groups.iter().any(|g|g.name=="Audio"&&g.members.contains(&row)));
            assert!(!crate::rack::shown(&app.state).contains(&row),"audio does not clutter the instrument view");
            let ch=app.state.project.channels.last().unwrap();
            assert_eq!(ch.mixer_track,1);
            assert!(pl::clips(&app.state).iter().any(|c|c.track==audio_row&&c.source==os_model::ClipSource::Channel(ch.index)));
            let path=std::path::PathBuf::from(ch.sample_path.as_ref().unwrap());
            assert_eq!(os_engine::sample::load_shared(&path).unwrap().frames(),4800);
            let bytes=os_flp::project::create(&app.state.project).unwrap().to_bytes().unwrap();
            let back=os_flp::project::load(&os_flp::FlpFile::parse(&bytes).unwrap()).unwrap();
            assert!(back.pattern(pattern).unwrap().notes.iter().any(|n|n.key==60&&n.length>0));
            assert_eq!(back.arrangement().unwrap().clips.len(),pl::clips(&app.state).len());
            let _=std::fs::remove_file(path);
        }
    }

    #[test]
    fn no_tracks_template_mixer_recording_creates_first_playlist_track() {
        let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        let mut app = App::new(None);
        app.pick_new_template(crate::templates::NO_TRACKS);
        let insert = crate::mixer::add_track(&mut app.state, None);
        app.set_mixer_input(insert, Some(Input { device: "Test ASIO".into(), asio: true, first: 0, stereo: false }));
        assert_eq!(pl::track_count(&app.state), 0);
        app.prepare_mixer_take().unwrap();
        assert_eq!(app.state.mixer.recording.live[0].row, 0);
        assert_eq!(pl::track_count(&app.state), 1);
        app.transport.pretend_at(0., true);
        app.one_click_tick();
        crate::capture::capture().push(4800, |_, _| 0.25);
        app.transport.stop();
        for _ in 0..400 {
            app.one_click_tick();
            if app.audio_rec.is_none() { break; }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(app.audio_rec.is_none());
        let clip = &pl::clips(&app.state)[0];
        assert_eq!(clip.track, 0);
        let os_model::ClipSource::Channel(id) = clip.source else { panic!("expected audio clip") };
        let channel = app.state.project.channel(id).unwrap();
        assert_eq!(channel.mixer_track, insert);
        assert!(pl::Rows::new(&app.state).height(0) > 0.);
        let path = std::path::PathBuf::from(channel.sample_path.as_ref().unwrap());
        assert_eq!(os_engine::sample::load_shared(&path).unwrap().frames(), 4800);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn selecting_input_arms_audio_and_a_take_keeps_its_mixer_color_and_route() {
        let _lock=crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e|e.into_inner());
        let mut app=App::new(None);app.state.session.project=crate::locked::Locked::new(crate::app::test_project());
        let color=Rgb::new(180,70,120);
        let m=crate::mixer::track_mut(&mut app.state,1).unwrap();m.name=Some("Main Vocals".into());m.color=Some(color);
        pl::place(&mut app.state,0,0);
        flag(Opt::Smart,true);
        app.set_mixer_input(1,Some(Input{device:"Test ASIO".into(),asio:true,first:0,stereo:false}));
        assert!(app.state.mixer.recording.armed.contains(&1));
        assert!(app.state.rec.armed&&Opt::Audio.on()&&!Opt::Notes.on()&&!Opt::Automation.on());
        assert!(!crate::capture::capture().on(),"selection arms but does not capture before Play");
        app.prepare_mixer_take().unwrap();
        let live=app.state.mixer.recording.live.first().unwrap();
        assert_eq!((live.row,live.color,live.name.as_str()),(1,Some(color),"Main Vocals"));
        app.transport.pretend_at(0.,true);app.one_click_tick();
        crate::capture::capture().push(4800,|ch,_|if ch==0{0.25}else{0.75});
        app.transport.stop();
        for _ in 0..400 {app.one_click_tick();if app.audio_rec.is_none(){break;}std::thread::sleep(std::time::Duration::from_millis(5));}
        assert!(app.audio_rec.is_none(),"{:?}",app.state.message);
        let c=app.state.project.channels.last().unwrap();
        assert_eq!((c.mixer_track,c.color),(1,Some(color)));
        let path=std::path::PathBuf::from(c.sample_path.as_ref().unwrap());
        let sample=os_engine::sample::load_shared(&path).unwrap();
        assert_eq!(sample.frames(),4800);
        assert!(sample.left.iter().all(|v|(*v-0.25).abs()<1e-6));assert_eq!(sample.left,sample.right,"mono input is on both sides");
        let clip=pl::clips(&app.state).last().unwrap();assert_eq!(clip.track,1);
        let row=pl::track_info(&app.state,1).unwrap();assert_eq!(row.color,Some(color));assert_eq!(row.name.as_deref(),Some("Main Vocals"));
        let project=std::env::temp_dir().join(format!("lemon-record-route-{}.flp",std::process::id()));
        app.save_to(project.clone());
        let back=os_flp::project::load(&os_flp::FlpFile::parse(&std::fs::read(&project).unwrap()).unwrap()).unwrap();
        assert_eq!(back.channels.last().unwrap().mixer_track,1);assert_eq!(back.arrangement().unwrap().tracks[1].color,Some(color));
        app.arm_mixer_disk(1);assert!(Opt::Notes.on()&&!Opt::Automation.on()&&!Opt::Audio.on());
        let _=std::fs::remove_file(project);let _=std::fs::remove_file(path);
    }
}
