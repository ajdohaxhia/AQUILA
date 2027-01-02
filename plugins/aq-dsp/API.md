# `aq-dsp` API quick reference

Concise method list for plugin workers. See `README.md` for equations, sources, limitations
and audit guidance. All types are `#[derive(Debug)]`; all audio is `f32`, internals `f64`
where precision matters. Every processor sanitizes NaN/inf input and has a `reset()` unless
noted. All frequencies in Hz; times in seconds unless `_ms`; gains in dB unless stated.

## Crate root

```rust
use aq_dsp::{Bypass, copy_bypass};
Bypass::new(enabled: bool) / set_enabled(bool) / is_enabled() -> bool
Bypass::process(input: &[f32], output: &mut [f32])   // copies only when enabled
Bypass::select(input: f32, processed: f32) -> f32
copy_bypass(input: &[f32], output: &mut [f32])        // always copies; shortest length
```

## `math`

```rust
sanitize(x) -> f32 / sanitize_f64(x) -> f64
flush(x) -> f32 / flush_f64(x) -> f64
db_to_lin(db) / lin_to_db(lin) / db_to_lin_f64 / lin_to_db_f64
note_to_hz(note) / hz_to_note(hz) / midi_to_hz / hz_to_midi
semitones_to_ratio / cents_to_ratio / octaves_to_ratio
clamp(x, lo, hi) / clamp_f64 / clamp_cutoff(hz, fs) / clamp_q(q)
lerp / inverse_lerp / map_range / smoothstep
equal_power_pan(pan) -> (l, r)             // centre (0.7071, 0.7071)
ms_to_samples(ms, fs) / ms_to_samples_round(ms, fs) -> usize
samples_to_ms(samples, fs) / seconds_to_samples_round(s, fs) -> usize
soft_limit(x, threshold, ceiling) -> f32    // transparent <= threshold, tanh knee to ceiling
Safety::new(threshold, ceiling) / Safety::default_fs() / process(x)
Complex { re, im } ::new / magnitude / magnitude_db / phase_rad / mul / div / add / sub / scale

Smoother::new(sample_rate, time_ms, initial, SmoothMode::{OnePole, Linear})
Smoother::one_pole(sample_rate, time_ms, initial) / ::linear(...)
  set_target(v) / set_target_with_time(v, ms) / set_time(ms) / jump(v)
  next_value() -> f32 / value() / target() / is_settled() / set_sample_rate(fs)

Rng::new(seed) / reseed(seed) / next_u32 / next_u64 / next_unit [0,1) / next_bipolar [-1,1)
  next_f64 / next_bipolar_f64 / next_gaussian / range(lo, hi) / state() / from_state(state, inc)
Noise::new(seed, NoiseColor::{White, Pink, Brown}) / white(seed) / pink(seed) / brown(seed)
  sample() -> f32 (~±1) / fill(&mut [f32]) / set_color / color() / reset(seed)
DcBlocker::new(sample_rate, cutoff_hz) / DcBlocker::for_rate(fs) // 10 Hz
  process(x) / reset()
```

## `filter`

