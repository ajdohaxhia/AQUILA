// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Piano roll state and note editing (view geometry, selection, undo).
// spec: ui/piano-roll.md §3, §5, §7a, §7b, §8, §9; flp/events/patterns.md (note records, control points)

use os_model::{ControlPoint, Note, Pattern};
use os_ui::Rect;

use crate::app::State;
use crate::views::piano::ROW;
pub use crate::views::piano::TOP_KEY;

/// Piano-roll tools (§9), with their shortcut letters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tool {
    #[default]
    Draw,
    Paint,
    Delete,
    Mute,
    Slice,
    Select,
    Stretch,
    Zoom,
    Playback,
}

impl Tool {
    /// The tools in the title bar's order.
    pub const ALL: [Tool; 8] = [Tool::Draw, Tool::Paint, Tool::Delete, Tool::Mute, Tool::Slice, Tool::Select, Tool::Zoom, Tool::Playback];

    pub fn from_letter(c: &str) -> Option<Tool> {
        Some(match c.to_ascii_lowercase().as_str() {
            "p" => Tool::Draw,
            "b" => Tool::Paint,
            "d" => Tool::Delete,
            "t" => Tool::Mute,
            "c" => Tool::Slice,
            "e" => Tool::Select,
            "z" => Tool::Zoom,
            "y" => Tool::Playback,
            _ => return None,
        })
    }

    /// Tool letters with the Logic Pro keyboard profile: C, P, B and T belong to Cycle, Piano Roll, Browser and the
    /// Tool menu, so Draw, Paint, Slice and Mute move to A, F, V and M there. The FL Studio profile and Console keep
    /// `from_letter` (P, B, C, T).
    pub fn from_letter_for(c: &str, logic_keys: bool) -> Option<Tool> {
        if !logic_keys { return Self::from_letter(c); }
        Some(match c.to_ascii_lowercase().as_str() {
            "a" => Tool::Draw,
            "f" => Tool::Paint,
            "d" => Tool::Delete,
            "m" => Tool::Mute,
            "v" => Tool::Slice,
            "e" => Tool::Select,
            "z" => Tool::Zoom,
            "y" => Tool::Playback,
            _ => return None,
        })
    }

    /// Tools whose left-drag on a selected note moves the whole selection (§9).
    pub fn moves_groups(self) -> bool {
        matches!(self, Tool::Draw | Tool::Paint | Tool::Select)
    }
}

/// What a tool drag draws over the grid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Overlay {
    /// Select tool: marquee (grid pixels).
    Marquee(Rect),
    /// Zoom tool: the box to zoom to.
    ZoomBox(Rect),
    /// Slice tool: the cut time (ticks).
    Slice(u32),
    /// Playback tool: the scrub line (ticks).
    Scrub(f32),
}

#[derive(Debug, Clone)]
pub struct ClipSession {
    pub arrangement:usize,
    pub parts:Vec<(usize,os_model::Clip)>,
    pub active:usize,
}
impl ClipSession {
    pub fn clip(&self,s:&State,index:usize)->Option<os_model::Clip> {
        if self.arrangement!=s.project.arrangement_index(){return None;}
        let (i,old)=self.parts.get(index)?;
        crate::playlist::clips(s).get(*i).cloned().filter(|c|c.track==old.track && c.position==old.position && c.source==old.source)
    }
}
pub fn active_clip(s:&State)->Option<os_model::Clip>{
    let session=s.piano.clip_session.as_ref()?;
    session.clip(s,session.active).filter(|c|c.source==os_model::ClipSource::Pattern(s.pattern))
}

#[derive(Debug, Clone)]
pub struct PianoState {
    pub harmony: crate::harmony::Harmony,
    pub(crate) typed_chords: Option<crate::harmony::typed::Entry>,
    /// Time scroll in ticks (left edge of the grid).
    pub scroll_x: f32,
    /// Key scroll in pixels from the top of the highest key's row.
    pub scroll_y: f32,
    /// Horizontal zoom (§3: 96 px per beat in the default floating window).
    pub px_per_beat: f32,
    /// The horizontal scroll bar's length in ticks, held while an end of its thumb is dragged (spec:
    /// ui/scroll-bars.md §4): its usual length follows the view, which would move the end away from the mouse.
    pub bar_span: Option<f32>,
    /// Length of the last note added, moved or resized; 0 = not yet (§8: first note is PPQ/2).
    pub last_len: u32,
    /// The last note clicked or edited in the event panel: new notes take its controls (velocity, pan, release, cutoff,
    /// resonance, fine pitch, repeat, colour), as FL does; `None` = the defaults.
    pub last_controls: Option<Note>,
    pub draw_slide:bool,
    pub draw_porta:bool,
    pub properties_click:Option<(u16,usize,Note,std::time::Instant,(f32,f32))>,
    /// The project changed since the playing engine last got it (notes, steps, mixer, channel
    /// settings, tempo); `App::tick` sends it to the transport.
    pub dirty: bool,
    pub edit_length:Option<(u16,u32)>,
    /// Key held with the mouse (keyboard press or a dragged note), lit on the keyboard (§4).
    pub held: Option<i32>,
    /// Keys held on the typing keyboard as (channel index, key), lit too (ui/typing-keyboard.md).
    pub typed: Vec<(u16, i32)>,
    pub tool: Tool,
    /// Stretch selected note timing at note ends while retaining the drawing tool.
    pub stretch: bool,
    pub midi_warp: bool,
    pub(crate) warp_preview: Option<(u16, crate::piano_warp::Shape)>,
    /// Event panel target.
    pub lane: Lane,
    pinned_cc: Vec<Lane>,
    active_event_lane: Option<Lane>,
    /// Cents at the middle of the channel pitch lane's window (its scroll position, §7b).
    pub pitch_center: i32,
    pub overlay: Option<Overlay>,
    /// Ctrl+C copies (positions as copied).
    pub clipboard: Vec<Note>,
    /// Channel event-panel focus; note-grid clicks restore note shortcuts.
    pub event_focus: bool,
    pub event_clipboard: Vec<ControlPoint>,
    pub event_clipboard_notes: Vec<Note>,
    pub event_clipboard_range: Option<(u32, u32)>,
    /// Zoom tool: the view before "zoom out" (px per beat, scroll x, scroll y), for right-click.
    pub zoom_back: Option<(f32, f32, f32)>,
    /// Play-start marker in the ruler (ticks; pattern playback starts here, §10).
    pub marker: u32,
    /// The user put the play-start marker somewhere (a click or drag in the ruler, the song position slider in pattern
    /// mode) since the project opened: Ctrl+V pastes there (spec: ui/piano-keys.md §4 rule 7).
    pub marker_placed: bool,
    /// Last plain press on this editor's ruler, for double-click selection.
    pub last_ruler: Option<crate::timeline_range::RulerClick>,
    /// Time selection made by dragging the ruler (ticks, start..end); the only selection
    /// that shades the grid (§10).
    pub range: Option<(u32, u32)>,
    /// Key row pitch in pixels (vertical zoom, §3a; the measured default is [`ROW`]).
    pub row_h: f32,
    /// Ghost channels: other channels' notes of the pattern drawn dimmed (§5, Alt+V).
    pub clip_session:Option<ClipSession>,
    pub layers:std::collections::BTreeSet<(u16,u16)>,
    pub ghosts: bool,
    /// Note grid highlights (Alt+B, spec: ui/piano-scale-highlighting.md §1): off, every row is drawn light.
    pub highlights: bool,
    /// The root note Scale highlighting ▸ gives the next scale picked (§1), while no scale is chosen.
    pub scale_root: u8,
    pub(crate) ghost_press: Option<GhostPress>,
    /// Random state of the Randomize and humanize tools (§11).
    pub rng: u64,
    /// The grid / event panel split (a program setting, spec: ui/event-panel-splitter.md).
    pub split: crate::piano_split::Split,
    /// Last press on the splitter, for its double click.
    pub split_click: Option<std::time::Instant>,
    /// Whether the window was shown at the last tick (`None` = not yet seen), to notice it opening ([`open_tick`]).
    pub was_shown: Option<bool>,
    /// The magnet button's setting (spec: ui/piano-snap.md): a program setting, kept in the user folder (crate::snap).
    pub snap: crate::snap::EditorSnap,
    /// Snap to scale (spec: ui/piano-scale-snap.md §1).
    pub scale_snap: crate::scale_snap::Settings,
    /// The title's channel menu > Auto locate (spec: ui/piano-target-channel.md §2): a pattern change shows the first
    /// channel with notes in the new pattern.
    pub auto_locate: bool,
    /// The pattern Auto locate last saw (`piano_tools::locate_tick`).
    pub locate_seen: Option<u16>,
    /// The Stamp picked in the toolbar's stamp menu, if any (spec: ui/piano-chord-stamp.md §1).
    pub stamp: Option<crate::chord_stamp::Stamp>,
    /// ▸ View > Show chord name for selection (spec: ui/piano-chord-stamp.md §4).
    pub chord_name: bool,
    /// The group a click on a grouped note highlights (spec: ui/piano-note-groups.md §3).
    pub group_hl: Option<crate::note_groups::Highlight>,
    sel: Vec<usize>,
    sel_key: (u16, u16),
}

impl Default for PianoState {
    fn default() -> Self {
        PianoState {
            harmony: crate::harmony::Harmony::default(),
            typed_chords: None,
            scroll_x: 0.0,
            scroll_y: ((TOP_KEY - 72) as f32) * ROW,
            px_per_beat: 96.0,
            bar_span: None,
            last_len: 0,
            last_controls: None,
            draw_slide:false,
            draw_porta:false,properties_click:None,
            dirty: false,
            edit_length:None,
            held: None,
            typed: Vec::new(),
            tool: Tool::Draw,
            stretch: false,
            midi_warp: false,
            warp_preview: None,
            lane: Lane::Velocity,
            pinned_cc: crate::settings_file::get(CC_PINS).unwrap_or_default()
                .split(',').filter_map(|s| s.parse::<u8>().ok()).filter(|&n| n <= 127)
                .take(MAX_CC_PINS).map(crate::midi_out_instrument::controller_lane).collect(),
            active_event_lane: None,
            pitch_center: 0,
            overlay: None,
            clipboard: Vec::new(),
            event_focus: false,
            event_clipboard: Vec::new(),
            event_clipboard_notes: Vec::new(),
            event_clipboard_range: None,
            zoom_back: None,
            marker: 0,
            marker_placed: false,
            last_ruler: None,
            range: None,
            row_h: ROW,
            clip_session:None,
            layers:Default::default(),
            ghosts: true,
            highlights: true,
            chord_name: true,
            scale_root: 0,
            ghost_press: None,
            rng: crate::clip_colors::clock() | 1,
            split: crate::piano_split::load(),
            split_click: None,
            was_shown: None,
            snap: crate::snap::EditorSnap::default(),
            scale_snap: Default::default(),
            auto_locate: false,
            locate_seen: None,
            stamp: None,
            group_hl: None,
            sel: Vec::new(),
            sel_key: (0, 0),
        }
    }
}

impl PianoState {
    pub fn choose_tool(&mut self, tool: Tool) {
        if tool == Tool::Stretch {
            self.stretch = !self.stretch;
            if !matches!(self.tool, Tool::Draw | Tool::Paint) { self.tool = Tool::Draw; }
        } else {
            self.tool = tool;
        }
        self.overlay = None;
    }

    /// Use the picked note's type for subsequent placements.
    pub fn use_note_type(&mut self, note: &Note) {
        self.draw_slide = note.slide();
        self.draw_porta = note.porta();
    }

    /// Selected note indices (into the pattern's notes) for this pattern and channel.
    pub fn selection(&self, pattern: u16, channel: Option<u16>) -> Vec<usize> {
        self.selection_ref(pattern, channel).to_vec()
    }

    pub(crate) fn selection_ref(&self, pattern: u16, channel: Option<u16>) -> &[usize] {
        match channel {
            Some(c) if self.sel_key == (pattern, c) => &self.sel,
            _ => &[],
        }
    }

    pub fn select(&mut self, pattern: u16, channel: u16, sel: Vec<usize>) {
        self.select_notes(pattern, channel, sel);
        self.range = None;
    }

    /// Editing notes changes their selection independently of the ruler's playback range.
    pub fn select_notes(&mut self, pattern: u16, channel: u16, sel: Vec<usize>) {
        self.sel_key = (pattern, channel);
        self.sel = sel;
    }

    pub fn clear_notes_selection(&mut self) {
        self.sel.clear();
    }

