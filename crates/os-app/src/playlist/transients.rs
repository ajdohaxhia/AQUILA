// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Preview the existing onset detector against the source portion played by a Playlist clip.
use crate::{
    app::{Action, App, State, Ui},
    dialog::{Body, DHit, Modal},
    playlist as pl,
};
use os_model::{Channel, Clip, ClipSource, PlaylistTrack, SampleFx};
use os_ui::{Font, Rect};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::mpsc,
};
use winit::keyboard::{Key, NamedKey};

pub(crate) const SLICE_VISIBILITY: &str = "visible_playlist-transient-slices";
pub(crate) const DISTRIBUTE_VISIBILITY: &str = "visible_playlist-distribute-slices";
pub(crate) const COLORS_VISIBILITY: &str = "visible_playlist-frequency-waveforms";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WaveColors {
    Global,
    Plain,
    Multiband,
}

impl WaveColors {
    pub fn current() -> Self {
        match crate::prefs::text("playlist_waveform_colors").as_deref() {
            Some("plain") => Self::Plain,
            Some("multiband") => Self::Multiband,
            _ => Self::Global,
        }
    }

    pub fn waves(self, palette: &os_theme::Palette) -> os_theme::waves::Waves {
        use os_theme::waves::{Mode, Waves};
        match self {
            Self::Global => crate::waves::current(palette),
            Self::Plain => Waves::default(),
            Self::Multiband => Waves::new(Mode::Multiband, &[]),
        }
    }

    pub fn menu() -> pl::PItem {
        use pl::{Cmd, Mark, PItem};
        PItem::sub(
            "Waveform colors",
            [
                (Self::Global, "Follow General setting"),
                (Self::Plain, "Plain"),
                (Self::Multiband, "Low, mid and high frequencies"),
            ]
            .into_iter()
            .map(|(mode, label)| {
                PItem::new(label, Cmd::WaveColors(mode)).mark(Mark::Radio(mode == Self::current()))
            })
            .collect(),
        )
    }