```rust
Svf::new() / reset()
  process(x, cutoff_hz, q, sample_rate) -> SvfOutputs
  process_with(x, &SvfParams) -> SvfOutputs
  bell(x, cutoff_hz, q, gain_db, sample_rate) -> f32      // peaking EQ (modulation-safe)
  bell_with(x, &SvfParams, gain_db) -> f32
  low(x, cutoff, q, fs) / high(x, cutoff, q, fs)
SvfOutputs { low, band, high, notch, peak, allpass }       // band peak gain = Q; peak = high - low
SvfParams::new(sample_rate, cutoff_hz, q)
  response(sample_rate, freq_hz, SvfOutput::{Low,Band,High,Notch,Peak,AllPass}) -> Complex
  bell_response(sample_rate, freq_hz, gain_db) -> Complex

BiquadKind::{LowShelf, HighShelf, Peak, LowPass, HighPass, BandPass, Notch, AllPass}
BiquadCoeffs::design(kind, sample_rate, freq_hz, q, gain_db) / identity()
  response(freq_hz, sample_rate) -> Complex / is_stable() -> bool
TptBiquad::new(kind, sample_rate, freq_hz, q, gain_db)
  low_shelf(fs, freq, gain_db) / high_shelf(...) / peak(fs, freq, q, gain_db)
  low_pass(fs, freq, q) / high_pass(...) / band_pass(...) / notch(...) / all_pass(...)
  set(kind, fs, freq, q, gain_db) / set_freq_gain(freq, q, gain_db)
  coeffs() / sample_rate() / process(x) / response(freq_hz) / reset()   // 0 latency

OnePole::new() / reset()
  process(x, cutoff_hz, sample_rate) -> OnePoleOutputs { low, high }
  low(x, cutoff, fs) / high(x, cutoff, fs) / low_response(cutoff, fs, freq) -> Complex

Ladder::new(sample_rate)
  set_cutoff(hz) / set_resonance(0..4.2) / set_drive(drive_db -24..48)
  set_params(cutoff_hz, resonance, drive_db)
  process(x) / process_with(x, cutoff_hz, resonance, drive_db) / reset()
  Ladder::response(cutoff, resonance, fs, freq_hz) -> Complex   // linear response

TiltEq::new(sample_rate, pivot_hz, tilt_db -24..24) / set(pivot, tilt) / process(x)
  response(freq_hz) -> Complex / reset()
ThreeBandEq::new(sample_rate, low_hz, mid_hz, high_hz, mid_q)
  tone_stack(sample_rate)                    // 100 / 750 / 3000 Hz
  set(bass_db, mid_db, treble_db) / process(x) / response(freq_hz) / centers() / reset()
type ToneStack = ThreeBandEq

GraphicEqBand::new(sample_rate, center_hz, gain_db)
  set_gain(db) / set_q(q) / gain_db() / center_hz() / process(x) / response(freq) / reset()
CONSTANT_Q_THIRD_OCTAVE = 4.3184737; ISO31_CENTERS: [f32; 31]
GraphicEq::new(sample_rate, &centers) / iso31(sample_rate)
  band_count() / set_gain(index, db) / set_gains(&[db]) / gain(index) -> Option<f32>
  process(x) / response(freq) / reset()
```

## `delay`

```rust
DelayLine::new(max_delay_samples) / from_ms(sample_rate, max_delay_ms)
  write(x) / tap(delay_samples: usize) / read_linear(delay: f32) / read_cubic(delay: f32)
  process(x, delay) / process_linear(x, delay) / max_delay() / capacity() / reset()
  // delay 0 = newest written sample; write-then-read is exact; cubic tail uses max_delay+2

ModDelay::new(fs, max_delay_ms) / process(x, rate_hz, base_ms, depth_ms, phase_offset, feedback) / reset()
Chorus::new(fs) / set(rate_hz, base_ms, depth_ms, mix, feedback) / set_mix(mix)
  process_stereo(l, r) -> (l, r) / process_mono(x) / reset()
Vibrato::new(fs) / set(rate_hz, center_ms, depth_ms) / process(x) / reset()
Comb::new(fs, max_delay_ms) / set(delay_ms, feedback -0.99..0.99, damping 0..1)
  process(x) / process_feedforward(x, delay_samples) / last_tap() / reset()
AllpassDiffuser::new(fs, delay_ms, gain) / set(delay_ms, gain) / set_gain(gain) / process(x) / reset()
Tap { delay_ms, gain, pan } ::new(...)
MultiTapDelay::new(fs, max_delay_ms) / room(fs) / plate(fs)
  set_taps(&[Tap]) / taps() / process_stereo(x) -> (l, r) / process_mono(x) / reset()
type EarlyReflections = MultiTapDelay

Fdn<const N: usize>::new(fs, rt60_s, size_ms, damping_hz, modulation_ms)  // N=8 or 16
  set_rt60(s) / set_damping(hz) / set_modulation_ms(ms) / set_size_ms(ms)
  process_stereo(l, r) -> (l, r) / process_mono(x) / reset()
type Fdn8 = Fdn<8>; type Fdn16 = Fdn<16>;

Plate::new(fs) / set(rt60_s, damping_hz, predelay_ms, size_ms) / set_rt60 / set_output_gain
  process_stereo(l, r) -> (l, r) / process_mono(x) / reset()       // wet only
Room::new(fs) / set(rt60_s, size_ms, damping_hz, early_mix 0..1) / set_predelay_ms / set_output_gain
  process_stereo / process_mono / reset()
Spring::new(fs) / set(decay_s, damping_hz, tension 0..1) / set_output_gain
  process_stereo / process_mono / reset()
PitchShifter::new(fs) / set_ratio(0.25..4) / set_window_ms(5..180) / latency_samples()
  process(x) / reset()
Shimmer::new(fs) / set(feedback, semitones, rt60_s, damping_hz, size_ms) / set_shimmer_mix
  set_output_gain / process_stereo / process_mono / reset()
LoopDcBlocker::new(fs) / process(x) / reset()
```

