# `aq-dsp` — AQ Suite shared DSP toolkit

Shared, sample-rate-aware DSP crate for the 91 plugins of the AQ Suite.
License: **GPL-3.0-or-later** (AQUILA contributors, 2026). Original Rust code; only
dependency is `realfft 3.5` (MIT/Apache-2.0, already in the workspace lockfile).

The crate is deliberately plugin-agnostic: it contains no UI, presets, parameter state or
host glue. Plugin crates depend on it and wrap the concrete structs below.

## Quick start

```toml
# plugins/aq-<slug>/Cargo.toml
[dependencies]
aq-dsp = { path = "../aq-dsp" }
```

```rust
use aq_dsp::dynamics::{Compressor, CompressorParams, DetectorKind};
use aq_dsp::loudness::LoudnessMeter;
use aq_dsp::color::{Oversampler, OversampleFactor};

let fs = 48_000.0;
let mut comp = Compressor::new(fs, CompressorParams {
    threshold_db: -18.0, ratio: 4.0, attack_ms: 10.0, release_ms: 100.0,
    knee_db: 6.0, lookahead_ms: 2.0, detector: DetectorKind::Rms, ..Default::default()
});
// PDC reported to the host: `comp.latency_samples()` (96 at 48 kHz for 2 ms look-ahead).
let (l, r) = comp.process_stereo(l_in, r_in);

// Saturation at 4x with exact 64-sample latency.
let mut os = Oversampler::new(OversampleFactor::X4, 2);
let (l, r) = os.process_stereo(l, r, |x| (x * 2.5).tanh());

// BS.1770 / EBU R128 metering.
let mut meter = LoudnessMeter::new(fs, 2);
meter.process_frame(&[l, r]);
meter.finish(); // after the last sample of a clip
let reading = meter.reading(); // momentary, short-term, integrated, LRA, true peak, PLR
```

## Design contract

* **Sample-rate aware.** Every stateful processor takes the sample rate at construction
  (or per call for stateless filters). Create a new instance when the host changes rate.
  Tested at 44.1, 48, 88.2, 96 and 192 kHz (plus 32 kHz and non-standard rates in edge cases).
* **Precision.** Audio I/O is `f32`; recursive filter state, coefficients and meter
  accumulation are `f64`. Denormal tails are flushed (`1e-20` in f32 states, `1e-30` in f64).
* **NaN-proof.** Non-finite input is sanitized to zero at every entry point; non-finite
  parameters are clamped to safe defaults; extreme parameters never panic or return NaN/inf.
  Every processor is exercised with NaN/±inf/extreme inputs in the unit and audit tests.
* **Reset.** Every stateful processor has `reset()` that clears audio state (and returns
  silence / `-inf` readings). `reset()` does not re-allocate.
* **Allocation.** All state is allocated in constructors (or documented reconfiguration
  calls such as `ModalBank::set_modes`, `ResonatorBank::set_modes`,
  `Fdn::set_size_ms` is allocation-free, `SympatheticBank::set_root` rebuilds Vecs,
  `LoudnessMeter` grows 10 Hz statistics vectors at 100 ms block boundaries, and
  `KarplusStrong::pluck` writes a preallocated excitation buffer). Per-sample processing
  never allocates.
* **Bypass.** `aq_dsp::Bypass` and `copy_bypass` are bit-exact (NaN included). 
  `Oversampler::set_bypass(true)` copies inputs unchanged and reports bypass state.
* **Units.** Frequency in Hz; times in seconds unless the name ends in `_ms`; gains in dB
  (amplitude dB = 20 log10); Q dimensionless; delays in samples unless `_ms`; loudness in
  LUFS/LKFS, LRA in LU, true peak in dBTP; stereo pan `-1..1`.
* **Portability.** `#![forbid(unsafe_code)]`; std only; no platform-specific code.

## Module map