    pub fn save(self) {
        let value = match self {
            Self::Global => "global",
            Self::Plain => "plain",
            Self::Multiband => "multiband",
        };
        crate::prefs::set_text("playlist_waveform_colors", value);
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Command {
    Sensitivity(i8),
    Apply,
    Cancel,
}

type FileStamp = (u64, std::time::SystemTime);
fn stamp(path: &Path) -> Option<FileStamp> {
    let metadata = path.metadata().ok()?;
    Some((metadata.len(), metadata.modified().ok()?))
}

struct Analysis {
    peaks: Vec<f32>,
    attacks: Vec<(u32, f32)>,
    stamp: Option<FileStamp>,
}

pub struct Form {
    arrangement: usize,
    index: usize,
    clip: Clip,
    channel: Channel,
    path: PathBuf,
    window: (f64, f64),
    milliseconds_per_tick: f64,
    sensitivity: u8,
    rx: Option<mpsc::Receiver<Result<Analysis, String>>>,
    analysis: Option<Analysis>,
    cuts: Vec<u32>,
    message: String,
}

fn source(s: &State, index: usize) -> Result<(&Clip, &Channel), String> {
    let clip = pl::clips(s)
        .get(index)
        .ok_or("Select an audio clip first")?;
    if clip.length == 0 || clip.position.checked_add(clip.length).is_none() {
        return Err("The clip has an invalid or empty timeline range".into());
    }
    let ClipSource::Channel(id) = clip.source else {
        return Err("Select an audio clip first".into());
    };
    let channel = s
        .project
        .channel(id)
        .filter(|channel| channel.kind == os_model::ChannelKind::AudioClip)
        .ok_or("Select an audio clip first")?;
    if pl::track_info(s, clip.track).is_some_and(|track| track.locked || track.frozen.is_some()) {
        return Err("Unlock or unfreeze the track first".into());
    }
    if clip.compound.is_some() {
        return Err("Unpack the compound clip before slicing its audio".into());
    }
    if crate::ara::is(channel) {
        return Err("Render the ARA clip to audio before slicing".into());
    }
    Ok((clip, channel))
}

fn analyze(
    path: &Path,
    window: (f64, f64),
    milliseconds_per_tick: f64,
    clip_length: u32,
    reversed: bool,
) -> Result<Analysis, String> {
    let before = stamp(path);
    let sample = os_engine::sample::load_shared(path).map_err(|error| error.to_string())?;
    let samples_per_ms = f64::from(sample.rate) / 1000.;
    let frame = |ms: f64| {
        (ms * samples_per_ms)
            .round()
            .clamp(0., sample.frames() as f64) as usize
    };
    let (begin, end) = (frame(window.0), frame(window.1));
    let (start, stop) = if reversed {
        (sample.frames() - end, sample.frames() - begin)
    } else {
        (begin, end)
    };
    if stop <= start || sample.rate == 0 {
        return Err("The clip has no audio in its current range".into());
    }

    let mut peaks = Vec::new();
    let bucket = (stop - start).div_ceil(480).max(1);
    for first in (start..stop).step_by(bucket) {
        let last = (first + bucket).min(stop);
        let peak = sample.left[first..last]
            .iter()
            .chain(&sample.right[first..last])
            .fold(0_f32, |peak, value| peak.max(value.abs()));
        peaks.push(peak);
    }
    if reversed {
        peaks.reverse();
    }

    let attack_time = |seconds: f64| (seconds * 1000. / milliseconds_per_tick).round() as u32;
    let mut attacks: Vec<_> =
        crate::vocal_align::transient_candidates_in_order(sample, start, stop, reversed)
            .into_iter()
            .map(|(seconds, strength)| (attack_time(seconds), strength))
            .filter(|(tick, _)| (1..clip_length).contains(tick))
            .collect();
    attacks.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.total_cmp(&a.1)));
    attacks.dedup_by_key(|attack| attack.0);
    if stamp(path) != before {
        return Err("The audio file changed during analysis. Reopen Slice at transients.".into());
    }
    Ok(Analysis {
        peaks,
        attacks,
        stamp: before,
    })
}

pub fn open(app: &mut App, index: usize) -> Result<(), String> {
    let s = &app.state;
    let (clip, channel) = source(s, index)?;
    let path: PathBuf = channel
        .sample_path
        .as_deref()
        .filter(|path| !path.is_empty())
        .map(crate::plugins::resolve_sample)
        .ok_or("Relink the missing audio file first")?
        .into();
    let window = pl::window(s, clip);
    let milliseconds_per_tick = pl::to_src(s, clip.source, 1.);
    if !(milliseconds_per_tick.is_finite() && milliseconds_per_tick > 0. && window.0 < window.1) {
        return Err("The clip has an invalid or empty audio range".into());
    }
    let reversed = channel.sound.fx.flags & SampleFx::REVERSE != 0;
    let (send, receive) = mpsc::channel();
    let worker_path = path.clone();
    let length = clip.length;
    std::thread::Builder::new()
        .name("ML Studio transient preview".into())
        .spawn(move || {
            let _ = send.send(analyze(
                &worker_path,
                window,
                milliseconds_per_tick,
                length,
                reversed,
            ));
            os_host::wake();
        })
        .map_err(|e| format!("Could not start transient analysis: {e}"))?;
    let preview = Form {
        arrangement: s.project.arrangement_index(),
        index,
        clip: clip.clone(),
        channel: channel.clone(),
        path,
        window,
        milliseconds_per_tick,
        sensitivity: crate::warp::sensitivity(),
        rx: Some(receive),
        analysis: None,
        cuts: Vec::new(),
        message: "Finding transients…".into(),
    };
    app.state
        .dialogs
        .push(Modal::new(Body::TransientSlice(preview)));
    app.modal_changed();
    Ok(())
}