    pub fn clear_selection(&mut self) {
        self.clear_notes_selection();
        self.range = None;
    }

    /// Forget everything tied to the previous project.
    pub fn reset(&mut self) {
        *self = PianoState {
            px_per_beat: self.px_per_beat,
            row_h: self.row_h,
            ghosts: self.ghosts,
            highlights: self.highlights,
            chord_name: self.chord_name,
            scale_snap: self.scale_snap,
            auto_locate: self.auto_locate,
            tool: self.tool,
            rng: self.rng,
            split: self.split,
            snap: self.snap,
            ..PianoState::default()
        };
    }
}

/// Mapping between grid pixels and ticks / keys for one frame.
pub struct Geom {
    pub grid: Rect,
    pub source_window:Option<(f32,f32)>,
    pub keys: Vec<i32>,
    pub ppt: f32,
    pub scroll_x: f32,
    pub scroll_y: f32,
    /// Key row pitch in pixels (§3a).
    pub row: f32,
    pub step: u32,
    /// Beat and bar of the pattern's grid at its start.
    pub beat: u32,
    pub bar: u32,
    /// The pattern's own bar grid, `(start, bar, beat)` per time-signature region (`Project::pattern_bars`): its
    /// time-signature markers set its bars and beats (3/8: a bar every 6 steps, spec: ui/pattern-time-signature.md §2).
    pub bars: Vec<(u32, u32, u32)>,
}

impl Geom {
    pub fn new(s: &State, grid: Rect) -> Geom {
        let mut geom=Self::timeline(s,grid);
        if let Some(c)=active_clip(s){geom.for_clip(s,&c);}
        geom
    }

    pub fn for_clip(&mut self,s:&State,c:&os_model::Clip){
        self.scroll_x=((f64::from(s.piano.scroll_x)-f64::from(c.position))*c.pattern_rate()+crate::playlist::window(s,c).0) as f32;
        self.ppt/=c.pattern_rate() as f32;
        let start=crate::playlist::window(s,c).0 as f32;
        self.source_window=Some((start,start+c.length as f32*c.pattern_rate() as f32));
    }

    pub fn timeline(s:&State,grid:Rect)->Geom{
        let ppq = u32::from(s.project.ppq.max(4));
        // A beat is the signature's note value: a quarter in 4/4, an eighth in 3/8.
        let bars: Vec<(u32, u32, u32)> =
            s.project.pattern_bars(s.pattern).into_iter().map(|(start, bar, (num, _))| (start, bar, (bar / u32::from(num.max(1))).max(1))).collect();
        Geom {
            grid,
            source_window:None,
            keys: visible_key_list(s),
            ppt: s.piano.px_per_beat / ppq as f32,
            scroll_x: s.piano.scroll_x,
            scroll_y: s.piano.scroll_y,
            row: s.piano.row_h,
            step: ppq / 4,
            beat: bars[0].2,
            bar: bars[0].1,
            bars,
        }
    }

    /// Whether `tick` is on a bar line and on a beat line of the pattern's grid.
    pub fn line_at(&self, tick: u32) -> (bool, bool) {
        let &(start, bar, beat) = self.bars.iter().rev().find(|r| r.0 <= tick).unwrap_or(&self.bars[0]);
        let d = tick.saturating_sub(start);
        (d % bar == 0, d % beat == 0)
    }

    /// The bar lines before `end` ticks, with their bar numbers from 1.
    pub fn bar_lines(&self, end: f32) -> Vec<(u32, u32)> {
        let mut out = Vec::new();
        for (i, &(start, bar, _)) in self.bars.iter().enumerate() {
            let next = self.bars.get(i + 1).map_or(u32::MAX, |r| r.0);
            let mut t = start;
            while t < next && (t as f32) < end {
                out.push((t, out.len() as u32 + 1));
                t = t.saturating_add(bar);
            }
        }
        out
    }

    pub fn x_of(&self, tick: f32) -> f32 {
        self.grid.x + (tick - self.scroll_x) * self.ppt
    }

    pub fn tick_at(&self, x: f32) -> f32 {
        self.scroll_x + (x - self.grid.x) / self.ppt
    }

    fn key_index(&self, key: i32) -> Option<usize> {
        if self.keys.len() == (TOP_KEY + 1) as usize {
            (0..=TOP_KEY).contains(&key).then(|| (TOP_KEY - key) as usize)
        } else {
            self.keys.binary_search_by(|probe| key.cmp(probe)).ok()
        }
    }

    /// Top of `key`'s row (`row - 1` px of fill, then the separator).
    pub fn y_of(&self, key: i32) -> f32 {
        self.grid.y + self.key_index(key).map_or(-10000.0, |i| i as f32) * self.row - self.scroll_y
    }

    pub fn key_at(&self, y: f32) -> i32 {
        { let i = ((y - self.grid.y + self.scroll_y) / self.row).floor() as i32; self.keys[i.clamp(0, self.keys.len() as i32 - 1) as usize] }
    }

    /// Where `y` is in its key row: 0 at the bottom edge, 1 at the top (Snap to scale, spec: ui/piano-scale-snap.md §2).
    pub fn key_frac(&self, y: f32) -> f32 {
        let r = (y - self.grid.y + self.scroll_y) / self.row;
        1.0 - (r - r.floor())
    }

    /// Keys with at least one visible pixel, lowest first.
    pub fn visible_keys(&self) -> (i32, i32) {
        let hi = self.key_at(self.grid.y).min(TOP_KEY);
        let lo = self.key_at(self.grid.bottom() - 0.01).max(0);
        (lo, hi)
    }

    /// A note covers its row plus the separators above and below (§5).
    pub fn note_rect(&self, n: &Note) -> Option<Rect> {
        let key = i32::from(n.key);
        let row = self.key_index(key)?;
        let len = if n.length == 0 { self.step } else { n.length };
        let (mut start,mut end)=(n.position as f32,n.position as f32+len as f32);
        if let Some((a,b))=self.source_window{start=start.max(a);end=end.min(b);if end<=start{return None;}}
        let x=self.x_of(start);
        let w=((end-start)*self.ppt).max(3.0);
        Some(Rect::new(x, self.grid.y + row as f32 * self.row - self.scroll_y - 1.0, w, self.row + 1.0))
    }
}

/// Where the current pattern plays in the song: each clip of it that sounds (not muted, on a track that is on), as
/// (song tick of the clip's start, pattern tick there, length), in song order. A clip that plays its whole pattern
/// (no window) lasts the pattern's length.
pub fn song_spans(s: &State) -> Vec<(u32, u32, u32)> {
    let whole = pattern_length(s, s.pattern);
    let track_on = |t: u16| s.project.arrangement().and_then(|a| a.tracks.get(usize::from(t))).is_none_or(|t| t.enabled);
    let mut v: Vec<(u32, u32, u32)> = crate::playlist::clips(s)
        .iter()
        .filter(|c| c.source == os_model::ClipSource::Pattern(s.pattern) && !c.muted && track_on(c.track))
        .map(|c| match c.window {
            Some(w) => (c.position, w.0.max(0.0).round() as u32, c.length),
            None => (c.position, 0, whole),
        })
        .collect();
    v.sort_unstable();
    v
}

/// A display clock that follows transport without drawing the audio callback's small timing steps.
#[derive(Default)]
pub(crate) struct PlayheadClock {
    last: Option<(std::time::Instant, u64, f64, f64)>,
}

impl PlayheadClock {
    pub(crate) fn sample(&mut self, at: std::time::Instant, generation: u64, tick: f64, rate: f64) -> f64 {
        let shown = self.last.map_or(tick, |(before, session, raw, drawn)| {
            let elapsed = at.saturating_duration_since(before).as_secs_f64();
            let step = elapsed * rate;
            let predicted = drawn + step;
            let error = tick - predicted;
            if generation != session || elapsed > 0.150 || raw - tick > rate * 0.015 || error > rate * 0.120 {
                return tick;
            }
            // Follow the musical rate, correcting modest clock error gradually. If audio stalls, hold
            // within 45 ms of it until it catches up instead of snapping the line backward.
            let adjustment = (error * 0.22).clamp(-step * 0.18, step * 0.18);
            (predicted + adjustment).min(tick + rate * 0.045).max(drawn)
        });
        self.last = Some((at, generation, tick, shown));
        shown
    }
}

pub(crate) fn playhead_x(s: &State, g: &Geom, tick: f64, song: bool) -> Option<f32> {
    if song && s.song_mode && g.source_window.is_some() {
        let ppt = f64::from(s.piano.px_per_beat) / f64::from(s.project.ppq.max(4));
        return Some(g.grid.x + ((tick - f64::from(s.piano.scroll_x)) * ppt) as f32);
    }
    let tick = if song && crate::synthwave::active(s) {
        playing_pattern_clips(s, tick).max_by_key(|(c, _, _)| c.position)?.1
    } else if song { pattern_tick_in_song(s, tick)? } else { tick };
    Some(g.grid.x + ((tick - f64::from(g.scroll_x)) * f64::from(g.ppt)) as f32)
}

/// Audible instances of the edited pattern, their source playheads and trim starts.
pub(crate) fn playing_pattern_clips(s: &State, tick: f64) -> impl Iterator<Item=(&os_model::Clip, f64, f64)> {
    crate::playlist::clips(s).iter().filter(move |c| {
        !c.muted && c.source == os_model::ClipSource::Pattern(s.pattern)
            && tick >= f64::from(c.position) && tick < f64::from(c.end())
            && crate::playlist::track_on(s,c.track)
    }).map(move |c| {
        let start = crate::playlist::window(s,c).0;
        (c, start + (tick-f64::from(c.position))*c.pattern_rate(), start)
    })
}

/// The pattern tick at song tick `t`, when a clip of the current pattern plays there (the latest-starting one).
pub fn pattern_tick_in_song(s: &State, t: f64) -> Option<f64> {
    song_spans(s)
        .into_iter()
        .rev()
        .find(|&(at, _, len)| t >= f64::from(at) && t < f64::from(at) + f64::from(len))
        .map(|(at, from, _)| f64::from(from) + (t - f64::from(at)))
}

/// The song tick where pattern tick `t` plays: in the clip that plays at song tick `near` if it shows `t`, else in the
/// first clip after `near` that does, else in the first one. None when no clip of the pattern shows `t`.
pub fn song_tick_of(s: &State, t: u32, near: u32) -> Option<u32> {
    let shows: Vec<(u32, u32, u32)> = song_spans(s).into_iter().filter(|&(_, from, len)| t >= from && t < from + len).collect();
    let place = |&(at, from, _): &(u32, u32, u32)| at + (t - from);
    shows
        .iter()
        .find(|&&(at, _, len)| near >= at && near < at + len)
        .or_else(|| shows.iter().find(|&&(at, _, _)| at >= near))
        .or_else(|| shows.first())
        .map(place)
}

/// What the Playback tool's line sounds moving from tick `from` to `to` (the same tick for a press): the notes it is on
/// now and those whose start it just passed, as (channel, key, velocity), a key once per channel at its loudest note's
/// velocity. Channel `ch`'s notes, and with the ghost notes shown the other channels' notes of the pattern too (spec:
/// ui/piano-roll.md §9).
pub fn scrub_keys(s: &State, ch: u16, from: f32, to: f32) -> Vec<(u16, u16, u8)> {
    let (a, b) = (from.min(to), from.max(to));
    let mut keys: Vec<(u16, u16, u8)> = notes(s)
        .iter()
        .filter(|n| (n.channel == ch || s.piano.ghosts) && !n.muted())
        .filter(|n| {
            let p = n.position as f32;
            let on = p <= to && to < p + shown_len(s, n) as f32;
            on || (p > a && p <= b)
        })
        .map(|n| (n.channel, n.key, n.velocity))
        .collect();
    keys.sort_unstable_by_key(|&(c, k, v)| (c, k, std::cmp::Reverse(v)));
    keys.dedup_by_key(|n| (n.0, n.1));
    keys
}

/// Length used for drawing: a plain step (length 0) is shown one step long (Lemon Studio choice).
pub fn shown_len(s: &State, n: &Note) -> u32 {
    if n.length == 0 { u32::from(s.project.ppq.max(4)) / 4 } else { n.length }
}

/// Pattern `n`'s length in ticks as the engine loops it: the rack's explicit length, else its last note's end rounded
/// up to a bar line of its own time signature (`Project::pattern_length`, spec: audio/song-structure.md).
pub fn pattern_length(s: &State, n: u16) -> u32 {
    s.project.pattern_length(n)
}