| Module | Contents | Key types |
| --- | --- | --- |
| `math` | dB/note/Hz conversions, clamps, pan, `Smoother` (one-pole/linear/jump), PCG32 `Rng`, white/pink/brown `Noise`, `DcBlocker`, `Safety`/`soft_limit`, `Complex` | `Smoother`, `Rng`, `Noise`, `DcBlocker`, `Safety` |
| `filter` | TPT/ZDF SVF (LP/BP/HP/notch/peak/all-pass + bell EQ), bilinear biquads (shelf/peak/LP/HP/BP/notch/all-pass), TPT one-pole LP/HP, 4-pole ladder, tilt EQ, 3-band tone stack, 31-band graphic EQ, analytic responses | `Svf`, `SvfParams`, `TptBiquad`, `BiquadCoeffs`, `OnePole`, `Ladder`, `TiltEq`, `ThreeBandEq`, `GraphicEq` |
| `delay` | Fractional delay line (linear/cubic), modulated delay, chorus, vibrato, feedback comb, Schroeder all-pass, multi-tap early reflections, 8/16-line Hadamard FDN, plate, room, spring, granular pitch shifter, shimmer | `DelayLine`, `Chorus`, `Vibrato`, `Comb`, `AllpassDiffuser`, `MultiTapDelay`, `Fdn8`, `Fdn16`, `Plate`, `Room`, `Spring`, `PitchShifter`, `Shimmer` |
| `osc` | PolyBLEP saw/square + PolyBLAMP triangle, sine, mip-mapped wavetable morph, supersaw/unison, LFO shapes, tempo/beat sync, ADSR (exp/linear), slew/ramp follower, glide, pitch bend | `Oscillator`, `WaveTable`, `WavetableOsc`, `Supersaw`, `Lfo`, `TempoSync`, `Adsr`, `SlewLimiter`, `Glide`, `PitchBend` |
| `color` | Waveshapers (tanh/soft-clip/cubic/hard/fold/diode/tube), tape hysteresis, complementary pre/de-emphasis, bit-depth reduction, dither, jitter, sample-rate reducer, bit crusher, polyphase oversampler 2×/4×/8×/16×, hold/drop mode | `Waveshaper`, `TapeHysteresis`, `PreEmphasis`, `DeEmphasis`, `BitDepth`, `Dither`, `Jitter`, `SampleRateReducer`, `BitCrusher`, `Oversampler` |
| `dynamics` | Peak/RMS/true-peak detectors, ballistics, envelope follower, look-ahead delay, compressor, expander, gate, brickwall look-ahead limiter, duck follower, transfer-curve helpers | `Compressor`, `Expander`, `Gate`, `Limiter`, `EnvelopeFollower`, `TruePeakDetector`, `Lookahead`, `DuckFollower` |
| `loudness` | ITU-R BS.1770-5 / EBU R128: K-weighting derivation, momentary (400 ms), short-term (3 s), integrated (gated), LRA (EBU Tech 3342), true peak, PLR, channel weights, 5.1 weights | `LoudnessMeter`, `KWeightingCoeffs`, `KWeightingFilter`, `LoudnessReading`, `plr` |
| `fft` | `realfft` wrapper, windows (Hann/Hamming/Blackman/Blackman-Harris/FlatTop/Kaiser), streaming STFT with overlap-add, windowed-sinc FIR design, `FirFilter`, FFT block convolver, constant-Q bank | `RealFft`, `SpectralProcessor`, `FirFilter`, `FftConvolver`, `ConstantQBank`, `WindowKind` |
| `physical` | Karplus–Strong/digital waveguide string + body, modal bank (inharmonic partials), two-mass membrane + kick/snare/tom/hi-hat/clap drums, wind/brass bore, formant bank, hammer excitation, resonator bank, sympathetic strings | `KarplusStrong`, `ModalBank`, `DrumModel`, `WindBore`, `FormantBank`, `HammerExcitation`, `SympatheticBank`, `ResonatorBank`, `BodyResonator` |
| `testutil` | Deterministic signals, level/spectral metrics, click/DC/finite/denormal scans, WAV/PCM writers | `sine`, `impulse`, `white_noise`, `rms`, `peak_db`, `null_difference_db`, `dominant_frequency`, `thd`, `click_detection`, `write_wav_*` |

`API.md` is the compact method list for workers.

## Equations, design choices and sources

### Filters

**TPT/ZDF SVF** (`Svf`, after Andrew Simper, Cytomic, *Linear Trapezoidal Integrated State
Variable Filter*, 2011; trapezoidal integration of the continuous SVF):

```text
g  = tan(pi fc / fs)                 k = 1/Q
a1 = 1 / (1 + g (g + k))             a2 = g a1        a3 = g a2
v3 = x - ic2eq
v1 = a1 ic1eq + a2 v3                v2 = ic2eq + a2 ic1eq + a3 v3
ic1eq = 2 v1 - ic1eq                 ic2eq = 2 v2 - ic2eq
low = v2   band = v1   high = x - k v1 - v2
notch = high + low   peak = high - low   allpass = x - 2 k v1
bell  = x + (A - 1) k band           A = 10^(gain_db/20)
```

`band` has resonant gain `Q` at the cutoff; `peak` is the classic `high - low` SVF output;
`bell` is a unity-gain peaking EQ (0 dB at DC/Nyquist, `gain_db` at the corner, Q bandwidth).
State is `f64`; `g` and coefficients stay bounded over `fc ∈ [0.5 Hz, 0.49 fs]`,
`Q ∈ [0.025, 1000]`, so per-sample modulation is stable. Allocation-free, zero latency.

**Biquads** (`TptBiquad`/`BiquadCoeffs`): Robert Bristow-Johnson cookbook formulas with the
bilinear transform and frequency pre-warping (`w0 = 2 pi fc/fs`), evaluated in `f64`
transposed direct-form II. Use for static shelves/peaks/pass/notch/all-pass; use `Svf` for
audio-rate modulation. `BiquadCoeffs::is_stable()` implements the quadratic Jury test.
Analytic responses are used throughout the tests and exposed to plugin UIs.

**One-pole** (`OnePole`): TPT trapezoidal one-pole, `G = g/(1+g)`, `v = (x - s) G`,
`low = v + s`, `s' = s + 2v`, `high = x - low`; 6 dB/oct.

**Ladder** (`Ladder`): four TPT one-pole stages solved as one zero-delay-feedback loop with
Newton iterations. Input pre-gain `d = 10^(drive_db/20)` saturates as `tanh(d x)/d`;
feedback saturates as `tanh(k y4)`:

```text
y = G^4 (x_sat - k tanh(y)) + S        S = state contribution
f(y) = y - G^4 x_sat + G^4 k tanh(y) - S;   f'(y) = 1 + G^4 k (1 - tanh^2 y) >= 1
```

Three Newton steps (quadratic convergence; derivative bounded below) then the four stages
are updated forward. Resonance `0..4.2`; at high resonance the nonlinearity limits the
self-oscillation, so the output stays bounded even at 48 dB drive.

**Tilt / 3-band / graphic EQ**: tilt = low shelf + high shelf at the same pivot with
`±tilt/2 dB`; 3-band = low shelf + peak (Q≈0.9) + high shelf; graphic band = peak with
constant `Q = 4.3185` (`sqrt(2^(1/3))/(2^(1/3)-1)`), 31 ISO centres 20 Hz–20 kHz.