## `osc`

```rust
Waveform::{Sine, Saw, Square, Triangle}; Waveform::ALL / name() / from_index(i)
Oscillator::new(sample_rate) / new_with(sample_rate, waveform, frequency_hz)
  set_waveform / waveform / set_frequency(hz 0..0.49fs) / frequency / set_pulse_width(0.02..0.98)
  set_phase(0..1) / phase() / next() / next_at(freq) / reset()

WaveTable::saw() / square() / triangle() / sine() / from_harmonics(&[amp]) / from_harmonics_sized
  from_fn(|phase| ...) / size() / levels()
WavetableOsc::new(fs, table_a, table_b) / preset(fs, Waveform, Waveform)
  set_frequency(hz) / set_morph(0..1) / morph() / next() / reset()

Supersaw::new(fs, voices 1..16) / set_detune_cents(±) / set_stereo_width(0..1)
  set_gain / set_waveform / set_pulse_width / voice_count() / process(freq_hz) -> (l, r) / reset()
type Unison = Supersaw

Lfo::new(fs, rate_hz, LfoShape::{Sine,Triangle,Saw,Square,SampleHold,SmoothRandom}, seed)
  set_rate / rate / set_shape / shape / set_sample_rate / next() -> f32 / next_mapped(lo, hi)
  reset()

NoteDivision::{Whole,Half,Quarter,Eighth,Sixteenth,ThirtySecond,DottedQuarter,DottedEighth,
               QuarterTriplet,EighthTriplet} ::beats()
TempoSync::new(bpm) / bpm / set_bpm / seconds_per_beat / seconds_for_beats / ms_for_beats
  rate_hz_for_beats / lfo_hz(division) / delay_ms(division) / samples_for_beats(beats, fs)
  beats_for_seconds(s)
beats_to_seconds / beats_to_hz / beats_to_ms / beats_to_samples

AdsrCurve::{Exponential, Linear}; AdsrStage::{Idle, Attack, Decay, Sustain, Release}
AdsrParams { attack_s, decay_s, sustain, release_s, curve } ::new(a,d,s,r) / linear() / exponential()
Adsr::new(fs, params) / set_params / params / stage / level / is_active / is_releasing
  gate_on() / note_on() / gate_off() / note_off() / next() -> f32 / reset()

SlewLimiter::new(fs, rise_ms, fall_ms) / set(rise, fall) / process(target) / process_scaled(target, rise_per_s, fall_per_s)
  value() / reset(value);   type RampFollower = SlewLimiter
Glide::new(fs, glide_ms, initial_hz) / set_time_ms / set_target_hz / set_target_note / jump_hz
  current_hz / target_hz / is_settled / next() / reset(hz)
PitchBend::new(fs, range_semitones) / set_range / set_sample_rate / set_bend(-1..1) / set_semitones
  jump_semitones / next_semitones() / next_ratio() / semitones() / apply(freq) / reset()
note_with_bend(note, bend_semitones) -> f32
```

## `color`

```rust
ShaperKind::{Tanh,SoftClip,Cubic,HardClip,Fold,Diode,Tube}
fold_triangle / tanh_shaper / soft_clip / cubic_sat / diode_shaper / tube_shaper
Waveshaper::new(kind) / tanh() / set_kind / set_drive_db(-36..36) / drive_db / set_bias / bias
  set_output_gain(0..8) / set_mix(0..1) / process(x) / process_buffer(in, out) / reset()
  // out = mix*(shape(drive*x + bias) - shape(bias))*output_gain + (1-mix)*x

TapeHysteresis::new() / set_memory(0..0.92) / memory / set_drive_db(-24..36) / set_bias(-1..1)
  process(x) / reset()

PreEmphasis::new(fs, corner_hz) / from_boost(fs, boost_db) / from_coeff(c)
  coeff() / corner_hz(fs) / process(x) / reset()
DeEmphasis::new(fs, corner_hz) / from_boost(fs, boost_db) / from_coeff(c)
  coeff() / process(x) / reset()      // exact inverse of PreEmphasis

Dither::new(seed) / reseed(seed) / next_tpdf() -> (-1,1) / next_rpdf() -> (-0.5,0.5)
BitDepth::new(bits 1..24) / set_bits / bits / set_dither(bool) / set_seed(seed) / reset
  step() -> f32 / process(x)

Jitter::new(amount_samples, seed) / set_amount / amount / next_offset() / reset()
SampleRateReducer::new(fs, target_rate) / set_target_rate / target_rate
  set_jitter(amount_samples, seed) / jitter_amount / process(x) / reset()
BitCrusher::new(fs, target_rate, bits, jitter_samples) / set_bits / set_target_rate / set_jitter
  set_dither(bool) / process(x) / reset()

OversampleFactor::{X2,X4,X8,X16} ::as_usize() / from_usize(n)
OversamplingMode::{Polyphase, Hold}
Oversampler::new(factor, channels 1..16) / with_mode(factor, channels, mode)
  with_half_taps(factor, channels, m even 8..128) / with_half_taps_and_mode(...)
  factor() / channels() / mode() / latency_samples() / set_bypass(bool) / is_bypassed() / reset()
  process_mono(x, |v| ...) -> f32
  process_stereo(l, r, |v| ...) -> (l, r)
  process_frame(input: &[f32], output: &mut [f32], |v| ...)   // channels per frame
  process_interleaved(buffer: &mut [f32], |v| ...)            // in place
```