/// What the event panel edits (spec: ui/piano-roll.md §7a, §7b). The first seven are note properties, the
/// last three edit the pattern's channel control points.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lane {
    Drive,
    Velocity,
    Pan,
    Release,
    Cutoff,
    Resonance,
    FinePitch,
    Repeat,
    ChanPan,
    ChanVolume,
    ChanPitch,
    Modulation,
    Breath,
    Expression,
    Sustain,
    PitchBend,
    MidiCc(u8),
}

pub(crate) const STACKED_CC_VISIBILITY: &str = "visible_piano-stacked-cc-lanes";
const CC_PINS: &str = "piano_pinned_cc";
const MAX_CC_PINS: usize = 2;

impl PianoState {
    pub(crate) fn select_lane(&mut self, lane: Lane) {
        self.lane = lane;
        self.active_event_lane = None;
    }

    pub(crate) fn focus_lane(&mut self, lane: Lane) {
        self.active_event_lane = (lane != self.lane.visible()).then_some(lane);
        self.event_focus = true;
    }

    pub(crate) fn event_lane(&self) -> Lane {
        self.active_event_lane.filter(|lane| {
            stacked_cc_visible() && self.pinned_cc.contains(lane)
        }).unwrap_or_else(|| self.lane.visible())
    }

    pub(crate) fn cc_pinned(&self, lane: Lane) -> bool {
        self.pinned_cc.contains(&lane)
    }

    pub(crate) fn toggle_cc_pin(&mut self, lane: Lane) {
        if !stacked_cc_visible() || !lane.midi_cc() { return; }
        if let Some(i) = self.pinned_cc.iter().position(|&pinned| pinned == lane) {
            self.pinned_cc.remove(i);
        } else {
            if self.pinned_cc.len() == MAX_CC_PINS {
                self.pinned_cc.remove(0);
            }
            self.pinned_cc.push(lane);
        }
        let value = self.pinned_cc.iter().filter_map(|&lane| crate::midi_out_instrument::controller_number(lane))
            .map(|number| number.to_string()).collect::<Vec<_>>().join(",");
        crate::settings_file::write(CC_PINS, &value);
    }

    pub(crate) fn event_areas(&self, area: Rect) -> impl Iterator<Item = (Lane, Rect)> {
        let selected = self.lane.visible();
        let stacked = stacked_cc_visible();
        let pinned = self.pinned_cc.iter().copied()
            .filter(move |&lane| lane != selected && stacked);
        let count = 1 + pinned.clone().count();
        let height = area.h / count as f32;
        std::iter::once(selected).chain(pinned).enumerate().map(move |(i, lane)| {
            (lane, Rect::new(area.x, area.y + height * i as f32, area.w, height))
        })
    }

    pub(crate) fn event_area_at(&self, area: Rect, y: f32) -> (Lane, Rect) {
        self.event_areas(area).find(|(_, rect)| y < rect.bottom())
            .or_else(|| self.event_areas(area).last()).expect("main event lane")
    }
}

pub(crate) fn stacked_cc_visible() -> bool {
    crate::workspace_visibility::shown(STACKED_CC_VISIBILITY)
        && crate::workspace_visibility::shown("visible_piano-midi-cc")
}

/// Cents spanned by the full height of the channel pitch lane (1.64 cents per pixel over 294 px; §7b).
const PITCH_SPAN: f32 = 482.0;
/// The pitch lane scrolls over ±4800 cents; an arrow click moves its window by 455 cents (§7b).
pub const PITCH_RANGE: i32 = 4800;
pub const PITCH_STEP: i32 = 455;

/// Window centre limits: the window may not leave the range.
pub fn clamp_pitch_center(c: i32) -> i32 {
    let half = (PITCH_SPAN / 2.0) as i32;
    c.clamp(-(PITCH_RANGE - half), PITCH_RANGE - half)
}
/// Stored value of the top of the channel volume / pan lanes (§7b).
const CTRL_MAX: i32 = 12800;
/// Editor lane identifier only. Pitch bends are stored as MIDI performance bytes.
const MIDI_PITCH_BEND_LANE: u16 = 0x4de0;
const BEND_CENTER: i32 = 8192;

impl Lane {
    pub fn visible(self) -> Self {
        let visible = match self {
            Self::PitchBend => crate::workspace_visibility::shown("visible_piano-midi-pitch-bend"),
            lane if lane.midi_cc() => crate::workspace_visibility::shown("visible_piano-midi-cc"),
            _ => true,
        };
        if visible { self } else { Self::Velocity }
    }
    /// Menu order: note properties (the first `NOTE_LANES`), then channel controls.
    pub const ALL: [Lane; 16] = [
        Lane::Pan,
        Lane::Velocity,
        Lane::Release,
        Lane::Cutoff,
        Lane::Resonance,
        Lane::FinePitch,
        Lane::Repeat,Lane::Drive,
        Lane::ChanPan,
        Lane::ChanVolume,
        Lane::ChanPitch,
        Lane::Modulation, Lane::Breath, Lane::Expression, Lane::Sustain, Lane::PitchBend,
    ];
    pub const NOTE_LANES: usize = 8;
    /// Dimmed name over the panel.
    pub fn name(self) -> &'static str {
        match self {
            Lane::Drive => "Note drive",
            Lane::Velocity => "Velocity",
            Lane::Pan => "Pan",
            Lane::Release => "Release",
            Lane::Cutoff => "Filter cutoff",
            Lane::Resonance => "Filter resonance",
            Lane::FinePitch => "Fine pitch",
            Lane::Repeat => "Repeat",
            Lane::ChanPan => "Channel panning",
            Lane::ChanVolume => "Channel volume",
            Lane::ChanPitch => "Channel pitch",
            Lane::Modulation => "CC1 Dynamics / mod",
            Lane::Breath => "CC2 Breath",
            Lane::Expression => "CC11 Expression",
            Lane::Sustain => "CC64 Sustain",
            Lane::PitchBend => "MIDI pitch bend",
            Lane::MidiCc(_) => "MIDI controller",
        }
    }
    /// Entry in the Control menu.
    pub fn menu_name(self) -> &'static str {
        match self {
            Lane::Drive => "Note drive (Sampler)",
            Lane::Velocity => "Note velocity",
            Lane::Pan => "Note pan",
            Lane::Release => "Note release",
            Lane::Cutoff => "Note filter cutoff frequency",
            Lane::Resonance => "Note filter resonance (Q)",
            Lane::FinePitch => "Note fine pitch",
            Lane::Repeat => "Note repeat",
            Lane::ChanPan => "Channel panning",
            Lane::ChanVolume => "Channel volume",
            Lane::ChanPitch => "Channel pitch",
            Lane::Modulation => "CC1 Dynamics / mod",
            Lane::Breath => "CC2 Breath",
            Lane::Expression => "CC11 Expression",
            Lane::Sustain => "CC64 Sustain",
            Lane::PitchBend => "MIDI pitch bend",
            Lane::MidiCc(_) => "MIDI controller",
        }
    }
    /// Edits control points of the channel instead of note properties.
    pub fn is_channel(self) -> bool {
        self.param().is_some()
    }
    /// Parameter id of a channel lane in event 223 (spec: flp/events/patterns.md).
    pub fn param(self) -> Option<u16> {
        match self {
            Lane::ChanVolume => Some(ControlPoint::VOLUME),
            Lane::ChanPan => Some(ControlPoint::PAN),
            Lane::ChanPitch => Some(ControlPoint::PITCH),
            Lane::Modulation => Some(ControlPoint::MODULATION),
            Lane::Breath => Some(ControlPoint::BREATH),
            Lane::Expression => Some(ControlPoint::EXPRESSION),
            Lane::Sustain => Some(ControlPoint::SUSTAIN),
            Lane::PitchBend => Some(MIDI_PITCH_BEND_LANE),
            Lane::MidiCc(number) => Some(0x4c00 | u16::from(number)),
            _ => None,
        }
    }
    pub fn get(self, n: &Note) -> u8 {
        match self {
            Lane::Velocity => n.velocity,
            Lane::Pan => n.pan,
            Lane::Release => n.release,
            Lane::Cutoff => n.mod_x,
            Lane::Resonance => n.mod_y,
            Lane::FinePitch => n.fine_pitch,
            Lane::Drive => n.drive,
            Lane::Repeat => n.repeat,
            _ => 0,
        }
    }
    pub fn set(self, n: &mut Note, v: u8) {
        match self {
            Lane::Velocity => n.velocity = v,
            Lane::Pan => n.pan = v,
            Lane::Release => n.release = v,
            Lane::Cutoff => n.mod_x = v,
            Lane::Resonance => n.mod_y = v,
            Lane::FinePitch => n.fine_pitch = v,
            Lane::Drive => n.drive=v.min(127),
            Lane::Repeat => n.repeat = v,
            _ => {}
        }
    }
    /// Value at the top of the panel: the property's full scale.
    pub fn scale(self) -> f32 {
        match self {
            Lane::Velocity | Lane::Pan | Lane::Release => 128.0,
            Lane::Cutoff | Lane::Resonance => 256.0,
            Lane::FinePitch => 240.0,
            Lane::Drive => 127.,
            Lane::Repeat => 14.0,
            _ => 1.0,
        }
    }
    pub fn max(self) -> f32 {
        self.scale().min(255.0)
    }
    /// Bipolar lanes draw their stem from the centre line.
    pub fn center(self) -> Option<u8> {
        match self {
            Lane::Pan => Some(64),
            Lane::Cutoff | Lane::Resonance => Some(128),
            Lane::FinePitch => Some(120),
            _ => None,
        }
    }
    pub fn y_of(self, panel: Rect, v: u8) -> f32 {
        panel.bottom() - f32::from(v) / self.scale() * panel.h
    }
    pub fn value_at(self, panel: Rect, y: f32) -> u8 {
        ((panel.bottom() - y) / panel.h * self.scale()).round().clamp(0.0, self.max()) as u8
    }
    pub fn control_default(self) -> i32 {
        match self {
            Lane::ChanVolume => 10000,
            Lane::ChanPan => CTRL_MAX / 2,
            Lane::PitchBend => BEND_CENTER,
            Lane::Expression | Lane::MidiCc(11) => 127,
            Lane::MidiCc(7) => 100,
            Lane::MidiCc(10) => 64,
            _ => 0,
        }
    }

    /// Channel lanes: the stored value at height `y` (volume, pan 0..=12800; pitch in cents).
    pub fn midi_cc(self) -> bool {
        matches!(self, Lane::Modulation | Lane::Expression | Lane::Breath | Lane::Sustain | Lane::MidiCc(_))
    }
    pub fn control_at(self, panel: Rect, y: f32, center: i32) -> i32 {
        match self {
            Lane::ChanPitch => {
                let v = center as f32 + (panel.y + panel.h / 2.0 - y) / panel.h * PITCH_SPAN;
                v.round().clamp(-(PITCH_RANGE as f32), PITCH_RANGE as f32) as i32
            }
            Lane::PitchBend => {
                let value = BEND_CENTER as f32 + (panel.cy() - y) / panel.h * (2 * BEND_CENTER) as f32;
                (value.round() as i32).clamp(0, 2 * BEND_CENTER - 1)
            }
            lane if lane.midi_cc() => ((panel.bottom() - y) / panel.h * 127.).round().clamp(0., 127.) as i32,
            _ => ((panel.bottom() - y) / panel.h * CTRL_MAX as f32).round().clamp(0.0, CTRL_MAX as f32) as i32,
        }
    }
    /// Height of a stored channel-lane value.
    pub fn control_y(self, panel: Rect, v: i32, center: i32) -> f32 {
        match self {
            Lane::ChanPitch => panel.y + panel.h / 2.0 - (v - center) as f32 / PITCH_SPAN * panel.h,
            Lane::PitchBend => panel.cy() - (v - BEND_CENTER) as f32 / (2 * BEND_CENTER) as f32 * panel.h,
            lane if lane.midi_cc() => panel.bottom() - (v & 127) as f32 / 127. * panel.h,
            _ => panel.bottom() - v as f32 / CTRL_MAX as f32 * panel.h,
        }
    }
    /// Where the bars of a channel lane start: the bottom for volume, the middle line for pan, the zero
    /// line (possibly scrolled out of view) for pitch.
    pub fn event_curve(self) -> bool {
        self == Lane::PitchBend || self.midi_cc()
    }
    pub fn event_label(self, value: i32) -> String {
        if self == Lane::PitchBend { (value - BEND_CENTER).to_string() } else { (value & 127).to_string() }
    }
    pub fn control_base(self, panel: Rect, center: i32) -> f32 {
        match self {
            lane if lane.midi_cc() => panel.bottom(),
            Lane::ChanVolume => panel.bottom(),
            Lane::ChanPitch => self.control_y(panel, 0, center),
            _ => panel.y + panel.h / 2.0,
        }
    }
}

