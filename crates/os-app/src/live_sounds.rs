// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The sounds of a song on a stage: what a key plays while Live is open, and how one goes on from one sound to the next.
//! A note belongs to the instruments that it began with, so what is held when the sound changes rings on until it is let go.

use crate::app::{App, State};
use crate::knobs::KnobId;
use crate::midi_in::{Ev, Msg};
use os_live::{At, Layer, Sound};
use winit::keyboard::{Key, NamedKey};

/// Where the set is.
pub(crate) fn at(s: &State) -> At {
    At { song: s.live.current, sound: s.live.sound }
}

/// The sound that the keys play now: while Live is open, and only if there are instruments in it.
pub(crate) fn playing(s: &State) -> Option<&Sound> {
    if !s.live.open { return None; }
    s.live.setlist.sound(at(s)).filter(|sound| !sound.layers.is_empty())
}

/// The rack row of an instrument of a sound: the one with its number, unless only another one has its name.
pub(crate) fn row(s: &State, layer: &Layer) -> Option<usize> {
    let channels = &s.project.channels;
    let numbered = channels.iter().position(|c| c.index == layer.channel);
    let named = |k: usize| !layer.name.is_empty() && channels[k].name.as_deref() == Some(layer.name.as_str());
    numbered.filter(|k| named(*k)).or_else(|| (0..channels.len()).find(|k| named(*k))).or(numbered)
}

/// What a pressed key starts, each with its rack row, its key and how hard; none if the selected instrument plays it, as ever.
pub(crate) fn notes(s: &State, key: u8, velocity: u8) -> Option<Vec<(usize, u16, u8)>> {
    Some(playing(s)?.layers.iter().filter_map(|l| {
        let (key, velocity) = l.answer(key, velocity)?;
        Some((row(s, l)?, u16::from(key), velocity))
    }).collect())
}

/// The instruments of the sound that plays now, for the wheels and the pedals.
pub(crate) fn rows(s: &State) -> Option<Vec<usize>> {
    let mut rows: Vec<usize> = playing(s)?.layers.iter().filter(|l| !l.silent).filter_map(|l| row(s, l)).collect();
    rows.sort_unstable();
    rows.dedup();
    Some(rows)
}

/// Goes to a sound of the set. The backing of another song gets ready, and waits to be started.
pub(crate) fn pick(app: &mut App, to: At) {
    let live = &mut app.state.live;
    if to.song >= live.setlist.songs.len() { return; }
    let other = to.song != live.current;
    keep_levels(&mut app.state);
    let live = &mut app.state.live;
    (live.current, live.sound) = (to.song, to.sound);
    if other {
        live.lyric_line = 0;
        live.message.clear();
        crate::live_pads::prepare(app, to.song);
    }
    give_levels(&mut app.state);
    app.live_wheels_rest();
    app.invalidate();
}

/// Where the faders stand belongs to the sound: an instrument may be louder in the chorus than in the verse.
pub(crate) fn keep_levels(s: &mut State) {
    let here = at(s);
    let Some(sound) = s.live.setlist.sound(here) else { return };
    let levels: Vec<Option<f32>> = sound.layers.iter().map(|l| row(s, l).map(|row| s.knob(KnobId::ChanVol(row)))).collect();
    let Some(sound) = s.live.setlist.songs.get_mut(here.song).and_then(|song| song.sounds.get_mut(here.sound)) else { return };
    for (l, level) in sound.layers.iter_mut().zip(levels) { l.level = level.or(l.level); }
}

pub(crate) fn give_levels(s: &mut State) {
    let Some(sound) = s.live.setlist.sound(at(s)) else { return };
    let levels: Vec<(usize, f32)> = sound.layers.iter().filter_map(|l| Some((row(s, l)?, l.level?))).collect();
    for (row, level) in levels { if (s.knob(KnobId::ChanVol(row)) - level).abs() > 1e-4 { s.set_knob(KnobId::ChanVol(row), level); } }
}

