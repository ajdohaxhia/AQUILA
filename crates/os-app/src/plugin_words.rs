// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! What the plug-ins that come with the program are looked for by besides their names: what they do, in the languages
//! of the interface. The plug-in picker's search reads these words; nothing shows them.

const COMPRESSOR: &str = "compressor compression compressore compressione compresseur kompressor kompression compresor compresión compressão";
const REVERB: &str = "reverb reverberation room hall plate riverbero réverbération réverbe hall raum nachhall reverberación reverberação";
const DELAY: &str = "delay echo eco ritardo écho retard verzögerung retardo atraso";
const DISTORTION: &str = "distortion overdrive saturation drive distorsione saturazione distorsion verzerrer verzerrung sättigung distorsión saturación distorção saturação";
const PITCH: &str = "pitch intonazione tonalità hauteur tonhöhe tono afinación afinação";
const SYNTH: &str = "synth synthesizer sintetizzatore synthétiseur sintetizador";

const WORDS: &[(&str, &str)] = &[
    // Dynamics
    ("ML Pedals", "guitar amp amplifier cabinet cab pedalboard stompbox overdrive distortion fuzz tuner bass rig chitarra amplificatore cassa pedaliera pedali distorsore accordatore basso guitare ampli pédalier gitarre verstärker pedal guitarra amplificador"),
    ("ML Denoise", "noise suppressor reduction suppression denoiser remover hiss room fan air conditioner background hum clean ns1 togliere rumore soppressore fruscio ventola stanza sfondo pulire bruit souffle débruiteur rauschen entrauscher ruido supresor ruído supressor"),
    ("ML Gate", "noise gate expander ducker side chain sidechain porta rumore sibilo seuil bruit rauschen ruido puerta ruído"),
    ("ML Vocal Rider", "vocal rider gain rider leveler auto level leveling ride dynamics voce livello volume automatico nivelador"),
    ("ML Breath", "debreath de-breath breath remover inhalation mouth noise tamer respiro respiri souffle atem respiración"),
    ("ML Bus Comp", "glue vca mix bus drum bus master stereo side chain sidechain"),
    ("ML 11766", "fet limiting amplifier vocal"),
    ("ML LA2AA", "opto optical leveling vocal ottico"),
    ("ML Limiter", "limiter maximizer loudness ceiling gate limitatore limiteur limitador lautheit"),
    ("ML Press", "multiband maximizer multibanda multibande mehrband exciter eccitatore"),
    ("ML OTT", "upward multiband multibanda"),
    ("ML De-Esser", "deesser sibilance sibilanti sifflantes zischlaute sibilantes esse"),
    ("ML Soft Clipper", "clipper clip"),
    ("ML Transient Processor", "transient attack punch transienti attacco transitoires transienten transitorios ataque"),
    ("Spectral Duck", "ducker ducking side chain sidechain"),
    // Equalizers and filters
    ("ML EQ", "equalizer equaliser parametric dynamic equalizzatore parametrico égaliseur paramétrique entzerrer ecualizador equalizador"),
    ("ML Air", "air sheen exciter sparkle high shelf presence fresh maag brilliance warmth smooth aria brillantezza eccitatore brillance glanz brillo brilho"),
    ("ML Spacer", "side chain sidechain ducking masking spazio unmask"),
    ("ML Filter", "wah auto-wah autowah lowpass highpass filtro passa basso alto filtre"),
    ("Lemon Filter", "lowpass highpass filtro filtre"),
    ("ML Split", "crossover multiband bands bande bandes bänder bandas"),
    ("ML Low End", "sub subharmonic octave bass 808 kick exciter ottava bassi basso graves octave tiefbass subgraves octava"),
    // Space
    ("ML Reverb", "concert plate"),
    ("ML Hall", "large church cathedral"),
    ("ML Space", "convolution impulse response convoluzione impulso faltung convolution convolución"),
    ("ML Delay", "ping pong ping-pong tape"),
    ("ML Multiband Delay", "multiband"),
    ("ML Orbit", "8d binaural rotate headphones cuffie spatial"),
    ("ML Width", "stereo widener width imager mono compatible larghezza allargare breite largeur ancho largura"),
    // Modulation
    ("ML Chorus", "doubler ensemble coro raddoppio doublage"),
    ("ML Doubler", "vocal doubler adt microshift micro pitch spread wide stereo double raddoppio doppia voce doubleur doppler doblador dobrador"),
    ("Lemon Flanger", "flanging"),
    ("Lemon Phaser", "phasing"),
    ("ML Rotor", "rotary speaker rotating organ horn tremolo vibrato altoparlante rotante organo haut-parleur tournant orgue drehlautsprecher orgel altavoz giratorio"),
    ("ML Time Shaper", "stutter beat repeat glitch reverse gated shimmer granular tremolo ripetizione"),
    ("ML Vocoder", "robot talk voice voce"),
    ("Lemon Vocoder", "robot talk voice voce"),
    ("ML Riser", "build up buildup sweep noise salita"),
    ("ML Frequency Shift", "ring modulator shifter"),
    // Distortion
    ("ML Saturator", "warmth tube analog harmonics exciter waveshaper calore valvola armoniche röhre chaleur calor"),
    ("ML Fast Distortion", "fuzz"),
    ("ML Waveshaper", "wavefolder curve"),
    ("ML Tape", "analog warmth vintage lo-fi lofi nastro bande tonband cinta fita"),
    ("ML Amp", "guitar amplifier cabinet neural chitarra amplificatore ampli verstärker guitarra"),
    ("ML 12 Bit FX", "bitcrusher bit crusher lo-fi lofi sampler vintage"),
    // Pitch
    ("ML Vocal Tune", "autotune auto-tune tuning correction voice accordare correzione voce justesse stimmkorrektur"),
    ("ML Pitch Shift", "harmonizer formant octave armonizzatore ottava"),
    ("ML Tesla", "repair declip declipper denoise declick dehum noise restore editor riparare restauro rumore réparer reparieren"),
    // Tools
    ("ML Balance", "pan volume auto-pan autopan tremolo utility"),
    ("ML Gain", "volume trim utility guadagno verstärkung ganancia"),
    ("ML Phase", "polarity align alignment fase allineare polarità phase"),
    ("ML Stereo Enhancer", "widener width haas"),
    ("ML Stereo Shaper", "mid side matrix"),
    ("ML Meter", "loudness lufs true peak correlation level livello misuratore lautheit"),
    ("ML Reference", "compare a/b match confronto riferimento"),
    ("ML Patch", "rack modular chain macro catena"),
    ("ML Master Assistant", "mastering loudness"),
    ("ML Vocals", "channel strip voice voce canale voix stimme voz"),
    ("ML Guitars", "channel strip guitar chitarra canale guitare gitarre guitarra"),
    ("ML Drum Mix", "channel strip drums batteria canale batterie schlagzeug batería bateria"),
    ("Lemon Drop", "visualizer oscilloscope spectrum analyzer analizzatore oscilloscopio spettro"),
    ("ML Video Player", "movie film video"),
    // Instruments
    ("ML Analog", "analog analogue subtractive polysynth monosynth bass lead pad brass strings acid unison sync analogico basso ottoni archi analogique basse cuivres nappe cordes bläser streicher fläche analógico bajo metales colchón baixo metais"),
    ("ML Keys", "electric piano e-piano epiano tine reed clav keys keyboard soul funk jazz lo-fi lofi pianoforte elettrico tastiera tastiere lamelle ance piano électrique clavier claviers elektrisches klavier tasten piano eléctrico teclado teclados piano elétrico"),
    ("ML Organ", "tonewheel tone wheel drawbar drawbars rotary speaker gospel church theatre percussion scanner organo ruote foniche tiranti altoparlante rotante chiesa orgue électrique tirettes église roue phonique orgel zugriegel zahnradorgel kirche órgano eléctrico barras iglesia órgão"),
    ("ML Pluck", "plucked string guitar acoustic nylon steel twelve string bass double bass slap fretless harp lute koto banjo mandolin pizzicato physical modelling corde pizzicate chitarra basso contrabbasso arpa liuto mandolino modelli fisici cordes pincées guitare contrebasse harpe luth mandoline gezupft zupf saite gitarre kontrabass harfe laute cuerda pulsada guitarra bajo contrabajo laúd cordas dedilhadas violão harpa"),
    ("ML Mallet", "mallets marimba vibraphone vibes xylophone glockenspiel celesta thumb piano kalimba log drum tongue drum steel pan tubular bells chimes church bell music box singing bowl gong gamelan tuned percussion modal vibrafono xilofono campanelli campane campana carillon ciotola tibetana metallofono percussioni intonate bacchette vibraphone cloches cloche boîte à musique bol chantant percussions maillets vibraphon xylophon glocken spieluhr klangschale schlägel stabspiele vibráfono xilófono campanas campana caja de música cuenco tibetano sinos"),
    ("ML Drum Synth", "drum machine kick snare clap hat hi-hat cymbal cowbell tom rim shaker 808 909 electronic beat trap house techno batteria elettronica cassa rullante piatti charleston campanaccio boîte à rythmes grosse caisse caisse claire cymbale drumcomputer schlagzeug bassdrum becken caja de ritmos bombo caja platillo batería electrónica bateria eletrônica bumbo caixa prato"),
    ("ML Sampler", "sample campionatore campione échantillonneur sampler muestreador amostrador"),
    ("ML Chop", "slice sample campionatore taglia"),
    ("ML 12 Bit", "sampler vintage mpc campionatore"),
    ("ML Drums", "drum machine beat batteria boîte à rythmes schlagzeug batería bateria"),
    ("Lemon Drum Sampler", "drum machine pads batteria batterie schlagzeug batería bateria"),
    ("Lemon Slicer", "slice loop taglia"),
    ("Lemon SoundFont Player", "sf2 soundfont piano strings orchestra"),
    ("ML Pure Player", "sf2 soundfont piano strings orchestra pianoforte archi klavier streicher cuerdas cordas cordes"),
    ("ML Trio", "subtractive analog oscillator 3x osc"),
    ("ML Citrus", "fm frequency modulation"),
    ("ML Wave", "wavetable bass lead"),
    ("ML Plasma", "wavetable granular sfz"),
    ("ML Ambient", "pad drone ambiente"),
    ("Smith", "additive additiva"),
];

