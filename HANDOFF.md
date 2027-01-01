# AQUILA — Handoff

## 87. Colori dei pattern nella Playlist Studio

`views/playlist.rs` usa il numero del pattern per scegliere uno dei sei colori di riserva. I colori già assegnati hanno precedenza. Il colore si calcola al disegno e non viene scritto nel progetto. Nessuna nuova stringa nell’interfaccia.

Status as of 2026-12-25. This document covers what this project is, what was done, where everything lives, how to build and test it, and what is left. Sections 1–19 are the history in English; from section 20 on the notes are in Italian. **Start from section 0**, then section 31 for the latest work.

---

## 0. Da dove partire (stato al 2026-12-27)

- **Repo:** branch `michael-lane`, pubblicato su `ade` (github.com/ajdohaxhia/AQUILA) sia come `michael-lane` sia come `main`, sempre in avanzamento veloce. Il 25 dicembre 2026 sono entrati ML Studio 1.2, l'interfaccia nuova, le catene vocali, il mix immersivo e il meglio di SoundCraft (§31).
- **Fonti:** Lemon Studio (`upstream`) è unito fino a `6fae274b`. Il repo Dorfhaus di ML Studio non esiste più; i suoi progressi arrivano all'owner come zip e si uniscono. Nei conflitti si tengono le funzioni di entrambi; dove hanno costruito la stessa cosa resta quella di AQUILA.
- **Aspetto (owner):** livello Logic Pro, tutto in una finestra, disegno originale. Lo stile Studio è il predefinito; Console e gli aspetti di ML restano scelte in Settings > Appearance.
- **Ultima versione:** `2026.12.27.1`, 27 dicembre 2026, tag `aquila-v2026.12.27.1`, quattro pacchetti (§41, §42 e §43). Prove verdi su Windows, Linux e macOS.
- **Prima di una release:** CI verde su Windows, Linux e macOS (lo step Test blocca la run), poi `gh workflow run aquila-release.yml -R ajdohaxhia/AQUILA --ref michael-lane -f version=AAAA.MM.GG.N -f publish=true` (§25.9). La CI parte da sola con i push su `main`. Per risparmiare un'ora i pacchetti si costruiscono mentre girano le prove: `gh workflow run ci.yml --ref <ramo> -f release_version=…`, poi `aquila-release.yml` con `-f expected_sha=<commit intero> -f after_ci=<numero delle prove>`; escono solo se quelle prove sono verdi.
- **Mac di GitHub:** spesso non ce ne sono di liberi. Dopo 15 minuti di attesa GitHub annulla il lavoro e la run risulta fallita, con tanto di avviso, anche se le prove non sono partite. Si richiede con `gh run rerun <numero> --failed`, oppure si chiede un altro tipo di Mac con `-f mac_runner=macos-15` (o `macos-26`). Una run si può rilanciare solo quando è finita tutta: per riprovare il solo Mac si lancia un'altra CI dello stesso commit con `-f only=macOS`, anche più d'una insieme con `mac_runner` diversi. I pacchetti lanciati con `-f after_ci=any` escono quando Windows, Linux e macOS sono verdi su quel commit, in qualunque CI. Sempre con `-f release_version=<versione>`, o il Mac Intel lavora un'ora in più.
- **Regole:** nessun contatto con michaellanemusic.de; crediti e licenze restano (dal 26/12/2026, per decisione dell'owner, al posto del link PayPal di Michael Lane c'è "Star on GitHub", `links.rs`); niente chiavi di firma. Commit, push e release solo con l'ok dell'owner. Ogni materiale usato va in `CREDITS.md`, anche quando l'origine non è documentata; si toglie solo se chi ne ha i diritti lo chiede. Nei nomi e nei testi si dice "immersivo" e "ADM BWF", mai i marchi.

---

## 1. What AQUILA is

AQUILA is a Rust digital audio workstation made by merging two lines of development:

| Source | Repository | Role in AQUILA |
| --- | --- | --- |
| **ML Studio** (Michael Lane / Dorfhaus) | https://github.com/Dorfhaus/ML-Studio | The base. Its interface, mixer, browser, transport, menus and file format win wherever the two differ. |
| **Lemon Studio** (ItsAlphaNeon and contributors) | https://github.com/ItsAlphaNeon/Lemon-Studio | ML Studio's ancestor. Its newer commits (through November 2026) were merged in, including multi-core mixing and new plugins. |

The merged result was renamed **AQUILA** and published to **https://github.com/ajdohaxhia/AQUILA** (first named ADE-Studio).

**Superseded on 2026-11-27:** the rule above that ML Studio's interface wins no longer holds. AQUILA now follows Lemon Studio and keeps its own features; everything already brought in from ML Studio stays (section 0).

---

## 2. Repository and branches

**Local checkout:** this folder (the one containing this file).

**Git remotes:**

| Remote | URL | Use |
| --- | --- | --- |
| `origin` | https://github.com/Dorfhaus/ML-Studio.git | ML Studio — **gone since 2026-11-24** ("Repository not found"); its history up to 2026.11.17.3 is in this repo |
| `upstream` | https://github.com/ItsAlphaNeon/Lemon-Studio.git | Lemon Studio — **the source for future syncs** |
| `ade` | https://github.com/ajdohaxhia/AQUILA.git | **AQUILA — where work is pushed** (issues too: always `-R ajdohaxhia/AQUILA`) |

**Branches:**
- The local branch is `michael-lane`.
- Pushes go to both `ade/michael-lane` and `ade/main`. `main` was force-replaced once with the merge, at the owner's request; every push since has been a normal fast-forward.

**Key commits (newest first):** the table below is the original merge of 2026-11-12. The latest commits are in section 25.3 and the state in section 0.

| Commit | What |
| --- | --- |
| `ca8e151e` | Resolve the remaining merge test failures and add this handoff |
| `4b00b476` | Retire Lemon Studio UI tests that AQUILA's ML Studio interface replaces |
| `15e1542e` | Fix more merge regressions: undo, rack, menus, looping |
| `aa976690` | Fix merge regressions in the engine, sampler and mixer |
| `fb9f17aa` | **The merge:** Lemon Studio upstream into ML Studio, rename to AQUILA |
| `0e9cc091` | Last ML Studio commit before the merge (the fork's tip) |

- `fb9f17aa^1` is ML Studio and `fb9f17aa^2` is Lemon Studio, so `git show fb9f17aa^2:<path>` gives upstream's version of any file.
- All 48 Dorfhaus commits and Lemon Studio's history are preserved.

To publish:

```bash
git push ade HEAD:michael-lane HEAD:main
```

---

## 3. Layout of the codebase

| Path | Contents |
| --- | --- |
| `crates/os-app` | The application: windows, editors, browser, mixer, rack, transport, history (undo), menus. Binary target `lemonstudio`. |
| `crates/os-engine` | Audio engine: voices, mixing, multi-core rendering (`engine/multicore.rs`), plugin delay compensation |
| `crates/os-model` | Project model shared by everything (`MixerTrack`, `Channel`, targets in `target.rs`) |
| `crates/os-flp` | FLP / `.lmn` / `.lemon` reading and writing, legacy conversion |
| `crates/os-ui`, `os-theme` | Drawing, widgets, themes |
| `crates/os-host`, `os-clap`, `os-vst2`, `os-vst3` | Third-party plugin hosting |
| `plugins/*` | Built-in instruments and effects (sampler, ML Plasma, Tesla, EQ…) |
| `tools/bundle-app` | macOS `.app` bundler |
| `tools/logo` | Icon generation: `aquila.py` draws `crates/os-app/assets/logo/aquila.png` from `aquila-mark.png` |
| `docs/assets/aquila/` | README logo and screenshots |
| `README.md` | Rewritten for AQUILA (features, building, shortcuts, credits) |

**Naming notes:**
- `version::NAME` is `"AQUILA"`.
- Built-in plugins are mostly named "ML …"; a few keep their "Lemon …" names (Flanger, Phaser, Vocoder, Drop, the controllers).
- Mixer tracks are named "Bus N" everywhere.
- **Project files:** AQUILA saves `.lmn` (`project_files::EXT`) and opens `.lmn`, `.lemon` and `.flp`.

---

## 4. Building and testing (this machine)

**Historical.** The setup below (`/Volumes/aquilabuild`) was replaced by the build copy in `/Users/ade/aqbuild` and its script `t.sh`: see section 25.7.

### Why there is a special setup
1. **Paths with spaces break the build.** The original checkout lived under `~/Library/Application Support/...`; the active checkout is now `/Users/ade/Downloads/AQUILA/ML-Studio`. The bundled LAME (autotools/make) and ML Plasma native builds fail on paths with spaces.
2. **ML Plasma's build needs 20 GiB free** before it will compile.
3. **The selected Xcode is on an external drive whose path has spaces.**

### The setup in use
- An external-SSD **sparse disk image mounted at `/Volumes/aquilabuild`** (about 28 GB, no spaces in the path).
- **`/Volumes/aquilabuild/chk.sh`** is the helper used for every build and test. It:
  1. rsyncs `/Users/ade/Downloads/AQUILA/ML-Studio/` (corrected from the previous scratch checkout during continuation) to `/Volumes/aquilabuild/tree` (excluding `.git` and `target`), and
  2. runs cargo there with:
     ```
     DEVELOPER_DIR=/Library/Developer/CommandLineTools PYTHON=python3 CARGO_INCREMENTAL=0
     LEMON_STORAGE_CONFIG=/Volumes/aquilabuild/work/storage.json CARGO_TARGET_DIR=/Volumes/aquilabuild/target
     ```
- **`/Volumes/aquilabuild/work/storage.json`** = `{"minimum_free_gib": 6, "maximum_cache_gib": 0}` lowers ML Plasma's free-space minimum. This is for local runs only and must not go into release builds.
- **`CARGO_INCREMENTAL=0`** was added after the incremental cache (15 GB) filled the image. If space runs out, delete `/Volumes/aquilabuild/target/debug/incremental`.

Examples:

```bash
/Volumes/aquilabuild/chk.sh test -p os-app --bins -- mixer::
```

```bash
/Volumes/aquilabuild/chk.sh test --workspace --lib --bins --tests --no-fail-fast
```

**Gotcha:** the os-app test binary is `--bins` (named `lemonstudio`), not `--bin os-app`.

### Test-comparison helpers (in `/Volumes/aquilabuild/work/`)

| File | Purpose |
| --- | --- |
| `base-sorted.txt` | **Baseline:** the 110 tests that already failed in ML Studio before the merge |
| `newfail.sh <cargo test args>` | Runs tests, prints pass/fail totals and **only failures not in the baseline** |
| `ignore.py "reason" mod::tests::name ...` | Adds `#[ignore = "reason"]` to the named tests (run from the repo root) |
| `last.log` | Output of the most recent `newfail.sh` run |
| `up-mixer.rs`, `fork-mixer.rs` | Upstream / fork copies of `mixer.rs` used during the merge |

---

## 5. What was done

### 5.1 The merge (`fb9f17aa`)
- Lemon Studio's new commits were merged into ML Studio, and conflicts were resolved in favour of ML Studio's interface and behaviour.
- Duplicate definitions from both sides were reconciled (`Sprite`, `MHit::Input`, `Separator`, `DETACHABLE`, `snap_edge`…).
- Upstream's transport and browser were adapted to ML Studio's with shims.
- Rebranded to AQUILA:
  - names and packaging
  - the icon set (`.png`, `.ico`, `.icns`, nightly variants)
  - the splash `ml-splash.png`, generated from `crates/os-app/assets/logo/aquila.png`
- README rewritten with screenshots.

### 5.2 Regression fixes after the merge

**Engine and sampler** (`aa976690`)
- Restored ML Studio's Playlist audio-voice reconciliation when editing during playback. Upstream's block now skips audio-clip voices (`clip_origin`).
- Instruments' extra outputs route to their mixer tracks (`InstOut::aux`, `instruments_out`).
- Lemon Sampler: the `on` switch keeps its live value; per-note drive is implemented (`Voice::drive`, `note_drive`).
- Result: all 426 engine tests pass, and 80/80 sampler tests pass.

**Mixer** (`aa976690`)
- `slot_cpu` was 10 entries long while slots are 64, which crashed on slots past 9. Fixed in `os-model`, `os-flp` and the engine's `slot_smart`.
- Track moves remapped automation twice (ML Studio's `retarget` plus upstream's `follow_places`), which swapped targets back. Only the upstream pass and ML Studio's peak-link remap remain.
- Restored upstream track-menu commands inside ML Studio's menu: rename, random/gradient colour, icons, audio-track assign, routing, select, groups, move, insert one/multiple/from state, File ▸ states, audio editor.
- Help pages for "ML …" plugins (`help_links::plugin_page`).

**Undo, rack, menus** (`15e1542e`)
- **Plugin-window gestures:** ML Studio's per-value undo and Lemon Studio's per-gesture undo both ran. The per-gesture one is kept (`params.rs`).
- **Duplicate steps removed:** mixer colour and track moves recorded twice. Single moves are now named "Move mixer track".
- **Channel delete via the D key** now goes through `rack::delete_step`, so it is undoable.
- **`State::rows_moved` is consumed again** in `plugin_tick`. Undo/redo brings removed instruments back, including instrument-stack children.
- **Remote-control links follow moved channels** (`rack::reorder` calls `remote::follow`).
- **Advanced looping:** loop points play, save and burn (`row_loops`, `write_loops`).
- **"Color selected ▸ All"** works (`patterns::apply_swatch`).
- **Rack menus:** the channel menu gained Change icon, waveform, Wrap in container and Assign to new instrument track. The options menu gained "Selected channels ▸" and "Options ▸" submenus, keeping ML Studio's compact top level of 10 entries or fewer.
- **Playlist options:** Quantize song jumps and the performance-mode entries are placed again. The "Reset empty tracks" label is fixed.
- **Collaborate** got a real `MenuCmd`. The stray "MIDI chords" placeholder is removed.
- **Other:**
  - Saved-by text is "AQUILA x.y.z".
  - Vocoder plugin category.
  - `LINKED_EFFECTS` order matches the built-ins.
  - "Bus N" naming in the rack and mixer views.

**Tests adapted rather than code changed** (where ML Studio's design deliberately differs):
- the insert-multiple form
- the reset confirmation
- the typing keyboard being off by default
- the TRACK box doing free-drag routing
- the categorised plugin menus
- the in-app Change Log instead of "What's new"

### 5.3 Retired tests
About 50 Lemon Studio tests check UI that AQUILA replaces with ML Studio's. They are marked `#[ignore = "<reason>"]`, so they are easy to find and re-enable.

| Reason | Tests |
| --- | --- |
| Group fader semantics | 7 tests in `history.rs` |
| Animations | ripples, fades, captions, popup timing |
| Browser and drag tag | drag-tag tests, browser rows, channel-states browse, init browser |
| Windows | `win_clamp`, detach tests, detached editor layout, designer fonts |
| Plugin picker and palette | picker previews, palette, plugin manager |
| Rack view layout | 2 tests in `rack.rs` |
| Containers | 2 tests: ML built-ins saved as CLAP references need installed bundles; ML Studio's browser rows |
| ML Studio test replaced | `params::forum_editor_gesture_undo_redo`, covered by `control::tests::edits_in_a_plugin_s_window_are_undo_steps` |

To list them all:

```bash
grep -rn '#\[ignore = ' crates plugins tools
```

---

## 6. Test status before continuation

**Full workspace** (`--workspace --lib --bins --tests`):
- 2941 passed, 129 failed, 119 ignored.
- Of the 129 failures, **104 were already failing in ML Studio** (the baseline) and **25 are new** since the merge, down from 134.

### 6.1 The 25 remaining new failures

**Recording (likely a real bug, investigate first)**
- `smart_recording::tests::smart_mode_arms_without_a_question_and_writes_automation_clips`
- `record::tests::records_mixer_controls_the_tempo_and_plugin_parameters`
- `record::tests::takes_the_clip_just_before_in_song_mode`
- `record::tests::option_buttons_menus_and_keys` (expects Count-in length / Pre-roll entries)
- `track_rec::tests::an_armed_track_records_into_the_playlist`

**What's known about the recording failures:**
- `record.rs`, `smart_recording.rs`, `mixer_recording.rs`, `track_rec.rs` and `prefs.rs` are **identical to ML Studio's**, and so is the `Cmd::Record` handler in `playlist.rs`.
- Test preferences are thread-local (`settings_file.rs`), so this is not leakage between tests.
- `Cmd::Record(Opt::Automation)` toggles automation **off** (it defaults to on), yet ML Studio's test expects it on after `toggle_record`. In ML Studio's baseline this test passed, so something reached through `App::new` or `toggle_record` in merged code (app.rs or the transport) must behave differently.
- `records_mixer_…` also shows a recording making two undo steps: "Recorded items" plus "Create automation clip" from smart recording.

**App (os-app)**
- `app::tests::tempo_and_time_settings_are_undo_steps`: dragging the tempo display doesn't change the tempo in ML Studio's transport layout (`tempo_digits` hit area). This could be a UI difference or a bug.
- `app::tests::alt_click_resets_controls_without_dragging`: Alt+click gives 0.8, expected 0.23 (reset value).
- `app::tests::selection_fixes_mixer_reset_and_group_solo`: one value 0.8 vs 0.95.
- `app::tests::piano_ctrl_drag_selects_in_draw`: Ctrl+drag in Draw mode.
- `app::tests::main_menu_titles_switch_on_first_press`: expects an enabled "Undo history" entry.
- `app::tests::settings_tabs_can_be_hidden_and_restored_from_visibility`: an extra tab index (2) in the tab order.
- `app::tests::channel_rack_window`, `app::tests::rack_preview_mute_button_and_preview_under_the_steps`: rack window layout; probably UI differences.
- `init::tests::create_automation_clip_lists_the_control_while_the_check_is_on`: the "Automation" rack group or filter.
- `playlist::tests::renaming_a_channel_clip_renames_its_channel`: the rename box targets `AudioClip(0)` instead of `Rack(Channel(1))`.
- `playlist::tests::slot_window_menu_entries`: a plugin-window menu entry (`Plugin(Picker(Fx(Some(2))))`).
- `remote::tests::view_remote_control_lists_the_links`: the VIEW menu's Remote control entry.

**Other crates**
- `editor::tests::drum_loop_stretch_and_noise_gating`, `editor::tests::time_stretch_and_pitch_shift` (`plugins/tesla`)
- `editor::tests::tab_wheel_moves_a_step_per_notch_and_adds_up_fractions`, `editor::tests::the_knob_captions_stay_clear_of_band_1s_knobs` (`plugins/lemon-parametric-eq-2`)
- `editor::tests::the_newer_pages_wordmarks_end_6_px_from_the_right_edge` (`plugins/lemon-small-fx`; the wordmark is still "Lemon Filter")
- `project::legacy::tests::an_old_file_opens_and_saves_converted` (`crates/os-flp`): legacy file conversion; worth checking, because it affects opening old projects.
- `tests::a_nightly_is_an_app_of_its_own` (`tools/bundle-app`): Info.plist / `CFBundleIconName` after the rename.
- `tests::paints_text_and_shapes` (`crates/os-ui`): text width assertion (`w > 40.0`).

### 6.2 Suggested order
1. Recording (section 6.1): the most likely user-facing bug.
2. `project::legacy::...` (opening old projects).
3. `tempo_and_time_settings_are_undo_steps`, `alt_click_resets...` and `renaming_a_channel_clip...`, which may be real.
4. Bundle-app nightly test (packaging).
5. The rest: decide case by case whether to fix the code, adapt the test to ML Studio's design, or retire it with `ignore.py` and a reason.

---

## 7. Merge patterns to watch for

These caused most of the regressions, so check for them when touching merged code:

- **Double handling:** ML Studio and Lemon Studio each added their own mechanism for the same thing (undo recording, target remapping, gesture handling). Look for a fork-side `history::record` or remap inside code that upstream already wraps with `control::edit_app` or `follow_places`.
- **Lost glue:** functions that exist but are never called after the merge, such as `rack::moved_link` and the consumer of `State::rows_moved`. A quick check is `grep` for definitions with no callers.
- **Menus:** the merge usually kept ML Studio's menu builders and dropped upstream entries. Compare with `git show fb9f17aa^2:<file>`.
- **Array sizes:** ML Studio has 64 mixer slots; some upstream code assumed 10.
- **Renames:** tests and lookups still using "Lemon X" names, `.lemon` extensions, or "Insert N" instead of "Bus N".

---

## 8. Open decisions for the owner

- Whether to keep or re-enable any retired Lemon Studio UI tests, which would mean porting those UI features into ML Studio's interface.
- Whether the "Bus N" naming (now everywhere) is wanted, or ML Studio's earlier "Insert N" in the rack and mixer views.


## 9. Continuation on 2026-11-12

This section supersedes the remaining-work list in section 6. These changes were committed and pushed as `ca8e151e`.

### Fixes and test updates

- Corrected `/Volumes/aquilabuild/chk.sh` to sync the active Downloads checkout instead of the previous scratch checkout.
- Recording: audio clips honor their explicit/inherited mixer route; smart capture no longer also writes pattern controls. Remote faders, plugin parameters and container levels use smart capture, including Start on input. Clip extension preserves ML Studio's gap behavior but avoids occupied rows, including assigned instrument lanes.
- Grouped mixer fader resets preserve every changed fader in one undo step; resetting default values adds no step.
- Restored EDIT → Undo history and Current project → Remote control. Project data remains immediately before Samples.
- Legacy imports that are unchanged after conversion preserve the event stream rather than append default-only native chunks.
- Nightly packaging uses AQUILA Nightly as the display name and has one microphone permission key; its test checks the actual ICNS icon setup.
- Restored Tesla's right-click Drum Stretch action and fractional wheel stepping over the modern EQ type selector. Fixed effect wordmark right alignment.
- Adapted tests for intentional ML Studio behavior: tempo drag speed/scaling, individual audio-clip names, instrument palette, rack preview/LED arrangement, additive piano selection, Recording settings tab, categorized effect menus, template rack groups, recording filters/gap semantics, and modern plugin geometry. No new ignored tests were added.
- Made Chop host-audio tests initialize at their explicit 48 kHz render rate instead of inheriting the machine's 44.1 kHz device rate.
- New integration tests cover smart plugin automation without duplicate pattern controls and remote fader/container recording, including Start on input and disabled filters.

### Verification

The first full workspace run reported 2964 passed, 107 failed, 119 ignored. All original 25 listed merge failures were resolved. The three additional nonbaseline failures were a browser section ordering assertion (corrected) and two Chop host tests being investigated for a device-rate/fixture-rate mismatch. Final verification is recorded below.


Final full workspace command:

```bash
/Volumes/aquilabuild/work/newfail.sh --workspace --lib --bins --tests --no-fail-fast
```

**2968 passed, 104 failed, 119 ignored. Zero failures outside the pre-merge baseline.** All 25 original remaining merge failures are resolved. The final run includes the new remote/container/plugin recording tests, assigned-lane collision coverage, and explicit-rate Chop tests. No new ignores were added. The 104 pre-existing failures remain; coverage percentage was not measured. `git diff --check` passes. Code review found no remaining actionable issues after the recording follow-ups.

Final log: `/Volumes/aquilabuild/work/last.log`. First continuation full run: `/Volumes/aquilabuild/work/continuation-first.log`. Chop rate diagnostic: `/Volumes/aquilabuild/work/chop-red.log`.

Next work, if requested: investigate the 104 baseline failures; do not classify them as unresolved merge regressions. The continuation's changes and this handoff are committed and pushed (`ca8e151e`).

---

## 10. Session paused (2026-11-12, evening): start here next time

### State
- Pushed: `ca8e151e` on `ade/main` and `ade/michael-lane`. Every merge regression is resolved; the full workspace had 2968 passed and 104 failed, and all 104 failures were already failing in ML Studio before the merge.
- **Uncommitted local work** (below) started on those 104 pre-existing failures. **None of it has been committed or pushed.**
- The build helper `/Volumes/aquilabuild/chk.sh` and `/Volumes/aquilabuild/work/newfail.sh` point at `/Users/ade/Downloads/AQUILA/ML-Studio` (fixed this session). The disk image `/Volumes/aquilabuild` must be mounted.

### Uncommitted changes, by file
| File | Change | Verified? |
| --- | --- | --- |
| `HANDOFF.md` | Out-of-date lines fixed (commit table, "not committed" notes); this section | n/a |
| `crates/os-app/src/vocal/mod.rs` | Test fixture: each test gets its own temp folder (parallel tests were rewriting one shared `Vocal.wav`, giving "Original recording changed during analysis") | Yes: all 14 `vocal::` tests pass |
| `crates/os-app/src/mpe.rs` | `mpe::chop` (Quick chop, Ctrl+U) now records an undo step (`Some("Piano roll edit")`); before, it couldn't be undone | Yes: `piano_keys::legato_chop_and_paste` passes |
| `crates/os-app/assets/native-generators-groups.json`, `native-effects-groups.json` | Factory plugin folders use the current "ML …" names (old names kept), so built-ins no longer land in "Unsorted" | Yes: all `plugin_menu::` tests pass |
| `crates/os-app/src/strip_silence.rs`, `comping.rs` | Tests search submenus (ML Studio's clip menu nests Strip silence and "Use selected time range in comp") | Yes: these 2 pass |
| `crates/os-app/src/rack.rs` (`play_project`) | While a take is soloed, its comp (parent) track is disabled in the playback copy only | **No: the test run was stopped before it finished.** Run `comping::` and `rack::` first. |

### First thing next session
```bash
cd /Users/ade/Downloads/AQUILA/ML-Studio
```

```bash
/Volumes/aquilabuild/chk.sh test -p os-app --bins -- comping:: rack::
```

```bash
/Volumes/aquilabuild/work/newfail.sh --workspace --lib --bins --tests --no-fail-fast
```

Then check that the pass count went up and that no failures outside the baseline appear, and commit and push:

```bash
git push ade HEAD:michael-lane HEAD:main
```

### The 104 pre-existing failures, triaged
Full list with messages: `/Volumes/aquilabuild/work/base-msgs.txt`. About 13 are fixed by the work above (vocal ×8, legato/chop, plugin_menu ×2, strip_silence, comping ×1, plus comping solo once verified).

**Worth checking (may be real bugs):**
- `app::tests::sampler_settings_save_and_reopen`: on save, `app.rs` (~line 2346) deliberately keeps the rack's "Follow global pitch" over the sampler's own "Affected by the main pitch". A change made only in the sampler UI may be lost. ML Studio did this on purpose; the right fix is to push host toggles into the plugin, then drop the override. Needs a decision.
- `osc3::tests::replace_puts_another_generator_on_a_channel`, `app::tests::instrument_template_routes_and_live_reroute`, `app::tests::pattern_click_and_channel_insert_anchor` (unwrap on None)
- `app::tests::add_audio_and_automation_clip_channels` (rack filter becomes Unsorted, expected All)
- `app::tests::piano_tools` (the Delete tool swipe removes nothing)
- `wav::tests::writes_edisons_chunk_set_in_order` (`plugins/tesla`): LIST INFO size 22 vs 18, probably the longer "AQUILA" software name
- `plugins/lemon-small-fx` `factory_presets_list_every_parameter_and_hold_fls_states`: a preset file is missing

**Design conflicts (ask the owner):** tool keys ("p" is Draw in the piano roll; the playlist test expects Paint), typing keyboard off by default (`step_edit` ×5), "Undo history" now in the EDIT menu (3 `history` tests expect the old menu), "Soft takeover" vs "Pickup" wording.

**Environment or stale (likely retire or adapt):** `ai_control` (local network), `tools/notices` (needs network), `tools/watermark` (header check), `splash`, theme, toolbar and window-layout pixel tests, `win_clamp` rounding, browser tests that assume Windows paths (`E:\Pro Samples`).

### Update (same evening, after resuming)
- The take-solo change in `rack.rs` is **verified**: 55/55 `comping::` and `rack::` tests pass.
- Also fixed:
  - `osc3` replace test (searches the categorised plugin menu)
  - `instrument_template_routes_and_live_reroute` (falls back to `HOME` and skips when the local file is missing)
  - retired `pattern_click_and_channel_insert_anchor` (Lemon Studio's two-column channel menu)
- **Full workspace:** 2983 passed, 88 failed, 120 ignored. Down from 104 pre-merge failures; none are new.
- **Flaky (not a regression):** `plugins/lemon-sampler` `params::tests::editor_edits_reach_the_sound_without_the_host` failed once in the full parallel run and passes alone (80/80, three runs). Sampler live values sit in a table shared by all tests, so parallel tests can collide. Fix by isolating the table per test or serialising these tests.
- **The two suspected bugs were checked (later the same evening):**
  - Rack filter after undo: undo restored the filter correctly. The app starts on Unsorted where the test assumed All, so the test now sets All. Real fix kept: `history::put_rack` marks the restored selection as seen, so Auto switch display filter can't move the restored filter again.
  - Piano roll Delete tool: works. In AQUILA, D duplicates notes by default (ML Studio's "D duplicates notes" option), and Ctrl+A keeps a manual time range. The test was adapted.
- **Full workspace now:** 2986 passed, 85 failed (all pre-merge), 120 ignored. Remaining list: `/Volumes/aquilabuild/work/last.log`; triage notes earlier in this section.
- **Reminder:** the build image lives at `/Volumes/SanDisk EXTREME SSD/aquila-build/aquilabuild.sparseimage`. Mount it with `hdiutil attach <that path>` (mounts at `/Volumes/aquilabuild`) and detach it before unplugging the SSD.

---

## 11. ML Studio v2026.11.12.1 and v2026.11.13.1 merged (2026-11-13)

**Owner's decision:** AQUILA now uses **ML Studio's audio engine** for instrument and mixer scheduling, not Lemon Studio's `multicore.rs`.

### What changed
- **Merged `origin/michael-lane` (`b7b0748a`)**: about 205 files, including ML Studio's vendored `cpal`, attached mixer / instrument tracks, the audio editor (`audio_edits`), the voice assistant, export advanced mode, latency presets, device extra outputs, worker limit and priority, smart disable, and its new parameter host events (`ParamEvent::Sync`).
- **Engine:** ML Studio's `instrument_workers`, `mix_workers` and `mixer_graph`, with its `render_instruments`, `mix_serial` and `mix_graph`. **`multicore.rs` was deleted**, along with `mix_track`, `instrument_job`, `route_out`, `LoadGate` and `Engine::set_threads`.
- **Kept from Lemon Studio** (ML Studio never touched these files):
  - the vocoder, filter, flanger and phaser effects; peak and formula controllers; formula; chain
  - the `auto_bypass` module and `rec.rs`
  - `run_slot`'s slot auto-bypass: ML Studio's callers now store its result in `fx.skipped`, and both callers pass the tick and the switch
  - pattern control points in `param_auto` (on ML Studio's `HashMap`)
  - the `inst_later` scheduled notes and the MPE MIDI channel on live notes (added back into ML Studio's `render_instruments`)
- **No longer active, by design** (their tests are retired with `#[ignore]` reasons):
  - Lemon Studio's per-track input monitoring, direct outputs and disk recording in the engine (AQUILA already used ML Studio's transport for these)
  - channel-level auto-bypass for hosted instruments
  - unfaded hosted instruments during pause
  - per-frame automated level ramps for hosted instruments
- **Devices:** ML Studio's `Source` trait, `Mix` and extra device channels. Lemon Studio's variable-width multi-output (`set_width`, `play(out, width)`) is gone. `transport::raise_priority` now forwards to ML Studio's `set_feeder_priority(2)`. Linux real-time priority for the callback is kept.
- **`params.rs` deliberately kept as AQUILA's (Lemon Studio's parameter lists and gesture undo).** It now handles `ParamEvent::Sync` as a host baseline update. **Not yet ported:** ML Studio's non-blocking batched parameter polling (`poll_index`, `param_values_job`, `POLL_BATCH`), which avoids audio stalls with large VST3 banks, plus its two tests. That's a worthwhile follow-up.
- **Prefs:** ML Studio's `SMART_DISABLE` (key `smart_disable_v1`, plugins sleep when idle) and AQUILA's renamed `AUTO_BYPASS` (key `smart_disable`, "Auto-bypass when silent") are separate. Both appear on Audio ▸ CPU, next to ML Studio's threaded generator/mixer switches, worker limit and priority.
- **Model:** `PlaylistTrack` has both ML Studio's `attached_mixer` and Lemon Studio's `TrackLink` (similar purpose; consider unifying later).
- **Packaging:** `github-release.json` and the NSIS version are 2026.11.13.1. The release JSON's download URLs still point at ML Studio's server (michaellanemusic.de), as they did before; they need AQUILA's own release URLs before publishing.

### Not verified
- **Windows-only code** (`device/asio.rs`, `plugin_window/win32.rs`) was resolved to ML Studio's side but **cannot be compiled on this Mac**. Build on Windows before a Windows release.

### Test status after the merge
**3058 passed, 103 failed, 133 ignored.** 21 failures are outside the old pre-merge baseline:
- **9 need ML Studio's signed native vocal engine on the machine** (the tests deliberately fail without it): `audio_edits::tests::*` (7), `warp::tests::legacy_tuned_warp_recovers_original_controls`, `zipped::tests::audio_edits_portable_pending_revision_keeps_history_and_source`. Not a merge regression; install the vocal engine to check them.
- **12 to look at next:**
  - `app::tests::audio_router_numbers_drag_both_directions` (no "Browser preview track" number on the page)
  - `app::tests::global_snap` (toolbar layout)
  - `app::tests::hotfix_scrolled_settings_keep_about_clickable`
  - `app::tests::playback_repaint_matches_full`, `app::tests::tempo_tapper_flash_repaints_the_pad` (repaint regions)
  - `app::tests::playlist_colorful_waveforms`
  - `attached_mixer::tests::attached_existing_instrument_records_midi_in_its_projected_lane`: ML Studio's attached-mixer recording against AQUILA's recording path. **Likely the most important.**
  - `audio_cfg::tests::asio_buffer_is_always_driver_owned`
  - `browser_preview::tests::browser_preview_options_and_playlist_menu`
  - `channel_bounce::tests::rack_features_compact_controls_and_filtered_piano_layout`
  - `help::tests::guide_menu_search_read_back_and_visibility` (a guide topic lacks category, keywords or paragraphs)
  - `mixer::tests::mixer_batch_insert_validates_and_restores_routing_and_selection` (AQUILA's track menu always shows "Insert multiple...")

### Update after fixing the merge's integration failures (2026-11-13)
- **Fixed:**
  - Recording into an attached instrument lane: the lane's own instrument clips no longer push the take to another row (`record.rs`).
  - Full-frame repaints on every playback tick: `win_clamp::keep_all` compares rounded positions.
  - The colour change was one step too many: plain `MCmd::Color` records through `set_track_color` only.
  - Mixer-track rename step name; sidechain source names ("Bus N").
  - "Insert multiple..." follows ML Studio's visibility switch.
  - About page name; a help guide topic with one paragraph; "AI assistant settings" in the label-dispatched menu list; VST3 test tolerates `Sync`.
  - Slot auto-bypass is recorded again (`fx.skipped` from `run_slot` in `mix_serial` and `mix_workers`).
- **Full workspace: 3053 passed, 100 failed, 133 ignored. 15 failures are outside the old baseline, and none are caused by the merge:**
  - **9 need ML Studio's signed native vocal engine installed** (`audio_edits::*`, `warp::legacy_tuned_warp_recovers_original_controls`, `zipped::audio_edits_portable_pending_revision_keeps_history_and_source`).
  - **6 fail in ML Studio's own v2026.11.13.1 as well** (checked by building a clean copy of `origin/michael-lane`): `app::tests::audio_router_numbers_drag_both_directions`, `app::tests::global_snap`, `app::tests::playlist_colorful_waveforms`, `audio_cfg::tests::asio_buffer_is_always_driver_owned`, `browser_preview::tests::browser_preview_options_and_playlist_menu`, `channel_bounce::tests::rack_features_compact_controls_and_filtered_piano_layout`.
- **How to check a test against pure ML Studio:**
  1. `git worktree add --detach /Volumes/aquilabuild/mltree origin/michael-lane`
  2. `rsync -a --delete --exclude .git --exclude target /Volumes/aquilabuild/mltree/ /Volumes/aquilabuild/tree/`. ML Plasma's CMake cache needs the `/Volumes/aquilabuild/tree` path.
  3. Run cargo there with the same environment as `chk.sh`.
  4. Remove the worktree afterwards. The next `chk.sh` run syncs AQUILA back.

## 12. Lemon Studio's 41 new commits merged (2026-11-13)

ML Studio had nothing new. Lemon Studio `main` had moved from `415eaf26` to `011a03f2` (41 commits: playlist bars
following the time signature, stacked edges on overlapping notes and clips, FL-style gestures, Make unique for audio
clips, Consolidate / Export tracks rendering hosted plugins, per-pattern rack loops, undo fixes, the equivalence
harness in `crates/os-app/src/equiv.rs`). 58 conflicts in 10 files.

### Choices made

- **Rack loops per pattern:** Lemon Studio's mechanism (`rack.loops_of`, `follow_pattern`, `load_loops`,
  `store_loops`) replaces ML Studio's `read_loops` / `write_loops`. `play_project` keeps ML Studio's expansion of every
  pattern's loops, with `loops_of` as the pattern the rack holds. `pattern_seen` is still used by `pattern_tick` for
  auto-collapse and channel selection only.
- **Playlist ruler and grid lines:** drawn from `pl::Bars` (Lemon Studio), keeping ML Studio's snap-sized grid lines
  and vintage ruler digits.
- **Playlist Select tool:** ML Studio's stays. Lemon Studio's Shift-toggle box and right-click-clears-selection were
  not taken, so `PlDrag::Marquee` has no `toggle` field. The test `playlist_tool_wheel_and_select_box` became
  `playlist_tool_wheel`, written against ML Studio's toolbar order.
- **Playlist solo:** `solo_in_effect` now compares against `solo_keep` (ML Studio's folder / group aware set), so a
  solo that no longer holds ends without putting old states back.
- **Clip painting:** ML Studio's translucent bodies and stroked outlines stay; Lemon Studio's `see` closure for
  automation clips is unused.
- **Exports:** `App::start_export_of(job, p, song)` (Lemon Studio's name) forwards to ML Studio's
  `start_project_export(p, job, song)`.
- **Equivalence harness:** `Transport::sent_for_tests` returns `None`. ML Studio's transport hands updates to the
  audio thread through a slot it empties and keeps no copy, so the harness's "engine holds the project" check is off.
- **Undo of a pattern edit** no longer switches the pattern shown (Lemon Studio's change).
- `Snap::Knob` holds `Option<f64>`; `history::knob_value` returns `Option<f64>`.

### Test status

`newfail.sh --workspace --lib --bins --tests --no-fail-fast` before the last three fixes: 3076 passed, 103 failed,
140 ignored, with 3 new failures, all in os-app. After fixing them, `newfail.sh -p os-app --bins`: 1466 passed, 90
failed, 107 ignored, and the failures outside the baseline are the same 15 as in section 11. The full workspace was
not rerun after those three fixes.

Use `--lib --bins --tests`: a bare `--workspace` also builds `plugins/lemon-wave/examples/verify_host.rs`, which does
not compile.

### Still open

- Windows-only code is not compiled.
- `packaging/github-release.json` still links ML Studio's binaries; there are no AQUILA builds to link.
- ML Studio's batched parameter polling (`poll_index`, `POLL_BATCH`) is not ported: AQUILA does not poll values
  every tick, it reads them when a list is built and when a re-read is due.

### Update (same day): full run and lock-free value reads

- Full workspace after the fixes above: 3079 passed, 100 failed, 140 ignored. The failures outside the baseline are
  the same 15 as in section 11.
- `params.rs` now uses `Plugin::param_values_job()` (from ML Studio's host) for those two reads when a plugin offers
  it: the snapshot is collected in `snapshots` and run after the instance is unlocked, so a large bank does not hold
  the audio thread. Plugins without it are read under the lock as before. The os-app tests are unchanged by this
  (1466 passed, 90 failed); no test exercises the snapshot path with a real VST3.
- The build image had been unmounted; remount with
  `hdiutil attach "/Volumes/SanDisk EXTREME SSD/aquila-build/aquilabuild.sparseimage"`.

## 13. ML Studio v2026.11.13.2 merged (2026-11-13)

ML Studio published `6be4ba4c` ("Publish complete DAW v2026.11.13.2"): the product is renamed from "Lemon Studio" to
"ML Studio" throughout (stock plugins too: "ML Limiter", "ML Sampler", ...), the sampler gains arpeggiator and echo
note effects in the engine (`engine/sampler_notes.rs`), preset loads build a new plugin instance, the user guide is
rewritten with its own detachable window, and saved custom window layouts arrive (`workspace_layout.rs`). 110
conflicts in 40 files; 52 were only the rename and were resolved by script (ours where ML Studio only renamed, theirs
with "ML Studio" turned into "AQUILA" where only AQUILA had renamed).

### Choices made

- **Names:** the app stays AQUILA (`version::NAME`, `os_paths::APP_NAME`, window titles, updater messages, the
  templates' factory category). The stock plugins take ML Studio's new "ML ..." names; the effects only AQUILA has
  keep theirs (Lemon Filter, Flanger, Phaser, Vocoder, Peak Controller, Formula Controller, Drop). The user guide text
  still says "ML Studio".
- **Engine:** ML Studio's sampler note effects are in, with AQUILA's extra fields kept on `Trigger`, `notes::Event`
  and `NoteLevels` (`clip_origin`, `at`, `stop`, `colour`, `swing`, `end`, `channel`). A channel that is off still
  starts no notes (the check is at the top of `start_plain_trigger`). `run_slot` smooths, then reports the skipped
  slot.
- **Lemon Sampler DSP:** Lemon Studio's restructured voice code stays; ML Studio's `echo_pitch` and `note_off_id`
  are added to it.
- **Playhead follow (`App::auto_scroll`):** rewritten once from both: ML Studio's `visual_tick` and its "not while
  dragging in the playlist" rule, Lemon Studio's piano roll following a pattern clip in song mode.
- **VIEW > Arrange windows:** Lemon Studio's layouts first, then ML Studio's saved custom layouts; the entry is
  always shown.
- **Preset loads:** ML Studio's prepared instance. An instance whose library is not among the listed plugins takes the
  state in place instead of being refused (`plugins::NO_LIBRARY`); one whose library changed is still refused.
- **Guide:** topics added for the seven AQUILA-only effects, which the guide's own test requires.
- **Help > About** stays AQUILA's (`MenuCmd`), not ML Studio's Settings page.
- `rack_additions_fit_channels...` allows the rack's top to sit a fraction of a pixel above the workspace's, because
  AQUILA keeps windows on whole pixels.

### Test status

`newfail.sh --workspace --lib --bins --tests --no-fail-fast`: 3120 passed, 100 failed, 140 ignored. Outside the
baseline: the 15 of section 11 plus `app::tests::transport_clock_digits_share_a_bottom_line`, which also fails in a
clean build of ML Studio v2026.11.13.2 on this machine.

### Still open

- Windows-only code is not compiled.
- `packaging/github-release.json` lists ML Studio's v2026.11.13.2 binaries; there are no AQUILA builds.
- The sampler's arpeggiator and echo were not listened to in the running app.

## 14. ML Studio v2026.11.13.3 merged (2026-11-13)

`47e3164e` ("Publish complete DAW v2026.11.13.3"): customisable wet/dry knobs in the Traditional Mixer, a plugin
download catalogue in the browser, a route picker for plugin windows, theme regions. 40 files, 4 real conflicts.

- `app.rs`: AQUILA's `channel_control` and ML Studio's `open_plugin_route_picker` both kept.
- The test `vintage_switch_restores_theme_and_keeps_workspace_controls`, which AQUILA had retired, stays retired.
- The installer script keeps AQUILA's name, at version 2026.11.13.3.
- `plugin_window`'s track box test expects "Bus 11": AQUILA names mixer tracks "Bus N".

### Test status

Full workspace: 3136 passed, 96 failed, 141 ignored, before the "Bus 11" fix (that test passes now). Outside the
baseline: the 16 of section 13 plus `plugin_downloads::tests::catalog_browser_search_and_layout`. That test searches
the catalogue for a plugin (oXygen) that has no macOS arm64 download, so it cannot pass on this machine; it was not
run against a clean ML Studio build.

### Update (same day): the guide says AQUILA

`docs/user-guide.md` (shown in the app's Help window) now says "AQUILA" where it said "ML Studio", topic titles and
their "Related:" links included, and its install topic points to https://github.com/ajdohaxhia/ADE-Studio instead of
ML Studio's download page. A later merge of ML Studio's guide will conflict wherever those lines change: take theirs
and repeat the replacement. os-app tests after the change: 1515 passed, 85 failed, the failures outside the baseline
unchanged.

## 15. ML Studio v2026.11.14.2 merged; AQUILA no longer contacts michaellanemusic.de (2026-11-14, in progress)

**State at handoff (nothing committed or pushed yet):**

- A merge of `origin/michael-lane` 5fedeac2 (v2026.11.14.2) is open (`.git/MERGE_HEAD`). All conflicts are resolved.
- The staged files plus these unstaged merge fixes compile cleanly (`chk.sh check --workspace --lib --bins --tests`):
  - `record.rs`: the AQUILA `Take.controls` field restored (struct + `open_take`), `.as_deref()` in a test.
  - `recording_merge.rs`: `schedule_controls` returns `(tick, kind, value)`; `kind` is the same word as
    `target::channel(ch, param)`. `Automation` literals gain `lfo: Default::default()`.
  - `smart_recording.rs`: `.as_deref()` on `history::undo` in tests.
  - `params.rs`: the test's `CapturePlugin` is `{desc, events, value}`.
  - `studio_helper.rs`: test no longer looks for the hidden Help menu row.
  - `plugins/smith/src/editor.rs`: `Cmd::BrowseSample | Cmd::SampleFit => 0` (Windows-only match; CI run
    43618382354 failed there; Linux and macOS were green).
- Test run of the merge state (`work/newfail.sh`, before the second change): passed 3178, failed 112. Besides the 17
  of section 14, **11 new failures**, to fix or explain before committing the merge:
  - Smart recording after the merge (likely the params/engine/record resolutions of this merge):
    `params::smart_plugin_recording_does_not_also_write_pattern_controls` (params.rs:1266),
    `remote::remote_fader_and_container_levels_record_in_smart_mode` (remote.rs:919),
    `record_lead::lead_fix_modes_timing_note_automation_gates_and_stop` (record_lead.rs:51, `smart_pending()` false),
    `engine::touch_override_resumes_a_flat_curve_and_survives_seek` (engine.rs:9623: the touched channel does not
    resume its automation value; see the `CtlTo::Channel` lookup in `automation_writing`).
  - `mixer::workflow_effect_bypass_preserves_selection_locks_and_undo` (mixer.rs:4013; `toggle_slot` resolution).
  - Expected from AQUILA's choices, adjust the tests: `views::menus::working_entries_have_their_command` (Melli is
    hidden), `help::tests::guide_catalog_links_images_and_stock_plugins` (guide says AQUILA, test expects "ML Studio").
  - Theme: `design::tests::classic_is_unchanged`, `fl::tests::the_light_mode_key_is_ignored` (os-theme; compare with
    ML Studio's 14.2 theme files).
  - `helper_install::tests::melli_archive_validation_and_owned_extraction` (helper_install.rs:171),
    `playlist_tracks::drops::tests::workflow_header_drop_modes_undo_reopen_and_routing` (log: "ML Plasma payload has
    an unexpected instrument identity").
  Run a failing test alone with `/Volumes/aquilabuild/chk.sh test -p os-app --bins <name> -- --nocapture`. A test
  that also fails in a clean ML Studio 14.2 checkout joins the baseline (`work/base-sorted.txt`).

**Second change, written but not yet compiled, to commit separately after the merge:**

- `updates.rs`: no update feed; `request()` does no network work; `RELEASES` = the AQUILA GitHub releases page;
  `PRODUCT` ids are `aquila-*`. `check()` kept (signed-update tests) but unused.
- `app.rs` (`Action::Updates`): opens `updates::RELEASES` in the browser.
- `feedback.rs`: Report a bug opens a new GitHub issue on ajdohaxhia/AQUILA, diagnostics in `?body=`.
- `vocal/engine.rs`: `BASE` is `None`; `install_at` returns "not available in AQUILA".
- `helper_install.rs`: `install` refuses catalog URLs on michaellanemusic.de before downloading anything.
- Left alone: `donate.rs` (PayPal link for ML Studio's author, opened by the user), and the publishing scripts and
  pages under `packaging/` (ML Studio's release tooling; not part of the app).

**Resolution of the new failures (2026-11-14, evening).** Each was checked against a clean ML Studio 14.2 tree
(`git archive 5fedeac2` copied into the build disk's `tree`, same target dir):
- `rec_smart` defaults to true (ML Studio always records smart); the legacy-writer test in `record.rs` turns it off
  under a `Drop` guard that puts it back.
- params / remote (AQUILA-only tests): the smart recorder writes its clip when the pass ends, so the asserts now
  follow Stop. `smart_record_value` again ignores a non-finite value before Start on input (AQUILA's order).
- record_lead, Melli archive: pass once smart recording is the default.
- engine `touch_override…`: the automation channel gets the full 0..1 range, as AQUILA scales clips by it (FL).
- mixer `toggle_slot`: back to ML Studio's code (`Snap::SlotEnabled`, "Effect bypass"); the control-plane test
  follows that name.
- drops: `add_audio_clip_in` routes an audio-mode lane through its linked output, as ML Studio 14.2 does.
- menus test lists Melli's label among those dispatched by label; two guide "Related" links say AQUILA.
- Baseline (`work/base-sorted.txt`, fail on clean ML Studio 14.2 too): os-theme `design::classic_is_unchanged`,
  `fl::the_light_mode_key_is_ignored`; `app::pressed_button_look`, `app::skins_and_themes_are_chosen_apart`,
  `app::playlist_floating_frame_has_no_inset_rail_and_panels_have_flush_edges`,
  `attached_mixer::ordinary_playlist_audio_recording_uses_clicked_lane_and_retains_binding`,
  `playlist_links::audio_import_uses_destination_only_while_attached`.
- Flaky only in the full parallel run (pass alone, here and in clean 14.2): `app::tempo_tapper_flash_repaints_the_pad`
  (global update status changed by other tests repaints the whole frame), `helper_install::melli_archive_validation…`.
- Result: `newfail.sh` shows the 17 of section 14 plus these two flaky tests.

**Order to finish:** commit the merge with only the merge files staged (`app.rs`, `updates.rs`, `feedback.rs`,
`vocal/engine.rs`, `helper_install.rs`, `HANDOFF.md` must stay unstaged for it), check and test again, commit the
second change, set the `ade` remote to https://github.com/ajdohaxhia/AQUILA.git, push both branches, read CI, then
run `aquila-release.yml`.

## 16. ML Studio v2026.11.14.3 merged (2026-11-14)

- Conflicts: `history.rs` keeps both rescale arms; `engine.rs` keeps AQUILA's `skipped` slot result plus 14.3's
  `record_delay`; `playlist.rs` takes 14.3's loop fitting (`add_audio_clip_fitted`, threaded through
  `add_audio_clip_in_fit`) with AQUILA's "Arranger edit" step; `updates.rs` and the NSIS installer keep AQUILA's
  text with version 2026.11.14.3; the guide and `github-release.json` take 14.3's text, named AQUILA. The new Helper
  visibility row reads "AQUILA Helper companion".
- Twelve UI tests new in 14.3 fail on a clean ML Studio 14.3 tree too and join the baseline: mixer layout
  (vintage seams, modern numbers, selected outline, separator, routing deck, traditional readouts, channel layout),
  menus (titles on first press, wheel rows, wide menus, nested plugin folders) and `recent::file_menu_section`.
- `newfail.sh`: the 17 of section 14 plus the two parallel-only flaky tests of section 15.

## 17. ML Studio v2026.11.16.4 merge — IN PROGRESS, paused for Codex (2026-11-16)

### State
- Branch `michael-lane`. Merge is **open**: `git merge --no-ff --no-commit origin/michael-lane` (MERGE_HEAD = 4da9381d, ML 15.1→16.4). Lemon `upstream/main` has nothing new.
- **Do not `git checkout`/`reset`/`merge --abort`** — about 35 conflicted files are already resolved by hand in the working tree.
- Last pushed/released AQUILA: ac430960, tag `aquila-v2026.11.14.3` (CI green on 3 OS).
- Version is already set to **2026.11.16.4**: packaging/github-release.json (tag v2026.11.16.4, title "AQUILA 2026.11.16.4"; `latest` is false, inherited from ML — set it to **true**), NSIS 2026.11.16.4, updates.rs VERSION 2026111604.

### Still conflicted (file: number of hunks)
```
crates/os-app/src/app.rs 20      crates/os-app/src/mixer.rs 11
crates/os-app/src/playlist.rs 9  crates/os-app/assets/native-effects-groups.json 8
THIRD-PARTY-NOTICES.txt 7        crates/os-app/src/prefs.rs 6
docs/user-guide.md 5             crates/os-app/src/history.rs 3
crates/os-app/src/views/menus.rs 3  views/playlist.rs 3  views/settings.rs 3
crates/os-engine/src/engine.rs 3 crates/os-engine/src/engine/pdc.rs 2
crates/os-app/src/plugin_menu.rs 2  plugin_window/mod.rs 2  project_plugins.rs 2
crates/os-app/assets/native-generators-groups.json 2   Cargo.lock 2
```
List them with `git diff --name-only --diff-filter=U` and `grep -c '^
### Resolution rules (applied so far, keep applying)
- Default: take ML's new logic/features, keep AQUILA names, labels, branding and AQUILA-only features.
- Text "ML Studio" → "AQUILA" in UI strings; keep author credits and license texts.
- **AQUILA must never contact michaellanemusic.de.** updates.rs is already resolved: no network, manual check only shows the GitHub releases URL. feedback.rs keeps the GitHub issue link (not ML's Discord).
- If an AQUILA-only test breaks because of ML changes, fix the test, not shared ML code.
- Hints for open files:
  - **prefs.rs**: AQUILA keeps ROUTE_EDGE_SCROLL, ROUTE_RACK_SAMPLES, TEST_CHECK and its labels ("Select linked controls automatically", "Name channels after their sample or plugin", "Use the high-performance power plan"); take ML's other additions. AUTO_CHECK_UPDATES/AUTO_DOWNLOAD_UPDATES appear twice (≈ lines 304/308 and 675/677) — deduplicate.
  - **history.rs**: h1 needs **both** AQUILA's `RackSide` and ML's `Rows` (with new `ara_links` field). h2/h3: keep AQUILA's `track_io_of`, adopt ML's new `route: Option<(u16,bool)>` parameter on `add_channel`/`insert_channel` (uses `crate::sample_route::with_route`); keep replace_channel/timebase/project_info/project_settings wherever AQUILA has them. plugin_menu.rs calls must match (ML side passes `route`).
  - JSON group files / THIRD-PARTY-NOTICES / user-guide: union of both sides, AQUILA naming.
  - Cargo.lock: take either side, then let cargo regenerate.

### After all conflicts are resolved
1. `grep -rn '^<<<<<<<\|^>>>>>>>\|^=======$' crates plugins packaging docs` must be empty.
2. Build check on the external disk (needs `/Volumes/aquilabuild` mounted from `"/Volumes/SanDisk EXTREME SSD/aquila-build/aquilabuild.sparseimage"`):
   `./chk.sh check --workspace --lib --bins --tests` (or `chk-fast.sh` for incremental).
3. Tests: `work/newfail.sh --workspace --lib --bins --tests --no-fail-fast` → prints failures not in `work/base-sorted.txt` (log in work/last.log).
   Classify each new failure on a clean ML tree: `git archive 4da9381d | tar -x -C /Volumes/aquilabuild/work/ml164src`, rsync it into `/Volumes/aquilabuild/tree`, run the same cargo test with the same CARGO_TARGET_DIR. Fails on ML too → add to baseline with reason here; passes → fix AQUILA. Batch test names after `--`. tempo_tapper and Melli archive tests are flaky only in parallel.
4. Windows-only code can't compile on Mac: scan every plugin's host-link `match cmd` (cfg `plugin_windows`) for missing `os_hostlink::Cmd` variants, and Windows-only tests for new struct fields.
5. `grep -rn michaellanemusic crates/os-app/src` → only test refusals allowed.
6. Commit "Merge ML Studio v2026.11.16.4 into AQUILA" (end with `Co-Authored-By:` line), **only after the user confirms**.
7. Push to `ade` (michael-lane and main), check CI (`gh run list -R ajdohaxhia/AQUILA`). Step "Test" gates the run now (no continue-on-error): a red test turns CI red, so a green run means the tests passed.
8. When green: `gh workflow run aquila-release.yml -R ajdohaxhia/AQUILA --ref michael-lane -f version=2026.11.16.4` → tag aquila-v2026.11.16.4. Update README version line. (The version is required since 11 December 2026, §25.9.)

### Do not
- `rm -rf` on /Volumes/aquilabuild (leave removals to the user; use new dirs).
- Generate or embed signing keys.

### Codex continuation (2026-11-16)
- Conflict markers resolved; workspace check passed on macOS. ML Plasma's native build was placed at `/Volumes/SanDisk EXTREME SSD/aquila-build/ml-plasma-merge-161604` because `/Volumes/aquilabuild` fell below its 6 GiB native-build preflight threshold. Set `ML_PLASMA_NATIVE_DIR` to that path when using the build scripts.
- Clean ML `4da9381d` full test comparison: seven `audio_edits::tests`, `warp::tests::legacy_tuned_warp_recovers_original_controls`, and `zipped::tests::audio_edits_portable_pending_revision_keeps_history_and_source` fail because the signed vocal tuning engine is absent. `helper_install::tests::melli_archive_validation_and_owned_extraction` and `app::tests::tempo_tapper_flash_repaints_the_pad` are parallel flakes. `app::tests::transport_clock_digits_share_a_bottom_line`, `mixer::tests::mixer_track_menu_renames_and_applies_custom_color_with_undo`, and `plugin_downloads::tests::catalog_browser_search_and_layout` also fail on clean ML in this environment. These 14 names were added to `/Volumes/aquilabuild/work/base-sorted.txt`; upstream log: `/Volumes/aquilabuild/work/ml164-full-tests.log`.
- Final full AQUILA run before the last fixes: 3,327 passed, 44 failed, 143 ignored. After comparing against clean ML and the existing baseline, the six remaining AQUILA-specific failures were addressed; focused reruns passed: 26 attached-mixer tests, 5 playlist header-drop tests, animation and fine-drag tests, and the small-effects layout test. A full suite was not rerun after those last focused fixes. The header-drop fix also adds a regression check that redo rehosts a dropped plug-in.
- Packaging Python tests: 27 passed. Windows host-link scan found no missing command variants; Windows-only struct literals were inspected but not compiled on Windows. Conflict-marker scan is clear. No merge commit or push has been made; section 17 requires user confirmation before committing.

## 18. ML Studio v2026.11.17.3 merged (2026-11-18)

- Merged ML 17.1–17.3 (1e1823b5). AQUILA version 2026.11.17.3 (`latest: true`). The 16.4 release was never published; this one supersedes it.
- 20 new ML plugins (`plugins/ml-*`) are linked in; their `Spec`s get AQUILA's `blank: None, locate: None`. New host-link `Cmd::StateEdit` = 17 (AQUILA shifted SampleFit to 16); every plugin `match cmd` has the arm, including AQUILA-only smith, lemon-slicer, lemon-drop.
- ML no longer publishes its factory template (`ML Mix Template.flp` is gitignored upstream). AQUILA keeps `Lemon Starter.flp` as the factory template; code, packaging and tests point to it, and only the old "Lemon Studio" category copy counts as legacy.
- Mixer: **Delete** keeps AQUILA's `delete_track` (refills the end, undo restores colours/icons, automation follows). ML's `delete_inserts` (mixer_delete.rs) runs for **Trim** only; its keyboard test is `#[ignore]`d with the reason. AQUILA test assertions that ML had rewritten to "Delete reduces the count" are restored.
- Engine: slide events carry both AQUILA's `colour` and ML's `slide_levels`.
- Piano roll follows ML's new gesture: Ctrl+Shift+click toggles, Ctrl+click selects only that note. Warp Ctrl+wheel zoom eases in AQUILA (test switches animations Off).
- Build: the `aquilabuild.sparseimage` no longer mounts. Paths with spaces (the SSD, Xcode on the SSD) break autoconf/CMake, so build in a copy on the internal disk:
  `rsync -a --exclude .git --exclude target ./ /Users/ade/aqbuild/tree/` then in that folder
  `DEVELOPER_DIR=/Library/Developer/CommandLineTools CMAKE_GENERATOR=Ninja PYTHON=python3 CARGO_TARGET_DIR=/Users/ade/aqbuild/target cargo test --workspace --lib --bins --tests --no-fail-fast`.
- Tests on macOS: 3446 pass, 56 fail. 44 also fail on clean ML 17.3 (`/Users/ade/aqbuild/mlfails.txt`); the other 12 already failed before this merge (add_audio_and_automation_clip_channels, browser_commands_jump_into_the_browser, playlist_time_markers, settings_window, tempo_tapper_window, toolbar_buttons_left_and_right, optional_parameters_tab…, slot_plugin_parameters…, declarations_match_the_settings_pages, lemon-small-fx menus_offer_reset… and the_effects_are_described_whole, linked_effects_save_wrapped_and_reopen).

## 19. Lemon Studio upstream merged (2026-11-18, upstream/main 6dfa0b3e)

- Taken: recording fixes (edits made during a take stay; a growing take clip leaves a taken track), `leave_project` (opening/New forgets the old project's interface state; AQUILA's smart cancel, mixer layout, harmony and references are kept in it), clips of every arrangement follow pattern moves, event editor / container / palette / "most recent" parameters follow moves, channel colour `for_channel`, plugin hold timing and the 0.1 ms parameter read, default recording input fixes.
- Not taken: Lemon's multi-output plugins (b42b1d8c). AQUILA already has ML Studio's multi-output design (`extra_outputs`/`extra_output`, instrument workers, `aux_pad`); the two are incompatible. multicore.rs stays deleted.
- Not taken: Lemon's solo-by-track-id (88c73d7d); AQUILA's solo logic (locked tracks, `audible`) stays index-based.
- The split workflow no longer remaps inactive arrangements by hand, since `renumber` now covers every arrangement.
- Tests: no new failures compared with section 18 (`added_mixer_tracks_save_and_reopen` fixed).

## 20. State at handoff (2026-11-24)

### Where things are
- Repo: this folder (SSD), branch `michael-lane`, clean. HEAD 2372e959, pushed to `ade` (github.com/ajdohaxhia/AQUILA) as both `michael-lane` and `main`.
- Commits since the 16.4 work: cf183e30 (merge ML 17.3), de84212e (merge Lemon), 7013321a (README + release script), 28e66d82 (Windows ChannelInfo `icon` fix), c08ee485 / 2372e959 (script robustness, Linux release on Ubuntu 24.04).
- CI 44257327611 on 28e66d82: green on Windows, Linux and macOS. 2372e959 changed only workflow/README/script.

### Release aquila-v2026.11.17.3 — INCOMPLETE
- Published with Windows zip, Linux tar.gz and SHA256SUMS. **macOS Apple silicon and Intel are missing**: in both release runs (44355216614, 44367306285) the macOS jobs were cancelled while waiting for a GitHub runner (no logs, capacity problem, not code).
- To finish: re-run only the failed jobs, which also re-runs Publish (it uploads with `--clobber` and rewrites the notes):
  `gh run rerun 44367306285 --failed -R ajdohaxhia/AQUILA`
  or a fresh `gh workflow run aquila-release.yml -R ajdohaxhia/AQUILA --ref michael-lane -f version=2026.11.17.3` (the version is required since 11 December 2026, §25.9). Check afterwards that the release lists 4 files plus SHA256SUMS.
- The Linux build now needs glibc 2.39 (Ubuntu 24.04+), because GCC 11 on 22.04 rejects ML's NAM engine C++. README says so.

### Parents
- **ML Studio: `origin` (github.com/Dorfhaus/ML-Studio) returns "Repository not found"** as of 2026-11-24 (deleted, renamed or made private). Last merged: 1e1823b5 = ML 2026.11.17.3. Find out where ML moved before the next sync; the full history up to 17.3 is already in this repo.
- **Lemon Studio: `upstream/main` has 94 new commits** not merged yet. Merge as in section 19; Lemon's multi-output and solo-by-id remain incompatible with AQUILA's ML-based design and are left out (revert those parts, keep the rest).

### Tools
- `packaging/release-when-green.sh [commit] <version>`: waits for that commit's CI run, starts aquila-release.yml only if green. The version is required (e.g. `2026.12.8.1`); without it the script exits with 2. Keeps the Mac awake (`caffeinate`) and survives network errors. Log it with `nohup ... > /Users/ade/aqbuild/release-when-green.log 2>&1 &`.
- Local build/tests: copy to `/Users/ade/aqbuild/tree` (section 18 command). `/Users/ade/aqbuild/mlfails.txt` = failures on clean ML 17.3; `fails3.txt` = AQUILA's after the Lemon merge (56, none caused by merges). `/Users/ade/aqbuild/ml173` and `pre` are scratch trees and can be deleted.
- Windows-only code can't be compiled on the Mac: after a merge, grep struct literals (`ChannelInfo {`, `NoteLevels {`, `SlotPlugin {`, `Spec {`) and every plugin `match cmd` for new fields/variants before pushing.
- The ML-inherited workflow `release.yml` ("Release", scheduled) always shows "skipped" in AQUILA; it is harmless and can be disabled.

### Rules (unchanged)
- No contact with michaellanemusic.de; keep all credits and licenses; no signing keys.
- Commit, push and release only after the user confirms.


## 21. Lemon synchronization and supplied ML sources (2026-11-24, in progress)

- Owner authorized conflict resolution, commit and push to AQUILA.
- Working merge targets Lemon `ce48717e` first (62 reachable commits after the previously merged `6dfa0b3e`). The later control-plane/session split through `349c6ba8` still needs integration. Do not report full Lemon parity until that is complete.
- Preserved AQUILA's ML engine/multi-output design, index solo, UI, extension and update-server guards. New SoundFont player, Windows 32-bit VST2 bridge, plugin edit notifications, import/audio fixes, tempo menu, browser waveform metadata and clip brush are being integrated. Host-link `Edited` is 18, keeping BrowseSample/SampleFit/StateEdit at 15/16/17.
- Sources supplied by owner remain in Downloads. `ML Studio Source.zip` and `ML Studio Source (1).zip` have identical content. Both Mac archives also have identical content. Ignoring CRLF, only five paths differ between groups. Generic archives have maintenance build 2026112002, Mac archives 2026112402. The Mac source changes include plugin input-queue priority and its regression test, plugin window checks, update version, and omission of the visualizer worker source ZIP.
- Mac source extracted separately into `/Users/ade/aqbuild/ml-source-2026112402` for comparison. These new ML sources have not been merged into AQUILA yet.
- Current verification copy is `/Users/ade/aqbuild/lemon-sync`. Native Plasma cache is `/Users/ade/aqbuild/lemon-plasma-native`. Logs are `lemon-check.log`, `lemon-core.log`, `lemon-half.log` in /Users/ade/aqbuild. Plugin checks in `plugin-sync.h7oU9K/tests.log` passed 118 tests (one ignored).


### Verified pre-control-plane integration

- `cargo check --locked -p os-app --tests` passed on Apple silicon with native ML Plasma built from source.
- Engine tests passed 464, failed 0, ignored 11. Host-link tests passed 4. SoundFont/Sampler/Press tests passed 118, failed 0, ignored 1. Notices tests rerun after completing missing dependency licences.
- Upstream device playback test requires explicit `OS_SIM_DEVICE=256@48000` and is ignored in the normal parallel suite. Windows i686 bridge test is wired into CI. Windows/Linux runtime verification is pending.
- Supplied newer ML sources change at least 303 paths already tracked in the last merged ML 17.3 base. They need a separate merge after the Lemon architecture work.

## 22. Lemon control-plane merge paused at owner's request (2026-11-25)

### Git and working tree

- Checkout: this repository, branch `michael-lane`. HEAD `176cedea260c336cfcebdcc0180610afe5a06d49` is published on both `ade/main` and `ade/michael-lane`.
- A merge of `upstream/main` `349c6ba832c683c5e7bbbdf06edcf5e400efdcfe` is **in progress**. `MERGE_HEAD` is present. Git reports no unmerged entries, but this only means paths were staged; the integration is incomplete and does not compile. Do not commit or push it as complete.
- Approximately 681 paths are modified/staged. Preserve both staged and unstaged work, including untracked `crates/os-session/src/ml_patch.rs`. Inspect `git status --short`, `git diff`, `git diff --cached`, and `git diff --cached --check` before resuming. Several files have trailing blank-line warnings.
- Work stopped during edits. In particular `crates/os-app/src/lib.rs` has a standalone `pub` at approximately line 165, an incomplete edit that must be repaired. `crates/os-engine/src/engine.rs`, `crates/os-engine/src/engine/audit_tests.rs`, `crates/os-session/src/locked.rs`, and `crates/os-session/src/session.rs` have unstaged changes. Review and preserve them.
- Owner requested stop and handoff. No commit or push was made for this second merge.

### What was integrated so far

- New `os-session` crate and `lemonstudio` launcher introduced, while retaining AQUILA's desktop shell and ML-based multi-output, solo and custom plugins.
- `State` owns one shared `Session`; a project-only session has a disabled transport for GUI, while AQUILA's existing GUI transport owns audio. `follow.rs` contains an unverified `App::host` adapter intended to synchronize command edits, plugin hosts and GUI transport. Session direct project writes have a compatibility `DerefMut` which marks writes.
- Desktop undo was adapted around a shared session history with GUI snapshot handling. Desktop RPC undo/redo defers through GUI history after session authorization. Plugin editor and touch-note calls were partially migrated to `EditorHost` and GUI transport.
- Session capture/monitor/pickup statics were moved toward shared ownership with GUI shims. Verify recording and ASIO input device selection, and ensure there is only one set of capture rings.
- Lemon's arbitrary extra output routing conflicts with AQUILA's engine. Session rejects the incompatible `SetChannel` outputs operation rather than silently claiming it worked. Preserve AQUILA's consecutive extra-output implementation, and validate normal plugin routing.
- UI conflict resolution retained AQUILA's legacy UI modules; Lemon's new `*_ui` sources were retained but many are not currently compiled. The command-based UI migration and full parity therefore remain outstanding.
- The prior published CI run `45469126783` failed on Windows because `os-vst2::abi::op::OUTPUT_PROPERTIES` was missing. A staged fix adds `0x22`; Linux was green, macOS was cancelled. Windows needs a fresh build.

### Verification and continuation

- Before the latest interrupted edits, `cargo check -p os-session --offline` passed with default features (log `/Users/ade/aqbuild/split-default5.log`) and `cargo check -p os-session --no-default-features --offline` passed (log `/Users/ade/aqbuild/split-check4.log`). Both must be rerun on the current tree.
- The last app check against a scratch copy failed with 314 errors (log `/Users/ade/aqbuild/split-app.log`). Subsequent edits addressed some errors, but no later full app check completed. Expect missing module exports, plugin editor APIs, State/Session borrowing and history/transport interface mismatches.
- Build from a copy without spaces. Sync into `/Users/ade/aqbuild/split-check`, then set `DEVELOPER_DIR=/Library/Developer/CommandLineTools PYTHON=python3 ML_PLASMA_BUNDLE_MACOS_AARCH64=/Users/ade/aqbuild/target/debug/build/ml-plasma-f7022116b0af3b77/out/plasma.zip CARGO_TARGET_DIR=/Users/ade/aqbuild/target`. Run `cargo check -p os-session --offline`, the no-default-features check, then `cargo check -p os-app --offline`. The bundled Plasma zip is an existing local artifact; a fresh native build can instead use a new space-free `ML_PLASMA_NATIVE_DIR`.
- Agent findings to verify: plugin windows, presets and Session host method signatures remain incomplete; `follow.rs` previously referenced `params_ui` and `container_ui` which were absent from `lib.rs`; GUI Session commands and live playback must reach the GUI transport; restored UI modules still need command migration. Do not mark parity by merely recording Lemon as a merge parent.
- Supplied ML source archives remain in Downloads. The Mac archive was extracted to `/Users/ade/aqbuild/ml-source-2026112402`; its changes from the previously merged ML 17.3 base have not been merged. See section 21.
- After compilation, run meaningful session, GUI, host-link, plugin and audio tests, check Windows-specific struct literals and plugin command matches, review third-party notices, verify no contact with michaellanemusic.de, then commit and push to both AQUILA branches as the owner previously authorized.

## 23. Lemon control-plane merge: continuation 2026-11-25

### State
- The Lemon merge of `upstream/main` `349c6ba8` is still **open** (`MERGE_HEAD` present, ~682 staged paths, nothing committed). The tree compiles as far as **`os-session` (clean, 0 errors)**; **`os-app` still has 196 errors**. The owner asked to finish this merge and only then merge ML Studio's new sources (see below).
- ML Studio sources 2026.11.24.2 are in `/Users/ade/Downloads/ML-source` (four ZIPs, no Git repo; Mac archive VERSION `2026112402`). Already extracted at `/Users/ade/aqbuild/ml-source-2026112402`. **Not merged yet** — per the owner's decision it comes after the Lemon merge. A three-way merge is needed: base = the ML 17.3 tree already in this repo (`1e1823b5`), theirs = the 2026.11.24.2 snapshot, ours = AQUILA.

### Environment for checks (verified this session)
```
rsync -a --delete --exclude .git --exclude target ./ /Users/ade/aqbuild/split-check/
cd /Users/ade/aqbuild/split-check
export DEVELOPER_DIR=/Library/Developer/CommandLineTools PYTHON=python3
export ML_PLASMA_BUNDLE_MACOS_AARCH64=/Users/ade/aqbuild/target/debug/build/ml-plasma-f7022116b0af3b77/out/plasma.zip
export CARGO_TARGET_DIR=/Users/ade/aqbuild/target
cargo check -p os-session --offline   # passes
cargo check -p os-app --offline       # 196 errors
```
The bundled Plasma zip is **required**: without it the build script runs CMake against a stale cache and fails. Full logs: `/Users/ade/aqbuild/split-app-short.log` (short format), `/Users/ade/aqbuild/split-app2.log`.

### Fixed this session
- `crates/os-app/src/winit_keys.rs`: added from upstream's `crates/lemonstudio/src/winit_keys.rs` (`use crate::keys`), `pub mod winit_keys;` in `lib.rs`.
- `shell.rs`: `pub(crate) use macos::{… screen_state …}` so `lib.rs`'s re-export works.
- `settings_file.rs`: added `store()` (memory in tests, user file otherwise) for the session APIs.
- `lib.rs` wiring: `osc3/citrus/smith/slicer/drums` now `pub use os_session::…` + their `*_ui` modules; added `song_pos_ui`, `score_log_ui`, `clip_colors_ui`, `plugin_scan_ui`. `crate::song_pos::`/`crate::score_log::` call sites now point at the `_ui` modules.
- `State`: added `rack_views: HashMap<u64, follow::RackView>` (upstream field dropped in the merge); `follow.rs` uses `s.params.remap`/`s.params.last` instead of upstream's separate `tweaks` vector, `rack::remap_ui` instead of `remap_view`, `app::retime` instead of `retime_views`, and `container::show_level` (added to `container.rs`).
- `os-session::plugins::NO_LIBRARY` is now `pub`; `crates/os-app/src/plugins.rs` re-exports it.
- `Channel` literals: `lemon_icon: None` added in `app.rs`, `pattern_render.rs`, `playlist.rs`. `TimeMarker`/`AutoPoint` literals: `id: Default::default()`.
- **Do not compile `params_ui.rs` or `container_ui.rs`**: they are Lemon's UI and duplicate AQUILA's `params.rs`/`container.rs` (`E0592`, ambiguous names). AQUILA's legacy modules stay.

### Remaining (in order)
1. Plugin-host UI moved out of `Plugins` into `State.editors` (`EditorHost`): `row_at_screen`, `drop_file`, `cancel_sampler_track_step`, `close_if_open`, `open_window`, `set_detached`, `set_all_detached`, `set_editor_scale`, `rescale_window`, `refresh_known`, `take_known`, `stack`, `clip`, `idle`, `editor_open` — each call site must pass `&mut state.session.plugins`. `Hosted.window`/`rack_editor`/`detached`/`pending_editor_resize` became `EditorHost` state (`window_of`, `set_detached`, …).
2. `preview_jobs` (preset previews) has no home now: move it to `EditorHost` or `App`.
3. `plugins::browser_sample_to_plugin`, `plugins::load_slicer_loop` (session now offers `slicer_loop_state` + `set_state`), `plugins::fit_editor` (now `editor_host::fit_editor`), `mixer::track_ids`, `control::accept` (now `control_ui::accept`, done in `app.rs` only if it still compiles).
4. Duplicate-type seams: `crate::history::Snap` vs `os_session::history::Snap`, `crate::typein::Target` vs `os_session::typein::Target`, `container::Live`, `lemon_midi_out::Live` — prefer re-exporting the session type from the legacy module.
5. ~60 borrow-checker errors (`E0499`/`E0502`/`E0503`) from `State`'s `Deref` to `Session`: take a field out before calling, or borrow `session.plugins` once.
6. `record::Log`/`DUMPED` are private in `os-session::record`; make them `pub`.
7. Then: full workspace tests, Windows-only struct/`match cmd` scan, no michaellanemusic.de contact check, commit (owner confirmation), push, CI.

### 23.3 Aggiornamento: prima passata di `cargo test --workspace`

`cargo test --workspace --locked --offline --no-fail-fast` sulla copia `/Users/ade/aqbuild/split-check`: **139 test falliti** su 7 target (`lemon-small-fx` 3, `ml-mix-core` 4, `ml-utility-core` 1, `os-app` ~100, `os-session` 5, `os-theme` 1, `watermark` 1). Log: `/Users/ade/aqbuild/test-ws2.log`.

Corretti e riverificati:
- `lemon-small-fx`: nomi "ML …"/"Lemon …" accettati entrambi; i factory preset si cercano in `crates/os-app/factory-presets` e `crates/os-session/factory-presets`; menu About con il nome dello spec. Ora **63 passati, 0 falliti**.
- `ml-utility-core` (7 passati) e 3 di `ml-mix-core`: `ML_TOOLS_RENDER_DIR` cade su `std::env::temp_dir()` quando non è impostata. Resta `reference_match_reload_missing_and_callback_safety`: **una deallocazione nel callback audio** quando adotta una nuova reference (difetto reale, non corretto).
- Helper rack (`rack.rs`): `add_group`/`zip_rows`/`lock` specchiano progetto e lista mostrata; `set_mixer_track` passa da `control::run_edit`; `RBox::GroupSel/NewGroup/RenameGroup` ora scrivono i gruppi nel `Project` (`sync_groups`); `RCmd::Solo` registra un passo `MUTE_SOLO`, `GroupSel` no; `Cmd::PerfToggle` non registra più un passo. `control::tests::a_filter_group_and_performance_mode_are_no_step` passa.

Restano da portare (il grosso): i test os-app leggono dal `Project` stato che l'app AQUILA tiene in `State.mixer`/`State.rack`/UI (colori slot, gruppi, performance), quindi edit e undo non si vedono; molti comandi registrano passi che Lemon considerava di sola interfaccia; `os-theme::design::classic_is_unchanged` e i test skins/temi hanno la palette AQUILA vs quella del merge; guide Help senza i topic nuovi ("Visibility: ML Patch…"); nomi plugin/progetti misti ML/Lemon; 7 test `audio_edits`/`warp`/`zipped` richiedono il motore nativo "Vocal tuning"; `factory_folder` richiede FL Studio installato; `ai_control` fallisce sul parsing della status line HTTP locale.

### 23.2 Aggiornamento: anche `--all-targets` a zero errori

`cargo check --workspace --all-targets --locked --offline` esce con **exit 0, zero errori** (stessa copia `/Users/ade/aqbuild/split-check`); restano solo warning. I test sono stati **compilati, non eseguiti**.

- `crates/os-app/Cargo.toml`: `[dev-dependencies] os-session = { workspace = true, features = ["test-util"] }`. Le suite di os-app usano gli helper della sessione (`History::len`, `plugin_db::fake`, `capture::TEST_RECORDING`, `Transport::updates_for_tests`, `time::advance/set_clock`, ...).
- os-session: `capture::push_inputs` è disponibile con `test-util` (era `cfg(any(windows, test))`); `input_monitor::Monitor::render` passa a `cfg(any(test, feature = "test-util"))` e nasce `render_owned_for_tests(owner)` per le suite esterne.
- Suite Lemon riportate sull'architettura AQUILA: `Locked::new(...)` nelle 234 assegnazioni a `state.project`; `App.editors`/`EditorHost` al posto dei campi rimossi di `Plugins`/`Hosted` (`detached`, `rack_error`, `link`, `refresh_known`, `editor_open`); `vocal_edits` e `channels` letti dal `Project`; `History::entries(&SettingsStore::memory())`; `prefs`/`midi_in`/`transport`/`step_edit` presi da `os_session`; `crate::{locked, projects, midi_notes, project_io, knob_id}` ri-esportati in `lib.rs`; `presets`/`perform`/`song_pos_ui` al posto di `presets_ui`/`perform_ui`/`song_pos`; helper rack e `mixer::slot_names_of` aggiunti/ri-esportati.

### 23.1 Aggiornamento: 262 → 0 errori

Merge Lemon **ancora aperto** (`MERGE_HEAD` = `349c6ba8`), nulla committato/pushato. `cargo check -p os-app --offline` esce con **exit 0, zero errori** (verificato sulla copia di build `/Users/ade/aqbuild/split-check`, sorgenti identici).

**Porting finale**: `plugins/window_check.rs` usa ora `EditorHost` (`idle`, `set_detached`, `open_window`, `rescale_window`, `editors[row].window`); rimosso il blocco `pending_editor_resize` (la coda non esiste più nel nuovo `Frame`). `plugin_window::new_frame(...)` è il nuovo costruttore che incapsula il `FrameWindow` di piattaforma in `Box<dyn Frame>` (usato da `ml_patch`). `typein`: `knob_to_session`/`knob_from_session` mappano i `KnobId` condivisi; `Varispeed`, `ChanPitch`, `Strip` e i knob dei dialoghi Strum/Arp/PianoDlg non hanno equivalente di sessione (ritornano `None`/fallback).

**Nota**: il merge **non è committato**. Prossimi passi: `cargo check` dell'intero workspace, scan dei path Windows-only, controllo che nulla contatti michaellanemusic.de, poi conferma dell'owner prima di commit/push e del merge ML 2026.11.24.2.

**Scoperta chiave**: `Session.project` è `Locked<Project>`. Per separare i campi bisogna dereferenziare una volta: `let p = &mut *s.session.project;` (non `&mut s.session.project`, che presta tutto il `Locked`). Stessa cosa per `&*s.session.project` nelle letture.

**Regola d'oro per i borrow** (`State` fa `Deref` a `Session`, quindi ogni accesso via `s.campo` presta TUTTO `*s`):
- Campi di `Session` (prefissarli `s.session.` per farli separare dal resto): `project settings history control file path dirty sample_loads retimed plugin_edited loop_type loop_type_of touched samples fx_requests link_moves plugin_members plugins hosted_rows pending_plugin pending_open params midi midi_play midi_channel midi_out rpc_server loading missing zipping export pattern_render saved backup perform live_synced clip_colors song_pos pat_pos ext_pending ext_tempo_at rec audio_rec track_rec transport`.
- Tutti gli altri (`playlist rack mixer pattern tempo piano plugdb container palette events settings-ui …`) sono campi **di `State`**: restano `s.campo` e si separano da `s.session.*`.
- Esempio: `let p = &mut s.session.project;` + `s.playlist…` funziona; `let p = &mut s.project;` + `s.playlist…` no.

Completato:
- **EditorHost**: ogni call site di finestra plugin passa da `Plugins` a `EditorHost`, che vive su **`App.editors`** (`State` non ha `editors`). `strip_editor*.rs` espongono già `show_rack`/`close_rack`/`close_racks`/`validate_vertical_rack` con `pl: &mut Plugins`.
- `preview_jobs` su `EditorHost`; `browser_sample_to_plugin` aggiunto a `EditorHost`; `load_slicer_loop` riscritto con `slicer_loop_state` + `set_state`; `mixer::track_ids` era una chiamata morta, rimossa.
- Seam: `lemon_midi_out` → re-export della sessione (+ `mod lemon_midi_out_ui` in `lib.rs`); `container::Live` → re-export (`src` reso `pub` in os-session); `presets::Preset` → re-export; `history::Snap`: arm `Snap::Session` duplicato rimosso, `put` delega alla sessione; `control_ui` usa `crate::history::record`.
- os-session: `Plugins::prepare_preset`/`install_preset`; `Src::Mpe`; `input_monitor::Monitor.track` pub.
- `rack.rs`: `pattern.loop_off` → `pattern.loop_mode`.
- `plugins.added` prende lo store: `&state.session.settings` (`state.settings` è `SettingsUi`).
- `note_name`/`key_hint`/`keep_long`/`more_presets`/`History::entries` prendono `&crate::settings_file::store()`; `ticks_per_second` in `score_log_ui`; `ClipColors::of` in `clip_colors_ui`; `PANEL` in `song_pos_ui`; `Locked` in `os_session::locked`.
- Conversioni `typein::Target` ↔ `os_session::typein::Target` (`to_session`/`from_session`), usate da `follow.rs` e `container.rs`.

Restano:
1. **~96 errori di borrow** (`E0499/E0502/E0503`) dal `Deref` su `State`/`App`: scrivere i campi per esteso (`s.session.project` + `s.session.pattern`, `app.state.project` + `app.state.session.plugins`) o tirare fuori il valore in un `let` prima della chiamata mutabile. File: `mixer.rs` (13), `record.rs` (7), `rack.rs` (6), `app.rs` (6), `playlist.rs` (5), `audio_edits.rs` (5).
2. **`KnobId` duplicato** (`crate::knobs::KnobId` con impl UI vs `os_session::knob_id::KnobId`): `typein::to_session`/`from_session` falliscono solo su `Target::Knob`.
3. `plugins/window_check.rs` (7): riscrivere su `EditorHost` (`frames`, `open_window`, `rescale_window`, `close_if_open`).
4. `ml_patch/mod.rs`: `FrameWindow::new` non esiste più (aprire via `Frames`).
5. `editor_host.rs`: `Plugin::take_playback_request` rimosso/rinominato in `os_host`.
6. `app.rs:3213` e `app.rs:8028`: due chiamate con arità cambiata.

Verifica: `rsync -a --delete --exclude .git --exclude target ./ /Users/ade/aqbuild/split-check/`, poi in quella cartella `cargo check -p os-app --offline --message-format=short` con `DEVELOPER_DIR=/Library/Developer/CommandLineTools`, `PYTHON=python3`, `ML_PLASMA_BUNDLE_MACOS_AARCH64=/Users/ade/aqbuild/target/debug/build/ml-plasma-f7022116b0af3b77/out/plasma.zip`, `CARGO_TARGET_DIR=/Users/ade/aqbuild/target`.


## 24. Merge Lemon upstream/main 0720e512 in AQUILA: fix dei test e stato CI (2026-11-26)

Branch `michael-lane`, remote `ade` (`github.com/ajdohaxhia/AQUILA`; `origin`/Dorfhaus non esiste piu'). La CI parte solo con `workflow_dispatch` (o su `main`), quindi dopo ogni push va rilanciata a mano.

Commit:
- `9112c03d`: merge di `0720e512` (genitore `176cedea`), pushato.
- `021c06d2`: `ml_patch` e `winit_keys`, dichiarati in `lib.rs` ma mai committati (E0583 su un checkout pulito, CI macOS).
- `0449b8ec`: i due fix dei test control (sotto).
- Il commit di questo aggiornamento: nome del Trio, attese dei preset e questo file.

### 24.1 Cosa e' stato corretto

1. `control::tests::edits_in_a_plugin_s_window_are_undo_steps`: AQUILA tiene la cache dei parametri nell'app (`State.params`, `params_tick` in `crates/os-app/src/params.rs`), mentre undo/redo li impostavano solo via sessione (`Session.params`, mai letta dall'app). Dopo un undo il plugin tornava a 0.25 ma la cache restava a 0.7, e il gesto successivo registrava 0.7 come valore di partenza. `App::host_commands` (`crates/os-app/src/control/host_ui.rs`) ora riporta nella cache dell'app ogni valore che l'host ha davvero impostato (verificato con `Plugins::param_value(key, param) == v`, cosi' un plugin che rifiuta il valore non sporca la cache).
2. `control::tests::preset_loads_are_undo_steps`: `presets::auto_name` scriveva ancora la mappa ritirata `State.mixer.slot_names`, mentre il nome dello slot vive nel modello (`edit::mixer::slot_*`). Ora scrive `crate::edit::mixer::set_slot_label`, e `presets::side` legge `slot_label`; l'undo riporta il nome precedente ("Fruity Delay 3"/"ML Delay") e il redo "Bright".
3. Regressione vera del merge: `os_session::osc3::LEMON_TRIO` era rimasto `"Lemon Trio"` (upstream) mentre il plugin compilato si chiama `"ML Trio"` e `OLD_NAMES` registra gia' il rename (`"Lemon Trio" -> "ML Trio"`). `crates/os-app/src/lib.rs:164` fa `pub use os_session::osc3`, quindi **ogni** lookup del Trio nell'app (menu, `sync_osc3`, `project_plugins`, titoli) usava il nome sbagliato: `control::tests::a_replaced_generator_stays_replaced` non trovava il plugin. Costante portata a `"ML Trio"` (unica eccezione: le altre costanti stock - `ML Sampler`, `ML Citrus`, `Smith`, `Lemon Slicer`, ... - combaciano gia' con i descrittori).
4. `os-session` `presets::tests::old_built_in_folders_are_taken_over`: attese ferme ai nomi Lemon (`"Lemon Trio"`, `"Lemon Sampler"`) mentre le cartelle dei preset seguono il nome canonico del plugin (`folder_name(LEMON_SAMPLER)` = `"ML Sampler"`). Aggiornate a `"ML Trio"` e `"ML Sampler"`.

### 24.2 Verifiche (copia di build `/Users/ade/aqbuild/split-check`)

```
rsync -a --delete --exclude .git --exclude target "<progetto>/" /Users/ade/aqbuild/split-check/
export DEVELOPER_DIR=/Library/Developer/CommandLineTools PYTHON=python3 \
  ML_PLASMA_BUNDLE_MACOS_AARCH64=/Users/ade/aqbuild/target/debug/build/ml-plasma-f7022116b0af3b77/out/plasma.zip \
  CARGO_TARGET_DIR=/Users/ade/aqbuild/target
cargo test -p os-app --lib --locked --offline <filtro>
```

- `control::tests` (dopo `0449b8ec`): **64 passati, 2 falliti** (`ai_control` e `a_replaced_generator_stays_replaced`); prima dei fix erano 62/4.
- `control::tests::a_replaced_generator_stays_replaced`: **ok** dopo il fix del nome.
- `os-session` `osc3::` tests: **ok**; `presets::tests::old_built_in_folders_are_taken_over`: **ok** dopo l'aggiornamento delle attese.
- Log: `t-ctl13.log` (control), `t-trio.log` (trio/osc3/presets/project_plugins), `t-presets.log`.

### 24.3 Non regressioni e rosso residuo

- **Superato da §25.3 (2026-11-28):** era un vero bug del server MCP, corretto in `e2181106` (socket accettati resi bloccanti **e** chiusura senza reset: servivano entrambe le cose). Testo originale:
- `ai_control::tests::ai_control_auth_approval_commands_and_revocation`: **non** e' una regressione del merge. Fallisce sulla prima richiesta HTTP locale di questo host macOS, nel client `ureq`: `Error encountered in the status line: Invalid argument (os error 22)`. Renderlo bloccante gli stream accettati (ereditano `O_NONBLOCK` dal listener su BSD/macOS) non cambia nulla: tentativo revertito. Era gia' classificato ambiente/stale in §14 ("`ai_control` (local network)").
- I sei `project_plugins::tests` rimasti rossi erano quattro regressioni vere del merge e due attese stale: tutti corretti, dettaglio in §24.5.

### 24.4 CI e release

- Run `45890018739` e `45893023913`: cancellate (la prima per E0583, la seconda superata dai fix).
- Run `45894457693`: lanciata su `0449b8ec`; `45893023913` era quella seguita dal watcher `/Users/ade/aqbuild/auto-release.sh`, ora cancellata, quindi nessuna release e' partita.
- Lo step `Test` della CI era `continue-on-error: true`: Build/Bundle erano i soli passi che facevano fallire la run, quindi i fallimenti noti non rendevano rossa la CI. Dall'8 dicembre 2026 lo step non e' piu' non bloccante (§25.8.1): un test rosso fa rossa la run.
- Release `aquila-release.yml` **non ancora lanciata**: va dispatchata con `-f version=2026.11.26.1 -f publish=true` solo dopo una CI verde sul commit che si vuole pubblicare (`gh workflow run aquila-release.yml --ref michael-lane -R ajdohaxhia/AQUILA -f version=2026.11.26.1 -f publish=true`; dal 11 dicembre 2026 la versione e' obbligatoria, §25.9).

### 24.5 I sei `project_plugins::tests` rimasti rossi (2026-11-26)

Quattro regressioni vere del merge, due attese di test stale. Nessun test saltato e nessuna asserzione indebolita; le asserzioni su wrap/save/reopen restano quelle di prima.

1. `linked_effects_hall_visibility_keeps_host_available` e `linked_effects_tape_visibility_keeps_host_available` — **bug vero**. Le liste dei plugin leggono i flag `visible_plugin-hall` / `visible_plugin-tape` da `Plugins.settings`, ma `Session::new` costruiva `Plugins::default()` con uno store nuovo e scollegato: i flag erano ignorati finche' non partiva uno scan (`plugin_scan_ui` era l'unico punto che li collegava). `Session::new` ora passa lo stesso `SettingsStore` della sessione a `plugins` (`crates/os-session/src/session.rs`).
2. `ml_renames_restore_legacy_wrappers_without_substitution` — **bug vero** (rename). `plugins::slot_label` aveva perso la canonicalizzazione: uno slot o un progetto salvato col nome vecchio ("Lemon Sampler") restava vecchio invece di "ML Sampler". `slot_label` ora termina con `canonical_name` (`crates/os-session/src/plugins.rs`). La parte finale del test cercava il riverbero con `effect_index("Lemon Reverb")`, nome che nessun percorso di produzione usa (i riferimenti di progetto passano da `find`, che canonicalizza): la riga ora usa `"ML Reverb"` (attesa stale).
3. `project_saves_with_a_refusing_bus_effect_and_keeps_its_last_state` — **bug vero**. `Plugins::state` non rispettava piu' `state_fail` (l'hook che simula un plugin che rifiuta `save_state`): il salvataggio riusciva in silenzio invece di avvisare e conservare l'ultimo stato avvolto. Controllo ripristinato; e' lo stesso hook usato da `audit_fixes`.
4. `real_native_plugins_replace_the_open_recreations_and_back` — **bug vero**. `App::sync_osc3` (`crates/os-app/src/osc3_ui.rs`, il modulo vivo) chiamava `sync_osc3` senza la guardia `native_first()`, che esisteva solo in `crates/os-app/src/osc3.rs`, file non piu' compilato (`lib.rs` fa `pub use os_session::osc3`). Con i plugin nativi attivi la ricreazione del Trio tornava a essere ospitata. Guardia ripristinata nel metodo vivo.
5. `linked_effects_save_wrapped_and_reopen` — **attesa stale**. Il test prendeva il primo parametro editabile e pretendeva che il valore si spostasse: `ML Meter` non ha parametri editabili e il primo parametro di `ML Vocoder` ("Carrier") e' a passi, quindi 0.3 tornava al default 0.0. Ora il test prova i parametri editabili finche' uno si muove e salta gli effetti che non ne hanno.

Verifiche (stessa copia di build di §24.2, log `t-pp5.log`, `t-session.log`, `t-plugins.log`, `t-base.log`, `t-base2.log`):

- `cargo test -p os-app --lib project_plugins::`: **21 passati, 0 falliti**.
- `audit_fixes`: **ok**; `control::tests`: **65 passati, 1 fallito** (`ai_control`, §24.3).
- `os-session --lib`: **196 passati, 4 falliti**; filtro `plugin` di os-app: **105 passati, 4 falliti**. Gli otto rossi sono pre-esistenti: rifatti su un checkout pulito di `84834b9a` (`git archive HEAD` in `/Users/ade/aqbuild/base-check2`) falliscono identici (`ML Amp` senza categoria factory, `every_lemon_effect_is_built_in` senza `ML Patch`, fixture zip, frame di coda del transport, conteggi params, catalogo download, keyword help, cartelle factory), quindi non vengono da questi fix.
- File toccati: `crates/os-session/src/session.rs`, `crates/os-session/src/plugins.rs`, `crates/os-app/src/osc3_ui.rs`, `crates/os-app/src/project_plugins.rs`.

### 24.6 CI sui sei fix (commit `2e690c2b`, 2026-11-26)

- Push su `ade/michael-lane`: `2e690c2b` (i sei fix + §24.5).
- CI dispatchata a mano su `2e690c2b`: run `45903363010` — **rossa**: `Windows: Build`, `Linux: Build`, `macOS: Build the session alone`. (In parallelo il workflow "Check public source for Google API keys" sullo stesso push e' verde.)
- `macOS: Build the session alone` (`cargo check -p os-session --all-targets`) fallisce con `E0609: no field state_fail on type &Plugins` (`plugins.rs:1033`): la mia correzione del punto 3 usa `self.state_fail`, ma il campo e' `#[cfg(any(test, feature = "test-util"))]`. Fix locale **non committato**: la stessa `cfg` sulla guardia in `Plugins::state`. Con la `cfg`: `cargo check -p os-session --all-targets` ok e `project_plugins::tests::project_saves_with_a_refusing_bus_effect_and_keeps_its_last_state` ok (log `t-cfgfix.log`); il loop `--no-default-features` della CI non e' stato rifatto in locale (lo shadow build ha bisogno di `ML_PLASMA_BUNDLE_MACOS_AARCH64`), quindi va verificato con un nuovo commit + dispatch.
- `Linux: Build` e `Windows: Build` falliscono per le stesse cinque `E0*` gia' presenti sul commit precedente `84834b9a` (merge, non questi fix): `Hosted.window` (`browser.rs:553`), `Plugins::open_window`/`close_window` (`playlist.rs:6495`), `From<transport::Drops>` per `dropout_log::Drops` (`app.rs:2195`), `Option<Box<dyn Any>>` vs `Option<Unpinned>` (`app.rs:3100`). Sono percorsi di codice solo Linux/Windows (x11/windows) rimasti indietro rispetto a `os-session` dopo il merge: la CI restera' rossa finche' non vengono sistemati.
- Conseguenza: nessuna release lanciata (`aquila-release.yml` richiede CI verde).

### 24.7 Build Linux/Windows: cause e correzione (2026-11-26)

I due job Build non dipendono dai sei fix: sono API del merge rimaste indietro rispetto ai moduli upstream. Corretti tutti i punti.

**Windows (`Windows: Build`, os-session).** `crates/os-session/src/device.rs` e' quello nuovo di Lemon (`Mix::block(frames)` e `Mix::set_width(pairs)`, nessun `DeviceBlock`, nessun `playback_at`), ma `device/asio.rs` e `device/wasapi.rs` erano ancora le copie ML Studio sulla vecchia API (`prepare_outputs`, `block_at`, `Mix::headphones`, `MAX_OUTPUT_CHANNELS`). Portati alla nuova API:

- ASIO: tolto `headphones.set_rate` (la correzione cuffie vive nel layer di `os-app`, non in `os-session`); cap output `2 * MAX_OUTPUTS`; `mix.set_width(channels.div_ceil(2))`; il callback legge `mix.width` prima di `mix.block(frames)` e scrive i campioni interleaved (`i * width + ch`).
- WASAPI: tolto `headphones.set_rate` e `playback_at` (la nuova `Mix::block` non lo prende); `mix.set_width(s.channels.div_ceil(2))`; `write` prende la slice interleaved e la larghezza.
- Test dei due backend aggiornati alla `Mix` interleaved (stessi valori e stesse asserzioni di canale).

**Linux (`Linux: Build`, os-app).** Il merge ha spostato le finestre dei plugin da `Plugins`/`Hosted` a `EditorHost` (os-app), ma i percorsi x11 usavano ancora i campi vecchi:

- `browser.rs`: i frame per il drop di campioni vengono da `self.editors.editors` (non da `Plugins::hosted[].window`).
- `playlist.rs` (`Cmd::WaveSize`): `app.editors.close_window` + `app.editors.open_window` al posto di `Plugins::close_window`/`open_window`.
- `app.rs` (dialogo aperto): `self.editors.frames.unpinned()` restituisce il `Box<dyn Any>` atteso dal campo, invece del tipo x11 diretto.
- `app.rs` (dropout log): conversione esplicita `transport::Drops { feeder, plugin, device, heard }` -> `dropout_log::Drops { empty, plugin, device }`; il `From` implementato e' solo per `os_session::transport::Drops`.
- `layout.rs`: snapshot/restore delle finestre editor leggono e scrivono `EditorHost::editors` (posizione, detached, open) e passano l'host a `project_snapshot`; aggiornati i cinque chiamanti e il test Windows-only di `transport.rs`.

Verifiche locali (macOS, stessi env di §24.2):

- `cargo check -p os-session --all-targets`: **ok**.
- `cargo check -p os-app --all-targets`: **ok** (57 s, solo warning pre-esistenti).
- I file Windows-only `device/asio.rs` e `device/wasapi.rs` sono stati parse-checkati con `rustfmt --edition 2021` (ok); la compilazione vera per Linux/Windows resta affidata alla CI, perche' su macOS quei rami `cfg` non vengono compilati.
- La `cfg` su `state_fail` in `Plugins::state` e' inclusa in questo commit (fix del job macOS).

### 24.8 Secondo giro CI (commit `9f5639c2`, run `45912022368`)

- **Linux: `Build` verde**, quindi i fix os-app Linux compilano. **macOS: `Build` e `Build the session alone` verdi**, quindi la `cfg` su `state_fail` e' corretta.
- Tutti e tre i job falliscono in `Build the session with features off`: `Plugins::prepare_preset` usava `os_vst3::ara::State::is(data)` anche senza la feature `vst3`. La clausola ora e' dietro `#[cfg(feature = "vst3")]` (con `false` quando la feature e' spenta). La matrice locale `cargo check --locked -p os-session --no-default-features` piu' ognuna delle dieci feature di `ci.yml` (vst3, vst2, export-flac, export-mp3, export-ogg, midi-io, device, fl-native, rpc) e' verde.
- **Windows: `Build`**: `os-session` (ASIO/WASAPI) compila; falliva `os-app` con dieci errori della stessa migrazione delle finestre: `Plugins::update_chop_workspace`, `window_of`, `move_docked`, `close_racks`, `wave_size`, `move_into_workspace`, `Hosted::rack_editor`, `plugin_window::new_frame`, `first_position` e `LiftInput`. Correzioni:
  - `update_chop_workspace` e `wave_size` ora vivono in `EditorHost` (il primo conserva `chop_workspace` e rifitta la finestra di ML Chop via `chop_placement`; il secondo imposta la preferenza e riapre la finestra come fa il ramo Linux, cosi' `open_window` riapplica `wave_zoom`).
  - `window_of`, `move_docked`, `close_racks`, `move_into_workspace` e `rack_editor` usano `EditorHost`/`Editor`; aggiornati `visualizer_video.rs`, `arrange.rs`, `detached.rs`, `win_clamp.rs`, `app.rs` (`clip_docked`).
  - `plugin_window::new_frame` non e' piu' `cfg(not(windows))` (il corpo aveva gia' il ramo win32); `first_position` e' quello gated, perche' su Windows arriva da `win32`. `LiftInput` e' definito su tutte le piattaforme (il trait `Frames` lo nomina sempre).
- Verifica locale: `cargo check -p os-app --all-targets` verde; `os-session --no-default-features` verde; i file Windows-only passano `rustfmt --edition 2024` (solo parse, non tipi). La compilazione Windows vera sara' la run sul commit successivo.
- Release ancora non lanciata: serve una CI verde sul commit da pubblicare.

### 24.9 Terzo giro CI (commit `d81f584e`, run `45916885025`)

- **Linux: verde** e **macOS: verde**, tutte le step (`Build`, sessione sola, feature spente). Il fix `os_vst3` e' quello giusto.
- **Windows: `Build`** arriva a un solo errore, un `E0502` in `align_channel_editors`: `let s = &mut self.state` convive con `self.plugins.scale`, che passa per `Deref<Target = Session>` e quindi prende in prestito tutto `*self`. Ora legge `s.plugins.scale` (stesso prestito di `s`); `self.canvas_off` resta un campo diretto di `App`. Gli altri dieci errori della migrazione sono spariti.
- Prossimo passo: commit di questa riga, push, nuovo dispatch; il job Windows e' l'unico ancora da confermare.

### 24.10 Quarto giro CI (commit `5b445312`, run `45933477330`)

- **Linux e macOS: verdi** (Build, sessione sola, feature spente, bundle, test non bloccanti).
- **Windows**: la `lib` compila (il fix `s.plugins.scale` era giusto); falliscono gli **otto errori dei test Windows-only**, rimasti sulle API pre-migrazione:
  - `visualizer_video.rs` e `legacy_vst.rs`: `app.state.project = ...` assegnava un `Project` a `Locked`; ora `*app.state.project = ...`.
  - `visualizer_video.rs`: `plugins.added(key)` vuole lo `SettingsStore`; ora `app.state.session.plugins.added(&app.state.session.settings, key)`.
  - `strip_editor.rs`: il test di creazione rack usa un `EditorHost::default()` e `editors.show_rack(&mut plugins, ...)`, poi legge `editors.editors[&key].rack_editor/rack_error`.
  - `transport.rs`: `a.plugins.idle(...)` e' diventato `a.editors.idle(&mut a.state.session.plugins, ...)`.
- Verifica locale: `cargo check -p os-app --all-targets` verde su macOS; i quattro file passano `rustfmt --edition 2024`. I test Windows-only non sono compilabili localmente (serve MSVC), quindi la conferma viene dalla run successiva.





## 25. Dai test rossi nascosti alla CI verde davvero (2026-11-27 – 2026-11-29, chiuso)

**Il problema.** La CI risultava verde solo perché lo step `Test` di `.github/workflows/ci.yml` era `continue-on-error: true`. Su `7e4f7ae1` i test os-app rossi erano 75 su Linux e 72 su Windows, e su macOS lo step si fermava a `ml-mix-core`, quindi le altre crate non giravano nemmeno. Dal 2026-11-28 lo step usa `--no-fail-fast` e mostra ogni crate. Su `a246cd1c` **tutte le crate sono verdi su tutti e tre i sistemi**.

### 25.1 Andamento della CI

| Commit | Run | macOS | Linux | Windows | Note |
| --- | --- | --- | --- | --- | --- |
| `7e4f7ae1` | — | si fermava a `ml-mix-core` | 75 | 72 | solo os-app contato |
| da `810c7742` a `401961be` | `46063618396`, `46144345722` | — | circa 17 | 15–17 | valori approssimativi |
| `6043b9a4` | `46144852973` | 12 | 14 | 13 | rosso solo os-app |
| `49cff42a` | `46162601507` | annullato | 4 | 2 | macOS annullato dalla run successiva (regola di concorrenza) |
| `e2181106` | `46167218364` | 0 | 2 | 3 | |
| `a246cd1c` | `46190292521` | **0** | **0** | **0** | os-app: 1725 macOS, 1716 Linux, 1748 Windows |

Una run si chiudeva sempre con "success" finché restava `continue-on-error`: i numeri qui sopra vengono dai log dello step Test (§25.7).

### 25.2 Decisioni dell'owner in questa fase

- **2026-11-27, direzione:** AQUILA segue Lemon Studio e non più ML Studio, il cui repo non esiste più. "Mantieni ciò che abbiamo di ML-STUDIO finora": niente di ML si toglie per risolvere un conflitto; si tengono entrambi (per esempio con etichette distinte) oppure il comportamento ML, adattando il test Lemon.
- **2026-11-28, watermark:** i sorgenti venuti da ML portano il titolare "Michael Lane" (§25.3, `6043b9a4`).
- **2026-11-27, funzioni dopo i test verdi:** puntare su funzioni che le altre DAW non hanno e che rendono il lavoro molto veloce: un vocal rack che mixa la voce da solo, il mix assistant, un server MCP completo (§25.8).
- **2026-11-29:** pubblicare anche le nuove release (§25.9).

### 25.3 Correzioni al prodotto (bug veri), per commit

- `bfe1fa0d`, `2118330a`, `d6c8d30b`, `810c7742`: prima ondata dopo il merge Lemon. Quasi tutto nasceva da campi doppi tra `State` (l'app, la verità di AQUILA) e `Session` (Lemon), §25.5. Toccati: `song_pos_ui.rs`, `typein.rs` (`set_tempo` registra `Snap::Tempo`), `score_log_ui.rs`, `app.rs` (colori delle clip sincronizzati con la sessione, il tap del tempo si unisce a `Run::Tap`, presa delle note con Paint/Select, `PickerOpen` apre il menu dei plugin), `tempo_menu.rs` (voce "Type in BPM..."), `mixer.rs` (nome dello slot dal progetto prima di tutto), `remote.rs` e `container.rs` (rispecchiano `link_moves` e `plugin_members` nella sessione), `control_ui.rs` (gli id vengono assegnati prima di `control::edit`), `ml_patch/core.rs` (riesporta `os_session::ml_patch` invece di una copia), `prefs.rs` (l'etichetta ML "Multithreaded mixer processing" era doppia: rinominata; su Linux `AUDIO_PRIORITY` saltato insieme alla sua etichetta), gruppi factory con "Lemon SoundFont Player", `os-theme` (`trad_meters` condiviso tra `design.rs` e `fl.rs`).
- `b1b3cd49` (os-session): ML Patch tra i built-in, categorie factory per gli effetti ML, `.lmn` tra i `PROJECT_EXTS` della sessione (prima uno zip con un progetto AQUILA non si apriva).
- `acd13987`: l'estrazione di Melli riceve il controllo di annullamento invece di leggere un flag globale.
- `f576f726` + `f9f53499`: merge di Lemon `upstream/main` `0aa419ce`. Conflitti risolti così: `live.rs` (versione Lemon con `any` più il `clear()` di AQUILA), `zipped.rs`, `transport.rs` (transport della GUI di AQUILA più `Sent` e revisioni di Lemon), `capture.rs` (`FrameRing` di AQUILA più il mutex `consumer` di Lemon, metodi di `Ring` pubblici per os-app), `os-clap` (buffer preallocati di Lemon più MPE/slide di AQUILA, `fixed_str`), `engine.rs` (lato AQUILA; `multicore.rs` resta cancellato), `Cargo.lock` nostro, `os-app/Cargo.toml` invariato (AQUILA usa ancora vst ed encoder).
- `f264f20b`: ghost note (doppio clic destro e apertura del pattern); undo dell'eliminazione di una traccia del mixer (le mappe di `State.mixer` viaggiano con `follow::RackView`, salvato per step in `State.rack_views`); refit delle clip dopo l'undo di una modifica del piano roll, solo per gli step `Snap::Pattern` (il fuzz dei comandi richiede che `set_notes`/`set_project` non adattino le clip).
- `401961be`: **frame muto allo Stop.** Il motore ML sfumava anche gli strumenti ospitati; ora sono resi dopo la dissolvenza della pausa, come nel motore Lemon (`crates/os-engine/src/engine.rs`).
- `6043b9a4`, watermark: i 465 sorgenti venuti da ML hanno l'intestazione Lemon (`Copyright (C) 2026 Michael Lane`; per i 3 file presenti anche upstream la precedono le righe dei titolari Lemon), con SPDX e riga del progetto. Le cartelle di terze parti (JUCE e le `vendor/`) sono in `VENDORED` di `tools/watermark`; i 5 file con licenza propria (Airwindows MIT, AudioVisualizer AGPL, Gridline GPL-3.0-only) sono in `OWN_LICENCE` e la mantengono. Il test `every_source_file_has_the_header` è di nuovo attivo.
- `49cff42a`, interfaccia:
  - `views/mod.rs`, `paint`: i hit di una finestra si tagliano a `paint_area.outset(3) ∩ work`. Il taglio introdotto da ML (niente clic sotto il browser agganciato) eliminava anche le zone di ridimensionamento, che sporgono 3 px: trascinare il bordo destro non faceva nulla.
  - `views/mod.rs`, `band_h`: arrotondata per eccesso al px intero. A 1920 px la toolbar AQUILA chiede 2213 px, `band_k` scende a 0.8676 e l'area di lavoro partiva da y 36.44; le finestre unite restavano a 0.44 px l'una dall'altra. Anche `palette_rect` parte da `band_h`.
  - `toolbar.rs`, `Panel::home`: `Ai`, `Update` e `Feedback` (aggiunti da ML) avevano la home in riga 0 a x 0–119, sopra `Caption`/`Hint`, così `damage_band(HINT_RECT)` ridisegnava pezzi dei loro pulsanti. Ora hanno home proprie dopo `CustomActions` (1584–1883).
  - `views/playlist.rs`, `heads_span`: un solo calcolo del bordo delle intestazioni per il disegno e per `scroll_parts` (prima 53.300003 contro 53.3 con la finestra a x frazionaria).
  - `app.rs`, `scroll_moves`: lo scroll sposta i pixel solo dove la playlist si vede; una playlist in parte sotto il browser agganciato spostava i pixel del browser.
  - `app.rs`, `App::new`: `update_status` parte dallo stato globale degli aggiornamenti. Prima il primo `tick` di ogni nuova App ridisegnava tutta la finestra se un altro test aveva premuto Update.
- `e2181106`, **server MCP** (`ai_control.rs`), due bug veri:
  - su macOS e Windows i socket accettati da un listener non bloccante ereditano il non bloccante, e il primo `read` di `handle` dava `WouldBlock` se la richiesta non era ancora arrivata: il client trovava la connessione chiusa. Ora `set_nonblocking(false)` dopo `accept`;
  - un rifiuto (401, 403…) risponde prima di leggere il corpo, e chiudere un socket con input non letto lo resetta (Linux: "Connection reset by peer", risposta persa). Ora `linger()` dopo ogni risposta: `shutdown(Write)`, poi legge il resto fino alla chiusura del client, per 0,5 s al massimo. La risposta 503 di occupato svuota senza aspettare.
- `a246cd1c`, solo build di test: `OutputDevice::open` (`crates/os-app/src/device.rs`) ripiega sul dispositivo simulato quando il dispositivo di sistema non si apre (§25.4).

### 25.4 Correzioni ai test (test vecchi o dipendenti dall'ambiente)

- **Debito dei test ML:** quasi tutti i test di layout rossi in `6043b9a4` lo erano già su ML pulito v2026.11.17.3 (`/Users/ade/aqbuild/mlfails.txt`). Corretti così:
  - `traditional_mixer_*` e `studio_rack_*` mettevano finestre sotto il browser agganciato, dove per scelta di ML i clic non arrivano: ora il mixer sta a `work_rect().x` e il test del rack nasconde il browser;
  - `window_move_resize_min_max` sposta il mixer di +100/−20 invece di −100/−50, lontano dal browser e dall'aggancio magnetico;
  - `playlist_scroll_at_clipped_window_edges` controlla la finestra, non il hit della griglia, che si ferma dove la finestra si vede;
  - `transport_clock_digits_*` scala le zone campionate con `band_k` e misura le cifre grandi "00" dei passi senza i due punti, che scendono più in basso.
- **Runner senza uscita audio** (Linux e Windows di GitHub). Senza dispositivo il thread del transport segnala l'errore e rimette `STOPPED` in modo asincrono, a volte prima che il test guardi. Erano rossi a caso `studio_rack_*`, `params::smart_plugin_recording_*`, `remote::remote_fader_*` ("Start on input"), `record_lead::lead_fix_modes_*` e il tempo tapper. Correzione unica: nei build di test `OutputDevice::open` ripiega sul dispositivo simulato (`device/sim.rs`, lo stesso di `OS_SIM_DEVICE`), solo se il dispositivo di sistema non si apre e non è uno scelto con `wait`. Sulle macchine con audio e nelle release non cambia nulla. Quei test sono anche robusti senza il ripiego (aspettano l'errore del dispositivo, `pretend_playing`, `playing() || take_error()`).
- **`mix_assistant_genre_*`** (Linux e Windows): l'analisi del Mix Assistant avvia i plugin alla frequenza del dispositivo (`Transport::device_rate().unwrap_or(44_100)`), cioè 44,1 kHz sui runner senza audio, mentre il test faceva il render a 48 kHz fissi. Ora il test usa la frequenza dell'analisi (`engine_at`). Nell'app la frequenza è sempre coerente.
- **`tempo_tapper_flash_repaints_the_pad`:** prima della misura l'app si assesta (errore del dispositivo, un `tick`, un frame), e il test riproduce il caso del pulsante Update (`updates::request()` all'inizio). In `cfg(test)` `App::invalidate` è `#[track_caller]` e ricorda chi l'ha chiamata (`App::last_invalidate`): se il test torna rosso, il messaggio dice da dove arriva il ridisegno completo.
- **Altro:** `plugin_downloads::discovery_*` cerca un plugin scaricabile su quella piattaforma (`here()`) invece di Valhalla, che su Linux non ha download; attese robuste in `ml-mix-core` (riferimento caricato); catalogo e impostazioni indipendenti dalla piattaforma; limite di sovrapposizione degli instrument worker su Windows; il panic di `ai_control` dice quale richiesta è fallita; `mix_assistant_genre_*` stampa ricetta, livelli e crash dei plugin se torna rosso.
- **Test Lemon di interfacce sostituite da quelle di ML:** `#[ignore = "motivo"]`, come in §5.3.

### 25.5 Cause ricorrenti da conoscere

1. **Campi doppi tra `State` e `Session`.** `State` ha `Deref<Target = Session>`, e molti valori esistono in entrambi: `song_mode`, `playlist.pos`/`piano.marker` contro `song_pos`/`pat_pos`, `tempo`, `clip_colors`, `link_moves`, `params` contro `session.params`, `params.members` contro `session.plugin_members`. Quando un test fallisce in modo strano, cercare prima un doppione.
2. **Copie duplicate di moduli** (per esempio `ml_patch::core`): tenerne una sola e riesportarla.
3. **Hit tagliati sotto il browser agganciato** (scelta di ML): una finestra con x minore di `work_rect().x` non prende clic in quella parte.
4. **La toolbar AQUILA non sta in 1920 px:** `band_k` è minore di 1, e quello che è disegnato in px della fascia (clock, toolbar) va scalato per `band_k`.
5. **Stato globale condiviso dai test in parallelo** (prefs, `settings_file`, stato degli aggiornamenti, genere del Mix Assistant): un test che dipende dall'ordine è instabile.
6. **`os-clap` lascia passare l'audio se la frequenza del blocco non è quella di attivazione** (`Plugin::effect` salva `wanted_rate` e ritorna; la riattivazione avviene in `idle()`). Un render offline a un'altra frequenza non elabora gli effetti. Vale anche per il prodotto, non solo per i test.
7. **Socket accettati su macOS e Windows:** ereditano il non bloccante dal listener.
8. **SSD scollegato durante una build:** SIGBUS o simboli non trovati al link. Cancellare `/Users/ade/aqbuild/target/debug/incremental/os_app-*` e `/Users/ade/aqbuild/target/debug/deps/os_app-*`.
9. **macOS:** il mutex pthread alloca al primo lock (i test "nessuna allocazione nel callback audio").

### 25.6 Sincronizzare con Lemon

Al 2026-11-29 `upstream/main` è `0aa419ce`, già integrato. Per il prossimo giro:

1. `git fetch upstream`, poi `git merge upstream/main`. I conflitti si risolvono con le regole di §25.2.
2. `cargo check --workspace --all-targets --locked` con gli env di §25.7.
3. Il codice solo Windows non compila sul Mac: dopo il merge cercare con grep i letterali di struct (`ChannelInfo {`, `NoteLevels {`, `SlotPlugin {`, `Spec {`) e ogni `match cmd` dei plugin, per i campi e le varianti nuove (§20).
4. Test locali, commit, push su `ade` (`michael-lane` e `main`), poi leggere la CI.

### 25.7 Strumenti e comandi

- **Test in locale:** `/Users/ade/aqbuild/t.sh <pacchetto> <log> [filtri]`. Copia il repo in `/Users/ade/aqbuild/split-check` (le build con spazi nel percorso falliscono), compila in `/Users/ade/aqbuild/target` con `DEVELOPER_DIR=/Library/Developer/CommandLineTools PYTHON=python3 ML_PLASMA_BUNDLE_MACOS_AARCH64=/Users/ade/aqbuild/target/debug/build/ml-plasma-f7022116b0af3b77/out/plasma.zip`, scrive il log in `/Users/ade/aqbuild/<log>` e stampa i fallimenti. Le variabili d'ambiente del chiamante passano ai test (per esempio `OS_SIM_DEVICE=256@48000`).
- **Test instabili:** `/Users/ade/aqbuild/loop.sh <nome_test> <n>` copia il repo una volta e ripete la suite os-app finché quel test fallisce (al massimo n volte), log in `/Users/ade/aqbuild/loop.log`. Per capire chi ridisegna tutto: in `App::invalidate` stampare `std::backtrace::Backtrace::force_capture()` quando il nome del thread è quello del test, solo nella copia di build.
- **Ridisegni parziali:** quando un confronto parziale/completo fallisce, `assert_same` salva `os_partial_<pid>.png` e `os_full_<pid>.png` in `$TMPDIR`; `OS_SHOT_DIR` salva gli screenshot dei test che lo prevedono.
- **Uscita audio simulata:** `OS_SIM_DEVICE=<frames>[@<rate>]` per tutta l'esecuzione; nei test il ripiego automatico di §25.4.
- **ML pulito di riferimento:** build in `/Users/ade/aqbuild/ml173`, fallimenti in `/Users/ade/aqbuild/mlfails.txt`.
- **CI:** parte con i push su `main`, con le pull request e a mano: `gh workflow run ci.yml --ref michael-lane -R ajdohaxhia/AQUILA`. La concorrenza (`ci-${{ github.ref }}`) annulla una run in corso sullo stesso ref quando ne parte un'altra. Per leggere i rossi dello step Test:
  ```bash
  gh api --allow-escape-sequences repos/ajdohaxhia/AQUILA/actions/jobs/<job_id>/logs | sed -E 's/\x1b\[[0-9;]*m//g' | grep -E "FAILED|test result"
  ```
  Gli id dei job: `gh run view <run_id> -R ajdohaxhia/AQUILA --json jobs --jq '.jobs[] | "\(.databaseId) \(.name)"'`.

### 25.8 Cosa resta

1. **Togliere `continue-on-error: true` dallo step Test** — fatto l'8 dicembre 2026 (commit `1b51344d`): lo step di `.github/workflows/ci.yml` non è più non bloccante, quindi un test rosso fa diventare rossa la run, e il commento sopra lo step non parla più dei "17 known failures".
2. **Test instabili resi deterministici** — fatto l'8 dicembre 2026, ora che lo step Test blocca: `tempo_tapper_flash_repaints_the_pad` e `record_lead::lead_fix_modes_*` (commit `f2cbcd3c`), `remote_fader_and_container_levels_record_in_smart_mode` e `smart_plugin_recording_does_not_also_write_pattern_controls` (commit `c45a0718`). Aspettavano tutti, entro un timeout, che il dispositivo audio riportasse un errore oppure accettavano `playing() || take_error().is_some()`: nei build di test il dispositivo che non si apre suona su quello simulato (`device.rs`), quindi l'errore non arrivava mai e il timeout veniva speso per intero, con la corsa fra il riporto e la misura. Ora pretendono lo stato che il dispositivo simulato garantisce, senza attese. Anche `app::tests::studio_rack_keeps_pitch_knobs_and_inline_graph_targets` (commit `14a51fd3`) aspettava lo stesso errore e poi chiamava `pretend_playing()`, che lascia la posizione a metà: lo Stop che segue leggeva `tick()` 51.03 invece di 0, circa una volta su otto run della suite completa. Ora anche lui pretende che il pulsante avvii la riproduzione, senza attese. Verifica: 60 su 60 ripetizioni della prima coppia, 60 su 60 della seconda, 30 su 30 del rack, e dopo la correzione del rack 6 run della suite completa con 1834 test verdi e 0 falliti ciascuna.
3. **Drop sul header: file e preferenza condivisi** — fatto l'8 dicembre 2026 (commit `63943182`): `default_header_sample_is_playable_and_records_midi_on_its_lane` falliva circa una volta su quattro run della suite completa, su `header_instrument` (`None` invece di `Some(0)`), cioè il drop non creava la corsia. Due cause, tutte e due di isolamento in `playlist_tracks/drops.rs`: `wav()` scriveva sempre lo stesso `header-drop-test.wav` nella cartella utente, e quattro test del modulo lo troncavano a vicenda mentre un altro lo leggeva; e `playlist_header_audio_drop` (`KEY`) è una impostazione di programma, che più test del modulo scrivevano mentre un altro la leggeva. Ora ogni `wav()` ha il suo file, nella cartella temporanea (prima ne restava uno per run nella cartella utente), e i cinque test del modulo si passano un mutex `MODE`. Verifica: 8 run della suite completa, 0 fallimenti di quel test (prima 1 su 4), più 25 run del solo modulo. Windows e Linux non provati.
4. **Funzioni chieste dall'owner:** un vocal rack che mixa la voce da solo (catena di effetti impostata in automatico), il mix assistant, un server MCP completo per il controllo da AI. Costruire su quello che esiste: `mix_assistant`, `ai_control` (MCP, `lemon_*` tools), Master Assistant, `vocal/` (motore WORLD in `tools/vocal-engine`), ML Patch.
5. **Pulizia facoltativa:** il workflow `release.yml` ereditato da ML risulta sempre "skipped" e si può disattivare (§20).
6. **Rilancio che chiude una release già esistente** — fatto l'11 dicembre 2026 (commit `f0af0cc8`): prima Publish si fermava con `A release already exists for aquila-v<versione>.` e una piattaforma mancante (per esempio macOS ARM) non si poteva più aggiungere. Ora, se la release c'è già, Publish controlla che il suo tag punti al commit approvato dalla CI (`EXPECTED_SHA`, query `git/matching-refs/tags/<tag>`) e si ferma con `::error::The existing release tag points to a different commit.` se non è così; altrimenti carica i file con `gh release upload --clobber -R` e riscrive le note con `gh release edit --notes-file`. In più, prima di calcolare le somme, lo step `Collect the release's current files` scarica in `dist` i file che la release già contiene, così `SHA256SUMS.txt` e la tabella delle note descrivono la release intera e non solo questo tentativo; `SHA256SUMS.txt` viene cancellato prima dell'hash, quindi non finisce dentro se stesso. Verifica: prove a secco con i passi veri estratti dal workflow (`/tmp/pubdry-run.sh`), su una release finta con 4 file. Rilancio del solo ARM: 4 righe di somme tutte OK, nessuna riga di auto-hash, tabella delle note con tutti e 4 i file. Rilancio completo: stesso esito. Tag su un altro commit: errore prima di ogni upload. La release vera `aquila-v2026.12.8.1` non è ancora passata da questo ramo: aspettava la CI del 2026-12-11.
7. **Runner macOS arm64 bloccati: pin a `macos-15`** — fatto l'11 dicembre 2026, come rimedio e non come correzione provata. La run `48811963665` è stata annullata: il job macOS non ha mai preso un runner, con annotazione `The job was not acquired by Runner of type hosted even after multiple attempts` e `Due to capacity constraints, jobs targeting macOS arm64 runners may experience longer queue times.`, dopo 27 minuti su `macos-latest` (cioè `macos-26-arm64`). Ora la gamba macOS di `.github/workflows/ci.yml` usa `os: macos-15` (commit `48632244`) e quella Apple silicon di `.github/workflows/aquila-release.yml` usa `os: macos-15` (commit `f0af0cc8`), con un commento che dice perché. La gamba Intel resta `macos-15-intel`. Nella run `48817225555` il runner `macos-15` è stato assegnato in meno di un minuto. Resta da vedere se regge fino alla fine: la run era ancora in corso al momento di questa nota.
8. **`packaging/github-release.json` di nuovo su 2026.11.17.3** — fatto l'11 dicembre 2026. Il file serve solo come piano di `github-publish.py`, che pubblica sulla repo Dorfhaus/ML-Studio e non su AQUILA; il workflow di release ne prendeva solo la versione di default, e dall'11 dicembre 2026 non lo legge più (§25.9). `tag` e `title` erano stati portati a `2026.12.8.1` mentre `assets` e `notes` restavano quelli del build ML Studio 2026.11.17.3, con URL e checksum del server di ML. Non esistono link AQUILA da mettere: i file della release AQUILA hanno nomi e somme che nascono dalla release stessa. Quindi tag e titolo sono tornati a `v2026.11.17.3` / `AQUILA 2026.11.17.3`, coerenti con quello che il file elenca. Conseguenza: passare **sempre** `-f version=...` (o il version a `release-when-green.sh`), perché quel tag è vecchio.

### 25.9 Release

- **`aquila-v2026.11.29.1`**: avviata il 2026-11-29 da `a246cd1c` (CI verde su tutti e tre i sistemi) con `gh workflow run aquila-release.yml -R ajdohaxhia/AQUILA --ref michael-lane -f version=2026.11.29.1 -f publish=true`, run `46198894186`. Il workflow compila Windows, Linux e macOS (Apple silicon e Intel) e pubblica i quattro pacchetti più `SHA256SUMS.txt`, con note generate (tabella delle piattaforme, file non firmati). La versione va passata sempre con `-f version=...`.
- **Versione obbligatoria (11 dicembre 2026):** il passo `Plan` di `aquila-release.yml` non legge più il tag da `packaging/github-release.json` quando `version` è vuoto. Senza input e senza un tag `aquila-v<versione>` che ha avviato la run, si ferma con `::error::No release version. Pass version, e.g. 2026.12.8.1, or push a tag aquila-v<version>.` Il vecchio ripiego avrebbe pubblicato la 2026.11.17.3; una riga di commento nel passo spiega perché non c'è più. Anche `packaging/release-when-green.sh` pretende la versione (esce con 2 se manca, l'uso e' `[commit] <version>`) e la passa sempre con `-f version=` in una sola chiamata `gh workflow run`. Il gate `aquila-release-when-green.yml` la prende dal titolo della run di CI e la passa già da prima, quindi il percorso automatico non cambia.
- Verificare che la release elenchi 4 file più `SHA256SUMS.txt`. Se una piattaforma manca (un runner macOS mai assegnato, §20), rilanciare solo i job falliti: `gh run rerun <run_id> --failed -R ajdohaxhia/AQUILA`; Publish ricarica i file con `--clobber`.
- Versioni: `AAAA.MM.GG.N` con la data del giorno e N che parte da 1; tag `aquila-v<versione>`.

## 26. Merge Lemon upstream/main 7ceec2c3 (100 commit) — IN CORSO, fermato il 2026-12-06

### Stato
- Branch `michael-lane`, HEAD 07536106 (release 2026.11.30.1). Merge **aperto e non committato**: `git merge --no-ff --no-commit upstream/main` (MERGE_HEAD 7ceec2c3). **Non fare `checkout`/`reset`/`merge --abort`**: tutti i 64 file in conflitto sono risolti a mano nella working tree (nessun marcatore rimasto).
- **Compila tutto il workspace** (lib, bin, tutti i test): `chk.sh` finisce senza errori. Lo stato dei test e i fallimenti residui sono in §26.1.
- Controllo rapido: `/Users/ade/aqbuild/chk.sh` (copia in `/Users/ade/aqbuild/split-check`, `cargo check` di tutto, log in `/Users/ade/aqbuild/chk.log`, stampa gli errori). Errori per file:
  `grep -E "^crates/os-app/src/[^:]+\.rs:[0-9]+:[0-9]+: error" /Users/ade/aqbuild/chk.log | sort -u | awk -F: '{print $1}' | sort | uniq -c | sort -rn`

### Scelte fatte nei conflitti
- **Presi da Lemon:** ID plugin `org.lemonstudio.*` (con alias legacy di Lemon); attivazione del plugin prima dello stato (#458) in `os-session/src/plugins.rs::start`, con l'errore di AQUILA se il plugin rifiuta lo stato; registrazione su disco a passate (`capture.rs`: `segment_wav`, `Recorder` con `written/part/keep/bits/file`) con i pezzi di AQUILA rimessi (`source` + `Drop`, bit iniziali da `record_format`); `track_rec.rs` finisce con `put()` di Lemon; pitch/pan/reverse delle clip audio nel motore (`engine.rs`, `Sched.cents/reverse`, `NoteLevels.reverse`); Abort/Esc durante l'export (portato in `os-app/src/shell.rs`, perché AQUILA non usa più `crates/lemonstudio/src/main.rs`); campi modello `ClipProps`, `ScaleHighlight`, `mute_lock` (con serde e `#[serde(default)]`); nuovi moduli dichiarati in `os-app/src/lib.rs` (sound_ledger, browser_pick, disk_rec_menu, group_export, export_abort, export_safety, note_groups, scale_snap, note_props, chord_stamp, clip_chop, clip_handles, clip_props, playlist_merge, plugin_drop_tests, auto_targets).
- **Tenuto AQUILA (ML):** vista e logica del mixer (`views/mixer.rs`, `mixer.rs`: niente layout Wide 2/3, mute lock, submix di Lemon), browser (solo pezzi compatibili di `browser_pick`; auto-hide di Lemon **disattivato** in `app.rs` perché AQUILA ha quello di ML), viste del piano roll (armonia di ML; aggiunta solo `chord_name`), vista EQ moderna (niente rotazione di fase), `playlist.rs` (conflitti), `midi_file.rs` (niente import con SoundFont), `plugin_menu.rs`, `render.rs`, README.
- `app.rs`: regola automatica (AQUILA vuoto → Lemon; dichiarazioni → entrambe; altrimenti AQUILA).

### Adattamenti già fatti per far compilare il codice di Lemon
- Chiamate alle funzioni playlist/piano con `&…session` riscritte verso `crate::edit::playlist::…` / `crate::edit::notes::…` (AQUILA ha le versioni `&State` in `crate::playlist`/`crate::piano` con gli stessi nomi).
- Nei moduli nuovi `crate::keys::` → `winit::keyboard::` (AQUILA usa winit).
- `Clip` in AQUILA non è `Copy`: script `/private/tmp/claude-501/s/400250092571/scratchpad/fixclone.py` mette `.clone()`/`.cloned()` dove il compilatore lo segnala (rilanciarlo dopo ogni `chk.sh`).
- `Popup { … cascade: Vec::new() }`, `TOP_KEY` pubblico, `KnobId::NoteProp`, costanti Disk recording copiate in `os-app/src/prefs.rs`, `BCmd::Sort/Tabs`, `RowCmd::OpenFile`, `save_opts`, `State::browser_shown`, variabili della waveform in `views/playlist.rs`, `root` = 0 nella tastiera del piano.
- In `playlist.rs` di AQUILA aggiunti: `pub use edit::playlist::{clip_rate, play_window, ARRANGER_EDIT}`, `clip_ids`, `arr_edit` (= `snapshot_as` + edit, perché AQUILA usa snapshot e non comandi), `track_cmd`. Questa modifica è stata applicata ma **non ancora verificata con chk.sh**.

### Cosa resta (in ordine)
1. `chk.sh`, poi i moduli nuovi: `playlist_merge` (campi `Option` dereferenziati, `clip_ids`), `clip_props` (`PickKind` e `export::Job`/`transport::Export` di os-session contro quelli di os-app), `clip_chop`, `clip_handles`, `export_form`/`export_safety` (`Job.stems`, `Job::targets` mancano nel `Job` di AQUILA), `export_abort` (usa `loading_ui`, non compilato in AQUILA: usare il pannello di AQUILA o dichiarare il modulo), `browser_preview` (`WavFacts.rate/regions`), `midi_file` (`Part.bank/program`), `views/remote_box` (`RAct::Internal`, `LinkBox.internal` di auto_targets), match non esaustivi su `KnobId::NoteProp` (history.rs, remote.rs, typein.rs), `browser.rs` (`mixer::slot_drag`).
2. Poi `auto_targets.rs` (26), `playlist.rs` (16), `mixer.rs` (27), `app.rs` (25): codice di Lemon unito in automatico che chiama funzioni/varianti presenti solo nella versione di Lemon. Per ognuno: portare la funzione mancante adattata ad AQUILA, oppure togliere il richiamo se la funzione appartiene a una parte lasciata a ML (mixer di Lemon).
3. Errori solo nei test (`--tests`), poi suite completa e confronto con i fallimenti di prima del merge (`/Users/ade/aqbuild/t.sh`, sezione 25).
4. Controllo del codice solo-Windows (`match cmd` dei plugin, letterali di struct), commit "Merge Lemon Studio upstream into AQUILA", push e CI **solo dopo conferma dell'utente**.

### Avvertenza
L'utente ha scelto di adattare tutte le funzioni nuove di Lemon. Se il lavoro si allunga troppo, l'alternativa discussa è togliere da `lib.rs` i moduli legati al mixer/playlist di Lemon (e i loro richiami) e tenere solo correzioni e parti compatibili.

### 26.1 Stato al 2026-12-06, dopo la seduta di continuazione

**Compilazione: verde.** `/Users/ade/aqbuild/chk.sh` compila `--workspace --lib --bins --tests` senza errori (solo warning). Merge ancora **aperto e non committato**; nessun commit/push fatto.

**Test:**
- `os-session --lib`: 219 passati, 0 falliti, 17 ignorati.
- `os-app --lib`: **1807 passati, 28 falliti**, 114 ignorati (prima del merge: 0 falliti). Log: `/Users/ade/aqbuild/t5.log`. Dopo l'aggancio di comandi e voci di menu (vedi §26.2) i fallimenti sono scesi da 51 a 28.

**Ultime correzioni fatte per arrivare al verde di compilazione:**
- `track_rec.rs`: portati `choose_rec_file` (dialogo "Record <traccia> to", cartella Recorded, nome da `armed_file`) e `rec_file_chosen` (`.wav` aggiunto, `session.rec_files`, arma la traccia) da `track_rec_ui.rs`, che resta non dichiarato.
- `midi_file.rs`: `Part.bank/program` calcolati con `value_at(...)` alla prima nota (bank 128 sul canale 10), non più 0.
- `auto_targets.rs`/`clip_chop.rs`: `Clip` clonato invece di copiato (`[i].clone()`), `clips(&s.session)`.
- `playlist.rs`: `EditTarget::Handle(usize, Handle)` (il tipo è definito in `playlist`, non in `clip_handles`), ramo `Handle` in `start_edit`, `clips(s)` in `add_audio_clips`.
- `clip_props.rs`: test di export riscritto su `os_session::export::Job`/`os_session::transport::Export` con `stems: Vec::new()`.
- `clip_handles.rs`: `within` torna a prendere `&Session` e usa `crate::edit::playlist::fade_ms_per_tick`.
- `typein.rs`: `KnobId::NoteProp(_)` dentro il ramo `Target::Knob` (era un pattern di primo livello).
- `visualizer_video.rs`: `stems: Vec::new()` nell'`AudioJob` del test.
- `app.rs`: ramo `Action::PianoStampMenu` che apre `crate::piano_tools::stamp_menu`.
- **Lasciati fuori** (file presenti ma non dichiarati in `lib.rs`): `mixer/slot_drag.rs` (era scritto sull'API `&mut Session` di Lemon: ~30 errori) e `mixer/selection.rs`; tolti i loro richiami, cioè la variante `Drag::SlotCopy`, il drop di un campione su una strip del mixer e `arm_move`. Restano morti anche `init_ui.rs`, `params_ui.rs`, `loading_ui.rs`, `track_rec_ui.rs`, `mixer/view_opts.rs`. Il menu clip di AQUILA è rimasto quello compatto (il test `rack::…keep_working_commands` impone ≤20 voci), quindi le voci di `clip_props`/`clip_chop`/`auto_targets` **non** sono state inserite.

**Fallimenti residui (51), per causa:**
1. **Voci di menu di Lemon non agganciate** (il menu audio di AQUILA è compatto): `clip_chop::tests::{chop_into_menu, chop_into_regions, chop_into_leaves_selected_pattern_clips}`, `clip_props::tests::menu_entries`, `clip_handles::tests::edit_menu_automatic_crossfades`, `playlist_merge::tests::menus`. Servono un sottomenu (per non superare le 20 voci) e i rami corrispondenti in `playlist::run`.
2. **Comandi Lemon non instradati in `playlist::run`**: `clip_props` (pitch/reverse/reset/make unique as sample), `clip_chop`, `playlist_merge`, `auto_targets::automate_item`. I test chiamano i comandi direttamente.
3. **Auto targets**: `command 0: no channel 0` — prima di `Command::SetTargets` manca `settle_ids` (i test pigliano id 0); riguarda `link_to_controller_*`, `target_links_*`, `locate_*`, `link_box_with_internal_controller_*`.
4. **Note properties / note groups nel piano roll**: `app::tests::{a_double_click_on_a_note_opens_its_properties, a_double_click_on_a_grouped_note_opens_that_note, note_properties_close_with_their_project_or_pattern, a_grouped_note_drags_its_group, paint_drags_one_grouped_note, copies_of_grouped_notes_make_groups_of_their_own, a_stamp_draws_its_chord, s_and_o_set_the_type_of_new_notes, piano_target_channel, audio_clip_fade_handles}`.
5. **Altri punti di aggancio**: `piano::scale_highlighting_shades_rows`, `piano_tools::{auto_locate_follows_the_pattern, scale_highlighting_menu}`, `mixer::{choosing_an_input_asks_to_record_it_alone, latency_settings_are_typed_in_and_undo}`, `prefs::recording_page_shares_the_record_settings`, `collaboration::collaboration_dialog_visibility_and_cancel`, `plugin_drop_tests` (2), `group_export` (2), `export_safety::a_file_there_is_asked_about`, `disk_rec_menu::render_armed_…`, `clip_props::tests::{settings_round_trip_through_a_lemon_file, make_unique_as_sample_bakes_the_settings_in, keys_pitch_the_selected_audio_clips, …}`.

**Prossimi passi:** (a) `settle_ids` in `auto_targets` prima dei comandi — dovrebbe chiudere il gruppo 3; (b) rami dei nuovi `Cmd` in `playlist::run` e un sottomenu per le voci Lemon (gruppi 1–2); (c) agganciare note props/gruppi nel piano roll (gruppo 4); (d) i singoli casi del gruppo 5; (e) poi controllo del codice solo-Windows, commit "Merge Lemon Studio upstream into AQUILA" e push/CI **solo dopo conferma dell'utente**.

### 26.2 Aggancio dei comandi e dei menu Lemon (2026-12-06)

- **ID degli automation target:** `crate::control_ui::settle_ids(s)` prima di ogni `Command::SetTargets`, in `auto_targets::set_targets` e in `auto_targets::accept_internal`. Chiude i fallimenti `command 0: no channel 0`.
- **Rami nuovi in `playlist::run`:** `ClipPitch`, `ClipReverse`, `ClipResetPitch`, `PitchSelected`, `PitchSelectedCents`, `ReverseSelected`, `Handle(i, c)`, `AutoCrossfades`, `Chop`, `MergeClips`, `MergeTrack`, `CloneTracks`, `CloneTrack`, `CollapseAll`; chiamano `clip_props`, `clip_chop`, `clip_handles`, `playlist_merge`, `control_ui::command`.
- **Menu:** le voci Lemon stanno in `default_options_menu` ▸ Edit (Merge pattern clips / similar / automation, Pitch selected audio clips, Reverse, Automatic crossfades); il menu di traccia ha Merge pattern clips; il menu audio di clip ha Reverse, Reset pitch (solo con pitch), il sottomenu Chop into e Automate, mentre Pitch down/up stanno in Audio processing per non superare le 20 voci (test `rack::compact_rack_and_clip_menus_keep_working_commands`). Tolta una voce "Send to mixer track..." duplicata.
- **Remote box:** `RCmd::Link` alza il limite di posizione di `INTERNAL_H` quando il gruppo Internal e' visibile.
- **Restano 28 fallimenti**, elencati in `/Users/ade/aqbuild/t5.log`; per `auto_targets` resta solo `target_links_add_takes_a_pressed_control` (mappa `Action::Fader` sulla traccia di mixer di Lemon, `target::mixer`, invece del canale). Gli altri gruppi sono note props/gruppi del piano roll, export `Part`/`stems` (group_export, export_safety, disk_rec_menu), `clip_props` (round trip e export sampler), mixer input/latency, prefs, collaboration, plugin_drop, piano scale e piano_tools.

### 26.3 Piano roll (note properties e gruppi) e export a Part/stems (2026-12-06)

`os-app --lib`: **1813 passati, 18 falliti**, 114 ignorati (erano 28). Log: `/Users/ade/aqbuild/t12.log`. Compilazione verde (`chk.sh`).

**Piano roll — collegato il codice Lemon:**
- Doppio clic su una nota: `note_props::double_click` + `App::open_note_props` (finestra Note properties), con reset quando il puntatore si sposta (`note_props::moved` in `drag_notes`) e chiusura al cambio di pattern (`note_props::follow` in `tick`).
- Gruppi: `note_groups::press` evidenzia il gruppo (contorno ciano, non selezione), il clic sulla griglia lo toglie, Draw/Select muovono il gruppo e Paint no, il tasto destro cancella il gruppo (`with_groups` in `erase_notes_between`). Aggiunto `note_props::forget` per i test che ripetono presse ravvicinate sulla stessa nota.
- Chord Stamp: ramo in `piano_click` che usa `chord_stamp::stamp`, seleziona e raggruppa le note, un solo passo di undo, "Only one" torna a `Pick::None`.
- `piano::toggle_new_type` ora specchia lo stato in `draw_slide/draw_porta`, cosi' le note nuove prendono S/O.
- **Rimosso `piano_note_properties`** (il vecchio dialogo Note properties di AQUILA, sostituito dalla finestra di Lemon; Lemon l'aveva gia' tolto): file, `mod` e i riferimenti in `dialog.rs`/`views/dialog.rs`. Il suo test sparisce con il modulo. **Da sapere:** il dialogo transazionale di AQUILA non c'e' piu'.

**Export a Part/stems:**
- `Job::stems` ora da' il nome ai file anche in `export::write_tracks` (Render armed tracks scrive i nomi delle registrazioni, non "<nome> - NN traccia>").
- `start_project_export`/`export_tick` tengono allineato anche `session.export` (AQUILA lo teneva solo in `App::export`), cosi' export_safety, group export e disk-rec seguono il render.
- `ExportForm::span` vale anche per `armed` (Render armed tracks usa la selezione senza aprire i controlli avanzati).
- Corretto l'argomento `ring` del test di `group_export` (era `false`, il merge l'aveva perso).

**Restano 18**, elencati in `/Users/ade/aqbuild/t12.log`: `clip_props` (round trip Lemon, make unique as sample, reverse copie, export sampler), `piano`/`piano_tools` (scale highlight, auto locate), mixer (input armato, latency typein), prefs recording, collaboration, plugin_drop (2), `app::tests` (fade handle audio, brush shift, stretch con gruppi, piano target channel), `auto_targets::target_links_add_takes_a_pressed_control`.

### 26.4 Clip properties, scale highlighting, Auto locate (2026-12-06)

`os-app --lib`: **1820 passati, 11 falliti**, 114 ignorati (erano 18). Log: `/Users/ade/aqbuild/t23.log`.

**Clip properties (`clip_props`)**
- `make_unique_sample` azzera `ClipProps` del nuovo clip: il campione renderizzato contiene gia' pitch/pan/reverse (l'engine li applica, `engine.rs` 6482/6487), riapplicarli li raddoppierebbe.
- Il `.lemon` scrive l'evento `CLIP_PROPS` e il nome della feature solo quando un clip ha impostazioni; `lemon_state::apply` lo rilegge (`os_session::clip_reverse::read`). Il salvataggio FLP segnala "not stored yet: audio clip pitch, pan and reverse".
- `App::sync_samplers` chiama `os_session::clip_reverse::sync` quando ospita una nuova istanza, cosi' un progetto riaperto riattiva la copia reversa.
- I due test Lemon aspettano `App::loading()` invece di `state.session.loading` (in AQUILA il caricamento vive nell'App): stessa attesa, nessuna asserzione tolta.
- **Resta rosso `reversed_and_pitched_clips_export_through_lemon_sampler`**: `transport.export` resta `Running(0.0)` per 60 s. Un export avviato dall'App funziona (`start_export` chiama `plugins.set_offline` **e** `lemon_sampler::stream::export_started()`); il test chiama solo `set_offline(true)` e il render offline sembra aspettare quel contatore. Da decidere se far partire lo stream dentro `Plugins::set_offline` o adattare il test; non fatto per non cambiare gli altri percorsi di export.

**Scale highlighting / Auto locate**
- Il piano roll dipinge le righe con `piano::highlight_spans` (una scala per intervallo di tick, marker di tonalita' compresi), non piu' solo i tasti neri; lo shading di `Key and scale...` resta quando attivo.
- Il menu Tools del piano roll prende anche il gruppo View, quindi ha "Note grid highlights" (Alt+B) e il sottomenu "Scale highlighting" con `scale_items`.
- `State::set_pattern` ora aggiorna anche il campo `pattern` dell'interfaccia: i test che cambiano pattern senza un tick vedevano il pattern vecchio (`piano::notes`/`pattern_mut` usano il campo).
- La scelta di una fondamentale lascia il menu Scale highlighting dov'era (stesse coordinate, anche quando `playlist::run` toglie prima il popup).
- "Auto locate" e' disabilitato fuori dalla modalita' song (nel pattern editor non c'e' una song da seguire).

**Restano 11:** `app::{audio_clip_fade_handles, brush_shift_copies_selection_and_fast_erase_crosses_notes, piano_stretch_toggle_keeps_drawing_and_group_movement}`, `auto_targets::target_links_add_takes_a_pressed_control`, `clip_props::reversed_and_pitched_clips_export_through_lemon_sampler`, `collaboration`, `mixer` (2), `plugin_drop_tests` (2), `prefs::recording_page_shares_the_record_settings`.

### 26.5 Gli ultimi 11 test os-app (2026-12-06)

`os-app --lib`: **1831 passati, 0 falliti**, 114 ignorati. Log: `/Users/ade/aqbuild/t27.log`. Nessun test saltato, nessuna asserzione indebolita.

**Export Lemon Sampler (`clip_props::reversed_and_pitched_clips_export_through_lemon_sampler`)**
- Non era un blocco del sampler: il test esportava su `state.session.transport`, che in AQUILA e' la coda comandi dell'interfaccia (`Transport::for_gui`), non il thread audio. `Cmd::Export` non e' fra i comandi che `take_gui_requests` inoltra: veniva scartato, `exporting` restava true e lo stato `Running(0.0)` per sempre.
- Il test ora usa `a.transport` (il thread audio dell'App) con `set_instruments(plugins.instruments())`, come gli altri test di export dell'app, e un `crate::export::Job::wav`. L'export dei clip con reverse e pitch passa.

**Gesti del piano roll (`app::tests`)**
- `brush_shift_copies_selection_and_fast_erase_crosses_notes` e `piano_stretch_toggle_keeps_drawing_and_group_movement`: con Paint la selezione ora si muove tutta, ma i compagni di un gruppo di note no: `groups = tool.moves_groups() && tool != Tool::Paint` per i gruppi, `tool.moves_groups()` per la selezione. Cosi' il test Lemon (due note selezionate, Paint) e `paint_drags_one_grouped_note` (il compagno resta) convivono.
- `audio_clip_fade_handles`: c'era un ramo Alt anticipato che chiamava `clip_handles::reset` sul solo clip cliccato e usciva; il ramo successivo, che azzera tutti i clip audio selezionati in un solo passo di undo, non veniva mai raggiunto. Tolto il ramo anticipato (resta il menu del tasto destro); Alt+click passa dal percorso con `targets`.

**Altri**
- `auto_targets::target_links_add_takes_a_pressed_control`: `note_host_tweak` registrava il tweak ma non chiamava `auto_targets::tweaked`, quindi premere un fader non lo aggiungeva al clip. Aggiunta la chiamata in `params.rs`.
- `collaboration::collaboration_dialog_visibility_and_cancel`: l'indice 21 del menu FILE non e' piu' Collaborate... dopo il merge; il test lo cerca ora per etichetta (`collaboration::LABEL`).
- `mixer::choosing_an_input_asks_to_record_it_alone`: il gestore `MCmd::Input` aveva perso l'armamento della traccia quando l'input passa da nessuno a uno (comportamento Lemon, spec audio/disk-recording.md §4). Reintegrato: `fresh` arma, poi l'eventuale domanda External input.
- `mixer::latency_settings_are_typed_in_and_undo`: il test era quello vecchio AQUILA, che dava Delay audio output sempre disabilitato (segnaposto). Lemon lo implementa: abilitato sulle tracce, disabilitato sul master; il test ora verifica questo e che il bypass "Never" resti grigio, come il test Lemon.
- `plugin_drop_tests` (2): mancava l'aggancio `#[cfg(test)]` a `PLUGIN_UNDER_CURSOR` in `plugin_window_under_cursor`; inoltre `sample_to_plugin_window` leggeva il puntatore reale invece di usare `plugin_window_under_cursor`. Entrambi corretti; i drop di sistema e browser arrivano al plugin giusto.
- `prefs::recording_page_shares_the_record_settings`: Auto-unarm, Latency compensation, Auto name playlist tracks e Group loop recorded takes esistevano come costanti ma non erano in `prefs::CHECKS`, quindi la pagina le disegnava come segnaposto grigi. Aggiunte a CHECKS: ora sono check funzionanti e condivisi con il menu Disk recording.

### 26.6 Suite completa del workspace, pulizia e commit (2026-12-08)

- **Suite completa:** `cargo test --workspace --locked --offline --no-fail-fast` → **3876 passati, 0 falliti, 170 ignorati**, 103 suite (lib, integrazione, doctest). Log: `/Users/ade/aqbuild/ws-merge-full2.log` (EXIT=0). La prima passata (`ws-merge-full.log`) aveva 2 falliti, tutti in `os-flp --lib`:
  - `project::tests::mixer_mute_lock_round_trips` (byte 5 `[0, 0, 4]` invece di `[0, 0x08, 0x0C]`) e `project::tests::mixer_latency_checks_round_trip` (`[0, 0, 0]` invece di `[0x40, 0x80, 0]`).
  - **Causa:** in `track_block_events` (`crates/os-flp/src/project.rs`) una riga della vecchia risoluzione, `flags[5] = if m.separator { 4 } else { 0 };`, stava **dopo** `flags[5] = with_flags5(flags[5], m)` e cancellava mute lock e i due flag di latenza in ogni FLP salvato. Tolta la riga: `with_flags5` compone gia' separatore, mute lock e latenza; il ramo di `apply` per il solo separatore (riga 3560) e' corretto e resta.
  - **Dopo:** `os-flp --lib` 130 passati, 0 falliti, 1 ignorato (`/Users/ade/aqbuild/t-flp-fix.log`); `os-app --lib` 1831 passati, 0 falliti, 114 ignorati sulla working tree finale (`/Users/ade/aqbuild/t-app-final.log`).
- **Pulizia del diff:** nessun marcatore di conflitto, nessun file non tracciato, nessun `.orig`/`.rej`/log, nessuna riga con CRLF o spazi finali (`git diff --check` pulito), nessuna `#[allow(dead_code)]` nuova. I due `#[ignore]` aggiunti da Lemon sono controlli opt-in (`OS_PLAYLIST_CHECK_DIR`, `OS_SF2`), non test saltati. In `views/dialog.rs` resta solo la rimozione del ramo `Body::NoteProperties` (il modulo non c'e' piu', §26).
- **Lasciati non dichiarati in `lib.rs`** (come in §26.1): `mixer/selection.rs`, `mixer/slot_drag.rs`, `mixer/view_opts.rs`, scritti sull'API del mixer di Lemon; il mixer di AQUILA resta quello di ML.
- **Commit:** merge committato su `michael-lane` con i genitori `07536106` (AQUILA) e `7ceec2c3` (upstream/main), messaggio "Merge Lemon Studio upstream 7ceec2c3 into AQUILA".

## 27. Merge Lemon upstream/main af041242 (7 commit) — 2026-12-08

Dopo il merge del §26 (`7ceec2c3`) sono arrivati 7 commit su `upstream/main`, fino a `af041242` (merge PR #495): #475 sound ledger, #480 Tesla, #483 dialogo cartelle, #490 meter del mixer, #493 appunti di testo, #481 finestra impostazioni trascinabile, #484 rotella a quarti di tacca.

### Conflitti e scelte

8 file in conflitto (`Cargo.lock`, `crates/os-app/Cargo.toml`, `app.rs`, `dialog.rs`, `filedlg.rs`, `lib.rs`, `views/mixer.rs`, `views/settings.rs`), risolti a mano; 0 marcatori residui. La base per `app.rs` e' stata la blob del merge-tree, cosi' le parti di upstream applicate pulite (helper `notch`/`notches`, #484) non sono andate perse.

- **`text_clipboard.rs` non preso** (#493). Il modulo di Lemon serviva al `Field` inline di `dialog.rs`; in AQUILA il campo e' `dialog_text::Field`, che Ctrl+C / Ctrl+X / Ctrl+V, selezione e undo li fa gia' con `arboard` (e anche su Wayland). Tenerlo avrebbe aggiunto ~200 righe di clipboard di sistema senza chiamanti. Quindi niente `text_clipboard.rs`, niente `pub mod text_clipboard;` in `lib.rs`, niente `x11rb` nuovo in `Cargo.toml` (c'e' gia' con `randr`/`resource_manager`/`shape`) e niente test di Lemon sul Location box (testa il `Field` di Lemon, che qui non esiste).
- **`Cargo.lock` e `crates/os-app/Cargo.toml`**: nessuna modifica. L'unica dipendenza aggiunta da upstream (`x11rb` su Linux) era gia' presente; `Win32_System_DataExchange` e `Win32_System_Memory` (clipboard di testo su Windows) erano gia' nelle feature.
- **#483 `filedlg.rs`**: tenuti entrambi i lati. `show()` chiama `self.cancel_rename()` (AQUILA) e poi svuota il nome in `Mode::Folder` quando si apre una cartella, cosi' "Select folder" non risponde `Documents/Documents`. Il test nuovo di Lemon (`opening_a_folder_empties_the_folder_box`) e' passato pulito.
- **#490 `views/mixer.rs`**: il mixer di AQUILA non disegna le barre di picco di Lemon in quel punto (i meter stanno dentro `if show_meters`). Il frame "anche le altre tracce selezionate" c'era gia' (`also`, bordo della strip). Adattato l'intento: i VU (`console_skin::vu` e `analog_vu`) ricevono `selected || also`, cosi' il meter di ogni traccia selezionata e' incorniciato, non solo quello della corrente.
- **#484 `app.rs`**: preso. Helper `notch`/`notches` e i cinque punti che ora contano tacche intere (pattern, pagina MIDI, knob, fader, slot del mixer). Il test `quarter_notches_step_once_a_notch` e' stato adattato al campo `State::pattern` di AQUILA (Lemon ha il metodo `pattern()`).
- **#481 `views/settings.rs`**: AQUILA ce l'aveva gia': `SAct::DragTitle` + `Drag::SettingsWindow` + `SettingsUi::position` (persistita) e il test `discord_report_settings_title_drags_and_stays_onscreen`, che vuole la finestra **interamente** sullo schermo. Tenuto il meccanismo AQUILA e scartati `SAct::Caption`, `Drag::Settings` e il campo `SettingsUi::at`; il test nuovo di Lemon (`the_settings_window_moves_by_its_title_bar`) e' stato adattato a `DragTitle` e al clamp AQUILA (`(r.x, r.y) == (0, 0)` dopo un trascinamento fuori schermo, invece di `right() == 120`).
- **#480 `plugins/tesla/src/editor.rs`**, **#475 `sound_ledger.rs`**, **#484 `song_pos_ui.rs`**: applicati puliti, nessun adattamento.

### Verifiche

- `cargo check -p os-app --all-targets --locked --offline`: 0 errori.
- `os-app --lib`: **1834 passati, 0 falliti, 114 ignorati** (`/Users/ade/aqbuild/t-app-merge2.log`). I 3 test in piu' rispetto a §26.6 sono quelli di Lemon (#484, #481, #483); il quarto e' in Tesla (#480).
- Suite completa del workspace (`cargo test --workspace --locked --offline --no-fail-fast`): **3880 passati, 0 falliti, 170 ignorati**, 103 suite, EXIT=0 (`/Users/ade/aqbuild/ws-merge-af041242.log`).
- **Pulizia del diff:** nessun marcatore di conflitto, nessun file non tracciato, `git diff --check` pulito, nessuna `#[allow(dead_code)]` nuova, nessun riferimento a `text_clipboard`.
- **Diff del merge** (contro il primo genitore): 7 file, +281/-37.

### Commit

Merge committato su `michael-lane` con i genitori `7e88ea07` (AQUILA) e `af041242` (upstream/main), messaggio "Merge Lemon Studio upstream af041242 into AQUILA".

## 28. Merge Lemon upstream/main 6fae274b (4 commit) — 2026-12-12

Dopo §27 sono arrivati 4 commit su `upstream/main`, fino a `6fae274b` (merge PR #510): #494 (un note off VST3 porta l'id del suo note on), #507 (un engine sovraccarico lascia passare Stop e la chiusura dell'app; un pattern in loop chiude i suoi step a ogni passata).

### Conflitti e scelte

4 file in conflitto (`engine/notes.rs`, `transport.rs`, `os-vst3/src/lib.rs`, `os-vst3/src/tests.rs`), risolti a mano; 0 marcatori residui.

- **`engine/notes.rs`**: la `Voice` di AQUILA tiene `restart` e `level_glides`; aggiunto il campo `step: !e.long` di Lemon. Il resto (coda `step_keys`, nota chiusa quando il pool è pieno) è entrato pulito.
- **`transport.rs`**: resta la chiamata AQUILA `e.next_device_tick(extra_width)` per l'uscita multicanale; preso il limite `frames * w < want` di Lemon, con il suo commento su #507.
- **`os-vst3/src/lib.rs`**: presa la `NoteIds::new()` di Lemon con `held`/`count` (memoria fissa per chiave, nessuna allocazione sul thread audio) e tolto il vettore `active` di AQUILA. Un note off ora esce con l'id del suo note on e, senza note tenute per quella chiave, con id -1; prima AQUILA restituiva `None` e chiudeva la nota tenuta più recente. Preso anche il `reset()` di Lemon: un off per ogni nota tenuta, ognuno col suo id. AQUILA conserva però il suo comportamento sul Tune: dopo un off l'id della chiave passa alla nota tenuta più recente e, quando non ne restano, torna -1, quindi un Tune dopo la release non esce.
- **`os-vst3/src/tests.rs`**: `released_notes_keep_their_matching_ids` tiene l'attesa AQUILA (dopo la release un `Tune` non esce), il ciclo degli off è limitato a 2 e il controllo finale è `held(60) == 0` invece di `active.is_empty()`. In `note_offs_carry_their_note_ons_id` di Lemon cambia solo l'ultima attesa: il Tune dopo la release non esce, mentre quello verso la nota ancora tenuta resta. Gli altri test nuovi (`note_ids_past_the_per_key_store`, `stop_ends_each_held_note_by_its_id`) passano senza modifiche.

### Verifiche

- `cargo check -p os-engine -p os-session -p os-vst3 --all-targets --locked --offline`: 0 errori.
- Test mirati: `engine::notes::tests` 19 passati; `an_overloaded_fill_returns` ok; i 4 test `note_` di `os-vst3` ok; `released_notes_keep_their_matching_ids` ok. Dopo il ripristino del Tune gli stessi 5 test di `os-vst3` sono ripassati.
- Suite completa del workspace (`cargo test --workspace --locked --offline --no-fail-fast`): **3886 passati, 0 falliti, 170 ignorati**, 103 suite, EXIT=0 (`/Users/ade/aqbuild/full-merge2.log`).

### Commit

Merge su `michael-lane` con i genitori `9bff40c8` (AQUILA) e `6fae274b` (upstream/main), messaggio "Merge Lemon Studio main into AQUILA".

## 29. Interfaccia ridisegnata al livello di Logic Pro (skin Studio) — 2026-12-23, primo passo (continua in §31)

Richiesta dell'owner: interfaccia più bella, intuitiva e premium, "come Logic Pro, a quel livello visivo". Tutto il disegno è originale: nessun asset, simbolo o font di Apple è copiato nel repo (il font di sistema del Mac viene solo letto a run time).

### Cosa vale per quale skin

- **Studio** (`Design::Lemon`, default di fabbrica): è la skin ridisegnata. Le modifiche passano da `views::lemon(ui)` o da `State.studio` (Studio e non vintage).
- **Console** (`Design::Citrus`): resta com'era (test `classic_is_unchanged`), tranne due cose: la barra in alto usa icone al posto dei pulsanti di testo Update/Report/AI/Donate, quindi sta su una riga e il resto sale di 32 px; il blu d'accento è `0a84ff`.
- **Passare da Console a Studio** cambia solo la skin: tema, stile del mixer e barra salvata restano quelli dell'utente (comportamento di prima, coperto dai test). Per l'aspetto completo: Settings > Theme > Skins **Studio**, Themes **Studio**, Mixer style **Clean Modern**.
- I 23 temi ricolorano la skin Studio, chiari compresi.

### Cosa è cambiato

- **Base:** palette e superfici, font di sistema, pulsanti, interruttori, menu, Impostazioni > Theme, browser. **Icona** nuova in tutte le misure (`tools/logo/aquila.py`).
- **Tracce** (`views/playlist.rs::studio_header`, larghezza 246): tessera colorata con il disegno dello strumento, nome, M/S/R, **volume con livello dal vivo** e **pan**. Una traccia bassa sta su una riga.
- **`views/track.rs`** (nuovo): disegni originali (`Picture`), scelti dal nome della traccia in inglese o italiano; `tile`, `level`, `pan`. Li usano Playlist, mixer e Channel Rack.
- **`playlist_tracks::Level`**: che cosa muovono volume e pan di una traccia. `Insert` = un insert; `Channel` = un canale senza insert; `Row` = tutto ciò che suona sulla traccia, mosso insieme. Un trascinamento è un passo di undo; Alt+clic azzera; il clic destro apre il menu del controllo vero.
- **Regioni:** titolo colorato, corpo sfumato, forma d'onda e note chiare; un pattern di batteria (più canali su un solo tasto) ha una riga per canale.
- **Righello:** i marker semplici sono sezioni colorate dell'arrangiamento, lunghe fino alla sezione dopo; il nome resta visibile mentre si scorre, perciò la corsia si ridisegna a ogni scorrimento orizzontale invece di spostare i pixel.
- **Barra in alto:** trasporto al centro e un solo display per tempo e posizione.
- **Mixer** Clean Modern (`views/mixer.rs`, `views/mixer/clean.rs`): tessera, curva EQ, insert (un nome lungo perde le ultime parole, non mezza lettera), pan, valori in dB di fader e picco, cursore metallico, meter sfumati, targhetta colorata in basso.
- **Channel Rack:** tessera e colore del canale, o del suo insert.
- **Piano roll:** tasti di pianoforte veri (se l'utente non ha scelto uno stile) e note nel colore del pattern.

### Verifiche

- `os-app --lib` (build ottimizzata, sorgenti finali): **1836 passati, 0 falliti, 114 ignorati**. `os-theme` 29/0, `os-ui` 45/0.
- Resto del workspace, 88 gruppi: 2054 passati, 1 fallito, 54 ignorati. Il fallito (`the_newer_pages_wordmarks_end_6_px_from_the_right_edge`) cercava lo sfondo con il vecchio grigio: ora legge `plug::BG`. Con lui è uscito un residuo vero, lo spettro di Lemon Drop disegnato sul vecchio grigio. Dopo le correzioni: `lemon-small-fx` 63/0, `lemon-drop` 29/0.
- Cursori dei plugin: un solo disegno, `kit::eq::cap`, usato ora anche da Limiter (15 test), Smith (61), 3x Osc (39), Delay (14) e SoundFont (22), oltre a Lemon Drop: 0 falliti.
- Test nuovi: `studio_track_headers_set_volume_and_pan` (volume e pan di un insert, di un canale e di più insert insieme, undo, ridisegno parziale uguale al completo) e `names_choose_their_picture`.
- Test adattati: `global_snap` (tolleranza di 0,01 px sull'allineamento) e `theme_expansion_insert_rendering_and_mixer_input_stay_independent` (carica un plugin: nella skin Studio uno slot vuoto non ha la manopola del mix).
- Immagini fuori schermo guardate a occhio: Studio, Cobalt e Moss Light per Playlist, mixer, rack e piano roll; menu e Impostazioni; Console su una copia del profilo dell'owner.
- **Non fatto:** prova in una finestra vera con audio (meter dal vivo, sensazione dei trascinamenti); installazione della nuova versione.

## 30. Ricerca: cosa migliorare dopo il redesign — 2026-12-23 (solo ricerca, nessun codice)

Richiesta dell'owner: "la migliore DAW usabile e gratuita"; ha citato separatore di stem e declipper. **Esistono già tutti e due**, ma sono nascosti: ogni voce qui sotto è stata controllata leggendo il codice, non cercando solo parole. Licenze lette su GitHub e Hugging Face il 2026-12-23. AQUILA è GPL-3.0-or-later: può includere codice MIT, BSD, Apache-2.0, LGPL e GPL-3.

**C'è già, e si trova a fatica:** stem (clip ▸ Audio processing), declipper e declicker (dentro Tesla: Tools ▸ Clean up (denoise), Ctrl+U), Audio Unit sul Mac (`os-host/src/audio_unit.rs`), Extract Chords, Detect sample tempo, partitura, video, Performance mode, comping, ARA, amplificatore NAM.

La voce della clip "Clean up audio in Tesla" apre un'altra finestra quasi omonima, "Clean up audio (denoise)", che il declipper non ce l'ha: due finestre da riunire in una sola, "Ripara".

| Da fare | Oggi in AQUILA | Base | Licenza |
| --- | --- | --- | --- |
| Ricerca globale dei comandi | Manca; la ricerca c'è solo per plugin e guida | In casa: `menu_layout::Menu::catalog`, `input_bindings::catalog`, `plugin_palette` | — |
| Stem leggeri | Demucs 4 su Python e PyTorch: diversi GB, solo CPU, 4 stem, non sui Mac Intel | HT-Demucs in ONNX: `StemSplitio/htdemucs-onnx` (166 MB), `htdemucs-6s-onnx` (136 MB, anche chitarra e piano); `pykeio/ort` | MIT; Apache-2.0 |
| Declipper migliore | `spectral::declip_with`: ridisegna le cime con una cubica | Metodo "social sparsity" (Siedenburg 2014); `Qupci/BetterDeclipper` | MIT |
| Audio in MIDI polifonico | Solo una nota alla volta: "Convert to score" in Tesla | `AThevon/basic-pitch-rs` 0.2.1 (puro Rust, modello incluso, MSRV 1.91) | Apache-2.0 |
| Pulizia della voce con rete neurale | Denoise e deverb spettrali | `Rikorose/DeepFilterNet` | MIT o Apache-2.0 |
| Strumenti campionati SFZ | Manca (c'è SoundFont 2) | `sfztools/sfizz`; suoni CC0: `sgossner/VSCO-2-CE`, `sfzinstruments/virtuosity_drums`, `freepats/*` | BSD-2; CC0 |
| Scambio con altre DAW | Solo FL Studio e MIDI | `bitwig/dawproject` | MIT |

**Da non includere, pesi solo per uso non commerciale (CC BY-NC 4.0):** `facebookresearch/DeFormer` (12 stem) e `muscriptor/muscriptor` (codice MIT, pesi no).

**Declipper misurato** (rapporto segnale/errore in dB, più alto è meglio; voce di sintesi e musica generata, taglio netto; il metodo di oggi riscritto in Python riga per riga, prototipo fuori dal repo):

| Taglio | Ingresso | Oggi | Prototipo |
| --- | --- | --- | --- |
| Voce -3 / -6 / -10 dB | 27,4 / 18,8 / 11,6 | 39,9 / 26,1 / 12,2 | 50,2 / 41,9 / 23,9 |
| Musica -3 / -6 / -10 dB | 31,2 / 21,0 / 12,7 | 41,2 / 25,4 / 18,1 | 41,2 / 33,6 / 24,3 |

Sui master schiacciati da un limiter i test di BetterDeclipper mostrano un recupero minimo.

**Corretto nel README:** mancavano gli Audio Unit; e per aprire l'app sul Mac diceva clic destro ▸ Open, strada che da macOS 15 Apple ha tolto per le app non autenticate: ora indica Impostazioni ▸ Privacy e sicurezza ▸ Apri comunque, come già fanno `tools/package/release-notes.md` e il `.dmg`. Per togliere del tutto l'avviso serve un account sviluppatore Apple a pagamento: scelta dell'owner.

## 31. ML Studio 1.2, interfaccia nuova, catene vocali, mix immersivo — 2026-12-23 / 2026-12-25

**Che cosa è entrato**

- **ML Studio 1.2** (build pubblica 2026122301), unito a tre vie con la 2026.11.17.3 come base. Conflitti chiusi tenendo le funzioni di entrambi; niente telemetria, niente server di ML.
- **Interfaccia nuova** dello stile Studio: una finestra sola (`dock.rs`), finestre piccole sopra (`floating.rs`), barra in alto (`views/control_bar.rs`), ispettore (`views/inspector.rs`), strisce del mixer (`views/mixer/studio.rs`), libreria, menu, dialoghi, finestre dei plug-in (`plugin_window/studio.rs`), menu del tasto destro (`context.rs`). Gli altri stili sono come prima. Le prove partono con Console; quelle di Studio chiamano `app.set_design(Design::Lemon, false)`.
- **29 catene vocali** (`plugin_picker_vocals.rs`): solo effetti inclusi, nomi che descrivono il suono, gli artisti solo come parole di ricerca.
- **Stili delle clip** (`clip_styles.rs`) e **ML Orbit** (8D).
- **Da SoundCraft** (MIT o Apache-2.0): import AAF (`os-aaf`), room tone, controllo delle clip audio, disposizioni degli altoparlanti. **Mix immersivo** (`immersive.rs`, crate `os-immersive`): master ADM BWF e versione per cuffie. Mostra gli insert che escono sul Master o, se passa tutto da un solo bus (il MIX BUS del modello), quelli che entrano in quel bus.
- **Italiano:** prima le tabelle vecchie in `language*.rs`, poi `language_italian.tsv`.

**Immagini del README:** `OPENSTUDIO_USER_DIR=$(mktemp -d) AQUILA_SHOTS=shots cargo run -p os-app --example shots --features shots`; poi si portano a 1800 punti di larghezza in `docs/assets/aquila/`. Altre scene con `AQUILA_SCENES`.

**Compilare in locale:** variabili, profilo e pacchetti scelti devono restare sempre uguali, altrimenti Cargo ricompila tutto una seconda volta. Servono `PYTHON=python3`, `DEVELOPER_DIR=/Library/Developer/CommandLineTools` e, per non ricompilare ML Plasma, `ML_PLASMA_BUNDLE_MACOS_AARCH64` con lo zip già pronto. `notices every_crate_shipped_is_listed` ha bisogno della rete.

**Prove il 25 dicembre:** tutte verdi su GitHub (Windows, Linux, macOS Intel) e sul Mac con Apple silicon: `os-app` 2692 passate. Le prove dell'interfaccia suonano su una scheda simulata a 48 kHz: con quella vera la sua frequenza cambiava l'esito da un computer all'altro. `OS_REAL_DEVICE=1` apre quella vera, per le prove che la vogliono.

**Batteria interna ed esportazione** (`plugins/ml-pure-player/src/sfz.rs`): in un'esportazione `sfizz` aspetta i campioni che sta leggendo, non quelli ancora in coda. A computer carico un colpo perdeva la coda, circa una volta ogni 200 esportazioni di prova. Il kit incluso ora viene letto intero; per i pacchetti scaricati c'è una pausa di 1 ms dopo le note. Trovato dalle prove su Windows, che confrontano due esportazioni byte per byte.

**Da provare a mano:** spostare la finestra dal titolo, ridimensionarla dai bordi, schermo intero, pannello di sistema per salvare, domanda di salvataggio alla chiusura, un AAF vero, la lettura del master ADM con un altro programma.

**Da fare:** circa 110 scritte dell'editor dei temi ancora in inglese; le lettere su Windows e Linux; il movimento nel tempo nel mix immersivo; il resto di SoundCraft. Gli stem senza Python sono in §34. Rami ancora separati: `claude/command-search` (ricerca delle funzioni), `claude/angry-lumiere-c18909` (declipper).

---

## 32. Ricerca di tutte le funzioni (Ctrl+Shift+F) — unita il 25 dicembre 2026

Nata da §30: gran parte di ciò che l'owner chiedeva c'era già, ma nascosto nei sottomenu del clic destro. Ora **Ctrl+Shift+F** (Cmd+Shift+F sul Mac) o la lente nella barra aprono un campo sopra la finestra principale: si scrive il nome, Invio esegue sulla selezione. La scorciatoia si cambia in Impostazioni ▸ Scorciatoie ("Cerca funzioni"); la lente si nasconde in Impostazioni ▸ Visibilità ▸ Toolbar extras. La barra 2005 completa non ha la lente: lì c'è solo la scorciatoia.

### Come è fatta

- **`command_search.rs`** (nuovo) costruisce l'elenco a ogni apertura e di nuovo a ogni Invio, così non lancia mai una voce vecchia. Non c'è un secondo registro dei comandi: le voci sono i `PItem` dei menu veri (`Menu::catalog`, `playlist::default_clip_menu`, `track_menu`, menu del canale, dello slot e della finestra del plugin) e il comando è il loro `Cmd`. **Una voce nuova in un menu compare da sola nella ricerca.**
- **La finestra è quella della palette dei plugin** (`plugin_palette.rs`, `views/plugin_palette.rs`): `PaletteUi.functions` pieno vuol dire ricerca, `Row::Function` è una sua riga. Campo, frecce, scorrimento e animazione sono gli stessi. F8 la trasforma nella palette dei plugin.
- **Nomi.** Una voce prende il nome del sottomenu solo se da sola non si capisce ("Cattura audio retroattiva › Abilitato", non "Abilitato"). Le regole sono tabelle all'inizio del file: `SORTING` (sottomenu che ordinano e basta, fuori dal nome), `NESTED` (servono due livelli), `VALUES` (elenchi di valori: una funzione sola che apre l'elenco), `LISTS`. Il test `every_function_of_the_menus_has_a_name_of_its_own` controlla che nessuna voce manchi e che nessun nome sia doppio, in tutte e 6 le lingue.
- **Ordine.** Ultime scelte, nome esatto, inizio del nome (alla pari con le funzioni della clip selezionata che hanno la parola nel nome), parole nel nome, lettere nel nome, posizione nel menu. A parità passa avanti ciò che si può fare ora, poi la finestra davanti, la clip selezionata e il resto. Cerca nella lingua dell'interfaccia e in inglese; maiuscole, accenti e ordine delle parole non contano. Le ultime 8 scelte stanno in `function_search_recent`.
- **Grigio.** Una funzione che ora non può girare resta in elenco, grigia; Invio dice perché ("Seleziona una clip audio") e la ricerca resta aperta. `refusal` ha le condizioni che i menu non controllano (lì la voce sembra attiva e non fa nulla), `needs` il motivo di quelle che il menu ha già in grigio.
- **Strumenti di Tesla.** Declip, declick, isola la voce, equalizza, sfoca, riverbero, allunga/trasponi, loop di batteria: la clip selezionata si apre in Tesla già su quello strumento (`clip_cleanup::TOOLS`, `Cmd::TeslaTool`, `cleanup_link::Session.tool`, `Logic::open_linked_tool`). Il risultato torna alla clip con il pulsante di ritorno che Tesla aveva già.
- **Traduzioni.** `language_functions.rs` (nuovo): 680 voci di menu in francese, spagnolo, tedesco, portoghese e italiano. Servono alla ricerca e traducono anche i menu, che prima mescolavano le lingue. Nomi di plugin, scale e accordi restano in inglese.

### Aggiungere o cambiare

- Voce nuova in un menu: niente da fare, salvo la riga in `language_functions.rs` per trovarla anche nelle altre lingue.
- Etichetta composta con `format!`: per i menu è testo dell'utente e non si traduce. Se è del programma, usare un `&'static str`.
- Voce che senza una certa condizione non fa nulla: aggiungere il motivo in `refusal`.

### Unione con gli altri rami

- Con ML Studio 1.2: patch pronta, `command-search-on-merge.patch`, nella cartella delle note condivise delle sessioni; si applica pulita ai checkpoint dell'unione del 2026-12-24, 01:07 e 05:07 (`ckpt/work`). Non è compilata, perché quell'unione non compila ancora. La riga `functions` di `shortcuts::COMMANDS` deve restare l'ultima: la 1.2 conta i comandi di aggancio dalla posizione 19. Dopo l'unione girare `every_function_of_the_menus_has_a_name_of_its_own`, che elenca i nomi doppi portati dalle voci nuove.
- Con il redesign di §29 (checkout principale, non committato) e con il ramo degli stem (§31): unione a tre vie dei file, nessun conflitto.
- Con il ramo del declipper (`claude/angry-lumiere-c18909`): conflitti in `clip_cleanup.rs`, `playlist.rs`, `cleanup_link.rs` ed `editor.rs`, perché lì "Clean up" e "Deverb" sono diventati un solo "Repair..." e `cleanup_editor.rs` è ora `repair_editor.rs`. Si tiene `Session.tool` e si toglie `deverb`; `repair_linked` apre lo strumento chiesto dal link, altrimenti Repair; `linked_tool` e il suo test passano in `repair_editor.rs`; in `command_search.rs` la visibilità diventa `tesla::repair::VISIBILITY`.

### Verifiche

- `cargo test -p os-app --lib` (sorgenti finali, profilo normale, tre parti in parallelo con profili propri): **1844 passati, 0 falliti, 114 ignorati**.
- La stessa suite con la ricerca unita alla nuova grafica di §29 (`ui/apple-style`, `os-app` non ottimizzato): **1846 passati, 0 falliti, 114 ignorati**; nella barra nuova la lente sta accanto a esporta e tastiera.
- Attenzione a chi compila due copie dei sorgenti con lo stesso `CARGO_TARGET_DIR`: Cargo riusa le librerie dell'altra copia se i file hanno date più vecchie. Serve una cartella per copia.
- `cargo test -p tesla --lib`: **103 passati, 0 falliti, 1 ignorato**. `cargo test -p watermark --lib`: 4 passati.
- I nove test di `command_search`: solo tastiera con una clip audio selezionata ("stem", "chords"/"accordi", "tempo", in italiano e in inglese), voci grigie con il loro motivo, ordine, accenti e ordine delle parole, ultime scelte, strumenti di Tesla, chiusura, parole e nomi unici nelle 6 lingue.
- `app::tests::the_function_search_repaints_as_a_whole_frame_would`: ogni frame ridisegnato in parte è uguale a quello intero (`assert_same`), con e senza animazioni, e alla chiusura non resta nulla sullo schermo.
- Prova provvisoria, poi tolta: 365 funzioni attive eseguite una per una, nessun panico e nessuna che fallisca in silenzio.
- Non provata a mano nell'app installata: le schermate vengono dal disegno dei test.

### Cosa resta

- I plugin per nome e le singole Impostazioni non sono nella ricerca: i primi sono nella palette (F8), le seconde hanno il loro campo.
- Fuori dall'elenco anche i menu del clic destro che `Menu::catalog` non conosce: editor degli eventi, tastiera del computer, ingressi di registrazione del mixer, orologio.

---

## 33. Repair: declipper vero, aperto dalla clip — unito il 25 dicembre 2026

Le sezioni 29–32 stanno negli altri rami: §29 e §30 nel checkout principale (`ui/apple-style`), §31 in `claude/stem-onnx`, §32 in `claude/command-search`.

Richiesta dell'owner (§30): un declipper che ripristini davvero l'audio clippato, raggiungibile dalla clip. L'app non scarica nulla e non ha librerie nuove: `realfft` era già in `Cargo.lock`.

### Cosa c'è ora

- **Una finestra sola, "Repair"**: una striscia sotto la forma d'onda di Tesla con Declip, Declick, Denoise e Deverb, da usare insieme o da soli. Si apre dal menu della clip, cioè dall'icona nel suo titolo ▸ **Repair...** (primo livello), con il pennello di Tesla, con Tools ▸ Repair... o Ctrl+U.
- **Tolte**: "Clean up audio in Tesla..." e "Deverb in Tesla..." dal menu della clip; "Clean up (denoise)..." e i due "Deverb..." da Tesla; `cleanup.rs` e `cleanup_editor.rs`.
- **Livello di clipping**: si trova da solo, lato per lato e canale per canale, ed è una linea sulla forma d'onda. La manopola lo cambia, Auto lo ritrova, un trattino vuol dire che non c'è clipping.
- **Ascolto**: Original, Repaired, Difference, tutti allo stesso volume. Cancel ferma il lavoro; niente cambia prima di Apply (un passo di undo) o di Apply to track.
- **Le punte ricostruite superano il vecchio tetto.** Restano intere in float a 32 bit e si abbassa il volume: dentro Tesla quello del campione, nel Playlist il gain della clip, nello stesso passo di undo. Il messaggio dice di quanti dB.
- **Denoise e Deverb** sono quelli di `spectral.rs` e `restore.rs`: misurati contro quelli della vecchia finestra della clip, vincono in tutti i 12 casi. Il rumore si stima da solo dai momenti più quieti, oppure si impara da una selezione (Learn, Alt+U).

### Metodo (`plugins/tesla/src/declip.rs`)

- Social sparsity (Siedenburg, Kowalski, Dörfler, ICASSP 2014). Il porting è stato confrontato con il prototipo Python: stesso risultato al millesimo di dB.
- **Due stime per ogni punta**, con finestre di 1024 e 4096 campioni (a 44,1 e 48 kHz): la corta per gli attacchi, la lunga per le note tenute. Si prende la media, spostata verso la vecchia cubica quando le due non concordano, al massimo per metà.
- **Si lavora solo dove serve**: tratti con campioni clippati, più 4096 campioni di contesto per lato, divisi su tutti i core meno uno. Si scrivono solo i campioni clippati; gli altri restano identici bit per bit.
- **Ricerca del livello** (`find`): cerca i tratti piatti dove il segnale stava ancora salendo. Regge dither, ricampionamento, AAC e MP3.

### Misure

Rapporto segnale/errore in dB, più alto è meglio: vecchia cubica (con il livello migliore per lei) → metodo nuovo (livello trovato da solo). Segnali di 4 s mono; le voci del Mac e le suonerie di macOS sono servite solo in locale e non stanno nel repo.

| Segnale | Taglio a -3 dB | a -6 dB | a -10 dB |
| --- | --- | --- | --- |
| Voce generata | 30,4 → **38,1** | 22,1 → **32,4** | 19,3 → **24,6** |
| Musica generata | 30,0 → **37,1** | 18,6 → **27,9** | 8,1 → **19,7** |
| Voce del Mac, italiana (Alice) | 40,8 → **53,6** | 29,5 → **41,2** | 15,1 → **25,8** |
| Voce del Mac, inglese (Samantha) | 40,8 → **48,3** | 24,1 → **32,1** | 14,4 → **20,4** |
| Suoneria Blues | 46,4 → **65,1** | 34,1 → **44,9** | 24,7 → **32,2** |
| Suoneria Strum | 33,8 → **38,1** | 19,8 → **27,9** | 12,3 → **20,8** |
| Suoneria Timba | 32,8 → **34,2** | 22,7 → **24,3** | 16,5 → **18,6** |
| Suoneria Piano Riff | 28,5 → **39,0** | 17,2 → **25,5** | 9,6 → **18,1** |
| Suoneria Milky Way | 46,6 → **63,8** | 38,3 → **42,9** | 27,3 → **28,4** |
| Suoneria Circuit | 42,2 → **46,3** | 27,7 → **35,9** | 16,5 → **26,9** |

- Il nuovo vince in **30 casi su 30**; il guadagno minimo è 1,15 dB (Milky Way a -10 dB).
- **File clippati e poi convertiti** (-4 e -8 dB, 4 segnali): a 16 bit, con e senza dither, +8…+17 dB su prima; AAC e ricampionati +7…+19 dB; MP3 a 128 kbit/s +5…+18 dB, ma in un segnale su quattro il livello non si trova. Con un filtro passa-alto dopo il taglio il livello si trova in 5 casi su 8. Dove non si trova, l'audio resta com'è e si può mettere il livello a mano.
- **Falsi allarmi**: 0 su 91 segnali non clippati (seni, onde quadre, rumore, voci, musica, saturazione morbida).
- **Master schiacciati da un limiter: non recuperano nulla.** Otto segnali spinti di 12 dB in un limiter (`alimiter` di ffmpeg): in sette il livello non si trova; forzandolo al 95% del picco il risultato non cambia di un decimo di dB. Non ci sono punte tagliate da ricostruire, il limiter ha abbassato tutto il segnale. Serve il mix di prima del limiter. Lo dice anche la guida.

### Tempi

Canzone generata di **3 minuti stereo** a 44,1 kHz, clippata a -6 dB, su questo Mac (M4, 10 core, 16 GB, 9 thread). Tre misure senza compilatori in corso:

| Declip | Declick | Denoise | Deverb |
| --- | --- | --- | --- |
| **7–8 s** | meno di 0,1 s | 0,5–0,6 s | 0,4 s |

Con il Mac occupato dalle compilazioni il declip è arrivato a 26 s. Il lavoro cresce con quanto audio è clippato, non con la durata del file. Per rifare la misura: `cargo test -p tesla --lib three_minutes -- --ignored --nocapture`.

### File

- **Nuovi in `plugins/tesla/src`**: `declip.rs` (metodo e ricerca del livello), `repair.rs` (motore e stato della striscia), `repair_editor.rs` (clic, ascolto, Apply), `signals.rs` (segnali di prova).
- **`os-app`**: `clip_cleanup.rs` (gain della clip, nomi, cartella `Rendered/Repaired`), `playlist.rs` (una voce al posto di due), `workspace_visibility.rs` (una riga al posto di due, stessa chiave `visible_tesla-cleanup`), `rack.rs` (il menu della clip può avere 21 voci).
- **`views/playlist.rs`**: la forma d'onda tagliava a 0 dB **prima** di applicare il gain, quindi una clip riparata sarebbe sembrata ancora clippata. Ora il gain viene prima.
- **Documenti**: `docs/user-guide.md` (un articolo al posto di due), `docs/status.md`, `docs/alpha-checklist.md`, `README.md`, `tools/ml-studio-helper/test_guide.py` (tre domande nuove).

### Verifiche

- **Tesla, `cargo test -p tesla --lib`**: 116 passati, 0 falliti, 2 ignorati (uno è la misura dei tempi).
- **`os-app`, `cargo test -p os-app --lib`**: 1836 passati, 0 falliti, 114 ignorati.
- **I test nuovi coprono**: il metodo nuovo contro la vecchia cubica a -3, -6 e -10 dB; i campioni non clippati identici bit per bit; l'audio pulito che torna uguale; Cancel a metà lavoro; il giro completo clip → Tesla → Apply → undo, con il file a 32 bit identico; la clip abbassata disegnata intera nel Playlist.
- **Guida**: `tools/ml-studio-helper/test_guide.py`, 11 su 11.
- **App vera, senza finestra e su un profilo di prova** (`--serve`, `--render`, `--screenshot`): "Repair..." compare al primo livello del menu della clip; un file con punte a +5,1 dB, abbassato di volume, si esporta intero (errore 149 dB sotto il segnale, anche sui 2862 campioni oltre 0 dB).
- **Non provato**: la finestra vera di Tesla aperta dalla clip con il mouse. Il giro completo è coperto dai test, l'aspetto della striscia da immagini disegnate senza finestra.

### Da sapere

- **Unione con gli altri rami:** i punti che si toccano sono in `declipper.md`, nella cartella di note del gruppo. Il limite del menu della clip va a 22 quando c'è anche `claude/stem-onnx`. `claude/command-search` modifica `cleanup_editor.rs`, che qui non c'è più.
- **ML Studio 1.2:** unione provata in una copia. La 1.2 cambia in Tesla solo `editor.rs` e `view.rs`; Repair aggiunge un conflitto, su una riga della griglia degli strumenti di `view.rs` (come risolverlo è in `declipper.md`). La striscia usa i colori `plug::` e non conosce il tema `aero` della 1.2.
- **Cache di cargo:** il 24/12 `~/.cargo/git` e gli archivi di `~/.cargo/registry/cache` erano vuoti. Con l'OK dell'owner, `cargo fetch --locked --target aarch64-apple-darwin` li ha ripresi (34 MB, solo Mac).
- **Parte generata della guida:** era già rimasta indietro a `68afacf5` (951 righe). Qui sono cambiate solo le voci di Repair; una passata di `packaging/expand-guide-reference.py` dopo le unioni la rimette in pari.

---

## 34. Stem senza Python — unito a `michael-lane` il 25 dicembre 2026 (pull request 1)

La separazione degli stem gira **dentro il programma** da un modello ONNX. Il primo uso scarica 166 MB (136 MB per i sei stem) invece di diversi GB, poi funziona senza rete. Dettagli in `crates/os-stems/README.md`.

### Cosa cambia per chi la usa

- **Clip audio ▸ Stem separation...** è al primo livello del menu, non più sotto Audio processing.
- Una sola domanda, solo al primo uso: "Download the separation model (166 MB)?". Poi il download e il lavoro, con una barra e Cancel, che ha effetto alla fine del segmento in corso.
- Gli stem ora **risommano alla clip**: "other" è la clip meno gli altri stem, non la risposta della rete.
- Come prima: scelta degli stem, tracce nuove con un solo passo di undo, clip originale silenziata, nessun import se la clip è cambiata, ML Chop.
- **4 o 6 stem** dal dialogo della 1.2, che nello stile Studio ha una finestra sua (`stems` in `views/dialog/studio.rs`). Negli altri stili è quello di prima, ma tradotto. "Limit CPU usage" dà al motore 2 thread, "Safe mode" 1. **I pezzi di batteria (Drum separation) usano ancora Python:** non c'è un loro modello ONNX.

### Tempo e memoria

Canzone di 180 s, MacBook Air M4 (16 GB), 4 thread come il motore di prima, Mac quasi libero, dal test dell'app con i modelli veri e da un programma a parte:

| | tempo | memoria di picco | somma degli stem |
|---|---|---|---|
| 4 stem | 65 e 77 s | 1,85 GB | entro 3e-8 |
| 6 stem | 50 e 58 s | 1,82 GB | entro 3e-8 |

Con altre compilazioni in corso un segmento passa da 2 a 15 s: misurare solo a Mac libero.

### Come è fatta

- **`crates/os-stems`** (nuovo, non conosce l'app): `join.rs` taglia e unisce i segmenti di 7,8 s come `apply_model` di Demucs; `resample.rs` porta la clip a 44,1 kHz e gli stem indietro; `separate.rs` consegna l'audio man mano, quindi gli stem non stanno mai interi in memoria.
- **`htdemucs.rs`** esegue il modello con **`rten`** 0.28 (Rust puro, 13 crate nuovi, niente da spedire a parte). `tract`, la prima scelta, funziona ed è un sesto più veloce (2,5 s a segmento contro 3,05, stesso carico), ma arriva a 4,7 GB di memoria contro 1,6, ci mette 3 s ad aprire il modello e porta un centinaio di crate. `ort` non è servito.
- **`fourier.rs`**: le trasformate di Fourier con FFT. Nei file ONNX sono convoluzioni con nuclei da 4096 campioni, circa un quarto dei calcoli con 4 stem e un terzo con 6: si taglia il grafo e si fanno fuori dalla rete.
- **`stem_engine.rs`** (nuovo): file audio, modello, stem e thread in ingresso; cartella di WAV, avanzamento e annullamento in uscita. Scarica i modelli, fissati per revisione e SHA-256; il file prende il suo posto solo se è intero e giusto, e l'SHA-256 si ricontrolla a ogni uso.
- **`stem_separation.rs`**: cambia solo dove chiama il motore. `network()` dice quale modello serve una scelta; `None` (batteria) vuol dire motore Python, che resta com'era.
- **Messaggi**: il testo di ogni finestra di messaggio passa ora dalla traduzione, riga per riga (`said` in `views/dialog.rs`); una riga con un numero o un nome dentro resta in inglese, quindi i numeri vanno su una riga loro o nella barra (`Msg::progress`, in byte o in centesimi con `dialog::PERCENT`).
- **`stem_old_engine.rs`** (nuovo): il motore Python già installato non viene toccato. Dopo una separazione riuscita l'app chiede una volta sola se toglierlo; restano comunque la sua cartella `Separated` (i progetti la usano) e ogni file che non è suo. Se ci sono i modelli della batteria non chiede nulla.

### Trappole

- **Dove si taglia il grafo**: entra lo spettro in `/Reshape_2_output_0`, non in `/Cast_1_output_0` che viene subito dopo. Quel Cast non cambia il tipo, `rten` lo toglie mentre carica e ignora in silenzio il valore dato alla sua uscita: il risultato è giusto, ma la rete rifà lo spettro da sola. Lo prova `tests/data/shares.onnx`, un modello minuscolo con gli stessi nomi.
- **`cargo ... --offline` dopo un crate nuovo** può spostare anche altre versioni nel `Cargo.lock`. Qui ha solo aggiunte: usare `--locked`.
- `cargo-about` non è installato: le voci di `THIRD-PARTY-NOTICES.txt` sono state aggiunte a mano nel suo formato. Il test `notices` controlla che ci siano tutte.

### Unione con la 1.2 (§31)

Fatta il 25 dicembre nella pull request 1: file di `michael-lane`, poi solo gli agganci al motore (`stem_separation.rs`, una voce in `playlist.rs`, una riga in `app.rs`, due in `dialog.rs` e `lib.rs`).

### Verifiche

- `os-stems`: 11 passati, anche compilato per Mac Intel (con Rosetta). I segmenti si uniscono come in Demucs (scarto 1e-6, 13 lunghezze); gli stem risommano alla clip entro 1e-6 a 8, 22,05, 44,1, 48 e 96 kHz; annullamento, clip vuote, mute o rotte, disco pieno, modello sbagliato.
- `os-app --lib` dopo l'unione con §31, su questo Mac: 2699 passati, 0 falliti. `monitoring_tiny_callbacks...` misura buchi audio in tempo reale e ogni tanto fallisce qui: una volta su due passate, anche senza il motore.
- **Test che leggono la coda audio** devono prendere `crate::capture::TEST_RECORDING`: un altro test può accendere il monitoraggio ASIO, che accorcia la coda. `overloaded_feeder_releases_engine...` non lo faceva: accanto ai test sul monitoraggio falliva 36 volte su 51, da solo mai.
- `notices`: 3 passati.
- **Canzone intera contro Demucs originale** (PyTorch, pesi ufficiali a 6 stem): batteria, basso, voce, chitarra e piano uguali entro 1,6e-4 (almeno 74 dB). "other" è diverso di proposito: gli stem di Demucs non risommano alla canzone (qui fino a 0,37), il resto lo prende "other".
- Contro gli stem veri della canzone di prova (sintetica), SDR con 4 stem: voce 17,9 dB, basso 16,4, batteria 16,1, "other" 13,6. Con 6 la chitarra sintetica finisce quasi tutta in "other", anche con Demucs originale.
- Le FFT danno gli stessi numeri di Demucs in PyTorch: spettro entro 1,2e-7, ritorno entro 3,6e-7.
- Risposta della rete, su un segmento con valori fino a 4,89: `rten` tagliato più FFT contro il file intero in ONNX Runtime, scarto massimo 9,1e-4 (77 dB). Viene dai nuclei a 16 bit delle trasformate nei file, non da `rten`: ONNX Runtime con lo stesso taglio ha lo stesso scarto.
- **Altre piattaforme** (CI della pull request 1). Windows e Linux: verde. Mac Intel: l'app intera compila e i test degli stem passano; al primo giro 7 test di altre parti erano rossi, 5 anche in `michael-lane`. Venivano dalla frequenza della scheda audio vera (ora simulata in tutti i test) e da una soglia di velocità.
- **Nuovo file sorgente, anche uno script di prova**: serve l'intestazione di copyright, la controlla `cargo test -p watermark`. La prima CI è stata rossa solo per questo.
- **Provata nell'app vera il 25 dicembre** con clic veri (`tocca.sh`), su 30 secondi di canzone: 4 stem in 11 s, 6 in 10 s, tracce nuove e originale in muto, somma degli stem meno originale sotto −91 dB, annullamento a metà senza resti, modello mancante e modello rovinato. Non provato lì: il download vero (lo prova un server locale nei test) e undo da tastiera (passa dai test).
- **Lanciare i test di `os-app` a mano** richiede `DEVELOPER_DIR=/Library/Developer/CommandLineTools` anche mentre girano (compilano il motore vocale) e `OPENSTUDIO_USER_DIR` su una cartella vuota, altrimenti vedono il profilo vero.
- Per rifare le misure: `a_real_song_becomes_four_and_six_stems` (ignorato, vuole `AQUILA_STEMS_ROOT` e `AQUILA_STEMS_SONG`).

---

## 35. Sei effetti nuovi (`plugins/aquila-fx`) — 25 dicembre 2026

Richiesta dell'owner: "fai una ricerca e crea altri plugin". La ricerca ha confrontato gli effetti di serie con quelli di Logic, Live, Bitwig, Cubase e Fender Studio Pro, e ha tolto dall'elenco ciò che c'era già sotto un altro nome (tremolo e auto-pan in ML Balance, wah in ML Filter, beat repeat e shimmer in ML Time Shaper, doubler in ML Chorus). Restavano questi.

| Effetto | Che cosa mancava |
| --- | --- |
| **ML Gate** | Un gate aperto da un'altra traccia, con chiave filtrata, isteresi, look-ahead e Duck |
| **ML Bus Comp** | Un compressore da bus: rilascio automatico, ginocchio che segue il rapporto, lancetta, Clip a −0,5 dB |
| **ML Saturator** | Era nel README, nel menu e nei gruppi, ma non esisteva. Quattro caratteri, armoniche pari, una o tre bande, livello pareggiato |
| **ML Low End** | L'ottava sotto e le armoniche per i piccoli altoparlanti, alla stessa parte del suono a ogni volume |
| **ML Width** | Allargare un suono mono senza che la somma cambi |
| **ML Rotor** | L'altoparlante rotante degli organi |

### Come sono fatti

- **`lib.rs`**: `trait Effect` (impostazioni, suono, finestra) e `Fx<E>`, il plug-in attorno: ingresso della chiave, latenza che può cambiare mentre suona, valori impossibili fermati all'ingresso, `set_exporting` per ciò che si ascolta soltanto.
- **`control.rs`**: che cosa vuol dire ogni passo di una manopola, il suo testo e la lettura di un testo scritto a mano; `describe!` ne fa la `Spec` che il telaio di `lemon-small-fx` conosce. Gli `id` dei parametri stanno nei progetti salvati: non cambiarli, e aggiungere i nuovi in fondo.
- **`filter.rs`**: filtro a variabili di stato, incroci a 24 dB/ottava, massimo mobile, sovracampionamento per quattro (129 prese, 32 campioni di ritardo). **`shape.rs`**: le curve con il loro integrale (ADAA). **`panel.rs`**: i pezzi delle finestre.
- **`plugins/ml-gate`** e gli altri cinque: solo l'esportazione CLAP e VST3.
- La chiave senza side chain è il suono della traccia stessa: è il motore che la passa così (`run_slot`). In un altro programma un ingresso scollegato è silenzio: lì va spento **Side chain**.

### Aggiungerne un altro

Un file in `aquila-fx`, una riga `pub type` in `lib.rs`, il pacchetto di dieci righe in `plugins/`, poi: `Cargo.toml` (members), `crates/os-session/Cargo.toml` e `plugins.rs` (`LINKED_EFFECTS` e la lista degli ingressi, nello stesso ordine), `tools/bundle-plugins`, `native-effects-groups.json`, `plugin_window/stock.rs` (colore), `plugin_artwork.rs` (immagine), `plugin_words.rs` (parole per trovarlo), le due guide, README, CREDITS.

### Verifiche

- `cargo test -p aquila-fx`: tempi del gate a mezzo millisecondo, curva del compressore a 0,02 dB, toni estranei del saturatore sotto −80 dB (Soft, 24 dB di Drive, 5 kHz), ottava di ML Low End costante entro 0,1 dB da 0 a −40 dBFS, somma mono di ML Width identica entro un milionesimo, velocità del rotore. Tutti: stesso suono con blocchi di 1, 193 e 512 campioni, da 8 a 384 kHz, ogni manopola ai due estremi, ogni impostazione una volta sola nella finestra.
- Le immagini del selettore: `OS_SHOT_DIR=<cartella> cargo test -p aquila-fx pictures -- --ignored`.

### Cosa resta (dalla stessa ricerca)

Suoni pronti e gate per ML Amp (oggi si apre vuoto), accordi da un tasto come effetto sulle note, una batteria sintetica, delay a pattern, risonatori accordati, un EQ che copia il suono di un'altra traccia. Il progetto di ognuno, con le formule e le prove, è in `catene-vocali/appunti/progetto-plugin.md` sul disco dell'owner. Non copiare da `plugins/ml-plasma/vendor/gridline`: è GPL-3.0-only.

---

## 36. Caccia ai difetti — 25 dicembre 2026

Trovati leggendo il codice percorso per percorso e con una scimmia che preme a caso; ognuno è stato ricontrollato e ha una prova sua.

**Lavoro o suono che si perdeva**

- Una canzone nuova senza tracce, come la apre l'aspetto Studio, **non si salvava** ("no channels") finché non aveva un canale. Ora il file senza canali è valido, e i canali aggiunti dopo trovano il loro posto (`os-flp`, `Layout::rack`).
- Curve di intonazione, segni della partitura e velocità delle clip pattern finivano **su un'altra nota o clip** dopo il salvataggio, se erano state create in un ordine diverso dal tempo.
- Le copie automatiche e quelle di recupero erano senza lo stato di AQUILA (clip al contrario, compensazione, icone, posti immersivi).
- "Clean up and save" poteva **cancellare campioni** usati solo dai pad della batteria o dallo slicer; il progetto compresso non li portava. Ora conta tutto ciò che il file del progetto nomina, e `own_samples.rs` li copia, li sposta e li cerca.
- Togliere il nome a un canale bloccava ogni salvataggio.
- New, Open e chiusura durante una registrazione mettevano la registrazione **nella canzone nuova** o la perdevano. Ora finisce nella sua, e solo dopo si va avanti (`after_take`).
- Con il disco pieno la registrazione continuava a vuoto fino a Stop. Ora si ferma subito e tiene ciò che è scritto, anche senza spazio per una seconda copia (`wav_in_place`). Le registrazioni oltre i 4 GB scendono a 24 o 16 bit invece di fallire.
- Con punti di tempo nella canzone, le registrazioni partivano nel posto sbagliato.
- "Copy used samples" scambiava due suoni con lo stesso nome e la stessa grandezza.
- Un clip al contrario tornava al contrario dopo averlo raddrizzato; nelle tracce congelate l'impostazione si perdeva.
- Un valore impossibile da un plug-in ammutoliva la traccia per sempre.
- L'esportazione immersiva lasciava fuori ciò che suona dritto nel Master e ignorava i livelli delle mandate; in cuffia un suono collocato era più forte.
- Con la qualità alta spenta, l'esportazione poteva contenere la canzone di ML Reference.

**Il resto**: Delete dal menu di una nota cancellava l'automazione sotto; la separazione scriveva sopra la domanda "Salvare?"; un crash con la riga Region dopo annulla e ripeti; ripeti di un passo composto riportava solo il primo di più canali; esportare più tracce sopra file esistenti falliva alla fine; "Arm recording" dal menu della traccia non registrava nulla; gli stili delle clip perdevano lo stretch proprio e si sommavano; "Fill gaps" accettava un fondo accelerato; una traccia nuova da un file MIDI finiva dove stava il puntatore; annullare una traccia da registrare lasciava il suo insert; "un'altra traccia come questa" non faceva nessuna traccia per uno strumento; un AAF con una registrazione mancante perdeva i suoi tagli; il ciclo di una canzone compariva in quella dopo; "Record from" e "Monitor external input" di una traccia non erano nel file; una canzone già salvata con nome veniva riproposta come recupero all'avvio seguente.

**La scimmia** (`monkey.rs`, ignorata): `AQUILA_MONKEY=<primo seme>,<semi>,<passi> cargo test -p os-app --lib monkey -- --ignored --nocapture`, su un profilo vuoto e in una gabbia senza rete. Ogni 7 passi annulla e ripete, ogni 40 salva e rilegge, e la canzone deve restare uguale.

---

## 37. Sei strumenti propri (`plugins/aquila-synths`) — 26 dicembre 2026

Richiesta dell'owner: "fai anche strumenti! synths ecc". AQUILA aveva campionatori, FM, wavetable, additivo e SoundFont; mancavano un sintetizzatore analogico vero, i pianoforti elettrici, l'organo, le corde pizzicate, le percussioni intonate e una batteria sintetica. Sono tutti a sintesi pura: niente campioni, quindi niente licenze né download.

| Strumento | Che cosa è |
| --- | --- |
| **ML Analog** | Due oscillatori con sync e modulazione incrociata, sub, rumore, filtro a scala non lineare, due inviluppi, onda lenta, fino a otto voci per tasto, deriva, chorus |
| **ML Keys** | Tre pianoforti elettrici a modelli fisici: Tine, Reed, Clav; preamplificatore, tremolo, phaser, chorus, cassa |
| **ML Organ** | 91 ruote foniche con gli ingranaggi veri, nove drawbar, percussione, vibrato a scanner, altoparlante rotante (lo stesso di ML Rotor) |
| **ML Pluck** | Corde a guida d'onda con corpo risonante: chitarre, bassi, arpa, liuto, koto, banjo |
| **ML Mallet** | Barre, tubi, lamelle e campane a sintesi modale: marimba, vibrafono, celesta, kalimba, campane |
| **ML Drum Synth** | Dodici suoni di batteria fatti sul momento, ognuno con due circuiti (Round e Hard) |

### Com'è fatto

- **`plugins/aquila-synths`** è la base: `Instrument<S>` (il plug-in attorno), `Player` (chi suona: pedale, bend, glide, una voce o molte, voci rubate che sfumano in 4 ms), `osc` (onde senza aliasing: correzioni di 12 campioni su ogni bordo, sotto −92 dB), `env`, `half` (dal doppio della frequenza), `keyboard` (la tastierina in fondo alla finestra, suonabile), `proof` (il banco di prova: ogni strumento passa `proof::holds`, scrive i preset da una tabella e i brani di prova).
- Ogni strumento è **un pacchetto suo** (`plugins/ml-analog` e gli altri) con il tratto `Synth`: impostazioni, suono, disegno della finestra.
- Le voci lavorano a tratti di 64 campioni al massimo; ciò che piega il suono gira al doppio della frequenza.
- Non prendono il volume e il pan del canale (`Levels`): ci pensa AQUILA sull'uscita.

### Provarli

`catene-vocali/provasynth.sh <pacchetto> [prove]`; con `OS_SHOT_DIR` disegna le finestre, con `AQUILA_DEMO_DIR` scrive i brani, con `AQUILA_WRITE_PRESETS=1` i preset, con `AQUILA_LOUDNESS=1` ne elenca il volume, con `CARICO=1` misura il processore.

### Aggiungerne un altro

Il pacchetto, poi: `Cargo.toml` (members), `crates/os-session/Cargo.toml` e `plugins.rs` (`LINKED_INSTRUMENTS` e la lista degli ingressi, nello stesso ordine), `tools/bundle-plugins`, `native-generators-groups.json`, `plugin_window/stock.rs`, `plugin_artwork.rs` con la figura, `plugin_words.rs`, le due guide, README.

---

## 38. Plug-in di altri dentro il pacchetto (`packaging/plugins`) — 26 dicembre 2026

Richiesta dell'owner: "cerca plugin open source con licenza adatta e integrali nel bundle di aquila! così nessuno li deve andare a cercare e scaricare!"

- **L'elenco** è `packaging/plugins/plugins.json`: autore, licenza, sorgente esatta e, per ogni sistema, il file del rilascio ufficiale con peso e SHA-256. Solo progetti con licenza libera letta nel loro deposito; quelli gratuiti ma chiusi restano nel catalogo della libreria, da scaricare uno per uno.
- **`collect.py get <sistema> <cartella>`** scarica (solo ciò che ha l'impronta giusta), apre l'archivio, tiene solo il CLAP o il VST3 e lo alleggerisce: per il Mac una sola architettura, con firma ad hoc nuova. **`tools/plugin-check`** prova ogni plug-in in un processo a parte: lo crea, lo fa suonare un secondo, salva e rilegge lo stato. **`collect.py pack`** fa un archivio per progetto e l'indice.
- **`.github/workflows/plugins.yml`** lo fa per i tre sistemi e tiene il risultato in memoria finché l'elenco non cambia; il rilascio mette i pacchetti accanto al programma (`Plugins`, sul Mac in `Contents/Resources/Plugins`). Si può lanciare da solo per provare l'elenco.
- **Nel programma** (`crates/os-session/src/plugins/included.rs`) si leggono solo dall'indice: niente scansione all'avvio. Il primo uso apre l'archivio nel profilo, in `Included plug-ins/<nome>-<impronta>`: così il Mac non lo mette in quarantena e il pacchetto firmato resta intatto. Una copia installata dall'utente viene prima. `AQUILA_INCLUDED_PLUGINS=<cartella>` li prende da un'altra parte, per le prove.
- **Crediti:** la tabella in `CREDITS.md` si scrive con `collect.py credits`; `collect.py check` controlla che sia aggiornata. Ogni archivio contiene il testo della licenza e l'indirizzo della sorgente.
- **Attenzione ai falsi:** su GitHub ci sono molti depositi con nomi di plug-in commerciali e solo un pulsante "Download". Si prende solo dal deposito dell'autore.

## 39. Versione della sera del 26/12: strumenti, catene, mixer moderno

- **Dentro:** i sei strumenti (`plugins/ml-{analog,keys,organ,pluck,mallet,drum-synth}`), i sei effetti, Ripara e la ricerca delle funzioni, 119 catene nuove, il mixer Clean Modern come primo aspetto (`prefs::MIXER_STYLE`, la quarta scelta "Studio" sono le strisce dell'aspetto Studio, `views/mixer/studio.rs::active`).
- **Catene:** le ricette stanno in `plugin_picker_vocals.rs` (lingua e 29 voci) e `plugin_picker_more_chains.rs`, scritto da `catene-vocali/appunti/catene/ricette.py` (`rust <file>`): si cambia lì, non nel file. `Fx { effect, knobs, mix }` nomina le manopole come le mostra l'effetto (`os-session/src/knob_text.rs` trova il punto). I preferiti si ricordano per posizione: le catene nuove vanno in fondo a `BOOKS`. Banco: `banco.sh <json> <cartella>` suona ogni catena sulla sua registrazione (`sorgenti.py`, solo locale) e `misura.py` confronta volume, picco e bande; `ricette.py pareggia` trova il guadagno di ognuna (`volumi.json`).
- **Gruppi delle catene:** l'indice è salvato nelle catene dell'utente (`GROUPS`), l'ordine mostrato è `ORDER`.
- **Difetto trovato con il banco:** ML Gate e ML Bus Comp nascevano con Side chain acceso; un host dà silenzio dove nessuna traccia è collegata, così il gate restava chiuso e il compressore fermo. Ora nasce spento.
- **Fuori, per la prossima volta:** plugin degli altri nel pacchetto (lista vuota: `aquila-release.yml` salta quel lavoro da sé; verdetti in `appunti/plugin-inclusi/verdetti-nuovi.jsonl`, articolo della guida in `lavoro/collega`), funzioni di StemDeck (`appunti/stemdeck/`), proposte per l'uso più intuitivo (`appunti/intuitivo/`), difetti da verificare (`appunti/difetti-26-12/`).
- **Dentro anche le correzioni al salvataggio**, finite da un altro programma sul ramo `antigravity` (consegne in `catene-vocali/corsie/antigravity/consegne`, resoconti in `esiti/`): rilette e unite.
- **Prima di mandare:** compilare i test di tutto il workspace (`cargo check --workspace --tests`), non solo quelli dell'interfaccia: la prova di `knob_text.rs` non compilava in `os-session` e si è visto solo dopo.

---

## 40. Strumenti persi salvando senza finestra — 27 dicembre 2026

- **Difetto:** con `--serve` (il socket, senza finestra) il salvataggio scriveva dieci strumenti con il solo nome, senza plug-in né impostazioni: i sei del §37, ML Drums, ML Ambient, ML Pure Player e ML 12 Bit. Alla riapertura tacevano. In una canzone fatta nella finestra restavano le impostazioni di prima. Salvando dalla finestra non succede.
- **Causa:** la stessa regola scritta due volte. Quella della finestra (`os-app/src/project_plugins.rs`) era aggiornata, quella di `os-session` era ferma a ML Chop, ML Wave e ML Plasma. Ora ce n'è una sola, `has_companion_clap` in `os-session`, e non elenca nomi: un plug-in di serie nuovo si salva da sé.
- **Canzoni già salvate così:** si aprono con gli strumenti al loro posto e il suono di partenza, e il messaggio di apertura lo dice (`mend_bare_names`). Note e mixer ci sono; le manopole no, perché nel file non sono mai state scritte.
- **`set_channel` con `sample_path`:** il campionatore ora segue il file. Prima il salvataggio rimetteva quello vecchio.
- **Prove:** `linked_instruments_save_wrapped_and_reopen`, `instruments_saved_by_name_alone_play_again`, `a_moved_sample_is_saved_where_it_is_now`.

## 41. Versione grande: karaoke, ML Denoise, ML Pedals, Match, loop, 78 plug-in — 27 dicembre 2026
Da `5bff4410` in poi lavora una sola sessione. Tutto è nel ramo `prova/ricerca-declipper` della cartella di lavoro `catene-vocali/codice`.

- **Karaoke** (`crates/os-app/src/stage.rs`, `Action::Stage`): la schermata copre la finestra (`views::paint` disegna solo lei). La voce non passa dal mixer: `os_session::live_voice` prende il blocco del microfono in `capture::take_in` e lo somma all'uscita in `device.rs` (`Mix::block_at`), con ML Denoise, taglio dei fischi, SnapTune, compressore, eco e sala. Mentre si canta i buffer sono al massimo 128 (`audio_cfg::short`). Il numero accanto al microfono è misurato con i tempi dei due dispositivi.
- **Fischio (Larsen):** con l'autotune nel giro non è un tono puro, quindi un filtro da solo non basta. `live_voice::Room` misura quanto della cassa arriva al microfono nei momenti in cui nessuno canta e tiene il ritorno 12 dB sotto il limite; se un suono resta fermo per quasi un secondo, abbassa la voce per 90 ms e guarda se il microfono la segue.
- **Parole** (`os_model::lyrics`, campo `Timeline::lyrics`): `.lrc` letto e scritto; il testo senza tempi si dispone da solo sulle frasi del cantante (`lyrics::place`). Annulla passa da `Snap::Scoring`.
- **ML Denoise** (`plugins/aquila-fx/src/denoise.rs`): nessun ritardo. Il rumore si impara solo quando nessuno canta, e lo dice l'intonazione (autocorrelazione), non lo spettro. È il primo effetto delle 47 catene vocali; il passo `Gate` delle ricette non c'è più, si chiama `Hush`.
- **ML Pedals** (`pedals.rs`): 32 campioni di ritardo (sovracampionamento). I 24 suoni sono pareggiati da `the_rigs_are_as_loud_as_each_other`: se si tocca il suono, rifare i valori `level`.
- **Loop:** `loop_fit.rs` e `loop_key.rs`; nelle prove l'adattamento automatico è spento (`FIT_DROPS`).
- **Plug-in di altri:** 78 progetti su Windows e Mac Apple silicon, 76 sui Mac Intel, 71 su Linux (lì Odin 2 cade ancora alla prova, in meno di mezzo secondo: da capire). Odin 2 cadeva se tolto nei primi secondi, mentre un suo filo prepara le immagini (sul Mac a ogni avvio, perché `/Library/Audio/Presets` non è scrivibile): la prova lo toglieva subito e lo scartava. Ora la prova non distrugge l'istanza, e AQUILA non distrugge un plug-in di un file prima di un minuto dalla nascita (`SETTLES` in `os-session/src/plugins.rs`). `collect.py check` ora chiede solo Mac e Windows. BitDOS e RS Algorithmic Verb hanno un file solo per Apple silicon: il Mac Intel di GitHub non può provarli, quindi l'esito della prova fatta a mano sta nella scheda (`tried`). Un CLAP che sta in una cartella con lo stesso nome (Firefly Synth 2 su Windows e Linux) si apre dal file che c'è dentro (`opens`). Lasciati fuori: grm-guitar e ampforge (cercano aggiornamenti in rete), ami-sampler (campioni di dischi commerciali), crunchy (caratteri Futura), penare (carattere senza licenza), kiss-of-shame (183 MB).
- **Provato e lasciato fuori:** voce principale e cori separati. Il modello KARA_2 divide bene un coro da una voce (16 dB) e fallisce con le voci raddoppiate; senza modello si guadagnano 3–8 dB.

## 42. Senza finestra: un plug-in che rifiuta e i tre plug-in nativi nostri — 27 dicembre 2026

- **Un plug-in che non dà le sue impostazioni non le fa più perdere agli altri.** Con `--serve` il salvataggio lasciava tutti senza e diceva che era andato bene. Ora `write_in` usa `store_for_save`, come la finestra: chi rifiuta tiene le impostazioni già nel file, o riparte dal suono di partenza se non ce ne sono. Il messaggio lo nomina, e la risposta a `save` lo porta in `message`: prima non arrivava a nessuno.
- **Trappola:** la finestra scrive nel file l'id dei plug-in CLAP, la sessione no. Il confronto di `os-session` li credeva plug-in diversi e avrebbe buttato le impostazioni di una canzone salvata dalla finestra. Ora basta l'id o il nome (`is_same_plugin`), come all'apertura.
- **ML MIDI Out, ML Arcade e ML Patch ripartono** (`sync_native` in `os-session`). Hanno il formato nativo di FL ma fanno parte del programma: si caricano anche con i plug-in nativi di FL spenti. Nessun elenco di nomi, quindi vale anche per uno nuovo.
- **ML Arcade era muto dopo ogni riapertura, anche nella finestra.** L'host attiva il plug-in e poi gli dà lo stato (#458); ML Arcade avviava il synth salvato solo all'attivazione. Ora lo avvia anche quando lo stato arriva dopo (`plugins/ml-arcade/src/instrument.rs`). Provato con un synth finto: i 39 veri li installa l'utente, il nostro rilascio non li porta.
- **Prove:** `a_plugin_that_refuses_its_settings_costs_no_other_its_own`, `own_native_plugins_play_again_without_a_window`.

---

## 43. Prova a caso, pacchetti dei plug-in, modalità performance — 27 dicembre 2026
- **Prova a caso** (`crates/os-app/src/monkey.rs`, si lancia a mano): con `AQUILA_MONKEY_STAGE=1` resta nel karaoke. Dopo ogni salvataggio rilegge anche la parte del file propria di AQUILA (`lemon_state::apply_session`). Con 300 passi un giro dura circa mezzo minuto.
- **Modalità performance persa al salvataggio:** l'evento 31 si legge solo dietro l'evento 100, che una canzone senza arrangiamento scelto non aveva. Ora il file lo riceve (`performance_mode_needs_no_chosen_arrangement`).
- **Controllo delle chiavi:** l'aggancio globale dell'owner prima dei commit cerca chiavi segrete. Non va saltato, anche se stampa "Broken pipe".
- **Pubblicazione** (`aquila-release.yml`): la run conserva anche i plug-in di altri, uno per file, e Publish li avrebbe messi tutti nel rilascio. Ora prende solo `AQUILA-*`. I plug-in si scaricano prima della compilazione e con un secondo tentativo: il 27/12 GitHub non ha risposto dopo 47 minuti di lavoro.
- **Se cade un solo pacchetto** non esce niente (prima usciva senza quel sistema; ora solo con `-f partial=true`). Si rilancia con `gh run rerun <numero> --failed`: i pacchetti riusciti restano e poi escono tutti insieme.
- **Chiusura con plug-in ancora in vita:** il codice di uscita di alcune librerie (Dusk Audio: Sunset Circuits, Tape Echo 2) non sopporta un'istanza viva, e la regola del minuto (`SETTLES`) ne lascia. `plugins::retire_at_exit` lo segnala e `guard::exit` termina senza quel codice; sul Mac, dove a chiudere è AppKit, ci pensa `guard::watch_exit`. **Prova da rifare dopo ogni modifica qui:** aprire una canzone con quei due plug-in e chiudere entro un minuto, col menu e con SIGTERM; l'uscita deve essere 0.
- **Provare il pacchetto prima che esca:** si scarica dalla run (`macos-arm64`) appena il suo lavoro finisce. Con `OPENSTUDIO_USER_DIR` su un profilo a parte, `--render` di una canzone vera deve dare gli stessi campioni della versione prima, e `--serve` costruisce una canzone con tutti i 120 plug-in inclusi.
- **Prove che dipendevano dalla velocità della macchina:** il 27/12 il Mac di GitHub ne ha fatta cadere una sola (`the_device_finds_a_block_and_the_margin_queued`), perché su una macchina lenta la coda dell'audio tiene di proposito qualche campione in più. Ora la prova confronta la coda con quanto il codice ha chiesto; altre quattro hanno attese più lunghe. Una prova nuova non deve misurare il tempo vero, se non con limiti molto larghi.
- **Prove cadute per lentezza su GitHub:** il passo Test della CI passa da `tools/ci/test.py`. Fino a tre prove cadute si rifanno subito, ognuna da sola; se una cade di nuovo la CI è rossa. Quelle passate solo da sole compaiono come avviso nella run: vanno guardate, perché possono nascondere un difetto vero. Il 27/12 il Mac di GitHub ne ha fatta cadere una diversa in ciascuno di due giri da due ore e mezza.

## 44. Righe di ML Drums perse dopo il salvataggio — 27 dicembre 2026

- **Difetto:** nell'aspetto Studio il sequencer a passi mostra ML Drums su tre righe (Kick, Snare, Hat). Dopo il primo salvataggio ne restava una, subito, anche senza chiudere la canzone; e una alla riapertura, chiunque l'avesse salvata (finestra o `--serve`).
- **Causa:** `is_drum_kit` confrontava `Channel::plugin` con "ML Drums". Il salvataggio mette lo strumento nel wrapper, e `adopt_saved` dà il nome del wrapper anche al canale della canzone aperta.
- **Ora** il nome si chiede a `project_plugins::plugin_title`, che guarda dentro il wrapper. L'id CLAP non basta: `--serve` non lo scrive (§42).
- **Stesso difetto nel Mix Assistant** (`mix_assistant/setup.rs`): una traccia con un nome che non dice nulla ("Beat") era Drums per via dello strumento, e dopo il salvataggio diventava Unknown: livello di partenza −5 dB invece di −2, prima della correzione del genere.
- **Regola:** per riconoscere uno strumento usare `plugin_title(ch)`, mai `ch.plugin`. Fanno eccezione i nomi che il salvataggio non cambia: quelli di FL (`is_fpc`, `is_slicer`...), i contenitori e i nostri nativi (ML MIDI Out, ML Arcade).
- **Prove:** `saving_a_song_leaves_the_drum_kits_rows`, `a_song_opened_again_has_the_drum_kits_rows`, `mix_assistant_keeps_an_instruments_role_once_the_song_is_saved`.

## 45. `state` chiamava tutto "Fruity Wrapper" dopo il salvataggio — 27 dicembre 2026

- **Difetto:** dopo il primo salvataggio, e in ogni canzone riaperta, il metodo `state` del piano di controllo dava "Fruity Wrapper" per 70 degli 82 plug-in di serie. Uno script o un assistente non li riconosceva più, e quel nome non si può ridare ad `add_channel` e `add_effect`. Nella finestra (`--control`) succedeva già prima di salvare con gli effetti che AQUILA mette da sé nel wrapper: catene, sidechain rapido, Mix Assistant.
- **Causa:** la stessa del §44. `project_in` (`os-session/src/control/query.rs`) leggeva `Channel::plugin` e `SlotPlugin::name`, che dopo il salvataggio sono il nome del wrapper.
- **Ora** chiede `plugin_title` e `slot_title` di `os-session`. Leggono solo il nome: prima copiavano tutto lo stato del plug-in, circa 0,1 s per un kit con 64 MB di campioni. Un nome di una volta ("Lemon Tape") esce con quello di adesso.
- **MIDI Out:** `state` diceva "Lemon MIDI Out", anche prima di salvare, e `add_channel` con quel nome crea un canale che non è un MIDI Out. Ora dice "MIDI Out".
- **Resta da fare:** l'assistente dentro la finestra ha lo stesso difetto (`ai_commands.rs`: `lemon_state`, e `lemon_effect` che in una canzone salvata aggiunge un secondo effetto invece di aprire quello che c'è). Una canzone salvata con `--serve` perde nella finestra il sidechain automatico di ML Gate, ML Bus Comp e ML Spacer, perché `plugin_ref` di `os-session` non scrive l'id CLAP.
- **Prove:** `state_names_every_plugin_as_commands_take_it_in_a_saved_song` (tutti i plug-in che `plugins` elenca), `state_names_a_channels_plugin_as_commands_take_it` (ora anche MIDI Out), `a_wrapped_plugin_goes_by_its_own_name`.

## 46. Assistente, sidechain automatico e nomi dei canali dopo il salvataggio — 27 dicembre 2026

- **Stessa causa dei §44 e §45**, in altri cinque punti. Il 27/12 `os-app` e `os-session` sono stati cercati per intero: fuori dalle prove non ne restano.
- **Assistente nella finestra** (`ai_commands.rs`): in una canzone salvata `lemon_state` chiamava ogni effetto "Fruity Wrapper" e `lemon_effect` con `open` ne aggiungeva un secondo. Ora usano `slot_title`. Prova: `a_saved_songs_effects_keep_their_names`.
- **Sidechain automatico** di ML Gate, ML Bus Comp e ML Spacer: una canzone salvata senza finestra lo perdeva quando la finestra la apriva. `plugin_ref` di `os-session` non scriveva l'id CLAP, e `finds_its_key` riconosce i tre solo da quello. Ora l'id si scrive come fa la finestra, e nelle canzoni già salvate senza id basta il nome dentro il wrapper. Prova: `a_song_saved_without_a_window_keeps_its_automatic_keys`.
- **ML Amp** (`analog_console.rs`): in una canzone salvata "NAM / JSON capture…" ne aggiungeva un secondo invece di aprire quello della traccia. Prova: `capture_finds_the_amp_on_the_track_once_the_song_is_saved`.
- **ML Video Player** (`attach_effects`): in una canzone salvata senza finestra, e senza id, l'audio del video andava sul Master invece che sulla traccia del lettore. Anche qui ora basta il nome. Prova: quella dell'audio del video in `scoring/video.rs`.
- **Sidechain automatico, da capo a fondo:** `automatic_sidechains_survive_a_save_without_a_window` salva senza finestra, apre nella finestra, salva lì e riapre.
- **Canali senza un nome loro** (canzoni importate): `owner_name` e il menu "Send VST3 output notes to" danno il nome dello strumento. `os-app` usa `plugin_title` di `os-session`, senza più una copia. Prova: `a_channel_without_a_name_goes_by_its_instruments`.

## 47. ML Sampler un semitono sotto — 27 dicembre 2026

- **Difetto:** un cut group, "cut by" o lo swing dati dal piano di controllo abbassavano il campionatore di 100 cent. Nella finestra lo facevano un annulla su un canale e lo slider Fine tuning, che arrivava sempre 100 cent più in basso. C'era dal 10 ottobre.
- **Causa:** `sampler_param` mandava i cent (−100…100), ma il plug-in conta i valori a passi dal più basso: Fine tuning è 0…200. Zero cent finivano in fondo.
- **Regola:** `set_param_named` vuole il valore nella scala di `ParamInfo`, che per i nostri parametri interi parte sempre da 0, anche quando il minimo del plug-in è negativo.
- **Prova:** `a_samplers_fine_tuning_is_the_channels`, dal piano di controllo e nella finestra.

## 48. Clip, tracce e canali al mixer in un colpo (Ctrl+L) — 27 dicembre 2026

- **Da dove viene:** un utente con multitraccia da circa 50 file. Nell'arrangiamento Ctrl+L non c'era; col mixer davanti prendeva il canale scelto nel rack, che in una canzone nuova è ML Sampler. Più file lasciati insieme su ML Sampler finivano tutti lì dentro, uno sopra l'altro, e restava solo l'ultimo.
- **Una regola sola** (`send_to_mixer.rs`) per i tasti e i menu di arrangiamento, rack e mixer; `mixer::route_free` non c'è più. `Of` dice che cosa si manda. `Of::Latest`, per i tasti del mixer, prende la scelta fatta per ultima fra arrangiamento e rack.
- **Ctrl+L:** ognuno su una traccia del mixer sua, con nome e colore, da quella scelta nel mixer in poi (dalla prima, se è scelto il Master). Prende solo tracce mai toccate (`sample_route::unused`); chi è già solo sulla sua ci resta. **Maiusc+Ctrl+L:** tutti in fila, anche su tracce con effetti già pronti, mai dove c'è un altro suono. Le tracce che mancano si aggiungono, fino a 4093. Un solo annulla.
- **Nel mixer** Ctrl+L manda invece tutta la scelta sulla traccia scelta, come in FL.
- **Diverso dalla richiesta:** anche una cosa sola va sulla traccia scelta nel mixer solo se è libera, se no sulla prima libera dopo. La traccia appena usata resta quella scelta: mandandole una alla volta sarebbero finite tutte insieme.
- **Arrangiamento:** una traccia intera dà il suo nome e il suo colore e, nell'aspetto Studio, resta legata alla traccia del mixer. Le riprese di una traccia vanno insieme (`comp` segue); una cartella vale le tracce che contiene. Restano dove sono le clip con effetti propri o ARA e le tracce bloccate o congelate.
- **File lasciati insieme:** sull'arrangiamento un solo annulla; restano scelti e l'arrangiamento viene davanti, così il Ctrl+L dopo li prende. Sul rack un canale per file, e il primo riempie il campionatore sotto il puntatore se è vuoto. Non si apre nessuna finestra.
- **"Route selected channels to consecutive mixer tracks..."** aggiunge le tracce che mancano, non rifiuta più.
- **Prove:** in `send_to_mixer.rs`, con 60 tracce, annulla e ripeti, Legato nel piano roll, aspetto Studio, riprese, cartelle e file lasciati.

## 49. Perché la 27.1 è ripartita — 27 dicembre 2026

- **Intestazione:** `tools/ci/test.py`, nuovo di oggi, non cominciava con le tre righe del repository. Lo controlla `every_source_file_has_the_header` (pacchetto `watermark`). Le righe sono sempre quelle di Lemon Studio, con "AQUILA contributors" come titolare.
- **Linux, chiusura:** un plug-in CLAP o VST3 lasciato andare mentre finisce il suo thread toglieva i suoi timer da una lista già distrutta (`os_host::runloop::remove`), e il programma si fermava con un errore. Ora `remove` lo sopporta. Prova: `a_timer_can_be_removed_as_its_thread_ends`, che senza la correzione si ferma allo stesso modo anche sul Mac.
- **Regola:** prima di un giro su GitHub si provano qui anche gli altri pacchetti, con `catene-vocali/tutto-progetto.sh`. Fin qui si provavano solo `os-app` e `os-session`.

## 50. Segnalazioni e collegamenti — 27 dicembre 2026

- **Aiuto ▸ Report a bug, AQUILA website e Source code** (anche in Impostazioni ▸ About) aprivano le pagine di Lemon Studio: le segnalazioni fatte da quel menu andavano a loro. Ora aprono quelle di AQUILA (`help_links.rs`, prova `reports_and_the_source_are_aquilas`). Tutorial, tasti e risoluzione dei problemi restano sulla wiki di Lemon Studio, come dice la guida.
- **Modulo delle segnalazioni** (`.github/ISSUE_TEMPLATE/bug_report.yml`): che cosa si stava facendo, la versione, il sistema e la sua versione, tutto obbligatorio. Quello di prima era di ML Studio e voleva il ramo da cui si era compilato.
- **Le segnalazioni libere restano accese** (`config.yml`): il pulsante con l'insetto nella barra ne apre una già compilata con versione, sistema e audio (`feedback.rs`).

## 51. Suoni muti dai comandi esterni, e Spazio su Windows — 27 dicembre 2026

- **Difetto:** in una canzone nuova dell'aspetto Studio il mixer ha solo il Master e l'ultima traccia nascosta, che non porta da nessuna parte. `max_insert_of` di `os-session` contava lo stesso una traccia, e un canale aggiunto dal piano di controllo finiva su quella nascosta: il brano scorreva muto. Ora va sul Master, come già nella finestra. Prova: `a_song_without_inserts_sends_new_channels_to_the_master`.
- **Segnalazione:** su Windows 11 Spazio avvia il suono e poi non lo ferma più. Con la 26.2 su un Windows di GitHub, con scheda audio virtuale e tasti veri, **non si riproduce**: ascolto dal Browser, pattern, brano, tasto tenuto, strumento agganciato, col fuoco dentro, staccato. La finestra risponde sempre in 2 ms.
- **Un difetto uguale c'era fino alla 2026.12.12.1:** un plug-in che rimanda Spazio alla finestra principale faceva ripartire il brano appena fermato. È corretto dalla 2026.12.25.1 (`editor_key_event` in `plugin_window/win32.rs`).
- **Provare su Windows senza averne uno:** `catene-vocali/per-la-prossima/prova-windows/` (workflow e script) apre il pacchetto pubblicato, preme i tasti, ascolta la scheda audio e fotografa lo schermo. Si manda su un ramo a parte, che poi si cancella.

## 52. Canzone vuota, karaoke visibile e audio che resta audio — 27 dicembre 2026

La 27.1 è stata annullata alle 19:29, su richiesta, per farci stare queste correzioni.

- **Canzone nuova:** vuota finché non si sceglie un modello (`templates.rs`). ML Studio tiene le impostazioni nella stessa cartella e ci scrive "ML Studio/ML Mix Template": AQUILA lo prendeva per una scelta e si apriva con quello. Vale una scelta solo con `default_template_chosen`; i modelli di fabbrica scritti da un programma (`by_itself`) non contano. Le impostazioni di ML Studio non si toccano.
- **Schermata iniziale** (`new_tracks.rs`): sotto le schede c'è "None of these" (`State::start_free`, fino alla prossima canzone). Le schede spariscono mentre si trascina qualcosa.
- **Suono rifiutato:** finché una canzone o un modello caricava i plug-in, ogni suono lasciato sull'arrangiamento era "Could not read the file as audio" (`wave_wait`). Ora chi porta un suono usa `PlaylistState::wave_now`, che lo legge subito.
- **Mixer agganciato all'arrangiamento:** in una canzone vuota, o sotto l'ultima traccia, un suono era rifiutato. Ora porta con sé la traccia e quella del mixer (`attached_mixer::row_below`), in un solo annulla. `playlist_drop_position` dà `TRACKS` per "sotto l'ultima": per MIDI e altro vale come nessun posto.
- **Karaoke:** sul palco non si disegnavano le finestre di dialogo (`views::paint` tornava prima). La domanda sul modello, l'avanzamento e gli errori c'erano, invisibili, e prendevano i clic: schermo vuoto per tutta la separazione. Ora si vedono, e la scimmia controlla dopo ogni passo che una finestra aperta si veda.
- **Attesa:** Spazio e Invio premevano Annulla nella finestra che aspetta un lavoro. Ora la fermano solo Esc o il clic, in tutto il programma.
- **Bluetooth:** il numero misurato non contiene la radio (32 ms con gli AirPods). Con cuffie o microfono senza fili non c'è numero ma l'avviso, "Hear yourself" parte da Off e si prende il microfono del computer, se nessuno ne ha scelto un altro sul palco (`karaoke_microphone`). `audio_cfg::wireless` lo chiede al sistema: su macOS l'ho aggiunto alla copia di `cpal` in `vendor` (tipo di trasporto), su Windows c'era già.
- **Pulsanti del Mac:** la × del palco stava sotto i pulsanti rosso, giallo e verde.
- **Audio e ML Sampler:** un file lasciato sulla testata di una traccia diventava un ML Sampler con un pattern. Ora resta audio, su una traccia con la sua traccia del mixer; più file vanno uno sotto l'altro. "Drop audio on track headers" ha ancora le tre scelte.
- **Ctrl+L dal mixer:** col rack aperto, o con le clip non più scelte, partiva l'ML Sampler vuoto della canzone nuova. Ora non va mai al posto dell'audio, se nessuno l'ha scelto dopo (`RackUi::picked`). Senza una scelta vale la traccia cliccata per ultima, se ha dell'audio.
- **Più file insieme** sull'arrangiamento hanno una traccia del mixer ciascuno anche fuori dall'aspetto Studio (preferenza "Auto-route new instruments and samples"). Un file solo resta sul Master, come prima.
- **Resta come prima:** il doppio clic su una clip audio apre le sue impostazioni, che sono la finestra di ML Sampler (Manage shortcuts), e i file lasciati sul rack diventano canali.
- **Velocità del karaoke:** una canzone di 60 s è pronta in 21 s su un MacBook Air M4 libero. Con una compilazione in corso ci mette fino a sei volte tanto.
- **Prove:** `a_sound_dropped_on_an_empty_song_is_its_first_track`, `none_of_these_leaves_the_arrangement_free_until_another_song`, `a_new_song_is_empty_until_a_template_is_picked`, `what_the_program_asks_is_seen_on_the_stage`, `a_wireless_headset_neither_listens_nor_plays_ones_voice_unless_asked`, `an_empty_sampler_never_goes_in_place_of_the_audio`, `audio_on_a_header_stays_audio_with_a_mixer_track_each`. Con il modello vero: `a_real_song_gets_on_the_stage` (variabile `AQUILA_KARAOKE_SONG`).

## 53. Misuratori fermi dopo un salto (per la 28.1) — 27 dicembre 2026

- **Da dove viene:** un utente su YouTube, "why the Volume Meter is not reading, it only reads when you record vocal". Vero.
- **Difetto:** saltando in un altro punto mentre suona, circa una volta su tre i misuratori restavano a zero per tanto quanto si era già ascoltato (al massimo una ventina di secondi). Lo stesso cambiando scheda audio o buffer durante l'ascolto. In registrazione il microfono scrive i livelli per un'altra strada, quindi leggeva.
- **Causa:** `TrackPeaks` tiene i livelli già calcolati finché il dispositivo non arriva a quel fotogramma. Un flusso nuovo riconta da zero, ma quelli avanzati dal vecchio, coi numeri alti, restavano davanti in coda.
- **Ora** (`TrackPeaks::begin`, e lo stesso in `os-session`): i fotogrammi di un flusso solo crescono; se tornano indietro ne è cominciato un altro, e gli avanzi vanno via. `AutomationFeedback::record` aveva lo stesso difetto quando il flusso si riapriva con le stesse impostazioni di riproduzione: i comandi automatizzati restavano fermi a vista.
- **Nel trailer** le barre si muovono e il numero sopra il fader segna −∞: quelle immagini riempivano `db` e non `maximum`. Corretto in `readme_shots::meters`; chi rifà le immagini di un video deve riempire anche `maximum`.
- **Prova:** `meters_read_on_after_a_jump_while_playing` (prima 0–2 letture su 60 dopo un salto, ora tutte). Usa il turno `TEST_RECORDING`: i suoi flussi prendevano l'ingresso delle prove di ascolto dal vivo.

## 54. Pennello su una canzone vuota, e la tonalità nel display (per la 28.1) — 27 dicembre 2026

- **Pennello e matita:** in una canzone nuova non facevano niente. `press_grid` usciva per ogni punto sotto l'ultima traccia, e senza tracce lo è tutta la griglia. Si vede dalla 27.1, che parte vuota. Ora quello che si disegna lì porta con sé la traccia dopo (col mixer agganciato anche quella del mixer, in due annulla). Il puntatore e il tasto destro fanno come prima.
- **Sulla 27.1** la strada è trascinare il pattern da Browser > i tre puntini > Current project > Patterns, oppure le schede Instrument e Drums.
- **Tonalità:** stava solo in Options > Project > Project key and scale. Nell'aspetto Studio ora è nel display, sotto 4/4 (`Action::SongKey`, `harmony::song_key_text` e `song_key_menu`); "Key" in grigio se la canzone non ne ha una. Scrive `Project::harmony` con un solo annulla (`Snap::Harmony`) e non accende l'ombra della scala nel piano roll, come fanno invece `HCmd::Root` e `HCmd::Scale`.
- **Prove:** `what_is_drawn_under_the_last_track_brings_a_track`, `the_songs_key_is_in_the_display`.

## 55. Play segue il lavoro, pattern dalla casella, audio sul mixer, impostazioni della clip (per la 28.1) — 28 dicembre 2026

- **Play** (`App::follow_work`, `playlist::Plays`, solo stile Studio): a trasporto fermo passa al brano quando si mette una clip a mano (`PlaylistState::placed`, acceso in `push_placement` e `paint_to`), e torna al pattern finché quello che si scrive ha note e non è nel brano (`loose_pattern`). Chi sceglie nel display (`PatSong`) comanda fino al progetto dopo; ciò che suona non si interrompe. Un clic sul righello vale per il brano.
- **Pattern trascinato** dalla casella del display (`PatternPrev`) e da quella sopra le tracce (`PlClips`): stesso `Drag::ClipPicker` dell'elenco, con `armed` che ricorda la casella. Lasciato dov'era, apre il menu di prima.
- **Audio sul mixer** (`drops::on_mixer`, `App::import_sounds`, `mixer_drop_strip`): una traccia e un insert per file, dalla striscia sotto il puntatore in poi (`MixerUi::free_from`); dal browser, dal Finder e nella finestra staccata. Un passo indietro solo.
- **Clip audio** (`clip_props::Setting`, `views/inspector.rs`): doppio clic = guadagno, intonazione, pan, dissolvenze, muto e inverti nell'ispettore. Alt+doppio clic apre il canale (ML Sampler). I valori di fabbrica di "Manage shortcuts" si sono scambiati; senza ispettore il doppio clic apre il canale come prima.
- Annulla tiene selezionate le clip che non si sono mosse (`playlist::restore`), e ciò che si disegna sotto l'ultima traccia agganciata è un passo solo (`press_track`).

## 56. Karaoke: le parole a orecchio (per la 28.1) — 28 dicembre 2026

- **Modello:** Whisper large-v3-turbo (MIT) in ONNX a 4 bit, `onnx-community/whisper-large-v3-turbo_timestamped` alla revisione `b3f77bf9a8c4`: 760 MB in tre file, scaricati una volta in `<cartella utente>/Words`, con SHA-256 e ripresa se la linea cade (`model_file.rs`, ora comune con gli stem).
- **Perché questo.** Provati su cinque nostre canzoni con il testo scritto da noi: Whisper turbo sbaglia circa il 12% delle parole, Parakeet v3 di NVIDIA e Qwen3-ASR 0.6B il 22%, Whisper small oltre il 50%. Tutti sentono meglio **dal brano intero** che dalla voce separata; la voce separata serve per la lingua, per sapere dove si canta e per non inventare parole sulla musica.
- **`crates/os-words`** (non conosce l'app): `mel.rs`, `whisper.rs`. Tratti di 30 s tagliati dove il cantante respira (`Song::next`), lingua decisa sui primi tratti di brano e voce, tre modi di scrivere seguiti insieme (`WAYS`), tempo di ogni parola dall'attenzione (`times`), via ciò che cade dove nessuno canta (`settle`) e le frasi inventate note (`made_up`). `cargo run -p os-words --example hear` lo prova su un file a 16 kHz.
- **`heard_words.rs`**: il lavoro in sottofondo e le righe (`lines`: a capo a ogni frase, respiro o oltre 38 lettere). Non gira mai insieme alla separazione (`Job::news(go)`), e lascia due processori all'audio.
- **Palco:** parte da solo quando si sa dove canta il cantante, se il modello c'è già; altrimenti un pulsante dice quanti MB. Le righe arrivano man mano e si può già cantare. Un clic su una riga ferma la corregge (`EditTarget::StageWords`). Parole incollate o aperte vincono sull'orecchio. In "Words" si sceglie la lingua.
- **Tempi su un M4:** prime righe dopo 10–15 s, un minuto di canzone in 20–30 s (mentre l'altro lavoro compilava), 1,7 GB di memoria finché ascolta.
- **Resta da fare:** su computer senza molta memoria (8 GB) non è stato provato; il canto di gruppo e i vocalizzi danno qualche "ah" in più.

## 57. Un progetto nuovo resta muto e il processore sale al 100% (per la 28.1) — 28 dicembre 2026

- **Segnalazione:** in un progetto nuovo all'inizio non suonano né i VST né i sintetizzatori interni, il processore va al 100%, dopo un po' tutto funziona. **Su Mac non si riproduce così:** da ogni strada (scheda, menu, mixer agganciato, stile classico) gli strumenti interni suonano in 5–17 ms, anche sui soli core lenti e con schede da 32 a 4096 campioni. Su Windows non è stato provato.
- **Il blocco vero (misurato, 28 dicembre):** appena un plug-in entrava nella canzone, `App::update_params` leggeva **tutti** i suoi valori in un colpo, e per i CLAP con il plug-in bloccato (`param_values`). Alcuni plug-in per ogni valore scorrono l'elenco intero: Six Sines 550 ms, con la finestra ferma e il motore ad aspettare. Lo stesso a ogni cambio di preset. Ora i CLAP esterni danno i valori con il plug-in libero (`os_clap::Plugin::values_job`: `get_value` è del thread principale e può girare accanto a `process`; quelli collegati nel programma rispondono subito e restano come prima), e l'app li legge a pezzi da 8 (`PIECE`), 8 ms per tick al massimo (`FILL_BUDGET`, `List::filling`). Una rilettura intera non riparte prima di otto volte il tempo che ha preso.
- **`plugins::warm_up`** (quattro blocchi muti prima di consegnare il plug-in) resta per le prime richieste lente, ma **non** era la causa di Six Sines, come questa sezione diceva prima.
- **Debito ripagato tutto insieme.** Uno strumento occupato altrove deve fino a un secondo di suono, e lo si calcolava in un tick solo: vuoto di 27–50 ms per tutti qui, molto di più con un sintetizzatore pesante. Ora prende al massimo metà del tempo del tick (`Engine`, `OWED_TICKS`): il resto nei tick dopo se manca poco, altrimenti riparte da dove è la canzone. Chi è leggero (ML Sampler) tiene il posto.
- **Il misuratore contava l'attesa** di un plug-in occupato dalla sua finestra: 111–114% senza lavoro. `Engine::take_waited` la toglie dal carico; la riserva d'ascolto (`RenderReserve`) la conta ancora, perché serve a coprirla.
- **Scansione dei plug-in:** fino a quattro processi a priorità normale. Ora metà dei core al massimo, a priorità bassa (`plugin_scan::workers`, `give_way`).
- **Prove:** `what_a_heavy_instrument_owes_does_not_hold_the_others_up`, `waiting_for_a_busy_instrument_is_not_work`, `waiting_for_a_busy_plugin_is_no_load`, `a_plugin_out_of_a_file_processes_before_it_is_played`, `a_scan_leaves_room_to_play`, `a_new_song_sounds_as_soon_as_it_has_an_instrument` (guarda anche che il motore non si ricostruisca a ogni giro con una finestra aperta).

## 58. Karaoke: "Just sing", senza la base (per la 28.1) — 28 dicembre 2026

- Richiesta dell'owner: cantare con la base che arriva da un altro dispositivo. `Act::Alone` accanto a "Choose a song": apre solo il microfono (`Stage::alone`). In mezzo c'è la nota cantata.
- **Tonalità:** quella del progetto, dal solito menu (`Act::Keys`, `harmony::song_key_menu`); senza, ogni nota. `tick` manda alla voce il suono nuovo se la tonalità cambia sotto (`Stage::sounds`).
- **Ascolto di sé:** acceso anche sugli altoparlanti, in modo "Speakers" (protezione dal Larsen), perché non c'è altro da sentire. Spento via Bluetooth, dove arriva tardi.
- **Registrare:** il pulsante rosso fa la solita traccia "Karaoke voice", senza fine automatica.
- Prove: `somebody_sings_without_a_song`, `alone_one_hears_oneself`.

## 59. L'aspetto di AQUILA è suo (per la 28.1) — 28 dicembre 2026

- **Segnalazione** (YouTube): "l'ho scaricato e si è aperto ML Studio". I pacchetti erano giusti. ML Studio e Lemon Studio possono tenere le impostazioni nella stessa cartella, e AQUILA ne prendeva l'aspetto (`appearance_*`, `current.flstheme`, `design.txt`); il modello di canzone era già corretto (§52).
- Ora la scelta sta in `aquila_look`, `aquila.flstheme` e `aquila-design.txt`. Al primo avvio `app::own_look` guarda in `startup-report.txt` chi ha usato la cartella per ultimo: se era AQUILA tiene quello che si vedeva, altrimenti parte con il suo. I file dell'altro programma non si toccano.
- Prova: `aquila_has_a_look_of_its_own`.

## 60. AQUILA è un programma a sé: identificativi e cartella (per la 28.1) — 28 dicembre 2026

- **Decisione dell'owner:** cambiarli ora, in fase iniziale, perché chi ha anche ML Studio o Lemon Studio non trovi sorprese.
- **App:** Mac `com.aquila.studio` (prima `io.github.itsalphaneon.lemonstudio`, lo stesso di Lemon Studio e ML Studio: per macOS erano la stessa app). Linux: lo stesso nome per finestre, `WM_CLASS`, voce di menu (`com.aquila.studio.desktop`) e icona; prima AQUILA sovrascriveva l'icona di `lemonstudio`. MIDI: il client si chiama `AQUILA`.
- **Plug-in propri:** tutti `com.aquila.studio.*` (`plugins::OWN`); prima `org.lemonstudio.`, `org.openstudio.`, `org.aquila.`, `com.mlstudio.`, `de.michaellane.`. `canonical_uid` traduce quelli vecchi (`OWN_BEFORE`, `name_now` per i pochi che hanno cambiato nome): canzoni, preset, preferiti e contenitori si aprono come prima, anche quelli fatti con ML Studio e Lemon Studio. **Al contrario no:** una canzone salvata dalla 28.1 non trova i plug-in interni in quei programmi. Le classi VST3 restano: AQUILA non distribuisce i propri plug-in come VST3.
- **Cartella delle impostazioni** (`os_paths::own_profile`): sempre `AQUILA`. Prima il primo avvio *rinominava* `Lemon Studio` in `AQUILA` lasciando un collegamento, o usava quella di ML Studio attraverso il collegamento che lascia lui. Ora: chi non ha mai usato AQUILA parte da una cartella vuota, e quella dell'altro programma non si tocca; chi la usava lì (`startup-report.txt`) ne riceve una copia intera, accanto a quella vera (anche su un altro disco, con il collegamento). Se la copia non riesce si continua dove si era. Chi ha già la cartella `AQUILA` non nota nulla.

**Nomi salvati nei file.** Ritrovare il plug-in non basta: anche chi decide se le regolazioni salvate sono sue deve conoscere il nome di prima, altrimenti la canzone
si apre con i valori di fabbrica ("identity unverified; default preset"). Vale per canzoni, ML Patch, mappature delle strisce, catene, cartelle del menu: si confronta con
`plugins::same_uid`, mai con `==`; `plugins::uids_before` dà i nomi di prima. Le prove passano ogni plug-in sotto ogni nome precedente.

## 61. Semplice per chi comincia (per la 28.1) — 28 dicembre 2026

- **Modalità semplice** (`simple.rs`): accesa al primo avvio di tutti (`begin`, chiamata da `own_look` quando non c'è `settings.txt`), spenta per chi usa già AQUILA. Vista > Simple mode, e Impostazioni > General. `keeps` dice cosa resta nei menu, `HIDDEN` cosa nascondono barre e tasto destro (nomi di `workspace_visibility::GROUPS`; una prova controlla che esistano tutti). Nasconde soltanto: scorciatoie e ricerca delle funzioni arrivano a tutto, e una scelta fatta a mano vince.
- **Primi passi:** `simple::first_step`, una riga nel piano roll e nel rack vuoti, solo in modalità semplice.
- **Plug-in trovati da soli:** `App::start_plugins` cerca quelli nuovi a ogni avvio (`prefs::SCAN_AT_START`), tutti la prima volta; tace se non c'è niente di nuovo.

## 62. Mixer e doppioni (per la 28.1) — 28 dicembre 2026

- **Manopole minuscole** nel Full Mixer: il blocco LOW CUT…TAME si disegnava anche con righe di 19 punti (manopole da 5). Ora solo se ogni riga ne ha almeno 38 (`KNOB_ROW`); altrimenti la striscia mostra più effetti.
- **La rotella non gira più niente per sbaglio** (`prefs::WHEEL_TURNS`, spenta; `App::scrolled_over`): su manopole, fader, valori del rack e delle impostazioni fa scorrere; con Ctrl/Cmd li gira. Sugli slot degli effetti non li sposta più (con Alt sì). Nelle prove la preferenza è accesa, come prima.
- **Doppioni tolti:** il selettore del pattern (sta nel display; sopra le tracce solo quando il pennello ha un'altra sorgente, `control_bar::names_the_pattern`); «+» e riga "New track", «+» e riga "Instrument" sono un pulsante solo con le parole (`pane::add`).

## 63. Master Assistant e Score Editor nei pacchetti (per la 28.1) — 28 dicembre 2026

- **Segnalazione** (sessione del trailer): nelle versioni pubblicate il pulsante di Master Assistant rispondeva "could not load" e lo Score Editor non c'era. `aquila-release.yml` non dava a Cargo i loro motori, e `build.rs` metteva due archivi vuoti senza dire niente. L'owner ha scelto di includerli.
- **`packaging/engines.sh <sistema> <processore> <cartella>`** li costruisce tutti e due: Master Assistant (C++, JUCE 8.0.9, scaricato da CMake) e Verovio 6.3.0 alla revisione fissata in `packaging/score/bundle.py`. Lo stesso comando vale qui e su GitHub, dove restano in cache finché i loro sorgenti non cambiano.
- **`LEMON_RELEASE=1`** nei pacchetti: se manca un motore la costruzione si ferma.
- `VST3_AUTO_MANIFEST FALSE`: il manifesto si fa avviando il plug-in, e la macchina Intel di GitHub non può avviare quello per Apple silicon.
- **Licenze:** JUCE 8 è AGPL-3.0. Sta nel motore di Master Assistant, un plug-in a parte; avviso e collegamento ai sorgenti sono in `THIRD-PARTY-NOTICES.txt` e `CREDITS.md`, che vanno in ogni pacchetto.

## 64. Per la 29.1: le finestre dei plug-in restano raggiungibili (ramo `lavoro/29-1`)

Segnalazione ajdohaxhia/AQUILA#2 (Linux, 27.1): trascinata in alto, la finestra di un plug-in agganciata all'area di lavoro finiva sotto la barra, titolo compreso, e non si
poteva più prendere. Il limite c'era solo su Windows (`win_clamp::keep_plugin_px`). Ora vale anche su Linux e Mac: `State::kept` in `plugin_window/mod.rs`, usato nel trascinamento
e in `clip_to`, che riporta dentro anche una finestra riaperta fuori. View > Into workspace muove le finestre dei plug-in sui tre sistemi. Quelle staccate vanno dove si vuole.

## 65. Karaoke: la voce su un'uscita sua (ramo `lavoro/30-1`)

`crates/os-app/src/voice_out.rs`: un secondo flusso cpal su un dispositivo e una coppia qualsiasi, che chiama `LiveVoice::add_aside`. Con `LiveVoice::aside(true)` l'uscita della canzone non riceve
più la voce (`add`): sta in una o nell'altra, mai in tutte e due. `stage::let_out` è l'unico punto che accende la voce: legge la scelta (`karaoke_voice_output`), apre l'uscita e dà alla catena la
frequenza di quella. Se il dispositivo sparisce (`Playing::failed`) la voce torna con la canzone. Sulla coppia dello stesso dispositivo della canzone la frequenza resta quella della canzone.
Su un'uscita sua `Room` non lavora (`LiveVoice::sing`): non sa che cosa suona la canzone e scambiava la musica in sala per ritorno della voce, che calava di 20 dB e più; lì il volume lo decide il mixer.
`every_output_here_opens` (`#[ignore]`) apre in silenzio le uscite vere. "Hardware out" del Mixer resta solo per ASIO (`DeviceInfo::pairs`).

## 66. Mandate prima del fader (ramo `lavoro/30-1`)

`MixerTrack::pre_sends`: le destinazioni che ricevono la traccia prima di volume e pan (dopo effetti ed EQ). Una traccia spenta tace anche lì. Motore: `finish_mix_audio` mette da parte il suono prima
del fader (`MixTrack::before`) solo se serve, `send_mix_audio` passa dall'uno all'altro sfumando (`Route::tap`), quindi si può cambiare mentre suona. Nel file: blocco `LMPF`, che le versioni di prima ignorano.
Dove si spostano o si tolgono le `routes` vanno trattate anche le `pre_sends`. Scelta: tasto destro sulla manopola della mandata; arancione = pre.

## 67. Installer per Windows e aggiornamenti a richiesta (ramo `lavoro/30-1`)

**Installer:** `packaging/windows/aquila.iss` (Inno Setup 6) mette la stessa cartella dello .zip in `%LOCALAPPDATA%\Programs\AQUILA`, senza amministratore; `AppId` non va mai cambiato, è così che la versione
nuova trova la vecchia. `packaging/windows/installer.sh` lo costruisce e lo prova sul computer di GitHub (installa, aggiorna, toglie) nel passo Package di `aquila-release.yml`: se la prova cade, cade il
pacchetto. Nel Mac non si può provare. L'uscita ha un file in più, `AQUILA-<versione>-windows-x86_64-setup.exe`. L'installer di Lemon Studio (`tools/package/windows`, WiX) non è usato.

**Aggiornamenti:** `github_update.rs` chiede `releases/latest` a GitHub, solo quando si preme Help > Check for updates o il pulsante Update; niente all'avvio, niente da solo, niente scaricato dal programma:
apre nel browser il file giusto per il sistema (su Windows l'installer). Apre solo indirizzi di `github.com/ajdohaxhia/AQUILA/releases/`. Le due caselle degli aggiornamenti automatici, che non facevano niente,
sono tolte. `github_answers` (`#[ignore]`) lo chiede davvero.

## 68. L'espansione unita: Memory, Remote, Release, Vocal Studio, Live (ramo `unione/espansione`)

Scritta da Freebuff, Codex e Antigravity su `feature/aquila-studio-expansion` (fino a `ac09ef10`), riletta parte per parte, unita il 28/12/2026 a `lavoro/30-1`. Pacchetti nuovi: `os-memory`, `os-remote`,
`os-release`, `os-vocal`, `os-live`; nell'interfaccia `memory.rs`, `remote_web.rs`, `release.rs`, `vocal_*.rs`, `live*.rs`; menu Tools. Documenti: `docs/features/`, `docs/development/studio-expansion.md`.
Regole che valgono: tutto spento finché non si accende (niente thread, rete o file), niente allocazioni o blocchi sul thread audio, mai sovrascrivere un file dell'utente, Remote chiuso senza conferma sul computer.
Mai provati dal vivo: microfoni e palco veri, telefono via Wi-Fi, invio a un distributore.

## 69. Karaoke a bassissima latenza, misura del ritardo e schermo sveglio (ramo `lavoro/bassa-latenza`)

Nato da `1fbef485` (30.1). Ordine eseguito: 1, 4, 2, 3, 7, 6 (il passo 5 resta in sospeso finché non si misura con la Volt 476 vera se c'è almeno 1 ms da guadagnare).

- **Buffer 16 e 32 (`af531aec`):** `BUFFERS` in `os-app/src/audio_cfg.rs` e `os-session/src/audio_cfg.rs` parte da 16; `buffer_choices(Output::buffers)` mostra 16 e 32 solo quando il dispositivo li accetta (`SettingsUi::buffers`). `"Low latency"` resta 128. `fit_buffer` e `capture::input_block` salgono al minimo del dispositivo invece di cadere sul default (spesso 512).
- **Misura del ritardo (`f9c9a119`):** `os-session/src/delay_probe.rs` (riutilizzabile da Live), sweep logaritmico di 50 ms da -30 dBFS fino a -12 dBFS, controllo rumore ambiente prima di suonare, correlazione FFT con gestione polarità invertita ed echi tardivi, mediana di tre letture concordi entro 1 ms. `LiveVoice` zittisce il ritorno della voce mentre misura. Voce **Measure the delay** nel menu del microfono; la misura sostituisce la stima finché non cambiano scheda, uscita, microfono o buffer.
- **Interruttore (`1126f204`):** voce con spunta **Super low latency** nel menu del microfono (chiave `karaoke_low_latency`). Porta il target da 128 a 32 campioni. Prova `delay_at_32_frames_with_autotune_is_under_4_8_ms` verde.
- **Salita automatica (`879e5312`):** `LiveVoice` conta i buchi di `Reader::take` e gli `Xrun` di `capture.rs`, `voice_out.rs` e `device.rs`; `stage::Stage::watch_holes` coglie anche una crescita silenziosa di `Reader::margin`. Con tre buchi in 10 s sale da 32 a 64 e poi a 128 con un messaggio di una riga, senza tornare giù nella serata.
- **Schermo sveglio (`44a85b57`):** `crates/os-app/src/keep_awake.rs` tiene svegli schermo e computer mentre Karaoke o Live sono aperti e rilascia appena si chiudono (`NSProcessInfo` su Mac con verifica `pmset -g assertions`, `SetThreadExecutionState` su Windows, portale `Inhibit` di `ashpd` su Linux).
- **Resta da provare con hardware reale (col sì dell'owner):** misura con la Volt 476 a 64 e 32 campioni (cavo e Soundcore), canzone intera a 32 senza gracchiare, decisione sul passo 5.

## 70. Karaoke: file propri, scaletta, Next senza buchi e Prepare (ramo `lavoro/karaoke-scaletta`)

Nato da `2bb9a21c` (`lavoro/bassa-latenza`). Tutta la logica senza interfaccia (classificazione file, ritardo MP3, riconoscimento voce, esclusione separazione, stato scaletta, `Song`/`Setlist`) sta in `crates/os-live/src/karaoke.rs` e `crates/os-live/src/lib.rs`, riusabile da mobile/CLI.

- **My own files (`2193c641`):** terzo pulsante nella pagina vuota, selezione multipla in `FileDlg` e `NSOpenPanel`, drop multiplo o cartella (`stage::dropped_many`). Una base + `.lrc`/`.txt` oppure più stem allineati a battuta 1; rilevamento BPM/tonalità senza modelli pesanti (`detect_song_facts_lr`); nessuna separazione, trascrizione o scaricamento (`stage.own`). Rimozione silenzio iniziale MP3 Xing/LAME (`mp3_leading_delay_frames`, provato su `click_sine.mp3`: 1728 campioni) tramite `clip.window`.
- **Voce e note salvate (`c9f00729`):** parole chiave `vocals`, `vocal`, `voice`, `vox`, `voce`, `voci`, `lead`, `acapella` (richiesta unica con `None` se assente o ambigua); `vocals` esatto resta valido per i progetti vecchi. Scelta e note/frasi salvate nel progetto (`Project::karaoke_vocal`, chunk `LMKV` in `os-flp`) con firma `(size, mtime)`.
- **Use it as it is (`e2ad6c88`):** ferma la separazione tenendo la traccia com'è (pulsante su palco + etichetta sul modale). Un singolo file con `.lrc` gemello o nome `instrumental`/`karaoke`/`backing`/`minus one`/`base` salta la separazione.
- **Setlist (`60d62405`):** `crates/os-app/src/stage_setlist.rs`, estensione retrocompatibile `project`, `stem`, `lyrics_file` in `AQUILA-SETLIST 1` (solo `.lmn`, niente `.zip`), stati pronta/in preparazione/mancante/da preparare, trascinamento righe, conferma sovrascrittura tramite `FileDlg`.
- **Next senza buchi (`4b2e84f7`):** precaricamento in background solo della prossima canzone (massimo attuale + successiva in memoria), cambio brano senza chiudere microfono, autotune o uscite (`device::opens()` invariato, `holes() == 0`), trasposizione per canzone, salto dei brani con file mancanti. Corretto anche un underflow in `stage::listened` con `pitches.is_empty()`. Misura con 4 stem WAV da 4 minuti: **451–876 ms** (sotto i 2 s).
- **Prepare (`88d49acf`):** coda in background in una cartella scelta una volta, salvataggio `.lmn` univoco senza sovrascritture (`safe_project_path`), pausa automatica mentre si canta o suona.

## 71. Rilettura di bassa latenza e scaletta (ramo `lavoro/30-2`, per la 31.1)

Riletto da chi non l'aveva scritto. Le prove nuove cadevano prima delle correzioni.

- **Progetto non salvato:** la prima canzone della scaletta e **Prepare** passano da `App::ask_discard` (`Next::SetlistSong`, `Next::SetlistPrepare`). Da canzone a canzone non si chiede niente (`SetlistUi::holds`).
- **Ogni canzone ha il suo progetto:** `stage::setlist_song` apre i `.lmn` con `App::open` (plug-in compresi) e le altre in un progetto vuoto senza file: Salva non scrive più sulla canzone di prima. Il cantante originale viene ascoltato e abbassato anche dopo Next.
- **Prepare:** un progetto nuovo per ogni canzone, salvato con `App::save_to`. Una separazione non riuscita non risulta più pronta. Sta fermo finché una canzone della scaletta è sul palco; si riprende premendo Prepare.
- **Righe spostate o tolte** durante Prepare: la coda le segue.
- **Buffer:** se si alza da solo, vince anche su uno più corto scelto in Settings (`audio_cfg::while_singing`).
- **Scaletta lunga:** si scorre con la rotella. "Ace of Base" non è una base.
- **Dal duetto, passo 1 (`52808303`):** note basse fino a 82 Hz e fischio riconosciuto anche a 96 kHz. Il resto del duetto non è qui.

## 72. Karaoke: duetto su due canali dello stesso dispositivo (ramo `lavoro/karaoke-duetto`)

Nato da `0c429ee1` (`lavoro/karaoke-scaletta`).

- **Correzioni (`52808303`):** `Howl::tone` parte dal bin `max(2)` (a ≥92 kHz `from` era 1 e `top - 2` andava in underflow); esposto `voice == 2` (`VoiceType::instrument`, 65–1600 Hz) in `os-dsp/vendor/snaptune/bridge.cpp` e `os-dsp/src/snaptune.rs` così `LiveVoice` copre 82–880 Hz senza perdere né i bassi né gli acuti (con `0` = `lowMale` l'A5 a 863 Hz cadeva un'ottava sotto).
- **Due voci in `LiveVoice` (`321a3c91`):** `start_duet` aggiunge `ring2` e un secondo `Chain` opzionale sotto lo stesso unico lucchetto (`Chains`), presi dallo stesso blocco in `push`; nessun secondo lock, nessuna allocazione sul thread audio, nessuna latenza aggiuntiva. Con un solo microfono l'uscita è identica bit-per-bit; buchi e margine contano entrambi; la misura del ritardo usa solo il primo; `told()` resta del primo e `told_second()` espone il secondo. Consumo CPU misurato a 96 kHz / 64 campioni: **24,43–32,59%** del blocco (sotto il 40%).
- **Second microphone (`c0f4bcfb`):** voce nel menu microfono sotto il primo (`None` + altri canali mono dello stesso dispositivo, salvata in `karaoke_second_microphone`); altri dispositivi mai offerti; `Autotune`, `Echo`, `Key` e `Next` valgono per entrambi.
- **Una voce per lato (`134c8c29`):** campo `Sound::split` e spunta `One voice per side` (`karaoke_voice_split`) nel sottomenu `Voice output` solo quando la voce ha un'uscita sua; voce 1 solo a sinistra e voce 2 solo a destra (ciascuna con eco e riverbero completi in mono sul proprio lato, rientro zero). Con `With the song` la spunta non compare e tutto resta al centro.
- **Rientro tra microfoni (`4c90961a`):** `Chain` divisa in `analyze_block` (senza attenuazione, così il pitch detector non oscilla) e `finish_block`; quando un microfono è almeno 10 dB sotto l'altro sulla stessa nota si abbassa di 20 dB prima di compressore ed eco, e risale in 2 ms appena il suo cantante attacca.
- **Feedback con due microfoni (`bb15576e`):** con `Speakers` e `With the song`, `Room` misura per ciascun microfono ma il limite (`most_shared`) usa la somma dei due percorsi acustici e la potenza vocale combinata.
- **Palco e registrazioni (`5bf80f88`):** due linee (`WARM` e `SKY`), due punteggi affiancati a fine brano, due tracce registrate a secco (`Karaoke voice` e `Karaoke voice 2`, monitoraggio `Off`). Con un solo microfono non cambia nulla. Traduzioni aggiunte in `language_production.tsv` e `language_russian.tsv`.
- **Unione (ramo `lavoro/31-duetto`):** Next azzera anche il secondo cantante; il secondo microfono non si cambia a metà registrazione; senza la prima traccia la seconda non apre un flusso in più.

## 73. Memoria delle canzoni (ramo `lavoro/memoria-canzoni`, dopo la 31.1)

`crates/os-app/src/song_memory.rs`: stem e parole trovati dai modelli restano in `Song memory` della cartella dell'utente, sotto l'impronta SHA-256 del file della canzone. Li usano `stem_engine::Engine::separate` (Karaoke, Prepare, Stem separation, Chop) e `heard_words::Engine::hear`. Un altro modello o un'altra lingua sono un'altra domanda. Le parole corrette a mano restano solo nel progetto salvato. Si svuota da Settings > File. Nelle prove la cartella c'è solo se si imposta `song_memory::PLACE`.

**Music output** (stesso ramo): nel menu del microfono, `Act::Music` cambia il dispositivo della base con `App::set_audio`; `AudioCfg::chosen` evita che il buffer corto del karaoke resti in Settings.

**Settings sul palco** (stesso ramo): si aprivano senza essere disegnate (`views::paint` usciva prima). **Hear yourself** parte da Speakers; Headphones solo se il nome dell'uscita lo dice, Off per il Bluetooth.

## 74. La voce con le casse (ramo `lavoro/voce-alta`)

L'owner, 29/12, con Volt e Soundcore: "la voce è bassa sul speakers", "non si sente praticamente". Riprodotto con voce, musica e stanza realistiche (`strumenti/simulazione-stanza/` nella cartella degli agenti, fuori da git).

- **Il difetto:** `Room::judge` prendeva la voce sommessa per il suono della cassa. La voce scendeva, il conto saliva, e in dieci secondi era 30-40 dB sotto. Ora, dove la cassa manda solo la voce, un valore alto non conta; `share` è il momento più quieto degli ultimi cinque secondi, scende subito e sale piano. Con una voce troppo regolare (`sung` delle prove) il difetto non si vedeva.
- **Il guadagno di quel momento** (`Squeeze::gain`) si tiene sotto il limite, non quello del sussurro (+9 dB): la voce forte guadagna fino a 9 dB. Il margine resta 12 dB.
- **Tolte le interruzioni** di 90 ms che ogni secondo controllavano se il suono era un giro (`asks`, `cap`).
- **La base fa posto** (`Chain::song`): se la voce è trattenuta scende la musica, fino a 10 dB. Solo con la canzone, mai con l'uscita propria.
- **`Howl::follow`:** segue i toni che spiccano anche con la musica, li toglie per 0,18 s e tiene il taglio solo se muoiono; quelli della canzone li lascia stare. Prima un tono doveva essere il 90% di tutto.
- **Dopo un fischio** la voce arretra (`back`) di 3 dB, 1,5 se è solo probabile, e torna di 0,25 dB al secondo. **`brake`:** con l'autotune quello che gira non ha una frequenza fissa; se il microfono è pieno e senza un respiro per 0,7 s, la voce arretra.
- **Cursore della voce** nella pastiglia del microfono (`Act::Voice`, `karaoke_voice_level`).
- Le tre prove nuove cadono sul codice di prima. **Non ancora provato con casse vere.**

## 75. Registrare pulito a bassa latenza (ramo `lavoro/registra-pulito`)

Nato da `e02a1f4f` (01.1); **non entra nella 01.1**. Obiettivo: registrare asciutto (`Record from > External input only`, già partenza) ascoltandosi attraverso la catena vocale sull'insert, senza aspettare la latenza del resto della canzone.

- **Motore (`a2ee8874`):** `MixerInput::live(track)` in `os-engine`; `set_live` e `live_routes` in `engine/pdc.rs`. Se sul percorso verso il master c'è ritardo, l'ingresso live lo salta (`MixTrack::past`); sull'insert stesso riposano solo gli effetti che porterebbero il totale oltre 3 ms (`LIVE_LATE`). Prova `a_live_voice_waits_for_nothing_in_the_song`; `os-engine` 536 verdi.
- **Collegamento nell'app (`454f407f`):** `input_monitor::live(track)` in `os-session/src/input_monitor.rs` (a differenza di `audible`, è falsa sulle tracce senza ingresso) e `DeviceInput::live` in `os-app/src/transport.rs`, vincolato a `owns_input` e all'atomico `low_latency_monitoring()`. Verdi `os-session` 275 e `device_input_live_follows_switch_ownership_and_active_audible_monitor`.
- **Interruttore (`6986d879`):** `LOW_LATENCY_MONITORING` (chiave `low_latency_monitoring`, acceso di partenza) in `prefs.rs` accanto a `PLAYBACK_PDC`, esposto in `Settings > Audio > Advanced > Recording` e in `Record > Audio recording` (`RecCmd::LowLatencyMonitoring`). Sincronizzato all'avvio in `App::new` (solo fuori da `#[cfg(test)]`, come `sync_control_speeds`) e in `prefs::set_check` verso l'`AtomicBool` letto dal thread audio. Traduzioni in `language_production.tsv` e `language_russian.tsv`.
- **Riserva fuori da ASIO (`dd6aac4d`):** `monitor_target` in `os-app/src/transport.rs`: con `low_latency_monitoring()` acceso, anche gli ingressi indipendenti partono da circa 1 ms e salgono di un blocco per ogni buco (`asio_monitor_spare_periods`), senza mai superare `block + margin(block, rate)`. Spento, resta la riserva precedente.
- **Prove nell'app (`6194486a`):** `low_latency_recording_is_dry_in_time_with_slow_master_effect` (ritardo master 1500 campioni, catena 2x sull'insert: monitoring 1564 -> 64 campioni a `0.800`, WAV registrato asciutto a `0.400` allo stesso indice `2857`); `arming_and_disarming_while_playing_causes_no_clicks` (`max_step=0.01440`, uguale alla pendenza della sinusoide); tabella `monitoring_delay_table_before_and_after_at_64_and_128`:
  - 48 kHz / 64, master 0: ASIO 64 (1.33 ms) -> 64 (1.33 ms) | non-ASIO 272 (5.67 ms) -> 128 (2.67 ms)
  - 48 kHz / 64, master 1500: ASIO 1564 (32.58 ms) -> 64 (1.33 ms) | non-ASIO 1772 (36.92 ms) -> 128 (2.67 ms)
  - 48 kHz / 128, master 0: ASIO 128 (2.67 ms) -> 128 (2.67 ms) | non-ASIO 400 (8.33 ms) -> 256 (5.33 ms)
  - 48 kHz / 128, master 1500: ASIO 1628 (33.92 ms) -> 128 (2.67 ms) | non-ASIO 1900 (39.58 ms) -> 256 (5.33 ms)
  - 96 kHz / 64, master 0: ASIO 128 (1.33 ms) -> 128 (1.33 ms) | non-ASIO 416 (4.33 ms) -> 192 (2.00 ms)
  - 96 kHz / 64, master 1500: ASIO 1628 (16.96 ms) -> 128 (1.33 ms) | non-ASIO 1916 (19.96 ms) -> 192 (2.00 ms)
  - 96 kHz / 128, master 0: ASIO 128 (1.33 ms) -> 128 (1.33 ms) | non-ASIO 544 (5.67 ms) -> 256 (2.67 ms)
  - 96 kHz / 128, master 1500: ASIO 1628 (16.96 ms) -> 128 (1.33 ms) | non-ASIO 2044 (21.29 ms) -> 256 (2.67 ms)
- **Suite e controlli incrociati:** `os-app` 2982/3135 passate, 0 fallite; Windows `esito 0`, Linux `esito 0`. **Non ancora provato con la Volt 476 vera.**

## 76. Segnalazione 3: eliminazione, cursore e Mixer basso (ramo `lavoro/segnalazione-3`)

Nato da `0c4caaee` (`lavoro/registra-pulito`), per i punti riprodotti della segnalazione GitHub #3. Ogni punto è stato prima riprodotto con una prova che cadeva, poi corretto in un commit dedicato.

- **1.5 Ultima clip di automazione (`ee1f01a1`):** `rack::all_automation` consente di eliminare anche l'ultima automazione dal Clip Picker (`clip_picker::delete_selection`, `rack::ask_delete`/`delete_rows`), svuotando `rack.sel`; Annulla la ripristina. Prova: `last_automation_clip_can_be_deleted_from_picker_and_undone` (`clip_picker` 5/5).
- **1.6 Canc nel Clip Picker (`def5d488`):** `picker_ui.focused`, `clip_picker::used_in_song` (tutti gli arrangiamenti, incluse tracce congelate, conferma solo se usata) e `clip_picker::delete_selected_key` richiamato in `playlist::key`. Prova: `delete_key_removes_selected_clip_picker_source` (`clip_picker` 6/6).
- **1.2 Cursore a due frecce (`cde81702`):** in skin Studio lo strumento `Select` mostra `RESIZE` sui bordi sbloccati delle clip (`app.rs::update_hover`, `playlist_tools.rs::cursor`); Classic resta invariato. Prove: `select_tool_shows_resize_cursor_on_clip_edge_in_studio`, `audio_clip_resize_edges`, `cursor_`.
- **1.4 Mixer agganciato poco alto (`6c569bbb`):** in `views/mixer.rs` il budget verticale `logic_compact` dentro `[logic_head_end, bottom - 128.]` rinuncia in ordine a controlli, curva, slot, controlli stereo, fader, valori e pan invece di sovrapporli a `R`/`FX`/`M`/`S` o al nome; etichette dB diradate sotto `76 px`. Prova: `short_studio_mixer_has_no_overlapping_controls` (15 combinazioni altezza×scala: `240..560` × `100/120/150%`, zero sovrapposizioni).
- **1.1 + 1.3 Togliere una traccia (`343ba09d`):** `unused_links_for_deleted_rows` in `playlist.rs` (con `mixer::protected_routes` reso `pub(crate)`) elimina anche strumento (`instrument_lanes`) e canale mixer collegati solo se nessun altro clip, pattern, layer, corsia, route, automazione o peak link li usa; altrimenti li lascia. Tutto in un solo Annulla (`begin_sequence`/`end_sequence`). Prove: `deleting_track_removes_unused_instrument_and_mixer_insert_in_one_undo`, `deleting_track_keeps_instrument_and_mixer_insert_when_still_used`.
- **2 Canc su singola traccia (`13a25714`):** `playlist::key` elimina la singola intestazione focalizzata e selezionata (`rename_focus == RenameFocus::Track && header_selection.contains(&track)`), senza eliminare la successiva a una seconda pressione. Prova: `delete_key_removes_single_selected_track_header`.
- **2.2 Clip vicina dopo Canc (`cfea1471`):** in `Cmd::Delete`, se è stata eliminata esattamente una clip (incluse eventuali clip collegate), seleziona la successiva sulla stessa traccia o la precedente; con eliminazioni multiple lascia la selezione vuota e azzera `last_clip`. Prova: `delete_selects_next_or_previous_clip_only_for_single_deletion`.
- **Guide e regressione (`1a71570f`, `d789efaa`):** aggiornate guide EN/FR e `packaging/changelog.json` (`1a71570f`). La prima corsa della suite completa ha trovato 1 fallimento (`attached_insert_and_delete_are_undoable_without_removing_mixer_routing`): con il Mixer agganciato e «Mirror added and deleted tracks while attached» spento, `delete_playlist_rows` toglieva comunque l'insert. Corretto in `d789efaa` usando `!attached` per lasciare la decisione ad `attached_mixer::delete_lanes`.
- **Suite e controlli incrociati:** `os-app` 2990/3143 passate, 0 fallite (186 s); Windows `esito 0`, Linux `esito 0`.
- **Completamento 1.1 e 1.3 (`63323cc9`, `062fdfce`):** corretto il buco segnalato nella rilettura di `fc83e566`. `unused_links_for_deleted_rows` ora usa un ciclo a punto fisso tra pattern esclusivi (piazzati solo sulle righe tolte, mai in altri arrangiamenti, tracce congelate, `arranger_clips`, `compounds` o `instrument_lanes` esterne, senza `controls`, e con note solo degli strumenti che se ne vanno) e canali esclusivi (strumenti `Plugin`/`Sampler` in `instrument_lanes` e sorgenti `AudioClip` sulle clip tolte; mai cancellazione dei file dal disco). `patterns::clear_unused` svuota i pattern esclusivi senza rinumerare quelli successivi; `rack::delete_step_keeping_inserts` preserva gli insert Mixer quando il Mixer è agganciato e «Mirror added and deleted tracks while attached» è spento. Tutto in un solo Annulla. Aggiunte 6 prove reali (3 cadevano prima della correzione): `deleting_instrument_track_with_exclusive_pattern_removes_pattern_instrument_and_mixer_in_one_undo`, `deleting_audio_track_removes_clip_source_and_mixer_but_keeps_file_on_disk`, `deleting_track_keeps_pattern_instrument_and_mixer_when_pattern_used_elsewhere`, `deleting_track_keeps_unplaced_pattern_instrument_and_mixer`, `deleting_track_keeps_shared_pattern_and_both_instruments`, `deleting_real_track_respects_attached_mixer_with_mirror_on_and_off`. Documentazione EN/FR e changelog aggiornati in `062fdfce`.
- **Suite e controlli incrociati finali:** `os-app` 2996/3149 passate, 0 fallite (166 s); Windows `esito 0`, Linux `esito 0`.

## 77. ML Drums / ML 12 Bit su Mac: drop dei campioni sui pad giusti (ramo `lavoro/pad-al-contrario`)

Nato da `0617124c` (2027.1.1.1 pubblicata). Segnalazione di @Zzemah (29/12): trascinando sui primi pad di ML Drums su Mac i campioni finivano "dal 9 in su".

- **Causa e prova che cade (`6635a0a1`):** in `vendor/baseview/src/macos/view.rs`, `get_drag_position` restituiva `NSDraggingInfo.draggingLocation` (coordinate della finestra con origine in basso a sinistra), mentre `BaseviewNSView` è `isFlipped` (origine in alto a sinistra) e da agganciata è anche traslata dentro la finestra host. Creato il test di integrazione `vendor/baseview/tests/macos_drag_coords.rs` (`harness = false`, per eseguire `NSWindow` sul main thread) per vista staccata (`800×600`), vista agganciata in host non capovolto (`1000×800`, offset `(40, 20)`) e vista agganciata in host capovolto (`1000×800`, offset `(40, 120)`): in release cadeva restituendo `y=50.0` invece di `y=550.0`. Aggiunta anche `pad_grid_drops_hit_every_pad_in_both_banks_with_pad_1_at_the_bottom` in `plugins/ml-drums/src/ui/editor.rs` (Bank A e Bank B, tutti e 16 i pad; pad 1 in basso a sinistra).
- **Correzione (`53a3bc31`):** `get_drag_position(this, sender)` usa `msg_send![this, convertPoint:point fromView:nil]` in `dragging_entered`, `dragging_updated` e `perform_drag_operation` (come `mouse_moved`). Aggiunta anche la guardia `window != nil` in `become_first_responder` per evitare il panic `null reference produced` di `objc 0.2` in debug durante `viewWillMoveToWindow:`. `macos_drag_coords` ora passa in debug e release; `ml-drums` 114/114 e `lemon-chop` 39/39 (1 ignorata) verdi.
- **Windows e Linux (non toccati):** `vendor/baseview/src/win/drop_target.rs` usa `ScreenToClient` + `PhyPoint::to_logical(&window_state.window_info())`, identico a `WM_MOUSEMOVE` (`window_info.scale()` aggiornato in `WM_DPICHANGED`). `vendor/baseview/src/x11/` non implementa `DragEntered`/`DragMoved`/`DragDropped` (nessun gestore XDND).
- **Suite e controlli incrociati:** `os-app` 2995/3149 passate, 1 fallita (`recording_pickup_menu_persistence_undo_and_internal_take`, rilanciata da sola: 3/3 passate in 0,01–0,02 s); Windows `esito 0`, Linux `esito 0`.
- **Da verificare a mano (dopo un'eventuale installazione col sì dell'owner):** trascinamento reale dal Finder su tutti e 16 i pad (Bank A e B), finestra staccata e agganciata, Option-drag e ML 12 Bit.

## 78. Giro di sole correzioni — Gruppo A (ramo `lavoro/solo-correzioni`)

Nato da `ec6d3604` (`lavoro/pad-al-contrario`). Verificati `appunti/difetti-26-12/*.json` (5 file, ~70 voci + 18 `also`). Quasi tutte risultavano già corrette tra il 26 e il 28 dicembre (tutti i 16 di `arrangiamento-da-verificare.json` hanno commit esplicito del 26/12). Corrette le 4 voci ancora vive:

- **A1.1 (`9c1fcf3e`) — `ML Vocoder` Help (`effects.json also-4`):** aggiunto `"ML Vocoder"` a `OWN` in `help_links::plugin_topic` (apre `### ML Vocoder` in `docs/user-guide.md`) e mappato `"ML Vocoder" => None` in `plugin_page` così non apre `Lemon Vocoder`. Prova `ml_vocoder_opens_its_own_guide_page_not_lemon_vocoder`: prima rossa, poi verde (1/1).
- **A1.2 (`b66fbaa9`) — Sidechain sui container (`effects.json also-3`):** `container.rs` salva la porta sidechain opzionale in versione 5 (v1–v4 invariate e retrocompatibili) preservandola in `wrap_in_container`, `set_members`, `each_member_cpu` e salvataggio membri; `project_plugins.rs` estende `finds_its_key`, `key_is_automatic`, `hosted_input_ports` e `set_sidechain_selection` ai container. Prova `wrapping_a_keyed_effect_keeps_its_sidechain_and_allows_changing_it`: prima `(0, 0)` vs `(0, 2)`, poi verde; `container::tests::` 15/15 (2 ignorati).
- **A1.3 (`b3997423`) — `Make Unique` e stato live Lemon Sampler (`search-and-repair.json also-2`):** `live_sampler_state` in `playlist.rs` legge lo stato live da `app.plugins` per `Cmd::ClipUnique` e `Cmd::MakeUnique` e lo scrive solo nella nuova copia (lasciando invariato il canale originale; Annulla/Ripeti verificati). Prova `make_unique_copies_unsaved_lemon_sampler_settings`: prima rossa, poi verde (1/1).
- **A1.4 (`fe61b2e0`) — Falso positivo declip su brani lunghi limitati (`search-and-repair.json limited-song-taken-for-clipped`):** su 30 s di musica spinta in `tanh`, `waver = 0.03` dava `ratio = 0.027/0.043` e superava il 2%, restituendo `Ceiling { top: 0.799, bottom: 0.801 }` su un picco di `0.945`. I veri clippati misuravano `0.204–0.985`. Alzata la soglia in `plugins/tesla/src/declip.rs` da 2% (`* 50`) a 10% (`* 10`). `tesla::declip`: 7/7 verdi (incluso `long_limited_song_is_not_taken_for_clipped`).
- **A2 (`effects.json`):** `cargo test -p aquila-fx --lib` 48/48 verdi (4 ignorati di misura/immagini); tutti i punti sonori già coperti.
- **A3 (voci basse autotune):** `live_voice.rs:439` usa già `voice = 2` (non `1`, corretto in `6cf938cc`); `os-session live_voice` 21/21 verdi (inclusa `low_and_high_voices_snap_to_the_right_note`, E2–A5 / G2 98 Hz).
- **A4 (`Just sing` con musica esterna e casse):** misurato che `e02a1f4f` lo aveva già sistemato: `Room::share` resta `0.500` con musica esterna a `0.0`, `0.25` e `0.60` (voce a `-4.0 / -4.2 dB` rispetto al campo libero). Aggiunta prova di regressione `just_sing_with_external_music_on_speakers_keeps_the_voice` (1/1 verde).
- **Prossimo:** gruppo B di `compiti/solo-correzioni.md` (dopo risposta dell'owner); suite intera `os-app` e check Windows/Linux a fine giro.

## 79. Pizzicare sul trackpad per lo zoom — B0 (29/12/2026, ramo `lavoro/solo-correzioni`)

- Nuovo modulo `crates/os-app/src/pinch.rs` (`App::pinch(delta, alt, phase)`): usa `delta.exp()` in `f64` (continuo, simmetrico su `+d`/`-d`, ignora `NaN`/`±inf`/`0.0`), annulla eventuali ease di zoom/scroll su quell'asse (`Eases::stop_time_zoom` e `Eases::stop_axis` in `smooth.rs`), non scorre, non tocca manopole/fader/menu/browser/mixer.
- Coperti: Playlist (limiti `4..=zoom_limit`), Piano Roll e `PianoRuler` (`6..=1600`), finestre staccate (`detached.rs`, incluso `needs_layout`), Event Editor (`events::zoom_about_f64`, `4..=600`), editor vocali e Audio Timing inline (Option+pizzico scala altezza vocal / ampiezza warp), Arranger e Note Editor (passo discreto `ln(1.25)`), editor audio Tesla (`plugins/tesla/src/editor.rs::magnify` + `next_with_magnification` su macOS). `os-plugkit/src/mac.rs` usa `d.exp()` al posto di `1.0 + d`.
- Option+pizzico accumula l'altezza in `f64` (`pinch::State::row`) così anche gesti lenti superano i passi da 2 px (Playlist) e 1 px (Piano Roll) e tornano esattamente indietro; sulle note del Piano Roll cambia l'altezza righe e non la velocity.
- `shell.rs` e `detached.rs` ascoltano `WindowEvent::PinchGesture` (blocco in caricamento, `pointer_in_docked` su Linux, frame log, chiusura popup in staccate). `plugin_window/cocoa.rs` (`FrameView`) e `strip_editor_mac.rs` (`StripView`) inghiottono `magnifyWithEvent:` così il gesto su un plug-in agganciato non sale alla finestra principale.
- Windows (`Ctrl+rotella` frazionario): aggiunta gestione `ctrl` anche su `Action::PianoRuler` in `app.rs`.
- **Guida utente** aggiornata in `docs/user-guide.md` e `docs/user-guide-fr.md`; riga in `packaging/changelog.json`.
- **Prove:** rosse prima della correzione (`pinch::tests` 1/7, `detached::monitor_tests` 0/1, `tesla` 0/1), poi verdi: `pinch::tests` 7/7, `detached::monitor_tests` 1/1, `tesla` 1/1, `os-plugkit` 10/10, `smooth` 44/44 (1 ignorata), `events::tests` 8/8, `vocal::tests::` 15/15. Resta la prova a mano sul trackpad vero (serve installazione con sì dell'owner) e i check cross-OS / suite intera a fine giro.

## 80. Gruppo B (`solo-correzioni`: B0b, B1–B6) (30/12/2026, ramo `lavoro/solo-correzioni`)

- **B0b (`50d6584a`):** scambiati i default in `crates/os-app/src/shortcuts.rs`: `CLIP_CHANNEL` -> `"(none)"` (indice 1) e `CLIP_PROPERTIES` -> `"Alt"` (indice 2); chi ha già salvato una scelta in `Manage shortcuts` la mantiene. Aggiornati `docs/user-guide.md`, `docs/user-guide-fr.md` e test (`shortcuts.rs`, `app.rs`, `new_tracks.rs`). Foto in `risultati/b0b/` (`sampler-p0/p1-s100/s150.png` da `lemon-sampler --example shot` con `startup.wav`, più `frame_strip.png` e `frame_strip_lemon.png` da `frame_shots`). **Rilievi senza spostare controlli (in attesa dell'owner):** `TRACK`/`VOL`/`PAN` nella barra host; `Normalize`/`Reverse`/`In`/`Out`/`Crossfade`/`Trim` in `Precomputed effects` pagina 1; `Pitch`/`Mul`/`Time`/`Mode` in `Time stretching`; **`Boost` (+ `CLIP`) nascosto** in pagina 2 (icona alambicco); **assente** un avviso/comando per `Make unique` (clip condivise dallo stesso canale); in `frame_strip.png` (Console) la manopola `PITCH` si sovrappone leggermente al bordo sinistro del riquadro `RANGE`. (`lemon-sampler --example shot` usa la palette Studio di `os_plugkit::palette()`.)
- **B1 (`a3c7c080`):** cursore `PlTool::Delete` rosso (`DELETE_CURSOR_INK = 0xff4d4d` in `playlist_tools.rs`, tranne vintage) e pulsanti Delete/Erase accesi in rosso (`DELETE_ACCENT = 0xd94848` in `views/pane.rs` e `views/piano.rs`). Verificato che un profilo nuovo non parte mai su Delete (`Select` in Studio, `Paint` negli altri; `Draw` nel Piano Roll).
- **B2 (`1037a5fd`, fix `4d4e973b`):** `alt_copy: bool` in `PlDrag::Move` (`playlist.rs`, `playlist_motion.rs`, `hold.rs`, `playlist_tools.rs`). `Select`+Maiusc o `Option/Alt` su una clip copia mantenendo lo snap e mostrando `COPYING` (su griglia vuota Maiusc seleziona ancora; `Cmd+Option` resta export MIDI). `4d4e973b` ha ripristinato Alt+doppio clic (tolto `&& !app.alt` a `playlist.rs:6756`) azzerando `s.playlist.last_clip = None` solo quando la copia si duplica davvero oltre `SLOP`.
- **B3 (`4190ef4c`):** `logic_fader_top = logic_boxes_y + 17.` e corsa del cursore limitata a `logic_cap_half` in `views/mixer.rs` (16 px CleanModern, 17 Analog, ecc.) per non sovrapporre `"0.0"` né i pulsanti sotto su mixer basso (`240/283/340/420/560` × `100/120/150%` × `vol=0.0/0.8/1.0`).
- **B4:** 37 PNG prima (`risultati/b4-prima/`), dopo (`risultati/b5-dopo/`) e dopo fix (`risultati/b0b/`) via `b4_scale_matrix_shots` (solo con `AQUILA_SHOTS`).
- **B5 (`dd43d7c7`, fix `4d4e973b`):**
  - `views/toolbar.rs`: nel default Console a una riga (`balance_console = !studio && !fl_aero && !vintage_2005 && !ml_smooth && !graphite && !editing && single_row()`), `wrap()` porta `Ai/Update/Feedback` su riga 0 se c'è spazio e inserisce `Flex` prima di `Cpu` su riga 1; `4d4e973b` ha aggiunto questa guardia (salvando `fl_aero_toolbar_drawer` e `release_polish_toolbar_panels_move_and_survive_restart`), ripristinato `spacing(s)` in `placements()`, e ripristinato lo stato premuto arancione (`Look::Hot`) quando `ui.down(r, action)` nei pulsanti finestra Console (salvando `pressed_button_look`).
  - `views/browser/library.rs` e `views/browser.rs:1139`: tolta la striscia scura di 13 px a sinistra del browser Console chiuso, mantenendo `Control::Edge` hover.
  - `views/playlist.rs:1212`: `header_width` `stock` portato da `98.0` a `116.0` (inizialmente `128.0`, corretto in `4d4e973b` per rispettare `< 130.0` in `playlist_compact_clips_menu_and_temporary_selection`).
  - `arrange.rs:52`: `RACK_POS = (410.0, 124.0)`.
  - `views/rack.rs`, `views/rack/studio.rs`, `views/mixer.rs`, `views/toolbar.rs`: Console unificato su `t.main()` (blu), verde solo per LED/meter; in `mixer.rs:4445`, `MASTER ASSIST` passa a `MASTER` quando non entra. `app.rs:18369` (`mixer_selected_channel_outline_has_flush_caps`) ora controlla `app.theme.colors.main()` per `Design::Citrus`.
- **B6 (`ffcbb1d7`):** `views/settings.rs` mostra `SAMPLE_RATE` e `BUFFER_LENGTH` anche nella vista Normale di `Settings > Audio` (helper condiviso `rate_and_buffer`, guardie ASIO invariate).
- **Prove verdi (dopo `50d6584a`):** suite intera `os-app` (`provette.sh tutto`) **3012/3165 passate, 0 fallite** (243 s); `controlla-altri.sh` Windows **`WIN_RC=0`**, Linux **`LIN_RC=0`**.

## 81. Blocco Linux chiudendo Karaoke/Live (issue #4), ritocchi B0b, C1 e C2 (30/12/2026, ramo `lavoro/solo-correzioni`)

- **Blocco Linux (`ebc8062c`, segnalazione Oddbrother, issue #4):** in `crates/os-app/src/keep_awake.rs`:
  - Separato `mod portal` (compilabile e testabile su tutti i sistemi senza desktop): `Drop` invia `()` e butta il mittente **senza `join()`**; `wait_until_stop` esce sia su `Ok(())` sia su `Err(RecvTimeoutError::Disconnected)`.
  - Su Linux, `linux_portal_worker` applica `PORTAL_TIMEOUT = Duration::from_secs(10)` via `futures_lite::future::or` + `async_io::Timer` a `InhibitProxy::new()`, `proxy.inhibit(...)` e `req.close()`.
  - `portal::Controller` riutilizza **un solo** filo (`Arc<(Mutex<WorkerState>, Condvar)>`): aperture/chiusure rapide non accumulano fili e, se `want` torna `false` durante `acquire`, `close()` viene chiamato subito dopo.
  - **Audit `Drop::join()` / `try_recv().is_err()`:** unico blocco reale era `keep_awake.rs`. (`control/tests.rs:714,970` solo test in `thread::scope`; `os-remote` usa `set_nonblocking(true)`; `ml-pure-player` controlla già `is_finished()`; `backup`, `device/sim`, `device/wasapi`, `midi_out`, `os-plugkit/{mac,x11}`, `capture`, `transport` e i DSP worker sono thread locali con segnale di arresto dedicato.)
  - **Prove `keep_awake`:** prima rosse (`dropped_sender_stops_portal_loop_within_one_second`, `hanging_portal_drop_returns_fast_and_worker_exits_on_timeout`), poi verdi `4/4` (inclusa `rapid_open_close_reuses_one_worker_and_closes_when_released` e `mac_assertion_is_visible_in_pmset_and_clears_on_drop`). Nota: sul Mac il portale `xdg-desktop-portal` non c'è.
- **B0b ritocchi (`572b6733`):** `Boost` lasciato in pagina 2 (come chiesto dall'owner). Aggiunto `shared_file: bool` a `ChannelInfo` (vero solo quando ≥ 2 clip nell'arrangiamento attivo usano lo stesso canale `AudioClip`, `app::shares_audio_clip`), pulsante `Make unique` in barra titolo (`plugin_window/mod.rs` e `studio.rs`, collegato a `playlist::make_unique_audio_clip` con copia dello stato live ML Sampler e undo). In Console spostato `PITCH` a `x = 451`, `range_rect`/`range_box` a `(473, 35, 36, 23)` con cifre centrate. Prove: `plugin_window::tests` `34/34` (1 ignorata), `make_unique` `7/7`, `editor_host::tests` verdi; anteprime in `risultati/b0b/finestra-sample-studio.png` e `finestra-sample-console.png` (composite `frame_strip*` + `lemon-sampler --example shot`).
- **C1 (`6cca001b`):** `ai_control.rs` (`setup_config` usa chiave `"aquila"` invece di `"ml-studio"`, invariati `--ai-mcp` e file `connection.json`/`remembered.json` così i client già collegati restano attivi) e `assets/ai-setup.txt` aggiornato ad `AQUILA`. `serverInfo.name` era già `"AQUILA"`. Prova `ai_control::tests` `11/11` (1 ignorata).
- **C2 (`f5de48f3`):** `language_italian.tsv`, `language_functions.rs`, `language_editing.tsv` e `language.rs`: `Tool` → `Strumento` (toglie il doppione `Strumenti`), `Move right` → `Sposta a destra`, `Freeze` → `Congela`, `Route dropped samples...` → `sample`, `Piano Roll` lasciato in inglese come da `docs/glossario-italiano.md`. Verificato `formatted_messages_match_translated_templates` `1/1` (`Yes`/`No` e `System: non ancora disponibile` erano già coperti).
- **Verifiche finali (su `f5de48f3`):** suite intera `os-app` **3017/3170 passate, 0 fallite** (118 s); `controlla-altri.sh` Windows **`WIN_RC=0`**, Linux **`LIN_RC=0`**.

## 82. Segnalazione #5 (punti 0, 3a, 3b, 4, 1) (30/12/2026, ramo `lavoro/segnalazione-5`)

Ramo `lavoro/segnalazione-5` creato da `lavoro/solo-correzioni` (`21ad8f0f`, già installata come `2027.1.1.2` in `/Applications/AQUILA.app`). Nessun push, tag, release, installazione o commento su GitHub.

- **0 (`85e038d8`, `crates/os-app/src/keep_awake.rs`):** fusi `still_wanted()` e `finish_worker()` in `portal::stop_if_unwanted(shared)` (controllo `st.want` e `st.alive = false` sotto lo stesso lock) in `linux_portal_worker` e `run_sync_controller_hooked`. Prova `reopen_between_close_and_worker_exit_keeps_screen_awake` prima rossa poi verde (`keep_awake` `5/5`).
- **3a (`69e34dd9`, `crates/os-app/src/playlist_controls.rs`):** `playlist_auto_slide` ora parte a `false` (le scelte già salvate restano invariate). Prova `playlist_optional_controls_and_automation_reference` prima rossa poi verde (`1/1`).
- **3b (`7d4071c2`, `crates/os-app/src/playlist.rs:7556`):** `PlDrag::Tension` usa `sign = -1.0` sui tratti discendenti (`points[i].value < points[i-1].value`) così trascinare in su alza la curva in entrambi i casi. Controllati gli altri editor di curve: `citrus`, `press`, `pulp-filter`, `smith` (già con `sign`), `midi_page`, `FadeTension`, `Crossfade` (già coerenti). Prova `tension_drag_follows_cursor_for_rising_and_falling_segments` prima rossa (`falling: 0.242`) poi verde (`1/1`).
- **4 (`904bfd32`, `crates/os-app/src/views/browser/library.rs` e `studio.rs`):** la scheda con i tasti (`library::PLUGINS`, tooltip `"Instruments and effects"`) eseguiva `for effect in [false, true]` mescolando gli effetti di terze parti tra gli strumenti. Ora filtra solo strumenti, usa `"Instruments"` in entrambe le skin e mostra `s.plugdb.lists.gens.len()`. Audit `Kind`:
  - `os-vst3/src/lib.rs:223`: `Instrument` / `Fx` → `Instrument` / `Effect`, altrimenti `Other`.
  - `os-clap/src/lib.rs:61`: `instrument` / `audio-effect` → `Instrument` / `Effect`, altrimenti `Other`.
  - `os-vst2/src/lib.rs:84`: `outputs <= 0` o `OFFLINE|CONTAINER` → `Other`, flag/categoria `INSTRUMENT` → `Instrument`, altrimenti `Effect`; le shell oltre `SHELL_BUDGET` (`345`) ricadono su `Effect` (mai `Instrument`).
  - `os-session/src/plugins.rs:844`: `Kind::Other => continue;` (scartati, non mescolati).
  - Prova `plugins_tab_separates_instruments_from_effects` prima rossa poi verde (`6/6`).
- **1 (`96274a5b`, `crates/os-app/src/views/mixer.rs`):** `4190ef4c` sistemava solo il fader. Nel modo Studio non compatto (`h=420..960`, incluso Master Assist visibile), `boxes.y = low(TRACK_Y0) - 14.` tagliava la parte bassa della manopola Pan (`4,35 px` a `h=420`) e il tasto di accensione restava a `low(PAN_Y)` (`3 px` più basso del centro Pan). Ora manopola, hit rect e tasto di accensione condividono `logic_pan_center = (low(PAN_Y) - 3.).min(logic_boxes_y_pos - pan_r - 3.)`. Prova `studio_mixer_pan_and_power_clear_readout_at_all_heights` (`240–960` × `100/120/150%`) prima rossa poi verde (`short_docked_tests` `2/2`, `mixer_selected_channel_outline_has_flush_caps` `1/1`). Foto in `risultati/segnalazione-5-mixer/` (prima in `risultati/segnalazione-5-mixer-prima/`).
- **In attesa dell'owner (nessun codice modificato):** proposte per **2** (gesto per staccare/riportare su traccia propria un'automazione sovrapposta usando `independent_automation`, con un Annulla) e **2b** (rendere più visibile `"Insert track above"`, oggi solo in `playlist.rs:5891`). Foto: `risultati/segnalazione-5-proposta-2/automation-overlay.png`.
- **Verifiche finali (su `96274a5b`):** suite intera `os-app` **`3021/3174` passate, `0` fallite** (115 s); `controlla-altri.sh` Windows **`WIN_RC=0`**, Linux **`LIN_RC=0`**.

## 83. PR #6 (Oddbrother) e segnalazione #5 (punti 6a, 6b, 6c, 2, 2b) (30/12/2026, ramo `lavoro/01-3`)

Ramo `lavoro/01-3` creato da `29e666cd` (`aquila-v2027.1.1.2`, pubblicata il 30/12 alle 14:20). Lavoro solo in locale: nessun push, merge su GitHub, commento, uscita o installazione.

- **PR #6 (`6d73cec1`, unione locale di `d0eec205` di Oddbrother):** tenuta la sua versione più semplice (`PlatformHold { _stop: Sender<()> }`, `is_disconnected`/`released` su `Disconnected`, `bounded` con `PORTAL_TIMEOUT = 10 s`), mantenendo intatto il suo commit `d0eec205` con il suo nome nella storia. Conservate le prove cross-platform (`dropped_sender_stops_released_wait_within_one_second`, `hanging_portal_drop_returns_fast_and_times_out`, `rapid_open_close_drops_every_hold_without_blocking`), più `dropping_the_hold_ends_the_wait` (Linux) e `mac_assertion_is_visible_in_pmset_and_clears_on_drop` (macOS). `keep_awake`: `4/4`.
- **6a / 6b / 6c (`5db1054c`, `crates/os-session/src/plugins.rs` e `crates/os-app/src/new_tracks.rs`):**
  - **6a misure:** `ML Analog` `create()` `7,71 ms` (`app.tick()` `6,49 ms`); VST3 finto `3 s` `create()` `3001,32 ms` (`app.tick()` `3008,04 ms`, `set_instruments` `0,00 ms`; `Library::create`/`activate`/`load_state` restano sul filo principale perché molti plug-in VST3/VST2/CLAP lo richiedono per COM/AppKit/UI).
  - **6a difetto reale corretto:** `make_instrument` e `make_effect` chiamavano `warm_up()` **prima** di `made.host()` (`Hosted::new`), che poi bloccava l'interfaccia in `plugin.lock()` annullando il limite `WARMS_UP = 2 s` (`2505,23 ms` su warm-up finto da `2,5 s`, infinito se il primo `process()` si blocca). Ora `Hosted` viene costruito prima di `warm_up()` in `create_with`, `prepare_effect_mode` e `prepare_preset` (`2005,11 ms`).
  - **6b / 6c misure da fermo:** `ML Analog x2` (`-217,4 dB` → primo blocco e 40 blocchi dopo swap **`-240,0 dB`**, salto `0`), VST3 finti (`-106,0 dB` → **`-129,8 dB`**), pattern in pausa (`-91,2 dB`), `Transport` live (`-71,6 dB` → **`-240,0 dB`**). Con plug-in finti e `ML Analog` **non si riproduce alcun glitch dagli altri strumenti**; Ample Guitar M Lite e Triaz Player non sono presenti e non sono stati scaricati.
- **2 (`90cdbf29`, `crates/os-app/src/playlist.rs`, `language_production.tsv`, `language_russian.tsv`):** aggiunte `Cmd::ClipMoveOwnTrack` (`"Move to its own track"`) e `Cmd::ClipAttachToTrack` (`"Attach to clip track"`) mutuamente esclusive sul menu delle clip di automazione, ciascuna in un solo Annulla (`snapshot_as` salva già `automation_views`, `automation_owners` e `independent_automation`). `Alt+trascina` lasciato invariato (copia). Barra del titolo della curva trascinabile in tutta la sua larghezza (`clip_menu_hit` falso per `PickKind::Automation`, `y >= g.body(&clip).y` prima di `PointSelect`/`PointPaint`, `g.body(&c).contains(x, y)` prima di `point_near`). Prova `overlaid_automation_title_drag_and_menu_move_attach_single_undo` prima rossa poi verde (`1/1`, incluse `Draw`, `Paint` e `Select` Studio).
- **2b (`daeaff36`, `crates/os-app/src/new_tracks.rs`, `language_production.tsv`, `language_russian.tsv`):** nessun `+` tra le testate; aggiunta la scheda `Kind::Empty` (`"Empty track"`, `Picture::Folder`) nella finestra **New track**, senza aggiungere canali né insert mixer, con un solo Annulla. Prova `new_track_sheet_includes_empty_track_with_single_undo` prima rossa poi verde (`new_tracks::tests` `22/22`); screenshot `risultati/new-track-2b/start.png`.
- **Verifiche finali (su `daeaff36`):** suite intera `os-app` **`3023/3176` passate, `0` fallite** (134 s); `controlla-altri.sh` con `--lib --bins --tests`: Windows **`esito 0`**, Linux **`esito 0`**.

## 84. Primo sample: tempo e tonalità; fotogramma "Loading"; prove vere di keep_awake (30/12/2026, ramo `lavoro/01-3`)

- **6d (`39cd437c`, `crates/os-app/src/app.rs`, `new_tracks.rs`):** prima di ospitare un plug-in esterno lento sul filo principale, `App::tick` imposta `state.message`/`hint` a `"Loading <nome>…"` e aspetta che `paint_region` abbia disegnato quel fotogramma (flag `slow_load_frame_drawn`); solo al tick dopo chiama `plugins.create()`. `frame_info` mostra il messaggio anche se sotto il mouse c'è un suggerimento. Prova `slow_plugin_shows_loading_frame_before_blocking_on_the_main_thread` prima rossa (mancava `…` e il secondo tick bloccava 300 ms), poi verde; aggiornata `slow_instrument_add_measures_ui_stall_and_stopped_silence` a dipingere tra i due tick (`1/1`).
- **6f (`f0c3799a`, `keep_awake.rs`):** il test Linux `hanging_portal_drop_returns_fast_and_times_out` usa `PlatformHold`, `released()` e `bounded_within()` (stessa gara di `bounded`, limite accorciato a 60 ms per la prova; `PORTAL_TIMEOUT` resta 10 s). Anche `rapid_open_close_drops_every_hold_without_blocking` usa `PlatformHold`/`released` veri. Su Mac restano `mac_assertion_is_visible_in_pmset_and_clears_on_drop` e `dropped_sender_stops_released_wait_within_one_second`; `keep_awake` `2/2` su Mac, compilazione Linux verificata.
- **`prova-interrotta.md`:** `strumenti/motore.sh` ora salva l'uscita intera non filtrata in `risultati/motore-<pacchetto>.log` (o `$MOTORE_LOG`) e stampa ancora il riassunto filtrato. 20 giri di `os-session` (15 normali, 5 con 4 processi `yes` in carico): **20/20 verdi**, `276 passed, 0 failed, 19 ignored`, nessun `overflowed its stack`, `panic in a destructor`, `SIGABRT`/`signal: 6`, `pthread`, `free()`, `double free`, `corrupted` o `FAILED`. Log interi in `risultati/interrotta-os-session/giro-01..20.log` e `sommario.txt`; il difetto raro non è riprodotto, nessuna correzione.
- **Primo sample (`1d6f978a`, `f6095b29`, `crates/os-app/src/loop_fit.rs`, `history.rs`, `app.rs`, `playlist.rs`, `playlist_tracks/drops.rs`, `typein*.rs`, `harmony.rs`, `prefs.rs`, `views/settings.rs`, traduzioni):**
  - `1d6f978a`: il risolutore del primo loop considera tutti i candidati corroborati dell'orecchio e sceglie l'ottava più vicina a 120 BPM quando MiniBPM/detected_beats dicono metà (140 vs 70 sul loop di batteria); `first_loop_resolver_handles_tempos_names_keys_drums_and_oneshots` verde.
  - `f6095b29`: preferenza `FIRST_LOOP_SETS_SONG` (chiave `first_loop_sets_song`, etichetta "First loop sets song tempo and key", accesa di partenza in produzione, in `Settings > General > Samples and bouncing` accanto alle opzioni dei sample) + `State::first_loop` (`FirstLoopState`: `armed`, `start_tempo`, `start_harmony`, `pending`). `FirstLoopState::new` in `App::new`/`start_builtin_project`, `Default` in `leave_project` (quindi escluso in `open`). `disarm()` su cambi utente di tempo (`set_tempo_with`, `typein::set_tempo_now`, `typein_ui::set_tempo_in`) e tonalità (`harmony::set_song_key`, cambio diretto di `harmony::run`), più confronto con `start_tempo`/`start_harmony` e controllo materiale (note, mappa tempo, warp/vocal edits, canali con `stretch_time`, registrazioni in corso). `loop_fit::placing` e `add_audio_clip` rimandano al nuovo percorso quando `first_loop_takes_song`: la clip si posa subito non stirata; un filo `first-loop` carica e chiama `resolve_first_loop`. `App::tick` (`first_loop_tick`) raccoglie il risultato, aspetta se `transport.playing()`, annulla se l'utente ha toccato tempo/tonalità o la storia è cambiata, fonde in un solo Annulla con `history::amend_step` (`Snap::Steps`), aggiorna la lunghezza della clip sul nuovo tempo senza toccare il suono/stretch e mostra il messaggio corto (`FirstLoop::summary`, es. `"92 BPM, D# minor"`). Ingressi collegati: Playlist (`drop_audio_clip`/`add_audio_clip`), Channel Rack (`sample_to_channel`), New track > Audio file (`new_tracks::file` -> `drop_audio_clip`), Browser (`browser_drop` -> stesse funzioni), Finder (`drop_file` -> stesse funzioni), header (`drops::run`).
  - Prove nuove in `loop_fit.rs`: `first_loop_sets_tempo_and_key_without_stretching_and_is_one_undo` (87/92/140 BPM, nome giusto/sbagliato/nessuno, undo/redo, lunghezza sulla griglia, nessuno stretch), `first_loop_ignores_oneshots_names_wrong_names_and_second_loops`, `first_loop_never_overrides_a_tempo_or_key_the_user_chose`, `first_loop_waits_while_playing_and_does_not_run_in_an_opened_project`, `first_loop_works_from_channel_rack_and_new_track_audio_file`; `loop_fit` `19/19`, `prefs::tests::sample_and_display_scaling_settings` `1/1`.
- **Suite e controlli:** `os-app` suite intera **`3028/3181` passate, `0` fallite** (136 s).

## 85. Modalità Logic (skin Studio): Play semplice e scorciatoie Logic Pro 13.0 (30/12/2026, ramo `lavoro/01-3`)

- **Ricerca/confronto:** creato `docs/development/modalita-logic-confronto.md` (tabella per area con fonti Apple *Logic Pro User Guide for Mac* 13.0 + release notes, passi, atteso Logic Pro 13.0, effettivo AQUILA, gravità, prova, stato). Logic Pro 13.0 (build 7801, macOS 27.4) provato in sessione isolata (`CFFIXED_USER_HOME` temporaneo poi rimosso): vista «Create New Track», traccia Audio 1, `C` → Cycle acceso e area gialla nel righello, `X` → Mixer con viste `Single/Tracks/All` e filtri di tipo canale. Evidenza in `../risultati/modalita-logic/logic-pro-13/` e `../risultati/modalita-logic/prima/` (schermate AQUILA Studio/Console). *Non esiste un'opzione chiamata «Logic»: la modalità Logic di AQUILA è la skin/comportamento **Studio** (`Design::Lemon`, `state.studio`), salvata in `aquila-design.txt`, scelta in Aspetto/Tema ▸ Skin o con `--design studio|console`; la standard è Console (`Design::Citrus`).* Il documento elenca quali rami funzionali cambiano in Studio e quali sono solo visivi.
- **Correzione 1 — Play semplice (`crates/os-app/src/record.rs`, `prefs.rs`):** in Studio SONG `play_counted_if_armed` non fa più il conteggio di 1–2 battute su Play semplice senza Record armato (come in Logic Pro): parte subito. Il conteggio resta sulla registrazione armata e su una nuova preferenza esplicita `REC_PLAIN_PLAY_COUNT_IN` («Count in on plain Play», chiave `rec_plain_play_count_in`, default spento) in Settings ▸ Recording (`CHECKS`). Migrazione: finché la chiave non è scritta, il valore segue il vecchio `rec_precount` (`plain_play_count_in(count_in, stored)`; i profili con Count-in acceso mantengono il conteggio; Console invariata). Prove: `studio_plain_play_starts_at_once_unless_count_in_on_plain_play_is_chosen` **prima rossa** col vecchio codice («no count-in on plain Play when the preference is off») e **verde** dopo; `studio_song_mode_counts_in_on_plain_play_without_arming_or_metronome` aggiornata a scegliere la preferenza (`with_plain_play_count_in` con lock e ripristino); `plain_play_count_in_follows_count_in_until_chosen` verde. Traduzioni: etichetta in `language_functions.rs` (FR/ES/DE/PT/IT) e `language_russian.tsv`. Guide EN/FR aggiornate (vecchia frase «Play counts in… in Studio Song» sostituita; bullet scorciatoie Studio), `packaging/changelog.json` nuova sezione in cima.
- **Correzione 2 — scorciatoie Logic Pro 13.0 in Studio (`crates/os-app/src/app.rs::key`):** solo con `studio_skin()` e tastiera per note non attiva: `K` = Toggle Metronome Click, `Shift+K` = Toggle Count-in (`RecOpt(Opt::Precount)`), `X` = Show/Hide Mixer. Ctrl+M/Ctrl+P/F9 restano; in Console quei tasti non fanno nulla (come prima). Prova `studio_mode_takes_logic_pro_defaults_for_metronome_count_in_and_mixer` **prima rossa** («K toggles the metronome click…» falliva: left false right false) e **verde** dopo, con verifica che in Console K/X restino inerti.
- **Non fatto / prossimo:** restano differenze aperte documentate nella tabella: `C` (ciclo in Logic, qui Slice), `P`/`B`/`T` (viste/menu in Logic, qui strumenti FL), `Return` (Go to Beginning in Logic, qui massimizza editor), menu di Studio che nasconde le voci inutilizzabili invece di ingrigirle (`views/menus.rs:705`), Tool menu unico/Command-click, Auto Punch audio, take folder Option-F/disclosure, viste e filtri del Mixer (non catturati da `--screenshot --view mixer|piano` con progetto in questo giro), Sends on Faders, modalità automazione, backup prima di operazioni rischiose. Nessuna modifica visiva; grafica originale intatta.
- **Prove eseguite:** le quattro prove mirate verdi; suite intera `os-app` e controlli Windows/Linux **non rifatti** dopo queste modifiche (vedi diario).

## 86. Profili di tastiera Logic Pro / FL Studio e confronto visivo (31/12/2026, ramo `lavoro/01-3`)

- **FL Studio 2026.2 provato direttamente** (Image-Line, `/Applications/FL Studio 2026.app`, build `26.2.0.5708`, macOS 27.4, sessione isolata con `CFFIXED_USER_HOME`/`HOME` temporanei, modalità trial, progetto nuovo predefinito non salvato, interfaccia inglese, finestra 1710×1009 punti): la richiesta di approvazione Computer Use è stata mostrata all'owner ed è stata concessa; l'istanza isolata (PID 46899) è stata chiusa e la home temporanea rimossa, nessun'altra istanza era in esecuzione. **Osservazione diretta chiave:** con *Typing keyboard to piano* attiva (stato iniziale) i tasti semplici `C`, `L`, `T` suonano note (barra di stato «Note off: E4 / velocity: 100») e non cambiano strumento; disattivata la voce con `Options > Typing keyboard to piano` (azione accessibilità; Cmd+T/Ctrl+T sintetici non arrivavano a FL), si è verificato: `L` passa PAT→SONG→PAT; `P` seleziona Draw e un clic in Playlist crea un clip Pattern 1; `B` seleziona Paint e un trascinamento dipinge più clip; `T` seleziona Mute e un clic attenua/muta un clip; `C` seleziona Slice e un trascinamento verticale divide il clip; `F7` apre il Piano Roll; nel Piano Roll `B/T/C/P` evidenziano rispettivamente pennello/mute/slice/matita e `P`+clic aggiunge una nota G5 con velocity. Evidenze in `../risultati/modalita-logic/giro-2/fl-studio-2026/` (18 file, da `00-finestra-iniziale-pattern.jpg` a `16-clip-intero-vs-slice-C.png`). Restano non verificati direttamente con input sintetico i modificatori (Ctrl/Cmd/Option/Shift), il routing/send e la registrazione nel progetto equivalente.
- **Ricerca FL:** manuale Image-Line 2026/2026.2 (`basics_shortcuts.htm`, `playlist.htm`, `pianoroll.htm`, `channelrack.htm`, `mixer.htm`, `basics_workflow.htm`, `basics_new.htm`), note di versione (2026 il 7 luglio, 2026.2 il 1° dicembre), URL e limiti in `docs/development/modalita-logic-confronto.md`. `--screenshot --view mixer|piano` ora funziona; causa: caricamento/layout e in Studio `dock::settle` che ricava l'editor da `studio_editor`; `shell.rs` riapplica vista e `studio_editor` prima del primo disegno.
- **Profili di tastiera indipendenti dalla grafica** (`shortcuts.rs`, `app.rs`, `playlist.rs`, `piano.rs`, `piano_tools.rs`, `views/playlist*.rs`, `views/piano*.rs`, `views/dialog.rs`, `dialog.rs`): nuova preferenza `shortcut_profile` (`PROFILE`: «Logic Pro» default / «FL Studio») nel dialogo `Manage shortcuts` (Settings > General > Input > Manage shortcuts). Il profilo è salvato in `settings.txt`, non nel progetto né nella skin; `App::logic_keys()`/`State::logic_keys()` = Studio **e** profilo Logic Pro. Profilo Logic (default Studio): C ciclo, P Piano Roll, B Browser, T menu strumenti della vista attiva, K metronomo, Shift+K count-in, X Mixer; strumenti su A/F/V/M; profilo FL Studio: C/P/B/T restano Slice/Draw/Paint/Mute, F5–F9, Ctrl+M, Ctrl+P, L Pattern/Song; Console ignora il profilo e resta classica. Conflitto risolto: nel profilo FL `Ctrl+P` in Playlist non è più Performance mode ma arriva al count-in (la voce Performance mode resta nel menu); nel profilo Logic/Console resta Ctrl+P. Le mappature personalizzate `command_key_*` restano intatte in entrambi i profili; «Reset all» riporta a Logic Pro. Tooltip e voci di menu degli strumenti mostrano i tasti effettivi del profilo. `App::shortcuts_closed` aggiorna `state.shortcut_profile` dopo Apply.
- **Correzione visiva confermata — centraggio Piano Roll:** in Studio il Piano Roll usava un'altezza presunta di 700 px (`self.piano_grid.map_or(700., |g| g.h)`) invece della griglia reale del pannello dock, lasciando le note fuori vista all'apertura con P. Ora `views::piano::grid_rect(s).h`; nello screenshot la stessa misura viene ricalcolata dopo il primo fotogramma. Prova `studio_piano_roll_centers_the_channel_notes_in_the_docked_grid`: **rossa col vecchio codice (sinistra 793, destra 1007)**, **verde** dopo. Schermate prima/dopo per Studio/Console, Mixer/Piano Roll/Playlist, finestra 1920×1080 e 1280×800 a scala 1 e 1,5 in `../risultati/modalita-logic/giro-2/{prima,dopo}/`; progetto di prova originale `../risultati/modalita-logic/giro-2/progetto-prova.lmn` generato da `write_giro2_fixture_project` (`strumenti/confronto/r1.lmn` + pattern batteria/melodia con 12+8 note, durate 24–168 tick, velocity 58–120, 4 istanze e mandata al bus 4).
- **Prove:** mirate verdi: `studio_mode_takes_logic_pro_defaults_for_metronome_count_in_and_mixer`, `studio_c_toggles_the_cycle_loop_and_keeps_its_limits`, `studio_p_toggles_the_piano_roll_and_second_press_restores_the_previous_view`, `studio_b_toggles_the_browser_without_losing_the_view_or_search_focus`, `studio_t_opens_the_editor_tool_menu_keyboard_mouse_esc_and_second_press`, `studio_tool_letters_move_to_a_f_v_m_and_console_keeps_p_b_c_t`, `studio_logic_keys_respect_modifiers_repeat_text_fields_and_settings`, `studio_fl_profile_keeps_fl_tools_and_classic_commands_without_changing_console`, `the_keyboard_profile_box_selects_logic_or_fl_and_is_applied_with_the_shortcuts`, `studio_piano_roll_centers_the_channel_notes_in_the_docked_grid`. Le sei prove Logic sono risultate rosse disabilitando temporaneamente le guardie e verdi dopo; la prova FL è fallita prima della correzione di Ctrl+P. **Suite intera `os-app`: 3052 passate, 0 fallite di 3205 (122 s)**; un primo giro aveva fallito la prova di centraggio per binario di prova rimasto dal run rosso e `feeder_rechecks_deficit_without_spinning_on_pause_or_end` (passata da sola e nel run finale). Nessun test Windows/Linux rifatto in questo giro.
- **Documentazione:** `docs/development/modalita-logic-confronto.md` esteso (colonne FL Studio 2026.2 e Scelta AQUILA in tabella, ricerca FL con link e limiti video, risultati diretti, profili, confronto visivo); guide EN/FR (paragrafo scorciatoie Studio sostituito), traduzioni `language_functions.rs` + `language_russian.tsv` («Shortcut profile», «Tools are in the Playlist and Piano Roll»), `packaging/changelog.json` nuova sezione in cima. **Prossime priorità:** viste/filtri Mixer e Sends on Faders, chiarezza legame istanza↔pattern, gesti Piano Roll/Playlist, Time Quantize non distruttivo, verifica diretta dei modificatori FL (Ctrl/Cmd/Option/Shift) e del routing in un progetto equivalente. Nessun push/tag/release.

## 87. Audit del giro 2: conflitti residui nel Piano Roll, etichette, screenshot e test (31/12/2026, ramo `lavoro/01-3`)

- **Conflitto reale corretto — K/Shift+K nel Piano Roll col profilo Logic Pro:** `piano_tools::key` cambiava canale su `K` (con tastiera per note spenta) e `Shift+K` prima del ramo globale, quindi `K` (metronomo) e `Shift+K` (count-in) non funzionavano col Piano Roll attivo. Ora quei due rami sono disattivati con `app.logic_keys()`: nel profilo Logic Pro K/Shift+K arrivano a metronomo/count-in e il cambio canale resta su G/H/J e Ctrl+K; nel profilo FL Studio e in Console K/Shift+K continuano a cambiare canale. Prova `studio_logic_k_and_count_in_win_in_the_piano_roll_over_channel_cycling`: **rossa col vecchio codice** (`K toggles the metronome with the Piano Roll focused`), verde dopo; verifica anche G e il profilo FL.
- **Etichette del sottomenu «Draw mode» (Piano Roll ▸ Opzioni):** usava `s.studio` invece di `s.logic_keys()`, mostrando A/F/V/M anche col profilo FL; ora segue il profilo (test esteso in `studio_fl_profile_keeps_fl_tools_and_classic_commands_without_changing_console` con P/C/T e A/V/M).
- **`--screenshot` senza effetti sul profilo utente:** la selezione temporanea di `studio_editor` viene ripristinata dopo il primo fotogramma, così catturare una vista non cambia l’editor salvato per il prossimo avvio normale.
- **Test di trasporto instabile:** `feeder_rechecks_deficit_without_spinning_on_pause_or_end` dipendeva dallo stato globale del monitor d’ingresso condiviso con altri test paralleli; ora drena la coda fino alla soglia pubblicata prima dell’assert (nessuna modifica al codice di trasporto). Il test passa da solo e in suite.
- **Verifiche:** prove mirate verdi (`studio_logic_k_and_count_in…`, `studio_fl_profile…`, `studio_piano_roll_centers…`, `alt_arrows_rotate_mute_and_select`); **suite intera `os-app`: 3054 passate, 0 fallite di 3207 (107 s)**. Revisione del diff di `c40a69e1` e `cf2ba686`; nessun’altra occorrenza di tasti strumento dipendenti da `s.studio` nei percorsi Studio (l’Arranger è una finestra modale separata con gestione tasti e etichette proprie). Restano aperti i punti del §86. Nessun push.

## 88. Audit post-DeepSeek: precedenza scorciatoie Studio, Load sample, Ctrl+Shift+P, traduzioni KO/JA/ZH, Windows/Linux (31/12/2026, ramo `lavoro/01-3`)

- **Precedenza di `studio_logic_key` (`87016baf`, `app.rs`):** spostato dopo `menu_keys::key`, `remote::is_open`, `browser_key`, `playlist.edit`, `warp::key_input`, `vocal::key_input`, `harmony::typed::key`, `input_bindings::key` e `shortcuts::assigned_letter`, così le scorciatoie personalizzate su `C/P/B/T` e i campi/dialoghi attivi (inclusa la finestra Remote link) vincono sempre. Un helper `close_studio_tool_menu_key` prima di `menu_keys::key` permette ancora al secondo `T` di chiudere il menu strumenti aperto da `T` (salvo binding personalizzato su `T`). In `playlist.rs:10923`, nel profilo FL `!app.fl_keys()` è diventato `!(app.fl_keys() && !shift)` così `Ctrl+Shift+P` mantiene Performance mode mentre `Ctrl+P` resta count-in. Prove `studio_logic_keys_yield_to_custom_shortcuts_and_remote_dialog` e `studio_fl_profile_keeps_fl_tools_and_classic_commands_without_changing_console` prima rosse poi verdi.
- **`Load sample…` nel Channel Rack (`9d572a60`, `rack.rs`, `loop_fit.rs`):** collegato `crate::loop_fit::after_channel_placement` anche in `rack::sample_chosen` e aggiunto `plugins::resolve_sample` in `start_first_loop` per i percorsi relativi della cartella dati. Prova `first_loop_works_from_channel_rack_load_sample_dialog` prima rossa poi verde (1 Annulla rimuove sample, tempo e tonalità).
- **Traduzioni KO/JA/ZH (`f1a17c87`, `language_production.tsv`, `language_functions.rs`, `language.rs`):** spostati `"Count in on plain Play"`, `"Shortcut profile"` e `"Tools are in the Playlist and Piano Roll"` in `language_production.tsv` (tutte le 8 lingue `FR..ZH`, rimossi i duplicati da `language_functions.rs`; russo già presente in `language_russian.tsv`) con verifica in `formatted_messages_match_translated_templates` (`1..=9`).
- **Documentazione (`0be2c303`, `docs/development/modalita-logic-confronto.md`):** riallineato `## Prossime differenze da affrontare` togliendo `C/P/B/T` e `--screenshot --view mixer|piano` già risolti nel giro 2.
- **Verifiche finali su `0be2c303`:** mirate `18/18` verdi; suite intera `os-app` **`3056/3209` passate, `0` fallite** (99 s); **Windows `--lib --bins --tests`: `esito 0`**; **Linux `--lib --bins --tests`: `esito 0`**. Nessun push, tag, release, installazione o commento su GitHub.

## 89. Automazione Trim, chiarezza Piano Roll Studio, viste/Sends on Faders Mixer Studio, avviso macOS plugin inclusi e doc §10 (31/12/2026, ramo `lavoro/01-3`)

- **Modalità Trim (`275852f6`, `smart_recording.rs`, `record.rs`, `recording_merge.rs`):** aggiunta terza modalità `Mode::Trim` sotto Record ▸ Automation recording ▸ Automation mode con etichetta esatta `"Trim"` (preferenza salvata `automation_record_trim`, default `false`). Applica la differenza in dB tramite `os_engine::laws::fader_gain`/`fader_of_gain` (e `channel_gain`/inversa per `ChannelVolume`), o lineare sugli altri controlli, preservando la forma del layer sottostante, clampando in `[0.0, 1.0]`, lasciando invariato il resto e annullando il passaggio in un solo passo Undo. Prima rosso (`0.906` vs `0.803`), poi verde: `recording_merge` `8/8`, `smart_recording` `14/14`.
- **Piano Roll Studio (`e7f9f97d`, `views/playlist.rs`, `views/piano.rs`, `views/piano/studio.rs`):** `studio_region_color` reso `pub(super)` e usato da `views/piano.rs::pattern_colour` in Studio (così `Pattern N` senza colore proprio corrisponde al colore della Playlist); la fascia del righello aggiunge `(×N)` quando almeno 2 clip condividono lo stesso pattern; il tooltip del selettore canale segnala `"not a note channel"` su canali non di note (es. `AudioClip`). Prima rosso (`None` vs teal `0x328c80` e `"Pattern 1"`), poi verde `3/3`.
- **Mixer Studio (`094f4e28`, `mixer.rs`, `app.rs`, `views/mixer.rs`, `views/mixer/studio.rs`):** in Studio (sia Clean Modern sia Studio strips), la barra aggiunge viste `Single / Tracks / All`, filtri `Audio / Inst / Bus` e toggle `Sends` (*Sends on Faders*): con `Sends` attivo i fader delle destinazioni raggiunte dalla traccia selezionata diventano ambra e modificano `send_levels` con `Drag::SendFader` e un solo Undo (`KnobId::Send`), lasciando intatto il volume del canale. Console invariata. Prima rosso, poi verde (`studio_mixer_scope_and_filters`, `studio_sends_on_faders_edits`, `the_strips_are_a_mixer_style`).
- **Menu Studio (UI-3) e avviso macOS plugin inclusi (`221edeb9`, `included.rs`, `project_plugins.rs`):** `views/menus.rs:705` lasciato **intenzionalmente invariato** perché `!works(menu, item)` nasconde solo i segnaposto non implementati della specifica FL (contratto `studio_menus_hold_only_what_works`); le voci reali momentaneamente indisponibili (`Redo`, `needs_file`, clipboard vuota) restano già grigie. In `included.rs` aggiunto `required_macos_in`/`missing_for_system` (nessun elenco cablato: legge `bundle.system` da `index.json` sui pack già filtrati da `included.rs`), usato da `project_plugins.rs` per mostrare `(requires macOS X.Y or later)`. Prima rosso (`None` vs `Some("14.2")`), poi verde in `os-session`.
- **Documentazione, traduzioni, changelog e ledger (`c4fc440f`):** completato step 5 di `compiti/automazione-trim.md`, aggiornati `language_production.tsv` e `language_russian.tsv` (zero duplicati sulle nuove chiavi, colonne validate `9`/`2`), `docs/user-guide.md`, `docs/user-guide-fr.md`, `packaging/changelog.json` (senza dichiarare corretto il rumore `6e`, non riprodotto), `docs/development/master-prompt-ledger.md` (§10) e `docs/development/modalita-logic-confronto.md`.
- **Verifiche finali su `c4fc440f`:** `os-session` `required_macos_in_reports_skipped_included_plugins` `1/1`; suite intera `os-app` **`3061/3214` passate, `0` fallite** (228 s); **Windows `--lib --bins --tests`: `esito 0`**; **Linux `--lib --bins --tests`: `esito 0`**.
- **Screenshot e installazione locale (`d633c55b`):** controllati gli screenshot Studio/Console (`../risultati/screenshot-01-3/`): a `1440×900` `Inst`, `Bus` e `Mandate` restavano tagliati fuori; in `d633c55b` stretto `Standard` a 92 pt, resi compatti `Attach/Mix/Console` e le pillole Studio, e spostato `Sends`/`Mandate` subito dopo `Single/Tracks/All` (ora visibili a `1920×1080` tutti e 7, a `1440×900` `Singola/Tracce/Tutti/Mandate/Audio/Inst`, zero sovrapposizioni a `1280×800`). Col sì esplicito dell'owner, **installata localmente come `2027.1.1.3`** in `/Applications/AQUILA.app` (`strumenti/installa-mia.sh`, backup `2027.1.1.2` in `/Users/ade/aqbuild/lavorazione/app-prima`): 79 plug-in, 788 MB, firma ok, `r6` e `r1` `diff -240.00`, suite `os-app` **`3061/3214` passate, `0` fallite** (225 s). Nessun push, tag, release o commento su GitHub.

## 90. Audit pre-pubblicazione e correzioni Sends on Faders, Trim, overflow Mixer e Missing plugins (31/12/2026, ramo `lavoro/01-3`)

- **`Sends on Faders` e filtri Mixer Studio (`d91deecd`, `mixer.rs`, `app.rs`, `views/mixer.rs`, `views/mixer/studio.rs`):** rotella, `GainField` (type-in) e clic destro ora agiscono su `KnobId::Send(src, t)` e non più sul volume; `fader_send_source` limita `Sends on Faders` a `Win::Mixer` (l'Ispettore Playlist resta sul volume); `send_target` esclude `Master` (`n == 0`); `locked_action` e `Drag::SendFader` controllano il blocco sulla traccia sorgente; aggiunto `smart_begin_host` sul press di `Drag::SendFader`; `fader_display` legge prima `s.params.playback` per seguire l'automazione live della mandata; il box dB di Clean Modern mostra il livello della mandata in ambra; le tracce non raggiunte sono attenuate (`(not routed)`); `docks.fixed` rispetta `track_visible_in_filter`; aggiunto il pulsante di overflow `▸` (`MHit::FilterOverflow` / `studio_filter_popup`) con riserva di 34 pt, presente anche con selezione multipla e a `1024×640` (screenshot `../risultati/screenshot-01-3/studio-mixer-*-v3.png`). Prove prima rosse poi verdi: `sends_on_faders_*` `3/3`, `studio_mixer_filter_bar_offers_overflow` `1/1`, `short_studio_mixer_has_no_overlapping_controls` `1/1`.
- **Automazione `Trim` (`237dcc9b`, `smart_recording.rs`, `recording_merge.rs`):** aggiunto `Smart::gesture_initial` (cancellato in `smart_close`) così ogni nuovo tocco usa il valore iniziale del *proprio* gesto invece di restare fermo al primo tocco della passata; `eval_layer` valuta ricorsivamente i layer `Trim` sovrapposti al punto medio dello span `mid` (mantenendo `held` sulla base pre-trim negli spazi vuoti); aggiunto `trim_seeds` per non appiattire segmenti oscillanti (`Wave/Pulse/Stairs`). Prove prima rosse (`0.2581` vs `0.6`) poi verdi: `recording_merge` `10/10`, `smart_recording` `14/14`.
- **Banner `Missing plugins` macOS e refuso FR (`ef350716`, `project_plugins.rs`, `docs/user-guide-fr.md`):** `self.missing.add_plugins` ora riceve i nomi formattati con `(requires macOS X.Y or later)` prima del troncamento a 6 voci; corretto il mojibake `"sÃ©parÃ©-clips"` → `"clips séparés"` in `docs/user-guide-fr.md`. Nota: `"Trim"` russo (`language_russian.tsv`) lasciato `"Обрезка"` perché condiviso con Auto Trim audio (`browser_preview.rs`).
- **Verifiche e reinstallazione locale su `ef350716`:** suite intera `os-app` **`3066/3219` passate, `0` fallite** (245 s e 111 s); **Windows `--lib --bins --tests`: `esito 0`**; **Linux `--lib --bins --tests`: `esito 0`**; reinstallata localmente **`AQUILA 2027.1.1.3`** in `/Applications/AQUILA.app` (17:57, 79 plug-in, 788 MB, firma ok, `r6` e `r1` `diff -240.00`). Nessun push, tag, release o commento su GitHub.

## 91. Nuovi plug-in vocali moderni e catene vocali di livello studio (31/12/2026, ramo `lavoro/vocal-chains-pro`)

- **Ramo separato da `lavoro/01-3` (`00cea826`):** `lavoro/01-3` resta pronta per la pubblicazione `2027.1.1.3` (nessun push, tag, release o reinstallazione di `/Applications/AQUILA.app` per questo ramo).
- **Stile moderno Apple/AQUILA (`plugins/aquila-fx/src/panel.rs` e `control.rs`):** aggiunti helper opt-in `Panel::modern`, `glass_well`, `modern_grid`, `modern_knob`/`modern_row` (anelli luminosi con manopola in alluminio anodizzato stratificata a cerchi, senza `fill_radial` rettangolare), `modern_choice`, `modern_switch`, `readout_badge`, `Trace` lock-free a `0.01 dB`, e scala `cents` (`" ct"`). I 8 plug-in precedenti restano intatti.
- **4 nuovi plug-in DSP originali GPL-3.0-or-later (`plugins/aquila-fx/src/`, wrapper `plugins/ml-{vocal-rider,air,breath,doubler}`):**
  1. **`ML Vocal Rider`** (`com.aquila.studio.ml-vocal-rider`, zero latenza): RMS stereo-linked, `Target`, `Max boost`/`Max cut`, `Floor` (non alza il rumore di stanza), `Speed` (`Slow/Med/Fast`), `Vocal` (`Lead/Smooth`), `Output`, `Mix`.
  2. **`ML Air`** (`com.aquila.studio.ml-air`, latenza 32 campioni allineata): shelf `10/16/20/40 kHz`, exciter armonico parallelo 4× oversampled, `Presence` 3,8 kHz, `Warmth` 180 Hz, `Smooth` dinamico 3,2–9,5 kHz.
  3. **`ML Breath`** (`com.aquila.studio.ml-breath`, look-ahead 4 ms): confronto energetico `100–950 Hz` vs `1,8–9,5 kHz`, conferma temporale anti-transiente, modalità `Breaths`/`Gentle`, `Listen` silenziato in export.
  4. **`ML Doubler`** (`com.aquila.studio.ml-doubler`): micro-pitch ADT a doppia testina finestrata Hann (zero LFO swoosh), `2/4 voices`, ritardi Haas asimmetrici, `Low cut`/`High cut`, `Dry`, `Mix`, `Output`.
- **Integrazione completa:** `Cargo.toml`, `Cargo.lock`, `crates/os-session/Cargo.toml`, `crates/os-session/src/plugins.rs` (`LINKED_EFFECTS`: 56 → 60), `tools/bundle-plugins/src/main.rs`, `assets/native-effects-groups.json`, `plugin_window/stock.rs`, `plugin_words.rs`, `plugin_artwork.rs` (+ 4 miniature 640 px), `help_links.rs`, `CREDITS.md`, `factory-presets/` generati da `presets.rs`, `docs/user-guide.md`, `docs/user-guide-fr.md`, `packaging/changelog.json`. Screenshot verificati in `../risultati/screenshot-vocal-plugins/`.
- **Catene vocali (`plugin_picker_vocals.rs`, `plugin_picker_more_chains.rs`, `plugin_picker_chains.rs`):** mantenuti intatti gli indici dei preferiti (`factory[0..7]`, `RECIPES`, `VOICES`) e i test bloccati (`travis scott`, `young thug`); aggiornate le catene vocali/podcast/rap/pop/R&B/country/reggaeton/afrobeats/whisper per usare `rider!`, `breath!`, `air!`, `doubler!`; aggiunto in coda a `BOOKS` il nuovo libro `PRO_VOCALS` con 8 catene **`Studio Lead`** (`Pop Radio Ready`, `Rap Crisp & Tight`, `R&B Velvet Silk`, `Trap Wide & Airy`, `Intimate Acoustic`, `Rock Forward Grit`, `Podcast Broadcast`, `Huge Wide Hook`). Priorità al nome esatto in `View::matches`; `a_voice_comes_out_of_every_vocal_chain` aggiornato a `mixer::visible_user_slot` (slot fisico 10 riservato all'EQ).
- **Verifiche:** `aquila-fx` **`56 passed; 0 failed`** (`4 ignored`); `os-session` **`277 passed; 0 failed`** (`19 ignored`); suite intera `os-app` **`3066/3220`** + fix `Related:` guida EN/FR con **`guide_catalog_links_images_and_stock_plugins` `1/1`** (**`3067/3220`, `0` falliti**); **Windows `--lib --bins --tests`: `esito 0`**; **Linux `--lib --bins --tests`: `esito 0`**.
- **Installazione locale `2027.1.1.4` (`60a80eda`, 18:33)** + **aggiornamento completo delle 57 catene vocali (`6b27095f`):** aggiornate anche `Vocal Chain – Modern` e `Vocal Chain – Clean` (`STARTER_MODERN`/`STARTER_CLEAN` agli indici `0` e `1`), le ultime 7 `RECIPES` (incluse *Trap – Triplet Hall* e *Trap – Airy Hall*, aggiornando i controlli per slot/EQ riservato in `a_vocal_chain_takes_the_song_s_key` e `a_vocal_chain_sets_the_knobs_it_names`) e le ultime 9 `VOICES` (*Harmonies*, *Ad-Libs*, *Rock*, *Metal*, *Gospel*, *Jazz*, *Opera*, *House*, *Spoken Word*). Suite intera `os-app`: **`3067/3220`, `0` falliti**.
- **Sostituzione automatica della catena preset precedente (`app.rs`, `plugin_picker_chains.rs`, `browser.rs`):** `State::loaded_chains` traccia per insert gli `(slot, slot_identity)` dell'ultima catena preset caricata (sopravvive alla chiusura/riapertura del picker); `load_preset_chain` (usato solo da `choose` nel picker e dal drop `Item::EffectChains`) prepara prima la nuova catena e sostituisce solo gli slot ancora corrispondenti in un solo Undo (senza rimuovere plug-in messi a mano né toccare altre tracce); `load_into` resta append per `MCmd::SlotPaste`. Prove: `ml_gain_pastes_the_actual_db_and_reopens` `1/1`, `picking_another_preset_chain_replaces_the_previous_one` `1/1`, `effect_chains_picker_*` `3/3`, `batch_select` `1/1`.

## 92. Uscita `AQUILA 2027.1.1.5` (`6b41dfb9`, 01/01/2027)

- **Pubblicata:** [`aquila-v2027.1.1.5`](https://github.com/ajdohaxhia/AQUILA/releases/tag/aquila-v2027.1.1.5) alle `00:19` del `01/01/2027`, interamente su runner di GitHub (il Mac dell'owner non è stato collegato). `main`, `michael-lane` e il tag puntano a `6b41dfb907b1d5e4eafd69cda6066d820b98180d`.
- **Note di uscita (`c3e71a01`):** consolidate nella prima sezione di `packaging/changelog.json` tutte le novità da `29e666cd` a `9a11d3e6`, perché `aquila-release.yml` legge solo `sections[0]`.
- **Due fix per il CI sui tre sistemi:**
  1. **`85022de2` (`crates/os-app/src/views/mixer.rs`):** nella barra dei filtri dello Studio Mixer stretto il margine riservato al pulsante di overflow era `24 px` contro i `26 px` richiesti (`2 + 2 + 22`); portato a `28 px` così la freccia resta sempre visibile anche con i font Linux e Windows (`studio_mixer_filter_bar_offers_overflow_menu_when_narrow`).
  2. **`6b41dfb9` (`crates/os-app/src/new_tracks.rs`):** in `slow_instrument_add_measures_ui_stall_and_stopped_silence`, l'attesa fissa di `400 ms` dopo `note_off` scadeva prima che il thread audio di un runner macOS carico finisse di smorzare la nota; ora il test attende prima il suono e poi il decadimento sotto `-90 dB` per due rilevazioni consecutive (max `5 s`), lasciando invariata l'asserzione finale `< -90 dB`.
- **Verifica finale:** in locale `3/3` mirate, `os-app` `3068/3221` (`0` falliti), Windows e Linux `--tests` `esito 0`. Su GitHub: `CI` `53032148573` verde su Linux (`22:05`), Windows (`22:38`) e macOS (`00:15`); `AQUILA release` `53034233384` verde su tutti i 3 `Included plug-ins`, `Linux x86_64`, `Windows x86_64`, `macOS Apple silicon`, `macOS Intel` e `Publish` (`00:19`). Tutti e 6 i file (`linux-x86_64.tar.gz`, `macos-arm64.zip`, `macos-x86_64.zip`, `windows-x86_64-setup.exe`, `windows-x86_64.zip`, `SHA256SUMS.txt`) pubblicati e verificati.

## 93. Audit UI/UX profondo e rifiniture post-`2027.1.1.5` (`a973bbb6`, 01/01/2027, solo locale)

- **Stato:** commit locali su `lavoro/vocal-chains-pro` (`59001a5b`, `a973bbb6`; nessun push, tag o reinstallazione di `/Applications/AQUILA.app`). README EN/IT aggiornati in `e633c5ef` (già pushati su `main` e `michael-lane`).
- **Screenshot ispezionati:** Studio, Console, `960×700`, `150% DPI`, tutte le pagine di Impostazioni, Guida utente, menu e tema chiaro `Moss Light` (profilo temporaneo isolato con `OPENSTUDIO_USER_DIR`).
- **Fix principali (`a973bbb6`):**
  1. **Menu Console non inglese (`views/menus.rs`, `toolbar.rs`, `vintage_toolbar.rs`):** evita `Font::condensed(18, 3)` (illeggibile); scala la dimensione naturale prima di condensare.
  2. **Orologio Studio stretto (`views/control_bar.rs`):** scala cifre e confina `BAR`/`STEP`/`TICK` (`BATTUTA`/`PASSO`/`TICK`) senza sovrapposizioni.
  3. **Welcome schermata vuota (`new_tracks.rs`):** visibile anche su larghezze strette con card ridimensionate e titolo centrato quando Dock/Mixer lasciano spazio.
  4. **Console su temi chiari (`views/mixer.rs`):** inchiostro crema chiaro sui pannelli smalto scuro fisso `Finish::Original` (`Master`, `Bus`, `PHONES OFF`, `MASTER ASSIST`, `Slot 1..10`, bottoni sezione `DRUM/INST/VOX/FX/BUS`); pulsante `"G"` in `views/rack.rs` passato a `t.text`.
  5. **Controlli segmentati Impostazioni Studio (`views/settings/studio.rs`):** opzione attiva evidenziata con `t.main()` e `ink_on(t.main())`.
  6. **Impostazioni → Plugin / Informazioni (`views/settings.rs`, `os-session/src/plugin_db.rs`):** colonna `Mostra` allargata (`38 → 48 px`), `Row::Buttons` adattato alle traduzioni (rispettando margine `8 px` di `InfoFooter`), `status_line()` esplicito quando non sono ancora state scansionate cartelle esterne, rimosso il secondo pulsante duplicato `Check for updates` in `Informazioni`.
  7. **Guida utente (`help/wiki.rs`):** sostituita `"Home"` (tradotta come `"Cartella personale"`/`"Dossier personnel"`) con `"Overview"` fuori dall'inglese.
  8. **Traduzioni e TSV (`starter_pack.rs`, `views/data_folder.rs`, `views/factory_folder.rs`, `views/settings.rs`, `views/rack.rs`, `language_*.tsv`):** tradotti Browser vuoto in Console, `Rename`/`Reset`/`Preferred format`, pagina `Menu`/`Visibilità` e segnaposto `search_field`, colori/condivisione tema e `Global pitch`/`Advanced fill`; corretti 2 mojibake `â€¦` in italiano e rimosse 2 righe duplicate `Setlist` in `language_production.tsv` e `language_russian.tsv`.
- **Fix anno 2027 (`59001a5b`):** `project_files.rs` e `project_files_ui.rs` usavano `2026-12-31 23:59` fisso; passati a `Local::now() + 10 min`.
- **Prove:** `os-app` **`3068/3221`, `0` falliti** (106 s); `os-session plugin_db` **`16/16`**. **Non ancora eseguiti:** controllo tipi Windows/Linux su `a973bbb6`. **Spazio SSD:** `/Volumes/SanDisk EXTREME SSD` ha solo `~2,3 GB` liberi.

## 94. Rifinitura Studio in stile Logic Pro (01/01/2027, solo locale)

- **Canzone demo popolata (`shots` 1.5× Retina):** ispezionate `readme-song`, `readme-mixer`, `readme-piano`, `readme-steps`, `readme-chains` e `readme-immersive` prima e dopo la passata.
- **Miglioramenti (`views/mixer/studio.rs`, `views/browser/studio.rs`, `views/pane.rs`, `views/control_bar.rs`, `views/inspector.rs`, `views/piano/studio.rs`, `plugin_picker_studio.rs`, `immersive.rs`):**
  1. **Send pill stile Logic Pro:** track incassato, barra di riempimento inline proporzionale al livello (clipped nei bordi arrotondati), padding pulito del testo e anello mini-knob rientrato (`b.right() - 8.5`).
  2. **Coerenza tema e temi chiari:** `slot()` usa `t.main()` + `ink_on` al posto del blu fisso `brand::MAIN`; ombre ridotte su palette chiare in `slot`, `key`, `pane::face`, `pane::tick` e `control_bar::plate`; pulsante cuffie sul Master coerente e acceso quando `s.headphones.on`; contrasto attivo `FX` e icone Browser adattato alla luminanza; etichette vuote dell'Inspector più leggibili.
  3. **Plugin Picker (`Catene di effetti`):** icone vettoriali e colori distinti per `Vocal Rider`, `Breath`, `Denoise`, `De-Esser`, `Air`, `Doubler`, `Limiter`, `Gate` e `Clipper`, più separatore sottile sopra `Hidden`/`Nascosti`.
  4. **Micro-rifiniture:** playhead ruler più snello (`pane::playhead_tab`), padding aggiuntivo su `Velocità` nel Piano roll (`views/piano/studio.rs`), e traduzione + allargamento a `76 px` dello slider `Size`/`Dimensione` e `Height`/`Altezza` in `immersive.rs`.
- **Verifiche finali:** `os-app` **`3068/3221`, `0` falliti** (`120s`); **Windows `--lib --bins --tests`: `esito 0`**; **Linux `--lib --bins --tests`: `esito 0`**. Spazio SSD risalito a `~97 GB` liberi.

## 95. Fix sovrapposizione striscia `Master` nel Mixer Studio agganciato (01/01/2027, solo locale)

- **Causa (`crates/os-app/src/views/mixer.rs`):** con il Mixer Studio (`logic == true`) ad altezza ridotta ma sopra la soglia `logic_compact` (es. `readme-mixer.png`, `h = 380..420`), `n == 0` forzava `boxed_h = (room - 324.).clamp(69., 155.)` (`69 px`) e disegnava comunque `strip_curve` e `strip_inserts(0)` (o il meter di picco); poi `headphones_controls` usava `.min(low(LED_Y) - 95.)` e finiva sovrapposto ai box scuri vuoti e alla riga orizzontale della curva, con `MASTER` / `OFF` / `APRI` sopra gli slot vuoti.
- **Correzione:** introdotto `logic_master_has_inserts` (basato sullo spazio reale tra `curve.bottom() + 4.` e `low(LED_Y) - 6.` al netto di `10 px` + controlli `Master`). Quando non c'è spazio sufficiente per `69 px` di insert più cuffie e Master Assistant, la striscia `Master` omette curva e box/slot vuoti (e meter di picco) e centra verticalmente cuffie + Master Assistant nello spazio libero. Quando c'è spazio (`h >= 460..500`), `boxed_h` è comunque limitato a `logic_master_inserts_room` e i controlli restano sotto `meter.bottom() + 10.`. Chiuso anche il vuoto extra in modalità `short` (`below = y + 34.` invece di `46.`).
- **Prova prima rossa poi verde:** esteso `short_studio_mixer_has_no_overlapping_controls` con le altezze `380, 400, 460, 500` e con `TrackSlot(n, _)`, `Headphones`, `HeadphonesToggle`, `MasterAssistant`, `MasterAssistantToggle`: prima falliva (`Mix(TrackSlot(0, 1))` contro `Mix(MasterAssistantToggle)` a `h=380`); dopo la correzione passa su tutte le altezze. Verificati anche `studio_mixer_pan_and_power_clear_readout_at_all_heights` e `readme-mixer.png` rigenerato a `1.5×` Retina (`logic-audit-after/readme-mixer.png`).
- **Verifiche finali:** `os-app` **`3068/3221`, `0` falliti** (`117s`); **Windows `--lib --bins --tests`: `esito 0`**; **Linux `--lib --bins --tests`: `esito 0`**. Nota laterale lasciata invariata: `Tutti FX` in italiano riempie stretta la metà sinistra del pulsante sul Master.
