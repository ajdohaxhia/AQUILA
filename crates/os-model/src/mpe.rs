// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Per-note expression data. Curve records are immutable once attached to a note;
//! editors append a replacement so note copies and undo remain independent.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Config {
    pub enabled: bool,
    pub upper: bool,
    pub members: u8,
    pub bend: u8,
    #[serde(default = "default_wheel_bend")]
    pub wheel_bend: u8,
    pub sensitivity: f32,
    pub pressure: f32,
    pub slide: f32,
}
fn default_wheel_bend() -> u8 { 2 }

impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: false,
            upper: false,
            members: 15,
            bend: 48,
            wheel_bend: default_wheel_bend(),
            sensitivity: 1.,
            pressure: 1.,
            slide: 1.,
        }
    }
}
impl Config {
    pub fn valid(self) -> Self {
        Self {
            members: self.members.clamp(1, 15),
            bend: self.bend.clamp(1, 96),
            wheel_bend: self.wheel_bend.clamp(1, 96),
            sensitivity: finite(self.sensitivity, 1.).clamp(0.25, 2.),
            pressure: finite(self.pressure, 1.).clamp(0.25, 4.),
            slide: finite(self.slide, 1.).clamp(0.25, 4.),
            ..self
        }
    }
    pub fn manager(self) -> u8 {
        if self.upper { 15 } else { 0 }
    }
    pub fn member(self, ch: u8) -> bool {
        if self.upper {
            ch < 15 && ch >= 15 - self.members.clamp(1, 15)
        } else {
            ch > 0 && ch <= self.members.clamp(1, 15)
        }
    }
    pub fn channels(self) -> Vec<u8> {
        (0..16).filter(|&c| self.member(c)).collect()
    }
    pub fn setup(self) -> Vec<[u8; 3]> {
        let c = self.valid();
        let mut out = vec![];
        let mut rpn = |ch, n, v| {
            out.extend([
                [0xb0 | ch, 101, 0],
                [0xb0 | ch, 100, n],
                [0xb0 | ch, 6, v],
                [0xb0 | ch, 101, 127],
                [0xb0 | ch, 100, 127],
            ]);
        };
        rpn(c.manager(), 6, c.members);
        rpn(c.manager(), 0, 2);
        for ch in c.channels() {
            rpn(ch, 0, c.bend);
        }
        out
    }
}
fn finite(v: f32, f: f32) -> f32 {
    if v.is_finite() { v } else { f }
}
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Point {
    pub at: f32,
    pub value: f32,
    pub smooth: bool,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Curve {
    #[default]
    Linear,
    EaseIn,
    EaseOut,
    Smooth,
    Stepped,
}
impl Curve {
    pub fn is_linear(&self) -> bool {
        *self == Self::Linear
    }
    pub fn progress(self, t: f32) -> f32 {
        match self {
            Self::Linear => t,
            Self::EaseIn => t * t,
            Self::EaseOut => t * (2. - t),
            Self::Smooth => t * t * (3. - 2. * t),
            Self::Stepped => if t >= 1. { 1. } else { 0. },
        }
    }

    /// The multiplier for one tick of an existing linear glide increment.
    pub fn tick_weight(self, length: u32, left: u32) -> f32 {
        if self.is_linear() { return 1.; }
        let length = length.max(1) as f32;
        let t = 1. - (left - 1) as f32 / length;
        let previous = 1. - left as f32 / length;
        (self.progress(t) - self.progress(previous)) * length
    }
}

#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Expression {
    pub lanes: [Vec<Point>; 3],
    #[serde(default, skip_serializing_if = "Curve::is_linear")]
    pub pitch_curve: Curve,
}
impl Expression {
    pub fn value(&self, lane: usize, at: f32) -> f32 {
        let Some(p) = self.lanes.get(lane) else {
            return 0.;
        };
        let default = if lane == 2 { 0.5 } else { 0. };
        let Some(first) = p.first() else {
            return default;
        };
        let i = p.partition_point(|p| p.at <= at);
        if i == 0 {
            return first.value;
        }
        let a = p[i - 1];
        let Some(b) = p.get(i) else {
            return a.value;
        };
        if !a.smooth || b.at <= a.at {
            return a.value;
        }
        let t = ((at - a.at) / (b.at - a.at)).clamp(0., 1.);
        let t = if lane == 0 { self.pitch_curve.progress(t) } else { t };
        a.value + (b.value - a.value) * t
    }
    pub fn set(&mut self, lane: usize, at: f32, value: f32, smooth: bool) {
        if lane >= 3 || !at.is_finite() || !value.is_finite() {
            return;
        }
        let p = &mut self.lanes[lane];
        let at = at.clamp(0., 1.);
        let value = if lane == 0 {
            value.clamp(-96., 96.)
        } else {
            value.clamp(0., 1.)
        };
        p.retain(|p| (p.at - at).abs() > 0.0001);
        p.push(Point { at, value, smooth });
        p.sort_by(|a, b| a.at.total_cmp(&b.at));
    }
    pub fn remove(&mut self, lane: usize, at: f32) {
        if let Some(p) = self.lanes.get_mut(lane) {
            if let Some((i, _)) = p
                .iter()
                .enumerate()
                .min_by(|(_, a), (_, b)| (a.at - at).abs().total_cmp(&(b.at - at).abs()))
            {
                p.remove(i);
            }
        }
    }
}
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Data {
    pub channels: Vec<(u16, Config)>,
    pub expressions: Vec<Expression>,
}
impl Data {
    pub fn config(&self, id: u16) -> Config {
        self.channels
            .iter()
            .find(|c| c.0 == id)
            .map_or(Config::default(), |c| c.1.valid())
    }
    pub fn set_config(&mut self, id: u16, c: Config) {
        self.channels.retain(|x| x.0 != id);
        self.channels.push((id, c.valid()));
    }
    pub fn get(&self, id: u32) -> Option<&Expression> {
        id.checked_sub(1)
            .and_then(|i| self.expressions.get(i as usize))
    }
    pub fn add(&mut self, e: Expression) -> u32 {
        self.expressions.push(e);
        self.expressions.len() as u32
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mpe_curves_and_zones() {
        let c = Config::default();
        assert!(c.member(1) && c.member(15) && !c.member(0));
        let upper = Config {
            upper: true,
            members: 7,
            ..c
        };
        assert!(upper.member(8) && upper.member(14) && !upper.member(7) && !upper.member(15));
        assert_eq!(c.setup()[2], [0xb0, 6, 15]);
        let mut e = Expression::default();
        e.set(0, 0., -12., true);
        e.set(0, 1., 12., false);
        assert_eq!(e.value(0, 0.5), 0.);
        e.lanes[0][0].smooth = false;
        assert_eq!(e.value(0, 0.5), -12.);
        let mut data = Data::default();
        let a = data.add(e.clone());
        e.set(0, 0., 0., false);
        data.add(e);
        assert_eq!(data.get(a).unwrap().value(0, 0.), -12.);
    }
}

impl Expression {
    pub fn window(&self, from: f32, to: f32) -> Self {
        let from = from.clamp(0., 1.);
        let to = to.clamp(from, 1.);
        let span = (to - from).max(f32::EPSILON);
        if from == 0. && to == 1. { return self.clone(); }
        let mut e = Self::default();
        for lane in 0..3 {
            if self.lanes[lane].is_empty() {
                continue;
            }
            let smooth = self.lanes[lane]
                .iter()
                .rev()
                .find(|p| p.at <= from)
                .is_some_and(|p| p.smooth);
            let stepped = lane == 0 && self.pitch_curve == Curve::Stepped;
            let easing = lane == 0 && !stepped && !self.pitch_curve.is_linear();
            let insert = |points: &mut Vec<Point>, at: f32, value: f32, smooth: bool| {
                points.push(Point { at: ((at - from) / span).clamp(0., 1.), value, smooth });
            };
            let points = &mut e.lanes[lane];
            insert(points, from, self.value(lane, from), smooth && !stepped);
            let mut start = from;
            let mut previous_smooth = smooth;
            for (end, end_smooth) in self.lanes[lane].iter().filter(|p| p.at > from && p.at < to)
                .map(|p| (p.at, p.smooth)).chain(std::iter::once((to, false)))
            {
                if easing && previous_smooth {
                    for i in 1..16 {
                        let at = start + (end - start) * i as f32 / 16.;
                        insert(points, at, self.value(lane, at), true);
                    }
                }
                insert(points, end, self.value(lane, end), end_smooth && !stepped);
                start = end;
                previous_smooth = end_smooth;
            }
            if let Some(last) = points.last_mut() { last.at = 1.; }
        }
        e
    }
}