/// The families that whole groups of them belong to.
const FAMILIES: &[(&str, &[&str])] = &[
    (COMPRESSOR, &["ML Bus Comp", "ML 11766", "ML LA2AA", "ML Limiter", "ML Press", "ML OTT", "ML Vocal Rider", "ML Vocals", "ML Guitars", "ML Drum Mix"]),
    (REVERB, &["ML Reverb", "ML Hall", "ML Space", "ML Time Shaper"]),
    (DELAY, &["ML Delay", "ML Multiband Delay", "ML Time Shaper"]),
    (DISTORTION, &["ML Saturator", "ML Fast Distortion", "ML Waveshaper", "ML Tape", "ML Amp", "ML 12 Bit FX", "ML Soft Clipper"]),
    (PITCH, &["ML Vocal Tune", "ML Pitch Shift", "ML Frequency Shift"]),
    (SYNTH, &["ML Analog", "ML Drum Synth", "ML Trio", "ML Citrus", "ML Wave", "ML Plasma", "ML Ambient", "Smith"]),
];

/// The words of the plug-in `name`, with spaces between them.
pub(crate) fn of(name: &str) -> String {
    let own = WORDS.iter().filter(|(n, _)| *n == name).map(|(_, words)| *words);
    own.chain(FAMILIES.iter().filter(|(_, names)| names.contains(&name)).map(|(words, _)| *words)).collect::<Vec<_>>().join(" ")
}

