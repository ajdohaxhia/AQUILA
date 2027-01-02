// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Cross-module audit tests for the AQ DSP Core: sample-rate sweep, odd block sizes,
//! reset-to-silence, NaN-proofing, exact latency contracts and exact bypass.
//!
//! These are the kinds of checks every AQ plugin's DSP audit (Audit Gate 1) relies on.

use std::f32::consts::TAU;

use aq_dsp::Bypass;
use aq_dsp::color::{
    BitCrusher, DeEmphasis, OversampleFactor, Oversampler, PreEmphasis, ShaperKind, TapeHysteresis, Waveshaper,
};
use aq_dsp::delay::{
    AllpassDiffuser, Chorus, Comb, Fdn16, Fdn8, MultiTapDelay, PitchShifter, Plate, Room, Shimmer, Spring, Vibrato,
};
use aq_dsp::dynamics::{
    Compressor, CompressorParams, DetectorKind, Expander, ExpanderParams, Gate, GateParams, Limiter, LimiterParams,
    Lookahead, TruePeakDetector,
};
use aq_dsp::fft::{design_lowpass, ConstantQBank, FftConvolver, FirFilter, SpectralProcessor, WindowKind};
use aq_dsp::filter::{BiquadKind, GraphicEq, Ladder, OnePole, Svf, TiltEq, ToneStack, TptBiquad};
use aq_dsp::loudness::{LoudnessMeter, KWeightingFilter};
use aq_dsp::math::{DcBlocker, Noise, NoiseColor, Rng, Smoother};
use aq_dsp::osc::{
    Adsr, AdsrParams, Glide, Lfo, LfoShape, Oscillator, PitchBend, SlewLimiter, Supersaw, TempoSync, WaveTable,
    WavetableOsc, Waveform,
};
use aq_dsp::physical::{
    DrumKind, DrumModel, FormantBank, HammerExcitation, KarplusStrong, ModalBank, SympatheticBank, TwoMassMembrane,
    WindBore,
};
use aq_dsp::testutil::*;

const RATES: [f32; 5] = [44_100.0, 48_000.0, 88_200.0, 96_000.0, 192_000.0];

fn tone(n: usize, fs: f32, freq: f32, amp: f32) -> Vec<f32> {
    (0..n).map(|i| amp * (TAU * freq * i as f32 / fs).sin()).collect()
}

fn check_finite(name: &str, out: &[f32]) {
    let bad = count_nonfinite(out);
    assert_eq!(bad, 0, "{name}: {bad} non-finite samples");
    assert!(peak(out) < 1e35, "{name}: runaway peak {}", peak(out));
}

