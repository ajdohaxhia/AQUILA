// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! One-click styles of an audio clip: nightcore, sped up, daycore, slowed with reverb, and 8D. Speed and pitch move
//! together, as on a record, and always from the recording as it was: a style takes the place of the one before it.
//! Only the clicked clip changes, on a channel of its own when it shares one. The reverb and the turning sound are
//! ordinary clip effects, there to be adjusted, and 8D goes with any of the others.

use os_model::{ChannelSound, ClipSource, stretch_mode};

use crate::app::{App, State};
use crate::history::{self, Snap, Tail};
use crate::playlist::{self as pl, Cmd, Mark, PItem};
use crate::{clip_effects, mixer};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Original,
    Nightcore,
    SpedUp,
    Daycore,
    Slowed,
    SuperSlowed,
    Orbit,
}
use Style::*;

/// The names of the effects the styles add, which is how a later style finds them again.
const ROOM: &str = "Slowed reverb";
const TURNING: &str = "8D";
/// The seconds of a turn ML Orbit starts with.
const TURN: f64 = 10.;

impl Style {
    const SPEEDS: [Style; 6] = [Original, Nightcore, SpedUp, Daycore, Slowed, SuperSlowed];

    pub fn label(self) -> &'static str {
        match self {
            Original => "Original",
            Nightcore => "Nightcore",
            SpedUp => "Sped up",
            Daycore => "Daycore",
            Slowed => "Slowed + reverb",
            SuperSlowed => "Super slowed + reverb",
            Orbit => TURNING,
        }
    }

    /// How fast the clip plays against its recording.
    fn speed(self) -> f64 {
        match self {
            Original | Orbit => 1.,
            Nightcore => 1.25,
            SpedUp => 1.15,
            Daycore => 0.8,
            Slowed => 0.85,
            SuperSlowed => 0.75,
        }
    }

    /// The level of its hall, in percent of the clip's own.
    fn room(self) -> Option<f64> {
        match self {
            Slowed => Some(44.),
            SuperSlowed => Some(58.),
            _ => None,
        }
    }
}

fn cents(speed: f64) -> f64 { (1200. * speed.log2()).round() }

/// Whether the clip only plays faster or slower, with no time stretching that moves pitch and length apart.
fn plain(sound: &ChannelSound) -> bool {
    let mode = sound.stretch_mode();
    let idle = sound.stretch_time().is_none() && sound.stretch[1] == 0 && sound.stretch[2] == 0;
    mode == stretch_mode::RESAMPLE || (idle && !stretch_mode::realtime(mode))
}

/// Whether nothing but its speed says how the clip plays: a style sets that anew, from the recording as it was.
fn free(sound: &ChannelSound) -> bool { plain(sound) && sound.stretch_time().is_none() }

/// The speed style a channel plays; `None` for a speed or a stretch of the user's own.
fn style_of(sound: &ChannelSound) -> Option<Style> {
    if !free(sound) && sound.style != 0 {
        // Its length and pitch are the user's own as well: what was picked is what tells.
        return Style::SPEEDS.get(usize::from(sound.style)).copied();
    }
    Style::SPEEDS.into_iter().find(|style| {
        if free(sound) {
            let mut wanted = *sound;
            wanted.set_stretch_multiplier(1. / style.speed());
            sound.stretch[2] == wanted.stretch[2]
        } else {
            sound.stretch_cents().round() == cents(style.speed())
        }
    })
}

/// Plays `sound` at `style`'s speed. A clip with a stretch of its own keeps that and its fit to the tempo: length and
/// pitch move by the same amount.
fn set_speed(sound: &mut ChannelSound, style: Style) -> Result<(), &'static str> {
    let now = style_of(sound);
    let number = Style::SPEEDS.iter().position(|s| *s == style).unwrap_or(0) as u8;
    if free(sound) {
        sound.set_stretch_multiplier(1. / style.speed());
        sound.style = number;
        return Ok(());
    }
    let faster = style.speed() / now.map_or(1., Style::speed);
    if let Some(beats) = sound.stretch_time().filter(|_| plain(sound)) {
        // As on a record: its pitch comes with its length.
        sound.set_stretch_time((beats / faster).clamp(1. / 192., 4096.));
        sound.style = number;
        return Ok(());
    }
    let pitch = sound.stretch_cents() + cents(style.speed()) - now.map_or(0., |now| cents(now.speed()));
    if !(-1200. ..=1200.).contains(&pitch) {
        return Err("This clip is already pitched too far for a style");
    }
    match sound.stretch_time() {
        Some(beats) => sound.set_stretch_time((beats / faster).clamp(1. / 192., 4096.)),
        None => sound.stretch[2] = ((sound.stretch_multiplier() / faster).log2() * 10000.).round() as i32 as u32,
    }
    sound.stretch[1] = pitch as i32 as u32;
    sound.style = number;
    Ok(())
}

