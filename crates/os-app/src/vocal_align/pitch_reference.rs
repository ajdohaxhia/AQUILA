// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Transfer note centres using the timing match, while rendering on the take's own timeline.
use super::*;
use crate::vocal::{self, engine::Engine};
use os_model::vocal::{Edit, Note, STEP};

fn time_at(points: &[(usize, usize)], frame: f64) -> f64 {
    let i = points.partition_point(|p| (p.0 as f64) < frame).clamp(1, points.len() - 1);
    let (a, b) = (points[i - 1], points[i]);
    a.1 as f64 + (frame - a.0 as f64) * (b.1 - a.1) as f64 / (b.0 - a.0) as f64
}

fn note_at(notes: &[Note], frame: usize) -> Option<usize> {
    let i = notes.partition_point(|note| note.end as usize <= frame);
    notes.get(i).filter(|note| note.start as usize <= frame).map(|_| i)
}

fn corrections(
    edit: &Edit, take: &Audio, guide: &Audio, guide_notes: &[Note], points: &[(usize, usize)],
) -> Vec<(usize, f32)> {
    let take_rate = f64::from(take.sample.rate);
    let guide_rate = f64::from(guide.sample.rate);
    let mut matched = Vec::new();
    for (i, note) in edit.notes.iter().enumerate() {
        if note.muted { continue; }
        let frame = |f: f64| edit.destination(f * STEP) * take_rate;
        let begin = frame(f64::from(note.start));
        let end = frame(f64::from(note.end));
        // Shifting the whole note must stay inside the clip's audible window.
        if begin + 1. < take.start as f64 || end > take.end as f64 + take_rate * STEP { continue; }
        let centre = |fraction: f64| {
            let take_frame = (begin + (end - begin) * fraction - take.start as f64).max(0.);
            let guide_frame = guide.start as f64 + time_at(points, take_frame);
            note_at(guide_notes, (guide_frame / (guide_rate * STEP)).round() as usize)
        };
        let Some(target) = centre(0.5) else { continue; };
        if centre(0.25) != Some(target) || centre(0.75) != Some(target) { continue; }
        matched.push((i, guide_notes[target].base - note.base - note.shift * edit.strength));
    }
    if matched.is_empty() { return matched; }
    let mut deltas: Vec<_> = matched.iter().map(|pair| pair.1).collect();
    deltas.sort_by(f32::total_cmp);
    let octave = (deltas[deltas.len() / 2] / 12.).round() * 12.;
    for (_, delta) in &mut matched { *delta -= octave; }
    let reliable = matched.iter().filter(|(_, delta)| delta.abs() <= 3.).count();
    if reliable * 2 < matched.len() { return Vec::new(); }
    matched.retain(|(_, delta)| delta.abs() <= 3.);
    matched
}