impl Form {
    fn update_cuts(&mut self) {
        let Some(analysis) = self.analysis.as_ref() else {
            return;
        };
        let threshold = crate::warp::transient_threshold(self.sensitivity);
        self.cuts = analysis
            .attacks
            .iter()
            .filter(|(_, strength)| *strength >= threshold)
            .map(|&(tick, _)| tick)
            .collect();
        self.message = if self.cuts.is_empty() {
            "No transients found at this sensitivity.".into()
        } else {
            format!("{} cuts · {} slices", self.cuts.len(), self.cuts.len() + 1)
        };
    }
}

fn form(app: &mut App) -> Option<&mut Form> {
    match &mut app.state.dialogs.last_mut()?.body {
        Body::TransientSlice(form) => Some(form),
        _ => None,
    }
}

pub fn poll(app: &mut App) {
    let Some(form) = form(app) else { return };
    let Some(receive) = form.rx.as_ref() else {
        return;
    };
    let result = match receive.try_recv() {
        Ok(result) => result,
        Err(mpsc::TryRecvError::Empty) => return,
        Err(mpsc::TryRecvError::Disconnected) => Err("Transient analysis stopped".into()),
    };
    form.rx = None;
    match result {
        Ok(analysis) => {
            form.analysis = Some(analysis);
            form.update_cuts();
        }
        Err(error) => form.message = error,
    }
    app.invalidate();
}

pub fn command(app: &mut App, command: Command) {
    let Some(preview) = form(app) else { return };
    match command {
        Command::Sensitivity(change) => {
            preview.sensitivity = preview.sensitivity.saturating_add_signed(change).min(100);
            preview.update_cuts();
        }
        Command::Cancel => {
            app.state.dialogs.pop();
            app.modal_changed();
        }
        Command::Apply => {
            if let Err(message) = apply(app) {
                if let Some(form) = form(app) {
                    form.message = message;
                }
            }
        }
    }
    app.invalidate();
}

pub fn key(app: &mut App, key: &Key) {
    match key {
        Key::Named(NamedKey::Escape) => command(app, Command::Cancel),
        Key::Named(NamedKey::Enter) => command(app, Command::Apply),
        _ => {}
    }
}

fn apply(app: &mut App) -> Result<(), String> {
    let s = &mut app.state;
    let Some(Body::TransientSlice(form)) = s.dialogs.last().map(|modal| &modal.body) else {
        return Ok(());
    };
    if form.cuts.is_empty() {
        return Ok(());
    }
    let (clip, channel) = source(s, form.index)?;
    if s.project.arrangement_index() != form.arrangement
        || clip != &form.clip
        || channel != &form.channel
        || pl::window(s, clip) != form.window
        || pl::to_src(s, clip.source, 1.) != form.milliseconds_per_tick
        || form
            .analysis
            .as_ref()
            .is_none_or(|analysis| stamp(&form.path) != analysis.stamp)
    {
        return Err("The clip changed. Reopen Slice at transients to update the preview.".into());
    }
    let cuts = form.cuts.clone();
    let (clip, index, sensitivity) = (clip.clone(), form.index, form.sensitivity);
    let added = std::iter::repeat_n(clip.source, cuts.len());
    crate::clip_effects::check_placements(s, added)?;
    if crate::audio_edits::channel(s, index)
        .is_some_and(|ch| s.project.audio_edits.iter().any(|edit| edit.channel == ch))
    {
        let last = s
            .project
            .channels
            .iter()
            .map(|channel| channel.index)
            .max()
            .unwrap_or(0);
        if cuts.len() + 1 > usize::from(u16::MAX - last) {
            return Err("The project has reached its channel limit".into());
        }
    }

    s.dialogs.pop();
    pl::snapshot_as(s, "Slice at transients");
    let mut selection = vec![index];
    // Cutting the left piece backwards keeps the existing clip's placement identity.
    for &offset in cuts.iter().rev() {
        selection.push(super::split_at(s, index, clip.position + offset));
    }
    for &part in &selection {
        let piece = &mut pl::arr_mut(s).clips[part];
        if piece.position != clip.position {
            piece.set_fade_in(None);
        }
        if piece.end() != clip.end() {
            piece.set_fade_out(None);
        }
    }
    selection.sort_by_key(|&part| pl::clips(s)[part].position);
    s.playlist.sel = selection;
    crate::settings_file::write("warp_transient_sensitivity", &sensitivity.to_string());
    s.message = Some(format!("Sliced at {} transients", cuts.len()));
    app.modal_changed();
    Ok(())
}