#[test]
fn every_processor_is_stable_at_all_standard_rates() {
    let n = 1024;
    for fs in RATES {
        let input = tone(n, fs, 997.0, 0.5);
        let noisy = white_noise(n, 123, 0.25);

        // Filters.
        let mut svf = Svf::new();
        let mut ladder = Ladder::new(fs);
        let mut biquad = TptBiquad::new(BiquadKind::Peak, fs, 1000.0, 2.0, 6.0);
        let mut one_pole = OnePole::new();
        let mut tilt = TiltEq::new(fs, 1000.0, 6.0);
        let mut tone_stack = ToneStack::tone_stack(fs);
        let mut graphic = GraphicEq::iso31(fs);
        graphic.set_gain(17, 6.0);
        let mut svf_out = Vec::with_capacity(n);
        let mut ladder_out = Vec::with_capacity(n);
        let mut bq_out = Vec::with_capacity(n);
        let mut op_out = Vec::with_capacity(n);
        let mut tilt_out = Vec::with_capacity(n);
        let mut ts_out = Vec::with_capacity(n);
        let mut g_out = Vec::with_capacity(n);
        let mut tilt_state = TiltEq::new(fs, 1000.0, 6.0);
        tone_stack.set(3.0, -2.0, 4.0);
        for &x in &input {
            let o = svf.process(x, 1200.0, 1.2, fs);
            svf_out.push(o.low + o.band * 0.1 + o.high);
            ladder_out.push(ladder.process_with(x, 1000.0, 2.5, 6.0));
            bq_out.push(biquad.process(x));
            op_out.push(one_pole.process(x, 500.0, fs).low);
            tilt_out.push(tilt.process(x));
            ts_out.push(tone_stack.process(x));
            g_out.push(graphic.process(x));
            tilt_state.set(1000.0, 3.0);
        }
        for (name, out) in [
            ("svf", &svf_out),
            ("ladder", &ladder_out),
            ("biquad", &bq_out),
            ("one_pole", &op_out),
            ("tilt", &tilt_out),
            ("tone_stack", &ts_out),
            ("graphic_eq", &g_out),
        ] {
            check_finite(&format!("{name}@{fs}"), out);
        }
        let _ = tilt_state.process(0.0);

        // Delay/space.
        let mut fdn8 = Fdn8::new(fs, 1.2, 40.0, 8000.0, 0.2);
        let mut fdn16 = Fdn16::new(fs, 1.5, 55.0, 8000.0, 0.3);
        let mut plate = Plate::new(fs);
        let mut room = Room::new(fs);
        let mut spring = Spring::new(fs);
        let mut chorus = Chorus::new(fs);
        let mut vibrato = Vibrato::new(fs);
        let mut comb = Comb::new(fs, 100.0);
        comb.set(20.0, 0.6, 0.2);
        let mut ap = AllpassDiffuser::new(fs, 6.0, 0.6);
        let mut mt = MultiTapDelay::room(fs);
        let mut shifter = PitchShifter::new(fs);
        shifter.set_ratio(1.5);
        let mut shimmer = Shimmer::new(fs);
        let mut d_out = Vec::with_capacity(n);
        for &x in &noisy {
            let (l8, r8) = fdn8.process_stereo(x, x * 0.5);
            let (l16, r16) = fdn16.process_stereo(x, x * 0.5);
            let (pl, pr) = plate.process_stereo(x, x * 0.5);
            let (rl, rr) = room.process_stereo(x, x * 0.5);
            let (sl, sr) = spring.process_stereo(x, x * 0.5);
            let (cl, cr) = chorus.process_stereo(x, x * 0.5);
            let v = vibrato.process(x);
            let c = comb.process(x);
            let a = ap.process(x);
            let (ml, mr) = mt.process_stereo(x);
            let p = shifter.process(x);
            let (shl, shr) = shimmer.process_stereo(x, x * 0.5);
            d_out.push(
                l8 + r8 + l16 + r16 + pl + pr + rl + rr + sl + sr + cl + cr + v + c + a + ml + mr + p + shl + shr,
            );
        }
        check_finite(&format!("reverb_chain@{fs}"), &d_out);

        // Oscillators/modulation.
        let mut osc = Oscillator::new_with(fs, Waveform::Saw, 220.0);
        let mut wt = WavetableOsc::preset(fs, Waveform::Sine, Waveform::Saw);
        wt.set_frequency(220.0);
        wt.set_morph(0.5);
        let mut ss = Supersaw::new(fs, 5);
        let mut lfo = Lfo::new(fs, 3.0, LfoShape::SmoothRandom, 7);
        let mut adsr = Adsr::new(fs, AdsrParams::new(0.005, 0.05, 0.6, 0.1));
        adsr.gate_on();
        let mut slew = SlewLimiter::new(fs, 5.0, 10.0);
        let mut glide = Glide::new(fs, 10.0, 220.0);
        glide.set_target_hz(330.0);
        let mut bend = PitchBend::new(fs, 2.0);
        bend.set_bend(0.5);
        let mut o_out = Vec::with_capacity(n);
        for i in 0..n {
            let a = osc.next();
            let b = wt.next();
            let (c, d) = ss.process(220.0);
            let e = lfo.next();
            let f = adsr.next();
            let g = slew.process((i as f32 / n as f32).sin());
            let h = glide.next();
            let bend_ratio = bend.next_ratio();
            o_out.push(a + b + c + d + e + f + g + (h - 220.0) * 0.01 + (bend_ratio - 1.0));
        }
        check_finite(&format!("osc@{fs}"), &o_out);
        let _ = TempoSync::new(120.0).samples_for_beats(1.0, fs);

        // Colour/oversampling.
        let mut shaper = Waveshaper::new(ShaperKind::Tube);
        shaper.set_drive_db(12.0);
        let mut tape = TapeHysteresis::new();
        let mut pre = PreEmphasis::new(fs, 2000.0);
        let mut de = DeEmphasis::new(fs, 2000.0);
        let mut crusher = BitCrusher::new(fs, 6000.0, 6.0, 0.5);
        let mut os2 = Oversampler::new(OversampleFactor::X2, 1);
        let mut os4 = Oversampler::new(OversampleFactor::X4, 1);
        let mut os8 = Oversampler::new(OversampleFactor::X8, 1);
        let mut os16 = Oversampler::new(OversampleFactor::X16, 1);
        let mut c_out = Vec::with_capacity(n);
        for &x in &input {
            let s = shaper.process(x);
            let t = tape.process(x);
            let p = pre.process(x);
            let dd = de.process(p);
            let cr = crusher.process(x);
            let a = os2.process_mono(x, |v| (v * 2.0).tanh());
            let b = os4.process_mono(x, |v| (v * 2.0).tanh());
            let c = os8.process_mono(x, |v| (v * 2.0).tanh());
            let d = os16.process_mono(x, |v| (v * 2.0).tanh());
            c_out.push(s + t + p + dd + cr + a + b + c + d);
        }
        check_finite(&format!("colour@{fs}"), &c_out);

        // Dynamics.
        let mut comp = Compressor::new(
            fs,
            CompressorParams {
                threshold_db: -24.0,
                ratio: 4.0,
                attack_ms: 5.0,
                release_ms: 80.0,
                knee_db: 6.0,
                lookahead_ms: 1.0,
                detector: DetectorKind::Rms,
                rms_ms: 10.0,
                stereo_link: true,
                sidechain_hpf_hz: 80.0,
                ..Default::default()
            },
        );
        let mut exp = Expander::new(
            fs,
            ExpanderParams {
                threshold_db: -40.0,
                ratio: 2.0,
                attack_ms: 5.0,
                release_ms: 80.0,
                knee_db: 6.0,
                lookahead_ms: 1.0,
                ..Default::default()
            },
        );
        let mut gate = Gate::new(
            fs,
            GateParams {
                threshold_db: -35.0,
                attack_ms: 1.0,
                release_ms: 60.0,
                hold_ms: 20.0,
                hysteresis_db: 3.0,
                lookahead_ms: 1.0,
                ..Default::default()
            },
        );
        let mut lim = Limiter::new(
            fs,
            LimiterParams { ceiling_db: -6.0, release_ms: 60.0, lookahead_ms: 2.0, stereo_link: true },
        );
        let mut dyn_out = Vec::with_capacity(n);
        for &x in &noisy {
            let (cl, cr) = comp.process_stereo(x, -x * 0.5);
            let e = exp.process_mono(x);
            let g = gate.process_mono(x);
            let (ll, lr) = lim.process_stereo(x * 2.0, -x * 2.0);
            dyn_out.push(cl + cr + e + g + ll + lr);
        }
        check_finite(&format!("dynamics@{fs}"), &dyn_out);
        let _ = comp.latency_samples();
        let _ = lim.latency_samples();

        // Loudness meter + K filter.
        let mut meter = LoudnessMeter::new(fs, 2);
        let mut kf = KWeightingFilter::new(fs);
        let frames: Vec<[f32; 2]> =
            tone(n, fs, 997.0, 0.2).into_iter().zip(tone(n, fs, 500.0, 0.1)).map(|(a, b)| [a, b]).collect();
        let mut ksum = 0.0f32;
        for f in &frames {
            meter.process_frame(f);
            ksum += kf.process(f[0]);
            assert!(ksum.is_finite() || ksum.abs() > 0.0);
        }
        meter.finish();
        let r = meter.reading();
        assert!(r.momentary_lufs.is_finite() || r.momentary_lufs.is_infinite());
        let _ = (r.integrated_lufs, r.short_term_lufs, r.true_peak_dbtp, r.lra_lu, r.plr_lu);
        let _ = kf.process(0.0);

        // FFT/spectral.
        let mut sp = SpectralProcessor::new(256, 64, WindowKind::Hann);
        let mut sp_out = vec![0.0f32; n];
        sp.process_block(&input, &mut sp_out, |spec| {
            for (k, c) in spec.iter_mut().enumerate() {
                if k > 40 {
                    c.re = 0.0;
                    c.im = 0.0;
                }
            }
        });
        check_finite(&format!("stft@{fs}"), &sp_out);
        let mut conv = FftConvolver::new(&design_lowpass(65, 3000.0, fs, WindowKind::Kaiser(8.6)), 64);
        let mut conv_out = vec![0.0f32; n];
        conv.process_block(&noisy, &mut conv_out);
        check_finite(&format!("convolver@{fs}"), &conv_out);
        let mut fir = FirFilter::lowpass(129, 2000.0, fs, WindowKind::Kaiser(8.6));
        let mut fir_out = vec![0.0f32; n];
        fir.process_block(&input, &mut fir_out);
        check_finite(&format!("fir@{fs}"), &fir_out);
        let mut cq = ConstantQBank::new(fs, 60.0, 8000.0, 6, 15.0);
        for &x in &input[..256] {
            cq.process(x);
        }
        assert!(cq.levels().iter().all(|v| v.is_finite()));

        // Physical models.
        let mut ks = KarplusStrong::new(fs);
        ks.set_frequency(220.0);
        ks.pluck(0.8);
        let mut bore = WindBore::new(fs);
        bore.set_frequency(220.0);
        let mut modal = ModalBank::new(fs);
        modal.harmonic_modes(440.0, 8, 0.0004, 1.0, 0.6, 0.2);
        modal.strike(0.8);
        let mut drum = DrumModel::new(fs, DrumKind::Kick);
        drum.trigger(0.9);
        let mut formant = FormantBank::new(fs);
        formant.set_vowel(aq_dsp::physical::Vowel::A);
        let mut hammer = HammerExcitation::new(fs);
        hammer.trigger(0.8);
        let mut symp = SympatheticBank::new(fs, 220.0, 6);
        let mut membrane = TwoMassMembrane::new(fs, 80.0, 0.3);
        membrane.strike(0.5);
        let mut p_out = Vec::with_capacity(n);
        for i in 0..n {
            let exc = if i < 20 { noisy[i] } else { 0.0 };
            let a = ks.process(0.0);
            let b = bore.process(exc);
            let c = modal.process();
            let d = drum.process();
            let e = formant.process(input[i]);
            let f = hammer.process();
            let g = symp.process(exc);
            let h = membrane.process();
            p_out.push(a + b + c + d + e + f + g + h);
        }
        check_finite(&format!("physical@{fs}"), &p_out);
    }
}

