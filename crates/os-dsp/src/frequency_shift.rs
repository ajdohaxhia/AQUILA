// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

// Rust adaptation of Signalsmith Hilbert IIR, Geraint Luff / Signalsmith Audio, 0BSD.

const COEFF: [[f64; 2]; 12] = [
    [-0.000224352093802, 0.00543499018201],
    [0.0107500557815, -0.0173890685681],
    [-0.0456795873917, 0.0229166931429],
    [0.11282500582, 0.00278413661237],
    [-0.208067578452, -0.104628958675],
    [0.28717837501, 0.33619239719],
    [-0.254675294431, -0.683033899655],
    [0.0481081835026, 0.954061589374],
    [0.227861357867, -0.891273574569],
    [-0.365411839137, 0.525088317271],
    [0.280729061131, -0.155131206606],
    [-0.0935061787728, 0.00512245855404],
];
const POLE: [[f64; 2]; 12] = [
    [-0.00495335976478, 0.0092579876872],
    [-0.017859491302, 0.0273493725543],
    [-0.0413714373155, 0.0744756910287],
    [-0.0882148408885, 0.178349677457],
    [-0.17922965812, 0.39601340223],
    [-0.338261800753, 0.829229533354],
    [-0.557688699732, 1.61298538328],
    [-0.735157736148, 2.79987398682],
    [-0.719057381172, 4.16396166128],
    [-0.517871025209, 5.29724826804],
    [-0.280197469471, 5.99598602388],
    [-0.0852751354531, 6.3048492377],
];
#[derive(Default, Clone)]
pub struct Hilbert {
    c: [[f64; 2]; 12],
    p: [[f64; 2]; 12],
    s: [[[f64; 2]; 12]; 2],
    direct: f64,
}
impl Hilbert {
    pub fn reset(&mut self) {
        self.s = [[[0.; 2]; 12]; 2];
    }

    pub fn prepare(&mut self, rate: f64, gain: f64) {
        let f = (20000. / rate).min(0.46);
        self.direct = 0.000262057212648 * 2. * gain * f;
        for i in 0..12 {
            self.c[i] = COEFF[i].map(|x| x * f * gain);
            let mag = (POLE[i][0] * f).exp();
            self.p[i] = [mag * (POLE[i][1] * f).cos(), mag * (POLE[i][1] * f).sin()];
        }
        self.s = [[[0.; 2]; 12]; 2];
    }
    pub fn run(&mut self, ch: usize, x: [f64; 2]) -> [f64; 2] {
        let mut out = x.map(|x| x * self.direct);
        for i in 0..12 {
            let [a, b] = self.s[ch][i];
            let [c, d] = self.p[i];
            let [e, f] = self.c[i];
            let mut next = [
                a * c - b * d + x[0] * e - x[1] * f,
                a * d + b * c + x[0] * f + x[1] * e,
            ];
            for v in &mut next {
                if v.abs() < 1e-25 {
                    *v = 0.;
                }
            }
            self.s[ch][i] = next;
            out[0] += next[0];
            out[1] += next[1];
        }
        out
    }
}