/// Top of a velocity lollipop: `velocity / 128` of the panel height (§7).
pub fn velocity_y(panel: Rect, velocity: u8) -> f32 {
    panel.bottom() - f32::from(velocity) / 128.0 * panel.h
}

pub fn velocity_at(panel: Rect, y: f32) -> u8 {
    ((panel.bottom() - y) / panel.h * 128.0).round().clamp(0.0, 128.0) as u8
}

/// The current pattern, created if it has no data yet.
pub fn pattern_mut(s: &mut State) -> &mut Pattern {
    let number = s.pattern;
    match s.project.patterns.iter().position(|p| p.number == number) {
        Some(i) => &mut s.project.patterns[i],
        None => {
            s.project.patterns.push(Pattern { number, ..Pattern::default() });
            s.project.patterns.last_mut().expect("pushed")
        }
    }
}

pub fn notes(s: &State) -> &[Note] {
    s.project.patterns.iter().find(|p| p.number == s.pattern).map_or(&[], |p| &p.notes)
}

/// The channel index (`Note::channel`) the piano roll edits.
pub fn channel(s: &State) -> Option<u16> {
    s.project.channels.get(s.selected_channel).map(|c| c.index)
}

/// The current pattern's channel control points.
pub fn controls(s: &State) -> &[ControlPoint] {
    s.project.patterns.iter().find(|p| p.number == s.pattern).map_or(&[], |p| &p.controls)
}

/// Set (or replace) the control point of `channel`/`param` at `tick`, keeping the list ordered by
/// position (spec: flp/events/patterns.md, "Control points").
pub(crate) fn controller_lanes(s: &State) -> Vec<u8> {
    let Some(channel) = channel(s) else { return Vec::new() };
    let mut found = [false; 128];
    for point in controls(s).iter().filter(|point| point.channel() == channel) {
        if let Some([0xb0..=0xbf, number, _]) = ControlPoint::performance_bytes(point.param(), point.value) {
            found[usize::from(number)] = true;
        }
    }
    if let Some(map) = s.project.channels.get(s.selected_channel).filter(|channel| crate::midi_out_instrument::is(channel))
        .and_then(|channel| channel.midi_out_cc_map.as_ref()).filter(|_| crate::midi_out_instrument::cc_map_visible()) {
        for &number in map.labels.keys().filter(|&&number| number < 128) {
            found[usize::from(number)] = true;
        }
    }
    // Leave the selected lane available after deleting its last point.
    if let Lane::MidiCc(number @ 0..=127) = s.piano.lane { found[usize::from(number)] = true; }
    found.into_iter().enumerate().filter_map(|(number, shown)|
        (shown && !matches!(number, 1 | 2 | 11 | 64)).then_some(number as u8)).collect()
}

fn controller_number(param: u16) -> Option<u8> {
    match param {
        ControlPoint::SUSTAIN => Some(64),
        0x4c00..=0x4c7f => Some(param as u8),
        _ => None,
    }
}

/// A lane includes existing raw controller events and the dedicated legacy lane format.
pub(crate) fn control_matches(point: &ControlPoint, param: u16) -> bool {
    if param == MIDI_PITCH_BEND_LANE {
        return matches!(ControlPoint::performance_bytes(point.param(), point.value), Some([0xe0..=0xef, _, _]));
    }
    point.param() == param || (point.param() == ControlPoint::MIDI_PERFORMANCE
        && controller_number(param).is_some_and(|number| {
            matches!(ControlPoint::performance_bytes(point.param(), point.value),
                Some([0xb0..=0xbf, cc, _]) if cc == number)
        }))
}

pub(crate) fn control_value(point: &ControlPoint) -> i32 {
    if point.param() == ControlPoint::MIDI_PERFORMANCE {
        let [status, first, second, _] = point.value.to_le_bytes();
        if status & 0xf0 == 0xe0 { i32::from(second) * 128 + i32::from(first) } else { i32::from(second) }
    } else {
        point.value
    }
}

pub fn set_control(s: &mut State, channel: u16, param: u16, tick: u32, value: i32) {
    set_control_from(s, channel, param, tick, value, None);
}

pub(crate) fn set_control_from(s: &mut State, channel: u16, param: u16, tick: u32, value: i32, source: Option<ControlPoint>) {
    let source_status = source.filter(|c| param == MIDI_PITCH_BEND_LANE && control_matches(c, param))
        .map(|c| c.value.to_le_bytes()[0]);
    let make_point = |status: u8| {
        if param == MIDI_PITCH_BEND_LANE {
            let value = value.clamp(0, 2 * BEND_CENTER - 1);
            return ControlPoint::performance(tick, channel, [0xe0 | (status & 0x0f), (value & 127) as u8, (value >> 7) as u8]);
        }
        match controller_number(param) {
            Some(number) if !ControlPoint::curve_cc(param) && param != ControlPoint::SUSTAIN =>
                ControlPoint::performance(tick, channel, [status, number, value.clamp(0, 127) as u8]),
            _ => ControlPoint::new(tick, channel, param, value),
        }
    };
    let p = pattern_mut(s);
    match p.controls.iter_mut().find(|c| c.position == tick && c.channel() == channel && control_matches(c, param)
        && source_status.is_none_or(|status| c.value.to_le_bytes()[0] == status)) {
        Some(c) => {
            let status = if c.param() == ControlPoint::MIDI_PERFORMANCE { c.value.to_le_bytes()[0] } else { 0xb0 };
            *c = make_point(status);
        }
        None => {
            let at = p.controls.partition_point(|c| c.position <= tick);
            p.controls.insert(at, make_point(source_status.unwrap_or(0xb0)));
        }
    }
    s.piano.dirty = true;
}

/// Delete the lane's points whose position lies in `from..=to`; returns how many went.
pub fn erase_controls(s: &mut State, channel: u16, param: u16, from: u32, to: u32) -> usize {
    let p = pattern_mut(s);
    let before = p.controls.len();
    p.controls.retain(|c| !(c.channel() == channel && control_matches(c, param) && (from..=to).contains(&c.position)));
    let gone = before - p.controls.len();
    s.piano.dirty = true;
    gone
}

pub(crate) const LEFT_EDGE_RESIZE: &str = "enabled_piano-left-edge-resize";
pub(crate) const SLICE_REMOVE_SHORTER: &str = "visible_piano-slice-remove-shorter";

/// Remember the current pattern's notes and control points for undo: a step of the project's undo history
/// (`crate::history`).
pub fn snapshot(s: &mut State) {
    snapshot_as(s, "Piano roll edit");
}

/// Alt+wheel edits the hovered note, or its selected group in this channel.
pub(crate) fn wheel_velocity(s: &mut State, i: usize, delta: f32) {
    if !delta.is_finite() || delta == 0.0 { return; }
    let Some(n) = notes(s).get(i).copied().filter(|n| Some(n.channel) == channel(s)) else { return; };
    let selection = s.piano.selection(s.pattern, Some(n.channel));
    let targets = if selection.contains(&i) { selection } else { vec![i] };
    let step = if delta > 0.0 { 1 } else { -1 };
    let changes: Vec<_> = targets.into_iter().filter_map(|i| {
        let n = notes(s).get(i)?;
        let velocity = (i32::from(n.velocity) + step).clamp(0, 128) as u8;
        (n.channel == channel(s)? && velocity != n.velocity).then_some((i, velocity))
    }).collect();
    if changes.is_empty() { return; }
    snapshot_as(s, "Note velocity");
    for (i, velocity) in changes { pattern_mut(s).notes[i].velocity = velocity; }
    s.piano.last_controls = notes(s).get(i).copied();
}

/// `snapshot`, the step named `name` (as the browser's History lists it; spec: ui/settings-choices.md "Undo history:
/// the four checks (2026-10-16)").
pub fn snapshot_as(s: &mut State, name: &'static str) {
    s.piano.edit_length=Some((s.pattern,s.project.pattern_length(s.pattern)));
    s.piano.dirty = true;
    let snap = crate::history::Snap::pattern(s, s.pattern);
    crate::history::record(s, name, snap);
}

/// Undo the newest step of the project's history; returns false when there is nothing to undo.
#[cfg(test)]
pub fn undo(s: &mut State) -> bool {
    crate::history::undo(s).is_some()
}

/// The timebase changed from `from` to `to` ticks per quarter (`Project::set_ppq` rescaled the project): the scroll,
/// the last note length, the play-start marker, the time selection, the clipboard and the undo steps follow, so the
/// view stays on the same beats and an undo brings back nothing of the old timebase.
pub fn rescale(s: &mut State, from: u16, to: u16) {
    use os_model::{rescale_length, rescale_tick};
    let k = f32::from(to.max(1)) / f32::from(from.max(1));
    let p = &mut s.piano;
    p.scroll_x *= k;
    p.last_len = rescale_length(p.last_len, from, to);
    if let Some((_,len))=&mut p.edit_length{*len=rescale_length(*len,from,to);}
    p.marker = rescale_tick(p.marker, from, to);
    p.range = p.range.map(|(a, b)| (rescale_tick(a, from, to), rescale_tick(b, from, to)));
    p.clipboard.iter_mut().for_each(|n| n.rescale(from, to));
    p.event_clipboard.iter_mut().for_each(|c| c.rescale(from, to));
    p.event_clipboard_notes.iter_mut().for_each(|n| n.rescale(from, to));
    p.event_clipboard_range = p.event_clipboard_range
        .map(|(start, end)| (rescale_tick(start, from, to), rescale_tick(end, from, to)));
    if let Some((_, x, _)) = &mut p.zoom_back {
        *x *= k;
    }
}

/// Add a note with the defaults of a step (patterns.md) at `tick`/`key`; returns its index.
pub fn add_note(s: &mut State, channel: u16, tick: u32, key: i32) -> usize {
    let ppq = u32::from(s.project.ppq.max(4));
    let length = if s.piano.last_len > 0 { s.piano.last_len } else { ppq / 2 };
    let key = if s.piano.harmony.edit_snap {i32::from(s.piano.harmony.snap(key,TOP_KEY))}else{key};
    let mut note = Note { length, key: key.clamp(0, TOP_KEY) as u16, ..Note::step(channel, tick) };
    if let Some(t) = s.piano.last_controls {
        copy_controls(&t, &mut note);
    }
    note.set_slide(s.piano.draw_slide);note.set_porta(s.piano.draw_porta);
    let p = pattern_mut(s);
    p.notes.push(note);
    p.notes.len() - 1
}

/// "Monophonic painting in piano roll" (spec: ui/settings-choices.md "Miscellaneous: seven more checks"): with the
/// check on, painting note `i` (a draw-tool click, each note a paint drag lays) deletes the notes of other keys of its
/// channel whose time overlaps it (start before its end, end after its start; a step counts one step long). Notes on
/// its own key are left to the paint rules. Run after the paint's snapshot, so the deletion undoes with the paint.
/// Returns note `i`'s index after the deletion.
pub fn paint_mono(s: &mut State, i: usize) -> usize {
    if !crate::prefs::check(&crate::prefs::MONO_PAINTING) {
        return i;
    }
    let Some(&n) = notes(s).get(i) else { return i };
    let (start, end) = (n.position, n.position + shown_len(s, &n));
    let gone: Vec<usize> = notes(s)
        .iter()
        .enumerate()
        .filter(|&(j, m)| j != i && m.channel == n.channel && m.key != n.key && m.position < end && m.position + shown_len(s, m) > start)
        .map(|(j, _)| j)
        .collect();
    if gone.is_empty() {
        return i;
    }
    let p = pattern_mut(s);
    for &j in gone.iter().rev() {
        p.notes.remove(j);
    }
    s.piano.clear_notes_selection();
    s.piano.dirty = true;
    i - gone.iter().filter(|&&j| j < i).count()
}

/// The controls a new note takes from the last one touched, its slide and portamento switches too (FL, measured for
/// issue #381); never its place, length, key or mute.
pub fn copy_controls(from: &Note, to: &mut Note) {
    to.velocity = from.velocity;
    to.pan = from.pan;
    to.release = from.release;
    to.mod_x = from.mod_x;
    to.mod_y = from.mod_y;
    to.fine_pitch = from.fine_pitch;
    to.repeat = from.repeat;
    to.group = (to.group & Note::MUTED) | (from.group & !Note::MUTED);
    to.flags = (to.flags & !Note::SLIDE) | (from.flags & Note::SLIDE);
}