/// The words that a plug-in of the lists is found by, besides what the lists say of it.
pub(crate) fn known(entry: &crate::plugin_db::Entry) -> String {
    if entry.builtin { return of(&entry.name); }
    crate::plugins::included::of(&entry.uid).map(|pack| format!("{} {}", pack.name, pack.about)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use crate::app::App;

    /// Every effect of the program is found by what it does, and no word names one that is not there.
    #[test]
    fn the_stock_plug_ins_are_found_by_what_they_do() {
        let mut app = App::new(None);
        app.plugins = crate::plugins::Plugins::builtins();
        app.state.plugdb.rebuild(&app.state.session.plugins);
        let lists = &app.state.plugdb.lists;
        let names: Vec<_> = lists.fx.iter().chain(&lists.gens).filter(|e| e.builtin).map(|e| e.name.as_str()).collect();
        for (name, _) in super::WORDS {
            // Some are shown only where they work.
            assert!(names.contains(name) || ["ML Master Assistant", "ML Patch", "ML Video Player", "ML Ambient", "Smith", "ML Plasma"].contains(name), "{name} of {names:?}");
        }
        let unnamed: Vec<_> = lists.fx.iter().filter(|e| e.builtin && super::of(&e.name).is_empty()).map(|e| &e.name).collect();
        let technical = ["Lemon Peak Controller", "Lemon Formula Controller", "ML Audio Visualizer", "AudioVisualizer", "TIME-12"];
        assert!(unnamed.iter().all(|name| technical.contains(&name.as_str())), "{unnamed:?}");
        for (query, wanted) in [
            ("compressor", "ML Bus Comp"), ("compressore", "ML LA2AA"), ("noise gate", "ML Gate"), ("noise suppressor", "ML Denoise"), ("togliere rumore", "ML Denoise"), ("fruscio", "ML Denoise"), ("guitar amp", "ML Pedals"), ("pedaliera", "ML Pedals"), ("accordatore", "ML Pedals"), ("tremolo", "ML Rotor"), ("riverbero", "ML Hall"),
            ("eco", "ML Delay"), ("distorsione", "ML Saturator"), ("sub", "ML Low End"), ("autotune", "ML Vocal Tune"), ("sibilanti", "ML De-Esser"),
            ("declipper", "ML Tesla"), ("égaliseur", "ML EQ"), ("stereo", "ML Width"),
        ] {
            app.state.plugin_picker.query.set(query);
            let found = crate::plugin_picker::found(&app.state, true);
            assert!(found.iter().any(|name| name == wanted), "{query}: {found:?}");
        }
        // A name typed is the first choice, for Enter.
        for name in ["ML Width", "ML Gate", "ML Delay", "ML Filter"] {
            app.state.plugin_picker.query.set(name);
            assert_eq!(crate::plugin_picker::found(&app.state, true)[0], name);
        }
    }
}
