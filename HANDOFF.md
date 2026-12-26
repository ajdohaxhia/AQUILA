# AQUILA — Handoff

Status as of 2026-12-25. This document covers what this project is, what was done, where everything lives, how to build and test it, and what is left. Sections 1–19 are the history in English; from section 20 on the notes are in Italian. **Start from section 0**, then section 31 for the latest work.

---

## 0. Da dove partire (stato al 2026-12-25)

- **Repo:** branch `michael-lane`, pubblicato su `ade` (github.com/ajdohaxhia/AQUILA) sia come `michael-lane` sia come `main`, sempre in avanzamento veloce. Il 25 dicembre 2026 sono entrati ML Studio 1.2, l'interfaccia nuova, le catene vocali, il mix immersivo e il meglio di SoundCraft (§31).
- **Fonti:** Lemon Studio (`upstream`) è unito fino a `6fae274b`. Il repo Dorfhaus di ML Studio non esiste più; i suoi progressi arrivano all'owner come zip e si uniscono. Nei conflitti si tengono le funzioni di entrambi; dove hanno costruito la stessa cosa resta quella di AQUILA.
- **Aspetto (owner):** livello Logic Pro, tutto in una finestra, disegno originale. Lo stile Studio è il predefinito; Console e gli aspetti di ML restano scelte in Settings > Appearance.
- **Ultima versione:** `2026.12.25.1`, 25 dicembre 2026, commit `b6302746`, quattro pacchetti. Prove verdi su Windows, Linux e macOS.
- **Prima di una release:** CI verde su Windows, Linux e macOS (lo step Test blocca la run), poi `gh workflow run aquila-release.yml -R ajdohaxhia/AQUILA --ref michael-lane -f version=AAAA.MM.GG.N -f publish=true` (§25.9). La CI parte da sola con i push su `main`. Per risparmiare un'ora i pacchetti si costruiscono mentre girano le prove: `gh workflow run ci.yml --ref <ramo> -f release_version=…`, poi `aquila-release.yml` con `-f expected_sha=<commit intero> -f after_ci=<numero delle prove>`; escono solo se quelle prove sono verdi.
- **Mac di GitHub:** spesso non ce ne sono di liberi. Dopo 15 minuti di attesa GitHub annulla il lavoro e la run risulta fallita, con tanto di avviso, anche se le prove non sono partite. Si richiede con `gh run rerun <numero> --failed`, oppure si chiede un altro tipo di Mac con `-f mac_runner=macos-15` (o `macos-26`).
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