### Delay, reverb, pitch

**Fractional delay**: power-of-two ring buffer; `tap(n)` is `n` samples back from the newest
sample; linear interpolation and 4-point Catmull–Rom cubic (linear ramp exact for delay ≥1;
at delay <1 the missing future point is linearly extrapolated). `write` then `read_cubic(d)`
is an exact `d`-sample delay.

**FDN** (`Fdn8`/`Fdn16`): `N` delay lines with cubic fractional reads and per-line slow
modulation, one-pole damping low-pass, per-line feedback gains
`g_i = 10^(-3 * delay_i / rt60)`, and a normalized Sylvester–Hadamard mixing matrix
`H_ij = (-1)^popcount(i & j) / sqrt(N)` (`H H^T = I`). Input is injected with alternating
signs and scaled `1/sqrt(N)`; stereo outputs sum lines with two sign patterns. `Plate`
adds pre-delay + four Schroeder all-pass diffusers before an FDN16; `Room` adds a 7-tap
early-reflection pattern + FDN8 tail; `Spring` is three slightly detuned delay loops with
three cascade all-passes of dispersion, one-pole damping and decay. All reverb blocks
return **wet stereo only** (plugins mix dry/wet). No PDC latency: first output is the
direct/early response.

**Chorus/Vibrato**: quadrature modulated taps with feedback; 80 ms maximum delay.
**Comb**: read-before-write feedback comb with delay-1 compensation and damping; echoes
appear at the set delay. **AllpassDiffuser**: Schroeder all-pass
`v = x + g v[n-M]`, `y = -g v + v[n-M]`, lossless (unit impulse energy).

**PitchShifter**: two overlapping Hann-windowed delay taps; read delay ramps at
`1 - ratio` samples/sample with `delta = (1 - ratio)/window`; weights `sin²(πp)` and
`sin²(π(p+0.5))`; `ratio ∈ [0.25, 4]`. Inherent approximate latency
`base + window/2` (not PDC-compensated; building block). **Shimmer** wraps an FDN16 with
two PitchShifters in a soft-limited feedback path (default +12 st) for octave-up tails.

### Oscillators and modulation

**PolyBLEP** (E. Brandt, 2001) saw/square; square supports variable pulse width.
**Triangle** uses analytic PolyBLAMP corner corrections at phase 0 and 0.5 (integrated
PolyBLEP residual, zero-mean), so it is stateless and DC-free:
`tri = naive + 4 B(p) - 4 B(p+0.5)` with `B` the integrated residual.
Alias tests at 2741 Hz/48 kHz compare against naive saw/square and require > 12 dB (saw
> 75 %) reduction; measured in the unit tests.

**Wavetable**: tables built additively with mip levels `[256,128,64,32,16,8,4,2,1]`
harmonics, each normalized; level chosen so the highest harmonic stays below 0.45 fs.
`morph` linearly blends tables A and B, linear interpolation between table samples.

**Supersaw**: 1..16 PolyBLEP voices, detune spread ±`detune_cents`, equal-power stereo
spread, deterministic start phases, `gain / sqrt(N)` normalization.

**LFO**: sine/triangle/saw/square/sample-hold/smooth-random (20 ms one-pole smoother),
seeded RNG, bipolar ±1. **TempoSync** helpers: `rate_hz_for_beats`, `lfo_hz(NoteDivision)`,
`delay_ms`, `samples_for_beats`; 120 BPM quarter = 0.5 s, 4 beats = 0.5 Hz.

**ADSR**: linear or exponential; exponential attack aims at 1.2 and reaches 1.0 in
`attack_s`, decay/release use a 60 dB time constant; retrigger starts from the current level
(no step), release starts from current level. **SlewLimiter**: rise/fall ms (0 = instant).
**Glide**: one-pole in log-frequency (semitones) with `f64` state (exact settle).
**PitchBend**: ±range semitones with 5 ms smoothing; outputs semitones/ratio.

### Colour, conversion and oversampling

* Waveshapers: `Tanh`; `SoftClip = x/(1+|x|)`; `Cubic = x - x³/3` clamped ±2/3; `HardClip`;
  `Fold` triangle fold period 4; `Diode` asymmetric exponential (`+` saturates at 1,
  `-` at -0.5); `Tube = tanh(x + bias) - tanh(bias)` (bias default 0.3). Drive is linear
  pre-gain in dB; bias is subtracted at zero so zero-in → zero-out; mix/trim; all bounded.
* `TapeHysteresis`: `y[n] = tanh(g x[n] + a y[n-1] + b) - tanh(b)` with memory `a < 0.92`.
  Direction-dependent loop with bounded output; not a full Jiles–Atherton/Preisach model.
* `PreEmphasis`: `y[n] = (1+c) x[n] - c x[n-1]`, `c = tan(pi fc/fs)` or
  `c = (10^(boost/20) - 1)/2`; `DeEmphasis` is its exact algebraic inverse
  `x[n] = (y[n] + c x[n-1])/(1+c)`. Tested inverse error < 1e-4.
* `BitDepth`: mid-tread `q = 2^(1-bits)`, optional TPDF dither ±1 LSB
  (`next_tpdf = u1 - u2`); `bits >= 24` transparent; output clamped ±1.
* `SampleRateReducer`: zero-order hold at target rate; hold instants jittered by up to
  ±`amount` source samples; `Jitter` exposed separately. `BitCrusher` chains reducer +
  dither + bit depth.