#[test]
fn odd_block_sizes_are_sample_accurate() {
    let fs = 48_000.0f32;
    let n = 4096usize;
    let input: Vec<f32> = (0..n)
        .map(|i| 0.4 * (TAU * 220.0 * i as f32 / fs).sin() + 0.2 * (TAU * 1777.0 * i as f32 / fs).sin())
        .collect();

    let run_os = |chunks: &[usize]| -> Vec<f32> {
        let mut os = Oversampler::new(OversampleFactor::X4, 1);
        let mut out = Vec::with_capacity(n);
        let mut pos = 0;
        let mut ci = 0;
        while pos < n {
            let len = chunks[ci % chunks.len()].min(n - pos);
            for &x in &input[pos..pos + len] {
                out.push(os.process_mono(x, |v| (v * 1.7).tanh()));
            }
            pos += len;
            ci += 1;
        }
        out
    };
    let ref_os = run_os(&[n]);
    for chunks in [&[1usize, 7, 137][..], &[32, 64, 512][..], &[13, 509][..]] {
        let out = run_os(chunks);
        let err = out.iter().zip(ref_os.iter()).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
        assert!(err < 1e-6, "oversampler block-size error {err}");
    }

    let run_comp = |chunks: &[usize]| -> Vec<f32> {
        let mut c = Compressor::new(
            fs,
            CompressorParams {
                threshold_db: -20.0,
                ratio: 4.0,
                attack_ms: 4.0,
                release_ms: 60.0,
                knee_db: 6.0,
                lookahead_ms: 2.0,
                detector: DetectorKind::Peak,
                stereo_link: true,
                sidechain_hpf_hz: 60.0,
                ..Default::default()
            },
        );
        let mut out = Vec::with_capacity(n);
        let mut pos = 0;
        let mut ci = 0;
        while pos < n {
            let len = chunks[ci % chunks.len()].min(n - pos);
            for &x in &input[pos..pos + len] {
                out.push(c.process_mono_sc(x, x * 0.9));
            }
            pos += len;
            ci += 1;
        }
        out
    };
    let ref_comp = run_comp(&[n]);
    for chunks in [&[1usize, 7, 137][..], &[17, 255][..]] {
        let out = run_comp(chunks);
        let err = out.iter().zip(ref_comp.iter()).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
        assert!(err < 1e-6, "compressor block-size error {err}");
    }

    let run_lim = |chunks: &[usize]| -> Vec<f32> {
        let mut lim = Limiter::new(
            fs,
            LimiterParams { ceiling_db: -6.0, release_ms: 40.0, lookahead_ms: 1.5, stereo_link: true },
        );
        let mut out = Vec::with_capacity(n);
        let mut pos = 0;
        let mut ci = 0;
        while pos < n {
            let len = chunks[ci % chunks.len()].min(n - pos);
            for &x in &input[pos..pos + len] {
                out.push(lim.process_mono(x * 2.0));
            }
            pos += len;
            ci += 1;
        }
        out
    };
    let ref_lim = run_lim(&[n]);
    for chunks in [&[1usize, 7, 137][..], &[23, 101][..]] {
        let out = run_lim(chunks);
        let err = out.iter().zip(ref_lim.iter()).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
        assert!(err < 1e-6, "limiter block-size error {err}");
    }

    let run_stft = |chunks: &[usize]| -> Vec<f32> {
        let mut sp = SpectralProcessor::new(512, 128, WindowKind::Hann);
        let mut out = vec![0.0f32; n];
        let mut pos = 0;
        let mut ci = 0;
        while pos < n {
            let len = chunks[ci % chunks.len()].min(n - pos);
            sp.process_block(&input[pos..pos + len], &mut out[pos..pos + len], |spec| {
                for (k, c) in spec.iter_mut().enumerate() {
                    if k > 60 {
                        c.re = 0.0;
                        c.im = 0.0;
                    }
                }
            });
            pos += len;
            ci += 1;
        }
        out
    };
    let ref_stft = run_stft(&[n]);
    for chunks in [&[1usize, 7, 137][..], &[64, 64, 512][..]] {
        let out = run_stft(chunks);
        let err = out.iter().zip(ref_stft.iter()).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
        assert!(err < 1e-6, "STFT block-size error {err}");
    }

    let ir: Vec<f32> = (0..150).map(|i| 0.5f32.powi(i as i32 % 5) * (i as f32 * 0.1).sin()).collect();
    let run_conv = |chunks: &[usize]| -> Vec<f32> {
        let mut c = FftConvolver::new(&ir, 64);
        let mut out = vec![0.0f32; n];
        let mut pos = 0;
        let mut ci = 0;
        while pos < n {
            let len = chunks[ci % chunks.len()].min(n - pos);
            c.process_block(&input[pos..pos + len], &mut out[pos..pos + len]);
            pos += len;
            ci += 1;
        }
        out
    };
    let ref_conv = run_conv(&[n]);
    for chunks in [&[1usize, 7, 137][..], &[31, 33][..]] {
        let out = run_conv(chunks);
        let err = out.iter().zip(ref_conv.iter()).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
        assert!(err < 1e-6, "convolver block-size error {err}");
    }
}