/// Move the selected audio placements to distinct unused lanes. Only the lane changes;
/// source routing, timeline position, clip trim, gain and processing remain attached to each placement.
pub fn distribute(app: &mut App, anchor: usize) -> Result<(), String> {
    let s = &mut app.state;
    let mut selected: Vec<_> = s
        .playlist
        .sel
        .iter()
        .copied()
        .filter(|&i| {
            pl::clips(s)
                .get(i)
                .is_some_and(|c| pl::source_kind(s, c.source) == pl::PickKind::Audio)
        })
        .collect();
    selected.sort_unstable();
    selected.dedup();
    if selected.len() < 2 || !selected.contains(&anchor) {
        return Err("Select at least two audio clips to move to separate tracks".into());
    }
    let mut moves = Vec::new();
    for index in selected {
        let (clip, _) = source(s, index)?;
        if pl::clip_position_locked(s, clip) {
            return Err(pl::CLIP_LOCK_MESSAGE.into());
        }
        if crate::comping::parent(s, clip.track).is_some() {
            return Err("Move the selected audio out of the comp group first".into());
        }
        moves.push((
            index,
            clip.track,
            clip.position,
            pl::track_on(s, clip.track),
        ));
    }
    moves.sort_by_key(|&(index, track, position, _)| (position, track, index));
    let arrangement = s
        .project
        .arrangement()
        .ok_or("No Playlist arrangement is open")?;
    let occupied: HashSet<_> = arrangement
        .clips
        .iter()
        .map(|c| c.track)
        .chain(
            s.project
                .instrument_lanes
                .iter()
                .filter(|lane| lane.1 == arrangement.number)
                .map(|lane| lane.2),
        )
        .chain(s.mixer.recording.live.iter().map(|take| take.row))
        .collect();
    let first = moves
        .iter()
        .map(|movement| movement.1 + 1)
        .max()
        .unwrap()
        .min(pl::TRACKS);
    let destinations: Vec<_> = (first..pl::TRACKS)
        .chain(0..first)
        .filter(|&row| {
            !occupied.contains(&row)
                && !pl::is_group_track(s, row)
                && pl::track_info(s, row)
                    .is_none_or(|track| *track == PlaylistTrack::new(u32::from(row) + 1))
        })
        .take(moves.len())
        .collect();
    if destinations.len() != moves.len() {
        return Err("There are not enough unused Playlist tracks for the selected clips".into());
    }
    pl::snapshot_as(s, "Move slices to separate tracks");
    let arrangement = pl::arr_mut(s);
    for ((index, _, _, enabled), &row) in moves.iter().zip(&destinations) {
        arrangement.clips[*index].track = row;
        arrangement.tracks[usize::from(row)].enabled = *enabled;
    }
    for &row in &destinations {
        pl::reveal_track(s, row);
    }
    s.playlist.track = destinations[0];
    crate::attached_mixer::clear(s);
    s.piano.dirty = true;
    s.message = Some(format!(
        "Moved {} audio clips to separate tracks",
        moves.len()
    ));
    app.invalidate();
    Ok(())
}

