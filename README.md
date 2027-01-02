<p align="center">
  <img src="docs/assets/aquila/logo.png" width="128" alt="AQUILA logo">
</p>

<h1 align="center">AQUILA</h1>

<p align="center">English · <a href="README.it.md">Italiano</a></p>

<p align="center">
  A free, open-source music studio for macOS, Windows and Linux.<br>
  Write, record, mix and master in one window.
</p>

<p align="center">
  <a href="#download">Download</a> ·
  <a href="#new-in-this-version">What's new</a> ·
  <a href="#features">Features</a> ·
  <a href="#built-in-instruments-and-effects">Instruments and effects</a> ·
  <a href="#building-from-source">Building</a> ·
  <a href="#keyboard-shortcuts">Shortcuts</a> ·
  <a href="#credits-and-license">Credits</a>
</p>

<p align="center">
  <a href="https://ko-fi.com/adelajdo"><img src="docs/assets/aquila/ko-fi.png" height="44" alt="Support AQUILA on Ko-fi"></a>
</p>

![A song in AQUILA: tracks and regions, the inspector with the voice's channel strip, and the bar with playback and tempo](docs/assets/aquila/arrangement.png)

AQUILA is a digital audio workstation written in Rust. You sketch ideas as patterns in the step sequencer and the piano roll, arrange them with audio and automation, record and comp takes, then mix and master. Every instrument and effect is included.

> **Status:** pre-release. AQUILA is usable for real work, but keep backups and work on copies of important projects, especially when moving them between AQUILA, Lemon Studio, ML Studio and FL Studio.

## Download

Ready-made builds for every platform are on the [releases page](https://github.com/ajdohaxhia/AQUILA/releases):

| Platform | File |
| --- | --- |
| Windows 10/11, x86-64 | `AQUILA-<version>-windows-x86_64-setup.exe` to install, or the `.zip` without installing |
| macOS, Apple silicon | `AQUILA-<version>-macos-arm64.zip` |
| macOS, Intel | `AQUILA-<version>-macos-x86_64.zip` |
| Linux, x86-64 | `AQUILA-<version>-linux-x86_64.tar.gz` |

Each release lists `SHA256SUMS.txt` to check the downloads. The builds are not code-signed: on macOS open AQUILA once, then choose "Open Anyway" in System Settings ▸ Privacy & Security; on Windows choose "More info ▸ Run anyway" if SmartScreen warns.

On macOS you can also sign a build locally with an ad hoc signature:

```sh
codesign --force --deep --sign - "/Applications/AQUILA.app"
```

This lets you test builds without a Developer ID certificate. It does not replace the signing and notarization needed to distribute without warnings.

AQUILA does not update itself. **Help ▸ Updates** opens the releases page, where new versions are published.

<a href="https://ko-fi.com/adelajdo"><img src="docs/assets/aquila/support.png" alt="Support AQUILA: leave a tip on Ko-fi"></a>

Tips pay for the tools AQUILA is developed with. They go to AQUILA's development, not to the authors of ML Studio and Lemon Studio.

## New in this version

Highlights in **AQUILA 2027.1.1.5** (see the full notes in **Help ▸ Change log** or on the [releases page](https://github.com/ajdohaxhia/AQUILA/releases/tag/aquila-v2027.1.1.5)):

- **Four new vocal plug-ins** in a modern obsidian panel style: **ML Vocal Rider** (zero-latency pre-compression level rider with floor relaxation), **ML Air** (high shelf, 4× oversampled harmonic exciter, warmth and dynamic harshness smoothing), **ML Breath** (4 ms look-ahead split-band breath reducer with export-safe Listen mode) and **ML Doubler** (2- or 4-voice micro-pitch ADT spreader with an anchored center lead).
- **Upgraded vocal chains (57/57 + 8 flagship):** added eight **Studio Lead** chains under Vocals (*Pop Radio Ready*, *Rap Crisp & Tight*, *R&B Velvet Silk*, *Trap Wide & Airy*, *Intimate Acoustic*, *Rock Forward Grit*, *Podcast Broadcast* and *Huge Wide Hook*), upgraded every existing vocal chain to use the new processors, and picking or dragging another preset chain onto the same Mixer insert now replaces the previous one in a single Undo step.
- **Trim automation & Studio Mixer:** **Trim** mode under *Record ▸ Automation recording ▸ Automation mode* offsets existing curves without rewriting their shape; in Studio mode, the Mixer header adds **Single / Tracks / All** views, **Audio / Inst / Bus** filters, **Sends on Faders** (amber faders, overflow menu on narrow screens) while Console keeps its classic layout.
- **Studio workflow & Piano Roll clarity:** plain Play starts at once without count-in, **Shortcut profile** lets you choose *Logic Pro* or *FL Studio* keys, repeated patterns share a colour across tracks, and the Piano Roll centres notes on open, matches pattern colour and shows `(×N)` for shared clips.
- **Recording, Comping & Remote:** Comp keeps hearing the previous take by default and adds crossfades (off/1/3/10/30 ms), *Unpack take lanes to tracks* and *Flatten comp to new track*; Remote maps vocal sliders to real processors with real arm, monitor, undo-take and record-again controls.
- **Quality-of-life & stability:** the first loop dropped into a fresh song detects tempo and key asynchronously in one Undo step; slow plug-ins draw a *Loading…* frame and warm-up stays capped at 2 s; automation clips add *Move to its own track* and *Attach to clip track*; *New track* adds *Empty track*; Missing plugins shows the minimum macOS version required; non-blocking Linux keep-awake hold (PR #6).
- **78 free plug-ins by others** come bundled alongside AQUILA's own instruments and effects (synthesizers, computed pianos, reverbs, compressors, guitar tools), plus **Karaoke with Autotune**, **ML Pedals**, **ML Reference** and **Split song**.

<p>
  <img src="docs/assets/aquila/karaoke.png" width="49%" alt="Karaoke: the notes to sing, the voice that meets them and the words">
  <img src="docs/assets/aquila/pedals.png" width="49%" alt="ML Pedals: an amplifier, a cabinet and seven pedals">
</p>

## Features

### Compose

- **Step sequencer** with per-channel swing, loop lengths, groups, channel stacks (one pattern playing several instruments) and colours.
- **Piano roll** with ghost notes, scales and harmony helpers, chord progressions, strum, arpeggiator, quantize, legato and chop tools, note properties and slide notes.
- **Arranger**: a drummer, a bass player, keys, a synth and a guitar that follow your song's chords and rhythm, and write notes you can edit.
- **Score editor** with MusicXML import.
- **MPE** for expressive controllers: per-note pitch, pressure and timbre reach plug-ins that support it.
- **Typing keyboard** (Ctrl+T) to play instruments from the computer keyboard.

<p>
  <img src="docs/assets/aquila/piano-roll.png" width="49%" alt="The piano roll with a chord progression and its velocities">
  <img src="docs/assets/aquila/step-sequencer.png" width="49%" alt="The step sequencer playing a drum pattern">
</p>

### Arrange

- **Arrangement** for patterns, audio clips and automation clips, with snapping to clip edges and markers, song sections, take lanes and track folders.
- **Automation** clips with curves and LFOs (plus **Move to its own track** / **Attach to clip track**), **Trim** automation recording mode beside Touch and Latch, and peak and formula controllers that drive any parameter from audio or expressions.
- **Clip effects and styles** that belong to a single audio clip rather than a whole track.
- **Performance mode**: launch the arrangement's clips live from a grid, from MIDI or the computer keyboard.
- **Track freeze and bounce** to free CPU, with unfreeze kept one click away.

### Record and edit audio

- **Mixer input recording** into the arrangement, with take lanes and **comping** (hearing the previous take by default, configurable crossfades, unpacking take lanes to tracks and flattening a comp) to build the best take from several passes.
- **Time stretching and audio warping** to fit loops and recordings to the project tempo.
- **Tesla audio editor** for detailed editing: fades, gain, time stretch and pitch shift, and repair of clipping, clicks, noise and reverb.
- **Karaoke**: sing over any song with the singer taken out, words in time (`.lrc` or pasted) and your voice in tune as you sing.
- **Vocal tools**: vocal tuning, vocal alignment, and **stem separation** on your computer, without Python (the model is a download of 136 or 166 MB).
- **ARA** support for plugins such as Melodyne that edit audio directly in the project.

### Mix and master

![The mixer under the arrangement, with channel strips, sends and meters](docs/assets/aquila/mixer.png)

- **Mixer** with buses, sends, sidechains, track routing and a quick sidechain helper. In Studio mode, the header adds **Single / Tracks / All** views, **Audio / Inst / Bus** filters and **Sends on Faders**.
- **Channel strips** on every insert: low cut, gate, drive, EQ, compressor and de-esser.
- **Effect chains**: 165 for voices (including 8 flagship Studio Lead chains), drums, basses, guitars, instruments, mixes and masters, and your own. Picking another preset chain on the same insert replaces the previous one in one Undo step. A slot can hold a whole chain in a container with its own wet/dry.
- **Immersive mix** with an ADM BWF master and a version for headphones.
- **Mix Assistant** for gain staging and a first balance, and **Master Assistant** for guided mastering.
- **Mix Lens** finds where two tracks, such as kick and bass, fight in the same low band at the same time, lets you hear that band, compares before and after at matched loudness, and applies a sidechained **Spectral Duck** in one Undo step.
- **Multi-core mixing**: tracks and instruments render on several cores, sample for sample the same as on one. Silent effects stop using the CPU.
- **Plug-in delay compensation**, plug-in sandboxing (a crashing plug-in is stopped, not the studio), and per-plug-in CPU monitoring.
- **Third-party plug-ins**: VST3, VST2 and CLAP instruments and effects, Audio Units on macOS and 32-bit VST2 on Windows via a separate helper, scanned into a searchable picker with previews and favourites.

### Work your way

- **Browser** with sample folders, tags, favourites, waveform inspection, live sample preview and a free Starter Pack download.
- **Themes and looks**: Studio is the look you see here; Console and ML Studio's looks are one choice away, with a theme editor, custom mixer skins and adjustable toolbars and menus.
- **Ten interface languages**: English, French, Spanish, German, Portuguese, Italian, Korean, Japanese, Simplified Chinese and Russian.
- **Customizable controls**: rebind mouse and keyboard actions and reorganize menus.
- **Live collaboration**: one person hosts from their running AQUILA and others join over the network to edit the same project together. No account or server is needed.
- **Control from outside (optional)**: a local MCP connection lets a compatible AI assistant operate AQUILA through commands you can undo, and a JSON-RPC control plane does the same for scripts. Both are off at every launch.
- **In-app user guide and change log** under the Help menu.

### Projects and files

- AQUILA saves **`.lmn` projects**: the FL Studio project format with AQUILA's own settings stored alongside.
- It opens `.lmn`, Lemon Studio `.lemon`, ML Studio `.mls` and FL Studio `.flp` projects (FL 10 and later), plus zipped projects with their samples.
- It imports Ableton Live sets, Pro Tools sessions, AAF, LMMS, MusicXML, MIDI and REX loops.
- It exports WAV, FLAC, MP3 and Ogg Vorbis, stems per mixer track, and MIDI.
- Autosave and overwrite backups, project templates, and a data folder per project for its recordings and renders.

### Privacy

AQUILA contacts no one on its own. It has no telemetry and no automatic update check, and it never talks to ML Studio's server. Downloads and live collaboration start when you ask for them.

## Built-in instruments and effects

Every AQUILA install includes these, with no extra downloads.

**Instruments**

| Plug-in | What it is |
| --- | --- |
| ML Sampler | Sample playback with envelopes, LFOs, filters, stretching and disk streaming |
| ML Chop | Sample chopper with cues, pads and stems |
| ML 12 Bit | Drum kit and slicer with the sound of the SP-1200 and the S950, and their factory sounds |
| ML Drums | Drum machine with a kit of 16 sounds |
| ML Pure Player | SoundFont player on the FluidSynth engine |
| ML Analog | Virtual analogue polysynth: two oscillators, a ladder filter, unison, chorus |
| ML Keys | Three electric pianos: rods, reeds and struck strings |
| ML Organ | Tone wheels, nine drawbars, percussion and a turning speaker |
| ML Pluck | Plucked strings: guitars, basses, harp, lute, koto, banjo |
| ML Mallet | Struck bars, tongues, bells, bowls, gongs and a steel pan |
| ML Drum Synth | Drum machine whose twelve sounds are made as you play |
| ML Trio | Three-oscillator subtractive synth |
| ML Citrus | Six-operator FM synth |
| ML Plasma | Wavetable synth, adapted from Gridline Plasma |
| ML Wave | Sample-based synth |
| ML Ambient | Synth for pads and textures |
| ML Arcade | A home for SWTD Audio's 39 free synths, once you have installed them |
| Smith | Additive synth that also plays Ogun patches from FL projects |
| Lemon Slicer | Beat slicer that writes its slices into a pattern |
| Lemon Drum Sampler | Multi-pad drum sampler that opens FPC channels from FL projects |
| Lemon SoundFont Player | SoundFont 2 instrument with Classic and Modern playback |
| ML MIDI Out | Sends its notes to a hardware or software MIDI port |

**Effects**

| Category | Plug-ins |
| --- | --- |
| Channel strips | ML Vocals, ML Guitars, ML Drum Mix |
| EQ and filters | ML EQ (with dynamic EQ and analyzer), ML Air (shelf, 4× exciter, warmth, smoothing), ML Filter, Lemon Filter, ML Spacer, ML Low End (octave and harmonics for basses), ML Split (multiband crossover) |
| Dynamics | ML Vocal Rider (zero-latency level rider), ML Breath (look-ahead breath reducer), ML Denoise (noise suppressor), ML Gate (with side chain), ML Bus Comp, ML 11766 (FET), ML LA2AA (optical), ML Press, ML Limiter, ML OTT, ML Transient Processor, ML Soft Clipper, ML De-Esser, Spectral Duck |
| Space | ML Reverb, ML Hall, ML Space (impulse responses), ML Delay, ML Multiband Delay, ML Orbit (8D) |
| Modulation | ML Doubler (2/4-voice micro-pitch ADT), ML Chorus, ML Rotor (turning speaker), Lemon Flanger, Lemon Phaser, ML Vocoder, Lemon Vocoder, ML Time Shaper, ML Riser |
| Distortion | ML Pedals (guitar and bass rig), ML Tape, ML Saturator, ML Fast Distortion, ML Amp (captures), ML Waveshaper, ML 12 Bit FX |
| Pitch | ML Vocal Tune, ML Pitch Shift, ML Frequency Shift |
| Stereo and utility | ML Patch (effects joined freely), ML Width (wide, and the same in mono), ML Stereo Enhancer, ML Stereo Shaper, ML Balance, ML Gain, ML Phase, Lemon Peak Controller, Lemon Formula Controller |
| Listening and editing | ML Meter, ML Reference (A/B against a reference song), Lemon Drop (spectrum and waveform view), ML Tesla (audio editor), ML Video Player |
| Mastering | Master Assistant |

### By others

When built with `packaging/plugins/plugins.json`, AQUILA also packs 78 free, open-source CLAP and VST3 plug-in projects beside the program, 76 on Intel Macs and 71 on Linux (synthesizers, pianos, organs, reverbs, delays, compressors, equalizers, distortion pedals, spectral and utility effects). Each sits packed until first use, then unpacks into your profile; any copy you installed yourself takes precedence. Every maker, source address and licence is listed in [CREDITS.md](CREDITS.md).

## System requirements

- **Windows** 10 or 11, x86-64. ASIO and WASAPI audio.
- **macOS** 12 or later, Apple silicon or Intel. Core Audio.
- **Linux** x86-64 with glibc 2.39 or newer (Ubuntu 24.04, Debian 13, Fedora 40 or later) and ALSA, PipeWire or PulseAudio.
- A 64-bit CPU with several cores benefits from multi-core mixing. 8 GB of RAM is a comfortable minimum for larger projects.

## Building from source

### Prerequisites

- Rust stable (install with [rustup](https://rustup.rs)).
- CMake, a C/C++ compiler and Python 3. On macOS: the Xcode command line tools. On Windows: Visual Studio Build Tools.
- The platform packages listed in the [Lemon Studio build guide](https://github.com/ItsAlphaNeon/Lemon-Studio#getting-started) (for Linux: ALSA, JACK and X11 development packages).

### Build and run

Clone into a folder whose path contains **no spaces**. The ML Plasma native build requires source and build paths without spaces.

```bash
git clone https://github.com/ajdohaxhia/AQUILA.git aquila
cd aquila
PYTHON=python3 cargo run --release -p lemonstudio
```

On macOS, if your selected Xcode lives in a folder whose path has spaces (for example on an external drive named `My Drive`), point the build at the Command Line Tools instead: prefix the command with `DEVELOPER_DIR=/Library/Developer/CommandLineTools`.

To install the binary in Cargo’s `bin` directory, run `cargo install --path crates/lemonstudio --locked`.

The first build compiles the ML Plasma engine natively. Before it starts, it checks for **20 GiB of free disk space** on the drive that holds the build folder. To build on another drive, set `CARGO_TARGET_DIR` to a folder there (again with no spaces in its path).

### Packaging

- **macOS app bundle:** `cargo run -p bundle-app` builds `AQUILA.app` with the AQUILA icon; add `-- --install` to copy it to `~/Applications`.
- **Windows installer:** `packaging/windows/LemonStudio.nsi` (NSIS).
- **GitHub release after a green CI.** Run **CI** on `michael-lane` with a `release_version` to queue a release on GitHub. The release gate runs `packaging/release-when-green.sh` only after that CI succeeds and checks that the release workflow builds the tested commit. Leave the version blank to run CI without queuing a release.
- **Master Assistant engine** (release builds): compile `plugins/lemon-master-assistant` with CMake and JUCE 8.0.9, package it with `python packaging/bundle-master-engine.py`, then set `LEMON_MASTER_BUNDLE` to the ZIP and `LEMON_RELEASE=1` before building `lemonstudio`.

### Icons

The eagle mark is `crates/os-app/assets/logo/aquila-mark.png`. `python tools/logo/aquila.py` (Pillow and numpy) draws the logo from it, then `python tools/logo/gen.py` makes the `.ico` and `.png` icons and `tools/logo/macos-icon.sh`, on macOS, the `.icns`. `python tools/logo/mark_path.py` writes the mark as the path that the program draws in its own windows.

### Tests

```bash
cargo test --workspace --lib --bins --tests
```

The pictures on this page are painted by the program itself, from a demo song:

```bash
OPENSTUDIO_USER_DIR=$(mktemp -d) AQUILA_SHOTS=shots cargo run -p os-app --example shots --features shots
```

## Keyboard shortcuts

On macOS, use ⌘ in place of Ctrl.

| Keys | Action |
| --- | --- |
| Space / Ctrl+Space | Play and stop / play and pause |
| L | Switch between pattern and song mode |
| R | Arm recording |
| Ctrl+H | Stop all sound |
| Ctrl+S / Ctrl+Shift+S / Ctrl+O | Save / Save as / Open |
| Ctrl+N | Save a new version |
| Ctrl+Z / Ctrl+Y | Undo / redo |
| F5 / F6 / F7 / F9 | Playlist / Channel Rack / Piano Roll / Mixer |
| F8 | Plugin picker |
| Ctrl+Shift+F | Find and run any function |
| Ctrl+R / Ctrl+Shift+R / Ctrl+Shift+M | Export WAV / MP3 / MIDI |
| Ctrl+B | Duplicate selection |
| Ctrl+Q / Ctrl+L / Ctrl+U | Quantize / legato / chop (Piano Roll) |
| Ctrl+L / Ctrl+Shift+L | Selected clips, tracks or channels to free mixer tracks / in a row from the selected one |
| Ctrl+T | Typing keyboard to piano |

Every shortcut can be changed under Options ▸ Controls. In Studio mode, you can also pick between **Logic Pro** and **FL Studio** shortcut profiles under Settings ▸ General ▸ Input ▸ Manage shortcuts.

## Repository layout

| Path | Contents |
| --- | --- |
| `crates/lemonstudio` | Application entry point and native windows |
| `crates/os-app` | Editors, views, menus and dialogs |
| `crates/os-session` | Project, playback, plugin hosting, saving and editing commands |
| `crates/os-engine` | The audio engine: scheduling, voices, mixing, multi-core rendering, delay compensation |
| `crates/os-dsp` | DSP building blocks: channel strip, EQ, stretching, resampling |
| `crates/os-model` | The project model shared by every part |
| `crates/os-flp` | Reading and writing FLP, `.lmn` and `.lemon` project files |
| `crates/os-host`, `os-vst2`, `os-vst3`, `os-clap` | Third-party plugin hosting |
| `crates/os-ui`, `os-theme` | Drawing, widgets and themes |
| `crates/os-collab` | Live collaboration |
| `plugins/` | The built-in instruments and effects |
| `tools/` | Bundling, logo generation and developer tools |
| `docs/` | Design notes and the user guide |

## AQUILA, ML Studio and Lemon Studio

AQUILA brings together two lines of development. [Lemon Studio](https://github.com/ItsAlphaNeon/Lemon-Studio) is the project it started from, merged up to 10 December 2026. ML Studio is Michael Lane's edition of it, merged up to version 1.2. Everything passes one test suite before a release.

Where they built the same thing differently, AQUILA chose one:

- The look is AQUILA's own. ML Studio's looks are in Settings ▸ Appearance; Lemon Studio's docked mixer strips and waveform view don't appear.
- The browser, the audio transport, recording and multi-output plug-ins are ML Studio's.
- Lemon Studio's multi-core mixing, plug-in containers, performance mode, event editor and control plane are in.
- Projects are saved as `.lmn`. `.lemon` and `.mls` files open and keep their own format when you save them in place.
- What needs ML Studio's server, such as its community uploads, is not in AQUILA.

## Credits and license

AQUILA is based on [ML Studio by Michael Lane](https://github.com/Dorfhaus/ML-Studio) and [Lemon Studio by ItsAlphaNeon and contributors](https://github.com/ItsAlphaNeon/Lemon-Studio). Their full source history is preserved in this repository. ML Plasma is adapted from Gridline Plasma.

AQUILA is free software under the GNU GPL v3 or later. The Windows build includes the ASIO SDK and is therefore under GPL v3 only. The [credits](CREDITS.md) list everything AQUILA uses, and how to ask for a change. See the [license](LICENSE) and the [third-party notices](THIRD-PARTY-NOTICES.txt) for the terms of every included component.

AQUILA is developed with AI-assisted coding tools, and so was much of Lemon Studio, the project it started from. Many commits name the tool as co-author. A release goes out only after it has been built and has passed its tests on macOS, Windows and Linux.