#[test]
fn reset_clears_state_to_silence() {
    let fs = 48_000.0f32;
    let exc = white_noise(1024, 42, 0.5);
    macro_rules! check_reset {
        ($name:expr, $proc:expr, $feed:expr, $out:expr) => {{
            let mut p = $proc;
            for &x in &exc[..512] {
                let _ = $feed(&mut p, x);
            }
            p.reset();
            let mut buf = Vec::with_capacity(512);
            for _ in 0..512 {
                buf.push($out(&mut p));
            }
            assert!(peak(&buf) < 1e-5, "{}: residual after reset {}", $name, peak(&buf));
        }};
    }
    check_reset!("svf", Svf::new(), |p: &mut Svf, x| p.process(x, 1000.0, 1.0, fs).low, |p: &mut Svf| p
        .process(0.0, 1000.0, 1.0, fs)
        .low);
    check_reset!(
        "ladder",
        Ladder::new(fs),
        |p: &mut Ladder, x| p.process_with(x, 800.0, 2.5, 6.0),
        |p: &mut Ladder| p.process(0.0)
    );
    check_reset!(
        "biquad",
        TptBiquad::peak(fs, 1000.0, 2.0, 6.0),
        |p: &mut TptBiquad, x| p.process(x),
        |p: &mut TptBiquad| p.process(0.0)
    );
    check_reset!(
        "fdn8",
        Fdn8::new(fs, 1.2, 40.0, 8000.0, 0.1),
        |p: &mut Fdn8, x: f32| p.process_mono(x),
        |p: &mut Fdn8| p.process_mono(0.0)
    );
    check_reset!(
        "fdn16",
        Fdn16::new(fs, 1.2, 40.0, 8000.0, 0.1),
        |p: &mut Fdn16, x: f32| p.process_mono(x),
        |p: &mut Fdn16| p.process_mono(0.0)
    );
    check_reset!("plate", Plate::new(fs), |p: &mut Plate, x| p.process_mono(x), |p: &mut Plate| p.process_mono(0.0));
    check_reset!("room", Room::new(fs), |p: &mut Room, x| p.process_mono(x), |p: &mut Room| p.process_mono(0.0));
    check_reset!("spring", Spring::new(fs), |p: &mut Spring, x| p.process_mono(x), |p: &mut Spring| p
        .process_mono(0.0));
    check_reset!("chorus", Chorus::new(fs), |p: &mut Chorus, x| p.process_mono(x), |p: &mut Chorus| p
        .process_mono(0.0));
    check_reset!("shimmer", Shimmer::new(fs), |p: &mut Shimmer, x| p.process_mono(x), |p: &mut Shimmer| p
        .process_mono(0.0));
    check_reset!("comb", Comb::new(fs, 100.0), |p: &mut Comb, x| p.process(x), |p: &mut Comb| p.process(0.0));
    check_reset!(
        "allpass",
        AllpassDiffuser::new(fs, 5.0, 0.6),
        |p: &mut AllpassDiffuser, x| p.process(x),
        |p: &mut AllpassDiffuser| p.process(0.0)
    );
    check_reset!(
        "karplus",
        KarplusStrong::new(fs),
        |p: &mut KarplusStrong, x| p.process(x),
        |p: &mut KarplusStrong| p.process(0.0)
    );
    check_reset!("bore", WindBore::new(fs), |p: &mut WindBore, x| p.process(x), |p: &mut WindBore| p.process(0.0));
    check_reset!(
        "modal",
        ModalBank::new(fs),
        |p: &mut ModalBank, x: f32| {
            p.harmonic_modes(440.0, 4, 0.0, 1.0, 0.6, 0.2);
            p.strike(x);
            p.process()
        },
        |p: &mut ModalBank| p.process()
    );
    check_reset!(
        "drum",
        DrumModel::new(fs, DrumKind::Snare),
        |p: &mut DrumModel, x: f32| {
            p.trigger(x.abs());
            p.process()
        },
        |p: &mut DrumModel| p.process()
    );
    check_reset!("formant", FormantBank::new(fs), |p: &mut FormantBank, x| p.process(x), |p: &mut FormantBank| p
        .process(0.0));
    check_reset!(
        "hammer",
        HammerExcitation::new(fs),
        |p: &mut HammerExcitation, x: f32| {
            p.trigger(x.abs());
            p.process()
        },
        |p: &mut HammerExcitation| p.process()
    );
    check_reset!(
        "sympathetic",
        SympatheticBank::new(fs, 220.0, 6),
        |p: &mut SympatheticBank, x| p.process(x),
        |p: &mut SympatheticBank| p.process(0.0)
    );
    check_reset!(
        "membrane",
        TwoMassMembrane::new(fs, 80.0, 0.3),
        |p: &mut TwoMassMembrane, x: f32| {
            p.strike(x);
            p.process()
        },
        |p: &mut TwoMassMembrane| p.process()
    );
    check_reset!(
        "oversampler",
        Oversampler::new(OversampleFactor::X4, 1),
        |p: &mut Oversampler, x| p.process_mono(x, |v| (v * 2.0).tanh()),
        |p: &mut Oversampler| p.process_mono(0.0, |v| v)
    );
    check_reset!(
        "limiter",
        Limiter::new(fs, LimiterParams { ceiling_db: -6.0, lookahead_ms: 1.0, ..Default::default() }),
        |p: &mut Limiter, x| p.process_mono(x),
        |p: &mut Limiter| p.process_mono(0.0)
    );
    check_reset!("gate", Gate::new(fs, GateParams::default()), |p: &mut Gate, x| p.process_mono(x), |p: &mut Gate| p
        .process_mono(0.0));
    check_reset!(
        "compressor",
        Compressor::new(fs, CompressorParams { lookahead_ms: 1.0, ..Default::default() }),
        |p: &mut Compressor, x| p.process_mono(x),
        |p: &mut Compressor| p.process_mono(0.0)
    );
    check_reset!(
        "expander",
        Expander::new(fs, ExpanderParams { lookahead_ms: 1.0, ..Default::default() }),
        |p: &mut Expander, x| p.process_mono(x),
        |p: &mut Expander| p.process_mono(0.0)
    );
    check_reset!(
        "true_peak",
        TruePeakDetector::new(),
        |p: &mut TruePeakDetector, x| p.process(x),
        |p: &mut TruePeakDetector| p.process(0.0)
    );
    check_reset!(
        "fir",
        FirFilter::lowpass(65, 2000.0, fs, WindowKind::Kaiser(8.6)),
        |p: &mut FirFilter, x| p.process(x),
        |p: &mut FirFilter| p.process(0.0)
    );
    check_reset!(
        "convolver",
        FftConvolver::new(&[0.5, 0.25, 0.125], 32),
        |p: &mut FftConvolver, x| p.process_sample(x),
        |p: &mut FftConvolver| p.process_sample(0.0)
    );
    check_reset!("dc_blocker", DcBlocker::for_rate(fs), |p: &mut DcBlocker, x| p.process(x), |p: &mut DcBlocker| p
        .process(0.0));
    check_reset!(
        "spectral",
        SpectralProcessor::new(256, 64, WindowKind::Hann),
        |p: &mut SpectralProcessor, x| {
            let mut o = [0.0f32; 1];
            p.process_block(&[x], &mut o, |_| {});
            o[0]
        },
        |p: &mut SpectralProcessor| {
            let mut o = [0.0f32; 1];
            p.process_block(&[0.0], &mut o, |_| {});
            o[0]
        }
    );
    // Stateful LFO class objects reset too.
    check_reset!(
        "adsr",
        Adsr::new(fs, AdsrParams::default()),
        |p: &mut Adsr, _x| {
            p.gate_on();
            p.next()
        },
        |p: &mut Adsr| p.next()
    );
    check_reset!(
        "pitch_bend",
        PitchBend::new(fs, 2.0),
        |p: &mut PitchBend, x| {
            p.set_bend(x);
            p.next_semitones()
        },
        |p: &mut PitchBend| p.next_semitones()
    );
    // Generators with non-zero reset outputs or argument-taking resets: reset clears phase/state.
    let mut osc = Oscillator::new_with(fs, Waveform::Saw, 220.0);
    for i in 0..500 {
        let _ = osc.next_at(220.0 + (i as f32 * 0.01).sin() * 10.0);
    }
    osc.reset();
    assert_eq!(osc.phase(), 0.0);
    assert!(osc.next().abs() < 1e-6, "oscillator reset phase");
    let mut lfo = Lfo::new(fs, 3.0, LfoShape::Sine, 1);
    for _ in 0..500 {
        let _ = lfo.next();
    }
    lfo.reset();
    assert!(lfo.next().abs() < 2e-3, "LFO reset phase");
    let mut supersaw = Supersaw::new(fs, 5);
    for _ in 0..300 {
        let _ = supersaw.process(220.0);
    }
    supersaw.reset();
    let (sl, sr) = supersaw.process(220.0);
    assert!(sl.is_finite() && sr.is_finite());
    let mut glide = Glide::new(fs, 10.0, 220.0);
    glide.set_target_hz(440.0);
    for _ in 0..100 {
        let _ = glide.next();
    }
    glide.reset(220.0);
    assert!((glide.current_hz() - 220.0).abs() < 0.01);
    let mut slew = SlewLimiter::new(fs, 5.0, 5.0);
    for _ in 0..100 {
        let _ = slew.process(1.0);
    }
    slew.reset(0.0);
    assert_eq!(slew.process(0.0), 0.0);
    let mut smoother = Smoother::one_pole(fs, 10.0, 0.0);
    smoother.set_target(1.0);
    for _ in 0..100 {
        let _ = smoother.next_value();
    }
    smoother.jump(0.0);
    assert_eq!(smoother.next_value(), 0.0);
    let mut noise = Noise::new(1, NoiseColor::Pink);
    for _ in 0..100 {
        let _ = noise.sample();
    }
    noise.reset(1);
    assert!(noise.sample().is_finite());
    // Meters reset to empty.
    let mut meter = LoudnessMeter::new(fs, 2);
    for &x in &exc {
        meter.process_frame(&[x, x]);
    }
    meter.finish();
    meter.reset();
    assert_eq!(meter.integrated_lufs(), f32::NEG_INFINITY);
    assert_eq!(meter.true_peak_db(), f32::NEG_INFINITY);
    assert_eq!(meter.samples_seen(), 0);
    let mut tape = TapeHysteresis::new();
    for &x in &exc[..128] {
        tape.process(x);
    }
    tape.reset();
    assert_eq!(tape.process(0.0), 0.0);
    let mut bit = BitCrusher::new(fs, 6000.0, 6.0, 0.5);
    bit.set_dither(false);
    for &x in &exc[..128] {
        bit.process(x);
    }
    bit.reset();
    let _ = bit.process(0.0);
    let mut pre = PreEmphasis::new(fs, 2000.0);
    let mut de = DeEmphasis::new(fs, 2000.0);
    for &x in &exc[..128] {
        let _ = de.process(pre.process(x));
    }
    pre.reset();
    de.reset();
    assert_eq!(pre.process(0.0), 0.0);
    assert_eq!(de.process(0.0), 0.0);
    let mut cq = ConstantQBank::new(fs, 100.0, 4000.0, 6, 10.0);
    for &x in &exc[..256] {
        cq.process(x);
    }
    cq.reset();
    assert!(cq.levels().iter().all(|v| *v == 0.0));
    let mut mt = MultiTapDelay::room(fs);
    for &x in &exc[..256] {
        mt.process_stereo(x);
    }
    mt.reset();
    assert_eq!(mt.process_stereo(0.0), (0.0, 0.0));
    let mut pitch = PitchShifter::new(fs);
    for &x in &exc[..256] {
        pitch.process(x);
    }
    pitch.reset();
    assert_eq!(pitch.process(0.0), 0.0);
    let mut vibrato = Vibrato::new(fs);
    for &x in &exc[..256] {
        vibrato.process(x);
    }
    vibrato.reset();
    assert_eq!(vibrato.process(0.0), 0.0);
    let mut surge = GraphicEq::iso31(fs);
    for &x in &exc[..256] {
        surge.process(x);
    }
    surge.reset();
    assert_eq!(surge.process(0.0), 0.0);
    let mut wt = WavetableOsc::new(fs, WaveTable::sine(), WaveTable::saw());
    wt.set_frequency(220.0);
    for _ in 0..256 {
        wt.next();
    }
    wt.reset();
    assert_eq!(wt.next(), 0.0);
}