/// What the pedals were taught: back, and on.
const PEDALS: [&str; 2] = ["live_pedal_back", "live_pedal_on"];

/// What a pedal or a switch sends, and whether it is down.
fn said(ev: &Ev) -> Option<(String, bool)> {
    Some(match ev.msg {
        Msg::Cc { ch, n, v } => (format!("{}\tcc\t{ch}\t{n}", ev.dev), v >= 64),
        Msg::On { ch, key, .. } => (format!("{}\tkey\t{ch}\t{key}", ev.dev), true),
        Msg::Off { ch, key, .. } => (format!("{}\tkey\t{ch}\t{key}", ev.dev), false),
        _ => return None,
    })
}

/// Whether a pedal goes back, or on.
pub(crate) fn has_pedal(on: bool) -> bool { crate::prefs::text(PEDALS[usize::from(on)]).is_some_and(|what| !what.is_empty()) }

pub(crate) fn forget_pedal(on: bool) { crate::prefs::set_text(PEDALS[usize::from(on)], ""); }

/// Whatever is pressed next is the pedal that is being taught. What a pedal sends that was taught is for nobody else; false if this was for others.
pub(crate) fn pedal(app: &mut App, ev: &Ev) -> bool {
    if !app.state.live.open { return false; }
    let Some((what, down)) = said(ev) else { return false };
    if let Some(on) = app.state.live.teach {
        if down {
            // One pedal goes one way.
            for other in [false, true] { if crate::prefs::text(PEDALS[usize::from(other)]).as_deref() == Some(&what) { forget_pedal(other); } }
            crate::prefs::set_text(PEDALS[usize::from(on)], &what);
            (app.state.live.teach, app.state.live.down[usize::from(on)]) = (None, true);
            app.invalidate();
        }
        return true;
    }
    let Some(on) = [false, true].into_iter().find(|on| crate::prefs::text(PEDALS[usize::from(*on)]).as_deref() == Some(&what)) else { return false };
    if down && !std::mem::replace(&mut app.state.live.down[usize::from(on)], down) { go(app, on); }
    app.state.live.down[usize::from(on)] = down;
    true
}

/// The instrument that was chosen from the plug-ins joins the sound as soon as it is in the project.
pub(crate) fn tick(app: &mut App) {
    let Some(had) = app.state.live.coming else { return };
    if !app.state.live.open { app.state.live.coming = None; return; }
    if app.state.project.channels.len() <= had { return; }
    app.state.live.coming = None;
    if let Some(number) = app.state.project.channels.last().map(|c| c.index) { crate::live_stage::act(app, crate::live_stage::Act::Join(number)); }
}
/// The next sound of the set, or the one before; false at either end.
pub(crate) fn go(app: &mut App, on: bool) -> bool {
    let (set, at) = (&app.state.live.setlist, at(&app.state));
    let Some(to) = (if on { set.next(at) } else { set.before(at) }) else { return false };
    pick(app, to);
    true
}

/// A Program Change chooses a sound: they are numbered through the whole set.
pub(crate) fn program(app: &mut App, number: u8) -> bool {
    let mut left = usize::from(number);
    for (song, s) in app.state.live.setlist.songs.iter().enumerate() {
        if left < s.sounds.len() { pick(app, At { song, sound: left }); return true; }
        left -= s.sounds.len();
    }
    false
}