pub(super) fn render(
    batch: &Batch, stop: &AtomicBool, amount: u8, mut progress: impl FnMut(Update),
) -> Result<Preview, String> {
    let engine = Engine::load()?;
    let guide = read(&batch.inputs[0], batch)?;
    let guide_rate = f64::from(guide.sample.rate);
    let guide_wave = peaks(&guide.sample.left[guide.start..guide.end], &guide.sample.right[guide.start..guide.end]);
    progress(Update::Guide(guide_wave.clone()));
    let guide_notes = vocal::segment(&engine.analyze(&guide.sample)?);
    if guide_notes.is_empty() { return Err("No sung notes were detected in the guide.".into()); }
    let guide_features = features(&guide)?;
    let mut takes = Vec::new();
    for (i, input) in batch.inputs[1..].iter().enumerate() {
        if stop.load(Ordering::Relaxed) { return Err("Reference tuning cancelled.".into()); }
        let take = read(input, batch)?;
        let take_features = features(&take)?;
        let rate = f64::from(take.sample.rate);
        let range = take.start..take.end;
        let original_wave = peaks(&take.sample.left[range.clone()], &take.sample.right[range.clone()]);
        progress(Update::Take(i, original_wave.clone()));
        let points = anchors(&take_features, &guide_features, range.len(), guide.end - guide.start, 100)
            .map_err(|e| format!("{}: {e}", name(input)))?;
        let (mut edit, original) = if let Some(edit) = &input.edit {
            if !edit.enabled || edit.strength < 0.05 {
                return Err(format!("Enable the existing vocal edits on {} before tuning to a guide.", name(input)));
            }
            if edit.render_key != vocal::key(edit) || vocal::file_hash(&edit.source)? != edit.source_hash {
                return Err(format!("Refresh the existing vocal edits on {} before tuning.", name(input)));
            }
            let path = crate::plugins::resolve_sample(&edit.source);
            let sample = os_engine::sample::load_shared(Path::new(&path)).map_err(|e| e.to_string())?;
            (edit.clone(), sample)
        } else {
            let f0 = engine.analyze(&take.sample)?;
            let notes = vocal::segment(&f0);
            let duration = take.sample.frames() as f64 / rate;
            (Edit {
                channel: input.channel.index, source: take.path.clone(), source_hash: vocal::file_hash(&take.path)?,
                rendered: String::new(), render_key: String::new(), rate: take.sample.rate,
                frames: take.sample.frames() as u32, f0: f0.into(), notes, curve: Vec::new(),
                timing: vec![(0., 0.), (duration, duration)], enabled: true, strength: 1., formant: 0.,
            }, take.sample.clone())
        };
        let shifts = corrections(&edit, &take, &guide, &guide_notes, &points);
        if shifts.is_empty() { return Err(format!("No reliable guide notes matched {}. Try a shorter phrase.", name(input))); }
        for (note, delta) in shifts {
            let shift = &mut edit.notes[note].shift;
            *shift = (*shift + (delta * f32::from(amount) / 100.) / edit.strength).clamp(-24., 24.);
        }
        let (left, right) = vocal::render_edit(original, &edit, stop)?;
        if stop.load(Ordering::Relaxed) { return Err("Reference tuning cancelled.".into()); }
        std::fs::create_dir_all(&batch.directory).map_err(|e| e.to_string())?;
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
        let path = batch.directory.join(format!("Guide-{stamp}-{}.wav", input.index));
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&path).map_err(|e| e.to_string())?;
        edit.rendered = path.to_string_lossy().into_owned();
        edit.render_key = vocal::key(&edit);
        let (from, to) = (range.start as f64 / rate, range.end as f64 / rate);
        let preview = Rendered {
            file: Some(path),
            warp: AudioWarp { source: take.path, rendered: edit.rendered.clone(), points: vec![(from, from * batch.tempo / 60.), (to, to * batch.tempo / 60.)] },
            original: original_wave,
            aligned: peaks(&left[range.clone()], &right[range]),
            review: Vec::new(),
            pitch_edit: Some(edit),
        };
        let stereo: Vec<_> = left.into_iter().zip(right).flat_map(|(l, r)| [l, r]).collect();
        let result = {
            let mut writer = BufWriter::new(&mut file);
            os_engine::wav::write_f32_stereo(&mut writer, take.sample.rate, &stereo).and_then(|_| writer.flush())
        }.and_then(|_| file.sync_all());
        drop(file);
        result.map_err(|e| e.to_string())?;
        takes.push(preview);
    }
    Ok(Preview { guide: guide_wave, guide_path: guide.path,
        guide_range: (guide.start as f64 / guide_rate, guide.end as f64 / guide_rate), takes })
}