#[test]
fn nan_and_inf_never_poison_state() {
    let fs = 48_000.0f32;
    let bad = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 1e30];
    let mut all = Vec::new();

    let mut svf = Svf::new();
    for &x in &bad {
        all.push(svf.process(x, f32::NAN, f32::NAN, fs).low);
    }
    let mut ladder = Ladder::new(fs);
    for &x in &bad {
        all.push(ladder.process_with(x, f32::NAN, f32::NAN, f32::NAN));
    }
    let mut bq = TptBiquad::new(BiquadKind::Peak, fs, 1000.0, 2.0, 6.0);
    for &x in &bad {
        all.push(bq.process(x));
    }
    let mut tilt = TiltEq::new(fs, 1000.0, 6.0);
    let mut ts = ToneStack::tone_stack(fs);
    ts.set(f32::NAN, f32::INFINITY, f32::NEG_INFINITY);
    let mut geq = GraphicEq::iso31(fs);
    geq.set_gain(3, f32::NAN);
    let mut op = OnePole::new();
    for &x in &bad {
        all.push(tilt.process(x));
        all.push(ts.process(x));
        all.push(geq.process(x));
        all.push(op.process(x, f32::NAN, fs).low);
        all.push(op.process(x, f32::INFINITY, fs).high);
    }
    let mut fdn = Fdn16::new(fs, 1.0, 40.0, 8000.0, 0.2);
    fdn.set_rt60(f32::NAN);
    fdn.set_damping(f32::NAN);
    fdn.set_size_ms(f32::NAN);
    fdn.set_modulation_ms(f32::NAN);
    let mut plate = Plate::new(fs);
    plate.set(f32::NAN, f32::NAN, f32::NAN, f32::NAN);
    let mut room = Room::new(fs);
    room.set(f32::NAN, f32::NAN, f32::NAN, f32::NAN);
    let mut spring = Spring::new(fs);
    spring.set(f32::NAN, f32::NAN, f32::NAN);
    let mut chorus = Chorus::new(fs);
    chorus.set(f32::NAN, f32::NAN, f32::NAN, f32::NAN, f32::NAN);
    let mut comb = Comb::new(fs, 100.0);
    comb.set(f32::NAN, f32::NAN, f32::NAN);
    let mut ap = AllpassDiffuser::new(fs, 5.0, 0.6);
    ap.set(f32::NAN, f32::NAN);
    let mut shifter = PitchShifter::new(fs);
    shifter.set_ratio(f32::NAN);
    shifter.set_window_ms(f32::NAN);
    let mut shimmer = Shimmer::new(fs);
    shimmer.set(f32::NAN, f32::NAN, f32::NAN, f32::NAN, f32::NAN);
    let mut vibrato = Vibrato::new(fs);
    vibrato.set(f32::NAN, f32::NAN, f32::NAN);
    for &x in &bad {
        let (a, b) = fdn.process_stereo(x, x);
        all.extend([a, b]);
        let (a, b) = plate.process_stereo(x, x);
        all.extend([a, b]);
        let (a, b) = room.process_stereo(x, x);
        all.extend([a, b]);
        let (a, b) = spring.process_stereo(x, x);
        all.extend([a, b]);
        let (a, b) = chorus.process_stereo(x, x);
        all.extend([a, b]);
        all.push(comb.process(x));
        all.push(ap.process(x));
        all.push(shifter.process(x));
        let (a, b) = shimmer.process_stereo(x, x);
        all.extend([a, b]);
        all.push(vibrato.process(x));
    }
    let mut osc = Oscillator::new_with(fs, Waveform::Saw, 220.0);
    let mut wt = WavetableOsc::preset(fs, Waveform::Sine, Waveform::Saw);
    wt.set_frequency(f32::NAN);
    wt.set_morph(f32::NAN);
    let mut ss = Supersaw::new(fs, 5);
    ss.set_detune_cents(f32::NAN);
    ss.set_stereo_width(f32::NAN);
    ss.set_gain(f32::NAN);
    let mut lfo = Lfo::new(fs, f32::NAN, LfoShape::SampleHold, 3);
    let mut adsr = Adsr::new(fs, AdsrParams::new(f32::NAN, f32::NAN, f32::NAN, f32::NAN));
    adsr.gate_on();
    let mut slew = SlewLimiter::new(fs, f32::NAN, f32::NAN);
    let mut glide = Glide::new(fs, f32::NAN, f32::NAN);
    glide.set_target_hz(f32::NAN);
    let mut bend = PitchBend::new(fs, f32::NAN);
    bend.set_bend(f32::NAN);
    let mut smoother = Smoother::linear(fs, f32::NAN, f32::NAN);
    smoother.set_target(f32::NAN);
    for &x in &bad {
        all.push(osc.next_at(x));
        all.push(wt.next());
        let (a, b) = ss.process(x);
        all.extend([a, b]);
        all.push(lfo.next());
        all.push(adsr.next());
        all.push(slew.process(x));
        all.push(glide.next());
        all.push(bend.next_semitones());
        all.push(smoother.next_value());
    }
    let mut shaper = Waveshaper::new(ShaperKind::Tube);
    shaper.set_drive_db(f32::NAN);
    shaper.set_bias(f32::NAN);
    shaper.set_output_gain(f32::NAN);
    shaper.set_mix(f32::NAN);
    let mut tape = TapeHysteresis::new();
    tape.set_memory(f32::NAN);
    tape.set_drive_db(f32::NAN);
    tape.set_bias(f32::NAN);
    let mut pre = PreEmphasis::from_coeff(f32::NAN);
    let mut de = DeEmphasis::from_coeff(f32::NAN);
    let mut bits = BitCrusher::new(fs, f32::NAN, f32::NAN, f32::NAN);
    bits.set_dither(true);
    let mut os = Oversampler::new(OversampleFactor::X4, 2);
    for &x in &bad {
        all.push(shaper.process(x));
        all.push(tape.process(x));
        all.push(pre.process(x));
        all.push(de.process(x));
        all.push(bits.process(x));
        let (a, b) = os.process_stereo(x, x, |v| (v * 3.0).tanh());
        all.extend([a, b]);
    }
    let mut comp = Compressor::new(
        fs,
        CompressorParams {
            threshold_db: f32::NAN,
            ratio: f32::INFINITY,
            attack_ms: f32::NAN,
            release_ms: f32::NAN,
            knee_db: f32::NAN,
            makeup_db: f32::NAN,
            lookahead_ms: f32::NAN,
            rms_ms: f32::NAN,
            sidechain_hpf_hz: f32::NAN,
            ..Default::default()
        },
    );
    let mut exp = Expander::new(
        fs,
        ExpanderParams {
            threshold_db: f32::NAN,
            ratio: f32::NAN,
            attack_ms: f32::NAN,
            release_ms: f32::NAN,
            range_db: f32::NAN,
            lookahead_ms: f32::NAN,
            ..Default::default()
        },
    );
    let mut gate = Gate::new(
        fs,
        GateParams {
            threshold_db: f32::NAN,
            attack_ms: f32::NAN,
            release_ms: f32::NAN,
            hold_ms: f32::NAN,
            hysteresis_db: f32::NAN,
            range_db: f32::NAN,
            lookahead_ms: f32::NAN,
            ..Default::default()
        },
    );
    let mut lim = Limiter::new(
        fs,
        LimiterParams { ceiling_db: f32::NAN, release_ms: f32::NAN, lookahead_ms: f32::NAN, stereo_link: true },
    );
    for &x in &bad {
        all.push(comp.process_mono_sc(x, x));
        all.push(exp.process_mono_sc(x, x));
        all.push(gate.process_mono_sc(x, x));
        all.push(lim.process_mono(x));
    }
    let mut meter = LoudnessMeter::new(fs, 2);
    for &x in &bad {
        meter.process_frame(&[x, x]);
    }
    meter.finish();
    assert!(!meter.true_peak_db().is_nan());
    assert!(!meter.momentary_lufs().is_nan());
    let mut ks = KarplusStrong::new(fs);
    ks.set_frequency(f32::NAN);
    ks.set_decay(f32::NAN);
    ks.set_brightness(f32::NAN);
    ks.set_pick_position(f32::NAN);
    ks.pluck(f32::NAN);
    let mut bore = WindBore::new(fs);
    bore.set_frequency(f32::NAN);
    bore.set_decay(f32::NAN);
    bore.set_brightness(f32::NAN);
    bore.set_drive(f32::NAN);
    let mut modal = ModalBank::new(fs);
    modal.harmonic_modes(f32::NAN, 8, f32::NAN, f32::NAN, f32::NAN, f32::NAN);
    modal.strike(f32::NAN);
    let mut drum = DrumModel::new(fs, DrumKind::Clap);
    drum.set_pitch(f32::NAN);
    drum.set_decay(f32::NAN);
    drum.set_tone(f32::NAN);
    drum.set_level(f32::NAN);
    drum.set_drive(f32::NAN);
    drum.trigger(f32::NAN);
    let mut formant = FormantBank::new(fs);
    formant.set_formants(&[(f32::NAN, f32::NAN, f32::NAN)]);
    formant.set_smoothing_ms(f32::NAN);
    formant.set_output_gain(f32::NAN);
    let mut hammer = HammerExcitation::new(fs);
    hammer.set_decay_ms(f32::NAN);
    hammer.set_brightness(f32::NAN);
    hammer.trigger(f32::NAN);
    let mut symp = SympatheticBank::new(fs, f32::NAN, 6);
    symp.set_root(f32::NAN);
    symp.set_inharmonicity(f32::NAN);
    symp.set_pedal(f32::NAN);
    let mut membrane = TwoMassMembrane::new(fs, f32::NAN, f32::NAN);
    membrane.strike(f32::NAN);
    let mut sp = SpectralProcessor::new(256, 64, WindowKind::Hann);
    let mut sp_out = [0.0f32; 8];
    sp.process_block(&bad, &mut sp_out, |_| {});
    let mut conv = FftConvolver::new(&[f32::NAN, 1.0, f32::INFINITY], 16);
    for &x in &bad[..3] {
        all.push(conv.process_sample(x));
    }
    let mut fir = FirFilter::new(&[f32::NAN, 1.0, 0.5]);
    for &x in &bad {
        all.push(fir.process(x));
    }
    let mut cq = ConstantQBank::new(fs, f32::NAN, f32::NAN, 0, f32::NAN);
    for &x in &bad {
        cq.process(x);
    }
    let mut cq_levels = cq.levels().to_vec();
    for &x in &bad {
        all.push(ks.process(x));
        all.push(bore.process(x));
        all.push(modal.process());
        all.push(drum.process());
        all.push(formant.process(x));
        all.push(hammer.process());
        all.push(symp.process(x));
        all.push(membrane.process());
    }
    all.extend(sp_out);
    all.extend(cq_levels.drain(..));
    check_finite("nan_proof_suite", &all);

    // After the storm, normal processing still works (no stuck states).
    let mut svf = Svf::new();
    for &x in &bad[..3] {
        svf.process(x, 1000.0, 1.0, fs);
    }
    let mut peak_out = 0.0f32;
    for i in 0..4800 {
        let x = (TAU * 997.0 * i as f32 / fs).sin();
        let y = svf.process(x, 1000.0, 0.7071, fs);
        peak_out = peak_out.max(y.low.abs());
    }
    assert!(peak_out > 0.5 && peak_out < 2.0, "svf recovery {peak_out}");
}

