# AQ Suite design system — frozen API (Phase 0)

**Crate:** `aq-ui` (branch `aq/fase0-design`) · **Version:** design system v1.2 (visual-audit round 1 fixes) · **License:** GPL-3.0-or-later
**Shared drawing implementation:** `plugins/aquila-fx/src/aq_chrome.rs` (re-exported by `aquila-synths::aq_chrome` and
`aquila_fx::panel::aq_chrome`; `aquila-fx/src/panel.rs`'s `modern_*` widgets delegate to it).

**v1.1 changes (owner review, frozen-compatible additions):** `Visualizer::None` is now an automatic fallback (real
family meter/scope — no plugin can show an empty visualiser card); `AqLayout::with_dimmed_when(&[AqDimRule])`
conditional-control attenuation; `AqLayout::with_title`; two extra `AqTelemetry` readout slots (`set_extra_readout` /
`extra_readout`, runtime slots `readout::EXTRA_1/2`); `FrameInfo` reports `cards`, `visualizer`, `keyboard` and
`widgets`; rows pack symmetrically at every scale (1× reference measurement) and layouts fill the 20 px bottom margin
(Stacked fills with the visualiser, Split/Instrument stretch the control cards); `key_rects` clamps the range properly
(`36..=84` = 29 white + 20 black keys); the header accent underline is a continuous subtle hairline across x = 20..w−20
(no progress-bar look). AQ Tremolo is the reference custom visualiser (LFO shape + stereo traces + real phase
playheads, depth/rate, bypass dim).

**v1.2 changes (independent Visual Auditor Phase A, round 1):** **first open is clean and truthful** — `AqBinding::new`
rebases the host `IntParam` defaults (and the persisted raw state) to preset 0 before the audio side, host or editor can
see them, so audio, `binding.steps()`, `params.p[k].value()`, the saved state, the chrome name and `is_dirty()` agree
without any `apply_preset` call; `AqEditor::new` does the same for a uniquely owned `FxParams` and otherwise truthfully
marks a mismatching pre-shared object modified. **Right click on parameter controls** (knobs, choices, switches, menus,
diagnostics, HQ) now returns `false` and publishes a `Target` so `FxEditor` opens its real parameter menu; only a left
click edits or opens a choice popup. **Contrast:** new `TEXT_AXIS` token (`#9aa1ae`, 7.16:1 on `GLASS_TOP`, 7.49:1 on
`GLASS_BOTTOM`) for all dB/Hz/meter tick labels at 10 px, scope L/R legend 10 px bold, badge label/value 11/12 px,
chart/top-bar/card titles 11 px; WCAG AA palette test plus a rendered-pixel test. **HQ** cycles through every step
(1× → 2× → 4× → 1×) and `AqHeaderSpec::hq_label` shows the current value (`HQ 1×`, `HQ 2×`, `HQ 4×`) on a widened pill;
two-state HQ keeps `HQ`. **Chrome:** the header uses the 20 px side margin of the body grid at every size (compact no
longer 12 px).

This is the contract for all 91 AQ plugins. A plugin author writes **no chrome, preset, A/B, HQ, scale, keyboard or
hit-testing code**: they declare a parameter table, an `AqSpec` (via `aq_spec!`), a preset table and a layout, and
`AqEditor` draws and operates the whole window. **Do not edit `plugins/aq-ui/**`, `aquila-fx/src/aq_chrome.rs`,
`aquila-fx/src/panel.rs` or `lemon-small-fx` from a plugin worker** — those are shared files owned by the Design System
Owner; ask the lead for additions (the API is frozen; compatible additions only).

Contents: [1 Quick start](#1-quick-start) · [2 AqSpec](#2-aqspec) · [3 AqLayout](#3-aqlayout--templates) ·
[4 Presets](#4-presets) · [5 AqBinding & owner wiring](#5-aqbinding--owner-wiring) · [6 AqEditor](#6-aqeditor) ·
[7 AqTelemetry](#7-aqtelemetry) · [8 Custom draw hook](#8-custom-draw-hook-aqpaint) · [9 Palette](#9-palette--materials) ·
[10 Layout rules](#10-layout-rules) · [11 Scale](#11-window-scale) · [12 Screenshots](#12-screenshot-harness) ·
[13 DSP audit template](#13-dsp-audit-template) · [14 Tests](#14-tests) · [15 Existing ML panels](#15-existing-ml-panels) ·
[16 Limitations](#16-limitations--known-issues)

---

## 1. Quick start

A plugin module (e.g. `plugins/aq-tremolo/src/lib.rs`) declares its parameters and spec:

```rust
use aq_ui::control::{names, percent, switch};
use aq_ui::{AqLayout, AqSpec, Param, Visualizer, power};

pub const PARAMS: [Param; 9] = [
    percent("rate", "Rate", 0, 100, 35),
    percent("depth", "Depth", 0, 100, 60),
    names("shape", "Shape", &["Sine", "Triangle", "Square", "Saw"], 0),
    names("mode", "Mode", &["Normal", "Inverted"], 0),
    switch("sync", "Sync", false),
    percent("mix", "Mix", 0, 100, 100),
    switch("delta", "Delta", false),
    names("hq", "Oversampling", &["1×", "2×", "4×"], 0),
    power("bypass"),
];

pub const PRESETS: &[(&str, &[(&str, &str)])] = &[
    ("Slow Drift", &[("rate", "25"), ("depth", "40"), ("shape", "Sine")]),
    ("Square Chop", &[("rate", "55"), ("depth", "85"), ("shape", "Square"), ("sync", "On")]),
    // … 8–16 musical presets for FX; 20–40 for instruments (see §4)
];

pub const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Meter).with_columns(5);

aq_ui::aq_spec! {
    name: "AQ Tremolo",
    short: "Tremolo",
    about: "Rhythmic stereo tremolo with four shapes and tempo sync",
    category: "Modulation",
    family: Modulation,
    size: Compact,
    params: PARAMS,
    layout: LAYOUT,
    macros: &[],
    tabs: &[],
    hq: Some("hq"),
    power: Some("bypass"),
    keyboard: false,
    diagnostics: &[],
}
```

`aq_spec!` expands to two public items in the module:

```rust
pub const SPEC: lemon_small_fx::Spec;       // base description: settings, value texts, size, about
pub static AQ: aq_ui::AqSpec;               // frozen AQ declaration (metadata + layout + params)
```

The runtime wrapper (owned by `aq-suite`) does the rest:

```rust
use aq_ui::{AqBinding, AqPresetBank};

pub struct Tremolo { binding: AqBinding, dsp: Option<TremoloDsp> }

impl Default for Tremolo {
    fn default() -> Self {
        Tremolo {
            binding: AqBinding::new(&AQ, AqPresetBank::from_entries(&AQ, PRESETS)),
            dsp: None,
        }
    }
}

impl Plugin for Tremolo {
    fn params(&self) -> Arc<dyn Params> { self.binding.params.clone() }
    fn editor(&mut self, _: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> { Some(self.binding.editor_box()) }
    fn process(&mut self, buffer: &mut Buffer, _: &mut AuxiliaryBuffers, _: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let steps = self.binding.steps();                     // live-aware: editor edits heard at once
        let bypass = steps[BYPS] == 1;                        // power param convention: 0 active, 1 bypassed
        // … run DSP with `steps` (bypass = transparent, latency-compensated copy) …
        self.binding.telemetry.observe_output(left, right);
        self.binding.telemetry.set_reduction_db(gr_db);
        ProcessStatus::KeepAlive
    }
}
```

Five rules that make the whole suite consistent:

1. **Every plugin has `power("bypass")`** in `PARAMS` and `power: Some("bypass")`. Step 0 = active (processing), step 1
   = bypassed. The chrome ring toggles it, bypass dims curves/arcs to 35 % and the wrapper runs the real bypass
   (transparent copy, null test ≤ −120 dB).
2. **HQ plugins declare `hq`** as a named 2+ option parameter and `hq: Some("hq")`. The HQ button cycles through every
   step (lowest → … → highest → lowest). With more than two steps the header shows the current value (`HQ 1×`,
   `HQ 2×`, `HQ 4×`) on a wider pill; two-state HQ keeps the compact `HQ` label.
3. **Instruments** set `keyboard: true`, `size: Instrument`, 4–8 `macros`, tabs `Edit`/`Mod`/`FX` (or more), and
   `layout: AqLayout::instrument((36, 84))…`.
4. **Diagnostics** named `delta`, `listen`, `solo`, `mute` (or listed in `diagnostics`) are drawn in amber/coral and
   never in the knob grid.
5. **Presets are complete**: applying one resets every parameter, including `bypass` and `hq`.

---

## 2. AqSpec

```rust
pub struct AqSpec {
    pub def: &'static lemon_small_fx::Spec, // name, about, settings (exact same order as params), size, text/parse
    pub name: &'static str,                 // "AQ <Nome>", same as def.name; must start with "AQ "
    pub short: &'static str,                // "Tremolo" (preset popup, picker)
    pub category: &'static str,             // muted caption under the name: "Modulation", "EQ", "Synth", "Keys", …
    pub family: Family,                     // palette / accents / default readouts (see §9)
    pub size: SizeClass,                    // Compact | Standard | Flagship | Instrument (see §10)
    pub params: &'static [Param],           // aquila_fx::control::Param table, same order as def.settings
    pub layout: AqLayout,                   // template + hooks (see §3)
    pub macros: &'static [&'static str],    // Easy View macro parameter ids (0..=8)
    pub tabs: &'static [AqTab],             // control tabs; empty = one implicit page
    pub hq_param: Option<&'static str>,     // HQ / oversampling parameter id
    pub power_param: Option<&'static str>,  // bypass / power parameter id (step 0 active, ≥1 bypassed)
    pub keyboard: bool,                     // instrument keyboard (collapsible, bottom)
    pub diagnostics: &'static [&'static str], // extra diagnostic ids (delta/listen/solo/mute are automatic)
}
```

**`AqSpec` is `Copy`; `AQ` is a `static`.** `def` and `params` are public fields; helpers:
`param(id)`, `param_index(id)`, `setting_index(id)`, `is_diagnostic(id)`, `is_macro(id)`, `is_chrome_param(id)`,
`hq_on(|id| plain)`, `bypassed(|id| plain)`, `tab_params(tab)`, `controls_of(tab)`, `steps_differ(a, b)`,
`validate() -> Result<(), Vec<String>>`.

### Parameter types (`aq_ui::control`, re-exported from `aquila-fx`)

`Param { id, name, scale, start }`, all `const fn` constructors:

| Constructor | Use | Notes |
| --- | --- | --- |
| `percent(id, name, min, max, start)` | 0–100 % | plain step == percentage; `min`/`max` int |
| `decibels(id, name, min_db, max_db, start_db)` | gain / threshold / tilt | 10 steps per dB; bipolar when `min<0<max`; formatted `+1.5 dB` |
| `cents(id, name, min, max, start)` | detune | 0.1 ct steps |
| `time(id, name, min_ms, max_ms, start_step)` | times | log scale, `start_step` in 0..=600; see formula below |
| `hertz(id, name, min_hz, max_hz, start_step)` | frequencies | log scale, 600 steps; formatting rounds to whole Hz below 1 kHz |
| `names(id, name, &["A","B",…], start_index)` | choices / switches | 2 options: `["Off","On"]` → switch; other 2–4 → segmented pill; >4 → menu button + popup |
| `switch(id, name, on)` | boolean | `names(&["Off","On"])` |
| `aq_ui::power(id)` | bypass switch | `names(&["On","Bypass"])`, start 0 |

**Ratio start steps** (`time`/`hertz`): `step = round(ln(value/min) / ln(max/min) * 600)`. Prefer `percent` when you
need a readable sub-unit value: `hertz` formats `< 999.5 Hz` as whole Hz (`0.25 Hz` would show `0 Hz`), so for
sub-1 Hz rates use an `Even` scale:
`Param { id: "rate", name: "Rate", scale: Scale::Even { min: 0.05, max: 8.0, steps: 159, digits: 2, unit: " Hz", low: "" }, start: 4 }`.

**Step vs physical value.** `lemon_small_fx::view::Model::plain(id)` returns the stored integer **step** (what the
host saves and the audio side gets in `steps[k]`). To display or compute with the physical value (Hz, dB, ms, %) use
`spec.param(id).value(step)` (or `AqPaint::value(id)` in a custom draw hook). Value *texts* come from `model.text(id)`
= `(spec.def.text)(k, step)`.

### Validation

`spec.validate()` checks: name `AQ …` / `def` consistency, parameter ids/order between `params` and `def.settings`,
unique macros ≤ 8, tabs/cards/EQ bands/HQ/power/diagnostics reference real parameters, power is a named switch with
≥ 2 options, keyboard range starts on a white key and spans 7–52 white keys, `Template::Instrument` needs
`keyboard: true`, split in `0.25..=0.70`. `AqEditor::new` debug-asserts it; **call `AQ.validate().unwrap()` in your
tests**.

### Default diagnostics

`delta`, `listen`, `solo`, `mute` are automatically diagnostic pills (amber, `listen`/`mute` coral). List extras in
`diagnostics: &["…"]`. Diagnostics are global (visible on every tab), excluded from the knob grid and from `tab_params`.

---

## 3. AqLayout & templates

```rust
pub struct AqLayout {
    pub template: Template,           // Stacked | Split | Instrument
    pub visualizer: Visualizer,       // None | Meter | Trace | Scope | Spectrum | EqCurve
    pub columns: u8,                  // control grid columns; 0 = automatic (balanced, size-dependent)
    pub split: f32,                   // visualiser share for Split (0.30..0.62; keep 0.42..0.50)
    pub readouts: &'static [Readout], // readout pills; empty = family default
    pub key_range: (u8, u8),          // inclusive MIDI range for instruments, e.g. (36, 84)
    pub cards: &'static [AqCard],     // explicit FX card grouping (empty = one auto card per page)
    pub custom: Option<fn(&mut AqPaint)>, // custom visualiser draw hook (see §8)
    pub eq_bands: &'static [EqBand],  // bands of Visualizer::EqCurve
    pub title: &'static str,          // visualiser title override (empty = auto: OUTPUT/WAVEFORM/RESPONSE…)
    pub dim_when: &'static [AqDimRule], // conditional controls attenuated (still operable) by another parameter's step
}

pub struct AqDimRule {            // AqDimRule::when(param, depends_on, equals_step)
    pub param: &'static str,      // control to attenuate (label, value, arc / pill / switch)
    pub depends_on: &'static str, // controlling parameter
    pub equals_step: i32,         // dim while depends_on's integer step == equals_step
}
```

Const builders (all `const fn`):

```rust
AqLayout::stacked(Visualizer::Scope)                   // visualiser on top, controls below (default FX)
AqLayout::split(Visualizer::EqCurve, 0.46)             // visualiser left, controls right (flagship)
AqLayout::rack()                                       // automatic visualiser fallback (meter/scope), controls only
AqLayout::instrument((36, 84))                         // macros + tabs + controls + (scope) + keyboard
    .with_columns(7)
    .with_visualizer(Visualizer::Spectrum)
    .with_readouts(&[Readout::Gr, Readout::OutLevel])
    .with_cards(&[AqCard::new("Tone", &["drive", "bias"]).columns(2)])
    .with_eq_bands(&[...])
    .with_custom(my_draw)
    .with_key_range(36, 84)
    .with_split(0.46)
    .with_title("LFO SHAPE · STEREO")                  // visualiser caption (auto when empty)
    .with_dimmed_when(&[AqDimRule::when("division", "sync", 0)])
```

### Templates

| Template | Layout | Use |
| --- | --- | --- |
| `Stacked` | tabs (if ≥2) → Easy View macros (if any) → visualiser card → control cards. The visualiser takes the remaining height so the last card ends exactly on the 20 px bottom margin (no empty strip under the main card). | FX (default) |
| `Split` | tabs → macros → visualiser card left (`split` share), control cards right. Cards stretch to fill the full body height (rows spread, columns stay aligned). | flagship EQ / multiband / metering |
| `Instrument` | tabs → Easy View macro row → main area (controls left + visualiser right) → keyboard strip. Control cards stretch to the main-area height, aligned with the visualiser; the keyboard ends on the 20 px bottom margin. `keyboard: true` + `Stacked` is treated as `Instrument`. | instruments (920×580) |

**`Visualizer::None` is never a blank card.** It is the automatic fallback: the editor substitutes
`Visualizer::auto(family)` — `Meter` for the effect families and `Scope` for instruments — and draws it exactly like an
explicit visualiser (title, readouts, diagnostics, real telemetry). `AqSpec::effective_visualizer()` exposes the
resolved kind and `AqLayout::rack()` is therefore "automatic visualiser + controls", not "no visualiser". A custom
draw hook (`with_custom`) runs for every visualiser kind, including the fallback.

### Visualisers (real telemetry only — never fake animation)

| Kind | Draws | Telemetry |
| --- | --- | --- |
| `Meter` | stereo output bars (L accent / R secondary), input ghost markers, dB scale, clip in coral, GR bar. Horizontal on wide-short cards, vertical on tall cards. | `observe_output` / `set_meters`, `set_input_peaks`, `set_reduction_db` |
| `Scope` | L/R waveform from the real sample ring. | `observe_output` / `push_scope` |
| `Spectrum` | log-spaced bars + Hz landmarks. | `set_spectrum` |
| `Trace` | scrolling input level area + gain-reduction line; optional `THRESHOLD` line taken from the `threshold`/`thresh` parameter. | `push_trace(level_db, gr_db)` |
| `EqCurve` | RBJ biquad response summed from `eq_bands` physical parameter values, ±18 dB, 20 Hz–20 kHz, with the live spectrum behind it. | parameters + `set_spectrum` |

`Readout`: `Gr`, `OutLevel`, `InLevel`, `Lufs`, `TruePeak`, `Correlation`, `Param(&'static str)` (shows a
parameter's current value text with its name, e.g. `Bell Freq 1.01 kHz`). `Lufs`/`TruePeak` pills are hidden until
`set_loudness` provides finite values. Family defaults when `readouts` is empty: Dynamics `[Gr, OutLevel]`, Stereo
`[OutLevel, TruePeak, Lufs]`, Eq/Color/Space/Modulation `[OutLevel]`, instruments `[]`.

### Tabs, macros, cards

- `AqTab::new("Edit", &["hammer", …])`. With ≥ 2 tabs a tab bar is drawn. Empty `tabs` = one implicit page containing
  every non-chrome parameter in table order. Any control parameter not named in any tab is appended to tab 0, so
  **nothing is ever hidden**. `macros`, `diagnostics`, `hq` and `power` are excluded from tab grids.
- `macros: &["tone", "attack", …]` draws an **Easy View** card (up to 8 macro knobs, radius 17) above the tabs. Macros
  are ordinary parameters: dragging one writes the real host parameter.
- `AqCard::new("Tone", &["drive", "bias"]).columns(2)` groups controls into titled glass cards (FX). Cards filter to
  the visible tab; unnamed visible parameters go into an untitled automatic card. Keep card titles short (≤ 16 chars).
- `AqCard::new(…).sliders()` draws the card's numbers as low bars (the height of a menu, dragged sideways or up): for a
  table with many rows, such as AQ Workstation's four slots.
- Widget type by scale: numeric → knob; 2-option `["Off","On"]` → switch; other 2–4 options → segmented pill;
  > 4 options → compact menu button with an in-window choice popup.
- **Rows are packed symmetrically and identically at every scale**: column spans come from text widths measured at a
  1× reference (so 1.25×/1.5×/2× never move a widget to another row); a card whose controls are all knobs and fewer
  than the configured columns uses exactly that many columns (a 5-knob instrument tab renders one full row); every
  row in a card has the same total column width, starts at column 0 and reaches the card's inner right edge. Choose
  `columns` so the controls divide evenly (e.g. 8 controls in 4 columns → 4+4) and put related controls in the same
  column across rows (Depth above Output in AQ Tremolo). `FrameInfo::widgets` reports `row`, `col`, `span`, `rect`
  for layout audits.

### Conditional controls (`AqDimRule`)

`with_dimmed_when(&[AqDimRule::when(param, depends_on, equals_step)])` attenuates controls whose controlling
parameter stands on a given integer step, while keeping them **fully operable** (same hit region, same clicks / wheel /
drag, same host parameter writes — useful for settings that only apply in another mode). The attenuated look covers the
whole widget: label, value, arc / cap / notch or switch / pill / menu text and caret are drawn at
`aq_chrome::CONTROL_DIM` (42 % alpha), the active pill fill becomes a faint outline and the knob cap darkens; hover
lifts it slightly but stays clearly disabled-looking. The `*` dirty rule is unchanged (dimming never edits a value).
`AqSpec::is_dimmed(&model, id)` / `AqPaint::dimmed(id)` report the state; validation rejects unknown ids, self
dependencies, steps outside `depends_on`'s range and chrome/macro/Easy-View parameters (only grid controls can be
dimmed). Example (AQ Tremolo): `AqDimRule::when("division", "sync", 0)` (division only matters in Tempo mode) and
`AqDimRule::when("rate", "sync", 1)` (free rate only matters in Free mode).

### EQ bands

```rust
pub const BANDS: &[EqBand] = &[
    EqBand::low_shelf("low_freq", "low_gain"),
    EqBand::peaking("bell_freq", "bell_gain", "bell_q"),
    EqBand::high_shelf("high_freq", "high_gain"),
];
```

`EqBand::peaking(freq, gain, q)`, `low_shelf(freq, gain)`, `high_shelf(freq, gain)`, `low_pass(freq, q)`,
`high_pass(freq, q)` — parameter ids; physical values are resolved through the parameter scales. Helpers:
`aq_ui::eq_curve_db(spec, bands, model, hz, rate) -> f32` and `aq_ui::eq_curve(spec, bands, model, 96) -> Vec<(hz, db)>`.

---

## 4. Presets

```rust
pub struct AqPreset { pub name: String, pub steps: Vec<i32> } // complete: one step per parameter
pub struct AqPresetBank { /* Arc<[AqPreset]> */ }
```

Construction (all accepted by `AqEditor::new`'s `presets: impl Into<AqPresetBank>`):

```rust
AqPresetBank::from_entries(&AQ, PRESETS)        // PRESETS: &[(&str, &[(&str, &str)])]  (typed value texts)
AqPresetBank::from_step_entries(&AQ, &[("Init", &[0, 0, …])])
AqPresetBank::from_presets(vec![AqPreset::from_changes(&AQ, "Name", &[("drive", "22")])])
AqPreset::from_steps(&AQ, "Name", &steps)       // raw steps, padded with defaults / clamped to ranges
Vec<AqPreset> / Arc<[AqPreset]> / &[AqPreset] / AqPreset → Into<AqPresetBank>
```

- A preset entry names only the parameters it changes; every other parameter is reset to its **default start**.
  Value texts must be parseable by the parameter (e.g. `"12"`, `"4:1"`, `"120 ms"`, `"1.01 kHz"`, `"Hall"`, `"On"`).
  An unknown id or unparsable text panics with the plugin/preset name — caught by tests.
- **Applying a preset writes every parameter**, including `bypass` and `hq`, through `ParamSetter` + live edits. It
  also snaps both A/B slots to the preset, selects A, clears `dirty`, and sets the current preset index.
- `AqPresetBank::from_entries(&AQ, PRESETS)` is cheap; build it once per instance (`AqBinding::new`), not per frame.
- Factory minimums from the brief: **8–16** presets per FX, **20–40** per instrument. Preset names: short, musical,
  ≤ 24 characters (the chrome fits ~28 at 12 px bold and shrinks otherwise; the popup shows full names).
- **First open applies preset 0 to the real parameters.** `AqBinding::new` builds `FxParams`, rebases every
  `IntParam`'s default to preset 0 (clamped to its range) and rewrites the raw saved state before the `Arc` is shared,
  so `binding.steps()`, `params.p[k].value()`, the host's parameter defaults, the saved state, the model and the chrome
  name all agree; `is_dirty()` is `false` and no `*` is shown. `AqEditor::new` does the same when given a uniquely owned
  `Arc<FxParams>`; a pre-shared `Arc` whose values differ from preset 0 cannot be mutated through nih-plug's public API
  and is truthfully reported as modified (`preset_index() == 0`, `is_dirty() == true`). The aq-ui screenshot harness no
  longer calls `apply_preset(0)` for captures.

**Dirty `*`**: set automatically when any non-bypass parameter differs from the applied preset (including host /
automation edits, noticed on the next paint) and on every editor edit. `bypass` is a performance state and ignored
for dirty, but still reset by preset apply. API: `editor.mark_dirty()`, `editor.set_dirty(bool)` (`false` makes the
current values the clean baseline), `editor.is_dirty()`, `binding.apply_preset(i)`, `editor.apply_preset(i)`.

---

## 5. AqBinding & owner wiring

```rust
pub struct AqBinding {
    pub spec: &'static AqSpec,
    pub params: Arc<FxParams>,      // the plugin's own params; also the editor's write target
    pub shared: Arc<Shared>,        // extension = Some(editor), ui_scale wired
    pub editor: Arc<AqEditor>,      // handle (tests / runtime control)
    pub telemetry: Arc<AqTelemetry>,// audio → window bridge
}
impl AqBinding {
    pub fn new(spec: &'static AqSpec, presets: impl Into<AqPresetBank>) -> AqBinding;
    pub fn editor_box(&self) -> Box<dyn nih_plug::prelude::Editor>; // FxEditor + AQ extension
    pub fn steps(&self) -> Vec<i32>;       // 0..n, live-aware (params.v(k))
    pub fn model(&self) -> AqModel<'_>;    // Model over live params
    pub fn apply_preset(&self, index: usize) -> bool;
}
```

Owner-side calls (the only ones needed):

1. `params()` → `binding.params.clone()`.
2. `editor()` → `Some(binding.editor_box())` (wraps `FxEditor::new(AQ.def, params, shared)`; installs `AqEditor` via
   `Shared.extension`; `Shared.ui_scale` bound for the scale control).
3. `initialize` / `process`: `let steps = binding.steps();` — live-aware, so editor edits are heard on the next block
   even before the host echoes them (`os_plugkit::live`). `steps[bypass] == 1` → run the transparent bypass;
   `steps[hq]` selects oversampling. `AqEditor::is_bypassed()` is available for UI/tests.
4. Audio → UI telemetry (see §7), callable from any audio thread; lock-free.
5. Instruments: poll `telemetry.key_poll()` each block exactly like `aquila_synths::keyboard::Keys::mouse()`
   (`count`, `key`, `velocity`, `held`): a new `count` = note-on, `!held` or a changed `count` = note-off for the old
   key (same quick-click handling as `Instrument::process`). Publish the real sounding notes with
   `telemetry.show_notes(player.lit())` and their velocities with `set_velocity(note, v)`.

`AqBinding::new` creates `FxParams::new(spec.def)`; if the runtime builds its own `FxParams`, call
`AqEditor::new(spec, params.clone(), presets, telemetry.clone())`, install it in `Shared { extension: Some(editor.clone()), ..Default::default() }`
and `editor.bind_shared(&shared)`.

**Parameter writes** go through `ParamSetter` (`begin_set_parameter` → `set_parameter_normalized` →
`end_set_parameter`) and `FxParams::live.set(ptr, norm)` so the audio thread hears the edit immediately. Drags keep
one host gesture open (begin on pointer-down, end on release); clicks, choices, presets and A/B switch use one
complete gesture per parameter.

**Host right-click menus still work**: `AqEditor` returns `lemon_small_fx::view::Hit`s for knobs, choices, switches,
menus, **diagnostic pills and the HQ button**; a right click on any parameter control is not consumed (returns `false`),
so `FxEditor`/`Logic` opens the standard parameter menu (Reset, Copy/Paste value, Enter value…, Create automation clip,
modulation routes, About) and never silently toggles a switch or opens the in-window choice popup. Left clicks, wheel,
drags, chrome, keyboard and popups are handled by `AqEditor` and return `true` from `Extension::pointer_down`; right
clicks on the power ring, presets, A/B, A→B, scale, tabs and the keyboard toggle stay chrome-owned, and a right click on
a key never plays a note.

**Preset application and A/B** always write all parameters and are safe while audio runs (each step is an atomic
normalized store; the DSP keeps reading coherent steps per block).

---

## 6. AqEditor

`AqEditor` implements `lemon_small_fx::editor::Extension`; `FxEditor` paints it and forwards input. Public API:

```rust
impl AqEditor {
    pub fn new(spec, params, presets, telemetry) -> Arc<AqEditor>;
    pub fn bind_shared(&self, shared: &Arc<Shared>);
    pub fn params(&self) -> &Arc<FxParams>;
    pub fn presets(&self) -> &AqPresetBank;
    pub fn telemetry(&self) -> &Arc<AqTelemetry>;
    pub fn render_view(&self, canvas: &mut Canvas, model: &dyn Model) -> Vec<Hit>; // headless
    pub fn frame(&self) -> FrameInfo;       // hits, issues, popup, keys_area, plot, cards, visualizer, keyboard, widgets
    pub fn frame_hits(&self) -> Vec<AqHit>;
    pub fn render_issues(&self) -> Vec<String>; // empty = no overflow / no overlap (the goal)
    pub fn hit_center(&self, target: &AqTarget) -> Option<(f32, f32)>;
    pub fn current_steps(&self) -> Vec<i32>;
    pub fn is_bypassed(&self) -> bool;
    pub fn active_slot(&self) -> u8;        // 0 = A, 1 = B
    pub fn scale_index(&self) -> u8;        // 0..=2
    pub fn zoom(&self) -> f32;              // 1.0 / 1.25 / 1.5
    pub fn tab(&self) -> usize;
    pub fn keyboard_open(&self) -> bool;
    pub fn preset_index(&self) -> usize;
    pub fn preset_name(&self) -> Option<String>;
    pub fn apply_preset(&self, index: usize) -> bool;
    pub fn mark_dirty(&self); pub fn set_dirty(&self, clean: bool); pub fn is_dirty(&self) -> bool;
    // gestures (tests / harness / host automation):
    pub fn down(&self, x, y, button: Btn, mods: Mods, double: bool, ctx: Option<&Arc<dyn GuiContext>>) -> bool;
    pub fn up(&self, btn: Btn, ctx: Option<&Arc<dyn GuiContext>>) -> bool;
    pub fn click_at(&self, x, y) -> bool;
    pub fn click_target(&self, target: &AqTarget) -> bool;
    pub fn double_click_target(&self, target: &AqTarget) -> bool;
    pub fn drag_target(&self, target: &AqTarget, dy_up: f32, fine: bool) -> bool;
    pub fn wheel_target(&self, target: &AqTarget, notches: f32) -> bool;
}
```

### Hit regions (`AqTarget`)

`Power`, `PresetPrev`, `PresetNext`, `PresetOpen`, `PresetRow(i)`, `AbA`, `AbB`, `AbCopy`, `Hq`, `Scale(0..=2)`,
`ScaleCycle`, `KeyboardToggle`, `Tab(i)`, `Param(id)` (knob cell), `ParamStep(id, step)` (choice segment / switch /
menu popup row), `Diagnostic(id)`, `Key(note)`, `PopupDismiss`, `PopupClose`, `ChoiceRow { param, value }`,
`ChoiceOpen(id)`.

`FrameInfo` also reports the layout for audits: `cards: Vec<Rect>` (control cards), `visualizer: Option<Rect>` (always
`Some` with the automatic fallback), `keyboard: Option<Rect>`, and `widgets: Vec<WidgetInfo>` where
`WidgetInfo { id, card, row, col, span, rect }` describes every grid widget. Tests assert the bottom-most card /
visualiser / keyboard ends exactly on the 20 px margin and that rows are full and column-aligned at 1×, 1.25×, 1.5× and 2×.

`frame_hits()` returns every region of the last paint in logical px; reverse order is hit-test order. Keyboard keys are
the only intentionally overlapping rects (blacks are drawn/hit over whites). Layout tests assert all other regions are
inside the window and pairwise disjoint.

### Interaction summary

| Control | Left click | Drag / wheel |
| --- | --- | --- |
| Knob (`Param`) | double-click → parameter **default** (`def.settings[k].start`); right-click → generic param menu | vertical drag: 200 px = full range; **Shift or Ctrl = quarter speed**; wheel = one step per notch for ≤ 128-step ranges, else range/128 per notch |
| Switch (`["Off","On"]`) | toggles step | wheel toggles |
| Segmented choice (2–4 options) | segment sets its step | wheel cycles |
| Menu (> 4 options) | opens in-window choice popup | — |
| Diagnostic pill | toggles/cycles its values | wheel steps |
| Power ring | toggles bypass parameter (step 0 ↔ 1) | — |
| Preset `<` / `>` / name | prev/next/wrap; name opens the preset popup | wheel over the menu cycles; wheel in popup scrolls |
| A / B | switch snapshot (applies all params); first stores the current steps in the outgoing slot | — |
| A → B | copies A's steps into B and selects B | — |
| HQ | cycles every step of `hq_param` (1× → 2× → 4× → 1×; Off ↔ On); non-left click → generic param menu | — |
| Scale | segmented 100/125/150 % (≥ 620 px) or one cycling pill (compact) | — |
| Tabs | select tab | — |
| Keyboard | real note-on with velocity from the key's front; drag slides; release note-off | — |

`AqEditor::down` returns `false` for non-left clicks on parameter controls (knob, switch, segmented choice, menu,
diagnostic pill, HQ button) and on keyboard keys, so the generic menu opens (or nothing happens for a key) without any
silent edit or popup; popup-open right clicks close the popup. The power ring, preset `<`/`>`/name, A/B, A→B, scale,
tabs and the keyboard toggle stay chrome-owned and respond as before. Only a left click toggles a switch/diagnostic,
picks a choice segment or opens the choice popup.

### In-window popups

Preset popup: scrollable list inside a glass card under the header, current row highlighted, wheel scrolls, scrollbar
shown when needed, outside click / close button / preset pill close it; row click applies the preset. Choice popup:
same for parameters with > 4 options. Both are drawn over the body (backdrop dims the window).

---

## 7. AqTelemetry

`Arc<AqTelemetry>` is the only channel from audio to UI; all atomics, no locks, no waiting. Every visualiser draws
only from it (and parameters); an idle UI frame is pixel-identical to the next one.

```rust
// Audio thread (any thread):
telemetry.observe_output(left, right);      // output peaks + decimated scope ring (SCOPE_LEN 256)
telemetry.set_meters(in_l, in_r, out_l, out_r); // all four peaks at once
telemetry.set_input_peaks(in_l, in_r);
telemetry.set_reduction_db(gr_db);          // positive dB reduced (0 = none)
telemetry.set_loudness(lufs, true_peak_db);// f32::NAN = not measured (hides LUFS/TP pills)
telemetry.set_correlation(c);               // -1..1
telemetry.push_scope(l, r);                 // one sample pair (observe_output does it for you)
telemetry.set_spectrum(&bins);              // up to SPECTRUM_BINS = 48 normalised 0..1 bins (log order)
telemetry.push_trace(level_db, gr_db);      // one scrolling column (TRACE_LEN = 304)
telemetry.set_extra_readout(0, value);      // plugin-defined readout slot 0 (e.g. LFO phase 0..1)
telemetry.set_extra_readout(1, value);      // plugin-defined readout slot 1 (NaN / unset = None)
telemetry.show_notes(player.lit());         // real sounding notes (bitset)
telemetry.set_velocity(note, velocity);     // velocity highlight for a sounding note
telemetry.clear_notes();
// On-screen keyboard (written by AqEditor, polled by audio):
let kp = telemetry.key_poll();              // KeyPoll { count: u16, key: u8, velocity: f32, held: bool }
telemetry.key_held();                       // whether the pointer holds a key right now
// UI readers: input_peaks(), output_peaks(), reduction_db(), lufs() -> Option<f32>,
// true_peak_db() -> Option<f32>, correlation(), scope() -> Vec<(f32,f32)>,
// spectrum() -> Vec<f32>, trace() -> Vec<(f32,f32)>, note_active(note), velocity(note),
// extra_readout(slot) -> Option<f32> (slot 0/1; None when unset/NaN)
telemetry.reset();                          // all zeroed, LUFS/TP unavailable, extras unset, notes/keys cleared
```

`observe_output` measures the peak of both channels (non-finite samples treated as 0) and pushes a decimated run of
real samples (up to `SCOPE_LEN`) into the scope ring. The example harness shows one way to feed `set_spectrum` with a
real DFT of the output; plugins with FFT (`realfft`) should fill the same 48 log bins. `push_trace` takes input level
dBFS and gain reduction dB; call it once per metering column (e.g. every 10–30 ms). `set_reduction_db` drives the GR
readout and the meter's GR bar. Loudness meters set `set_loudness`; other plugins can leave it NaN.

**Extra readout slots** (`set_extra_readout(slot, value)` / `extra_readout(slot)` for `slot` 0 or 1; NaN = unset,
reset clears them, out-of-range slots are ignored) are the generic bridge for plugin-defined numbers that custom
visualisers or readouts need. The AQ runtime maps `aq_suite::core::readout::EXTRA_1` → slot 0 and `EXTRA_2` → slot 1
in `TelemetrySink::readout`; AQ Tremolo publishes its real end-of-block LFO phases there (`phase_l`, `phase_r`, 0..1)
and its custom visualiser draws the playheads from them. DSP code keeps publishing with
`cx.telemetry.readout(readout::EXTRA_1, value)` exactly like LUFS/TP/correlation.

Keyboard state lives in `AqTelemetry` (`aquila_synths::keyboard::Keys` internally), so the on-screen keys and MIDI
share the same quick-click semantics as the existing `aquila-synths` instruments. The editor highlights keys from
`show_notes` + `velocity` (real played MIDI state) or from the local press until the audio thread publishes the note.

---

## 8. Custom draw hook (`AqPaint`)

`AqLayout::with_custom(fn(&mut AqPaint))` replaces the drawing inside the visualiser plot (the glass card, top bar,
diagnostics, readouts, layout, controls and keyboard still come from the template). Use it for a plugin-specific graph
that the built-in visualisers cannot express (XY pad, goniometer, loudness history, formant curve, piano illustration…).

```rust
fn draw_goniometer(p: &mut AqPaint) {
    let r = p.plot;                        // logical px inside the card, below the readout bar
    let accent = p.accent;                 // family accent
    let sec = p.secondary;
    let width = p.value("width");          // PHYSICAL value (%, Hz, dB, ms …)
    let mix = p.value("mix") / 100.0;
    // Draw with the shared Canvas (p.c) in logical px; p.bypassed dims curves automatically through p.ink(..).
    p.c.line(r.cx(), r.y, r.cx(), r.bottom(), 1.0, Color::rgb(0xffffff).with_alpha(24));
    // real telemetry only: p.telemetry.scope() / spectrum() / trace() / output_peaks() …
    let pts: Vec<(f32, f32)> = p.telemetry.scope().iter().enumerate().map(|(i, (l, _))| {
        let t = i as f32 / (SCOPE_LEN - 1) as f32;
        (r.x + r.w * t, r.cy() - l * r.h * 0.4 * mix)
    }).collect();
    p.c.polyline(&pts, 1.8, p.ink(sec));
    p.c.polyline(&pts, 1.8, p.ink(accent.with_alpha(120)));
    let _ = width;
}
```

`AqPaint` fields/methods:

| Member | Meaning |
| --- | --- |
| `c: &mut Canvas` | shared `os-ui` canvas; logical coordinates; DPI / zoom already applied |
| `plot: Rect` | plot rectangle (already inside the card and below the top bar) |
| `model: &dyn Model` | `norm(id)`, `plain(id)` (step), `text(id)` |
| `telemetry: &AqTelemetry` | real audio-thread data |
| `spec: &AqSpec` | the plugin declaration (`param(id)`, `hidden_ids`, `family`, …) |
| `accent`, `secondary` | family colours |
| `bypassed: bool` | bypass state (dim curves/bars to 35 %; keep labels legible) |
| `norm(id)`, `plain(id)` (step), `value(id)` (physical value), `text(id)` | parameter readers |
| `ink(color)` | `color` at 35 % alpha when bypassed, else unchanged |
| `dim_factor()` | `0.35` in bypass, else `1.0` |
| `dimmed(id)` | whether the control of `id` is conditionally attenuated by an `AqDimRule` |
| `telemetry.extra_readout(0/1)` | plugin-defined real readouts (e.g. AQ Tremolo LFO phases) |

Example: AQ Tremolo (`plugins/aq-suite/src/plugins/aq_tremolo.rs`) draws the selected LFO shape (Sine, Triangle,
Square, Optical, Valve) over one cycle, the L and R stereo traces at 0° and the selected 90°/180° phase, playheads at
the real published phases, amplitude from the live Depth parameter and the L/R labels — stack buffers only (no per-frame
heap allocation), bypass dims curves/markers to 35 % while the L/R labels and readouts stay readable.

Rules for hooks: draw only inside `plot`; never use timers or random animation — everything must derive from
parameters and `telemetry`; use `p.ink(...)` for curves/arcs/bars so bypass dims them; draw text with normal
`TEXT`/`TEXT_SECONDARY` so labels stay readable in bypass; return quickly (called every ~30 ms while the window is
open). The hook is called only when `visualizer != None` or when a card exists: set any `Visualizer` variant and
`with_custom(...)`.

Helpers for graphs: the drawing primitives are `Canvas`'s own (`line`, `polyline`, `fill_polygon`,
`fill_rect_gradient`, `fill_rrect`, `text_center`, …); `aq_ui::eq_curve_db`, `aq_ui::eq_curve`;
`aq_chrome::{dbfs, level_norm, dim, AMBER, CORAL, CREAM, AQUA, GREEN, RED, ICE, TEXT, TEXT_SECONDARY, GLASS_*}`.

---

## 9. Palette & materials

All in `aq_ui::aq_chrome` (also `aquila_fx::aq_chrome`, `aquila_synths::aq_chrome`).

| Token | Hex | Use |
| --- | --- | --- |
| `BODY_TOP` → `BODY_BOTTOM` | `#24262c` → `#1b1d22` | anodised antracite body |
| `DEEP_TOP` → `DEEP_BOTTOM` | `#1d2027` → `#111318` | mastering / metering body (Eq, Dynamics, Stereo families) |
| `GLASS_TOP` → `GLASS_BOTTOM` | `#101319` → `#0b0d11` | recessed cards / wells, radius 12 |
| `GLASS_EDGE` | `#2a2f3b` | hairline card rim |
| `TEXT` / `TEXT_SECONDARY` / `TEXT_AXIS` / `TEXT_DISABLED` | `#eef0f4` / `#a7acb8` / `#9aa1ae` / `#686f7c` | primary / secondary / small axis ticks (≥ 4.5:1 on glass) / legacy disabled |
| `AMBER` / `CORAL` | `#f5b85b` / `#f27d8b` | diagnostics (`Delta`, `Solo` amber; `Listen`, `Mute` coral), GR, clip |
| `CREAM` / `AQUA` / `GREEN` / `RED` / `ICE` | `#f3d9a4` / `#64d8cb` / `#4ade9a` / `#ff5a65` / `#eef0f4` | family secondary states, notes, meters |

**Contrast floor (WCAG 2.1 AA, 4.5:1 for small text):** all axis / tick labels (meter dB, trace dB, spectrum Hz,
EQ dB/Hz) use `TEXT_AXIS` at 10 px: 7.16:1 on `GLASS_TOP`, 7.49:1 on `GLASS_BOTTOM`. Readout badge labels use
`TEXT_SECONDARY` at 210 alpha over `#151922` (5.64:1) and their values are 12 px bold in primary/accent/coral tones.
The scope L/R legend is 10 px bold in the family accent / secondary at full alpha (every family ≥ 6.7:1 on glass).
Knob labels are 11 px secondary and values 12 px bold primary. `TEXT_DISABLED` (`#686f7c`, 3.68:1) is no longer used
for readable text; the contract tests compute WCAG relative luminance and also measure rendered glyph pixels.

Header: 44 px tall, content inset 20 px on every size (the same side margin as the body grid); power ring (accent
active with soft glow, gray `#747b88` bypassed); bold 18 px name (16 px on compact widths) with 11 px muted category
under it; centred preset menu `< name * ▾ >`; `A  B` compare; `A→B`; `HQ` (two states) or `HQ 1×` / `HQ 2×` / `HQ 4×`
on a widened pill when the oversampling parameter has more than two steps; `100% 125% 150%` scale (one cycling pill on
compact widths); keyboard toggle on instruments. Hairline rule at y = 43.5: a continuous white alpha-16 line across the
window plus an accent alpha-64 line over x = 20..w−20 (no partial underline).

### Family accents

| Family | Accent | Secondary / state | Deep body |
| --- | --- | --- | --- |
| `Eq` | `#4ea8ff` | `#5ad2ff` (amber diagnostics) | yes |
| `Dynamics` | `#3ecf8e` | `#f27d8b` (GR / clip / ceiling) | yes |
| `Color` | `#f0a35a` | `#f3d9a4` (drive / saturation) | no |
| `Space` | `#9d8cff` | `#64d8cb` (tail / shimmer) | no |
| `Modulation` | `#ee7bc1` | `#46c8f5` (stereo / LFO) | no |
| `Stereo` | `#6aa8ff` | `#4ade9a` (red for clip) | yes |
| `Piano` | `#7fb2f0` | `#eef0f4` | no |
| `Keys` | `#8ab6f2` | `#e8c484` | no |
| `Drums` | `#ef7d6e` | `#f3d9a4` | no |
| `Bass` | `#7ed957` | `#64d8cb` | no |
| `Strings` (Orchestral: Strings, Brass, Reed, Bowed) | `#dfb973` | `#f3d9a4` | no |
| `Guitar` | `#e8a56a` | `#f3d9a4` | no |
| `World` | `#7bbf9c` | `#64d8cb` | no |
| `Vocal` | `#e8c484` | `#64d8cb` | no |
| `Mello` | `#e8c484` | `#7bbf9c` | no |
| `Synth` | `#46c8f5` | `#a78bfa` | no |
| `Workstation` | `#a78bfa` | `#46c8f5` | no |

Map from the canonical `catalog.json` `family` field: `Family::from_catalog("Space")` etc. (`Eq`, `Dynamics`, `Color`,
`Space`, `Modulation`, `Stereo`, `Piano`, `Keys`, `Drums`, `Bass`, `Strings`, `Guitar`, `World`, `Vocal`, `Mello`,
`Synth`, `Workstation`). Instruments: `AQ Grand Piano`/`Upright` → `Piano`; `Electric Piano`/`Toy Keys`/`Lo-Fi Keys` →
`Keys`; `Studio Drums`/`Orchestral Perc`/`Percussion` → `Drums`; `Electric Bass`/`Acoustic Bass`/`Sub Bass`/`Acid Bass`
→ `Bass`; `Strings`/`Brass`/`Reed`/`Bowed` → `Strings`; `Acoustic Guitar`/`Electric Guitar` → `Guitar`; `World Winds`/
`World Plucks` → `World`; `Choir` → `Vocal`; `Mello` → `Mello`; all `Synth`/`Modular`/`Supersaw`/`Atmos`/`Pad
Machine`/`FM Lab`/`Granular`/`Additive`/`Chord Synth`/`Wavetable`/`Poly Analog`/`Club Synth` → `Synth`; `Workstation`
→ `Workstation`.

Bypass rule: **curves, arcs, meters, scope traces, spectrum bars and GR bars are multiplied by `BYPASS_DIM = 0.35`**
(`aq_chrome::dim(color, bypassed)` / `AqPaint::ink`), while **every label and value stays at full opacity**; the
power ring turns gray. The tests check both.

---

## 10. Layout rules

- Window sizes: `Compact 540×360` (FX/utility), `Standard 680×440`, `Flagship 860×520`, `Instrument 920×580`.
- Header 44 px; body top = 56 px; outer margin 20 px; card gap 14 px; card radius 12 px; glass inset 2 px.
- All coordinates are **logical px**. The renderer lays out in the fixed `size.dims()` space for every DPI/zoom
  (1×, 1.25×, 1.5×, 2×) — no reflow, no clipping; the canvas applies the scale.
- Control cards are built from a grid: knobs need their label/value width + 12 px; knobs span 1 column, switches /
  choices / menus span as many columns as their text needs (up to a full row). Column count: `layout.columns` if > 0,
  else balanced from the size (Compact 4, Standard 5, Flagship 6, Instrument 5) and reduced until every knob's text
  fits. `AqCard::columns(n)` overrides per card.
- Knob radius: 15–17 px (15 compact/instruments, 16 standard/flagship); Easy View macros r = 17. Row height = 2r + 46.
- Vertical budget and fill (all bodies end on the 20 px bottom margin — `FrameInfo::cards` / `visualizer` / `keyboard`):
  - **Compact 540×360**: body 284 px. Visualiser minimum 96 px; **4 columns × 2 full rows** is the reference grid
    (8 controls, e.g. AQ Tremolo: Sync/Rate/Division/Depth over Shape/Stereo/Mix/Output; AQ Auto Pan: Rate/Depth/Shape
    over Phase/Mode/Sync/Mix). Knob radius shrinks 15 → 11 until two rows + 96 px visualiser fit; cards end at y = 340.
    Avoid a third row: it leaves no room for a real visualiser.
  - **Standard 680×440**: body 364 px; **4 columns × 2 full rows** (8 controls + optional 5-option menu; e.g. Drive/
    Character/Bias/Sag over Tilt/Warmth/Mix/Output). Up to ~12 knobs in 3 rows also fit; the visualiser takes the
    remaining height. Cards end at y = 420.
  - **Flagship 860×520**: **Split** recommended: visualiser left (full body height), controls right with **4 columns**
    and **3 full rows** at r = 16 (12 units: 11 knobs + a 2-column choice). Cards stretch to the full 444 px body.
  - **Instrument 920×580**: body 504 px → keyboard 76 + gap 12, Easy View 112 + gap 14, tabs 28 + gap 10 → main area
    252 px; controls ~574 px wide. **Edit**: 12 controls pack **7 + 7** at 7 columns; **Mod / FX**: 5 knobs render one
    full 5-column row (a short all-knob card uses exactly its own column count); **3 rows only with 13–15 px knobs**
    (the planner shrinks the radius automatically). Control cards stretch to the 252 px main area, aligned with the
    visualiser; keyboard ends at y = 560.
  - **One symmetric grid rule**: make the controls of a card divide evenly by the chosen columns, order them so
    related controls share a column across rows, and verify with `FrameInfo::widgets` (every row starts at col 0,
    reaches the inner right edge, all rows equal). The layout audit reports a `render_issues()` entry only for
    overflow/overlap, not for an intentionally shorter last row — rows pack contiguously from column 0.
- **Nothing is silently clipped**: the planner records `render_issues()` for any text/cell overflow, cards that do
  not fit, tabs or top bars that overflow. The harness exits non-zero and the contract tests assert the list is
  empty for all demos at 1×, 1.25×, 1.5× and 2×. If you see an issue, split parameters across tabs / cards, reduce
  columns, shorten labels, or move diagnostics into `diagnostics`.
- **Accent rule under the header**: one continuous, subtle hairline spans the content width at the header bottom
  (`x = 20..w−20`, accent alpha 64 over the white specular rule) — never a partial underline / progress bar. The header
  itself stays 44 px with all header controls inside it.
- **Visualisers**: never use `Visualizer::None` to ask for a blank card; it is the automatic fallback. If none of the
  built-in graphs fits, keep a real kind (e.g. `Scope`) and use `with_custom(...)` (AQ Tremolo). A visualiser must
  react to real telemetry or parameters; idle frames are pixel-identical.
- Long parameter names: keep labels ≤ 13 characters and menu/choice option names ≤ 11; the drawer shrinks and then
  ellipsizes as a last resort, and the layout audit flags cells that do not fit the measured text.
- Instruments: `key_range` inclusive, starts on a white key (C recommended), 7–52 white keys (36..84 = 29 whites +
  20 blacks = 49 keys is the default; 36..96 = 36 whites also fits). `key_rects` clamps both ends to 0..=127 and orders
  them, so a requested range never silently stretches to 127; white keys at 36..84 are ~29 px wide on a 880 px
  keyboard (Picker/1×/1.5×/2× all scale from the same logical key rects). Macro ids must be ordinary parameters; keep 4–8.
- Picker thumbnail: rendered from the same UI at 640 px width (scale = 640 / window width). Text stays legible
  because fonts scale with the canvas; the layout is unchanged.

---

## 11. Window scale

The chrome scale control implements **logical zoom** `100 % / 125 % / 150 %` (`aq_chrome::SCALES = [100, 125, 150]`):

- `AqEditor` writes the zoom to `Shared::ui_scale` (new `AtomicU32`, default 1.0, helpers `Shared::ui_scale()` /
  `set_ui_scale(z)`), updates its own `zoom` state and calls `GuiContext::request_resize()`.
- `FxEditor::size()` (the nih-plug `Editor::size`, used by CLAP/VST3 hosts) returns `spec.size × ui_scale` in logical
  points `(e.g. 680×440 → 850×550 at 125 % → 1020×660 at 150 %)`.
- The embedded editor backends (`lemon-small-fx/src/editor.rs`: macOS/Linux `gui` and Windows `win32`) poll
  `Shared::ui_scale` every tick and resize their own canvas and window (`win.resize` / `SetWindowPos`) with the same
  effective scale `dpi × zoom`, keeping the layout in the original logical points (canvas scale = `dpi × zoom`; pointer
  coordinates are divided by that same scale). Host-link `Metrics` reports the scaled logical size, so AQUILA's frame
  follows on its next tick.
- **Fallback / limitation**: some hosts ignore resize requests or embed fixed-size windows. Because the renderer is a
  logical-zoom renderer, it always draws correctly at any canvas scale (the headless harness and tests use exactly
  this path at 1×, 1.25×, 1.5× and 2×); if a host refuses to grow the outer window, the surface is clipped rather than
  reflowed and the UI stays usable at the previous size (the scale state is remembered; reopening uses the new size).
  `AqEditor::zoom()` reflects the requested zoom. No existing effect changes size: `ui_scale` defaults to 1.0 and only
  the AQ scale control writes it.
- `FxEditor::size` is now scaled; existing `ML` plugins never set `ui_scale` so their behaviour is unchanged.

---

## 12. Screenshot harness

Deterministic, headless, no window, no real user profile. It renders the **real UI code** (`AqEditor::render_view`)
for the four demo specs, driving telemetry through the public audio-thread API with deterministic synthetic audio
(see `plugins/aq-ui/examples/render.rs`).

```bash
cd plugins/aq-ui   # or from the workspace root with -p aq-ui
cargo run -p aq-ui --example render --offline -- --out ../../risultati/aq-fase0
cargo run -p aq-ui --example render --offline -- --out target/aq-shots --only aq-analog-drive
```

- Default output: `<workspace>/target/aq-shots` (worktree). Sample screenshots for review are copied to the main
  workspace `risultati/aq-fase0/` (outside the repo).
- For each demo (`aq-auto-pan` compact, `aq-analog-drive` standard, `aq-dynamic-eq` flagship, `aq-grand-piano`
  instrument): `-1x.png`, `-1.5x.png`, `-bypass-1x.png`, `-bypass-1.5x.png`, `-picker-640.png`, plus `manifest.tsv`
  (file, pixel size, state). 20 files total.
- Active screenshots have real telemetry (scope/meter/spectrum/EQ curve, active notes on the keyboard); bypass
  screenshots click the real power ring first. Picker thumbnails are 640 px wide (640×414 standard, 640×403
  instrument, 640×387 flagship, 640×427 compact).
- The runner prints `layout issues: none` and exits 0 when clean; any layout issue is printed and exits 1. It renders
  the real first-open state with no `apply_preset` call: the binding already plays preset 0, so captures are clean
  (no `*`).
- **AQ plugins (real DSP)** use `plugins/aq-suite/examples/render_aq.rs`, which runs the plugin's actual DSP through
  its telemetry and paints the same real editor:
  `cargo run -p aq-suite --example render_aq --offline -- --out docs/aq-shots --only aq-tremolo` (also
  `--out ../../risultati/aq-fase0`). The owner-review screenshots of AQ Tremolo live in `docs/aq-shots/`
  (`aq-tremolo-1x.png`, `-1.5x.png`, `-bypass-1x.png`, `-bypass-1.5x.png`, `-picker-640.png`) and in the main
  workspace `risultati/aq-fase0/`.
- To capture your own plugin in `aq-ui`, copy `examples/render.rs`'s `render_at`/`drive_telemetry` pattern in your tests: create
  the binding (first open is already preset 0), feed `binding.telemetry`, call
  `ed.render_view(&mut canvas, &binding.model())` on a `Canvas::new(w*scale, h*scale, scale)`, `save_png`.
  `Canvas::decode_png` verifies the PNG.

---

## 13. DSP audit template

The UI/visual harness is this crate's job; the DSP audit orchestration lives in `aq-suite`. The reusable measurement
helpers are in **`aq_ui::dsp_audit`** (`plugins/aq-ui/src/dsp_audit.rs`): copy the test template below into your
plugin crate and fill in how to build the DSP, feed input, apply steps and run bypass.

```rust
use aq_ui::dsp_audit::*;

#[test]
fn dsp_audit() {
    // 1. Sample rates × buffer sizes (including 1, 7, 137): finite, no denormals, bounded, no clicks.
    for &rate in &RATES {
        for &block in &BUFFERS {
            let mut dsp = MyDsp::new(rate);
            let input = test_signal(rate, 4096, 11);
            let out = run_in_blocks(&mut dsp, &input, block); // your helper: split in `block` frames, interleave L/R
            assert_clean(&format!("{rate} Hz / {block} frames"), &out);
            assert_no_click(&format!("{rate} Hz / {block} frames"), &out, 0.8);
        }
    }
    // 2. Every setting at both ends, moved while the sound plays: no NaN/inf, no runaway (steps are the same Vec<i32>
    //    the wrapper gets from binding.steps(); bypass step 0, hq step low/high).
    for k in 0..PARAMS.len() {
        for step in [0, 1] {
            let mut steps = starts();
            steps[k] = step;
            // dsp.set(&steps); run 2048 frames; assert_clean(...)
        }
    }
    // 3. Bypass transparent: null test ≤ -120 dB and the declared latency matches the impulse peak.
    let dry = test_signal(48_000.0, 8192, 7);
    let wet = run_bypass(&mut MyDsp::new(48_000.0), &dry); // bypass = transparent, latency compensated
    assert_bypass_transparent("bypass", &dry, &wet, -120.0);
    let ir = impulse_response(&mut MyDsp::new(48_000.0)); // feed [1, 0, 0, …]
    assert_latency("PDC", 0, &ir);                        // reported latency in samples
    // 4. reset() leaves silence; a new instance is deterministic.
    let mut dsp = MyDsp::new(48_000.0);
    let _ = run(&mut dsp, &test_signal(48_000.0, 4096, 3));
    dsp.reset();
    let rest = run(&mut dsp, &vec![0.0; 4096]);
    assert_silent("after reset", &rest, -100.0);
    // 5. Instruments: note on/off, velocity, pitch bend, CC1, sustain CC64, polyphony → no stuck note;
    //    assert_audible(&out, -50.0) for a held chord and assert_silent after all notes end.
}
```

Helpers: `RATES = [44100, 48000, 88200, 96000, 192000]`, `BUFFERS = [32, 64, 128, 512, 2048, 1, 7, 137]`,
`is_denormal`, `denormal_count`, `non_finite_count`, `max_abs`, `rms`, `peak_db`, `rms_db`, `max_step`,
`null_db`, `latency_of_impulse`, `check_clean`, `assert_clean`, `assert_no_click`, `assert_silent`,
`assert_bypass_transparent`, `assert_latency`, `assert_audible`, `test_signal`. The helpers themselves are unit-tested
in `aq-ui`. PDC: report `latency()` from your DSP through the runtime's `context.set_latency_samples` and make the
bypassed path latency-compensated.

---

## 14. Tests

```bash
# From the worktree, with the shared build environment:
source ../../../ambiente.sh                      # (from plugins/aq-ui) or the absolute path
export OPENSTUDIO_USER_DIR=$(mktemp -d)          # never touch the owner's profile
cargo test -p aq-ui --offline -j 6
cargo test -p aquila-fx --lib --offline -j 6
cargo test -p aquila-synths --lib --offline -j 6
cargo test -p lemon-small-fx --lib --offline -j 6
```

`plugins/aq-ui/tests/contract.rs` covers, against the frozen API and the four demo specs:

- `demos_validate_and_cover_all_four_formats` — all specs validate, sizes/families match the brief, every parameter is
  reachable, every plugin resolves to a real effective visualiser (never `None`), preset minimums (≥8 FX / ≥20
  instruments), palette hex table.
- `spec_validation_catches_broken_declarations`.
- `layout_hit_regions_are_in_bounds_without_overlap_for_all_sizes_and_scales` — 4 sizes × 4 scales: no layout issues,
  all hit regions in bounds, pairwise disjoint (keys excepted), header regions inside 44 px, preset menu centred,
  scale control 3 segments / 1 compact pill, plot inside margins.
- `instrument_keyboard_and_tabs_layout_holds_at_every_scale` — tabs × scales, keys in bounds, collapsing frees room.
- `every_chrome_control_changes_expected_state_or_parameters` — power, three-step HQ cycles 1× → 2× → 4× → 1× with a
  widened pill whose label repaints at each step, two-state HQ keeps the 32 px pill and toggles, scale (segmented +
  compact cycle), `Shared::ui_scale`, `FxEditor::size()`, host resize calls.
- `knobs_reset_drag_fine_wheel_and_right_click_menu_fallback` — drag travel, Shift and Ctrl fine, wheel, double-click
  reset to default, right-click falls through to the generic menu, host begin/set/end balance.
- `choices_switches_diagnostics_and_menus_edit_real_params` — segmented choices (4 and 2 options), switch, diagnostic
  pill, wheel over choice, 5-option menu popup + row pick.
- `tabs_and_macros_show_the_right_controls` — Edit/Mod/FX contents, Easy View knobs present, macro drag edits params.
- `preset_apply_resets_all_parameters_and_reads_back` — host receives all n writes with exact normalised values;
  bypass/hq reset; dirty cleared; read-back through model/text; next/prev/wrap.
- `preset_popup_lists_scrolls_and_applies_rows` — scrollable popup, row bounds, wheel scroll, row apply, outside click,
  pill toggle, close button.
- `host_parameter_edits_mark_dirty_and_can_be_cleared` — `mark_dirty`, `set_dirty(false)`, automatic detection.
- `first_open_is_clean_and_plays_preset_zero_in_every_demo` — all four demos without `apply_preset`: clean, preset
  index 0, `steps() == presets[0].steps`, every `params.p[k].value()` / live value / text matches, raw and exported
  state agree, first paint stays clean with no layout issues.
- `first_open_render_is_identical_to_explicitly_applying_preset_zero` — whole-frame pixel diff is 0 between first open
  and an explicit `apply_preset(0)`.
- `first_open_host_state_is_valid_and_parameter_writes_still_reach_the_host` — host save payload (plain `ParamValue`
  per parameter + `serialize_fields` raw hex) matches preset 0, loads into a fresh instance, and a choice edit still
  writes the exact normalised host value (0.75) with a balanced begin/end gesture.
- `direct_editor_construction_rebases_fresh_params_and_pre_shared_params_stay_truthful` — `AqEditor::new` rebases a
  uniquely owned `FxParams`; a pre-shared `Arc` is not mutated and is marked modified.
- `right_click_on_parameter_controls_is_left_to_the_host_menu` — non-left clicks on choice segments, switches, menus,
  diagnostics, knobs and HQ return `false` with no edit, popup or host write, and every one publishes a
  `Target::Choice`/`Knob` at the same rect; left clicks still act; right clicks on power / preset menu / preset next
  keep working.
- `axis_labels_and_channel_legend_clear_the_wcag_contrast_floor` — WCAG relative-luminance audit: `TEXT_AXIS` and
  `TEXT_SECONDARY` ≥ 4.5:1 on both glass tones, readout label over `#151922` ≥ 4.5:1, old `TEXT_DISABLED` < 4.5:1,
  and every family accent/secondary ≥ 4.5:1 on glass.
- `rendered_axis_ticks_and_scope_legend_are_bright_enough_in_pixels` — draws the real wide meter and scope and measures
  the brightest glyph pixels against the glass background (≥ 4.5:1).
- `header_and_body_hits_respect_the_20px_side_margins_at_every_size` — all demos at 1× and 1.5×: every hit starts at
  x ≥ 20 and ends at x ≤ w − 20; power ring starts at 20; the rightmost header control ends on the margin (w − 20
  compact cycling pill, w − 22 segmented scale segments inside the 20 px pill).
- `ab_compare_snapshots_and_copy_use_real_parameter_steps` — edits in A, switch B restores B, switch A restores edit,
  A→B copies A and selects B, independent edits, A→B while on B, preset resets both slots.
- `bypass_dims_arcs_and_curves_but_keeps_labels_readable` — at 1× and 1.5×: arc mean luma drops, labels/value text
  pixel-identical, scope dims, power ring loses saturation; `dim()` alpha = 89.
- `keyboard_range_36_84_draws_29_white_and_20_black_keys_in_range` — direct `aq_chrome::key_rects` audit: 29 white +
  20 black = 49 keys, unique/complete notes 36..=84, none outside the range, white key width ~29 px, hit-testing and
  velocity, reversed/0..127 clamping, and the real instrument frame exposes 49 key regions in 36..=84.
- `all_four_formats_fill_the_bottom_margin_with_aligned_full_rows` — all four demos (and every instrument tab) at
  1×/1.25×/1.5×/2×: content ends on the 20 px bottom margin (`cards` / `visualizer` / `keyboard`), cards share one
  bottom, every row starts at col 0, fills the card's inner right edge, all rows have equal column width, column x
  positions align across rows, expected columns (4 / 4 / 4 / 7-5-5) and widget cell geometry.
- `conditional_controls_are_attenuated_but_still_operable` — `AqDimRule` dims Mode while Sync = Free and Mix while
  Sync = Tempo (peak ink luma drops > 20 %), dimmed Mode segment click and dimmed Mix wheel still change the real
  parameters, and invalid rules (unknown ids, self-dependency, step outside range, chrome parameter) fail validation.
- `visualizer_none_falls_back_to_a_real_meter_or_scope` — standard spec with `Visualizer::None` resolves to `Meter`
  (signal drives it, constant telemetry stays identical), instrument spec resolves to `Scope`, `AqLayout::rack()`
  resolves to the fallback; no issues.
- `header_hairline_is_continuous_and_not_a_progress_bar` — left/middle/right header-bottom bands are uniform, the
  accent hairline is present but subtle (max luma 130..300 vs the old ~390 bar), header controls stay inside 44 px.
- `custom_draw_hook_can_read_extra_telemetry_readouts` — a hook draws from `extra_readout(0)` and follows slot changes.
- `telemetry::tests::extra_readout_slots_round_trip_and_reset` — two slots, NaN/unset, out-of-range ignore, reset.
- `keyboard_plays_real_notes_with_velocity_and_shows_midi_state` — press/release, velocity from key position, slide,
  quick click count semantics, `show_notes`/`set_velocity` repaint keys, clearing returns to unlit, bypass keeps notes.
- `real_signal_telemetry_drives_meters_without_fake_animation` — idle frame identical twice, signal changes meter
  pixels, constant telemetry identical, reset returns to idle, GR moves the GR bar and badge.
- `scope_trace_and_spectrum_visualisers_use_real_telemetry` — scope presence/silence, spectrum behind EQ curve, RBJ
  curve response to real parameter values, lifted bell changes curve pixels.
- `custom_draw_hook_replaces_the_visualiser_inside_the_template` — hook called, reads physical params, follows edits,
  respects bypass via `ink`.
- `screenshots_are_produced_at_both_scales_bypass_and_640px_picker` — valid PNGs with exact dimensions at 1×, 1.5×,
  bypass, 640 px; bypass differs from active.
- `binding_exposes_live_steps_and_editor_box_matches_shared_state`, `telemetry_bridge_and_model_are_consistent`.

Unit tests in `aq-ui/src`: telemetry round-trips/ring order/notes+keyboard; dsp_audit helpers; preset bank basics.
`cargo test -p aq-ui --offline -j 6` → **44 passed, 0 failed** (10 unit + 34 contract; 3 ignored doctests) after the
visual-audit round 1 fixes. AQ Tremolo (`cargo test -p aq-suite --offline --lib aq_tremolo`) → **7 passed, 0 failed**,
including the first-open test (no `apply_preset`: `Classic Optical`, Stereo = Mono, `params.p[phase].value() == 0`,
`AqFxCore` opens on the same clean preset 0), the symmetric 4+4 row audit (`depth` above `output`, card ends at y = 340)
and the real-phase visualiser test (L phase 0.1 / R phase 0.35 after 0.1 s at 1 Hz with 90°, marker repaint and bypass
dimming). After merging `lavoro/aq-suite` (`e2a0d547`): `cargo test -p aq-suite --lib` → 90 passed, 1 failed (pre-existing
at merge time, outside aq-ui: `registry::tests::every_active_factory_preset_file_matches_and_is_complete` reports the
AQ Workstation `.ospreset` files not yet regenerated after the preset-scale change in `52c87ac0`);
`cargo test -p aq-suite --test core_contract` → 3 passed; `cargo test -p aquila-fx --lib` → 56 passed (4 ignored);
`cargo test -p aquila-synths --lib` → 14 passed.

---

## 15. Existing ML panels

No existing effect or synth changes behaviour (default header, layout and tests untouched):

- `aquila-fx/src/panel.rs`: `glass_well`, `readout_badge`, `modern_knob_as`, `modern_choice`, `modern_switch` now
  delegate to `aq_chrome`, so ML panels and AQ plugins literally share the same widgets. New opt-in
  `Panel::aq_header(&AqHeaderSpec) -> AqHeaderHits` draws the unified 44 px header on any `Panel`.
- `aquila-synths` re-exports `aquila_fx::aq_chrome` (usable from `Synth::draw` via `Panel::aq_header` and the
  `aq_chrome::draw_*` helpers).
- `lemon-small-fx`: `Shared::ui_scale` (+ `ui_scale()` / `set_ui_scale()`), scaled `FxEditor::size()`, and
  `Extension::drag_delta` + pointer lock for extension-owned drags (used by AQ knobs). Existing effects never set
  `ui_scale` and never implement `drag_delta`, so their behaviour is unchanged.

---

## 16. Limitations & known issues

- **`Visualizer::None`** is an automatic fallback (meter for effects, scope for instruments), not "no visualiser".
  Plugins that want a plugin-specific graph keep a visualiser kind and use `with_custom`; AQ Tremolo is the reference.
- **Conditional controls** (`AqDimRule`) only change the look (label, value, arc / pill / switch alpha); the parameter,
  hit region, wheel/drag behaviour and host writes are identical to an enabled control. Dimming never dirties the
  preset by itself. Rules target control-grid parameters only (not macros/diagnostics/HQ/power); one dimensional state
  per control is evaluated live from the model on every paint.
- **Extra readout slots** are exactly two floats (`extra_readout(0/1)`, NaN = unset); the runtime sink maps
  `readout::EXTRA_1/2`. Custom visualisers can read them; the built-in `Readout` enum has no generic extra pill — show
  plugin-specific numbers as `Readout::Param(id)` (formatted parameter text) or draw them in the plot.
- **Host resize for scale**: see §11. `request_resize()` is best effort; the editor resizes its own surface and
  renders at any logical zoom, but a host that refuses to grow the outer window will clip the 125 %/150 % surface.
  Reopening the window uses the new size.
- **Keyboard input** is mouse/touch only (no computer-keyboard note mapping in the editor; host MIDI works through
  the plugin). Key velocity comes from the vertical position on the key (0.35 at the back → 1.0 at the front).
- **Preset popup** scrolls with the mouse wheel and the scrollbar is indicative (not draggable); no keyboard
  navigation/type-ahead. Row height 28 px; 24 presets at 580 px show ~13 rows then scroll.
- **Choice popup** for > 4 options opens on click; not a native OS menu.
- **Type-in / automation clips** for parameters remain available through the right-click parameter menu provided by
  the shared `FxEditor` (`Logic`), not through the AQ widgets themselves.
- **AqEditor UI state** (current preset index, A/B snapshots, dirty, tab, popup, zoom) is process-local, not persisted;
  host save/restore remains `FxParams` (parameters + raw state). On first open preset 0 is applied to the real host
  parameters and raw state (`is_dirty() == false`); the canonical path is `AqBinding::new`. `AqEditor::new` can only
  rebase a uniquely owned `FxParams`: if the caller already shared the `Arc` and its values differ from preset 0, the
  chrome truthfully shows `*` until the host loads or a preset is applied.
- **Dimmed conditional controls** (`AqDimRule`) are deliberately attenuated (42 % alpha, hover slightly lifts) and their
  text can fall below 4.5:1 while inactive; they remain fully operable and are not used for axis ticks or labels.
- **No sub-10 px text**: axis ticks are 10 px, knob labels 11 px, values 12 px, readout labels 11 px / values 12 px bold,
  chart/top-bar/card titles 11 px bold. Dense grids keep 11 px knob labels; raising them would overflow the 4-column
  compact grid.
- **Telemetry scope/spectrum/trace** are sized for the built-in visualisers (`SCOPE_LEN 256`, `SPECTRUM_BINS 48`,
  `TRACE_LEN 304`); custom hooks can read them but not resize them.
- **No scroll inside control cards**: pages that overflow the height report a layout issue (and the harness fails) —
  split across tabs/cards or reduce columns. This is deliberate so no test or screenshot ever shows clipped text.
- **Window scale on Windows** uses `SetWindowPos` on the embedded child window; if the host frame does not follow,
  the same clipping limitation as above applies.
- **`aq-ui` is the only owner of `aq_chrome`/`panel`/`lemon-small-fx` changes**; do not fork the chrome into a plugin
  crate. Report missing hooks to the lead/Design System Owner.
- **`Model::plain` is a step, not a physical value** (existing `lemon-small-fx` convention); use `Param::value` /
  `AqPaint::value` for Hz/dB/ms/% in custom curves. The built-in EQ curve, harness and tests do this correctly.
- **Palette**: the family accent pair is fixed by `Family`; instruments choose their family from the brief's table
  (`Piano`, `Keys`, `Drums`, `Bass`, `Strings`, `Guitar`, `World`, `Vocal`, `Mello`, `Synth`, `Workstation`). If a
  category needs a different accent, ask the Design System Owner rather than hard-coding colours in a plugin.
- **`Example render`** telemetry is simulated audio (deterministic sines/noise/DFT) fed through the same public API
  the audio thread uses; it is not a measurement of the plugin DSP. The real DSP audit is the worker's job (§13).
