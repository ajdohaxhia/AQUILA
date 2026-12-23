// SPDX-License-Identifier: GPL-3.0-or-later

use super::{Clip, ClipSource, Cmd, EditTarget, PItem, State};

pub(crate) const VISIBILITY: &str = "visible_playlist-linked-clip-pitch";

fn editable(s: &State, index: usize) -> Option<&Clip> {
    let clip = super::clips(s).get(index)?;
    let ClipSource::Channel(channel) = clip.source else { return None };
    let source = s.project.channel(channel)?;
    if !source.kind.is_sampler() || crate::ara::is(source)
        || super::track_info(s, clip.track).is_some_and(|track| track.locked || track.frozen.is_some())
    {
        return None;
    }
    Some(clip)
}

pub(crate) fn label(clip: &Clip) -> String {
    let cents = clip.pitch_offset();
    let semitones = f32::from(cents) / 100.;
    if cents % 100 == 0 { format!("{semitones:+.0} st") }
    else { format!("{semitones:+.2} st") }
}

pub(super) fn item(s: &State, index: usize) -> Option<PItem> {
    if !crate::workspace_visibility::shown(VISIBILITY) { return None; }
    let clip = editable(s, index)?;
    Some(PItem::sub("Linked clip pitch", vec![
        PItem::new(format!("Set pitch offset ({})…", label(clip)), Cmd::ClipPitch(index, false)),
        PItem::new("Reset pitch offset", Cmd::ClipPitch(index, true)).dim(clip.pitch_offset() == 0),
    ]))
}

pub(super) fn open(s: &mut State, index: usize, reset: bool, at: (f32, f32)) {
    if !crate::workspace_visibility::shown(VISIBILITY) || editable(s, index).is_none() { return; }
    if reset {
        set(s, index, 0);
    } else {
        super::start_edit(s, EditTarget::ClipPitch(index), at);
    }
}

pub(super) fn commit(s: &mut State, index: usize, text: &str) {
    let text = text.trim().to_ascii_lowercase();
    let numeric = text.strip_suffix("st").unwrap_or(&text).trim();
    let limit = f64::from(Clip::MAX_PITCH_OFFSET_CENTS) / 100.;
    let Ok(value) = numeric.parse::<f64>() else {
        s.message = Some("Enter a pitch offset in semitones from -24 to +24".into());
        return;
    };
    if !(-limit..=limit).contains(&value) {
        s.message = Some("Enter a pitch offset in semitones from -24 to +24".into());
        return;
    }
    set(s, index, (value * 100.).round() as i16);
}

fn set(s: &mut State, index: usize, cents: i16) {
    if !editable(s, index).is_some_and(|clip| clip.pitch_offset() != cents) { return; }
    super::snapshot_as(s, "Set linked clip pitch");
    super::arr_mut(s).clips[index].pitch_offset_cents = cents;
    s.piano.dirty = true;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linked_clip_pitch_follows_source_in_a_saved_project_render() {
        crate::transport::headless();
        crate::settings_file::set_flag(VISIBILITY, true);
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("tone.wav");
        let rate = 48000;
        let stereo: Vec<_> = (0..rate * 2).flat_map(|frame| {
            let sample = 0.2 * (std::f32::consts::TAU * 220. * frame as f32 / rate as f32).sin();
            [sample, sample]
        }).collect();
        os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&wav).unwrap(), rate, &stereo).unwrap();

        let mut app = crate::app::App::new(None);
        app.state.project = crate::app::test_project();
        app.state.tempo = 120.;
        super::super::add_audio_clip(&mut app.state, &wav.to_string_lossy(), 0, 0).unwrap();
        let plen = u32::from(app.state.project.ppq) * 2;
        let arrangement = super::super::arr_mut(&mut app.state);
        arrangement.clips[0].length = plen;
        arrangement.clips[0].window = Some((250., 1250.));
        let mut variant = arrangement.clips[0].clone();
        variant.position = plen;
        arrangement.clips.push(variant);
        let ClipSource::Channel(channel) = arrangement.clips[0].source else { panic!("audio source") };

        let menu = super::super::clip_menu(&app.state, 1, 0., 0.);
        let entry = menu.items.iter().find(|item| item.label == "Linked clip pitch").unwrap();
        super::super::run(&mut app, entry.children[0].cmd.clone());
        app.state.playlist.edit.as_mut().unwrap().text = "+2".into();
        super::super::commit_edit(&mut app.state);
        let pitch = |app: &crate::app::App| super::super::clips(&app.state)[1].pitch_offset();
        assert_eq!(pitch(&app), 200);
        crate::history::undo(&mut app.state);
        assert_eq!(pitch(&app), 0);
        crate::history::redo(&mut app.state);
        assert_eq!(pitch(&app), 200);
        crate::settings_file::set_flag(VISIBILITY, false);
        assert!(item(&app.state, 1).is_none());
        assert_eq!(pitch(&app), 200);

        let project = dir.path().join("linked pitch.lmn");
        let measure = |samples: &[f32]| {
            let rising = samples.windows(2).filter(|pair| pair[0] <= 0. && pair[1] > 0.).count();
            assert!(samples.iter().any(|sample| sample.abs() > 0.05));
            rising as f64 * f64::from(rate) / samples.len() as f64
        };
        let path = dir.path().join("linked pitch.wav");
        for source_cents in [200, 300] {
            app.state.project.channels.iter_mut().find(|row| row.index == channel).unwrap().pitch_cents = source_cents;
            app.save_to(project.clone());
            let bytes = std::fs::read(&project).unwrap();
            let loaded = os_flp::project::load(&os_flp::FlpFile::parse(&bytes).unwrap()).unwrap();
            let clips = &loaded.arrangement().unwrap().clips;
            assert_eq!(clips[0].source, clips[1].source);
            assert_eq!((clips[0].pitch_offset(), clips[1].pitch_offset()), (0, 200));
            assert_eq!((clips[0].length, clips[1].length), (plen, plen));
            assert_eq!(clips[1].window, Some((250., 1250.)));
            if path.exists() { std::fs::remove_file(&path).unwrap(); }
            crate::render::render(&crate::render::Opts {
                hosted: crate::render::Hosted::Builtin, seconds: Some(2.), rate,
                ..crate::render::Opts::new(project.clone(), path.clone())
            }).unwrap();
            let bytes = std::fs::read(&path).unwrap();
            let left: Vec<_> = bytes[44..].chunks_exact(8)
                .map(|frame| f32::from_le_bytes(frame[..4].try_into().unwrap())).collect();
            for (index, cents) in [source_cents, source_cents + 200].into_iter().enumerate() {
                let offset = index * rate as usize;
                let measured = measure(&left[offset + 8000..offset + 28000]);
                let expected = 220. * 2f64.powf(f64::from(cents) / 1200.);
                assert!((measured - expected).abs() < 4., "clip {index}: {measured} Hz, expected {expected}");
            }
        }
        crate::settings_file::set_flag(VISIBILITY, true);
        open(&mut app.state, 1, true, (0., 0.));
        assert_eq!(pitch(&app), 0);
    }
}