#[test]
fn latency_contracts_are_exact() {
    let fs = 48_000.0f32;
    // Lookahead primitive.
    let mut la = Lookahead::new(fs, 50.0);
    la.set_ms(2.0, fs);
    assert_eq!(la.latency_samples(), 96);
    let mut out = vec![0.0f32; 300];
    for i in 0..300 {
        out[i] = la.process(if i == 7 { 0.5 } else { 0.0 });
    }
    assert!((out[7 + 96] - 0.5).abs() < 1e-6);
    assert_eq!(out.iter().filter(|v| v.abs() > 0.1).count(), 1);
    // Limiter.
    let mut lim =
        Limiter::new(fs, LimiterParams { ceiling_db: -6.0, release_ms: 50.0, lookahead_ms: 1.0, stereo_link: true });
    let lat = lim.latency_samples();
    assert_eq!(lat, 48);
    let mut lim_out = vec![0.0f32; 300];
    for i in 0..300 {
        lim_out[i] = lim.process_mono(if i == 11 { 0.25 } else { 0.0 });
    }
    assert!((lim_out[11 + lat] - 0.25).abs() < 1e-5, "limiter delayed {}", lim_out[11 + lat]);
    assert_eq!(lim_out.iter().filter(|v| v.abs() > 0.1).count(), 1);
    // Compressor look-ahead (quiet signal passes delayed with unity gain).
    let mut comp = Compressor::new(
        fs,
        CompressorParams {
            threshold_db: 0.0,
            ratio: 2.0,
            attack_ms: 0.0,
            release_ms: 100.0,
            knee_db: 0.0,
            lookahead_ms: 2.0,
            detector: DetectorKind::Peak,
            ..Default::default()
        },
    );
    assert_eq!(comp.latency_samples(), 96);
    let mut c_out = vec![0.0f32; 400];
    for i in 0..400 {
        c_out[i] = comp.process_mono(if i == 5 { 0.25 } else { 0.0 });
    }
    assert!((c_out[5 + 96] - 0.25).abs() < 1e-5);
    // Expander / gate look-ahead (sustained above-threshold burst passes delayed).
    let mut exp = Expander::new(
        fs,
        ExpanderParams {
            threshold_db: -60.0,
            ratio: 2.0,
            attack_ms: 0.0,
            release_ms: 0.0,
            knee_db: 0.0,
            lookahead_ms: 1.0,
            ..Default::default()
        },
    );
    assert_eq!(exp.latency_samples(), 48);
    let mut e_out = vec![0.0f32; 300];
    for i in 0..300 {
        e_out[i] = exp.process_mono(if (5..200).contains(&i) { 0.25 } else { 0.0 });
    }
    assert!((e_out[5 + 48] - 0.25).abs() < 1e-4, "expander delayed {}", e_out[5 + 48]);
    let mut gate = Gate::new(
        fs,
        GateParams {
            threshold_db: -60.0,
            attack_ms: 0.0,
            release_ms: 0.0,
            hold_ms: 0.0,
            hysteresis_db: 0.0,
            range_db: 60.0,
            lookahead_ms: 1.0,
            ..Default::default()
        },
    );
    assert_eq!(gate.latency_samples(), 48);
    let mut g_out = vec![0.0f32; 300];
    for i in 0..300 {
        g_out[i] = gate.process_mono(if i == 5 { 0.25 } else { 0.0 });
    }
    assert!((g_out[5 + 48] - 0.25).abs() < 1e-4, "gate delayed {}", g_out[5 + 48]);
    // Oversampler all factors.
    for factor in [OversampleFactor::X2, OversampleFactor::X4, OversampleFactor::X8, OversampleFactor::X16] {
        let mut os = Oversampler::new(factor, 1);
        let lat = os.latency_samples();
        assert_eq!(lat, 64);
        let mut o = vec![0.0f32; 300];
        for i in 0..300 {
            o[i] = os.process_mono(if i == 9 { 1.0 } else { 0.0 }, |v| v);
        }
        let (idx, _) = o.iter().enumerate().max_by(|a, b| a.1.abs().partial_cmp(&b.1.abs()).unwrap()).unwrap();
        assert_eq!(idx, 9 + lat, "oversampler X{} peak at {idx}", factor.as_usize());
    }
    // SpectralProcessor: latency = ceil(N/hop)*hop - 1; N-1 when hop divides N.
    let mut sp = SpectralProcessor::new(256, 64, WindowKind::Hann);
    assert_eq!(sp.latency_samples(), 255);
    let mut s_out = vec![0.0f32; 600];
    for i in 0..600 {
        s_out[i] = if i == 20 {
            let mut o = [0.0f32; 1];
            sp.process_block(&[1.0], &mut o, |_| {});
            o[0]
        } else {
            let mut o = [0.0f32; 1];
            sp.process_block(&[0.0], &mut o, |_| {});
            o[0]
        };
    }
    let (idx, val) = s_out.iter().enumerate().max_by(|a, b| a.1.abs().partial_cmp(&b.1.abs()).unwrap()).unwrap();
    assert_eq!(idx, 20 + 255, "STFT impulse at {idx}");
    assert!(val.abs() > 0.9 && val.abs() < 1.1, "STFT impulse amplitude {val}");
    let mut odd_sp = SpectralProcessor::new(256, 100, WindowKind::Hann);
    let expected_odd = 255usize;
    assert_eq!(odd_sp.latency_samples(), expected_odd);
    let mut o_out = vec![0.0f32; 800];
    for i in 0..800 {
        let mut o = [0.0f32; 1];
        odd_sp.process_block(&[if i == 20 { 1.0 } else { 0.0 }], &mut o, |_| {});
        o_out[i] = o[0];
    }
    let (idx, _) = o_out.iter().enumerate().max_by(|a, b| a.1.abs().partial_cmp(&b.1.abs()).unwrap()).unwrap();
    assert_eq!(idx, 20 + expected_odd, "odd-hop STFT impulse at {idx}");
    // FftConvolver latency = block size.
    let mut conv = FftConvolver::new(&[1.0, 0.5, 0.25], 64);
    assert_eq!(conv.latency_samples(), 64);
    let mut c = vec![0.0f32; 300];
    for i in 0..300 {
        c[i] = conv.process_sample(if i == 10 { 1.0 } else { 0.0 });
    }
    assert!((c[10 + 64] - 1.0).abs() < 1e-5);
    assert!((c[10 + 65] - 0.5).abs() < 1e-5);
    assert!((c[10 + 66] - 0.25).abs() < 1e-5);
    // FirFilter linear-phase latency.
    let h = design_lowpass(129, 3000.0, fs, WindowKind::Kaiser(8.6));
    let mut fir = FirFilter::new(&h);
    assert_eq!(fir.latency_samples(), 64);
    let mut f = vec![0.0f32; 300];
    for i in 0..300 {
        f[i] = fir.process(if i == 10 { 1.0 } else { 0.0 });
    }
    assert!((f[10 + 64] - h[64]).abs() < 1e-6);
}