/// The note type new notes get (the colour tab's Slide and Portamento toggles, keys S and O; spec:
/// ui/piano-note-properties.md §5): the last clicked note's, as its other controls are.
pub fn new_type(s: &State) -> (bool, bool) {
    s.piano.last_controls.map_or((false, false), |n| (n.slide(), n.porta()))
}

/// Toggle new notes' slide (`slide`) or portamento switch; returns the new state.
pub fn toggle_new_type(s: &mut State, slide: bool) -> bool {
    let mut n = s.piano.last_controls.unwrap_or_else(|| Note::step(0, 0));
    let on = if slide { !n.slide() } else { !n.porta() };
    if slide {
        n.set_slide(on);
    } else {
        n.set_porta(on);
    }
    s.piano.last_controls = Some(n);
    s.piano.draw_slide = n.slide();
    s.piano.draw_porta = n.porta();
    on
}

/// Delete notes by index.
pub fn delete(s: &mut State, mut idx: Vec<usize>) {
    let old=s.project.pattern_length(s.pattern);
    idx.sort_unstable();
    idx.dedup();
    let p = pattern_mut(s);
    for &i in idx.iter().rev() {
        if i < p.notes.len() {
            p.notes.remove(i);
        }
    }
    s.piano.clear_notes_selection();
    crate::playlist::refit_pattern_clips(s,s.pattern,old);
}

/// Restore storage order (sorted by position, patterns.md) after an edit, keeping the selection.
pub fn finish_edit(s: &mut State) {
    if let Some((n,old))=s.piano.edit_length.take(){crate::playlist::refit_pattern_clips(s,n,old);}
    let (pattern, sel_key) = (s.pattern, s.piano.sel_key);
    let p = pattern_mut(s);
    let mut order: Vec<usize> = (0..p.notes.len()).collect();
    order.sort_by_key(|&i| (p.notes[i].position, p.notes[i].channel));
    if order.iter().enumerate().all(|(a, &b)| a == b) {
        return;
    }
    let sorted: Vec<Note> = order.iter().map(|&i| p.notes[i]).collect();
    p.notes = sorted;
    if sel_key.0 == pattern {
        let mut new_index = vec![0; order.len()];
        for (new, &old) in order.iter().enumerate() {
            new_index[old] = new;
        }
        s.piano.sel = s.piano.sel.iter().filter(|&&i| i < new_index.len()).map(|&i| new_index[i]).collect();
    }
}

pub(crate) const PART_COLORS: [(&str, u32); 16] = [
    ("Red", 0xe75d64), ("Blue", 0x4d7fe7), ("Yellow", 0xecc151), ("Green", 0x60b96b),
    ("Purple", 0xa579d7), ("Orange", 0xee934f), ("Teal", 0x47bca4), ("Pink", 0xe97fbc),
    ("Cyan", 0x4bbdc9), ("Olive", 0xa3b755), ("Lilac", 0xb299ea), ("Coral", 0xff8176),
    ("Mint", 0x71d2a6), ("Rose", 0xb85a84), ("Amber", 0xcb962f), ("Slate blue", 0x7d91ca),
];

pub(crate) fn part_color_for_channel(id: u16, custom: Option<os_model::Rgb>) -> os_ui::Color {
    custom.map_or(os_ui::Color::rgb(PART_COLORS[usize::from(id) % PART_COLORS.len()].1),
        |color| os_ui::Color { r: color.r, g: color.g, b: color.b, a: 255 })
}

/// Automatic part colors follow the grid's brightness. Project colors keep their chosen RGB value.
pub(crate) fn part_color_for_palette(palette: &os_theme::Palette, id: u16, custom: Option<os_model::Rgb>) -> os_ui::Color {
    let color = part_color_for_channel(id, custom);
    if custom.is_some() {
        return color;
    }
    let near_light_rows = palette.pr_row.hsl().2 > 0.62 && palette.pr_row_black.hsl().2 > 0.50;
    if near_light_rows {
        let grid = if palette.pr_row_black.hsl().2 < palette.pr_row.hsl().2 { palette.pr_row_black } else { palette.pr_row };
        os_theme::fl::readable(color, grid, 0.23)
    } else {
        os_theme::fl::readable(color, palette.pr_row, 0.45)
    }
}

pub(crate) const GHOST_JUMP: &str = "enabled_piano-ghost-jump";

#[derive(Clone, Copy, Debug)]
pub(crate) struct GhostPress {
    pattern: u16,
    note: usize,
    pub(crate) position: (f32, f32),
    at: std::time::Instant,
}

/// The ordinary ghost under a plain right-click, using the same topmost order as the drawing pass.
pub(crate) fn ghost_jump(s: &mut State, grid: &Geom, previous: Option<GhostPress>, x: f32, y: f32) -> Option<usize> {
    if !s.piano.ghosts || active_clip(s).is_some() || !grid.grid.contains(x, y)
        || !crate::workspace_visibility::shown("visible_piano-ghost") || !crate::workspace_visibility::shown(GHOST_JUMP) {
        return None;
    }
    let channel = channel(s);
    let (index, note) = notes(s).iter().enumerate().rev().find(|(_, note)| {
        Some(note.channel) != channel && grid.note_rect(note).is_some_and(|rect| rect.contains(x, y))
    })?;
    let row = s.project.channels.iter().position(|ch| ch.index == note.channel)?;
    let double = previous.is_some_and(|press| {
        press.pattern == s.pattern && press.note == index && press.at.elapsed().as_millis() < 400
            && (x - press.position.0).hypot(y - press.position.1) <= 4.0
    });
    if double {
        Some(row)
    } else {
        s.piano.ghost_press = Some(GhostPress { pattern: s.pattern, note: index, position: (x, y), at: std::time::Instant::now() });
        None
    }
}

/// This channel's note under (x, y), topmost (last drawn) first.
pub fn note_at(s: &State, g: &Geom, x: f32, y: f32) -> Option<usize> {
    let ch = channel(s);
    notes(s)
        .iter()
        .enumerate()
        .rev()
        .find(|(_, n)| Some(n.channel) == ch && g.note_rect(n).is_some_and(|r| r.contains(x, y)))
        .map(|(i, _)| i)
}

/// This channel's notes whose rect touches `r` (grid pixels).
pub fn notes_in(s: &State, g: &Geom, r: Rect) -> Vec<usize> {
    let ch = channel(s);
    notes(s)
        .iter()
        .enumerate()
        .filter(|(_, n)| Some(n.channel) == ch && g.note_rect(n).is_some_and(|nr| nr.intersect(&r).w > 0.0 && nr.intersect(&r).h > 0.0))
        .map(|(i, _)| i)
        .collect()
}

/// Select this channel's notes starting inside the time range `a..b` and remember the range (§10).
pub fn select_range(s: &mut State, a: u32, b: u32) {
    let Some(ch) = channel(s) else { return };
    let sel = notes(s).iter().enumerate().filter(|(_, n)| n.channel == ch && n.position >= a && n.position < b).map(|(i, _)| i).collect();
    s.piano.select(s.pattern, ch, sel);
    s.piano.range = if b > a { Some((a, b)) } else { None };
}

/// The selection, or every note of the channel when nothing is selected (§9 selection editing).
pub fn targets(s: &State) -> Vec<usize> {
    let ch = channel(s);
    let sel = s.piano.selection(s.pattern, ch);
    if !sel.is_empty() {
        return sel;
    }
    notes(s).iter().enumerate().filter(|(_, n)| Some(n.channel) == ch).map(|(i, _)| i).collect()
}

/// Move notes by `dt` ticks and `dk` keys; refused (false) when any would leave tick 0 / the key range.
pub fn shift(s: &mut State, idx: &[usize], dt: i64, dk: i32) -> bool {
    let ok = idx.iter().filter_map(|&i| notes(s).get(i)).all(|n| {
        i64::from(n.position) + dt >= 0 && (0..=TOP_KEY).contains(&(i32::from(n.key) + dk))
    });
    if !ok || idx.is_empty() {
        return false;
    }
    snapshot(s);
    let harmony=s.piano.harmony.clone();
    let p = pattern_mut(s);
    for &i in idx {
        if let Some(n) = p.notes.get_mut(i) {
            n.position = (i64::from(n.position) + dt) as u32;
            n.key = if harmony.edit_snap {harmony.snap(i32::from(n.key)+dk,TOP_KEY)}else{(i32::from(n.key) + dk) as u16};
        }
    }
    finish_edit(s);
    true
}

/// Cut this channel's notes that span `tick` in two (Slice tool, §9). Returns how many were cut.
pub fn slice(s: &mut State, tick: u32) -> usize {
    let ch = channel(s);
    let cut: Vec<usize> = notes(s)
        .iter()
        .enumerate()
        .filter(|(_, n)| Some(n.channel) == ch && n.length > 0 && n.position < tick && tick < n.position + n.length)
        .map(|(i, _)| i)
        .collect();
    if cut.is_empty() {
        return 0;
    }
    snapshot(s);
    let mut expressions=std::collections::BTreeMap::new();
    for &i in &cut{let n=notes(s)[i];if let Some(e)=s.project.mpe.get(n.expression).cloned(){let at=(tick-n.position)as f32/n.length as f32;let a=s.project.mpe.add(e.window(0.,at));let b=s.project.mpe.add(e.window(at,1.));expressions.insert(i,(a,b));}}
    let p = pattern_mut(s);
    for &i in &cut {
        let n = p.notes[i];
        p.notes[i].length = tick - n.position;
        let (a,b)=expressions.get(&i).copied().unwrap_or((n.expression,n.expression));p.notes[i].expression=a;
        p.notes.push(Note { expression:b,position: tick, length: n.position + n.length - tick, ..n });
    }
    s.piano.clear_notes_selection();
    finish_edit(s);
    cut.len()
}

/// Keep the longer side of a slice on the clicked note, at its original time.
pub(crate) fn slice_remove_shorter(s: &mut State, index: usize, tick: u32) -> bool {
    let Some(&note) = notes(s).get(index) else { return false };
    let end = note.position.saturating_add(note.length);
    if Some(note.channel) != channel(s) || tick <= note.position || tick >= end {
        return false;
    }
    let (position, length) = if tick - note.position >= end - tick {
        (note.position, tick - note.position)
    } else {
        (tick, end - tick)
    };

    snapshot_as(s, "Slice and remove shorter side");
    let expression = if let Some(original) = s.project.mpe.get(note.expression) {
        let start = (position - note.position) as f32 / note.length as f32;
        let finish = (position + length - note.position) as f32 / note.length as f32;
        let trimmed = original.window(start, finish);
        s.project.mpe.add(trimmed)
    } else {
        note.expression
    };
    pattern_mut(s).notes[index] = Note { position, length, expression, ..note };
    finish_edit(s);
    true
}

/// The end of the current pattern: its length rounded up to whole bars of its own grid, at least one bar. Ctrl+A's
/// time selection, Ctrl+L's last notes and Ctrl+Shift+Left / Right's rotation stop there (spec: ui/piano-keys.md §4).
pub fn pattern_end(s: &State) -> u32 {
    s.project.pattern_bar_end(s.pattern, pattern_length(s, s.pattern))
}

/// Where the bar holding `tick` starts, on the current pattern's own bar grid.
pub fn bar_start(s: &State, tick: u32) -> u32 {
    let regions = s.project.pattern_bars(s.pattern);
    let (start, bar, _) = regions.iter().rev().find(|r| r.0 <= tick).copied().unwrap_or(regions[0]);
    start + (tick.saturating_sub(start) / bar.max(1)) * bar.max(1)
}

/// Where Ctrl+V puts the earliest note of `clip` (spec: ui/piano-keys.md §2 "Paste", §4 rule 7): at the play-start
/// marker once the user has placed it, else at that note's own place inside its bar, in bar 1. When a pasted note would
/// then start on or inside an unselected note of the same key, the whole paste goes one snap unit later (once).
pub fn paste_tick(s: &State, clip: &[Note]) -> u32 {
    let Some(first) = clip.iter().map(|n| n.position).min() else { return 0 };
    let at = if s.piano.marker_placed { s.piano.marker } else { first - bar_start(s, first) };
    let ch = channel(s);
    let sel = s.piano.selection(s.pattern, ch);
    let lands_on = |m: &Note| clip.iter().any(|n| n.key == m.key && (m.position..m.position + shown_len(s, m)).contains(&(n.position - first + at)));
    let hit = notes(s).iter().enumerate().any(|(i, m)| Some(m.channel) == ch && !sel.contains(&i) && lands_on(m));
    if hit { at + crate::piano_snap::unit(s).unwrap_or(1) } else { at }
}