* **Oversampler**: polyphase FIR, `L ∈ {2,4,8,16}`, `N = M L + 1` taps, `M` even (default
  64), Kaiser `β=10` window, cutoff `fc = 0.47/L` cycles per high-rate sample, taps
  normalized to DC gain 1 and upsampler scaled by `L`. Up path: `y[nL+p] = L Σ_r h[p+rL]
  x[n-r]`; down path: `z[n] = Σ_k h[k] v[nL-k]`. Total group delay:
  `2 × (M L / 2) = M L` high-rate samples = **`M` input samples**; `latency_samples()`
  returns `M` (default 64) in `Polyphase` mode. `OversamplingMode::Hold` is the
  zero-latency drop/hold comparison path (zero-order hold up, drop down; no anti-alias
  filter). Verified: impulse peak at exactly `M`; 9 kHz tanh at 48 kHz alias at 21 kHz
  reduced by > 80 dB at 4×; 2×/8×/16× alias tests pass.

### Dynamics and loudness

**Ballistics**: `coeff = 1 - exp(-1 / (tau fs))` (63 % in `tau`; 0 ms → instant).
Gain reduction is smoothed in dB (attack when reduction increases), with a rolling maximum
of the target reduction over the look-ahead window so a transient cannot release before
its delayed audio reaches the output. Audio is delayed by `round(lookahead_ms fs/1000)`
samples; detector sees the input immediately; `latency_samples()` equals the delay.

**Curves** (level in dB, threshold `T`, ratio `R`, knee `K`):
```text
compressor: over = L - T
  over <= -K/2 : 0
  over >=  K/2 : over (1 - 1/R)
  otherwise    : (1 - 1/R) (over + K/2)^2 / (2K)
downward expander:
  over >=  K/2 : 0
  over <= -K/2 : -over (R - 1)
  otherwise    : (R - 1) (K/2 - over)^2 / (2K),  clamped to range_db
```
Detectors: instantaneous peak or one-pole RMS; stereo link uses max |L|,|R| for peak and
`sqrt((ms_L² + ms_R²)/2)` for RMS; sidechain high-pass is a one-pole high-pass (0 = off).
Gate: hysteresis around threshold, hold counter, opening time `attack_ms`, closing time
`release_ms`; effective hold is at least the look-ahead so a transient cannot close the
gate before its delayed audio leaves the delay line. `DuckFollower` is a stereo-linked
ducking helper with look-ahead.

**Limiter**: required gain `d = min(1, ceiling/|x|)`, rolling minimum over the look-ahead
window (monotonic queue, O(1) amortized), instantaneous attack / one-pole release, applied
to look-ahead-delayed audio. This guarantees output sample peak ≤ ceiling (verified on
sines, noise bursts and a 10× spike; linked and unlinked). Latency = rounded look-ahead.

**Loudness** (ITU-R BS.1770-5 / EBU R128):
* K-weighting: analog prototype + bilinear pre-warping (see `KWeightingCoeffs::new`):
  stage 1 high shelf `f0=1681.974450955533 Hz`, `G=3.999843853973347 dB`,
  `Q=0.7071752369554196`, `Vb = Vh^0.4996667741545416`; stage 2 RLB high-pass
  `f0=38.13547087602444 Hz`, `Q=0.5003270373238773`, numerator `[1,-2,1]`
  matching the BS.1770 table. At 48 kHz the coefficients reproduce the BS.1770-5 Annex 1
  table to < 1e-11; other rates use the same prototype.
* `L_K = -0.691 + 10 log10(Σ_i G_i · mean_square(K(x_i)))`.
* 100 ms sub-blocks: momentary = last 4 (400 ms), short-term = last 30 (3 s),
  integrated = every 400 ms block (100 ms hop) gated: absolute −70 LKFS, then relative
  −10 LU below the absolute-gated mean.
* LRA (EBU Tech 3342): 3 s short-term values at 100 ms steps, absolute gate −70 LUFS,
  relative gate −20 LU below the absolute-gated mean, `P95 − P10` using the MATLAB
  reference index `round((n-1)p/100 + 1)`.
* True peak: per-channel 4× polyphase windowed-sinc interpolator (32 half-taps), maximum
  over all interpolated phases including the sample peak; `finish()` flushes the
  interpolation tail. PLR = true peak (dBTP) − integrated (LUFS).

**Verified references** (unit + audit tests):
* 48 kHz K-weighting table exact; K gain at 997 Hz = +0.691 dB; 20 Hz ≈ −13.3 dB;
  10 kHz ≈ +4.04 dB; 997 Hz 0 dBFS mono sine = −3.01 LKFS (BS.1770 note).
* 997 Hz stereo at −20 dBFS → −20.0 LUFS (momentary/short-term/integrated); EBU Tech 3341
  cases: 1 kHz stereo −23 dBFS → −23.0 LUFS; one channel only → −26.0 LUFS;
  −36 dBFS stereo → −36.0 LUFS.
* Gating: −20 dBFS for 10 s then −40 dBFS for 10 s → integrated −20.0 LUFS.
* EBU Tech 3342 LRA test 1 (20 s at −20 + 20 s at −30 dBFS) → LRA ≈ 10 LU (within ±1).
* True peak: fs/4 45°-phase sine reads ≈ 0 dBTP while sample peak is −3.01 dBFS.

### FFT / spectral

* `RealFft` uses `realfft` plans with preallocated scratch (`process_with_scratch`), so
  `forward`/`inverse` do not allocate. `forward` copies input into internal scratch and is
  unnormalized; `inverse` divides by `size`.
* Windows are periodic by default (DFT/STFT); `symmetric_window` is used for FIR design.
  Hann coherent gain 0.5, ENBW 1.5 bins; Blackman–Harris 4-term (−92 dB sidelobes).