pub(super) fn apply(s: &mut State, batch: &Batch, renders: Vec<Rendered>) -> Result<usize, String> {
    let first = s.project.channels.len();
    let count = renders.len();
    if first + count > u16::MAX as usize { return Err("There are no free audio channel IDs".into()); }
    if renders.iter().any(|r| r.pitch_edit.as_ref().is_none_or(|e| !e.valid())) {
        return Err("The tuning preview could not be applied.".into());
    }
    if renders.iter().any(|r| r.pitch_edit.as_ref().is_some_and(|e| {
        vocal::file_hash(&e.source).as_deref() != Ok(e.source_hash.as_str())
    })) {
        return Err("A source recording changed on disk. Analyze the current takes again.".into());
    }
    pl::snapshot_with(s, "Tune to Reference", Snap::Several(vec![
        Snap::Tail(Box::new(Tail::now(s, first))),
        Snap::Vocals(s.project.vocal_edits.clone()),
        Snap::AudioEdits(s.project.audio_edits.clone()),
    ]));
    for (input, mut render) in batch.inputs[1..].iter().zip(renders) {
        let mut edit = render.pitch_edit.take().unwrap();
        let mut channel = input.channel.clone();
        let next = s.project.channels.len() as u16;
        channel.sample_path = Some(edit.rendered.clone());
        crate::rack::push_channel(s, channel);
        pl::arr_mut(s).clips[input.index].source = ClipSource::Channel(next);
        crate::audio_edits::clone_channel(s, edit.channel, next);
        edit.channel = next;
        s.sample_loads.push((usize::from(next), edit.rendered.clone()));
        s.project.vocal_edits.push(edit);
        crate::audio_edits::isolate(s, input.index);
        crate::audio_edits::attach(s, input.index, true);
        render.file.take();
    }
    crate::audio_edits::finish(s);
    s.piano.dirty = true;
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_note_centres_allow_octave_difference_and_skip_uncertain_notes() {
        let rate = 16000;
        let sample = Arc::new(os_engine::Sample { rate, left: vec![0.; 16000], right: vec![0.; 16000] });
        let audio = Audio { sample, path: String::new(), start: 0, end: 16000 };
        let edit = Edit {
            channel: 1, source: String::new(), source_hash: String::new(), rendered: String::new(),
            render_key: String::new(), rate, frames: 16000, f0: vec![220.; 201].into(),
            notes: vec![Note::new(10, 50, 57.), Note::new(65, 105, 60.), Note::new(120, 170, 62.)],
            curve: vec![], timing: vec![(0., 0.), (1., 1.)], enabled: true, strength: 1., formant: 0.,
        };
        let guide = vec![Note::new(10, 50, 69.5), Note::new(65, 105, 71.75), Note::new(120, 170, 79.)];
        let shifts = corrections(&edit, &audio, &audio, &guide, &[(0, 0), (16000, 16000)]);
        assert_eq!(shifts, vec![(0, 0.5), (1, -0.25)]);
        assert_eq!(edit.timing, [(0., 0.), (1., 1.)]);
    }

    #[test]
    fn tune_to_reference_applies_editable_pitch_and_keeps_take_placement() {
        if std::env::var_os("LEMON_VOCAL_TEST_ROOT").is_none() { return; }
        assert!(vocal::engine::ready(), "Required signed test component");
        let root = tempfile::tempdir().unwrap();
        let rate = 24000;
        let make = |name: &str, cents: f64| {
            let stereo: Vec<_> = (0..rate * 2).flat_map(|i| {
                let time = f64::from(i) / f64::from(rate);
                let section = (time / 0.5) as usize;
                let section_time = time % 0.5;
                let envelope = (section_time.min(0.42 - section_time) * 60.).clamp(0., 1.);
                let f0 = [190., 222., 248., 200.][section] * 2f64.powf(cents / 1200.);
                let phase = time * f0 * std::f64::consts::TAU;
                let x = ((phase.sin() + 0.65 * (phase * 2.).sin() + 0.3 * (phase * 3.).sin()) * envelope * 0.3) as f32;
                [x, x]
            }).collect();
            let path = root.path().join(name);
            os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&path).unwrap(), rate, &stereo).unwrap();
            path
        };
        let guide = make("Guide.wav", 0.);
        let take = make("Take.wav", -70.);
        let mut app = App::new(None);
        *app.state.project = crate::app::default_project();
        app.state.tempo = 120.;
        app.state.project.data_folder = Some(os_model::DataFolder { choice: 2, folder: root.path().to_string_lossy().into_owned() });
        let g = pl::add_audio_clip(&mut app.state, guide.to_str().unwrap(), 0, 24).unwrap();
        let t = pl::add_audio_clip(&mut app.state, take.to_str().unwrap(), 1, 48).unwrap();
        app.state.playlist.sel = vec![g, t];
        let before = pl::clips(&app.state)[t].clone();
        assert!(pl::clip_menu(&app.state, g, 0., 0.).items.iter().any(|p| p.cmd == pl::Cmd::TuneToReference(g)));
        open_pitch(&mut app, g).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while app.vocal_align.is_some() && std::time::Instant::now() < deadline {
            poll(&mut app);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let Some(Modal { body: Body::VocalAlign(form), .. }) = app.state.dialogs.last() else { panic!() };
        assert!(form.preview.is_some(), "{}", form.status);
        assert_eq!(pl::clips(&app.state)[t], before);
        command(&mut app, Command::Apply);
        let after = &pl::clips(&app.state)[t];
        assert_eq!((after.position, after.length, after.window), (before.position, before.length, before.window));
        let edit = vocal::doc(&app.state, t).unwrap().clone();
        assert!(edit.notes.iter().any(|n| (0.3..0.8).contains(&n.shift)), "{:?}", edit.notes);
        assert_eq!(edit.timing, [(0., 0.), (2., 2.)]);
        let bytes = os_flp::project::create(&app.state.project).unwrap().to_bytes().unwrap();
        let reopened = os_flp::project::load(&os_flp::FlpFile::parse(&bytes).unwrap()).unwrap();
        assert_eq!(reopened.vocal_edits.last(), Some(&edit));
        assert!(crate::history::undo(&mut app.state).is_some());
        assert_eq!(pl::clips(&app.state)[t], before);
        assert!(crate::history::redo(&mut app.state).is_some());
        assert_eq!(vocal::doc(&app.state, t), Some(&edit));
    }
}