#[test]
fn bypass_paths_are_bit_exact() {
    let input: Vec<f32> = (0..257).map(|i| (i as f32 * 0.17).sin() * 0.8).collect();
    let mut output = vec![0.0f32; input.len()];
    let mut bypass = Bypass::new(true);
    assert!(bypass.is_enabled());
    bypass.process(&input, &mut output);
    assert_eq!(input, output);
    assert_eq!(bypass.select(0.123_456_7, 999.0), 0.123_456_7);
    bypass.set_enabled(false);
    output.fill(7.0);
    bypass.process(&input, &mut output);
    assert!(output.iter().all(|v| *v == 7.0));
    assert_eq!(bypass.select(0.25, 0.5), 0.5);
    // copy_bypass handles differing lengths without panicking.
    let mut short = vec![0.0f32; 3];
    aq_dsp::copy_bypass(&input, &mut short);
    assert_eq!(short, input[..3]);
    // Oversampler exact bypass (including non-finite samples, copied untouched).
    let mut os = Oversampler::new(OversampleFactor::X4, 2);
    os.set_bypass(true);
    assert!(os.is_bypassed());
    let mut count = 0usize;
    for i in 0..100 {
        let l = input[i];
        let r = -input[i];
        let (yl, yr) = os.process_stereo(l, r, |v| v * 3.0);
        assert_eq!(yl, l);
        assert_eq!(yr, r);
        count += 1;
    }
    assert_eq!(count, 100);
    let odd = f32::NAN;
    let (yl, yr) = os.process_stereo(odd, -odd, |v| v);
    assert!(yl.is_nan() && yr.is_nan());
    os.set_bypass(false);
    assert!(!os.is_bypassed());
    // Filter bypass helper used by plugin wrappers.
    let mut bypassed = Bypass::new(true);
    let processed: Vec<f32> = input.iter().map(|x| (x * 10.0).tanh()).collect();
    let mut final_out = vec![0.0f32; input.len()];
    bypassed.process(&processed, &mut final_out);
    assert_eq!(final_out, processed);
    bypassed.set_enabled(false);
}

#[test]
fn zero_and_tiny_buffers_do_not_panic() {
    let fs = 48_000.0f32;
    // testutil handles empty inputs.
    assert_eq!(sine(440.0, 1.0, fs, 0.0).len(), 0);
    assert_eq!(sine(440.0, 1.0, fs, f32::NAN).len(), 0);
    assert_eq!(peak(&[]), 0.0);
    assert_eq!(rms(&[]), 0.0);
    assert!(peak_db(&[]).is_infinite());
    assert_eq!(dc_offset(&[]), 0.0);
    assert_eq!(null_difference_db(&[], &[]), f32::NEG_INFINITY);
    assert_eq!(click_detection(&[]), 0.0);
    assert_eq!(dominant_frequency(&[], fs), 0.0);
    assert_eq!(spectral_centroid(&[], fs), 0.0);
    assert_eq!(thd(&[], 1000.0, fs, 5), 0.0);
    assert_eq!(zero_crossing_frequency(&[], fs), 0.0);
    assert_eq!(stereo_correlation(&[], &[]), 0.0);
    assert_eq!(best_delay(&[], &[], 4), 0);
    assert_eq!(impulse(0, 0, 1.0).len(), 0);
    assert_eq!(ramp(0, 0.0, 1.0).len(), 0);
    assert_eq!(ramp(1, 0.3, 1.0), vec![0.3]);
    assert_eq!(deinterleave(&[], 2).len(), 2);
    // Block processing with empty buffers.
    let mut out = [0.0f32; 4];
    let mut sp = SpectralProcessor::new(64, 16, WindowKind::Hann);
    sp.process_block(&[], &mut out, |_| {});
    let mut conv = FftConvolver::new(&[1.0, 0.5], 16);
    conv.process_block(&[], &mut out);
    let mut fir = FirFilter::lowpass(31, 2000.0, fs, WindowKind::Hann);
    fir.process_block(&[], &mut out);
    let mut cq = ConstantQBank::new(fs, 100.0, 2000.0, 6, 10.0);
    cq.process_block(&[]);
    let mut comp = Compressor::new(fs, CompressorParams::default());
    let _ = comp.process_mono(0.0);
    let mut meter = LoudnessMeter::new(fs, 2);
    meter.process_interleaved(&[]);
    meter.process_planar(&[]);
    meter.process_planar(&[&[]]);
    meter.finish();
    assert_eq!(meter.integrated_lufs(), f32::NEG_INFINITY);
    // Single-sample / tiny buffers.
    for n in [1usize, 2, 3, 7, 13] {
        let buf = tone(n, fs, 997.0, 0.5);
        check_finite("tiny stft", &{
            let mut sp = SpectralProcessor::new(256, 64, WindowKind::Hann);
            let mut o = vec![0.0f32; n];
            sp.process_block(&buf, &mut o, |_| {});
            o
        });
        let mut meter = LoudnessMeter::new(fs, 1);
        for &x in &buf {
            meter.process_frame(&[x]);
        }
        assert!(meter.integrated_lufs().is_infinite());
        let mut os = Oversampler::new(OversampleFactor::X4, 1);
        for &x in &buf {
            assert!(os.process_mono(x, |v| v.tanh()).is_finite());
        }
        let mut ks = KarplusStrong::new(fs);
        ks.pluck(0.5);
        for _ in 0..n {
            assert!(ks.process(0.0).is_finite());
        }
        let mut modal = ModalBank::new(fs);
        modal.harmonic_modes(440.0, 4, 0.0, 0.5, 0.6, 0.2);
        modal.strike(0.5);
        for _ in 0..n {
            assert!(modal.process().is_finite());
        }
        let mut drum = DrumModel::new(fs, DrumKind::Kick);
        drum.trigger(0.5);
        for _ in 0..n {
            assert!(drum.process().is_finite());
        }
    }
    // Tone meter at the default fallback rate.
    let _ = LoudnessMeter::new(f32::NAN, 0);
}