## `dynamics`

```rust
DetectorKind::{Peak, Rms}
Ballistics::new(fs, attack_ms, release_ms) / set_times / attack_coeff / release_coeff
  process(current, target) / process_down(current, target)
PeakDetector::new() / process(x) / held_peak() / reset()
RmsDetector::new(fs, window_ms) / process(x) / mean_square() / reset()
EnvelopeFollower::new(fs, detector, attack_ms, release_ms, rms_ms) / set_times / set_detector
  process(x) -> f32 / level() / reset()
TruePeakDetector::new() / process(x) / finish() / peak() / peak_db() / latency_samples() / reset()
Lookahead::new(fs, max_ms) / set_ms(ms, fs) / set_samples(n) / latency_samples() / process(x) / reset()

CompressorParams { threshold_db, ratio, attack_ms, release_ms, knee_db, makeup_db, lookahead_ms,
                   detector, rms_ms, stereo_link, sidechain_hpf_hz }   // Default = -18 dB, 4:1, 10/100 ms, 6 dB knee
Compressor::new(fs, params) / set_params / params / latency_samples() / gain_reduction_db() (positive)
  process_mono / process_mono_sc(x, sc) / process_stereo(l, r) / process_stereo_sc(l, r, sc_l, sc_r) / reset()

ExpanderParams { threshold_db, ratio, attack_ms, release_ms, knee_db, range_db, makeup_db,
                 lookahead_ms, detector, rms_ms, stereo_link, sidechain_hpf_hz }
Expander::new / set_params / params / latency_samples / gain_reduction_db
  process_mono / process_mono_sc / process_stereo / process_stereo_sc / reset()

GateParams { threshold_db, attack_ms (open), release_ms (close), hold_ms, range_db, hysteresis_db,
             lookahead_ms, detector, rms_ms, stereo_link, sidechain_hpf_hz }
Gate::new / set_params / params / latency_samples / gain_reduction_db / is_open
  process_mono / process_mono_sc / process_stereo / process_stereo_sc / reset()

LimiterParams { ceiling_db (-60..0), release_ms, lookahead_ms (0..200), stereo_link }
Limiter::new / set_params / params / latency_samples() / ceiling() / current_gain() / gain_reduction_db()
  process(x) / process_mono(x) / process_stereo(l, r) / reset()
  // guarantees output sample peak <= ceiling; latency = round(lookahead_ms*fs/1000)

DuckFollower::new(fs, lookahead_ms, attack_ms, release_ms) / set_params(...) / latency_samples
  gain_reduction_db / process_stereo_sc(l, r, sidechain) / reset()
stereo_balance_gains(balance) -> (l, r)
compressor_transfer_db(level_db, threshold_db, ratio, knee_db) -> f32
expander_transfer_db(level_db, threshold_db, ratio, knee_db, range_db) -> f32
```

## `loudness`