fn row_of(s: &State, i: usize) -> Option<usize> {
    let ClipSource::Channel(id) = pl::clips(s).get(i)?.source else { return None };
    s.project.channels.iter().position(|ch| ch.index == id && ch.kind.is_sampler())
}

/// The clip's own insert and the slot of the effect a style named `label` in it.
fn slot(s: &State, i: usize, label: &str) -> Option<(u16, u8)> {
    let ClipSource::Channel(id) = pl::clips(s).get(i)?.source else { return None };
    let bus = clip_effects::bus(s, id)?;
    let track = mixer::track(s, bus)?;
    let k = (0..track.slots.len()).find(|&k| track.slots[k].is_some() && track.slot_names[k].as_deref() == Some(label))?;
    Some((bus, k as u8))
}

pub const MENU: &str = "Styles";

pub fn items(i: usize) -> Vec<PItem> {
    let item = |style: Style| PItem::new(style.label(), Cmd::ClipStyle(i, style));
    Style::SPEEDS.into_iter().map(item).chain([PItem::sep(), item(Orbit)]).collect()
}

/// The clip menu's Styles, with what the clip plays marked.
pub fn menu(s: &State, i: usize) -> PItem {
    let now = row_of(s, i).and_then(|row| style_of(&s.project.channels[row].sound));
    let mut items = items(i);
    for item in &mut items {
        if let Cmd::ClipStyle(_, style) = item.cmd {
            item.mark = if style == Orbit { Mark::Check(slot(s, i, TURNING).is_some()) } else { Mark::Radio(now == Some(style)) };
        }
    }
    PItem::sub(MENU, items)
}

/// Gives clip `i` a style in one undo step; picking 8D again takes it off.
pub fn apply(app: &mut App, i: usize, style: Style) -> Result<(), String> {
    check(app, i, style)?;
    // Copies of clips with effects get inserts of their own first: that is no part of this step.
    clip_effects::normalize(app)?;
    let before = app.state.session.history.done();
    let previous = app.state.history.begin_sequence();
    let result = change(app, i, style);
    history::end_sequence(&mut app.state, previous, style.label());
    if result.is_err() && app.state.session.history.done() > before {
        history::undo(&mut app.state);
    }
    app.mixer_tick();
    app.state.piano.dirty = true;
    app.invalidate();
    result
}

fn check(app: &App, i: usize, style: Style) -> Result<(), String> {
    let s = &app.state;
    let row = row_of(s, i).ok_or("Styles need an audio clip")?;
    let clip = &pl::clips(s)[i];
    if app.audio_rec.is_some() || s.rec.recording() {
        return Err("Finish recording before changing a clip's style".into());
    }
    if crate::ara::is(&s.project.channels[row]) {
        return Err("Bounce this ARA clip before giving it a style".into());
    }
    if pl::track_info(s, clip.track).is_some_and(|track| track.locked || track.frozen.is_some()) {
        return Err("Unlock or unfreeze the track before changing this clip's style".into());
    }
    if style != Orbit && pl::clip_position_locked(s, clip) {
        return Err(pl::CLIP_LOCK_MESSAGE.into());
    }
    if crate::comping::parent(s, clip.track).is_some() {
        return Err("Flatten the comp before giving one of its takes a style".into());
    }
    let ClipSource::Channel(id) = clip.source else { unreachable!() };
    if (style == Orbit || style.room().is_some()) && clip_effects::bus(s, id).is_none() && clip_effects::free_buses(s).is_empty() {
        return Err("Add an empty mixer insert first: this style needs one for its effect".into());
    }
    Ok(())
}