* **SpectralProcessor**: Hann/other periodic window, `fft_size` power of two ≥ 16,
  `hop ≤ fft_size/2`; frames overlap-add with analysis+synthesis window and per-position
  normalization `cola[j] = Σ_k w²[j + kH]` (handles hop that does not divide N). Analysis
  is pre-rolled in whole hops so the first emitted block has all overlapping frames; output
  latency is exactly `fft_size - 1` samples for any hop and block size. Identity closure
  reconstructs the input (tested to < 2e-4 at 48 kHz, impulse peak exactly at
  `delay + fft_size - 1`). `process_block`/`process_in_place` call the closure with the
  mutable complex spectrum; `stft_process_offline` is a convenience wrapper that removes
  latency and allocates.
* **FIR design**: windowed-sinc low-pass, `h[n] = 2 fc sinc(2 fc (n-M)) w[n]` with
  `fc = cutoff/fs`, odd tap count (even requests rounded up), DC normalized; high-pass and
  band-stop by spectral inversion; band-pass as difference of two low-passes. Symmetric →
  linear phase; `FirFilter::latency_samples() = (taps-1)/2`. Kaiser β=8.6 default
  convenience. 129-tap 4 kHz low-pass at 48 kHz: 500 Hz flat (<0.15 dB), 4 kHz −6 dB,
  12 kHz < −60 dB.
* **FftConvolver**: pre-transformed IR, FFT size `next_power_of_two(ir_len + B - 1)`,
  overlap-add in blocks of `B` (power of two 16..4096, default 256), output delayed by
  exactly `B` samples; arbitrary block sizes produce identical output. For long cabinet
  IRs/reverbs; direct `FirFilter` is better for short taps.
* **ConstantQBank**: log-spaced TPT SVF band-passes, `Q = 1/(2^(1/B)-1)`, normalized band
  gains, one-pole smoothed magnitude, `O(bands)` per sample; used by Spectrum Lab / CQT
  displays. Not an FFT-based CQT; base-rate processing.

### Physical models

* **Karplus–Strong** (`KarplusStrong`/`DigitalWaveguideString`): loop delay
  `D = fs/f0 - 1 - b` samples with read-before-write compensation, plus two-point loss
  filter `(1-b) s + b s_prev` (`b = (1-brightness)/2`, group delay ≈ `b`); total loop delay
  `fs/f0`. Loop gain `10^(-3/(t60 f0))`. Pick comb on the noise burst:
  `e[n] -= e[n - round(pick·period)]`. Optional `BodyResonator` presets (guitar/violin/
  piano) mixed by `body_mix`. `pluck(velocity)` is deterministic per seed and resets the
  loop; `process(x)` injects external excitation. Pitch tested via autocorrelation at
  110/220/440/880 Hz (< 1 % error); decay and pick-position/damping colour tested.
* **ModalBank**: struck decaying sinusoids `a_i e^(-6.9078 t/d_i) sin(2π f_i t + φ_i)`.
  `harmonic_modes(f0, count, B, decay, brightness, damping)` sets
  `f_i = i f0 sqrt(1 + B i²)`, gains `∝ i^-p` (`p = 0.5 + 2.5(1-brightness)`), normalized,
  `decay_i = decay/(1 + damping(i-1))`. `set_modes` accepts per-mode
  frequency/decay/gain/phase; `strike`/`add_strike`; `partial_frequency` helper. Tested
  pitch, harmonicity, inharmonic partial, T60 decay, stability.
* **Drums**: `DrumModel` (Kick/Snare/Tom/HiHat/Clap) = modal membrane partials from
  circular-membrane ratios (1, 1.59, 2.14), pitch envelope, band/high-pass noise
  (wires/hats/beater), clap multi-burst noise, `tanh` drive. `TwoMassMembrane` is a
  separate coupled two-mass spring–damper model (semi-implicit Euler) for kick/tom thump.
* **WindBore**: fractional delay + two-point loss + T60 gain + saturating reflection
  `tanh(g·loop_gain·filtered·drive)/drive`; external excitation input; tested tuning
  110/220/440 Hz and saturation stability.
* **FormantBank**: five parallel TPT SVF band-passes at vowel formants
  (A/E/I/O/U adult table), bandwidth → Q, per-sample smoothed targets (8 ms default),
  normalized band gain, `morph(a,b,t)`, `set_formants`, `snap_to_target`. Tested vowel
  selectivity at F1/F2 and morph continuity.
* **HammerExcitation**: one-pole low-passed white-noise burst with exponential decay
  (`decay_ms`, `brightness` → 400 Hz..10 kHz cutoff), trigger velocity.
* **ResonatorBank / SympatheticBank**: parallel normalized band-pass resonators;
  sympathetic bank tuned to `root·k·sqrt(1 + B k²)`, high Q (80), pedal-scaled input.

## Latency / PDC summary