```rust
KWeightingCoeffs::new(sample_rate) -> { pre: BiquadCoeffs, rlb: BiquadCoeffs }
  response(sample_rate, freq_hz) -> Complex / gain_db(sample_rate, freq_hz) -> f64
KWeightingFilter::new(sample_rate) / coeffs() / process(x) / process_f64(x) / reset()
lufs_from_power(power: f64) -> f64 / power_from_lufs(lufs) -> f64
expected_tone_lufs(peak_amp, channels, k_gain_db) -> f32
integrated_from_block_powers(&[f64]) -> f64                 // BS.1770 gating helper
loudness_range_from_short_term(&[f64]) -> f64               // EBU 3342 LRA helper
plr(true_peak_dbtp, integrated_lufs) -> f32
k_weighting_gain_db(sample_rate, freq_hz) -> f64 / channel_gain_to_db(gain) -> f32 / rms_to_db(rms) -> f32
ABS GATES: ABSOLUTE_GATE_LUFS=-70, RELATIVE_GATE_LU=-10, LRA_ABSOLUTE_GATE_LUFS=-70, LRA_RELATIVE_GATE_LU=-20

LoudnessMeter::new(sample_rate, channels 1..16) / with_weights(sample_rate, &[f32])
  surround_weights_5_1() -> [f32; 6]        // L,R,C,LFE,Ls,Rs = 1,1,1,0,1.41,1.41
  sample_rate() / channels() / set_weight(ch, w) / block_len_samples() / samples_seen()
  process_frame(&[f32]) / process_interleaved(&[f32]) / process_planar(&[&[f32]]) / process_mono(&[f32])
  finish()                                  // flush true-peak interpolation tail
  momentary_lufs() -> f32                   // 400 ms; -inf until available
  short_term_lufs() -> f32                  // 3 s; -inf until available
  integrated_lufs(&mut self) -> f32         // gated; cached
  current_integrated_lufs(&self) -> f32     // recompute, read-only
  loudness_range(&mut self) -> f32          // LRA LU; cached
  current_loudness_range(&self) -> f32
  true_peak_db() -> f32 / true_peak_linear() -> f32
  plr(&mut self) -> f32 / current_plr(&self) -> f32
  reading(&mut self) -> LoudnessReading { momentary_lufs, short_term_lufs, integrated_lufs, lra_lu, true_peak_dbtp, plr_lu }
  reset() / integrated_block_count() / short_term_count()
```

## `fft`

```rust
type Complex32 = realfft::num_complex::Complex<f32>
WindowKind::{Rectangular,Hann,Hamming,Blackman,BlackmanHarris,FlatTop,Kaiser(f32)}
window(kind, len) / symmetric_window(kind, len) / hann / hamming / blackman / blackman_harris / flat_top
coherent_gain(&w) / enbw_bins(&w) / enbw_hz(&w, fs)

RealFft::new(size) / size() / spectrum_len()   // cloneable, not Sync; no alloc in forward/inverse
  forward(&mut self, input: &[f32], spectrum: &mut [Complex32])       // unnormalized
  inverse(&mut self, spectrum: &[Complex32], output: &mut [f32])      // 1/size
  forward_magnitude(input, spectrum, out)
magnitude_spectrum(&spec) -> Vec<f32> / magnitude_db(&spec, floor_db) -> Vec<f32>
bin_hz(bin, fft_size, fs) / frequency_bin(freq, fft_size, fs)

SpectralProcessor::new(fft_size (pow2>=16), hop_size (<=fft_size/2), window_kind)
  fft_size() / hop_size() / latency_samples() == fft_size - 1 / spectrum_len() / reset()
  process_block(input, output, |spec: &mut [Complex32]| ...)
  process_in_place(buffer, |spec| ...)
stft_process_offline(input, fft_size, hop_size, window_kind, |spec| ...) -> Vec<f32>  // aligned, allocates

design_lowpass(taps, cutoff_hz, fs, window) -> Vec<f32>      // odd taps, symmetric, unity DC
design_lowpass_kaiser(taps, cutoff_hz, fs, beta)
design_highpass / design_bandpass(taps, low_hz, high_hz, fs, window) / design_bandstop(...)
FirFilter::new(&taps) / lowpass(taps, cutoff, fs, window) / highpass(...)
  taps() / len() / is_empty() / latency_samples() == (len-1)/2
  process(x) / process_block(in, out) / process_in_place(buf) / response(freq, fs) / reset()

FftConvolver::new(impulse_response, block_size pow2 16..4096) / with_default_block(ir)
  block_size() / fft_size() / ir_len() / latency_samples() == block_size
  process_sample(x) / process_block(in, out) / process_in_place(buf) / reset()
  convolve_delayed(input) -> Vec<f32>   // offline, allocates

ConstantQBank::new(fs, fmin_hz, fmax_hz, bands_per_octave 1..48, smoothing_ms)
  sample_rate / bands() / frequencies() -> &[f32] / smoothing_coeff
  process(x) / process_block(input) / levels() -> &[f32] / levels_db(floor_db) -> Vec<f32> / reset()
```

## `physical`