fn change(app: &mut App, i: usize, style: Style) -> Result<(), String> {
    if style == Orbit {
        if let Some((bus, k)) = slot(&app.state, i, TURNING) {
            take_off(app, bus, k);
            return Ok(());
        }
        let bus = insert_of(app, i)?;
        // The clip starts in front of the listener.
        let s = &app.state;
        let seconds = s.project.tempo_map(s.tempo).seconds(f64::from(pl::clips(s)[i].position));
        let start = (-360. * seconds / TURN + 180.).rem_euclid(360.).round();
        return crate::plugin_picker::chains::place_effect(app, bus, "ML Orbit", TURNING, &[("Start", start)]);
    }
    let room = slot(&app.state, i, ROOM);
    let now = row_of(&app.state, i).and_then(|row| style_of(&app.state.project.channels[row].sound));
    if now == Some(style) && room.is_some() == style.room().is_some() {
        return Ok(());
    }
    if let Some((bus, k)) = room {
        take_off(app, bus, k);
    }
    if let Some(level) = style.room() {
        let bus = insert_of(app, i)?;
        crate::plugin_picker::chains::place_hall(app, bus, ROOM, 2.4, 20., level)?;
    }
    let s = &mut app.state;
    let mut row = row_of(s, i).ok_or("Clip no longer exists")?;
    let mut sound = s.project.channels[row].sound;
    if now == Some(style) {
        return Ok(());
    }
    set_speed(&mut sound, style)?;
    let source = pl::clips(s)[i].source;
    let ClipSource::Channel(id) = source else { unreachable!() };
    let shared = s.project.arrangements.iter()
        .flat_map(|a| a.clips.iter().chain(a.tracks.iter().filter_map(|t| t.frozen.as_ref()).flatten()))
        .filter(|clip| clip.source == source).nth(1).is_some()
        || s.project.patterns.iter().any(|p| p.notes.iter().any(|n| n.channel == id));
    let mut extra = vec![Snap::Tail(Box::new(Tail::now(s, s.project.channels.len()))), Snap::Vocals(s.project.vocal_edits.clone())];
    if !shared {
        extra.extend(Snap::sample(s, row));
    }
    pl::snapshot_with(s, style.label(), Snap::Several(extra));
    if shared {
        pl::make_unique(s, i).ok_or("Channel limit reached")?;
        row = s.project.channels.len() - 1;
    }
    (*s.session.project).channels[row].sound = sound;
    s.session.plugins.set_sampler_stretch(row, &sound);
    if let Some(fits) = pl::audio_fits(s) {
        pl::fit_clips(&mut (*s.session.project).arrangements, &fits);
    }
    s.playlist.brush = None;
    Ok(())
}

/// The clip's own insert, made when it has none.
fn insert_of(app: &mut App, i: usize) -> Result<u16, String> {
    let id = clip_effects::ensure(app, i)?;
    clip_effects::bus(&app.state, id).ok_or_else(|| "Clip effect insert is missing".into())
}