/// Move notes `dt` ticks inside 0 .. [`pattern_end`], a start that leaves it coming back in at the other end
/// (Ctrl+Shift+Left / Right, spec: ui/piano-keys.md §4 rule 9). False when there is nothing to move.
pub fn rotate(s: &mut State, idx: &[usize], dt: i64) -> bool {
    if idx.is_empty() || dt == 0 {
        return false;
    }
    let end = i64::from(pattern_end(s));
    snapshot(s);
    let harmony=s.piano.harmony.clone();
    let p = pattern_mut(s);
    for &i in idx {
        if let Some(n) = p.notes.get_mut(i) {
            n.position = (i64::from(n.position) + dt).rem_euclid(end) as u32;
        }
    }
    finish_edit(s);
    true
}

/// Paste `notes` so the earliest starts at `at`, on this channel; the pasted notes become the selection.
pub fn paste(s: &mut State, clip: &[Note], at: u32) {
    let Some(ch) = channel(s) else { return };
    let Some(first) = clip.iter().map(|n| n.position).min() else { return };
    snapshot(s);
    paste_notes(s, clip, ch, first, at);
}

/// Insert notes as part of an edit already recorded in history.
pub(crate) fn paste_notes(s: &mut State, clip: &[Note], ch: u16, origin: u32, at: u32) {
    let p = pattern_mut(s);
    let start = p.notes.len();
    for n in clip {
        let position = at.saturating_add(n.position.saturating_sub(origin));
        p.notes.push(Note { position, channel: ch, ..*n });
    }
    // Copies of grouped notes make groups of their own (spec: ui/piano-note-groups.md §2).
    crate::note_groups::regroup_copies(&mut p.notes, start);
    let end = p.notes.len();
    s.piano.select_notes(s.pattern, ch, (start..end).collect());
    finish_edit(s);
}

/// Scroll vertically so the channel's notes (or C5) are centred in a grid `view_h` pixels tall.
pub fn center_keys(s: &mut State, view_h: f32) {
    let ch = channel(s);
    let keys: Vec<i32> = notes(s).iter().filter(|n| Some(n.channel) == ch).map(|n| i32::from(n.key)).collect();
    let center = match (keys.iter().min(), keys.iter().max()) {
        (Some(lo), Some(hi)) => (lo + hi) as f32 / 2.0,
        _ => 60.0,
    };
    let row = s.piano.row_h;
    let keys = visible_key_list(s);
    let index = keys.iter().enumerate().min_by_key(|(_, k)| ((**k as f32 - center).abs() * 100.0) as i32).map_or(0, |(i,_)| i);
    let max = keys.len() as f32 * row - view_h;
    s.piano.scroll_y = (index as f32 * row - view_h / 2.0 + row / 2.0).clamp(0.0, max.max(0.0)).round();
    s.piano.scroll_x = 0.0;
}

/// "Auto zoom in piano roll" (spec: ui/settings-choices.md "Miscellaneous"): run on every tick and before each frame
/// (`App::follow_settings`); when the window opens (hidden → shown) with the check on, [`auto_zoom`] on its note grid. Returns whether it zoomed. The
/// window shown when a project opens or the program starts is not an opening.
pub fn open_tick(s: &mut State) -> bool {
    let shown = s.shown(crate::app::Win::PianoRoll);
    let was = s.piano.was_shown.replace(shown);
    if !(shown && was == Some(false) && crate::prefs::check(&crate::prefs::AUTO_ZOOM_PIANO)) {
        return false;
    }
    let grid = crate::views::piano::grid_rect(s);
    if grid.w < 1.0 || grid.h < 1.0 {
        return false; // collapsed to its title bar: nothing to fit
    }
    auto_zoom(s, grid);
    true
}

/// Zoom on the pattern and the channel's notes in a note grid `grid`: from bar 1, the pattern's length plus half a
/// bar fills the width (FL: a 2-bar pattern shows 2.49 bars); the rows are the tallest that fit the channel's pitch
/// range plus four spare rows, whole pixels between [`MIN_ROW`] and the default × 1.25, and the range is centred. A
/// channel without notes: C5 centred at [`MIN_ROW`] rows.
pub fn auto_zoom(s: &mut State, grid: Rect) {
    let ppq = f32::from(s.project.ppq.max(4));
    let span = pattern_length(s, s.pattern) as f32 + s.project.bar_ticks() as f32 / 2.0;
    s.piano.px_per_beat = (grid.w / span * ppq).clamp(6.0, 1600.0);
    let ch = channel(s);
    let keys = notes(s).iter().filter(|n| Some(n.channel) == ch).map(|n| i32::from(n.key));
    let range = keys.clone().min().zip(keys.max());
    s.piano.row_h = match range {
        Some((lo, hi)) => (grid.h / (hi - lo + 1 + 4) as f32).floor().clamp(MIN_ROW, (ROW * 1.25).floor()),
        None => MIN_ROW,
    };
    s.piano.zoom_back = None;
    center_keys(s, grid.h);
}

/// Frame every note in the displayed channel, including notes past a pattern marker.
pub fn fit_notes(s: &mut State, grid: Rect) {
    let channel = channel(s);
    let mut window = None;
    for note in notes(s).iter().filter(|n| Some(n.channel) == channel) {
        let end = note.position.saturating_add(note.length.max(1) as u32);
        let (start, stop, low, high) = window.unwrap_or((note.position, end, note.key, note.key));
        window = Some((start.min(note.position), stop.max(end), low.min(note.key), high.max(note.key)));
    }
    let Some((start, stop, low, high)) = window else { auto_zoom(s, grid); return; };
    let ppq = f32::from(s.project.ppq.max(4));
    let margin = ppq / 4.0;
    let left = (start as f32 - margin).max(0.0);
    s.piano.px_per_beat = ((grid.w.max(1.0) - 1.0).max(1.0) * ppq / (stop as f32 + margin - left).max(1.0)).min(1600.0);
    s.piano.row_h = (grid.h / f32::from(high-low+3)).floor().clamp(1.0, MAX_ROW);
    center_keys(s, grid.h);
    s.piano.scroll_x = left;
    s.piano.zoom_back = None;
}

pub fn clamp_scroll(s: &mut State, view_h: f32) {
    let max = (visible_key_list(s).len() as f32 * s.piano.row_h - view_h).max(0.0);
    s.piano.scroll_y = s.piano.scroll_y.clamp(0.0, max).round();
    s.piano.scroll_x = s.piano.scroll_x.max(0.0);
}

/// Smallest and largest key row pitch of the vertical zoom (§3a).
pub const MIN_ROW: f32 = 6.0;
pub const MAX_ROW: f32 = 48.0;

/// Ctrl+middle-drag zooms the key rows by [`ROW_ZOOM_STEP`] per [`ROW_ZOOM_PX`] of vertical movement (§3a).
pub const ROW_ZOOM_STEP: f32 = 1.15;
pub const ROW_ZOOM_PX: f32 = 12.0;

/// Vertical zoom: set the key row pitch, keeping the key at window y `y` in place (§3a). Rows stay whole pixels
/// (clamped to [`MIN_ROW`]..[`MAX_ROW`]) so the grid lines stay sharp.
pub fn set_rows(s: &mut State, grid: Rect, y: f32, row: f32) {
    let old = s.piano.row_h;
    let new = row.round().clamp(MIN_ROW, MAX_ROW);
    let at = (y - grid.y).clamp(0.0, grid.h);
    let rows = (at + s.piano.scroll_y) / old;
    s.piano.row_h = new;
    s.piano.scroll_y = rows * new - at;
    clamp_scroll(s, grid.h);
}

/// Time zoom by `notches` wheel notches from zoom `from` (px a beat: the zoom drawn, or where an eased zoom is going,
/// `crate::smooth`) around grid x `x`, which keeps the tick drawn there (§3a).
pub fn zoom_time(s: &mut State, g: &Geom, x: f32, from: f32, notches: f32) {
    let tick = g.tick_at(x);
    let p = &mut s.piano;
    p.px_per_beat = (from * 1.25f32.powf(notches)).clamp(6.0, 1600.0);
    let ppt = p.px_per_beat / f32::from(s.session.project.ppq.max(4));
    p.scroll_x = (tick - (x - g.grid.x) / ppt).max(0.0);
}

#[cfg(test)]
mod tests {
    /// What the grid shades from each tick on (spec: ui/piano-scale-highlighting.md §2, §6), and what it looks like:
    /// a scale's rows, a key marker's from its tick, every row light with Note grid highlights off.
    #[test]
    fn scale_highlighting_shades_rows() {
        use crate::app::{Action, App, Win};
        use os_model::{scale_keys, ScaleHighlight, TimeMarker};
        let mut app = App::new(None);
        assert_eq!(highlight_spans(&app.state), vec![(0, scale_keys(0, 0))], "Black notes");
        app.state.session.project.get_mut().scale_highlight = Some(ScaleHighlight { mode: 0, root: 2 });
        let bar = u32::from(app.state.session.project.ppq) * 4;
        pattern_mut(&mut app.state).markers.push(TimeMarker::key(bar, 9, 12));
        assert_eq!(highlight_spans(&app.state), vec![(0, scale_keys(0, 2)), (bar, scale_keys(12, 9))]);
        assert_eq!(label_root(&app.state), 2);

        let Ok(mut c) = os_ui::Canvas::new(1920, 1080, 1.0) else { return };
        app.act(Action::ToggleWin(Win::PianoRoll));
        app.paint(&mut c, None);
        app.paint(&mut c, None);
        let g = app.piano_geom().expect("the piano roll is open");
        let (lo, hi) = g.visible_keys();
        let base = (lo + 11) / 12 * 12;
        assert!(base + 11 <= hi, "an octave in view: {lo}..{hi}");
        let mut px = vec![0u32; 1920 * 1080];
        let row = |px: &[u32], key: i32, tick: u32| {
            let x = g.x_of((tick + g.step / 2) as f32) as usize;
            px[(g.y_of(key) + g.row / 2.0) as usize * 1920 + x] & 0xffffff
        };
        c.copy_to_xrgb(&mut px);
        let (light, dark) = (row(&px, base + 4, 0), row(&px, base + 3, 0));
        assert_ne!(light, dark, "E is in D major, D# is not");
        let pcs = |px: &[u32], tick: u32| -> u16 { (0..12).filter(|&pc| row(px, base + pc, tick) == light).fold(0, |k, pc| k | 1 << pc) };
        assert_eq!(pcs(&px, 0), scale_keys(0, 2), "D major before the marker");
        assert_eq!(pcs(&px, bar), scale_keys(12, 9), "A minor pentatonic from the key marker on");

        app.state.piano.highlights = false;
        app.paint(&mut c, None);
        c.copy_to_xrgb(&mut px);
        assert_eq!((pcs(&px, 0), pcs(&px, bar)), (0xFFF, 0xFFF), "Note grid highlights off: every row light");
    }

    #[test]
    fn playlist_parts_round_trip_trimmed_and_stretched_song_positions(){
        use super::*;
        use crate::{app::App,playlist as pl,piano_tools::{self,NCmd}};
        use os_model::{Clip,ClipSource};
        let mut app=App::new(None);app.state.session.project=crate::locked::Locked::new(crate::app::test_project());
        let note=Note{position:120,length:48,..Note::step(0,0)};
        app.state.project.patterns[0].notes.push(note);
        app.state.project.patterns.push(Pattern{number:2,notes:vec![Note{channel:1,..note}],..Default::default()});
        let a=Clip::new(384,192,2,ClipSource::Pattern(1));
        let mut b=Clip::new(768,192,3,ClipSource::Pattern(2));
        b.pattern_speed=2.;b.window=Some((96.,480.));
        pl::arr_mut(&mut app.state).clips=vec![a,b];
        app.state.playlist.sel=vec![0,1];pl::run(&mut app,pl::Cmd::ClipSession(0));
        let rect=Rect::new(0.,0.,1500.,700.);
        let timeline=Geom::timeline(&app.state,rect);
        let x=timeline.x_of(780.);
        piano_tools::run(&mut app,NCmd::SessionPart(1,1));
        let editing=Geom::new(&app.state,rect);
        assert_eq!(app.state.pattern,2);assert_eq!(app.state.selected_channel,1);
        assert!((editing.tick_at(x)-120.).abs()<0.01);
        assert!((editing.x_of(120.)-x).abs()<0.01);
        assert!(editing.note_rect(&Note{position:0,length:12,..note}).is_none());
        piano_tools::run(&mut app,NCmd::EndSession);assert!(active_clip(&app.state).is_none());
    }