```rust
BodyResonator::new(fs, &[(freq, q, gain)]) / guitar(fs) / violin(fs) / piano(fs)
  mode_count() / process(x) / reset()

KarplusStrong::new(fs) / DigitalWaveguideString alias
  set_frequency(hz 20..0.45fs) / set_note(note) / frequency
  set_decay(t60_s) / decay / set_brightness(0..1) / set_pick_position(0.02..0.95)
  set_body_mix(0..1) / set_body(BodyResonator) / set_output_gain / set_seed(seed)
  loop_delay_samples() / loop_gain() / is_ringing()
  pluck(velocity 0..2) / process(excitation) / next() / reset()
bass_string(fs) / guitar_string(fs)

ModalMode { freq_hz, decay_s, gain, phase_rad } ::new(freq, decay, gain)
partial_frequency(fundamental_hz, partial, inharmonicity) -> f32
ModalBank::new(fs) / set_output_gain / set_modes(&[ModalMode])
  harmonic_modes(f0, count 1..128, inharmonicity, decay_s, brightness 0..1, damping)
  strike(velocity 0..2) / add_strike(velocity) / is_active() / mode_count() / mode_level(i)
  process() / reset()

DrumKind::{Kick, Snare, Tom, HiHat, Clap}
DrumModel::new(fs, kind) / kind() / set_kind / sample_rate
  set_pitch(hz) / set_decay(s) / set_tone(0..1) / set_level(0..2) / set_drive(0.1..8)
  trigger(velocity 0..2) / process() / is_active() / reset()
TwoMassMembrane::new(fs, frequency_hz, damping) / configure(hz, damping) / strike(force) / process() / reset()

WindBore::new(fs) / set_frequency / set_note / frequency / set_decay(t60_s) / set_brightness(0..1)
  set_drive(0.1..16) / set_output_gain / loop_delay_samples() / process(excitation) / reset()

Vowel::{A,E,I,O,U}; vowel_formants(vowel) -> [(freq, bw, gain); 5]
FormantBank::new(fs) / set_vowel(v) / morph(a, b, t 0..1) / set_formants(&[(f, bw, g)])
  set_smoothing_ms(ms) / set_output_gain / snap_to_target() / current_formants() / process(x) / reset()

HammerExcitation::new(fs) / set_decay_ms(ms) / set_brightness(0..1) / trigger(velocity)
  process() / is_active() / reset()

ResonatorBank::new(fs, &[(freq, q, gain)]) / set_modes / band_count / set_output_gain / process(x) / reset()
SympatheticBank::new(fs, root_hz, count 1..32) / set_root / set_inharmonicity / set_pedal(0..1)
  band_count() / process(x) / reset()
```

## `testutil`

```rust
// Signals
sine(freq, amp, fs, seconds) / sine_n(freq, amp, fs, n, phase) / sine_with_phase(...)
sine_stereo(freq, amp, fs, seconds) / sine_stereo_lr(l_hz, l_amp, r_hz, r_amp, fs, seconds)
square(freq, amp, fs, seconds) / impulse(len, index, amp) / dc(level, len) / silence(len)
ramp(len, from, to) / white_noise(len, seed, amp) / pink_noise / brown_noise
chirp(start_hz, end_hz, amp, fs, seconds)
interleave(&[[f32;2]]) / deinterleave(&[f32], channels) / to_stereo_frames(&[f32])

// Metrics
peak(samples) / peak_db / rms / rms_db / crest_factor_db / dbfs(amplitude) / lin_from_dbfs(db)
null_difference_db(a, b) / difference_rms(a, b)
is_finite / count_nonfinite / count_denormals / has_denormals / passes_safety_scan(samples, max_peak)
dc_offset / max_sample_jump / max_second_difference / click_detection(samples) -> 0..1+
has_clicks(samples, threshold) / stereo_correlation(l, r) / best_delay(reference, test, max_lag)
dominant_frequency(samples, fs) / dominant_frequency_in_band(samples, fs, min_hz, max_hz)
spectral_centroid(samples, fs) / harmonic_amplitudes(samples, f0, fs, harmonics)
thd(samples, f0, fs, harmonics) / thd_db(...) / zero_crossing_frequency(samples, fs)

// WAV
write_wav_f32(path, interleaved, sample_rate, channels) / write_wav_i16(...)
write_wav_mono(path, &[f32], sample_rate) / write_wav_stereo(path, &[[f32;2]], sample_rate)
write_wav_mono_f32(...) / write_wav_stereo_f32(...) / temp_wav_path(name)
```