pub fn paint(ui: &mut Ui, rect: Rect, form: &Form) {
    let button = |ui: &mut Ui, rect: Rect, label: &'static str, action: Command, active: bool| {
        ui.c.fill_rrect(rect, 4., if active { ui.t.button } else { ui.t.menu_panel });
        ui.c.text_center(
            Font::new(13),
            rect,
            if active { ui.t.text } else { ui.t.text_dim },
            label,
        );
        if active {
            ui.hit(rect, Action::Dlg(DHit::TransientSlice(action)), label);
        }
    };
    let wave = Rect::new(rect.x + 18., rect.y + 43., rect.w - 36., rect.h - 150.);
    ui.c.fill_rrect(wave, 4., ui.t.menu_panel);
    if let Some(analysis) = &form.analysis {
        let width = wave.w / analysis.peaks.len().max(1) as f32;
        for (i, &peak) in analysis.peaks.iter().enumerate() {
            let x = wave.x + (i as f32 + 0.5) * width;
            let height = (peak.min(1.) * (wave.h / 2. - 6.)).max(0.5);
            ui.c.line(
                x,
                wave.cy() - height,
                x,
                wave.cy() + height,
                width.max(1.),
                ui.t.playlist_waveform,
            );
        }
        for &cut in &form.cuts {
            let x = wave.x + wave.w * cut as f32 / form.clip.length.max(1) as f32;
            ui.c.line(x, wave.y + 3., x, wave.bottom() - 3., 1., ui.t.accent);
        }
    }
    let y = wave.bottom() + 10.;
    ui.c.text(Font::new(13), wave.x, y + 6., ui.t.text, "Sensitivity");
    button(
        ui,
        Rect::new(wave.x + 78., y, 27., 27.),
        "−",
        Command::Sensitivity(-10),
        form.sensitivity > 0,
    );
    ui.c.text_center(
        Font::new(13),
        Rect::new(wave.x + 106., y, 51., 27.),
        ui.t.text,
        &format!("{}%", form.sensitivity),
    );
    button(
        ui,
        Rect::new(wave.x + 157., y, 27., 27.),
        "+",
        Command::Sensitivity(10),
        form.sensitivity < 100,
    );
    ui.c.text_clip(
        Font::new(12),
        wave.x + 199.,
        y + 6.,
        wave.w - 199.,
        ui.t.text,
        &form.message,
    );
    let y = rect.bottom() - 47.;
    button(
        ui,
        Rect::new(wave.x, y, 95., 30.),
        "Cancel",
        Command::Cancel,
        true,
    );
    button(
        ui,
        Rect::new(wave.right() - 112., y, 112., 30.),
        "Slice",
        Command::Apply,
        !form.cuts.is_empty(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use os_model::ClipGainRegion;

    fn sample() -> (tempfile::TempDir, PathBuf) {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("Transient preview fixture.wav");
        let rate = 8000_u32;
        let stereo: Vec<_> = (0..rate * 2)
            .flat_map(|frame| {
                let t = f64::from(frame) / f64::from(rate);
                let peak = if (0.32..0.48).contains(&t)
                    || (0.75..0.94).contains(&t)
                    || (1.24..1.52).contains(&t)
                {
                    0.6
                } else {
                    0.
                };
                let value = peak * (std::f32::consts::TAU * 400. * t as f32).sin();
                [value, value]
            })
            .collect();
        os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&path).unwrap(), rate, &stereo)
            .unwrap();
        (temp, path)
    }

    fn wait(app: &mut App) {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(8);
        loop {
            poll(app);
            let form = form(app).expect("transient preview open");
            if form.rx.is_none() {
                assert!(form.analysis.is_some(), "{}", form.message);
                return;
            }
            assert!(
                std::time::Instant::now() < until,
                "transient analysis timed out"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn transient_slice_menu_preview_cancel_undo_redo_and_reopen() {
        crate::transport::headless();
        let (_temp, path) = sample();
        let mut app = App::new(None);
        *app.state.project = crate::app::default_project();
        let index = pl::add_audio_clip(&mut app.state, path.to_str().unwrap(), 1, 23).unwrap();
        let source = pl::clips(&app.state)[index].source;
        let ms_per_tick = pl::to_src(&app.state, source, 1.);
        let first = 125.;
        let clip = &mut pl::arr_mut(&mut app.state).clips[index];
        clip.length = (1500. / ms_per_tick).floor() as u32;
        clip.window = Some((first, first + f64::from(clip.length) * ms_per_tick));
        clip.set_id(24);
        clip.set_gain(0.75);
        clip.set_fade_in(Some((6., 0.)));
        clip.set_fade_out(Some((6., 0.)));
        clip.gain_regions.push(ClipGainRegion {
            start: 200.,
            end: 1000.,
            db: -6.,
        });
        let original = clip.clone();

        let menu = pl::clip_menu(&app.state, index, 0., 0.);
        assert!(
            menu.items
                .iter()
                .flat_map(|item| &item.children)
                .any(|item| item.cmd == pl::Cmd::TransientSlice(index))
        );
        assert!(pl::run(&mut app, pl::Cmd::TransientSlice(index)).is_none());
        wait(&mut app);
        let before = form(&mut app).unwrap().cuts.clone();
        assert_eq!(before.len(), 3);
        command(&mut app, Command::Sensitivity(10));
        assert!(form(&mut app).unwrap().cuts.len() >= before.len());
        assert_eq!(pl::clips(&app.state), &[original.clone()]);
        key(&mut app, &Key::Named(NamedKey::Escape));
        assert!(app.state.dialogs.is_empty());
        assert_eq!(pl::clips(&app.state), &[original.clone()]);

        assert!(pl::run(&mut app, pl::Cmd::TransientSlice(index)).is_none());
        wait(&mut app);
        // Preview edits cannot be committed onto a replaced placement.
        pl::arr_mut(&mut app.state).clips[index].position += 1;
        command(&mut app, Command::Apply);
        assert!(form(&mut app).unwrap().message.contains("changed"));
        assert_eq!(pl::clips(&app.state).len(), 1);
        pl::arr_mut(&mut app.state).clips[index] = original.clone();
        key(&mut app, &Key::Named(NamedKey::Enter));
        assert!(app.state.dialogs.is_empty());
        let pieces = pl::clips(&app.state).to_vec();
        let selected = &app.state.playlist.sel;
        assert_eq!(selected.len(), 4);
        let ordered: Vec<_> = selected.iter().map(|&i| &pieces[i]).collect();
        assert_eq!(ordered[0].id(), original.id());
        assert_eq!(ordered[0].position, original.position);
        assert_eq!(ordered.last().unwrap().end(), original.end());
        assert_eq!(ordered[0].stored_fade_in(), original.stored_fade_in());
        assert_eq!(
            ordered.last().unwrap().stored_fade_out(),
            original.stored_fade_out()
        );
        assert!(ordered.windows(2).all(|pair| {
            pair[0].end() == pair[1].position
                && pair[0].stored_fade_out().is_none()
                && pair[1].stored_fade_in().is_none()
                && (pair[0].window.unwrap().1 - pair[1].window.unwrap().0).abs() < 1e-8
        }));
        assert!(ordered.iter().all(|clip| {
            clip.gain() == original.gain()
                && clip.gain_regions == original.gain_regions
                && clip.source == original.source
        }));
        let reopened =
            os_flp::project::load(&os_flp::project::create(&app.state.project).unwrap()).unwrap();
        for piece in &pieces {
            let saved = reopened
                .arrangement()
                .unwrap()
                .clips
                .iter()
                .find(|saved| saved.position == piece.position)
                .unwrap();
            assert_eq!(
                (saved.source, saved.length, saved.gain_regions.as_slice()),
                (piece.source, piece.length, piece.gain_regions.as_slice())
            );
        }
        crate::history::undo(&mut app.state).unwrap();
        assert_eq!(pl::clips(&app.state), &[original]);
        crate::history::redo(&mut app.state).unwrap();
        assert_eq!(pl::clips(&app.state), pieces);
    }

    #[test]
    fn playlist_distribute_slices_preserves_routes_offsets_and_full_track_rollback() {
        crate::transport::headless();
        let (_temp, path) = sample();
        let mut app = App::new(None);
        *app.state.project = crate::app::default_project();
        let a = pl::add_audio_clip(&mut app.state, path.to_str().unwrap(), 2, 24).unwrap();
        let b = pl::split_at(&mut app.state, a, 120);
        let ClipSource::Channel(channel) = pl::clips(&app.state)[a].source else {
            panic!("audio")
        };
        app.state
            .project
            .channels
            .iter_mut()
            .find(|ch| ch.index == channel)
            .unwrap()
            .mixer_track = 7;
        let clips_before = pl::clips(&app.state).to_vec();
        let arrangement = pl::arr_mut(&mut app.state);
        arrangement.tracks[3].name = Some("Keep this empty named track".into());
        arrangement.tracks[4].locked = true;
        arrangement.tracks[2].enabled = false;
        app.state.playlist.sel = vec![b, a];
        assert!(
            pl::clip_menu(&app.state, a, 0., 0.)
                .items
                .iter()
                .any(|item| item.cmd == pl::Cmd::DistributeSlices(a))
        );
        assert!(pl::run(&mut app, pl::Cmd::DistributeSlices(a)).is_none());
        assert_eq!(pl::clips(&app.state)[a].track, 5);
        assert_eq!(pl::clips(&app.state)[b].track, 6);
        for &i in &[a, b] {
            let mut placed = pl::clips(&app.state)[i].clone();
            assert!(!pl::track_on(&app.state, placed.track));
            placed.track = clips_before[i].track;
            assert_eq!(placed, clips_before[i]);
        }
        assert_eq!(app.state.project.channel(channel).unwrap().mixer_track, 7);
        let dispersed = pl::clips(&app.state).to_vec();
        crate::history::undo(&mut app.state).unwrap();
        assert_eq!(pl::clips(&app.state), clips_before);
        crate::history::redo(&mut app.state).unwrap();
        assert_eq!(pl::clips(&app.state), dispersed);
        crate::history::undo(&mut app.state).unwrap();
        for (row, track) in pl::arr_mut(&mut app.state).tracks.iter_mut().enumerate() {
            if row != 2 && row != 6 {
                track.locked = true;
            }
        }
        app.state.playlist.sel = vec![a, b];
        assert!(
            pl::run(&mut app, pl::Cmd::DistributeSlices(a))
                .unwrap()
                .contains("not enough")
        );
        assert_eq!(pl::clips(&app.state), clips_before);
    }

    #[test]
    fn playlist_multiband_uses_the_cached_low_mid_high_tone_analysis() {
        use os_dsp::tone::Tones;
        use os_theme::waves::{HIGH, LOW, MID};
        let rate = 44100;
        let palette = os_theme::Palette::default();
        let bands = WaveColors::Multiband.waves(&palette);
        let silence = WaveColors::Plain.waves(&palette);
        for (hz, expected) in [(86., LOW), (1034., MID), (8613., HIGH)] {
            let mono: Vec<_> = (0..1024)
                .map(|i| (std::f32::consts::TAU * hz * i as f32 / rate as f32).sin())
                .collect();
            let tone = Tones::analyse(&mono, rate).span(0., 1024.);
            let shade = bands.colour(tone.centroid(), tone.band_powers()).unwrap();
            let close = |a: u8, b: u8| a.abs_diff(b) <= 3;
            assert!(
                close(shade.r, expected.r)
                    && close(shade.g, expected.g)
                    && close(shade.b, expected.b)
            );
            assert!(
                silence
                    .colour(tone.centroid(), tone.band_powers())
                    .is_none()
            );
        }
    }
}
