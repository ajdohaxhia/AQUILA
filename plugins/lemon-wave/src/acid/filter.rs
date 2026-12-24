// Copyright (C) 2009 Robin Schmidt
// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: MIT
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

// Adapted from the TB_303 branch of Open303's rosic_TeeBeeFilter, by Robin Schmidt,
// with the diode-ladder work credited there to mystran and kunn.
// https://github.com/maddanio/open303/blob/master/Source/DSPCode/rosic_TeeBeeFilter.h
//
// Copyright (c) 2009 Robin Schmidt (www.rs-met.com)
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
// THE SOFTWARE.

#[derive(Default)]
pub(super) struct Ladder {
    poles: [f32; 4],
    feedback_dc: f32,
    coefficient: f32,
    feedback: f32,
    gain: f32,
}

impl Ladder {
    pub(super) fn configure(&mut self, cutoff: f32, resonance: f32, oversampled_rate: f32) {
        let f =
            (cutoff / oversampled_rate).clamp(0.000_08, 0.115) * std::f32::consts::FRAC_1_SQRT_2;
        self.coefficient =
            (0.000_455_223_46 + 6.192_219 * f) / (1.0 + 12.358_354 * f + 4.415_634_6 * f * f);
        let feedback_scale =
            (((((f + 7198.6997) * f - 5837.7917) * f - 476.47308) * f + 614.95611) * f + 213.87126)
                * f
                + 16.998792;
        let shaped_resonance = (1.0 - (-3.0 * resonance).exp()) / (1.0 - (-3.0_f32).exp());
        self.feedback = feedback_scale * shaped_resonance;
        self.gain =
            (1.0 + (feedback_scale / 17.0 - 1.0) * shaped_resonance) * (1.0 + shaped_resonance);
    }

    pub(super) fn sample(&mut self, input: f32, dc_alpha: f32) -> f32 {
        let [a, b, c, d] = &mut self.poles;
        let saturated = d.clamp(-std::f32::consts::SQRT_2, std::f32::consts::SQRT_2);
        let feedback = self.feedback * (saturated - saturated.powi(3) / 6.0);
        self.feedback_dc += dc_alpha * (feedback - self.feedback_dc);
        let driven = input - (feedback - self.feedback_dc);
        *a += 2.0 * self.coefficient * (driven - *a + *b);
        *b += self.coefficient * (*a - 2.0 * *b + *c);
        *c += self.coefficient * (*b - 2.0 * *c + *d);
        *d += self.coefficient * (*c - 2.0 * *d);
        2.0 * self.gain * *d
    }
}
