# Credits

AQUILA is built on other people's work. This page lists what it uses, including the materials whose origin we could not trace.

**Is something here yours?** If you want a different credit, or want it taken out, [open an issue](https://github.com/ajdohaxhia/AQUILA/issues) and we will do it.

## The programs AQUILA comes from

| Program | By | What AQUILA takes from it | License |
| --- | --- | --- | --- |
| [Lemon Studio](https://github.com/ItsAlphaNeon/Lemon-Studio) | ItsAlphaNeon and contributors | The program it started from | GPL-3.0-or-later |
| ML Studio | Michael Lane and contributors | The version AQUILA continues, up to ML Studio 1.2 | GPL-3.0-or-later |
| ML Studio 2026.12.31.2 | Michael Lane and contributors | Corrections to playback, export, MIDI, recording, plug-in hosting and the drawing of waveforms, fitted to AQUILA on 1 January 2027 | GPL-3.0-or-later |
| [Gridline Plasma](https://github.com/lolitemaultes/Gridline) | lolitemaultes | The synthesizer behind ML Plasma | GPL-3.0-only |
| [oXygen](https://github.com/Wamphyre/oXygen) 1.2.1 | Wamphyre | The engine of Master Assistant, built with [JUCE](https://github.com/juce-framework/JUCE/tree/8.0.9) 8.0.9 (AGPL-3.0) | BSD-3-Clause |
| [Verovio](https://github.com/rism-digital/verovio/tree/425dd7b6ba26edcecbe345c10b15586d095743d9) 6.3.0 | RISM Digital Center | Engraves the pages of the Score Editor, as a program of its own; with the Bravura, Leipzig and Liberation fonts (SIL Open Font License 1.1) | LGPL-3.0 |
| [SoundCraft](https://github.com/storytold/soundcraft) | ArtCraft Team and the SoundCraft contributors | AAF import, room tone, the audio clip check, speaker layouts and panning, and the AAF session used in tests | MIT or Apache-2.0; the AAF reader is MIT |

## Sounds, phrases and fonts

| Material | Where it is | From | License |
| --- | --- | --- | --- |
| Drum kit samples | `plugins/ml-drums/resources/default_samples` | Made by slammer for Autokit (REXIST) | GPL-3.0 |
| Groove phrases | `crates/os-app/assets/arranger` (MIDI files and `rhythm-library.zip`) and the Arranger's own list | [Groove MIDI Dataset](https://magenta.tensorflow.org/datasets/groove) by Google; the library of [Musical MIDI Accompaniment](https://mellowood.ca/mma/) by Robert van der Poel and contributors; Starter Grooves by ML Studio | CC BY 4.0, excerpted and remapped; GPL; CC0 |
| Drums of the Arranger | `plugins/ml-pure-player/arranger` | [Naked Drums](https://github.com/sfzinstruments/WilkinsonAudio.NakedDrums) by Wilkinson Audio; [Virtuosity Drums](https://versilian-studios.com/virtuosity-drums/) by Versilian Studios and Karoryfer, played by Austin McMahon; Big Rusty Drums by [Karoryfer](https://shop.karoryfer.com/pages/free-samples) | CC BY 4.0; CC0; CC0 |
| Drums of AQ Studio Drums | `plugins/aq-suite/assets/studio-drums`, made by `packaging/studio-drums/prepare.py` | [Virtuosity Drums](https://github.com/sfzinstruments/virtuosity_drums) by Versilian Studios and Karoryfer Samples, played by Austin McMahon at Virtuosity Musical Instruments in Boston (Studio); [Big Rusty Drums](https://github.com/sfzinstruments/karoryfer.big-rusty-drums) by Karoryfer Samples (Rock, Brushes, and the china of Studio) | CC0 |
| Brass, reeds, winds, strings, plucked strings and percussion of the AQ Suite | `plugins/aq-suite/assets/players`, made by `packaging/players/pack.py` | [VSCO 2 Community Edition](https://github.com/sgossner/VSCO-2-CE) (commit 52ceb82) and the [Versilian Community Sample Library](https://github.com/sgossner/VCSL) (commit 7f9e4b5), both by Versilian Studios, Sam Gossner and contributors: 2,030 notes and strokes, cut, looped, tuned and brought to one loudness for AQUILA | CC0 |
| The double bass of AQ Acoustic Bass, and the two recorded basses of AQ Electric Bass | The same folder, `bass-*` | [Meatbass](https://github.com/sfzinstruments/karoryfer.meatbass), played and mapped by Drogomir Smolken and recorded by Ludwik Zamenhof; [Swagbass](https://github.com/sfzinstruments/karoryfer.swagbass), played and mapped by D. Smolken; [Growlybass](https://github.com/sfzinstruments/karoryfer.growlybass). All three by Karoryfer Samples: 470 notes and noises, cut, tuned and brought to one loudness for AQUILA. The bow is that of VSCO 2 Community Edition | CC0 |
| The five kits of ML Drums (808, Trap, Boom Bap, Lo-Fi, House) | `plugins/ml-drums/assets/kits`, made by `packaging/kits/make.py`; `recipes.py` there names every file | The [TR-808 sample set](https://github.com/tidalcycles/sounds-tr808-fischer) by Michael Fischer (commit 85fbecf); the [Stargate sample pack](https://github.com/stargatedaw/stargate-sample-pack) by Stargate and its contributors (dbfd6ec); the samples of [Sonic Pi](https://github.com/sonic-pi-net/sonic-pi) by Sam Aaron and contributors (d607d89); [Frankensnare](https://github.com/sfzinstruments/karoryfer.frankensnare) (9151c2d) and [Big Rusty Drums](https://github.com/sfzinstruments/karoryfer.big-rusty-drums) by Karoryfer Samples; [Virtuosity Drums](https://github.com/sfzinstruments/virtuosity_drums) by Versilian Studios and Karoryfer, played by Austin McMahon; a shaker, a cabasa and a conga of [VCSL](https://github.com/sgossner/VCSL) by Versilian Studios. Layered, shaped and coloured for AQUILA | CC0 |
| Choirs of AQ Atmos and AQ Granular | `plugins/aq-suite/assets/voices`, made by `packaging/players/voices.py` | Choir Voices & Soundscapes by Signature Sounds; the tone of AQ Choir was measured on their Celestial Choirs | CC0 |
| Photographs of the instruments in the AQ Suite | `plugins/aq-suite/assets/photos` | Made for AQUILA in January 2027 with OpenAI's image generation in Codex, from descriptions written for AQUILA; no maker or model is meant | AQUILA's |
| Photographs of the machines and places in the AQ effects, of the song templates in the opening window, of the DJ's records, of the places of the karaoke and of the covers | `plugins/aq-suite/assets/machines`, `crates/os-app/assets/start`, `dj`, `karaoke` and `covers`, made ready by `packaging/machines/prepare.py` | Made for AQUILA in January 2027 with OpenAI's image generation in Codex, from descriptions written for AQUILA; no maker or model is meant | AQUILA's |
| Maps of the DJ consoles | `crates/os-app/src/dj/consoles.tsv`, made by `console-dj.py` | The controller mappings of [Mixxx](https://github.com/mixxxdj/mixxx), by Alimantado, mod by Coval; Anders Gunnarsson; Aposto; Baxter; Be; Be, Michael Stahl (DG3NEC); BeMixxx; bestdani; Bill Good, based on the work of Anders Gunnarsson; Chloé Avrillon (DJ Chloé); Chris2000SP; Circuitfry; Craig Easton; Dan Giddins, Frank.Breitling at gmx.de; Dancephy.com; danielkinahan and ptrex (aka audministrator); DJ aK; Dj kork; DJ Phatso for Hercules Technical Support; DJ Phatso for Hercules Technical Support, contributions by Kerrick Staley; DJ Phatso, Event1ne and Reset Reboot; Evoixmr mixxx 2.4 version updated from - QGazQ tweaks of Octopussy based on mapping from h67ma, bad1dea5, photoenix, Matthew Nicholson, Ending, Kaj Bostrom; Garth Dahlstrom; Gianfe, Taucher and SBlaisot; Golzo; h67ma, bad1dea5, photoenix; HorstBaerbel & gqzomer; Jan Holthuis; joachim,meltedpianoman; Joan Ardiaca Jové; josepma; Martin Bruset Solberg, Christoph Zimmermann; Matteo , James Ralston, and D. J. Freije; Matteo , RAWRR, and uncleeugene; Matthew Nicholson; Maximilian Beiersdorfer, DJMaxergy; mcsquared88; Mich Wyser; Nathan Korth; olaf; OsZ, JL; Owen Williams; Owen Williams, Tobias Rafreider; peper; Rick Prokup; Robert904; rojaro; Sean M. Pappalardo (1.11), ronso0 (2.1 update); Seb Dooris, Fayaaz Ahmed, Lee Arromba, Raphael Quast; Smashuu / David Gnedt; SNOWY, Armen Rizal, ninomp, special thanks to Thomas Preston and Ricecows; Stephane List, from the work of Anders Gunnarsson; Stéphane Morin; Swiftb0y; Sébastien Blaisot; Takeshi Soejima; tandy1000; Tim Rae; tomtom (thomas-8); Tomáš Bažant, Erik Puschendorf, Matthew Nicholson; Uwe Klotz; Uwe Klotz a/k/a tapir; Vittorio Colao; Warker, nschloe, dj3730, jusko, tiesjan | GPL-2.0-or-later |
| Basses of the Arranger | The same folder | Black And Blue Basses, Meatbass and Swagbass by Karoryfer | CC0 |
| Pianos of the Arranger | The same folder | [Salamander Grand Piano](https://sfzinstruments.github.io/pianos/salamander/) by Alexander Holm; [Upright Piano KW](https://github.com/freepats/upright-piano-KW) by FreePats; [CP80, Pianet T and Wurlitzer EP200](https://github.com/sfzinstruments/GregSullivan.E-Pianos) by Greg Sullivan | CC BY 3.0; CC0; CC BY 3.0 |
| Guitars of the Arranger | The same folder | Two sounds from [GeneralUser GS](https://github.com/mrbumpy409/GeneralUser-GS) by S. Christian Collins | GeneralUser GS License 2.0 |
| S950 and SP-1200 libraries | `plugins/lemon-chop/src/sampler12/editor` | Akai factory disks recovered by Rutger Verberkmoes; SP-1200 disks supplied to ML Studio | With permission, see the notices |
| TIME-12 1.2.3 | `crates/os-app/assets/time12` | Tilr; the Windows build has ML Studio's display change | GPL-3.0 |
| FluidSynth test files and Vintage Dreams Waves | `plugins/ml-pure-player/vendor/fluidsynth` | FluidSynth; Ian Wilson | LGPL-2.1-or-later; freeware, unmodified |
| Noto Sans CJK | `crates/os-ui/fonts/NotoCJK` | Adobe and Google | SIL Open Font License 1.1 |
| Icons | `crates/os-app/assets/channel-icons` and `crates/os-ui` | [Tabler Icons](https://github.com/tabler/tabler-icons), [Lucide](https://github.com/lucide-icons/lucide) and [IconOven](https://iconoven.com/licence/icons) | MIT; ISC; MIT |
| Headphone curves | `crates/os-app/assets/headphones` | [AutoEq](https://github.com/jaakkopasanen/AutoEq) by Jaakko Pasanen, with presets by SeokHwan-BAE1234 and by oratory1990 through [OPRA](https://github.com/opra-project/OPRA) | MIT; CC BY-SA 4.0 for the OPRA preset |

## The story

The guide was written for AQUILA in English and Italian; its French, Spanish, German and Brazilian Portuguese were translated from the English with an AI program and checked article by article.

The texts of the story "Eight bars" were written for AQUILA. Italian is the original; the English and French were translated from it with an AI program and read line by line. Its pictures were made for it in January 2027 with OpenAI's image generation in Codex, from descriptions written for AQUILA; no existing person, character or brand is meant. The examples of its lessons are played by the program itself (`crates/os-journey/src/listen.rs`); nothing in them is a recording.

Its voices are spoken by [Qwen3-TTS](https://github.com/QwenLM/Qwen3-TTS) (Apache 2.0) from descriptions of people who do not exist; nobody's voice is copied. The music of the opening window was made with [ACE Music](https://acemusic.ai) v1 Flash, from a description written for AQUILA.

## What AQUILA can download

Nothing here comes with the program. A feature downloads its own files, from the people who publish them, when you ask for it.

| Download | From | License |
| --- | --- | --- |
| Starter Pack | [Stargate](https://github.com/stargatedaw/stargate-sample-pack) and [VCSL](https://github.com/sgossner/VCSL) | CC0 |
| Loop Starter | [Freesound Loop Dataset](https://doi.org/10.5281/zenodo.3967852); a text file in the pack names the author of every loop | CC0 and CC BY 3.0 |
| Stem separation | [Demucs](https://github.com/adefossez/demucs) by Meta, exported to ONNX by [StemSplit](https://github.com/StemSplit/demucs-onnx) and run by [rten](https://github.com/robertknight/rten) | MIT |
| Stem separation, lead and backing voices | [karaoke_bs_roformer](https://huggingface.co/anvuew/karaoke_bs_roformer) by anvuew, learned on data by becruily. The network is BS-RoFormer (Lu, Wang, Kong and Hung, 2023); AQUILA's own was written after [Phil Wang's](https://github.com/lucidrains/BS-RoFormer) (MIT) | GPL-3.0 |
| Stem separation, best quality | [Stem Fission](https://huggingface.co/facebook/stem-fission) by Meta (Dunn, Polisi, Qian, Cheng and Yang, 2026), whose first half derives from [PupuM2D](https://github.com/sizigi/PupuM2D). AQUILA's own network was written after [Meta's code](https://github.com/facebookresearch/stem-fission) | MIT |
| Karaoke words by ear | [Whisper](https://github.com/openai/whisper) large-v3-turbo by OpenAI, exported to ONNX by the [ONNX community](https://huggingface.co/onnx-community/whisper-large-v3-turbo_timestamped) and run by [rten](https://github.com/robertknight/rten) | MIT |
| Audio to MIDI | Dettato by [KobiMusic](https://huggingface.co/kobimusic) | Apache-2.0 |
| ML Audio Visualizer | [AudioVisualizer](https://github.com/mtyas/AudioVisualizer) by mtyas | AGPL-3.0-or-later |
| Video | [FFmpeg](https://ffmpeg.org) | GPL |

## Plug-ins by others

They come with every download, just as their authors released them, and are loaded when you use them. Each has its own licence, and the link leads to its source. Thank you to everybody who made them.

Spectral Suite asks its author's site for a newer version by itself when its window first opens, on Mac and Windows. AQUILA has no part in that, and cannot turn it off.

<!-- plug-ins by others: written by packaging/plugins/collect.py -->
| Plug-in | What it is | By | Licence |
| --- | --- | --- | --- |
| [4K EQ 2](https://github.com/dusk-audio/dusk-audio-plugins/tree/4k-eq-2-v1.0.6) 1.0.6 | Four-band console equalizer with two voicings and saturation | Dusk Audio (marc-korte) | GPL-3.0-or-later |
| [Aeolus](https://github.com/Archie3d/aeolus_plugin/tree/v0.3.0) 0.3.0 | A pipe organ with four divisions, built up from harmonics | Arthur Benilov, after Fons Adriaensen | GPL-3.0-or-later AND AGPL-3.0-only AND CC-BY-4.0 AND OFL-1.1 |
| [Airwindows Consolidated](https://github.com/baconpaul/airwin2rack/tree/3117e4a) 2026-12-23 | More than 500 small effects behind one window | Chris Johnson (Airwindows) and Paul Walker | AGPL-3.0-only AND MIT AND OFL-1.1 |
| [BitDOS](https://github.com/astriiddev/BitDOS-VST/tree/1.2) 1.2 | Turns single bits of the sound over, for harsh machines | astriiddev | AGPL-3.0-only AND OFL-1.1 |
| [Chorus Ex Machina](https://github.com/peastman/ChorusExMachina/tree/v1.3) 1.3 | A choir that sings the words you write | Peter Eastman | GPL-3.0-or-later |
| [CloudReverb](https://github.com/xunil-cloud/CloudReverb/tree/v0.5) 0.5 | Huge, endless reverbs and modulated echoes | xunil-cloud (BensonC), after Valdemar Erlingsson | GPL-3.0-only AND AGPL-3.0-only AND MIT AND BSD-3-Clause AND BSD-2-Clause AND OFL-1.1 |
| [crrshrr](https://github.com/erroreyes/crrshrr/tree/alpha) 2024-06-04 | Simple bit crusher | erroreyes | GPL-3.0-or-later |
| [Dexed](https://github.com/asb2m10/dexed/tree/v1.1.1) 1.1.1 | Six-operator FM synthesizer that reads sysex voice banks | Pascal Gauthier, Raph Levien and contributors | GPL-3.0-or-later AND AGPL-3.0-only |
| [dm-Repeat](https://github.com/davemollen/dm-Repeat/tree/v0.1.1) 0.1.1 | Delay with 1 to 24 repeats that can speed up or slow down | Dave Mollen | GPL-3.0-only |
| [dm-Reverb](https://github.com/davemollen/dm-Reverb/tree/v0.1.7) 0.1.7 | Reverb with shimmer, reverse and tails that do not end | Dave Mollen | GPL-3.0-only |
| [dm-SD1](https://github.com/davemollen/dm-SD1/tree/v0.1.1) 0.1.1 | Overdrive pedal | davemollen | GPL-3.0-only |
| [dm-SpaceEcho](https://github.com/davemollen/dm-SpaceEcho/tree/v0.1.7) 0.1.7 | Tape echo for left and right, with a reverb behind it | Dave Mollen | GPL-3.0-only |
| [dm-Stutter](https://github.com/davemollen/dm-Stutter/tree/v0.1.5) 0.1.5 | Repeats short pieces of the sound, by chance or by hand | Dave Mollen | GPL-3.0-only |
| [dm-Vibrato](https://github.com/davemollen/dm-Vibrato/tree/v0.1.0) 0.1.0 | Vibrato with eight wave shapes, or moving by chance | Dave Mollen | GPL-3.0-only |
| [dm-Whammy](https://github.com/davemollen/dm-Whammy/tree/v0.1.1) 0.1.1 | Shifts pitch up or down, with the dry sound beside it | Dave Mollen | GPL-3.0-only |
| [Donald D500](https://github.com/Michi71/Donald_D500/tree/v0.6.6) 0.6.6 | Synthesizer of short attacks and long pads, as of the late eighties | Michi71 | AGPL-3.0-or-later AND MIT AND OFL-1.1 AND Apache-2.0 |
| [Dragonfly Reverb](https://github.com/michaelwillis/dragonfly-reverb/tree/3.2.10) 3.2.10 | Three natural reverbs: hall, room and plate | Michael Willis and Rob van den Berg | GPL-3.0-or-later AND ISC AND BSD-3-Clause AND Bitstream-Vera |
| [DuskVerb 2](https://github.com/dusk-audio/dusk-audio-plugins/tree/duskverb-2-v1.1.0) 1.1.0 | Reverb with rooms, halls, plates, springs and shimmer | Dusk Audio (marc-korte) | GPL-3.0-or-later |
| [Dussek](https://github.com/ccoors/dussek/tree/v0.5.1) 0.5.1 | Grand and upright pianos, harpsichords, harps, all modelled | Christian Friedrich Coors | AGPL-3.0-or-later AND CC-BY-4.0 AND CC-BY-SA-4.0 |
| [Firefly Synth 2](https://github.com/sjoerdvankreel/firefly-synth-2/tree/v2.1.8) 2.1.8 | Semi-modular synthesizer with its own effects | sjoerdvankreel | MIT AND AGPL-3.0-only |
| [FogPad](https://github.com/igorski/fogpad/tree/1.0.3) 1.0.3 | Reverb whose reflections can be frozen, filtered and pitched | igorski | MIT AND BSD-3-Clause |
| [GATE-12](https://github.com/tiagolr/gate12/tree/v1.3.3) 1.3.3 | Draws volume gates in song time with twelve patterns | Tilr (TiagoLr) | GPL-3.0-only AND AGPL-3.0-only AND Ubuntu-font-1.0 |
| [HomeCorrupter](https://github.com/igorski/homecorrupter/tree/1.2.0) 1.2.0 | Lowers the rate, the bits and the speed while it plays | igorski | MIT AND BSD-3-Clause |
| [HyperCut](https://github.com/hexamorphical/hypercut/tree/v0.4) 0.4 | Cuts beats up as they play: stutters, rolls and gates | hexamorphical, eventual-recluse, Remy Muller, Nick Collins | GPL-3.0-only |
| [JC303](https://github.com/midilab/jc303/tree/v0.14.1) 0.14.1 | Acid bass line synthesizer with step sequencer | midilab, after Robin Schmidt | GPL-3.0-only AND AGPL-3.0-only AND MIT AND OFL-1.1 |
| [JS80P](https://github.com/attilammagyar/js80p/tree/v4.1.1) 4.1.1 | Versatile synthesizer that everything in it can modulate | attilammagyar | GPL-3.0-or-later |
| [lamb](https://github.com/magnetophon/lamb-rs/tree/v2.1.0) 2.1.0 | A soft limiter and compressor that looks ahead | Bart Brouns (magnetophon) | AGPL-3.0-only |
| [Maim](https://github.com/ArdenButterfield/Maim/tree/v1.1.1) 1.1.1 | Real MP3 and Opus encoders, broken on purpose | Arden Butterfield (Wildergarden) | GPL-3.0-only |
| [Mango](https://github.com/odoare/Mango/tree/v0.2.3) 0.2.3 | Step sequencer that switches glitch effects on and off | Olivier Doaré (FX-Mechanics) | AGPL-3.0-only |
| [master_me](https://github.com/trummerschlunk/master_me/tree/1.3.1) 1.3.1 | Masters talk, streams and podcasts by itself | Klaus Scheuermann, Filipe Coelho, Bart Brouns and others | GPL-3.0-only |
| [MixCompare](https://github.com/Jun-Murakami/MixCompare/tree/v3.0.10) 3.0.10 | Switches between your mix and other songs to compare them | Jun Murakami | AGPL-3.0-only |
| [Monarch of Tone](https://github.com/tehguitarist/Monarch-of-Tone/tree/v1.4.3) 1.4.3 | Two soft overdrives in a row, each with three clippings | Leigh Pierce (tehguitarist) | AGPL-3.0-only |
| [MONSTR](https://github.com/jd-13/MONSTR-Stereo-Imaging/tree/v2.1.3) 2.1.3 | Multiband stereo width control for up to six bands | Jack Devlin (White Elephant Audio) | GPL-3.0-only AND OFL-1.1 |
| [Multi-Comp](https://github.com/dusk-audio/dusk-audio-plugins/tree/multi-comp-v1.3.11) 1.3.11 | Compressor with seven vintage and modern modes and multiband | Dusk Audio (marc-korte) | GPL-3.0-or-later AND AGPL-3.0-only |
| [Multi-Q](https://github.com/dusk-audio/dusk-audio-plugins/tree/multi-q-v0.10.11) 0.10.11 | Equalizer: clean with dynamic bands, console or tube style | Dusk Audio (marc-korte) | GPL-3.0-or-later AND AGPL-3.0-only |
| [Neuroforge](https://github.com/TimbraSuite/Neuroforge/tree/v0.3.2-beta) 0.3.2-beta | Growling basses for drum and bass and dubstep | TimbraSuite | AGPL-3.0-only AND Apache-2.0 |
| [NIH-plug effects](https://github.com/robbert-vdh/nih-plug/tree/latest-builds) 2026-09-03 | Eight effects: spectral compressor, limiter and glitch | Robbert van der Helm | GPL-3.0-or-later AND ISC |
| [Niner](https://github.com/hyperfocusdsp/niner/tree/v1.0.1) 1.0.1 | Kick drum synthesizer in three layers | hyperfocusdsp | GPL-3.0-or-later AND OFL-1.1 |
| [NoAmp Low Rider DI](https://github.com/tehguitarist/NoAmp-Low-Rider-DI/tree/v1.0.4) 1.0.4 | Bass preamp and DI pedal in three versions | Leigh Pierce (tehguitarist) | AGPL-3.0-only |
| [OB-Xf](https://github.com/surge-synthesizer/OB-Xf/tree/v1.1.2) 1.1.2 | Warm two-oscillator analogue-style polyphonic synthesizer | Vadim Filatov (2DaT) and the Surge Synth Team | GPL-3.0-or-later AND AGPL-3.0-only |
| [Obsidian B7000](https://github.com/tehguitarist/Obsidian-B7000/tree/v1.0.4) 1.0.4 | Bass overdrive with clean blend and four-band equalizer | Leigh Pierce (tehguitarist) | AGPL-3.0-only |
| [Odin 2](https://github.com/TheWaveWarden/odin2/tree/v2.4.2) 2.4.2 | Modular-style synthesizer with three oscillators and filters | TheWaveWarden | GPL-3.0-only |
| [OpenWurli](https://github.com/hal0zer0/openwurli/tree/v0.10.0) 0.10.0 | A reed electric piano, modelled part by part | hal0zer0 (Josh Price) | GPL-3.0-or-later |
| [Overtonium](https://github.com/benjamindehli/overtonium/tree/v1.20.0) 1.20.0 | Additive synthesizer laid out as a mixer of 32 partials | benjamindehli | AGPL-3.0-only |
| [PeakEater](https://github.com/vvvar/PeakEater/tree/v0.8.2) 0.8.2 | A clipper with six curves that shows what it cuts off | Vladyslav Voinov (T-Audio) | GPL-3.0-only |
| [PerceptoMap](https://github.com/hqrrr/PerceptoMap/tree/v0.18.2) 0.18.2 | Shows a sound as the ear hears it, over time | hqrrr | AGPL-3.0-only |
| [QDelay](https://github.com/tiagolr/qdelay/tree/v1.2.3) 1.2.3 | Dual delay with tape, diffusion and pitch modes | Tilr (TiagoLr) | GPL-3.0-only AND AGPL-3.0-only AND Ubuntu-font-1.0 |
| [Rechoir](https://github.com/igorski/rechoir/tree/1.0.0) 1.0.0 | Delay whose repeats sing in harmony with the sound | igorski | MIT AND BSD-3-Clause |
| [REEV-R](https://github.com/tiagolr/reevr/tree/v1.4.0) 1.4.0 | Convolution reverb with drawable time envelope | Tilr (TiagoLr) | GPL-3.0-only AND AGPL-3.0-only AND Ubuntu-font-1.0 |
| [Resonant Grand](https://github.com/cyrcule/ResonantGand/tree/v12.1.0) 12.1.0 | Grand piano computed from its strings and soundboard | cyrcule | MIT |
| [REV-246](https://github.com/tehguitarist/REV-246/tree/plugin-v1.0.3) 1.0.3 | Reverb after an early digital studio unit | tehguitarist | AGPL-3.0-only |
| [RipplerX](https://github.com/tiagolr/ripplerx/tree/v1.5.20) 1.5.20 | Struck strings, bars, plates, drums and tubes, modelled | Tilr (TiagoLr) | GPL-3.0-only AND AGPL-3.0-only |
| [Room Reverb](https://github.com/cvde/RoomReverb/tree/v1.4.1) 1.4.1 | Room and hall reverb with many presets | cvde | GPL-3.0-or-later AND AGPL-3.0-only AND GPL-2.0-or-later AND Apache-2.0 |
| [RS Algorithmic Verb](https://github.com/reillypascal/RSAlgorithmicVerb/tree/v0.5.5) 0.5.5 | Several reverbs of the past in one | reillypascal | GPL-3.0-only AND AGPL-3.0-only |
| [Sirial](https://github.com/tiagolr/sirial/tree/v1.1.1) 1.1.1 | Multi-tap delay with up to sixteen drawn taps | Tilr (TiagoLr) | GPL-3.0-only AND AGPL-3.0-only AND OFL-1.1 |
| [Six Sines](https://github.com/baconpaul/six-sines/tree/v1.2.1) 1.2.1 | Six sine oscillators with audio-rate modulation | Paul Walker and contributors | GPL-3.0-or-later AND AGPL-3.0-only AND MIT AND OFL-1.1 |
| [Spectral Dédé](https://github.com/odoare/SpectralDede/tree/v0.2.1) 0.2.1 | Delays and reverb for the parts of the spectrum you draw | Olivier Doaré (FX-Mechanics) | AGPL-3.0-only |
| [Spectral Suite](https://github.com/AndrewReeman/SpectralSuite/tree/v2.3.1) 2.3.1 | Seven effects that work on the spectrum of the sound | Andrew Reeman (Stepwise) | AGPL-3.0-only |
| [Spectrum Analyzer](https://github.com/dusk-audio/dusk-audio-plugins/tree/spectrum-analyzer-v1.0.2) 1.0.2 | Shows spectrum, loudness, true peak and stereo correlation | Dusk Audio (marc-korte) | GPL-3.0-or-later AND AGPL-3.0-only |
| [Stairwell to Heaven](https://github.com/odoare/StairwellToHeaven/tree/v0.1.3) 0.1.3 | Reverb with five rooms, from a small one to a rising hall | Olivier Doaré (FX-Mechanics) | AGPL-3.0-only |
| [Sunset Circuits](https://github.com/dusk-audio/dusk-audio-plugins/tree/sunset-circuits-v1.1.0) 1.1.0 | Synthesizer with six vintage circuits, from poly to FM | Dusk Audio (marc-korte) | GPL-3.0-or-later |
| [Surge XT](https://github.com/surge-synthesizer/surge/tree/v1.4.1) 1.4.1 | Hybrid synthesizer with many oscillators, and its effects | Claes Johanson and the Surge Synth Team | GPL-3.0-or-later AND AGPL-3.0-only |
| [Tape Echo 2](https://github.com/dusk-audio/dusk-audio-plugins/tree/tape-echo-2-v1.1.0) 1.1.0 | Tape echo with three heads and a spring reverb | Dusk Audio (marc-korte) | GPL-3.0-or-later |
| [TapeMachine 2](https://github.com/dusk-audio/dusk-audio-plugins/tree/tapemachine-2-v1.0.14) 1.0.14 | Two studio tape machines with four tapes and several speeds | Dusk Audio (marc-korte) | GPL-3.0-or-later |
| [TetraOP](https://github.com/tiagolr/tetraop/tree/v1.0.4) 1.0.4 | Four wavetable operators that modulate each other | Tilr (TiagoLr) | GPL-3.0-only AND AGPL-3.0-only |
| [Tommy](https://github.com/tehguitarist/Tommy/tree/v1.4.3) 1.4.3 | Mild overdrive that keeps the guitar's own tone | Leigh Pierce (tehguitarist) | AGPL-3.0-only |
| [Ultramaster KR-106](https://github.com/kayrockscreenprinting/ultramaster_kr106/tree/v2.5.13) 2.5.13 | Six-voice polyphonic synth with arpeggiator and chorus | Karl LaRocca (Kayrock) and David Mansfield | GPL-3.0-only AND AGPL-3.0-only |
| [Unracked](https://github.com/stevelittlefish/unracked-vst/tree/v1.0.3) 1.0.3 | Grains, macro oscillators and resonant body modules | Little Fish Audio (Stephen Brown), after Émilie Gillet | GPL-3.0-or-later |
| [Unravel](https://github.com/themightyzq/unravel-vst/tree/v1.7.0) 1.7.0 | Parts the tones of a sound from its noise | themightyzq | GPL-3.0-or-later AND AGPL-3.0-only AND OFL-1.1 AND CC0-1.0 |
| [Unsampled Piano](https://github.com/mgth/unsampled-piano/tree/v0.2.1) 0.2.1 | Piano whose every note is computed, none sampled | mgth | GPL-3.0-or-later |
| [Valentine](https://github.com/tote-bag-labs/valentine/tree/v1.0.1) 1.0.1 | A compressor for making things loud and dirty | Jose Diaz Rohena (Tote Bag Labs) | GPL-3.0-only |
| [Vitalium Verb](https://github.com/BillyDM/vitalium-verb/tree/v1.3.0) 1.3.0 | Lush, light reverb ported from a wavetable synthesizer | Billy Messenger, after the reverb by Matt Tytel | GPL-3.0-only AND ISC AND MIT AND OFL-1.1 AND Apache-2.0 |
| [WetChorus](https://github.com/yonie/WetChorus/tree/v1.1.1) 1.1.1 | Chorus and vibrato after a guitar amplifier of the 1970s | Ronald Klarenbeek (Yonie) | MIT AND BSD-3-Clause |
| [WetDelay](https://github.com/yonie/WetDelay/tree/v1.4.1) 1.4.1 | Simple delay with the grain of early digital units | Ronald Klarenbeek (Yonie) | MIT AND BSD-3-Clause |
| [WetReverb](https://github.com/yonie/WetReverb/tree/v1.3.1) 1.3.1 | Reverb with five programs, from vocals to endless space | Ronald Klarenbeek (Yonie) | MIT AND BSD-3-Clause |
| [YSFX](https://github.com/JoepVanlier/ysfx/tree/v0.0.47) 0.0.47 | Plays effects and instruments written as JSFX scripts | Jean Pierre Cimalando and Joep Vanlier | AGPL-3.0-only |
| [ZamAudio plug-ins](https://github.com/zamaudio/zam-plugins/tree/4.5) 4.5 | Nineteen direct compressors, equalizers, delays and reverb | Damien Zammit | GPL-2.0-or-later AND GPL-3.0-or-later AND ISC |
| [ÆLAPSE](https://github.com/smiarx/aelapse/tree/v1.0.1) 1.0.1 | A tape delay into a spring reverb | smiarx (S-audio) | GPL-3.0-only |
<!-- end of the plug-ins by others -->

## Materials without a documented origin

These came with ML Studio 1.2. The files we received do not say who made them or under which license. We keep them, we say so here, and we take out any of them if its owner asks.

| Material | Where it is | What we know |
| --- | --- | --- |
| 39 pictures of synthesizers in ML Arcade | `crates/os-app/assets/arcade` | From SWTD Audio's public catalogue; the plug-ins have open licenses, the pictures are not mentioned |
| 17 pictures of the Original mixer | `crates/os-app/assets/original-mixer` | Nothing |
| Photos of a drum kit, a guitar and a synth | `crates/os-app/assets/arranger` | Nothing |
| Pictures of the players in the Arranger, the ML Vocoder panel and the ML Aero background | `players.png`, `face.png`, `fl_aero.png` | Made with an image generator, by the data inside the files; not by whom |
| Four pictures of the 12-bit sampler | `plugins/lemon-chop/src/sampler12/editor` | Nothing |
| Pictures of four mixing desks | `crates/os-app/assets/analog-console/desk-atlas.png` | Nothing |
| 17 captures of mixing desks and of a tape machine | `crates/os-app/assets/console-captures` | Nothing |
| Preview of ML Patch | `crates/os-app/assets/plugin-picker/ml-patch.png` | Probably drawn by the program itself |
| 5,785 MIDI phrases | `crates/os-app/assets/arranger-midi.zip` | Nothing |
| An icon that the program does not use | `plugins/ml-drums/assets/icon_64_rgba.bin` | Nothing |
| `kyoto10sec.wav` embedded in Maim | Included plug-in `maim` (`assets/kyoto10sec.wav`) | Origin and author not stated in the repository; kept as shipped by Maim |
| `Trek.ttf` (1994) embedded in OB-Xf | Included plug-in `ob-xf` (`assets/binary/Trek.ttf`) | Generated by Fontographer 3.5; no author or licence stated in the font |
| `Hall Quad.flac` embedded in REEV-R | Included plug-in `reevr` (`resources/impulses/Hall Quad.flac`) | Added by Tilr in commit `a663931` without separate attribution |
| 14 mallet samples embedded in RipplerX | Included plug-in `ripplerx` (`resources/`) | Added by Tilr without separate origin or terms |
| 284 short vocal clips embedded in Chorus Ex Machina | Included plug-in `chorus-ex-machina` (`chorus/src/consonants`, `resonance`) | Added by Peter Eastman without separate origin or terms |
| 32 SynprezFM banks embedded in Dexed | Included plug-in `dexed` (`assets/builtin_pgm.zip`) | Collected by Jean-Marc Desprez (credits Dave Benson, Frank Carvalho, Tim Conrardy, Jack Deckard, Chris Dodunski, Tim Garrett, Hitaye, Stephan Ibsen, Christian Jezreel, Narfman, Godric Wilkie); no separate terms stated |
| Impulse and HRTF tables in ZamVerb and ZamHeadX2 | Included plug-in `zam-plugins` | Committed directly by Damien Zammit without separate attribution |

## Research and open formats

The turning sound of ML Orbit and the headphone version of the immersive mix use the head model of C. P. Brown and R. O. Duda, *A Structural Model for Binaural Sound Synthesis*, IEEE Transactions on Speech and Audio Processing 6 (1998). Loudness and the immersive master follow the open recommendations ITU-R BS.1770, BS.2076 and BS.2088.

These effects were written for AQUILA after published work: ML Bus Comp after D. Giannoulis, M. Massberg and J. D. Reiss, *Digital Dynamic Range Compressor Design*, JAES 60 (2012); the curves of ML Saturator after J. D. Parker, V. Zavalishin and E. Le Bivic, *Reducing the Aliasing of Nonlinear Waveshaping Using Continuous-Time Convolution*, DAFx-16; ML Low End after E. Larsen and R. M. Aarts, *Audio Bandwidth Extension* (2004); ML Width after R. Orban, *A Rational Technique for Synthesizing Pseudo-Stereo from Monophonic Sources*, JAES 18 (1970); ML Rotor after J. O. Smith, S. Serafin, J. Abel and D. Berners, *Doppler Simulation and the Leslie*, DAFx-02. No code was taken from anyone for them. ML Denoise follows the noise by its lowest moments after R. Martin, *Noise Power Spectral Density Estimation Based on Optimal Smoothing and Minimum Statistics*, IEEE TSAP 9 (2001), and makes its filter of minimum phase through the cepstrum after A. V. Oppenheim and R. W. Schafer, *Discrete-Time Signal Processing*. ML Pedals bends with the same curves as ML Saturator; its tuner is after P. McLeod and G. Wyvill, *A Smarter Way to Find Pitch*, ICMC 2005, and its room after J.-M. Jot and A. Chaigne, *Digital Delay Networks for Designing Artificial Reverberators*, AES 90 (1991). ML Vocal Rider, ML Air, ML Breath and ML Doubler are original AQUILA Rust DSP implementations written for this project (standard RMS ballistics, RBJ shelving/peaking biquads, 4× Kaiser-windowed FIR oversampling, split-band energy ratio detection, and Hann-windowed dual-head delay pitch shifting).

AQUILA's six synthesized instruments follow published work too, and hold no code and no recording by others:

- **All six**: E. Brandt, *Hard Sync Without Aliasing*, ICMC 2001; F. Esqueda, S. Bilbao and V. Välimäki, *Aliasing Reduction in Clipped Signals*, IEEE Transactions on Signal Processing (2016); R. A. Valenzuela and A. G. Constantinides, *Digital Signal Processing Schemes for Efficient Interpolation and Decimation*, IEE Proceedings G (1983).
- **ML Analog**: A. Huovilainen, *Non-Linear Digital Implementation of the Moog Ladder Filter*, DAFx-04; V. Zavalishin, *The Art of VA Filter Design* (2012).
- **ML Keys**: T. Shear and M. Wright, *The Electromagnetically Sustained Rhodes Piano*, NIME 2011; M. Muenster, F. Pfeifle, T. Weinrich and M. Keil, *Nonlinearities and Self-Organization in the Sound Production of the Rhodes Piano*, JASA (2014); L. Gabrielli, S. Cantarini, P. Castellini and S. Squartini, *The Rhodes Electric Piano: Analysis and Simulation of the Inharmonic Overtones*, JASA (2020); L. Gabrielli, V. Välimäki, H. Penttinen, S. Squartini and S. Bilbao, *A Digital Waveguide-Based Approach for Clavinet Modeling and Synthesis*, EURASIP Journal on Advances in Signal Processing (2013).
- **ML Organ**: J. Pekonen, T. Pihlajamäki and V. Välimäki, *Computationally Efficient Hammond Organ Synthesis*, DAFx-11; K. J. Werner, W. R. Dunkel and F. G. Germain, *A Computational Model of the Hammond Organ Vibrato/Chorus Using Wave Digital Filters*, DAFx-16; J.-M. Jot and A. Chaigne, *Digital Delay Networks for Designing Artificial Reverberators*, AES Convention 90 (1991).
- **ML Pluck**: D. A. Jaffe and J. O. Smith, *Extensions of the Karplus-Strong Plucked-String Algorithm*, Computer Music Journal (1983); M. Karjalainen, V. Välimäki and T. Tolonen, *Plucked-String Models: From the Karplus-Strong Algorithm to Digital Waveguides and Beyond*, Computer Music Journal (1998); J. Rauhala and V. Välimäki, *Tunable Dispersion Filter Design for Piano Synthesis*, IEEE Signal Processing Letters (2006); J. R. Pierce and S. A. Van Duyne, *A Passive Nonlinear Digital Filter Design Which Facilitates Physics-Based Sound Synthesis of Highly Nonlinear Musical Instruments*, JASA (1997).
- **ML Mallet**: N. H. Fletcher and T. D. Rossing, *The Physics of Musical Instruments* (1998); I. Bork, *Practical Tuning of Xylophone Bars and Resonators*, Applied Acoustics (1995); A. Chaigne and V. Doutaut, *Numerical Simulations of Xylophones*, JASA (1997); W. A. Sethares, *Tuning, Timbre, Spectrum, Scale* (1998); M. V. Mathews and J. O. Smith, *Methods for Synthesizing Very High Q Parametrically Well Behaved Two Pole Filters*, SMAC-03.
- **ML Drum Synth**: K. J. Werner, J. S. Abel and J. O. Smith, *A Physically-Informed, Circuit-Bendable, Digital Model of the Roland TR-808 Bass Drum Circuit*, DAFx-14, and their studies of the same machine's cymbal and cowbell (2014); P. R. Cook, *Physically Informed Sonic Modeling (PhISM): Synthesis of Percussive Sounds*, Computer Music Journal (1997).

## AQ Suite

The AQ Suite (`plugins/aq-dsp`, `plugins/aq-ui`, `plugins/aq-suite` and the `plugins/aq-*` wrapper crates) is original AQUILA Rust work written for this project: the shared DSP toolkit, the Logic-style interface and chrome, the host wrappers, and every AQ instrument and effect. Most AQ instruments are modelled or synthesized in code (modal and inharmonic strings, waveguide strings and pickups, layered tape-style voices, additive and noise components, band-limited code-generated wavetables, virtual-analog and FM oscillators and circuit-modelled filters, modal electric-piano/toy-piano/music-box tines, and a polyphonic chord generator); they hold no third-party code, impulse responses, wavetables or presets. AQ Studio Drums, AQ Brass, AQ Reed, AQ World Winds, AQ Bowed, AQ World Plucks, AQ Percussion, AQ Orchestral Perc and, in part, AQ Atmos and AQ Granular play recordings, listed under [Sounds, phrases and fonts](#sounds-phrases-and-fonts). Factory presets are original settings of AQ's own parameters, and the picker artwork is rendered by AQUILA's own AQ shot renderer. Published acoustics and DSP literature that informed the models is cited in `plugins/aq-suite/FONTI.md`, `plugins/aq-dsp/README.md` and the AQ crate documentation. Everything in the AQ Suite is distributed under GPL-3.0-or-later, like the rest of AQUILA.

## Code libraries

Every library compiled into AQUILA is in the [third-party notices](THIRD-PARTY-NOTICES.txt) with its license.

The Windows installer is made with [Inno Setup](https://jrsoftware.org/isinfo.php) by Jordan Russell and Martijn Laan.

Linux AppImages are made with [appimagetool](https://github.com/AppImage/appimagetool) and [type2-runtime](https://github.com/AppImage/type2-runtime) (MIT license; the static runtime includes musl, libfuse LGPL-2.1, squashfuse, libzstd, and zlib). Linux Flatpaks are made with [Flatpak](https://flatpak.org) (LGPL-2.1-or-later) and run on the [Freedesktop runtime](https://gitlab.com/freedesktop-sdk/freedesktop-sdk), which each desktop fetches from Flathub: no part of either is in AQUILA's file.

The vocal chains are AQUILA's own settings for a style, levelled by measurement. The singers' names only help the search: no artist has approved them or taken part.
