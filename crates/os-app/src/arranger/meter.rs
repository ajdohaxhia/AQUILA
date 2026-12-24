// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Bar lines follow Playlist signature markers, including a passage that starts mid-bar.
use super::*;
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub(super) struct Grid(pub Vec<(u32, u32)>);
impl Grid {
    pub fn of(p: &Project) -> Self {
        Self(
            p.marker_bars(p.arrangement().map_or(&[][..], |a| &a.markers))
                .into_iter()
                .map(|(tick, size, _)| (tick, size))
                .collect(),
        )
    }
    fn next(&self, tick: u32, base: u32) -> u32 {
        let i = self.0.partition_point(|&(at, _)| at <= tick);
        let (anchor, bar) = self
            .0
            .get(i.wrapping_sub(1))
            .copied()
            .unwrap_or((0, base.max(1)));
        let line = tick.saturating_add(bar - (tick - anchor) % bar);
        self.0.get(i).map_or(line, |(at, _)| line.min(*at))
    }
    pub fn lines(&self, start: u32, end: u32, base: u32) -> Vec<u32> {
        let mut out = vec![];
        let mut at = start;
        while at < end && out.len() <= 512 {
            out.push(at);
            at = self.next(at, base);
        }
        out
    }
    pub fn advance(&self, start: u32, count: u32, base: u32) -> u32 {
        let mut index = self.0.partition_point(|&(at, _)| at <= start);
        let mut tick = start;
        let mut remaining = count;
        while remaining > 0 {
            let (anchor, size) = self.0.get(index.wrapping_sub(1))
                .copied().unwrap_or((0, base.max(1)));
            let next = tick.saturating_add(size - (tick - anchor) % size);
            let end = next.saturating_add((remaining - 1).saturating_mul(size));
            let Some(&(marker, _)) = self.0.get(index).filter(|&&(at, _)| at < end) else {
                return end;
            };
            remaining -= 1 + marker.saturating_sub(next).div_ceil(size);
            tick = marker;
            index += 1;
        }
        tick
    }
    pub fn floor(&self, tick: u32, base: u32) -> u32 {
        let index = self.0.partition_point(|&(at, _)| at <= tick);
        let (anchor, size) = self.0.get(index.wrapping_sub(1))
            .copied().unwrap_or((0, base.max(1)));
        tick - (tick - anchor) % size
    }
    pub fn number(&self, tick: u32, base: u32) -> u32 {
        let mut n = 1u32;
        let mut at = 0;
        let mut size = base.max(1);
        for &(marker, bar) in self.0.iter().take_while(|(t, _)| *t <= tick) {
            n = n.saturating_add((marker - at).div_ceil(size));
            at = marker;
            size = bar;
        }
        n.saturating_add((tick - at) / size)
    }
}
impl Settings {
    // Keep the saved tick format while moving Arranger-owned chords by section and bar.
    pub fn locate_locked_chords(&self, bar: u32) -> Vec<(usize, usize, String)> {
        let mut located = Vec::new();
        for (section, (start, end)) in self.ranges(bar).into_iter().enumerate() {
            let ticks = self.grid.lines(start, end, bar);
            for (tick, chord) in &self.locked {
                if (start..end).contains(tick) {
                    let index = ticks.partition_point(|t| t <= tick) - 1;
                    located.push((section, index, chord.clone()));
                }
            }
        }
        located
    }

    pub fn restore_locked_chords(
        &mut self,
        located: Vec<(usize, usize, String)>,
        bar: u32,
        edit: Hit,
        section: usize,
    ) {
        let ticks: Vec<_> = self.ranges(bar).into_iter()
            .map(|(start, end)| self.grid.lines(start, end, bar))
            .collect();
        self.locked.clear();
        for (old, index, chord) in located {
            let target = match edit {
                Hit::RemoveSection if old == section => continue,
                Hit::RemoveSection if old > section => old - 1,
                Hit::AddSection | Hit::Duplicate | Hit::PasteSection if old > section => old + 1,
                Hit::MoveTo(to) => section_after_move(old, section, to),
                _ => old,
            };
            if edit == Hit::Duplicate && old == section
                && let Some(&tick) = ticks[target + 1].get(index)
            {
                self.locked.push((tick, chord.clone()));
            }
            if let Some(&tick) = ticks[target].get(index) {
                self.locked.push((tick, chord));
            }
        }
        self.locked.sort_by_key(|(tick, _)| *tick);
    }

    pub fn bar_cursor(&self, section: usize, index: u32, bar: u32) -> u32 {
        let (start, end) = self.ranges(bar)[section];
        let ticks = self.grid.lines(start, end, bar);
        ticks
            .get(index as usize)
            .or(ticks.last())
            .copied()
            .unwrap_or(start)
    }
    pub fn refresh_timebase(&mut self, p: &Project) {
        let to = p.ppq.max(1);
        let from = self.ppq;
        if from != 0 && from != to {
            let scale = |t| os_model::rescale_tick(t, from, to);
            self.start = scale(self.start);
            self.length = scale(self.length);
            for section in &mut self.sections {
                for (a,b) in &mut section.direction.protected { *a=scale(*a);*b=scale(*b); }
                section.repeat_cycle = section.repeat_cycle.map(|n| scale(n).max(1));
                if let Some((gap,length)) = &mut section.playlist_timing {
                    *gap = (*gap as f64 * f64::from(to) / f64::from(from)).round() as i64;
                    *length = scale(*length).max(1);
                }
                if let Some((base,_)) = &mut section.drum_source {
                    for n in &mut base.notes { n.rescale(from,to); }
                    for c in &mut base.controls { c.rescale(from,to); }
                    base.length = base.length.map(|t| scale(t).max(1));
                }
                for edit in &mut section.direction.edits {
                    for n in &mut edit.moved {
                        n.rescale(from, to);
                    }
                }
            }
            for (tick, _) in &mut self.locked {
                *tick = scale(*tick)
            }
            for m in &mut self.markers {
                m.rescale(from, to)
            }
            for c in &mut self.written {
                c.tick = scale(c.tick)
            }
            for l in &mut self.links {
                if let Some(clip)=&mut l.clip {clip.rescale(from,to); }
                for (at, length) in &mut l.placements {
                    *at = scale(*at);
                    *length = scale(*length).max(1);
                }
                if let Some(pat) = p.pattern(l.number) {
                    let mut before = pat.clone();
                    for n in &mut before.notes {
                        n.rescale(to, from)
                    }
                    for pt in &mut before.controls {
                        pt.rescale(to, from)
                    }
                    for m in &mut before.markers {
                        m.rescale(to, from)
                    }
                    before.length = before
                        .length
                        .map(|v| os_model::rescale_tick(v, to, from).max(1));
                    if fingerprint(&before) == l.digest {
                        l.digest = fingerprint(pat)
                    }
                }
            }
        }
        self.grid = Grid::of(p);
        self.ppq = to;
    }
}