fn take_off(app: &mut App, bus: u16, k: u8) {
    let s = &mut app.state;
    if let Some(copy) = mixer::channel_copy(s, bus) {
        let targets = Snap::ClipFxTargets(s.project.automations.clone(), s.project.init_controls.clone(), s.project.peak_links.clone());
        history::record(s, "Remove clip style", Snap::Several(vec![Snap::MixerChannel(Box::new(copy)), targets]));
    }
    mixer::clear_slot(s, bus, k);
    app.mixer_tick();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two clips of one two-second sound at 120 BPM, the second on another row a bar later.
    fn song(name: &str) -> (App, std::path::PathBuf) {
        let mut app = App::new(None);
        app.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        app.plugins = crate::plugins::Plugins::builtins();
        app.state.plugdb.rebuild(&app.state.session.plugins);
        app.state.tempo = 120.;
        let path = std::env::temp_dir().join(format!("aquila-style-{name}-{}.wav", std::process::id()));
        let wave: Vec<f32> = (0..96000).flat_map(|i| { let v = 0.3 * (i as f32 * 0.03).sin(); [v, v] }).collect();
        os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&path).unwrap(), 48000, &wave).unwrap();
        pl::arr_mut(&mut app.state).clips.clear();
        pl::add_audio_clip(&mut app.state, &path.to_string_lossy(), 0, 0).unwrap();
        let mut copy = pl::clips(&app.state)[0].clone();
        (copy.position, copy.track) = (4 * u32::from(app.state.project.ppq), 1);
        pl::arr_mut(&mut app.state).clips.push(copy);
        fit(&mut app);
        (app, path)
    }

    fn fit(app: &mut App) {
        let fits = pl::audio_fits(&app.state).unwrap();
        pl::fit_clips(&mut (*app.state.session.project).arrangements, &fits);
    }

    fn marks(app: &App, i: usize) -> Vec<&'static str> {
        menu(&app.state, i).children.iter().zip(Style::SPEEDS.into_iter().chain([Orbit, Orbit]))
            .filter(|(item, _)| matches!(item.mark, Mark::Radio(true) | Mark::Check(true))).map(|(_, style)| style.label()).collect()
    }

    fn lengths(app: &App) -> Vec<u32> { pl::clips(&app.state).iter().map(|clip| clip.length).collect() }

    #[test]
    fn a_style_changes_only_its_clip_and_replaces_the_one_before() {
        let (mut app, path) = song("replace");
        let whole = f64::from(lengths(&app)[1]);
        let (first, steps) = (app.state.project.clone(), app.state.session.history.done());
        assert_eq!(marks(&app, 0), ["Original"]);
        for (k, style) in [Nightcore, SpedUp, Daycore, Nightcore].into_iter().enumerate() {
            apply(&mut app, 0, style).unwrap();
            let now = lengths(&app);
            assert!((f64::from(now[0]) - whole / style.speed()).abs() <= 1. && f64::from(now[1]) == whole, "{style:?}: {now:?} of {whole}");
            assert_eq!((marks(&app, 0), marks(&app, 1)), (vec![style.label()], vec!["Original"]));
            assert_eq!(app.state.session.history.done(), steps + k + 1, "one step each");
        }
        let kept = app.state.project.clone();
        apply(&mut app, 0, Original).unwrap();
        assert_eq!(lengths(&app), lengths_of(&first));
        for _ in 0..5 { history::undo(&mut app.state).unwrap(); }
        fit(&mut app);
        assert_eq!((app.state.project.channels.len(), lengths(&app)), (first.channels.len(), lengths_of(&first)));
        for _ in 0..4 { history::redo(&mut app.state).unwrap(); }
        assert_eq!(app.state.project.channels.last().unwrap().sound, kept.channels.last().unwrap().sound);
        std::fs::remove_file(path).unwrap();
    }

    /// A clip that the user stretched or transposed keeps that under every style, and a style comes once.
    #[test]
    fn a_style_keeps_a_stretch_and_a_pitch_of_the_clips_own() {
        let (mut app, path) = song("own");
        let sound = |app: &App| app.state.project.channels[row_of(&app.state, 0).unwrap()].sound;
        let set = |app: &mut App, edit: &dyn Fn(&mut ChannelSound)| {
            let row = row_of(&app.state, 0).unwrap();
            edit(&mut (*app.state.session.project).channels[row].sound);
        };
        // Fitted to 16 beats, as on a record.
        set(&mut app, &|s| s.set_stretch_time(16.));
        assert_eq!(sound(&app).stretch_mode(), stretch_mode::RESAMPLE);
        for (style, beats) in [(Nightcore, 12.8), (Nightcore, 12.8), (Daycore, 20.), (Original, 16.)] {
            apply(&mut app, 0, style).unwrap();
            assert!((sound(&app).stretch_time().unwrap() - beats).abs() < 0.01, "{style:?}: {:?}", sound(&app).stretch_time());
            assert_eq!(marks(&app, 0), [style.label()]);
        }
        // Two semitones up with its length held.
        set(&mut app, &|s| { s.stretch = [0, 200, 0, stretch_mode::STRETCH_PRO as u32]; s.style = 0; });
        for (style, pitch) in [(Nightcore, 586.), (Nightcore, 586.), (Slowed, 200. + cents(0.85)), (Original, 200.)] {
            apply(&mut app, 0, style).unwrap();
            assert_eq!(sound(&app).stretch_cents().round(), pitch, "{style:?}");
        }
        // The file remembers what was picked.
        apply(&mut app, 0, Nightcore).unwrap();
        let file = os_flp::project::create(&app.state.project).unwrap().to_bytes().unwrap();
        let back = os_flp::project::load(&os_flp::FlpFile::parse(&file).unwrap()).unwrap();
        assert_eq!(back.channels.iter().map(|c| c.sound.style).collect::<Vec<_>>(), app.state.project.channels.iter().map(|c| c.sound.style).collect::<Vec<_>>());
        std::fs::remove_file(path).unwrap();
    }

    fn lengths_of(p: &os_model::Project) -> Vec<u32> { p.arrangements[0].clips.iter().map(|clip| clip.length).collect() }

    #[test]
    fn slowed_brings_its_reverb_and_takes_it_away() {
        let (mut app, path) = song("slowed");
        let effects = |app: &App| {
            let id = match pl::clips(&app.state)[0].source { ClipSource::Channel(id) => id, _ => panic!() };
            let Some(bus) = clip_effects::bus(&app.state, id) else { return Vec::new() };
            let track = mixer::track(&app.state, bus).unwrap();
            (0..track.slots.len()).filter_map(|k| track.slots[k].as_ref().map(crate::project_plugins::slot_title)).collect::<Vec<_>>()
        };
        let steps = app.state.session.history.done();
        apply(&mut app, 0, Slowed).unwrap();
        assert_eq!((effects(&app), marks(&app, 0)), (vec!["ML Hall".to_owned()], vec!["Slowed + reverb"]));
        apply(&mut app, 0, SuperSlowed).unwrap();
        assert_eq!(effects(&app).len(), 1, "one reverb, not two");
        apply(&mut app, 0, Orbit).unwrap();
        assert_eq!((effects(&app), marks(&app, 0)), (vec!["ML Hall".to_owned(), "ML Orbit".to_owned()], vec!["Super slowed + reverb", "8D"]));
        apply(&mut app, 0, Nightcore).unwrap();
        assert_eq!((effects(&app), marks(&app, 0)), (vec!["ML Orbit".to_owned()], vec!["Nightcore", "8D"]));
        apply(&mut app, 0, Orbit).unwrap();
        assert_eq!((effects(&app).len(), marks(&app, 0)), (0, vec!["Nightcore"]));
        assert_eq!(app.state.session.history.done(), steps + 5);
        for _ in 0..5 { history::undo(&mut app.state).unwrap(); }
        assert_eq!((effects(&app).len(), marks(&app, 0), app.state.project.clip_fx_channels.len()), (0, vec!["Original"], 0));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_style_survives_the_project_file_and_turns_from_the_front() {
        let (mut app, path) = song("file");
        apply(&mut app, 1, Orbit).unwrap();
        apply(&mut app, 1, Slowed).unwrap();
        let (bus, k) = slot(&app.state, 1, TURNING).unwrap();
        {
            // The clip starts two seconds in, a fifth of a turn: the sound sets off as much behind.
            let plugin = app.plugins.hosted[&crate::plugins::fx_key(bus, k)].plugin.lock().unwrap();
            let knob = (0..plugin.param_count()).filter_map(|n| plugin.param_info(n)).find(|knob| knob.name == "Start").unwrap();
            assert_eq!(plugin.param_text(knob.id, plugin.param_value(knob.id).unwrap()).unwrap(), "-72°");
        }
        let file = path.with_extension("lmn");
        app.state.path = Some(file.clone());
        app.save(false);
        app.open(file.clone());
        assert_eq!(marks(&app, 1), ["Slowed + reverb", "8D"]);
        for path in [file, path] { std::fs::remove_file(path).unwrap(); }
    }

    #[test]
    fn a_fitted_clip_keeps_its_fit_and_a_locked_one_its_speed() {
        let mut sound = ChannelSound::default();
        sound.stretch[3] = stretch_mode::STRETCH_PRO as u32;
        sound.set_stretch_time(8.);
        sound.stretch[3] = stretch_mode::STRETCH_PRO as u32;
        let fitted = sound;
        set_speed(&mut sound, Nightcore).unwrap();
        assert_eq!((sound.stretch_mode(), sound.stretch_cents().round(), sound.stretch_time().map(|b| (b * 100.).round())), (stretch_mode::STRETCH_PRO, 386., Some(640.)));
        set_speed(&mut sound, SuperSlowed).unwrap();
        set_speed(&mut sound, Original).unwrap();
        assert_eq!((sound.stretch_cents(), sound.stretch_time().map(|b| b.round())), (0., fitted.stretch_time()));

        let (mut app, path) = song("locked");
        pl::arr_mut(&mut app.state).clips[0].position_locked = true;
        let before = app.state.project.clone();
        assert_eq!(apply(&mut app, 0, Daycore), Err(pl::CLIP_LOCK_MESSAGE.into()));
        assert_eq!(app.state.project, before);
        std::fs::remove_file(path).unwrap();
    }
}