    #[test]
    fn new_notes_copy_controls_not_place_or_mute() {
        use super::*;
        let mut from = Note { velocity: 33, pan: 10, release: 90, mod_x: 200, mod_y: 7, fine_pitch: 130, repeat: 3, group: 0x05, ..Note::step(0, 480) };
        from.group |= Note::MUTED | Note::PORTA;
        from.flags |= Note::SLIDE;
        let mut to = Note { length: 48, key: 72, ..Note::step(1, 96) };
        copy_controls(&from, &mut to);
        assert_eq!((to.velocity, to.pan, to.release, to.mod_x, to.mod_y, to.fine_pitch, to.repeat), (33, 10, 90, 200, 7, 130, 3));
        assert_eq!(to.group, 0x05 | Note::PORTA, "the colour and the portamento switch come along, the mute does not");
        assert!(to.slide(), "a slide note's template makes slide notes");
        copy_controls(&Note::step(0, 0), &mut to);
        assert!(!to.slide() && !to.porta(), "a plain note's template makes plain notes");
        assert_eq!((to.position, to.length, to.key, to.channel), (96, 48, 72, 1));
    }

    #[test]
    fn lanes_map_values_and_centres() {
        let panel = Rect::new(0.0, 100.0, 10.0, 200.0);
        for lane in Lane::ALL.iter().copied().take(Lane::NOTE_LANES) {
            for v in [0u8, 1, 14, 64, 100, 120] {
                let v = v.min(lane.max() as u8);
                assert_eq!(lane.value_at(panel, lane.y_of(panel, v)), v, "{lane:?} {v}");
            }
            if let Some(c) = lane.center() {
                assert!((lane.y_of(panel, c) - 200.0).abs() < 1.0, "{lane:?} centre sits mid-panel");
            }
        }
        let mut n = Note::step(0, 0);
        Lane::Cutoff.set(&mut n, 77);
        assert_eq!((n.mod_x, Lane::Cutoff.get(&n)), (77, 77));
    }

    /// Repeat lane (spec: ui/piano-roll.md §7a): 15 values in 21 px steps of a 294 px panel, clamped at 14.
    #[test]
    fn repeat_lane_steps() {
        let panel = Rect::new(0.0, 621.0, 100.0, 294.0);
        assert_eq!(Lane::Repeat.value_at(panel, panel.bottom()), 0);
        assert_eq!(Lane::Repeat.value_at(panel, panel.bottom() - 21.0 * 6.0), 6);
        assert_eq!(Lane::Repeat.value_at(panel, panel.y - 40.0), 14);
        let mut n = Note::step(0, 0);
        Lane::Repeat.set(&mut n, 9);
        assert_eq!(n.repeat, 9);
    }

    /// Channel lanes (spec: ui/piano-roll.md §7b): linear value <-> height; volume bars start at the bottom.
    #[test]
    fn channel_lanes_map_values() {
        let panel = Rect::new(0.0, 621.0, 100.0, 294.0);
        for lane in [Lane::ChanVolume, Lane::ChanPan] {
            assert_eq!(lane.control_at(panel, panel.bottom(), 0), 0);
            assert_eq!(lane.control_at(panel, panel.y, 0), 12800);
            assert_eq!(lane.control_at(panel, panel.bottom() - 147.0, 0), 6400);
            assert!((lane.control_y(panel, 6400, 0) - 768.0).abs() < 0.6);
        }
        assert_eq!(Lane::ChanVolume.control_base(panel, 0), panel.bottom());
        assert!((Lane::ChanPan.control_base(panel, 0) - 768.0).abs() < 0.6);
        // Pitch: 1.64 cents per pixel around the window centre.
        assert_eq!(Lane::ChanPitch.control_at(panel, 768.0, 0), 0);
        let c = Lane::ChanPitch.control_at(panel, 768.0 - 100.0, 0);
        assert!((c - 164).abs() <= 1, "{c}");
        // Scrolled: the same height reads a different value; the zero line moves.
        assert_eq!(Lane::ChanPitch.control_at(panel, 768.0, 1365), 1365);
        let y0 = Lane::ChanPitch.control_base(panel, 1365);
        assert!(y0 > panel.bottom(), "zero line scrolled out of view: {y0}");
        assert!((Lane::ChanPitch.control_y(panel, 1365, 1365) - 768.0).abs() < 0.6);
        // Values are limited to the lane's ±4800 cents.
        assert_eq!(Lane::ChanPitch.control_at(panel, -100000.0, 0), PITCH_RANGE);
        assert_eq!(clamp_pitch_center(99999), PITCH_RANGE - 241);
        assert_eq!(clamp_pitch_center(-99999), -(PITCH_RANGE - 241));
        assert_eq!(Lane::ChanPitch.param(), Some(ControlPoint::PITCH));
    }

    /// Control points keep position order, replace the same position and target, erase by range, undo.
    #[test]
    fn control_points_edit_and_undo() {
        let mut a = app();
        let s = &mut a.state;
        snapshot(s);
        set_control(s, 0, ControlPoint::VOLUME, 48, 100);
        set_control(s, 0, ControlPoint::PAN, 24, 6400);
        set_control(s, 0, ControlPoint::VOLUME, 48, 200);
        assert_eq!(controls(s).len(), 2);
        assert_eq!(controls(s)[0].position, 24);
        assert_eq!(controls(s)[1].value, 200);
        assert_eq!(erase_controls(s, 0, ControlPoint::VOLUME, 0, 100), 1);
        assert_eq!(controls(s).len(), 1);
        assert!(undo(s));
        assert!(controls(s).is_empty());
    }

    use super::*;
    use crate::app::App;

    fn app() -> App {
        let mut a = App::new(None);
        a.state.selected_channel = 4;
        a
    }

    #[test]
    fn slice_shift_paste_mute() {
        let mut a = app();
        let s = &mut a.state;
        let i = add_note(s, 4, 0, 60);
        pattern_mut(s).notes[i].length = 96;
        assert_eq!(slice(s, 48), 1);
        let ns: Vec<(u32, u32)> = notes(s).iter().map(|n| (n.position, n.length)).collect();
        assert_eq!(ns, vec![(0, 48), (48, 48)]);
        assert!(shift(s, &[0, 1], 24, 12));
        assert_eq!((notes(s)[0].position, notes(s)[0].key), (24, 72));
        assert!(!shift(s, &[0], -48, 0), "would go before tick 0");
        let clip = notes(s).to_vec();
        paste(s, &clip, 384);
        assert_eq!(notes(s).len(), 4);
        assert_eq!(s.piano.selection(s.pattern, Some(4)).len(), 2);
        assert_eq!(notes(s)[2].position, 384);
        let mut n = notes(s)[0];
        n.set_muted(true);
        assert!(n.muted() && n.group == Note::MUTED);
        n.set_muted(false);
        assert_eq!(n.group, 0);
    }

    #[test]
    fn add_sort_select_undo() {
        let mut a = app();
        let s = &mut a.state;
        snapshot(s);
        let i = add_note(s, 4, 192, 72);
        assert_eq!(notes(s)[i].length, 48, "first note is PPQ/2 long");
        assert_eq!(notes(s)[i].velocity, 100);
        snapshot(s);
        let j = add_note(s, 4, 0, 60);
        s.piano.select(s.pattern, 4, vec![j]);
        finish_edit(s);
        assert_eq!(notes(s)[0].position, 0, "sorted by position");
        assert_eq!(s.piano.selection(s.pattern, Some(4)), vec![0], "selection follows the sort");
        assert!(undo(s));
        assert_eq!(notes(s).len(), 1);
        assert!(undo(s));
        assert!(notes(s).is_empty());
        assert!(!undo(s));
    }

    #[test]
    fn geometry_round_trips() {
        let a = app();
        let g = Geom::new(&a.state, Rect::new(282.0, 147.0, 1600.0, 700.0));
        for key in [0, 59, 60, 72, 131] {
            let y = g.y_of(key) + 8.0;
            assert_eq!(g.key_at(y), key);
        }
        assert_eq!(crate::piano_snap::place(&a.state, &g, g.tick_at(g.x_of(100.0)), false), 96);
        assert_eq!(key_name_check(60), "C5");
    }

    /// A new project's empty channels play the built-in tone, and the pattern ends on the bar.
    #[test]
    fn new_project_notes_are_audible() {
        let mut a = app();
        add_note(&mut a.state, 4, 0, 72);
        let mut lib = os_engine::SampleLibrary::new(None);
        let mut e = os_engine::Engine::new(&a.state.project, &mut lib, 48000, os_engine::PlayMode::Pattern(1));
        let mut buf = vec![0.0f32; 2 * 512];
        e.process(&mut buf);
        assert_eq!(e.sounding().collect::<Vec<_>>(), vec![(4, 72)], "the note is reported while it plays");
        let mut peak = buf.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        while !e.past_end() {
            e.process(&mut buf);
            peak = buf.iter().fold(peak, |m, v| m.max(v.abs()));
        }
        assert!(peak > 0.05, "peak {peak}");
        // One bar at 130 BPM (PPQ 96): 4 beats = 88615 frames at 48 kHz; blocks of 512.
        assert!(e.position().abs_diff(88_615) < 512, "loop point {}", e.position());
    }

    /// An edit swapped in mid-pattern is heard right away: notes ahead of the playhead play, notes
    /// behind it are not retriggered.
    #[test]
    fn live_edits_continue_at_position() {
        let mut a = app();
        let mut lib = os_engine::SampleLibrary::new(None);
        let mode = os_engine::PlayMode::Pattern(1);
        add_note(&mut a.state, 4, 0, 60);
        let mut old = os_engine::Engine::new(&a.state.project, &mut lib, 48000, mode);
        let mut buf = vec![0.0f32; 2 * 512];
        for _ in 0..40 {
            old.process(&mut buf); // ~0.43 s: past beat 1 (0.46 s at 130 BPM is beat 2)
        }
        let pos = old.position();
        add_note(&mut a.state, 4, 96, 72); // beat 2, ahead of the playhead
        let mut e = os_engine::Engine::new(&a.state.project, &mut lib, 48000, mode);
        e.continue_from(&mut old);
        assert_eq!(e.position(), pos);
        let mut keys = Vec::new();
        for _ in 0..20 {
            e.process(&mut buf);
            keys.extend(e.sounding().map(|(_, k)| k));
        }
        assert!(keys.contains(&72), "new note ahead plays");
        assert!(!keys.contains(&60), "old note is not retriggered");
    }

    fn peak(buf: &[f32]) -> f32 {
        buf.iter().fold(0.0f32, |m, v| m.max(v.abs()))
    }

    /// Pattern playback loops inside the engine, exactly on the bar line (no gap, no rebuild).
    #[test]
    fn pattern_loop_is_sample_accurate() {
        let mut a = app();
        add_note(&mut a.state, 4, 0, 60);
        let mut lib = os_engine::SampleLibrary::new(None);
        let mut e = os_engine::Engine::new(&a.state.project, &mut lib, 48000, os_engine::PlayMode::Pattern(1));
        e.set_looping(true);
        let mut buf = vec![0.0f32; 2 * 512];
        let mut retriggered = false;
        for i in 0..200 {
            e.process(&mut buf);
            // One bar at 130 BPM is 88615 frames: block 173 holds the loop point.
            if i == 173 {
                retriggered = e.sounding().any(|(_, k)| k == 60);
            }
        }
        assert!(!e.finished());
        assert_eq!(e.position(), 200 * 512 - 88_615, "wrapped on the exact frame");
        assert!(retriggered, "the first note plays again at the loop point");
    }