| Processor | Reported latency | Notes |
| --- | --- | --- |
| `Svf`, `TptBiquad`, `OnePole`, `Ladder`, `TiltEq`, `ThreeBandEq`, `GraphicEq`, `Waveshaper`, `TapeHysteresis`, `PreEmphasis`/`DeEmphasis`, `BitDepth`, `SampleRateReducer`, `Chorus`, `Vibrato`, `Comb`, `AllpassDiffuser`, `Fdn*`, `Plate`, `Room`, `Spring`, `Shimmer`, `Oscillator`, `Supersaw`, `Lfo`, `Adsr`, `Glide`, `PitchBend`, physical models | 0 | Zero-latency processing; reverbs return wet output with no PDC. |
| `Oversampler` (`OversamplingMode::Polyphase`) | `half_taps` input samples (default 64) | Exact for 2×/4×/8×/16×; custom `with_half_taps`; `Hold` mode = 0. |
| `Lookahead`, `Compressor`, `Expander`, `Gate`, `Limiter` | `round(lookahead_ms · fs / 1000)` | Exact; `latency_samples()` returns it. |
| `TruePeakDetector` | causal interpolation window (`latency_samples() = 16`) | Meter only; `finish()` flushes tail. |
| `FirFilter` (designed odd taps) | `(taps - 1) / 2` | Linear phase when taps symmetric. |
| `FftConvolver` | `block_size` | Rounded power of two 16..4096. |
| `SpectralProcessor` | `fft_size - 1` | Uniform for any hop/block size; pre-rolled analysis. |
| `PitchShifter` | ≈ `3 + window/2` samples inherent | Building block inside Shimmer; not PDC-compensated. |

Plugins must report these latencies to the host (PDC) and add them to any declared plugin
delay. Bypass paths are bit-exact and do not carry latency; use host/plugin delay
compensation consistently.

## Tests

```bash
cargo test -p aq-dsp --offline -j 6
```

Current result: **104 unit tests + 10 cross-module audit tests + 2 doctests = 116 passed,
0 failed**, no warnings. `cargo fmt -p aq-dsp` is clean.

Coverage highlights per module:

* `math`: conversions, NaN-safe clamps, smoother time constant/linear rate, PCG
  determinism/Gaussian statistics, noise bounds/DC, DC blocker, soft safety.
* `filter`: SVF simulated vs analytic response at Q 0.5–8, cutoff points, bell gain exact,
  extreme modulation finite/bounded, all-pass unity; biquad shapes/shelves/peaks,
  stability at extremes; one-pole; ladder cutoff/slope/resonance/algebraic stability;
  tilt pivot; 3-band independence; 31-band graphic EQ.
* `delay`: interpolation accuracy, chorus/vibrato, comb echo timing, all-pass energy,
  multi-tap timing, FDN RT60/stereo, FDN16 extremes, plate/room/spring decay/stereo/reset,
  pitch shifter octaves, shimmer bounded/reset.
* `osc`: waveform shape/RMS/pitch, extreme frequency/phase, alias energy reduction
  (saw/square), pulse width, triangle harmonics, wavetable morph/mipmaps, supersaw stereo,
  LFO shapes/S&H, tempo sync, ADSR stages/click-free/linear timing, slew/glide/pitch bend.
* `color`: shaper bounds/oddness/harmonics, tube even harmonics, mix/output gain, tape
  hysteresis direction + history + reset, exact pre/de inverse, bit depth step/dither,
  SR reducer hold/jitter, oversampler exact latency for all factors/custom taps, identity
  passband, channel independence, bypass, Hold mode, 4×/2×/8×/16× alias suppression.
* `dynamics`: ballistics, peak/RMS/followers, true-peak inter-sample test, look-ahead
  exactness, compressor curve/knee/attack/release/stereo link/sidechain/latency, expander
  curve/behaviour, gate hold/hysteresis/sidechain/link, limiter ceiling guarantee on
  sines/noise/spikes + linked/unlinked + release + reset, duck follower.
* `loudness`: 48 kHz ITU table exact; 44.1–192 kHz derivation; K filter vs analytic
  response; EBU 3341 tones; gating; EBU 3342 LRA case 1 + synthetic distributions;
  transient true peak; PLR; channel weights/planar/interleaved equivalence; all standard
  rates; 1-sample frames and partial blocks.
* `fft`: windows, realfft roundtrip/magnitudes (power-of-two and 100-point), STFT identity
  at three sizes, odd block sizes, spectral band removal, FIR shapes/latency/impulse,
  convolver vs direct convolution, CQT centre peak.
* `physical`: body colouring, string tuning at 4 pitches/decay/pick/damping, modal
  partial frequencies/harmonicity/decay/stability, all five drum kinds + two-mass membrane,
  bore tuning/saturation, formant vowels/morph, hammer decay/brightness, sympathetic and
  resonator banks.
* `testutil`: deterministic generators, level/null metrics, click/denormal/finite scans,
  delay estimation, spectral metrics (dominant frequency/centroid/THD), WAV headers and
  payloads for mono/stereo i16/f32, clamping/non-finite handling.
* `tests/audit.rs`: every processor at 44.1/48/88.2/96/192 kHz; odd block sizes
  (1, 7, 137, 509) sample-accurate vs single-block; reset-to-silence for all processors;
  NaN/±inf/1e30 never poison state; exact latency contracts (look-ahead/limiter/comp/exp/
  gate/oversampler/STFT odd hop/convolver/FIR); exact bypass; empty/tiny buffers;
  determinism; loudness reference tones; physical tuning.

## Limitations and non-goals

* **Not a certified BS.1770/EBU meter.** The implementation follows the published
  algorithms and passes the tone/gating/LRA reference cases in tests, but no formal EBU
  compliance suite is shipped. K-weighting at non-48 kHz uses the analog prototype
  (recommended by BS.1770; 997 Hz gain drifts ~0.03 dB from 44.1 to 192 kHz vs a 48 kHz
  reference). The true-peak interpolator is our own 4× windowed-sinc design rather than
  the ITU Annex 2 coefficient table; accuracy is ~0.1–0.3 dB on test tones. The limiter
  bounds **sample peak** only — for true-peak ceilings, wrap it in an oversampled
  limiter or leave headroom and verify with `TruePeakDetector`.