/// The arrows and the page keys, which is also what the pedals for turning pages send.
pub(crate) fn key(app: &mut App, key: &Key) -> bool {
    if !app.state.live.open { return false; }
    if crate::live_stage::write(app, key) { return true; }
    if app.modal_open() || app.text_input_focused() { return false; }
    let on = match key {
        Key::Named(NamedKey::ArrowRight | NamedKey::PageDown) => true,
        Key::Named(NamedKey::ArrowLeft | NamedKey::PageUp) => false,
        _ => return false,
    };
    go(app, on);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use os_live::{Setlist, Song, Touch};

    const PIANO: usize = 0;
    const STRINGS: usize = 1;

    /// A piano and strings, and a set of two songs: in the first the hands have an instrument each, then the strings have all the keys.
    fn band() -> App {
        let mut app = App::new(None);
        app.plugins = crate::plugins::Plugins::builtins();
        let s = &mut app.state;
        s.project.channels.clear();
        for (name, plugin, preset) in [("Piano", "AQ Upright", "Pop Upright"), ("Strings", "AQ Strings", "Bright Strings")] {
            let state = crate::presets::sound(&mut crate::plugins::Plugins::builtins(), plugin, preset).expect("a preset");
            let row = os_session::projects::add_plugin_channel(s.project.get_mut(), plugin);
            let c = &mut s.project.channels[row];
            c.name = Some(name.into());
            (c.plugin, c.plugin_state) = (Some(os_flp::wrapper::WRAPPER.into()), Some(state));
        }
        let number = |k: usize| s.project.channels[k].index;
        let (piano, strings) = (Layer::new(number(PIANO), "Piano"), Layer::new(number(STRINGS), "Strings"));
        let mut verse = Sound { name: "Verse".into(), layers: vec![piano.clone()] };
        verse.split(60, Layer { shift: 12, touch: Touch::Even, ..strings.clone() });
        let both = Sound { name: "Chorus".into(), layers: vec![piano, strings.clone()] };
        let end = Sound { name: "End".into(), layers: vec![strings] };
        s.live.setlist = Setlist { songs: vec![Song { title: "One".into(), sounds: vec![verse, both], ..Default::default() }, Song { title: "Two".into(), sounds: vec![end], ..Default::default() }], ..Default::default() };
        s.selected_channel = PIANO;
        app
    }

    fn on(key: u8) -> Msg { Msg::On { ch: 0, key, vel: 100 } }
    fn off(key: u8) -> Msg { Msg::Off { ch: 0, key, vel: 64 } }
    fn lit(app: &App) -> Vec<(usize, u16)> { let mut l: Vec<_> = app.midi_play.lit().collect(); l.sort_unstable(); l }

    #[test]
    fn a_key_plays_the_instruments_of_the_sound_and_a_held_note_outlives_it() {
        let mut app = band();
        app.midi_notes(vec![on(70)]);
        assert_eq!(lit(&app), [(PIANO, 70)], "away from the stage the chosen instrument plays");
        app.midi_notes(vec![off(70)]);
        crate::live::open(&mut app);
        app.midi_notes(vec![on(40), on(70)]);
        assert_eq!(lit(&app), [(PIANO, 40), (STRINGS, 82)]);
        // The pedal for turning pages goes on; what is held stays what it is.
        app.key(&Key::Named(NamedKey::PageDown), false, false);
        assert_eq!(at(&app.state), At { song: 0, sound: 1 });
        assert_eq!(lit(&app), [(PIANO, 40), (STRINGS, 82)]);
        app.midi_notes(vec![on(50)]);
        assert_eq!(lit(&app), [(PIANO, 40), (PIANO, 50), (STRINGS, 50), (STRINGS, 82)]);
        app.midi_notes(vec![off(70)]);
        assert_eq!(lit(&app), [(PIANO, 40), (PIANO, 50), (STRINGS, 50)], "each key lets go of its own");
        app.midi_notes(vec![off(50), off(40)]);
        assert!(lit(&app).is_empty() && app.midi_play.ringing() == 0);
        crate::live::act(&mut app, crate::live::LAct::Close);
        app.midi_notes(vec![on(70)]);
        assert_eq!(lit(&app), [(PIANO, 70)]);
    }

    #[test]
    fn the_pedal_holds_every_instrument_and_the_wheel_lets_go_of_the_old_ones() {
        let mut app = band();
        crate::live::open(&mut app);
        pick(&mut app, At { song: 0, sound: 1 });
        app.midi_notes(vec![Msg::Cc { ch: 0, n: 64, v: 127 }, on(60), off(60)]);
        assert_eq!((lit(&app).len(), app.midi_play.ringing()), (0, 2), "the pedal holds piano and strings");
        assert!(go(&mut app, true));
        assert_eq!((at(&app.state), app.midi_play.ringing()), (At { song: 1, sound: 0 }, 2), "and the next song does not cut them");
        app.midi_notes(vec![Msg::Cc { ch: 0, n: 64, v: 0 }]);
        assert_eq!(app.midi_play.ringing(), 0);
        assert!(!go(&mut app, true), "the set ends here");
        app.midi_notes(vec![Msg::Bend { ch: 0, v: 12_000 }]);
        assert_eq!(app.midi_play.bent(), [STRINGS]);
        assert!(go(&mut app, false));
        assert!(app.midi_play.bent().is_empty());
        app.midi_notes(vec![Msg::Program { ch: 0, p: 2 }]);
        assert_eq!(at(&app.state), At { song: 1, sound: 0 }, "the third sound of the set");
        app.midi_notes(vec![Msg::Program { ch: 0, p: 9 }]);
        assert_eq!(at(&app.state), At { song: 1, sound: 0 }, "there is no tenth");
    }

    /// The faders go with the sound, and with a set that is saved.
    #[test]
    fn every_sound_keeps_its_levels() {
        let mut app = band();
        let piano = |app: &App| app.state.knob(KnobId::ChanVol(PIANO));
        let near = |a: f32, b: f32| (a - b).abs() < 0.01;
        app.state.set_knob(KnobId::ChanVol(PIANO), 0.3);
        assert!(go(&mut app, true) && near(piano(&app), 0.3), "{}: as it was, where nobody has played it yet", piano(&app));
        app.state.set_knob(KnobId::ChanVol(PIANO), 0.6);
        assert!(go(&mut app, false) && near(piano(&app), 0.3), "{}", piano(&app));
        assert!(go(&mut app, true) && near(piano(&app), 0.6), "{}", piano(&app));
        let set = Setlist::load(&app.state.live.setlist.save()).unwrap();
        let kept = |sound: usize| set.songs[0].sounds[sound].layers.iter().find(|l| l.name == "Piano").and_then(|l| l.level).unwrap();
        assert!(near(kept(0), 0.3) && near(kept(1), 0.6), "{} {}", kept(0), kept(1));
    }

    #[test]
    fn any_pedal_can_be_taught_to_go_on_and_back() {
        use crate::live_stage::{act, Act};
        let mut app = band();
        app.state.live.open = true;
        let cc = |v: u8| Msg::Cc { ch: 0, n: 64, v };
        act(&mut app, Act::Teach(true));
        app.midi_notes(vec![cc(0)]);
        assert_eq!(app.state.live.teach, Some(true), "what is let go of teaches nothing");
        app.midi_notes(vec![cc(127)]);
        assert_eq!((app.state.live.teach, at(&app.state).sound), (None, 0), "the press that teaches goes nowhere");
        app.midi_notes(vec![cc(0), cc(90), cc(127)]);
        assert_eq!(at(&app.state), At { song: 0, sound: 1 }, "once for each time that it is pressed");
        act(&mut app, Act::Teach(false));
        app.midi_notes(vec![Msg::On { ch: 9, key: 36, vel: 100 }, Msg::Off { ch: 9, key: 36, vel: 64 }]);
        app.midi_notes(vec![Msg::On { ch: 9, key: 36, vel: 100 }, Msg::Off { ch: 9, key: 36, vel: 64 }]);
        assert_eq!((at(&app.state), lit(&app).len()), (At::default(), 0), "a switch may send a note, and plays none");
        assert!(has_pedal(false) && has_pedal(true));
        act(&mut app, Act::Unteach(true));
        app.midi_notes(vec![cc(0), cc(127)]);
        assert_eq!(at(&app.state), At::default(), "it holds the notes again");
        app.midi_notes(vec![cc(0)]);
        act(&mut app, Act::Unteach(false));
    }

    #[test]
    fn a_new_instrument_joins_the_sound_once_it_is_there() {
        use crate::live_stage::{act, Act};
        let mut app = band();
        app.state.live.open = true;
        let layers = |app: &App| app.state.live.setlist.sound(at(&app.state)).unwrap().layers.len();
        let had = layers(&app);
        act(&mut app, Act::New);
        assert!(app.state.plugin_picker.open);
        tick(&mut app);
        assert_eq!(layers(&app), had, "nothing was chosen yet");
        os_session::projects::add_plugin_channel(app.state.project.get_mut(), "AQ Acoustic Bass");
        tick(&mut app);
        tick(&mut app);
        assert_eq!((layers(&app), app.state.live.coming), (had + 1, None), "once");
        let (sound, last) = (app.state.live.setlist.sound(at(&app.state)).unwrap(), app.state.project.channels.last().unwrap().index);
        assert_eq!(sound.layers.last().unwrap().channel, last);
    }

    #[test]
    fn an_instrument_is_found_by_its_name_when_its_number_is_another_ones() {
        let mut app = band();
        crate::live::open(&mut app);
        let numbers = [PIANO, STRINGS].map(|k| app.state.project.channels[k].index);
        // The same set with another project: the instruments have changed places.
        (app.state.project.channels[PIANO].index, app.state.project.channels[STRINGS].index) = (numbers[1], numbers[0]);
        assert_eq!(notes(&app.state, 40, 100), Some(vec![(PIANO, 40, 100)]));
        // A new name for the same instrument changes nothing.
        app.state.project.channels[PIANO].name = Some("Grand".into());
        (app.state.project.channels[PIANO].index, app.state.project.channels[STRINGS].index) = (numbers[0], numbers[1]);
        assert_eq!(notes(&app.state, 40, 100), Some(vec![(PIANO, 40, 100)]));
        // One that is not there plays nothing, and nothing else plays for it.
        app.state.project.channels.remove(PIANO);
        assert_eq!(notes(&app.state, 40, 100), Some(vec![]));
    }

    /// From the key to the sound card. Alone, with `OS_BESIDE=1`.
    #[test]
    #[ignore]
    fn a_sound_is_heard_from_the_sound_card() {
        use crate::device::sim;
        sim::set(Some(sim::Config { block: 256, rate: 48_000 }));
        let mut app = band();
        let pass = |app: &mut App, seconds: f64| {
            let begun = std::time::Instant::now();
            while begun.elapsed().as_secs_f64() < seconds { app.tick(); std::thread::sleep(std::time::Duration::from_millis(4)); }
            sim::take_audio().iter().fold(0.0f32, |m, x| m.max(x.abs()))
        };
        sim::capture_audio(true);
        crate::live::open(&mut app);
        let begun = std::time::Instant::now();
        while app.loading() && begun.elapsed().as_secs() < 30 { pass(&mut app, 0.05); }
        pass(&mut app, 1.0);
        let before = pass(&mut app, 0.3);
        assert_eq!(app.plugins.hosted.len(), 2, "both instruments are there");
        app.midi_notes(vec![on(72)]);
        pass(&mut app, 1.0);
        let held = pass(&mut app, 0.5);
        pick(&mut app, At { song: 0, sound: 1 });
        pass(&mut app, 0.5);
        let over = pass(&mut app, 0.5);
        app.midi_notes(vec![off(72)]);
        pass(&mut app, 4.0);
        let after = pass(&mut app, 0.5);
        sim::capture_audio(false);
        sim::set(None);
        println!("before {before}, held {held}, after the change {over}, let go {after}");
        assert!(before < 1e-3 && held > 0.01 && over > 0.5 * held && after < 0.02 * held);
    }
}