    /// Channel volume / mute and mixer fader edits reach a voice that is already ringing.
    #[test]
    fn mixer_and_channel_edits_reach_ringing_voices() {
        let mode = os_engine::PlayMode::Pattern(1);
        let mut lib = os_engine::SampleLibrary::new(None);
        let mut buf = vec![0.0f32; 2 * 512];
        for edit in 0..3 {
            let mut a = app();
            add_note(&mut a.state, 4, 0, 60);
            let mut old = os_engine::Engine::new(&a.state.project, &mut lib, 48000, mode);
            for _ in 0..4 {
                old.process(&mut buf);
            }
            assert!(peak(&buf) > 0.05, "pluck rings");
            let p = &mut a.state.project;
            match edit {
                0 => p.channels[4].volume = 0.0,
                1 => p.channels[4].enabled = false,
                _ => {
                    let t = p.channels[4].mixer_track;
                    p.mixer.iter_mut().find(|m| m.index == t).unwrap().volume = Some(0.0);
                }
            }
            let mut e = os_engine::Engine::new(&a.state.project, &mut lib, 48000, mode);
            e.continue_from(&mut old);
            // The rest of the tick already rendered, then the ramp down: a mixer gain moves at most 0.001 per sample at
            // 44.1 kHz (about 1000 samples from unity to silence; spec: audio/mixer.md "Gains ramp").
            for _ in 0..3 {
                e.process(&mut buf);
            }
            e.process(&mut buf);
            assert_eq!(peak(&buf), 0.0, "edit {edit} silences the ringing voice");
        }
    }

    /// A tempo change keeps the musical position: the tick goes on where it was, the frames continue, and the ticks
    /// after it follow the new tempo.
    #[test]
    fn tempo_change_keeps_tick() {
        let mut a = app();
        add_note(&mut a.state, 4, 0, 60);
        let mut lib = os_engine::SampleLibrary::new(None);
        let mode = os_engine::PlayMode::Pattern(1);
        a.state.project.tempo = Some(130.0);
        let mut old = os_engine::Engine::new(&a.state.project, &mut lib, 48000, mode);
        let mut buf = vec![0.0f32; 2 * 500];
        for _ in 0..10 {
            old.process(&mut buf);
        }
        let (tick, frame) = (old.tick_position(), old.position());
        a.state.project.tempo = Some(65.0);
        let mut e = os_engine::Engine::new(&a.state.project, &mut lib, 48000, mode);
        e.continue_from(&mut old);
        assert_eq!((e.tick_position(), e.position()), (tick, frame), "same tick, same frame");
        // Past the tick already rendered, ticks are 48000 * 60 / (65 * 96) = 461.5 frames long.
        e.process(&mut buf);
        let (t0, f0) = (e.tick_position(), e.position());
        let mut ten = vec![0.0f32; 2 * 4615];
        e.process(&mut ten);
        let per_tick = (e.position() - f0) as f64 / (e.tick_position() - t0);
        assert!((per_tick - 461.5).abs() < 1.0, "{per_tick} frames per tick");
    }

    /// Live notes ring until note off, then fade out within the release; the engine with no
    /// schedule stays idle (finished) until a note arrives.
    #[test]
    fn live_note_on_off() {
        let a = app();
        let mut lib = os_engine::SampleLibrary::new(None);
        let mut e = os_engine::Engine::new(&a.state.project, &mut lib, 48000, os_engine::PlayMode::Pattern(1));
        e.clear_schedule();
        assert!(e.finished());
        let mut buf = vec![0.0f32; 2 * 256];
        e.note_on(4, 60, 100);
        assert!(!e.finished());
        e.process(&mut buf);
        assert!(peak(&buf) > 0.01, "sounds in the first block");
        assert_eq!(e.sounding().collect::<Vec<_>>(), vec![(4, 60)]);
        for _ in 0..20 {
            e.process(&mut buf); // held: rings on
        }
        assert!(peak(&buf) > 0.001 && e.sounding().count() == 1, "held note rings");
        e.note_off(4, 60);
        assert_eq!(e.sounding().count(), 0);
        for _ in 0..5 {
            e.process(&mut buf); // the rest of the tick already rendered, the 15 ms fade (720 frames), a silent block
        }
        assert_eq!(peak(&buf), 0.0, "released");
        assert!(e.finished());
    }

    /// Typing keyboard: physical keys map to notes on the selected channel, light the keys, take the
    /// tool letters, shift octaves, and every note is released.
    #[test]
    fn typing_keyboard_keys() {
        use winit::keyboard::KeyCode;
        let mut a = app();
        // Test the enabled typing keyboard without assuming the user's startup preference.
        if !a.typing_on() { a.toggle_typing(); }
        assert!(a.typing_key(KeyCode::KeyZ, true, false, false));
        assert!(a.typing_key(KeyCode::KeyQ, true, false, false));
        assert!(a.typing_key(KeyCode::KeyQ, true, false, false), "repeat is taken, not replayed");
        assert_eq!(a.state.piano.typed, vec![(4, 48), (4, 60)]);
        assert!(a.typing_key(KeyCode::KeyZ, false, false, false));
        assert_eq!(a.state.piano.typed, vec![(4, 60)]);
        assert!(!a.typing_key(KeyCode::KeyP, true, true, false), "Ctrl+letter stays a shortcut");
        assert!(!a.typing_key(KeyCode::Space, true, false, false));
        assert!(a.typing_key(KeyCode::NumpadAdd, true, false, false));
        assert!(a.typing_key(KeyCode::KeyC, true, false, false));
        assert_eq!(a.state.piano.typed, vec![(4, 60), (4, 64)], "octave up: C is E5");
        a.toggle_typing();
        assert!(!a.typing_on());
        assert!(a.state.piano.typed.is_empty(), "switching off releases held notes");
        assert!(!a.typing_key(KeyCode::KeyZ, true, false, false), "letters are shortcuts again");
    }

    /// Mixer pan uses its live queue. Channel and master changes still flag the playing project.
    #[test]
    fn playback_edits_are_flagged() {
        use crate::knobs::KnobId;
        let mut a = app();
        a.state.piano.dirty = false;
        a.state.set_knob(KnobId::MixPan(1), 0.2);
        assert!(a.state.mixer.level_edits.contains(&1));
        assert!(!a.state.piano.dirty);
        for id in [KnobId::ChanVol(0), KnobId::ChanPan(0), KnobId::MasterVol, KnobId::MasterPitch] {
            a.state.piano.dirty = false;
            a.state.set_knob(id, 0.2);
            assert!(a.state.piano.dirty, "{id:?}");
        }
        a.state.piano.dirty = false;
        a.act(crate::app::Action::ChannelEnable(0));
        assert!(a.state.piano.dirty, "channel mute");
    }

    fn key_name_check(k: i32) -> String {
        crate::views::piano::key_name(k)
    }

    /// "Auto zoom in piano roll" (spec: ui/settings-choices.md "Miscellaneous"): opening the window zooms on the
    /// pattern (from bar 1, its length plus half a bar fills the grid) and on the channel's pitch range (centred, rows
    /// the tallest fitting it plus four spare rows, at most the default × 1.25); without notes, C5 is centred at the
    /// smallest rows. Off: the zoom stays.
    #[test]
    fn auto_zoom_in_piano_roll() {
        use super::*;
        use crate::app::{Action, App, Win};
        use crate::prefs::{set_check, AUTO_ZOOM_PIANO};
        for on in [false, true] {
            set_check(&AUTO_ZOOM_PIANO, on);
            let mut app = App::new(None);
            app.state.session.project = crate::locked::Locked::new(crate::app::test_project());
            app.state.selected_channel = 0;
            // A floating window: a grid about 300 px tall.
            let ws = &mut app.state.wins[Win::PianoRoll.slot().expect("a window")];
            (ws.maxed, ws.rect) = (false, Rect::new(300.0, 150.0, 1000.0, 560.0));
            // C4, D4 ... F#5 (19 keys), an eighth each from the second eighth on: they end in bar 2, a 2-bar pattern.
            let notes: Vec<Note> = (0..10u16).map(|k| Note { key: 48 + 2 * k, length: 48, ..Note::step(0, 48 * (u32::from(k) + 1)) }).collect();
            pattern_mut(&mut app.state).notes = notes;
            let open = |app: &mut App| {
                app.state.hide(Win::PianoRoll);
                app.tick();
                app.act(Action::ToggleWin(Win::PianoRoll));
                app.tick();
                let grid = crate::views::piano::grid_rect(&app.state);
                (grid, Geom::new(&app.state, grid))
            };
            let before = (app.state.piano.px_per_beat, app.state.piano.row_h);
            let (grid, g) = open(&mut app);
            if !on {
                assert_eq!((app.state.piano.px_per_beat, app.state.piano.row_h), before, "off: the zoom stays");
                continue;
            }
            let bar = app.state.project.bar_ticks() as f32;
            assert!((grid.w / g.ppt / bar - 2.5).abs() < 0.01, "2 bars + half a bar fill the grid: {}", grid.w / g.ppt / bar);
            assert_eq!(g.scroll_x, 0.0, "from bar 1");
            assert_eq!(g.row, (grid.h / 23.0).floor(), "19 keys + 4 spare rows in {} px", grid.h);
            assert!(g.row < 22.0);
            let mid = (g.y_of(66) + g.y_of(48) + g.row) / 2.0;
            assert!((mid - grid.cy()).abs() <= g.row, "the range is centred: {mid} in {grid:?}");
            // The grid opened is where the window paints it.
            if let Ok(mut c) = os_ui::Canvas::new(1920, 1080, 1.0) {
                app.paint(&mut c, None);
                assert_eq!(app.piano_grid, Some(grid));
            }
            // Short notes on few keys: the rows stop at the default × 1.25.
            pattern_mut(&mut app.state).notes.truncate(1);
            let (_, g) = open(&mut app);
            assert_eq!(g.row, (ROW * 1.25).floor());
            // No notes: C5 centred at the smallest rows.
            pattern_mut(&mut app.state).notes.clear();
            let (grid, g) = open(&mut app);
            assert_eq!(g.row, MIN_ROW);
            assert!((g.y_of(60) + g.row / 2.0 - grid.cy()).abs() <= g.row, "C5 centred");
        }
        set_check(&AUTO_ZOOM_PIANO, false);
    }
}

pub fn visible_key_list(s: &State) -> Vec<i32> {
    let scale_only = s.piano.harmony.scale_only && s.piano.harmony.shade && !crate::harmony::typed::active(s);
    (0..=TOP_KEY).rev().filter(|k| !scale_only || s.piano.harmony.allows(*k)).collect()
}

/// The grid's light rows from each tick on (spec: ui/piano-scale-highlighting.md §2, §6), as (tick, pitch classes with
/// bit `pc`), the first at tick 0: the Scale highlighting setting, then each key marker of the pattern from its tick.
/// With Note grid highlights off, every row is light.
pub fn highlight_spans(s: &State) -> Vec<(u32, u16)> {
    if !s.piano.highlights {
        return vec![(0, 0xFFF)];
    }
    scale_spans(s)
}

/// The scale's keys from each tick on, as [`highlight_spans`] whether Note grid highlights are on or not: what Snap
/// to scale snaps to (spec: ui/piano-scale-snap.md). Before the first key marker the setting shades (Lemon Studio's
/// choice: FL was not measured with a key marker after tick 0 alone).
pub fn scale_spans(s: &State) -> Vec<(u32, u16)> {
    let pat = s.session.project.pattern(s.pattern());
    let setting = s.session.project.scale_highlight.unwrap_or_default();
    let base = setting.light_keys().unwrap_or_else(|| automatic(pat.map_or(&[][..], |p| &p.notes)));
    let mut keys: Vec<(u32, u16)> = pat.map_or(&[][..], |p| &p.markers).iter().filter_map(|m| Some((m.position, m.light_keys()?))).collect();
    keys.sort_by_key(|&(at, _)| at);
    let mut v = vec![(0, base)];
    for (at, k) in keys {
        match v.last_mut() {
            Some(last) if last.0 == at => last.1 = k,
            _ => v.push((at, k)),
        }
    }
    v
}

/// Automatic's light rows for `notes` (spec: ui/piano-scale-highlighting.md §2): every row for none, else the scale
/// `os_model::detect_scale` finds (Lemon Studio's rule).
pub fn automatic(notes: &[Note]) -> u16 {
    let used = notes.iter().fold(0u16, |m, n| m | 1 << (n.key % 12));
    let first = notes.iter().min_by_key(|n| (n.position, n.key)).map_or(0, |n| (n.key % 12) as u8);
    os_model::detect_scale(used, first).map_or(0xFFF, |(i, root)| os_model::scale_keys(i, root))
}

/// The pitch class the keyboard's root labels sit on (spec: ui/piano-scale-highlighting.md §4).
pub fn label_root(s: &State) -> u8 {
    s.session.project.scale_highlight.unwrap_or_default().label_root()
}