* **Compressor/expander/gate** are clean feed-forward designs; no program-dependent
  release, no external sidechain EQ beyond one-pole HPF, no look-ahead sliding-minimum for
  compressor/expander besides the rolling target-reduction hold. Attack/release are in dB
  with 63 % time constants; values are clamped, not errored.
* **Ladder** saturates only input and feedback; stages are linear. At extreme drive/resonance
  it is bounded by the feedback `tanh` but not a component-accurate Moog model. `drive_db`
  changes small-signal level (`tanh(d x)/d`), which is intentional.
* **FDN/Plate/Room/Spring** are algorithmic; RT60 is approximate and frequency-dependent
  via damping. They return wet output only and have no fixed PDC latency. Tuning of plate/
  room/spring is musical rather than measured; the spring model is a dispersive all-pass
  loop, not a physical spring PDE.
* **Karplus–Strong** is a single delay loop with a 2-point loss filter; no nonlinear
  string tension, no coupled polarisation, no fret/finger noise. Tuning is accurate to a
  fraction of a percent in the tested range (110–880 Hz), but extreme high pitches
  (> 8 kHz) lose fractional-delay precision. `pluck` is a one-shot noise burst; for
  continuous bowing/hammering feed external excitation into `process` or use modal/
  resonator models. Max delay 60 ms (min ~17 Hz; constructors clamp to 20 Hz).
* **ModalBank** is struck-only; continuous excitation should use `ResonatorBank`/
  `SympatheticBank`. `harmonic_modes` is an approximation for piano/bell partials (no
  double decay, no soundboard coupling). Mode count: 256 in `set_modes`, up to 128 in
  `harmonic_modes`.
* **Drums** are modal/noise physical-flavoured primitives, not 2D membrane PDE solvers.
  `TwoMassMembrane` is a simple coupled two-mass model. No round-robin sample management.
* **WindBore** is a single cylindrical loop with a two-point loss filter and saturating
  reflection; no tone holes, bore taper, reed/lip oscillator or radiation filter. Combine
  with external reed/lip excitation and EQ for realistic instruments.
* **FormantBank** uses a fixed five-formant adult vowel table with smoothed interpolation;
  it is a filter bank, not a glottal-source/vocal-tract physical model. `Vowel` tables are
  generic; add `set_formants` for custom voices.
* **TapeHysteresis** is a lightweight nonlinear relaxation with memory, not a full
  ferromagnetic hysteresis model. No head-bump, wow/flutter or noise (compose with
  `Vibrato`, filters and `Noise`).
* **Oversampler**: passband reaches ≈0.40–0.42 fs depending on factor and half-taps;
  stopband attenuation is window-limited (~80–100 dB). Default latency 64 samples;
  `with_half_taps` trades latency/quality. `Hold` mode is intentionally aliased and only
  for lo-fi/bitcrush comparisons. `Oversampler` handles up to 16 channels; `process_frame`
  requires at least `channels` samples in both slices.
* **FFT**: `RealFft` is not `Sync`; use one instance per thread (it is `Clone`). STFT
  closure runs at frame rate and must not rely on allocation-free guarantees of our code
  (our wrapper does not allocate in `process_block`). `SpectralProcessor` supports
  `hop <= fft_size/2`; larger hops are clamped. `FftConvolver` is uniform partitioned
  (latency = block size), not a zero-latency non-uniform convolver. `ConstantQBank` is a
  base-rate resonator bank (`O(bands)` per sample) and is not intended for hundreds of
  bands in hot per-voice paths.
* **Testutil** metrics are measurement helpers, not calibrated metrology: `dominant_frequency`
  uses a Hann/windowed FFT and parabolic interpolation (best for steady tones; ≤ ~131072
  samples used), `thd` uses Hann-windowed exact harmonic DFT (good for stationary periodic
  signals; leakage-limited for short/non-integer-cycle buffers), `click_detection` is a
  normalized first-difference heuristic. WAV writers support mono/stereo 16-bit PCM and
  32-bit float; no reader, no RF64, no metadata.
* **Allocation summary**: constructors allocate delay lines, tables, counters and histories
  (documented per type); `reset()` never allocates; the only per-run allocations are
  `LoudnessMeter`'s growing 10 Hz vectors, `ModalBank::set_modes`/`harmonic_modes`,
  `ResonatorBank::set_modes`, `SympatheticBank::set_root/set_inharmonicity`, and testutil/
  offline helpers. Audio per-sample paths are allocation-free.

## Integration notes for plugin workers

1. **Do not share DSP instances across threads**; create per instance/voice. Constructors
   accept any sample rate in `(1, ∞)`; invalid rates fall back to 48 kHz.
2. **PDC**: report the latency table values to the host. If a plugin chain contains an
   `Oversampler` (64), `Compressor`/`Limiter` look-ahead, `SpectralProcessor` (N-1),
   `FftConvolver` (B) or `FirFilter`, sum the latencies and report the total. In bypass,
   hosts expect the same latency; keep the delay lines running or report latency
   consistently (the `Bypass` helper itself does not delay).
3. **Bypass**: use `Bypass` for exact copy when the whole plugin is bypassed; keep internal
   state reset or warm according to the plugin's design. `Oversampler` bypass copies input
   directly (and does not update its history; call `reset()` when re-enabling if a clean
   start is wanted).
4. **Parameter changes**: use `Smoother` for click-free UI parameter ramps (one-pole for
   natural feel, linear for fixed-time). SVF/ladder cutoff/Q accept per-sample modulation
   directly. TptBiquad coefficients should be changed with a smoothed frequency/gain or on
   silence to avoid zipper noise; `Svf::bell`/`bell_with` is modulation-safe.
