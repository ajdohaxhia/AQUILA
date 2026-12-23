<p align="center">
  <img src="docs/assets/aquila/logo.png" width="128" alt="AQUILA logo">
</p>

<h1 align="center">AQUILA</h1>

<p align="center">
  A free, open-source digital audio workstation for Windows, macOS and Linux.<br>
  Pattern-based composing, a full Playlist, studio channel strips, mastering, and live collaboration.
</p>

<<<<<<< HEAD
<p align="center">
  <a href="#download">Download</a> ·
  <a href="#why-aquila">Why AQUILA</a> ·
  <a href="#features">Features</a> ·
  <a href="#screenshots">Screenshots</a> ·
  <a href="#built-in-instruments-and-effects">Instruments and effects</a> ·
  <a href="#building-from-source">Building</a> ·
  <a href="#keyboard-shortcuts">Shortcuts</a> ·
  <a href="#credits-and-license">Credits</a>
</p>
||||||| 1e1823b5
[Downloads and change log](https://michaellanemusic.de/ml-studio/) · [Current release](https://github.com/Dorfhaus/ML-Studio/releases/latest) · [Report a bug](https://michaellanemusic.de/lemon-studio/features/feedback.html)
=======
[Downloads and change log](https://michaellanemusic.de/ml-studio/) · [Report a bug](https://michaellanemusic.de/lemon-studio/features/feedback.html)
>>>>>>> ml-new

---

## What AQUILA is

AQUILA is a complete music production environment written in Rust. You sketch ideas as patterns in the Channel Rack and Piano Roll, arrange them with audio and automation in the Playlist, record and comp takes, and mix and master in a studio-style mixer — all in one window, with every built-in instrument and effect included.

AQUILA brings together two lines of development:

- **ML Studio** by Michael Lane, which added analog-style channel strips, the Master Assistant, comping, time stretching, MPE, ARA, stem separation, vocal tuning, live collaboration, a redesigned browser and many workflow tools.
- **Lemon Studio** by ItsAlphaNeon and contributors, the project both are built on. AQUILA includes Lemon Studio's development through November 2026, including multi-core mixing and its newest built-in plugins.

The current release, **AQUILA 2026.11.30.1**, adds **Mix Lens** and the **Spectral Duck** effect. It includes ML Studio up to v2026.11.17.3 and Lemon Studio's `main` branch as of 27 November 2026, and is published only after its full test suite passes on Windows, macOS and Linux.

> **Status:** pre-release. AQUILA is usable for real work, but keep backups and work on copies of important projects, especially when moving them between AQUILA, Lemon Studio and FL Studio.

## Download

Ready-made builds for every platform are on the [releases page](https://github.com/ajdohaxhia/AQUILA/releases):

| Platform | File |
| --- | --- |
| Windows 10/11, x86-64 | `AQUILA-<version>-windows-x86_64.zip` |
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

## Why AQUILA

ML Studio is a fork of Lemon Studio that went its own way. AQUILA starts from ML Studio and brings Lemon Studio's later work back in, so it has **everything ML Studio 2026.11.17.3 has, plus the following**:

**Ten more built-in plugins from Lemon Studio**, none of which ship with ML Studio:

| Plugin | What it does |
| --- | --- |
| Smith | Additive synthesizer that also plays Ogun patches from FL projects |
| Lemon Slicer | Beat slicer; opens Fruity Slicer channels from FL projects |
| Lemon Drum Sampler | Multi-pad drum sampler; opens FPC channels from FL projects |
| Lemon Vocoder | Band vocoder; plays Vocodex slots from FL projects |
| Lemon Filter | Multi-mode filter |
| Lemon Flanger, Lemon Phaser | Modulation effects with the original's factory presets |
| Lemon Peak Controller | Turns a track's level into automation for any parameter |
| Lemon Formula Controller | Drives parameters from a formula |
| Lemon Drop | Audio visualizer: spectrum, waveform, vectorscope and meters |

**Engine and workflow features from Lemon Studio** that ML Studio does not have:

- **Multi-core mixing**: mixer tracks and instruments render on several cores, sample-for-sample identical to one core, and **auto-bypass** stops silent effect slots from using CPU.
- **Patcher containers**: a mixer slot or a channel can hold a whole chain of effects, with its own wet/dry and window. FL "Patcher" serial chains open as containers.
- **Performance mode**: launch the arranger's clips live from a grid, from MIDI or the computer keyboard.
- **Event editor**: edit a control's automation as events, with draw, paint, interpolate, scale and LFO tools, and turn events into automation clips.
- **Plugin palette**: a searchable floating window for every installed plugin, instead of long menus.
- **Chord progression tool**, **Burn MIDI to pattern**, **Save audio clipboard to browser** and **VIEW ▸ Arrange windows** layouts.
- **Lemon MIDI Out**: a channel that sends its notes to a hardware or software MIDI port.
- **Control plane**: an undoable command interface (`--control` socket or `--serve` port, JSON-RPC) for scripts and tools to change a project from outside.
- **Older FL projects**: FL 10 to FL 24.1 projects are converted on open.
- **Linux**: real-time priority for the audio threads and a JACK mode.
- **Diagnostics**: a crash log (`Logs/panic.log`) and an audio dropout log that record what happened, so problems can be reported precisely.

**AQUILA's own changes:**

- **It contacts no one.** AQUILA never talks to ML Studio's server: there is no automatic update check, Report a bug opens an AQUILA issue on GitHub, and optional downloads hosted by ML Studio are not used. Credits to ML Studio's and Lemon Studio's authors stay in the app and in this repository.
- **Builds for four platforms on every release**, made by GitHub Actions from this repository: Windows, Linux, and macOS for both Apple silicon and Intel.
- **Kept in sync with Lemon Studio.** Lemon Studio's `main` is merged in as it moves, and everything AQUILA took from ML Studio stays. Every merge is checked by the full test suite on Windows, macOS and Linux.
- **A local AI control server (MCP).** An assistant you connect and approve can drive the transport, the mixer and the project through AQUILA's undoable commands, on your own machine only.
- **Mix Lens and Spectral Duck.** Mix Lens finds where two tracks, such as kick and bass, fight in the same low band at the same time, lets you hear that band and compare the mix before and after at matched loudness, and applies a sidechained **Spectral Duck** in one Undo step. An approved MCP client can run the same analysis.
- **Releases only after green CI.** A release is built from a commit only after its full test suite passes on Windows, macOS and Linux.

## Screenshots

Shown in AQUILA's own **Studio** skin with the **Cobalt** theme. Settings ▸ Theme also has the Console skin and 23 themes.

![The Playlist: a song arranged in sections, with pattern and audio clips and the browser](docs/assets/aquila/screenshot-playlist.png)

| Mixer | Piano Roll |
| --- | --- |
| ![The mixer: buses with analog-style channel strips and stock effects in the inserts](docs/assets/aquila/screenshot-mixer.png) | ![The Piano Roll: a chord progression with its velocities](docs/assets/aquila/screenshot-piano.png) |

![The Channel Rack over the Playlist](docs/assets/aquila/screenshot-rack.png)

## Features

### Compose

- **Channel Rack and step sequencer** with per-channel swing, loop lengths, groups, channel stacks (one pattern playing several instruments) and colour coding.
- **Piano Roll** with ghost notes, scales and harmony helpers, chord stamping, strum, arpeggiator, quantize, legato and chop tools, note properties and slide notes.
- **MPE** for expressive controllers: per-note pitch, pressure and timbre reach plugins that support it.
- **Typing keyboard** (Ctrl+T) to play instruments from the computer keyboard.

### Arrange

- **Playlist** for patterns, audio clips and automation clips, with snapping to clip edges and markers, time markers, take lanes and track folders.
- **Automation** clips with curves and LFOs, plus peak and formula controllers that drive any parameter from audio or expressions.
- **Clip effects**: effects that belong to a single audio clip rather than a whole track.
- **Track freeze and bounce** to free CPU, with unfreeze kept one click away.

### Record and edit audio

- **Mixer input recording** into the Playlist, with take lanes and **comping** to build the best take from several passes.
- **Time stretching and audio warping** to fit loops and recordings to the project tempo.
- **Tesla audio editor** for detailed editing: fades, gain, noise cleanup, time stretch and pitch shift.
- **Vocal tools**: vocal tuning, vocal alignment, and **stem separation** (an optional download) to split a mix into parts.
- **ARA** support for plugins such as Melodyne that edit audio directly in the project.

### Mix and master

- **Mixer** with analog-style and compact layouts, buses, sends, sidechains, track routing and a quick sidechain helper.
- **Channel strips** on every insert: low cut, gate, drive, EQ, compressor and de-esser, with a built-in mixer EQ slot and vocal presets.
- **Multi-core mixing**: mixer tracks and instruments render on several cores, sample-for-sample the same as on one.
- **Plugin delay compensation**, plugin sandboxing (a crashing plugin is stopped, not the studio), and per-plugin CPU monitoring.
- **Master Assistant** for guided mastering on the master track.
- **Mix Lens** (Mixer Options ▸ Mix Lens): pick a trigger and a destination, analyze a Playlist selection of up to 30 seconds, solo the shared band between 35 and 250 Hz on either track, A/B the master at matched loudness, and apply the proposed fix.
- **Spectral Duck**: a dynamic band cut driven by a sidechain, for kick and bass or any two sources that mask each other. It adds no latency.
- **Third-party plugins**: VST3, VST2 and CLAP instruments and effects, Audio Units on macOS and 32-bit VST2 on Windows via a separate helper, scanned into a searchable plugin picker with previews, favourites and effect chains.

### Work your way

- **Browser** with sample folders, tags, favourites, waveform inspection, live sample preview and a free Starter Pack download.
- **Themes and looks**: several designs, an advanced theme editor, custom mixer skins, a classic 2005-style workspace, and adjustable toolbars and menus.
- **Customizable controls**: rebind mouse and keyboard actions and reorganize menus.
- **Live collaboration**: one person hosts from their running AQUILA and others join over the network to edit the same project together. No account or server is needed.
- **AI control (optional)**: a local MCP connection that lets a compatible AI assistant operate AQUILA on your behalf. It is off at every launch and sends nothing anywhere until you turn it on.
- **In-app user guide and change log** under the Help menu.

### Projects and files

- AQUILA saves **`.lmn` projects**: the FL Studio project format with AQUILA's own settings stored alongside.
- It opens `.lmn`, Lemon Studio `.lemon` and FL Studio `.flp` projects, plus zipped projects with their samples.
- Exports WAV, FLAC and MP3 (Ctrl+R, Ctrl+Shift+R), stems per mixer track, and MIDI (Ctrl+Shift+M).
- Autosave and overwrite backups, project templates, and a data folder per project for its recordings and renders.

## Built-in instruments and effects

Every AQUILA install includes these, with no extra downloads.

**Instruments**

| Plugin | What it is |
| --- | --- |
| ML Sampler | Sample playback with envelopes, LFOs, filters, stretching and disk streaming |
| ML Chop | Sample chopper with cues, pads and stems |
| ML Trio | Three-oscillator subtractive synth |
| ML Citrus | Six-operator FM synth |
| Smith | Synthesizer from Lemon Studio |
| ML Plasma | Wavetable synth, adapted from Gridline Plasma |
| ML Wave | Sample-based synth |
| Lemon Slicer | Beat slicer that writes its slices into a pattern |
| Lemon Drum Sampler | Multi-pad drum sampler |
| Lemon SoundFont Player | SoundFont 2 instrument with Classic and Modern playback |

**Effects**

| Category | Plugins |
| --- | --- |
| EQ and filters | ML EQ (7-band parametric with dynamic EQ and analyzer), ML Pulp Filter, Lemon Filter |
| Dynamics | ML Limiter, ML Press, ML Transient Processor, ML Soft Clipper, ML De-Esser, Spectral Duck |
| Space | ML Reverb, ML Hall, ML Delay, ML Multiband Delay, ML Convolver (impulse-response reverb) |
| Modulation | ML Chorus, Lemon Flanger, Lemon Phaser |
| Colour and stereo | ML Tape, ML Fast Distortion, ML Amp, ML Waveshaper, ML Stereo Enhancer, ML Stereo Shaper, ML Balance |
| Creative | Lemon Vocoder, ML Vocoder, ML Time Shaper, ML Pitch Shift, ML Frequency Shift |
| Vocals | ML Vocal Tune |
| Control | Lemon Peak Controller, Lemon Formula Controller |
| Routing and utility | ML Split (multiband crossover), ML Phase |
| Analysis and editing | Lemon Drop (spectrum and waveform view), ML Meter, ML Tuner, ML Reference (A/B against a reference song), ML Tesla (audio editor) |
| Mastering | Master Assistant |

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

The eagle mark is `crates/os-app/assets/logo/aquila-mark.png`. `python tools/logo/aquila.py` (Pillow and numpy) draws the logo from it, then `python tools/logo/gen.py` makes the `.ico` and `.png` icons and `tools/logo/macos-icon.sh`, on macOS, the `.icns`.

### Tests

```bash
cargo test --workspace --lib --bins --tests
```

The screenshots above are painted by a test from a demo song. To make them again, in another theme or at another scale:

```bash
AQUILA_SHOTS=shots AQUILA_THEMES="Cobalt" AQUILA_SHOT_SCALE=1.5 cargo test -p os-app --lib readme_shots -- --ignored
```

## Keyboard shortcuts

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
| Ctrl+R / Ctrl+Shift+R / Ctrl+Shift+M | Export WAV / MP3 / MIDI |
| Ctrl+B | Duplicate selection |
| Ctrl+Q / Ctrl+L / Ctrl+U | Quantize / legato / chop (Piano Roll) |
| Ctrl+T | Typing keyboard to piano |

Every shortcut can be changed under Options ▸ Controls.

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

## Known differences from Lemon Studio

Where ML Studio and Lemon Studio built the same area differently, AQUILA keeps ML Studio's version:

- The mixer and Playlist look, menus and animations are ML Studio's. Lemon Studio's docked mixer strips, waveform view and strip arm buttons don't appear.
- Playback uses ML Studio's audio transport. Lemon Studio's disk recording into armed mixer tracks, count-in and multi-output devices are not active; ML Studio's own mixer recording is.
- The file browser is ML Studio's, with its own favourites and tags.
- Projects are saved as `.lmn`; `.lemon` files open but are saved as `.lmn`.
- Multi-output plugins use ML Studio's design. Lemon Studio's own multi-output routing (November 2026) is not merged, because the two are incompatible.
- The factory template is still **Lemon Starter**: ML Studio's newer "ML Mix Template" is not published in its source.

## Credits and license

AQUILA is based on [ML Studio by Michael Lane](https://github.com/Dorfhaus/ML-Studio) and [Lemon Studio by ItsAlphaNeon and contributors](https://github.com/ItsAlphaNeon/Lemon-Studio). Their full source history is preserved in this repository. ML Plasma is adapted from Gridline Plasma.

AQUILA is free software under the GNU GPL v3 or later. The Windows build includes the ASIO SDK and is therefore under GPL v3 only. See the [license](LICENSE) and the [third-party notices](THIRD-PARTY-NOTICES.txt) for the terms of every included component.