#[test]
fn seeded_processors_are_deterministic() {
    let fs = 48_000.0f32;
    // Noise & RNG.
    let mut a = Noise::new(99, NoiseColor::Pink);
    let mut b = Noise::new(99, NoiseColor::Pink);
    for _ in 0..1000 {
        assert_eq!(a.sample(), b.sample());
    }
    let mut ra = Rng::new(5);
    let mut rb = Rng::new(5);
    assert_eq!(ra.next_u64(), rb.next_u64());
    // Drum noise seed and white noise source are deterministic across instances.
    let mut d1 = DrumModel::new(fs, DrumKind::Snare);
    let mut d2 = DrumModel::new(fs, DrumKind::Snare);
    d1.trigger(0.7);
    d2.trigger(0.7);
    let mut same = true;
    for _ in 0..1000 {
        if d1.process() != d2.process() {
            same = false;
            break;
        }
    }
    assert!(same, "drum models should be deterministic");
    // Karplus-Strong with same seed/tuning/pick produces identical plucks.
    let mut k1 = KarplusStrong::new(fs);
    let mut k2 = KarplusStrong::new(fs);
    k1.set_frequency(196.0);
    k2.set_frequency(196.0);
    k1.set_seed(42);
    k2.set_seed(42);
    k1.pluck(0.8);
    k2.pluck(0.8);
    for _ in 0..2000 {
        assert_eq!(k1.process(0.0), k2.process(0.0));
    }
    // Formant and modal synths are deterministic.
    let mut m1 = ModalBank::new(fs);
    let mut m2 = ModalBank::new(fs);
    m1.harmonic_modes(330.0, 6, 0.0002, 1.2, 0.7, 0.3);
    m2.harmonic_modes(330.0, 6, 0.0002, 1.2, 0.7, 0.3);
    m1.strike(0.9);
    m2.strike(0.9);
    for _ in 0..1000 {
        assert_eq!(m1.process(), m2.process());
    }
    let mut f1 = FormantBank::new(fs);
    let mut f2 = FormantBank::new(fs);
    f1.morph(aq_dsp::physical::Vowel::A, aq_dsp::physical::Vowel::O, 0.4);
    f2.morph(aq_dsp::physical::Vowel::A, aq_dsp::physical::Vowel::O, 0.4);
    for i in 0..1000 {
        let x = (TAU * 300.0 * i as f32 / fs).sin();
        assert_eq!(f1.process(x), f2.process(x));
    }
}

#[test]
fn loudness_meter_matches_reference_tones_and_resets_cleanly() {
    let fs = 48_000.0f32;
    // EBU Tech 3341 case 1: stereo 1 kHz -23 dBFS -> -23.0 LUFS.
    let frames = sine_stereo(1000.0, lin_from_dbfs(-23.0), fs, 12.0);
    let mut meter = LoudnessMeter::new(fs, 2);
    for f in &frames {
        meter.process_frame(f);
    }
    meter.finish();
    let reading = meter.reading();
    assert!((reading.integrated_lufs + 23.0).abs() < 0.1, "integrated {}", reading.integrated_lufs);
    assert!((reading.short_term_lufs + 23.0).abs() < 0.1);
    assert!((reading.momentary_lufs + 23.0).abs() < 0.1);
    assert!((reading.true_peak_dbtp + 23.0).abs() < 0.2);
    assert!(reading.plr_lu.abs() < 0.25);
    assert!(reading.lra_lu < 0.2);
    // Reset then measure a different level; no history leaks.
    meter.reset();
    let frames = sine_stereo(1000.0, lin_from_dbfs(-36.0), fs, 4.0);
    for f in &frames {
        meter.process_frame(f);
    }
    meter.finish();
    assert!((meter.integrated_lufs() + 36.0).abs() < 0.1, "after reset {}", meter.integrated_lufs());
    // True peak catches an inter-sample peak.
    let mut tp = TruePeakDetector::new();
    for i in 0..4800 {
        tp.process((TAU * (fs * 0.25) * i as f32 / fs + std::f32::consts::FRAC_PI_4).sin());
    }
    tp.finish();
    assert!((tp.peak_db()).abs() < 0.3, "TP {}", tp.peak_db());
    // Sample rate sweep for the K filter.
    for fs in RATES {
        let mut meter = LoudnessMeter::new(fs, 2);
        for f in sine_stereo(997.0, lin_from_dbfs(-20.0), fs, 2.0) {
            meter.process_frame(&f);
        }
        meter.finish();
        let il = meter.integrated_lufs();
        assert!((il + 20.0).abs() < 0.12, "997 Hz stereo -20 dBFS at {fs}: {il}");
        let mut kf = KWeightingFilter::new(fs);
        assert!(kf.process(0.0).is_finite());
    }
}

#[test]
fn physical_models_tune_and_remain_bounded() {
    let fs = 48_000.0f32;
    // Karplus-Strong pitch via autocorrelation-free zero-crossing/dominant frequency.
    for freq in [110.0f32, 220.0, 440.0] {
        let mut ks = KarplusStrong::new(fs);
        ks.set_frequency(freq);
        ks.set_decay(1.5);
        ks.set_brightness(0.9);
        ks.set_body_mix(0.0);
        ks.pluck(0.8);
        let mut buf = Vec::with_capacity(24_000);
        for _ in 0..24_000 {
            buf.push(ks.process(0.0));
        }
        let f = dominant_frequency_in_band(&buf[2400..], fs, freq * 0.8, freq * 1.2);
        assert!((f - freq).abs() / freq < 0.02, "string {freq}: {f}");
    }
    // Modal bank fundamental and decay.
    let mut modal = ModalBank::new(fs);
    modal.harmonic_modes(440.0, 8, 0.0004, 1.0, 0.7, 0.3);
    modal.strike(1.0);
    let mut buf = Vec::with_capacity(48_000);
    for _ in 0..48_000 {
        buf.push(modal.process());
    }
    check_finite("modal", &buf);
    let f = dominant_frequency(&buf[2400..22_000], fs);
    assert!((f - 440.0).abs() < 4.0, "modal {f}");
    assert!(rms(&buf[43_200..]) < rms(&buf[0..4800]) * 0.1);
    // Wind bore.
    let mut bore = WindBore::new(fs);
    bore.set_frequency(220.0);
    bore.set_decay(1.5);
    let mut b = Vec::with_capacity(24_000);
    let exc = white_noise(24_000, 3, 0.5);
    for (i, &x) in exc.iter().enumerate() {
        b.push(bore.process(if i < 30 { x } else { 0.0 }));
    }
    check_finite("bore", &b);
    let f = dominant_frequency(&b[4800..], fs);
    assert!((f - 220.0).abs() < 6.0, "bore {f}");
    // Each drum kind bounded and decays.
    for kind in [DrumKind::Kick, DrumKind::Snare, DrumKind::Tom, DrumKind::HiHat, DrumKind::Clap] {
        let mut d = DrumModel::new(fs, kind);
        d.trigger(1.0);
        let mut buf = Vec::with_capacity(48_000);
        for _ in 0..48_000 {
            buf.push(d.process());
        }
        check_finite(&format!("{kind:?}"), &buf);
        assert!(peak(&buf) > 0.02 && peak(&buf) < 1.3, "{kind:?} peak {}", peak(&buf));
        assert!(rms(&buf[43_200..]) < rms(&buf[0..2400]) * 0.25, "{kind:?} decay");
    }
    // Vowel filter bank stability and selectivity.
    let mut formant = FormantBank::new(fs);
    formant.set_vowel(aq_dsp::physical::Vowel::A);
    formant.snap_to_target();
    let mut a_peak = 0.0f32;
    for i in 0..24_000 {
        let y = formant.process((TAU * 730.0 * i as f32 / fs).sin());
        assert!(y.is_finite());
        if i > 12_000 {
            a_peak = a_peak.max(y.abs());
        }
    }
    assert!(a_peak > 0.2, "formant A F1 peak {a_peak}");
    // Sympathetic bank stability.
    let mut symp = SympatheticBank::new(fs, 220.0, 8);
    for i in 0..4800 {
        assert!(symp.process(if i == 0 { 1.0 } else { 0.0 }).is_finite());
    }
    let _ = HammerExcitation::new(fs);
    let _ = TwoMassMembrane::new(fs, 80.0, 0.3);
}