5. **Wet/dry**: reverb/chorus blocks are wet-only or mix-internal; add dry/wet at plugin
   level with equal-power or linear laws as the design requires. `Plate`/`Room`/`Spring`/
   `Shimmer` output stereo; `process_mono` folds to mono.
6. **Instruments**: manage note-on/off, voice allocation and sustain in the plugin; use
   `KarplusStrong::pluck`/process for plucked strings, `ModalBank` for bells/mallets/piano
   partials, `DrumModel` per drum piece, `WindBore` + exciter for winds/brass,
   `FormantBank` + source for choir/vocal, `HammerExcitation` for felt noise. `set_seed`
   for deterministic round-robin; re-trigger with `pluck`/`strike`/`trigger`.
7. **Meters**: `LoudnessMeter` is mono/stereo/multichannel (≤16); default weights 1.0; use
   `LoudnessMeter::surround_weights_5_1()` for 5.1 (LFE weight 0). Call `finish()` at the
   end of a clip before reading the final true peak; for streaming meters `momentary_lufs`,
   `short_term_lufs`, `true_peak_db`, `current_integrated_lufs`, `current_loudness_range`
   and `current_plr` are read-only; `integrated_lufs`, `loudness_range`, `plr`, `reading`
   update caches in place. Reset on transport locate/rate change.
8. **Test utilities**: import `aq_dsp::testutil::*` in plugin tests for deterministic
   signals, null-difference/THD/click scans and WAV listening exports. The crate's own
   `tests/audit.rs` is a template for Audit Gate 1.

## Sources

Primary technical sources consulted for equations and conventions (ideas/math only; all
code here is original Rust):

* Andrew Simper (Cytomic), *Linear Trapezoidal Integrated State Variable Filter With Low
  Noise Optimisation* (2011), and *Input mixing linear trapezoidal State Variable Filter*
  (2015): <https://www.cytomic.com/files/dsp/SvfLinearTrapOptimised.pdf>,
  <https://cytomic.com/files/dsp/SvfInputMixing.pdf>,
  <https://cytomic.com/files/dsp/SvfLinearTrapezoidalSin.pdf>.
* Robert Bristow-Johnson, *Audio EQ Cookbook* (RBJ biquad formulas):
  <https://www.w3.org/TR/audio-eq-cookbook/>.
* Vadim Zavalishin, *The Art of VA Filter Design* (TPT one-pole/state-space filters,
  Moog ladder zero-delay feedback, trapezoidal integration).
* ITU-R Recommendation **BS.1770-5** (11/2023), *Algorithms to measure audio programme
  loudness and true-peak audio level*: <https://www.itu.int/rec/R-REC-BS.1770/en>.
  Annex 1 coefficient table and K-weighting/true-peak definitions.
* F. De Man, *Evaluation of implementations of the ITU-R BS.1770 loudness meter*
  (AES Convention 145, 2018) and the libebur128 reference implementation
  (<https://github.com/jiixyj/libebur128>) for the analog K-weighting prototype parameters
  and the re-derivation of coefficients at other sample rates.
* EBU Recommendation **R 128** and **EBU Tech 3341** (loudness meter minimum requirements):
  <https://tech.ebu.ch/publications/r128>, <https://tech.ebu.ch/publications/tech3341>.
* **EBU Tech 3342** (2023), *Loudness Range: A measure to supplement EBU R 128*:
  <https://tech.ebu.ch/files/live/sites/tech/files/shared/tech/tech3342.pdf> (algorithm,
  gates and MATLAB percentile indexing).
* Julius O. Smith III, *Physical Audio Signal Processing* and *String Modeling* (CCRMA):
  <https://ccrma.stanford.edu/~jos/pasp/>,
  <https://ccrma.stanford.edu/~jos/wiki/waveguide_synthesis/concepts/string-modeling.html>;
  V. Välimäki, *Digital Waveguide Modeling* (Aalto):
  <http://users.spa.aalto.fi/vpv/publications/vesan_vaitos/ch2.pdf>.
* Karplus & Strong (1983), *Digital synthesis of plucked-string and drum timbres*;
  J. O. Smith, *Efficient synthesis of stringed musical instruments* (ICMC 1993).
* E. Brandt, *Hard Sync Without Aliasing* (ICMC 2001) — PolyBLEP; F. Esqueda,
  V. Välimäki, S. Bilbao, *Rounding the Corners: A Practical Approach to Aliasing Reduction
  in Digital Warp Synthesis* and *Reducing the Aliasing of Nonlinear Waveshaping Using
  Continuous-Time Convolution* (DAFx-16) — PolyBLAMP / antiderivative antialiasing ideas.
* F. J. Harris, *On the use of windows for harmonic analysis with the discrete Fourier
  transform* (Proc. IEEE, 1978); J. F. Kaiser, *Nonrecursive digital filter design using
  the I0-sinh window function* (1974) — window functions and windowed-sinc FIR design.
* D. Griffin & J. Lim, *Signal estimation from modified short-time Fourier transform*
  (IEEE 1984); J. Allen & L. Rabiner (1977) — STFT overlap-add / COLA.
* J. C. Brown, *Calculation of a constant Q spectral transform* (JASA 1991) — constant-Q
  band spacing and Q relation.
* U. Zölzer (ed.), *DAFx: Digital Audio Effects* — dynamics, saturation, modulation and
  tape/hysteresis modelling background.
* M. R. Schroeder (1962) all-pass diffusers; J.-M. Jot & A. Chaigne (1991) feedback delay
  networks — FDN/Hadamard topology.
* J. O. Smith, *Bandlimited Interpolation* / *Digital Audio Resampling* (CCRMA) — polyphase
  FIR interpolation and exact delay accounting.
