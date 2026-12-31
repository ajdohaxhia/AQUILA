# AQUILA Master Prompt — work ledger

Living ledger for `AQUILA_Master_Prompt.md` (§1–§10). Started on `lavoro/01-3` after `820356c3`.
Status words: **verified** (deterministic test green and inspected), **implemented** (code + focused test,
platform/manual checks pending), **open** (not started or known gap), **source finding** (read in code only).

| Section | Item | Status | Owning symbols / files | Test / evidence |
|---|---|---|---|---|
| §1 | Baselines, ledger, reproduce-before-fix | implemented | this file; `docs/development/master-prompt-ledger.md` | — |
| §2 | Comp keeps hearing the previous take (`REC_HEAR_PREVIOUS`, default on; explicit off preserved) | implemented (`6fca2685`) | `one_click.rs::monitor_replacement`, `replace_recording.rs::monitor`, `prefs.rs` | targeted tests in `one_click.rs` (see commit) |
| §2 | Recording starts playback starts a pass from stopped; arm without playing (`RecCmd::ArmToggle`) | implemented (`6fca2685`) | `record.rs::toggle_record`, `arm`, `arm_only`; `views/menus.rs` | `record.rs` tests; suite `os-app` pending since `820356c3` |
| §2 | Input selection never starts a take; reports real monitoring | implemented (`6fca2685`) | `mixer_recording.rs::set_mixer_input` | `recording_pickup` tests |
| §2 | Comp stack / replace matrix, flash + immediate audition of the captured take | partly implemented (`f197fc6d`): after a Comp pass the newest take lane clip is selected and the message names the lane ("Recorded <file> in Take N (selected)"); right-click offers Preview and Comping > Use entire take in comp; comp leader stays untouched | `comping.rs::recorded`, `one_click.rs::place_take` | `comping::unpack_comp...` checks the selected new take; `mixer_recording` 12/12, `one_click` 18/18, `comping::` 9/9 |
| §2 | Continuous loop cue "Hear last pass" (previous pass once, fallback to leader, bounded memory) | open | `comping.rs::recorded_passes`, `one_click_tick`, `loop_takes.rs` | — |
| §2 | Comp editing: drag-to-select phrase ranges / click-to-switch (Comp tool, verified existing), one-step undo/redo (existing), configurable short crossfades (setting `comp_crossfade_ms`, default 3 ms, Comping menu off/1/3/10/30 ms), Unpack take lanes to tracks (one undo step, refuses locked/frozen/recording), Flatten comp to new track (track menu → existing BounceNew with FX) | implemented (`f197fc6d`) | `comping.rs::{crossfade_ms,set_crossfade_ms,replace,unpack}`, `playlist.rs::{Cmd::CompUnpack,Cmd::CompCrossfade,clip_menu,track_menu}` | `comp_crossfade_length_is_configurable_and_can_be_off`, `unpack_comp_turns_take_lanes_into_tracks_and_undo_restores_the_comp`, `comping::` 9/9, `playlist_comp_tool...` 1/1 |
| §2 | Comp editing still open: boundary adjustment handles, A/B compare without stopping playback, one-click audition of the captured take, "Flash" overlay | open | `comping.rs`, `playlist.rs` | — |
| §2 | Bounded punch for audio with overlay removal on all exits; stack separate channel command | open | `replace_recording.rs`, `stack_recordings.rs`, `one_click.rs` | — |
| §2 | Session (phone/Live) audio loop path vs desktop recorder (`loop_takes.rs`, `track_rec.rs`) | open | `os-session/src/{track_rec,loop_takes}.rs` | source finding only |
| §3 | Transport/monitor/record state described by Remote snapshot (armed vs recording, real meter, take, punch unavailable) | in progress | `remote_web.rs::snapshot` | new tests |
| §3 | Transport state and monitor state unified | open | `record.rs`, `record_lead.rs`, `mixer_recording.rs`, `input_monitor.rs`, `transport.rs` | — |
| §3 | Plain Play immediate in Studio Song mode; explicit plain-play count-in pref; `play_counted_if_armed` audit | open | `record.rs::play_counted_if_armed` | — |
| §3 | Explicit Auto Punch region (visible in/out, pre-roll, optional post-roll), separate from cycle/selection/export ranges | open | `record.rs`, `one_click.rs` | — |
| §3 | Tempo map / meter map timing for punch and remote position; half-open ranges, rounding rule | in progress (remote bar/beat + song seconds via maps) | `os-model/src/timeline.rs`, `playlist.rs::markers` | new tests |
| §3 | Low-latency monitor: dry capture timeline preserved, monitor-only bypass reversible | open | `transport.rs::low_latency_monitoring`, `os-engine/src/engine/pdc.rs` | — |
| §3 | Multichannel/multi-input validation (1/2/4 inputs, stereo pairs, internal-only, mixed external/internal) and rollback | open | `mixer_recording.rs::prepare_mixer_take` | — |
| §3 | Grouped recording as one edit / coherent placement and history identity, late writer safety, fast Stop→Record | open | `one_click.rs::begin_mixer_group`, `replace_recording.rs::finish_replacement` | — |
| §4 | Vocal remote sliders map to real parameters (`VocalDest`, stable param ids, Compress/Tune/Denoise/Reverb/Delay); disabled with reasons; phone track selector; BPM through `App::set_tempo`; single `TuneAll` undo | implemented (`820356c3`) | `remote_web.rs`, `os-remote/src/assets.rs`, `history.rs::Snap::TuneAll` | `vocal_remote_controls_write_real_targets_preserve_unrelated_fields_and_read_back`, `vocal_remote_disables_missing_ambiguous_and_inactive_controls_with_reasons` (2/2 green after `TuneAll` rebuild) |
| §4 | One desired-state `record.arm` command (on/off/repeated), authoritative ack, never `mixer index − 1`; phone sends a single command | in progress | `remote_web.rs`, `assets.rs` | new tests |
| §4 | `record.undo_take` selective (refuse when newest step is not a recorded take; protect rename/failed takes/full ring) | in progress | `remote_web.rs`, `history.rs` names | new tests |
| §4 | `record.monitor` real (`recording_pickup::change`), `record.punch_in`/`punch_out`/`keep` explicitly unavailable with reason; `record.again` waits for file and starts one pass from the recorded start | in progress | `remote_web.rs`, `recording_pickup.rs::change`, `one_click.rs::AudioRec::start_tick` | new tests |
| §4 | Snapshot: real meter/level/peak/clipping, take label, transport state, armed vs recording, song seconds/position via tempo and meter maps, unavailable readings as null | in progress | `remote_web.rs::snapshot` | new tests |
| §4 | Permission refusal makes no project change; no network on audio callback | verified (existing os-remote tests) | `os-remote/src/lib.rs` | `os-remote` suite |
| §5 | Selection contract, editing gestures, snap, linked vs independent copies, attached vs traditional mixer parity, searchable actions/placeholders | open | `playlist.rs`, `playlist_tools.rs`, `clip_handles.rs`, `shortcuts.rs`, `views/playlist/studio.rs` | — |
| §6 | Browser preview → import → `loop_fit.rs` → warp → reopen; first loop tempo/key (done `1d6f978a`, `f6095b29`, `549e551b`), preview stop on transport | partly done | `loop_fit.rs`, `warp.rs`, `audio_edits.rs`, `browser_preview.rs` | `loop_fit` 19/19 |
| §6 | Pattern/Song/step/piano-roll instrument preservation; MIDI record across count-in/loop/punch; MIDI file import/export fidelity | open | `record.rs`, `smart_recording.rs`, `piano.rs`, `midi_file.rs`, `os-smf` | — |
| §6 | Arranger player drafts/chords/accompaniment preview vs committed regions | open | `arranger/drafts.rs` | — |
| §7 | Mixer signal flow (inserts, pre/post sends, aux, submix, master, cue, hardware out, sidechain duplicate guard, routing feedback) | open | `mixer.rs`, `quick_sidechain.rs`, `os-engine/src/engine{,/mixer_graph,/pdc}.rs`, `os-dsp/src/channel_strip.rs` | — |
| §7 | Automation modes Read/Off/Touch/Latch visibility and gesture boundaries | open | `smart_recording.rs`, `recording_merge.rs`, `automation_feedback.rs`, `params.rs` | — |
| §7 | Plugin lifecycle, opaque state, missing/unresponsive processors, latency compensation | open | `plugin_state_undo.rs`, `project_plugins.rs`, `plugin_rebuild.rs`, `plugin_window.rs` | — |
| §7 | Vocal/live tools, live-to-studio restore, honest unavailable models/jobs | open | `vocal_studio.rs`, `vocal_render.rs`, `vocal_comp.rs`, `live.rs`, `live_mics.rs`, `live_safety.rs`, `stage.rs` | — |
| §8 | Safe save / backup / recovery / project switch / pending write / old-song completion | open | `safe_save.rs`, `backup.rs`, `project_files.rs`, `data_folder.rs`, `missing.rs`, `history.rs`, `os-session/src/project_io.rs` | — |
| §8 | Ten-minute reminder and before-risk backups implemented and documented | open | `prefs.rs`, `backup.rs` | source finding only |
| §8 | Render consistency across playback/export paths; preview never replaces master | open | `app.rs`, `arranger/drafts.rs`, `rack.rs`, `export_form.rs`, `release.rs`, `track_render.rs` | — |
| §8 | Export verification: full mix, stems, groups, freeze/unfreeze, Release, cancel/fail mid-render | open | `export.rs`, `export_form.rs`, `export_safety.rs`, `group_export.rs`, `track_render.rs`, `release.rs` | — |
| §9 | Deterministic tagged-signal fixture (K/A/B/C) at 44.1/48 kHz, buffer sizes, irregular block | open | — | — |
| §9 | Broader suites (`os-engine`, `os-session`, `os-remote`, rt-audit, Windows/Linux checks) after `820356c3` | partly done | — | **os-app full suite on `4dd18f8f`: 3039 passed, 0 failed of 3192 (153 ignored/not run by the runner), 280 s**; `os-remote` 12/12. Windows/Linux `--lib --bins --tests` and rt-audit NOT rerun after `820356c3` (last green `549e551b`). |
| §10 | Docs/translations/changelog/HANDOFF for `6fca2685`, `820356c3`, `a37e99eb`, `f197fc6d`, Trim, Studio Mixer/Piano Roll, and macOS plugin notice | done (local commit on `lavoro/01-3`; release/HANDOFF §89 pending verification) | `crates/os-app/src/language_*.tsv`, `docs/user-guide*.md`, `packaging/changelog.json`, `../HANDOFF.md` | verified in doc pass |
| §10 | Final report in Italian for the artist | open | — | — |

## Session notes

- `820356c3` (remote vocal mapping) was interrupted before rebuilding; re-ran `strumenti/giro.sh vocal_remote_` on
  30/12 after resuming: rebuild OK, `2 passed; 0 failed` (`vocal_remote_controls...`, `vocal_remote_disables...`).
- `a37e99eb`: remote recording commands and real snapshot; 5 new tests green, `remote_` 18/18, `os-remote` 12/12.
- `f197fc6d`: comp selection/crossfade/unpack/flatten; `comping::` 9/9, `mixer_recording` 12/12, `one_click` 18/18,
  `vocal_comp` 3/3, `playlist_comp_tool` 1/1.
- `4dd18f8f`: the first full suite on this round exposed a stale `smart_recording::tests::instrument_lane_records_midi_and_roundtrips`
  (expected Record not to start playback with `Opt::StartsPlayback` on). The test now checks the effective preference
  (Record from stopped starts the pass; off keeps arm-then-Play); `smart_recording` 14/14; second full suite
  **3039 passed, 0 failed**.
- `master-prompt-ledger.md` is the resumable checklist; `DIARIO.md` in `../..` has the day-by-day state.
