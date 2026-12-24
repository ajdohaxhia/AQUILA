# Credits

AQUILA is built on other people's work. This page lists what it uses, including the materials whose origin we could not trace.

**Is something here yours?** If you want a different credit, or want it taken out, [open an issue](https://github.com/ajdohaxhia/AQUILA/issues) and we will do it.

## The programs AQUILA comes from

| Program | By | What AQUILA takes from it | License |
| --- | --- | --- | --- |
| [Lemon Studio](https://github.com/ItsAlphaNeon/Lemon-Studio) | ItsAlphaNeon and contributors | The program it started from | GPL-3.0-or-later |
| ML Studio | Michael Lane and contributors | The version AQUILA continues, up to ML Studio 1.2 | GPL-3.0-or-later |
| [Gridline Plasma](https://github.com/lolitemaultes/Gridline) | lolitemaultes | The synthesizer behind ML Plasma | GPL-3.0-only |
| [SoundCraft](https://github.com/storytold/soundcraft) | ArtCraft Team and the SoundCraft contributors | AAF import, room tone, the audio clip check, speaker layouts and panning, and the AAF session used in tests | MIT or Apache-2.0; the AAF reader is MIT |

## Sounds, phrases and fonts

| Material | Where it is | From | License |
| --- | --- | --- | --- |
| Drum kit samples | `plugins/ml-drums/resources/default_samples` | Made by slammer for Autokit (REXIST) | GPL-3.0 |
| Groove phrases | `crates/os-app/assets/arranger` (MIDI files and `rhythm-library.zip`) | [Groove MIDI Dataset](https://magenta.tensorflow.org/datasets/groove) by Google, and Starter Grooves by ML Studio | CC BY 4.0 for the dataset, excerpted and remapped |
| Drummer and guitar sounds | `plugins/ml-pure-player/arranger` | Naked Drums (Wilkinson Audio), Virtuosity Drums (Versilian Studios and Karoryfer), Big Rusty Drums (Karoryfer), and the guitar bank named in the notices | See the notices |
| S950 and SP-1200 libraries | `plugins/lemon-chop/src/sampler12/editor` | Akai factory disks recovered by Rutger Verberkmoes; SP-1200 disks supplied to ML Studio | With permission, see the notices |
| TIME-12 1.2.3 | `crates/os-app/assets/time12` | Tilr; the Windows build has ML Studio's display change | GPL-3.0 |
| FluidSynth test files and Vintage Dreams Waves | `plugins/ml-pure-player/vendor/fluidsynth` | FluidSynth; Ian Wilson | LGPL-2.1-or-later; freeware, unmodified |
| Noto Sans CJK | `crates/os-ui/fonts/NotoCJK` | Adobe and Google | SIL Open Font License 1.1 |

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
| Preview of ML Patch | `crates/os-app/assets/plugin-picker/ml-patch.png` | Probably drawn by the program itself |
| 5,785 MIDI phrases | `crates/os-app/assets/arranger-midi.zip` | Nothing |
| An icon that the program does not use | `plugins/ml-drums/assets/icon_64_rgba.bin` | Nothing |

## Research and open formats

The turning sound of ML Orbit and the headphone version of the immersive mix use the head model of C. P. Brown and R. O. Duda, *A Structural Model for Binaural Sound Synthesis*, IEEE Transactions on Speech and Audio Processing 6 (1998). Loudness and the immersive master follow the open recommendations ITU-R BS.1770, BS.2076 and BS.2088.

## Code libraries

Every library compiled into AQUILA is in the [third-party notices](THIRD-PARTY-NOTICES.txt) with its license.

The vocal chains are AQUILA's own settings for a style, levelled by measurement. The singers' names only help the search: no artist has approved them or taken part.
