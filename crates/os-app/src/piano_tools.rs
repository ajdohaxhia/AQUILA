// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Piano-roll editing commands: quantize, legato, chop, glue, discard lengths, the Strum, Arpeggiate, Flam, Claw
//! machine, Limit, Flip, Scale levels, LFO, Quantize, Chop and Randomize dialogs, duplicate, mute, ghost channels, time markers, channel cycling and the
//! selection keys, with the Tools menu that lists them.
// spec: ui/piano-roll.md §3a, §10a, §11; ui/piano-keys.md

use os_model::Note;

use crate::app::{App, State};
use crate::piano;
use crate::playlist::{Cmd, Mark, PItem, Popup};

/// A piano-roll command (keyboard shortcut or Tools menu entry). Note values are `1/n` notes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NCmd {
    NoteColorMenu,NoteColor(u8),ApplyNoteColor,DrawSlide,DrawPorta,SelectedNoteType(u8),
    SessionPart(usize,u16),
    PartColor(usize, Option<os_model::Rgb>),
    CustomPartColor(usize),
    MidiWarp,
    EndSession,
    Layer(u16,u16,bool),
    MenuKey(&'static str,bool,bool,bool),
    Tool(piano::Tool),
    View(&'static str),
    KeyboardStyle(bool),
    KeyboardWidth(u16),
    PreviewHeight(u8),
    Zoom(f32),
    PlacePattern,
    Lane(usize),
    ControllerLane(u8),
    /// Move starts (and lengths unless `starts_only`) `strength` percent of the way to the snap grid.
    Quantize { strength: u8, starts_only: bool },
    Legato,
    /// Cut notes into snap-unit pieces from their own starts (Ctrl+U, spec: ui/piano-keys.md §4 rule 6; one-tick pieces
    /// without a unit, ui/piano-snap.md §6).
    QuickChop,
    /// Mute (true) or unmute the notes (Alt+M / Alt+Shift+M).
    Mute(bool),
    /// The window of a note's values, as a double click on it opens.
    Properties(usize),
    Glue,
    DiscardLengths,
    Duplicate,
    /// Open the Strum dialog (spec: ui/piano-strum.md).
    Strum,
    /// Open the Arpeggiate dialog (spec: ui/piano-arpeggiate.md).
    Arpeggiate,
    /// Open one of the tool window's dialogs (spec: ui/piano-flam.md, ui/piano-flip.md, ui/piano-level-scaling.md,
    /// ui/piano-limit.md, ui/piano-claw.md, ui/piano-lfo.md, ui/piano-quantize.md, ui/piano-chop.md,
    /// ui/piano-randomize.md).
    Dialog(crate::piano_dlg::Tool),
    Ghosts,
    /// Note grid highlights on or off (Alt+B, spec: ui/piano-scale-highlighting.md §1).
    Highlights,
    /// Scale highlighting ▸ opened as a menu of its own, and its root notes, which keep it open (§1).
    ScaleMenu,
    ScaleRoot(u8),
    /// A Scale highlighting mode: a place in `os_model::SCALES` or a `ScaleHighlight` constant (−1, −2, −3).
    Scale(i32),
    AddMarker,
    AddSignature,
    RenameMarker(u16, usize),
    DeleteMarker(u16, usize),
    MoveMarker(u16, usize, i8),
    PatternSignature,
    ProjectNumerator,
    /// The magnet button's menus (spec: ui/piano-snap.md): the snap setting, a stock length for new notes.
    Snap(crate::snap::EditorSnap),
    StockLength(crate::playlist::Snap),
    /// Make a channel rack row the piano roll's channel (the title's channel menu).
    Target(usize),
    ChannelMute,
    ChannelSolo,
    Transfer(usize, bool),
    /// The title's channel menu > Auto locate.
    AutoLocate,
    /// ▸ Group > Group (Shift+G) / Ungroup (Alt+G) (spec: ui/piano-note-groups.md §2).
    Group,
    Ungroup,
    /// S / O (typing keyboard off), or the colour tab's toggles: new notes are slide / portamento notes (spec:
    /// ui/piano-note-properties.md §5).
    NewSlide,
    NewPorta,
    /// Snap to scale (spec: ui/piano-scale-snap.md §1): "Snap PR notes to scale" (the toolbar button's left click),
    /// "Snap incoming MIDI" ▸ "Typing to piano keyboard".
    ScaleSnapNotes,
    ScaleSnapTyping,
    /// Snap incoming MIDI ▸ Snap all devices.
    ScaleSnapDevices,
    /// The stamp menu (spec: ui/piano-chord-stamp.md §1): a pick ((none) is Shift+N), "Only one".
    Stamp(crate::chord_stamp::Pick),
    /// ▸ View > Show chord name for selection (spec: ui/piano-chord-stamp.md §4).
    ChordName,
    StampOnlyOne,
}

fn item(label: &'static str, c: NCmd) -> PItem {
    PItem::new(label, Cmd::Piano(c))
}

/// The toolbar's Tools menu (§11).
fn all_menu(s: &State, x: f32, y: f32) -> Popup {
    use crate::piano_dlg::Tool;
    use NCmd::*;
    let items = vec![
        PItem::head("File"),
        PItem::new("Import MIDI file...", Cmd::MidiImport(true)),
        PItem::new("Export as MIDI file...", Cmd::MidiExport(true)),
        PItem::head("Edit"),
        item("Duplicate", Duplicate).key("Ctrl+B"),
        item("Glue", Glue).key("Ctrl+G"),
        item("Discard lengths", DiscardLengths).key("Shift+D"),
        PItem::sub("Group", vec![item("Group", Group).key("Shift+G"), item("Ungroup", Ungroup).key("Alt+G")]),
        PItem::head("Tools"),
        PItem::new("Chord workspace...",Cmd::Harmony(crate::harmony::HCmd::Open)).key("Alt+P"),
        PItem::new("Type chords...", Cmd::Harmony(crate::harmony::HCmd::TypeChords)),
        PItem::new("Key and scale...",Cmd::Harmony(crate::harmony::HCmd::Menu(10))),
        item("Quick quantize", Quantize { strength: 100, starts_only: false }).key("Ctrl+Q"),
        item("Quick quantize start times", Quantize { strength: 100, starts_only: true }).key("Shift+Q"),
        item("Quick quantize start times (50%)", Quantize { strength: 50, starts_only: true }),
        item("Quantize...", Dialog(Tool::Quantize)).key("Alt+Q"),
        item("Glue", Glue).key("Ctrl+G"),
        item("Quick legato", Legato).key("Ctrl+L"),
        item("Quick chop", QuickChop).key("Ctrl+U"),
        item("Chop...", Dialog(Tool::Chop)).key("Alt+U"),
        item("Strum...", Strum).key("Alt+S"),
        item("Arpeggiate...", Arpeggiate).key("Alt+A"),
        item("Flam...", Dialog(Tool::Flam)).key("Alt+F"),
        item("Claw machine...", Dialog(Tool::Claw)).key("Alt+W"),
        item("Limit...", Dialog(Tool::Limit)).key("Alt+K"),
        item("Flip...", Dialog(Tool::Flip)).key("Alt+Y"),
        item("Randomize...", Dialog(Tool::Randomize)).key("Alt+R"),
        item("Scale levels...", Dialog(Tool::Levels)).key("Alt+X"),
        item("LFO...", Dialog(Tool::Lfo)).key("Alt+O"),
        PItem::head("View"),
        item("Ghost channels", Ghosts).key("Alt+V").mark(Mark::Check(s.piano.ghosts)),
        item("Note grid highlights", Highlights).key("Alt+B").mark(Mark::Check(s.piano.highlights)),
        PItem { children: scale_items(s), ..item("Scale highlighting", ScaleMenu) },
        item("Show chord name for selection", ChordName).mark(Mark::Check(s.piano.chord_name)),
        item("Add time marker", AddMarker).key("Alt+T"),
    ];
    Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() }
}

/// Selected notes expose transfer directly in their context menu.
pub fn selected_menu(s:&State,x:f32,y:f32)->Popup {
    crate::menu_layout::Menu::PianoSelection.popup(default_selected_menu(s, x, y))
}

pub(crate) fn default_selected_menu(s:&State,x:f32,y:f32)->Popup {
    let mut menu=default_options_menu(s,x,y);
    menu.items.insert(0,crate::mpe::menu(s));
    if let Some(item)=menu.items.iter().find(|i|i.label=="Edit").and_then(|i|i.children.iter().find(|c|c.label=="Send Selected Notes To...")).cloned(){menu.items.insert(0,item);menu.items.insert(1,PItem::sep());}
    menu
}

/// The Piano Roll tool menu (T in Studio): every tool, the current one checked, with its shortcut.
pub fn tool_menu(s: &State, x: f32, y: f32) -> Popup {
    let rows = [
        (piano::Tool::Select, "Select (E)"), (piano::Tool::Draw, "Pencil (P)"),
        (piano::Tool::Paint, "Brush (B)"), (piano::Tool::Slice, "Slice (C)"),
        (piano::Tool::Delete, "Delete (D)"), (piano::Tool::Mute, "Mute (T)"),
        (piano::Tool::Zoom, "Zoom (Z)"), (piano::Tool::Playback, "Playback (Y)"),
        (piano::Tool::Stretch, "Stretch"),
    ];
    let items = rows.into_iter().map(|(tool, label)| {
        PItem::new(crate::playlist::studio_tool_labels(label, s.logic_keys()), Cmd::Piano(NCmd::Tool(tool)))
            .mark(if tool == piano::Tool::Stretch { Mark::Check(s.piano.stretch) } else { Mark::Radio(s.piano.tool == tool) })
    }).collect();
    Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() }
}

/// Organized options use the same commands as keyboard editing and the tool dialogs.
pub fn options_menu(s:&State,x:f32,y:f32)->Popup {
    crate::menu_layout::Menu::Piano.popup(default_options_menu(s, x, y))
}

pub(crate) fn default_options_menu(s:&State,x:f32,y:f32)->Popup {
    let all=all_menu(s,x,y).items;
    let group=|name:&str| {let a=all.iter().position(|i|i.label==name).unwrap()+1;let b=all[a..].iter().position(|i|i.head).map_or(all.len(),|i|a+i);all[a..b].to_vec()};
    let k=|label,key,ctrl,shift,alt,shortcut|item(label,NCmd::MenuKey(key,ctrl,shift,alt)).key(shortcut);
    let mut edit=vec![k("Undo","z",true,false,false,"Ctrl+Z"),k("Redo","z",true,true,false,"Ctrl+Shift+Z"),PItem::sep(),k("Cut","x",true,false,false,"Ctrl+X"),k("Copy","c",true,false,false,"Ctrl+C"),k("Paste","v",true,false,false,"Ctrl+V"),k("Delete","Delete",false,false,false,"Del")];
    edit.extend(group("Edit"));
    let destinations=|copy| s.project.channels.iter().enumerate().filter(|(i,c)|*i!=s.selected_channel && !matches!(c.kind,os_model::ChannelKind::Automation)).map(|(i,_)|PItem::new(channel_name(s,i),Cmd::Piano(NCmd::Transfer(i,copy)))).collect();
    edit.push(crate::mpe::menu(s));
    edit.push(PItem::sub("Send Selected Notes To...",vec![PItem::sub("Move to channel",destinations(false)),PItem::sub("Copy to channel",destinations(true))]));
    edit.extend([PItem::sep(),k("Shift left","Left",false,true,false,"Shift+Left"),k("Shift right","Right",false,true,false,"Shift+Right"),k("Transpose up","Up",false,true,false,"Shift+Up"),k("Transpose down","Down",false,true,false,"Shift+Down"),k("Octave up","Up",true,false,false,"Ctrl+Up"),k("Octave down","Down",true,false,false,"Ctrl+Down"),item("Mute",NCmd::Mute(true)).key("Alt+M"),item("Unmute",NCmd::Mute(false)).key("Alt+Shift+M")]);
    let check=|label,key,default|item(label,NCmd::View(key)).mark(Mark::Check(view_on(key,default)));
    edit.push(check("Resize notes from left edge", piano::LEFT_EDGE_RESIZE, false));
    edit.push(check("D duplicates notes (typing keyboard off)","piano_d_duplicate",true));
    let mut helpers=group("View");helpers.retain(|i|!matches!(i.cmd,Cmd::Piano(NCmd::AddMarker)));
    helpers.extend([PItem::new("Key, scale and highlighting...",Cmd::Harmony(crate::harmony::HCmd::Menu(10)))]);
    let mut view = vec![keyboard_width_menu(), PItem::sub("Keyboard style", vec![
        item("FL 11 style", NCmd::KeyboardStyle(true)).mark(Mark::Radio(classic_keyboard())),
        item("Piano-shaped", NCmd::KeyboardStyle(false)).mark(Mark::Radio(!classic_keyboard())),
    ]), item("Zoom in", NCmd::Zoom(1.)).key(zoom_shortcut(true)),
        item("Zoom out", NCmd::Zoom(-1.)).key(zoom_shortcut(false)),
        check("Mini piano roll preview", "piano_mini_preview", true)];
    if crate::clean_preview::design(s).is_some() {
        view.push(check("Pitch labels inside notes", crate::views::piano::PITCH_LABELS_VISIBILITY, false));
    }
    if crate::workspace_visibility::shown(PREVIEW_HEIGHT_VISIBILITY) {
        view.push(PItem::sub("Mini preview height", [(1, "Standard"), (2, "Double height"), (3, "Triple height")]
            .into_iter().map(|(height, label)| item(label, NCmd::PreviewHeight(height))
                .mark(Mark::Radio(preview_height() == height))).collect()));
    }
    let mut lanes: Vec<_> = piano::Lane::ALL.iter().enumerate()
        .filter(|(_, lane)| !lane.midi_cc() || crate::workspace_visibility::shown("visible_piano-midi-cc"))
        .map(|(i, lane)| item(lane.menu_name(), NCmd::Lane(i)).mark(Mark::Radio(s.piano.lane == *lane))).collect();
    let controllers = controller_items(s);
    if !controllers.is_empty() { lanes.push(PItem::sub("Other MIDI controllers", controllers)); }
    view.push(PItem::sub("Control lane", lanes));
    if crate::workspace_visibility::shown("visible_piano-midi-cc") {
        view.push(PItem::new("Always display point values", Cmd::Control(crate::playlist_controls::Control::Values))
            .mark(Mark::Check(crate::workspace_visibility::shown(crate::playlist_controls::VALUE_LABELS))));
    }
    let mut time_markers = vec![
        item("Add time marker", NCmd::AddMarker).key("Alt+T"),
        item("Add time signature change...", NCmd::AddSignature).key("Shift+Alt+T"),
        item("Set pattern time signature...", NCmd::PatternSignature),
        item("Project numerator...", NCmd::ProjectNumerator),
    ];
    if crate::workspace_visibility::shown(crate::piano_warp::VISIBILITY) {
        let warp = item("MIDI warp markers", NCmd::MidiWarp).mark(Mark::Check(crate::piano_warp::shown(s)));
        time_markers.push(if crate::piano_warp::available(s) { warp } else { warp.off() });
    }
    let items=vec![
        PItem::sub("File",group("File")),PItem::sub("Edit",edit),
        PItem::sub("Tools",group("Tools")),
        PItem::sub("Stamp",crate::harmony::menu(s,2,x,y).items),
        PItem::sub("Select",vec![k("Select all","a",true,false,false,"Ctrl+A"),k("Deselect","d",true,false,false,"Ctrl+D"),k("Invert selection","i",false,true,false,"Shift+I"),k("Select by color","c",false,true,false,"Shift+C"),k("Select random","r",false,true,false,"Shift+R")]),
        PItem::sub("Snap",crate::piano_snap::snap_menu(s,x,y).items),
        PItem::sub("Note length",crate::piano_snap::lengths_menu(x,y).items),
        item("Note color...",NCmd::NoteColorMenu),
        item("Slide / glide notes",NCmd::DrawSlide).mark(Mark::Check(s.piano.draw_slide)),
        item("Portamento notes",NCmd::DrawPorta).mark(Mark::Check(s.piano.draw_porta)),
        PItem::sub("Draw mode",[(piano::Tool::Draw,"Pencil","P"),(piano::Tool::Paint,"Brush","B"),(piano::Tool::Slice,"Slice","C"),(piano::Tool::Select,"Select","E"),(piano::Tool::Stretch,"Stretch",""),(piano::Tool::Delete,"Delete",if view_on("piano_d_duplicate",true){""}else{"D"}),(piano::Tool::Mute,"Mute","T"),(piano::Tool::Zoom,"Zoom","Z"),(piano::Tool::Playback,"Playback","Y")].into_iter().map(|(tool,label,key)|item(label,NCmd::Tool(tool)).key(match (s.logic_keys(), tool) { (true, piano::Tool::Draw) => "A", (true, piano::Tool::Paint) => "F", (true, piano::Tool::Slice) => "V", (true, piano::Tool::Mute) => "M", _ => key }).mark(if tool==piano::Tool::Stretch {Mark::Check(s.piano.stretch)}else{Mark::Radio(s.piano.tool==tool)})).collect()),
        PItem::sub("View", view),
        PItem::sub("Helpers",helpers),
        PItem::sub("Time markers", time_markers),
        PItem::sub("MIDI parts",if let Some(session)=s.piano.clip_session.as_ref().filter(|_|piano::active_clip(s).is_some()){
            let mut rows = vec![check("Show same-instrument notes as solid", crate::views::piano::SOLID_SHARED_NOTES, false), PItem::sep()];
            for i in 0..session.parts.len(){
                let Some(c)=session.clip(s,i) else{continue;};
                let os_model::ClipSource::Pattern(n)=c.source else{continue;};
                let Some(pattern)=s.project.pattern(n) else{continue;};
                for ch in pattern.notes.iter().map(|note|note.channel).collect::<std::collections::BTreeSet<_>>() {
                    if let Some(row)=s.project.channels.iter().position(|v|v.index==ch){
                        let label=format!("{} • Track {} • Tick {} • {}",crate::patterns::name_of(s,n),c.track+1,c.position,channel_name(s,row));
                        rows.push(PItem::new(label,Cmd::Piano(NCmd::SessionPart(i,ch))).mark(Mark::Radio(session.active==i && s.selected_channel==row)));
                    }
                }
            }
            if crate::workspace_visibility::shown(crate::views::piano::PART_STYLING_VISIBILITY) {
                rows.insert(1, part_colors_menu(s, session));
            }
            rows.push(item("Return to pattern editing",NCmd::EndSession));rows
        }else{s.project.patterns.iter().flat_map(|p|{
            let channels:std::collections::BTreeSet<_>=p.notes.iter().map(|n|n.channel).collect();
            channels.into_iter().filter_map(move |ch|{
                let row=s.project.channels.iter().position(|c|c.index==ch)?;
                Some(PItem::sub(format!("{} / {}",crate::patterns::name_of(s,p.number),channel_name(s,row)),vec![
                    item("Show notes",NCmd::Layer(p.number,ch,false)).mark(Mark::Check(s.piano.layers.contains(&(p.number,ch)))),
                    item("Edit this part",NCmd::Layer(p.number,ch,true)).mark(Mark::Radio(s.pattern==p.number && row==s.selected_channel))
                ]))
            })
        }).collect()}),
        PItem::sub("Target channel",target_menu(s,x,y).items),
    ];
    Popup{x,y,items,sub:None,scroll:[0;2],cascade:Vec::new()}
}
/// What the lane under the notes can show, as a menu of its own (the Studio skin's).
pub(crate) fn lane_menu(s: &State, x: f32, y: f32) -> Popup {
    let mut items = Vec::new();
    for (i, lane) in piano::Lane::ALL.iter().enumerate() {
        if i == 0 { items.push(PItem::head("Note properties")); }
        if i == piano::Lane::NOTE_LANES { items.push(PItem::head("Channel controls")); }
        if lane.visible() != *lane || (lane.midi_cc() && !crate::workspace_visibility::shown("visible_piano-midi-cc")) { continue; }
        items.push(item(lane.menu_name(), NCmd::Lane(i)).mark(Mark::Radio(s.piano.lane == *lane)));
    }
    let controllers = controller_items(s);
    if !controllers.is_empty() { items.push(PItem::sub("Other MIDI controllers", controllers)); }
    Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() }
}

fn controller_items(s: &State) -> Vec<PItem> {
    if !crate::workspace_visibility::shown("visible_piano-midi-cc") { return Vec::new(); }
    piano::controller_lanes(s).into_iter().map(|number| {
        let label = crate::midi_out_instrument::mapped_label(s, s.selected_channel, number)
            .unwrap_or_else(|| format!("CC{number}"));
        PItem::new(label, Cmd::Piano(NCmd::ControllerLane(number)))
            .mark(Mark::Radio(s.piano.lane == piano::Lane::MidiCc(number)))
    }).collect()
}

pub(crate) fn controller_popup(s: &State, x: f32, y: f32) -> Popup {
    Popup { x, y, items: controller_items(s), sub: None, scroll: [0; 2], cascade: Vec::new() }
}

pub const PREVIEW_HEIGHT_VISIBILITY: &str = "visible_piano-preview-height";
const PREVIEW_HEIGHT_PREF: &str = "piano_preview_height";

pub fn preview_height() -> u8 {
    crate::prefs::text(PREVIEW_HEIGHT_PREF).and_then(|v| v.parse::<u8>().ok()).unwrap_or(1).clamp(1, 3)
}

pub fn keyboard_width() -> u16 { crate::prefs::text("piano_keyboard_width").and_then(|v|v.parse::<u16>().ok()).unwrap_or(71).clamp(71,180) }
fn keyboard_width_menu() -> PItem {
    if !crate::workspace_visibility::shown("visible_piano-keyboard-width") { return PItem::sep(); }
    PItem::sub("Keyboard width",[(71,"Standard"),(100,"Wide"),(140,"Wider"),(180,"Maximum")].into_iter().map(|(w,label)|item(label,NCmd::KeyboardWidth(w)).mark(Mark::Radio(keyboard_width()==w))).collect())
}
pub fn classic_keyboard()->bool {classic_keyboard_in(crate::app::saved_design()==os_theme::Design::Lemon)}
/// Without a choice of the user's own the Studio skin shows real piano keys, the Console skin the classic rows.
pub fn classic_keyboard_in(studio:bool)->bool {match crate::prefs::text("piano_keyboard_style").as_deref() {Some("piano")=>false,Some(_)=>true,None=>!studio}}
fn part_colors_menu(s: &State, session: &piano::ClipSession) -> PItem {
    let channels: std::collections::BTreeSet<_> = (0..session.parts.len())
        .filter_map(|index| session.clip(s, index))
        .filter_map(|clip| match clip.source {
            os_model::ClipSource::Pattern(number) => s.project.pattern(number),
            _ => None,
        })
        .flat_map(|pattern| pattern.notes.iter().map(|note| note.channel)).collect();
    let rows = s.project.channels.iter().enumerate()
        .filter(|(_, channel)| channels.contains(&channel.index))
        .map(|(row, channel)| {
            let mut palette = vec![item("Default color", NCmd::PartColor(row, None))
                .mark(Mark::Radio(channel.rack.piano_part_color.is_none()))];
            palette.extend(piano::PART_COLORS.iter().map(|&(label, hex)| {
                let color = os_model::Rgb::new((hex >> 16) as u8, (hex >> 8) as u8, hex as u8);
                item(label, NCmd::PartColor(row, Some(color)))
                    .mark(Mark::Radio(channel.rack.piano_part_color == Some(color)))
            }));
            palette.push(item("Custom color...", NCmd::CustomPartColor(row)));
            PItem::sub(channel_name(s, row), palette)
        }).collect();
    PItem::sub("Part colors", rows)
}

pub(crate) fn set_part_color(s: &mut State, row: usize, color: Option<os_model::Rgb>) {
    let Some(channel) = s.project.channels.get(row) else { return };
    let current = channel.rack.piano_part_color;
    if current != color {
        crate::history::record(s, "Group Piano Roll instrument color", crate::history::Snap::PianoPartColor(row, current));
        s.project.channels[row].rack.piano_part_color = color;
    }
}

pub fn view_on(key:&str,default:bool)->bool {crate::prefs::text(key).map_or(default,|v|v=="1")}
pub fn tools_menu(s:&State,x:f32,y:f32)->Popup {
    crate::menu_layout::Menu::PianoTools.popup(default_tools_menu(s, x, y))
}

pub(crate) fn default_tools_menu(s:&State,x:f32,y:f32)->Popup {
    // Lemon's Tools menu gathers the Tools and View groups (scale highlighting, Note grid highlights).
    let all=all_menu(s,x,y).items;
    let group=|name:&str| {let a=all.iter().position(|i|i.label==name).unwrap()+1;let b=all[a..].iter().position(|i|i.head).map_or(all.len(),|i|a+i);all[a..b].to_vec()};
    let mut items=group("Tools");
    if s.studio {
        // What has a key of its own in the other skins' bars.
        use crate::piano_pitch::Command;
        items.splice(0..0,[
            PItem::new("Place pattern in the song",Cmd::Piano(NCmd::PlacePattern)).key("Ctrl+Shift+Enter"),
            PItem::new("Draw pitch curves",Cmd::PitchDraw(Command::Toggle)).mark(Mark::Check(s.pitch_draw.open)),
            PItem::new("Pitch Points",Cmd::PitchDraw(Command::OpenPoints)),
            PItem::sep(),
        ]);
    }
    items.extend(group("View"));
    Popup{x,y,items,sub:None,scroll:[0;2],cascade:Vec::new()}
}

/// The Snap to scale button's right-click menu (spec: ui/piano-scale-snap.md §1): the Scale highlighting popup.
pub fn scale_snap_menu(s: &State, x: f32, y: f32) -> Popup {
    Popup { x, y, items: scale_items(s), sub: None, scroll: [0; 2] , cascade: Vec::new()}
}

/// The Chord Stamp button's menu (spec: ui/piano-chord-stamp.md §1, §2): Only one, (none), the automatic chords (not
/// yet), "Melodic - chords" with Advanced ▸ (the chords file, FL's order), "Melodic - scales", then in the second
/// column the rest of the scales, "Percussions" and "Special" (not yet).
pub fn stamp_menu(s: &State, x: f32, y: f32) -> Popup {
    use crate::chord_stamp::{advanced_label, advanced_order, Pick, NAMED};
    let st = s.piano.stamp.unwrap_or_default();
    let pick =
        |p: Pick, label: &'static str| PItem::new(label, Cmd::Piano(NCmd::Stamp(p))).mark(Mark::Radio(st.pick == p));
    let adv = advanced_order();
    let split = adv.len().min(53);
    let mut advanced: Vec<PItem> = Vec::new();
    for (n, &k) in adv.iter().enumerate() {
        if n == split {
            advanced.push(PItem::col());
        }
        advanced.push(pick(Pick::Advanced(k), advanced_label(k)));
    }
    let mut items = vec![
        item("Only one", NCmd::StampOnlyOne).mark(Mark::Check(st.only_one)),
        PItem::sep(),
        pick(Pick::None, "(none)").key("Shift+N"),
        PItem::not_yet("Automatic chord (top down)"),
        PItem::not_yet("Automatic chord (bottom up)"),
        PItem::head("Melodic - chords"),
        PItem::sub("Advanced", advanced),
    ];
    items.extend(NAMED.iter().enumerate().map(|(i, (name, _))| pick(Pick::Named(i), name)));
    items.push(PItem::head("Melodic - scales"));
    for (i, (name, _)) in os_model::SCALES.iter().enumerate() {
        if i == 32 {
            items.push(PItem::col());
        }
        items.push(pick(Pick::Scale(i), name));
    }
    items.push(PItem::head("Percussions"));
    items.extend(crate::chord_stamp::PERCUSSIONS.iter().enumerate().map(|(i, (name, _))| pick(Pick::Perc(i), name)));
    items.extend([PItem::head("Special"), pick(Pick::SlideUp, "Slide up")]);
    Popup { x, y, items, sub: None, scroll: [0; 2] , cascade: Vec::new()}
}

/// Scale highlighting ▸ (spec: ui/piano-scale-highlighting.md §1): "Root note" with C … B, checked only while a scale
/// is chosen, then "Scale" with Default, Black notes, Automatic and the scale list.
pub fn scale_items(s: &State) -> Vec<PItem> {
    use os_model::ScaleHighlight as H;
    let h = s.session.project.scale_highlight.unwrap_or_default();
    let mut items = vec![PItem::head("Root note")];
    let root = |k: u8| Mark::Radio(h.is_scale() && h.label_root() == k);
    items.extend(os_model::NOTE_NAMES.iter().enumerate().map(|(k, n)| item(n, NCmd::ScaleRoot(k as u8)).mark(root(k as u8))));
    items.extend([PItem::col(), PItem::head("Scale")]);
    // Snap to scale's switches head the Scale column (spec: ui/piano-scale-snap.md §1).
    let m = s.piano.scale_snap;
    items.extend([
        item("Snap PR notes to scale", NCmd::ScaleSnapNotes).mark(Mark::Check(m.notes)),
        PItem::sub(
            "Snap incoming MIDI",
            vec![
                item("Snap all devices", NCmd::ScaleSnapDevices).mark(Mark::Check(m.midi_devices)),
                item("Typing to piano keyboard", NCmd::ScaleSnapTyping).mark(Mark::Check(m.midi_typing)),
            ],
        ),
        PItem::sep(),
    ]);
    let check = |m: i32| Mark::Radio(h.mode == m);
    items.extend([
        item("Default", NCmd::Scale(H::DEFAULT)).mark(check(H::DEFAULT)),
        item("Black notes", NCmd::Scale(H::BLACK_NOTES)).mark(check(H::BLACK_NOTES)),
        item("Automatic", NCmd::Scale(H::AUTOMATIC)).mark(check(H::AUTOMATIC)),
        PItem::sep(),
    ]);
    items.extend(os_model::SCALES.iter().enumerate().map(|(k, (n, _))| item(n, NCmd::Scale(k as i32)).mark(check(k as i32))));
    items
}

/// Scale highlighting ▸ as a menu of its own: opened from its item, or reopened where it was after a root note (`was`,
/// the menu clicked in), as the playlist's key marker list is.
pub fn scale_menu(app: &mut App, cmd: NCmd, was: Option<&Popup>) {
    if let NCmd::ScaleRoot(r) = cmd {
        let s = &mut app.state;
        s.piano.scale_root = r % 12;
        let h = s.session.project.scale_highlight.unwrap_or_default();
        if h.is_scale() {
            crate::edit::notes::put_scale_highlight(&mut s.session, os_model::ScaleHighlight { root: i32::from(r % 12), ..h });
            s.session.dirty = true;
        }
    }
    let (x, y) = match (was, cmd) {
        (Some(p), NCmd::ScaleRoot(_)) if p.sub.is_none() => (p.x, p.y),
        _ => app.mouse,
    };
    app.state.playlist.popup = Some(Popup { x, y, items: scale_items(&app.state), sub: None, scroll: [0; 2] , cascade: Vec::new()});
}

/// The keys a held key repeats in the piano roll (spec: ui/piano-keys.md §4 rule 1): Shift / Ctrl / Alt + arrows (not
/// Ctrl+Shift+Up / Down), PgUp / PgDn, Ctrl+B and Ctrl+V.
pub fn repeats(key: &winit::keyboard::Key, ctrl: bool, alt: bool, shift: bool) -> bool {
    use winit::keyboard::{Key, NamedKey};
    match key {
        Key::Named(NamedKey::ArrowUp | NamedKey::ArrowDown) => (shift || ctrl || alt) && !(ctrl && shift),
        Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowRight) => shift || ctrl || alt,
        Key::Named(NamedKey::PageUp | NamedKey::PageDown) => true,
        Key::Character(c) => ctrl && !alt && (c.eq_ignore_ascii_case("b") || c.eq_ignore_ascii_case("v")),
        _ => false,
    }
}

/// The piano roll's keyboard shortcuts (spec: ui/piano-roll.md §3a, §9, §10a, §11; ui/piano-keys.md). Returns true
/// when the key was taken. Called while the piano roll is shown and the playlist is not in front of it.
pub fn key(app: &mut App, key: &winit::keyboard::Key, ctrl: bool, alt: bool) -> bool {
    use winit::keyboard::{Key, NamedKey};
    if event_key(app, key, ctrl, alt) { return true; }
    let shift = app.shift;
    if ctrl && shift && !alt && matches!(key, Key::Named(NamedKey::Enter)) {
        app.state.message = run(app, NCmd::PlacePattern);
        return true;
    }
    if let Some(dir) = zoom_direction(key,ctrl,alt,shift) {
        return zoom_key(app,f32::from(dir));
    }
    let is = |c: &str, l: &str| c.eq_ignore_ascii_case(l);
    if alt&&!ctrl&&matches!(key,Key::Character(c) if is(c,"p")){crate::harmony::run(app,crate::harmony::HCmd::Open);return true;}
    let cmd = match key {
        Key::Character(c) if ctrl && is(c, "q") => NCmd::Quantize { strength: 100, starts_only: false },
        Key::Character(c) if shift && !ctrl && !alt && is(c, "q") => NCmd::Quantize { strength: 100, starts_only: true },
        Key::Character(c) if ctrl && !alt && is(c, "l") => NCmd::Legato,
        Key::Character(c) if ctrl && !alt && is(c, "u") => NCmd::QuickChop,
        Key::Character(c) if ctrl && !alt && is(c, "g") => NCmd::Glue,
        Key::Character(c) if ctrl && !alt && is(c, "b") => NCmd::Duplicate,
        Key::Character(c) if !ctrl && !alt && !shift && is(c,"d") && !app.typing_on() && view_on("piano_d_duplicate",true) => NCmd::Duplicate,
        Key::Character(c) if shift && !ctrl && !alt && is(c, "d") => NCmd::DiscardLengths,
        Key::Character(c) if alt && !ctrl && is(c, "m") => NCmd::Mute(!shift),
        Key::Character(c) if alt && !ctrl && is(c, "q") => NCmd::Dialog(crate::piano_dlg::Tool::Quantize),
        Key::Character(c) if alt && !ctrl && is(c, "u") => NCmd::Dialog(crate::piano_dlg::Tool::Chop),
        Key::Character(c) if alt && !ctrl && is(c, "s") => NCmd::Strum,
        Key::Character(c) if alt && !ctrl && is(c, "a") => NCmd::Arpeggiate,
        Key::Character(c) if alt && !ctrl && is(c, "f") => NCmd::Dialog(crate::piano_dlg::Tool::Flam),
        Key::Character(c) if alt && !ctrl && is(c, "w") => NCmd::Dialog(crate::piano_dlg::Tool::Claw),
        Key::Character(c) if alt && !ctrl && is(c, "k") => NCmd::Dialog(crate::piano_dlg::Tool::Limit),
        Key::Character(c) if alt && !ctrl && is(c, "y") => NCmd::Dialog(crate::piano_dlg::Tool::Flip),
        Key::Character(c) if alt && !ctrl && is(c, "x") => NCmd::Dialog(crate::piano_dlg::Tool::Levels),
        Key::Character(c) if alt && !ctrl && is(c, "o") => NCmd::Dialog(crate::piano_dlg::Tool::Lfo),
        Key::Character(c) if alt && !ctrl && is(c, "r") => NCmd::Dialog(crate::piano_dlg::Tool::Randomize),
        Key::Character(c) if alt && !ctrl && is(c, "v") => NCmd::Ghosts,
        Key::Character(c) if alt && !ctrl && !shift && is(c, "b") => NCmd::Highlights,
        Key::Character(c) if alt && !ctrl && !shift && is(c, "t") => NCmd::AddMarker,
        Key::Character(c) if shift && !ctrl && !alt && is(c, "g") => NCmd::Group,
        Key::Character(c) if alt && !ctrl && !shift && is(c, "g") => NCmd::Ungroup,
        Key::Character(c) if shift && !ctrl && !alt && is(c, "n") => NCmd::Stamp(crate::chord_stamp::Pick::None),
        Key::Character(c) if !ctrl && !alt && !shift && !app.typing_on() && is(c, "s") => NCmd::NewSlide,
        Key::Character(c) if !ctrl && !alt && !shift && !app.typing_on() && is(c, "o") => NCmd::NewPorta,
        Key::Character(c) if alt && !ctrl && shift && is(c, "t") => NCmd::AddSignature,
        Key::Character(c) if ctrl && !alt && is(c, "d") => {
            app.state.piano.clear_selection();
            app.invalidate();
            return true;
        }
        Key::Character(c) if ctrl && !alt && is(c, "x") => {
            let s = &mut app.state;
            let sel = s.piano.selection(s.pattern, piano::channel(s));
            if sel.is_empty() {
                return true;
            }
            let all = piano::notes(s);
            s.piano.clipboard = sel.iter().filter_map(|&i| all.get(i).copied()).collect();
            piano::snapshot(s);
            piano::delete(s, sel);
            app.invalidate();
            return true;
        }
        // Selection keys (spec: ui/piano-keys.md §4 rules 11, 12, 14).
        Key::Character(c) if shift && !ctrl && !alt && matches!(c.to_ascii_lowercase().as_str(), "i" | "r" | "m" | "c") => {
            return pick(app, &c.to_ascii_lowercase());
        }
        Key::Named(NamedKey::Enter) if ctrl && !alt && !shift => {
            span_to_range(&mut app.state);
            app.invalidate();
            return true;
        }
        // Channel cycling (§11): Ctrl+K and (typing keyboard off) G / K = previous / next channel, H / J = previous / next
        // channel with notes in the pattern; Shift+K / Shift+H = next channel / next with notes, also with the typing
        // keyboard on (spec: ui/piano-keys.md §4 rule 13). With the Logic Pro keyboard profile K and Shift+K belong to
        // the global metronome and count-in (Logic Pro's defaults), so channel cycling keeps G/H/J and Ctrl+K there.
        Key::Character(c) if ctrl && !alt && !shift && is(c, "k") => return cycle_channel(app, 1, false),
        Key::Character(c) if shift && !ctrl && !alt && is(c, "k") && !app.logic_keys() => return cycle_channel(app, 1, false),
        Key::Character(c) if shift && !ctrl && !alt && is(c, "h") => return cycle_channel(app, 1, true),
        Key::Character(c) if !ctrl && !alt && !shift && !app.typing_on()
            && !(app.logic_keys() && is(c, "k"))
            && matches!(c.to_ascii_lowercase().as_str(), "g" | "k" | "h" | "j") => {
            let l = c.to_ascii_lowercase();
            let dir = if l == "g" || l == "h" { -1 } else { 1 };
            return cycle_channel(app, dir, l == "h" || l == "j");
        }
        // On a Mac the Studio skin deletes the selected notes with it, and without any does nothing.
        Key::Named(NamedKey::Backspace) if !ctrl && !alt && crate::context::backspace_deletes(&app.state) => {
            if !app.state.piano.selection_ref(app.state.pattern, crate::piano::channel(&app.state)).is_empty() {
                app.key(&Key::Named(NamedKey::Delete), false, false);
            }
            return true;
        }
        // The global snap on / off (spec: ui/global-snap.md §1).
        Key::Named(NamedKey::Backspace) if !ctrl && !alt => {
            app.state.message = Some(crate::snap::toggle(&mut app.state));
            app.invalidate();
            return true;
        }
        _ => return false,
    };
    if let Some(m) = run(app, cmd) {
        app.state.message = Some(m);
    }
    app.invalidate();
    true
}

/// In a MIDI CC lane, copying a ruler selection captures notes and CC events together.
fn event_key(app: &mut App, key: &winit::keyboard::Key, ctrl: bool, alt: bool) -> bool {
    use winit::keyboard::{Key, NamedKey};
    let s=&mut app.state;
    let lane = s.piano.event_lane();
    if !s.piano.event_focus || !lane.is_channel() || alt { return false; }
    let command=match key {
        Key::Character(c) if ctrl => c.to_ascii_lowercase(),
        Key::Named(NamedKey::Delete) if !ctrl => "delete".into(),
        _ => return false,
    };
    if !matches!(command.as_str(), "a"|"c"|"x"|"v"|"delete") { return false; }
    let (Some(ch),Some(param))=(piano::channel(s),lane.param()) else { return true; };
    let range=s.piano.range.map(|(a,b)|(a.min(b),a.max(b)));
    let points:Vec<_>=piano::controls(s).iter().filter(|c|c.channel()==ch && piano::control_matches(c, param)
        && (command=="a" || range.is_none_or(|(a,b)|a<=c.position && c.position<b))).copied().collect();
    match command.as_str() {
        "a" => {
            if lane.midi_cc() {
                let last = piano::notes(s).iter().filter(|n| n.channel == ch)
                    .map(|n| n.position.saturating_add(piano::shown_len(s, n)))
                    .chain(points.iter().map(|c| c.position.saturating_add(1)))
                    .max().unwrap_or(0);
                let end = s.project.pattern_bar_end(s.pattern, last);
                piano::select_range(s, 0, end);
            } else {
                s.piano.clear_selection();
                if let (Some(a), Some(b)) = (points.iter().map(|c| c.position).min(), points.iter().map(|c| c.position).max()) {
                    s.piano.range = Some((a, b.saturating_add(1)));
                }
            }
        }
        "c"|"x" => {
            let copy_range = range.filter(|(start, end)| lane.midi_cc() && command == "c" && end > start);
            let notes: Vec<_> = copy_range.map_or_else(Vec::new, |(start, end)| {
                piano::notes(s).iter().copied()
                    .filter(|n| n.channel == ch && (start..end).contains(&n.position))
                    .collect()
            });
            s.message = Some(if notes.is_empty() {
                format!("Copied {} {} events", points.len(), lane.name())
            } else {
                format!("Copied {} notes and {} {} events", notes.len(), points.len(), lane.name())
            });
            if lane.event_curve() || !points.is_empty() {
                s.piano.event_clipboard = points.clone();
                s.piano.event_clipboard_notes = notes;
                s.piano.event_clipboard_range = copy_range;
            }
            if command=="x" && !points.is_empty() {
                piano::snapshot_as(s,"Cut piano roll events");
                piano::pattern_mut(s).controls.retain(|c|!points.contains(c));
            }
        }
        "delete" => {
            if !points.is_empty() {
                piano::snapshot_as(s,"Delete piano roll events");
                piano::pattern_mut(s).controls.retain(|c|!points.contains(c));
            }
        }
        "v" => {
            let clip = s.piano.event_clipboard.clone();
            if clip.first().is_some_and(|c| !piano::control_matches(c, param)) {
                s.message = Some("Choose the same channel control lane to paste its events".into());
            } else if let Some((origin, end)) = s.piano.event_clipboard_range {
                let notes = s.piano.event_clipboard_notes.clone();
                if !clip.is_empty() || !notes.is_empty() {
                    let at = if s.piano.marker_placed { s.piano.marker }
                        else { range.map_or(origin - piano::bar_start(s, origin), |(start, _)| start) };
                    piano::snapshot_as(s, "Paste piano roll selection");
                    if !notes.is_empty() {
                        piano::paste_notes(s, &notes, ch, origin, at);
                    }
                    for c in &clip {
                        piano::set_control_from(s, ch, param, at.saturating_add(c.position.saturating_sub(origin)), piano::control_value(c), Some(*c));
                    }
                    s.piano.range = Some((at, at.saturating_add(end.saturating_sub(origin))));
                }
            } else if let Some(first) = clip.iter().map(|c| c.position).min() {
                let at = if s.piano.marker_placed { s.piano.marker }
                    else { range.map_or(first - piano::bar_start(s, first), |(start, _)| start) };
                piano::snapshot_as(s, "Paste piano roll events");
                for c in &clip {
                    piano::set_control_from(s, ch, param, at.saturating_add(c.position - first), piano::control_value(c), Some(*c));
                }
                let end = clip.iter().map(|c| at.saturating_add(c.position - first).saturating_add(1)).max().unwrap_or(at);
                s.piano.range = Some((at, end));
            }
        }
        _=>{}
    }
    app.invalidate();
    true
}

pub(crate) fn zoom_direction(key:&winit::keyboard::Key,ctrl:bool,alt:bool,shift:bool) -> Option<i8> {
    use winit::keyboard::{Key,NamedKey};
    let dir = match key { Key::Named(NamedKey::PageUp) => 1, Key::Named(NamedKey::PageDown) => -1, _ => return None };
    let modifiers = match crate::prefs::index(&crate::prefs::PIANO_ZOOM_KEYS) {
        1 => (true,false,false), 2 => (false,true,false), 3 => (false,false,true), _ => (false,false,false),
    };
    ((ctrl,alt,shift) == modifiers).then_some(dir)
}

pub(crate) fn zoom_shortcut(inward: bool) -> &'static str {
    const KEYS: [[&str; 2]; 4] = [
        ["Page Up", "Page Down"], ["Ctrl+Page Up", "Ctrl+Page Down"],
        ["Alt+Page Up", "Alt+Page Down"], ["Shift+Page Up", "Shift+Page Down"],
    ];
    KEYS[crate::prefs::index(&crate::prefs::PIANO_ZOOM_KEYS)][usize::from(!inward)]
}

/// PgUp / PgDn: zoom time around the mouse when it is over the grid, else around the grid's left edge (§3a).
fn zoom_key(app: &mut App, notches: f32) -> bool {
    let Some(grid) = app.piano_grid else { return false };
    let g = piano::Geom::new(&app.state, grid);
    let x = if grid.contains(app.mouse.0, app.mouse.1) { app.mouse.0 } else { grid.x };
    let from = app.state.piano.px_per_beat;
    piano::zoom_time(&mut app.state, &g, x, from, notches);
    app.invalidate();
    true
}

/// Shift+I / R / M / C (spec: ui/piano-keys.md §4 rules 11 and 14): invert the selection among the channel's notes,
/// select one of them or about half of them at random, or the ones of the current colour (the colour group new notes
/// get, from the last note touched).
fn pick(app: &mut App, letter: &str) -> bool {
    let s = &mut app.state;
    let Some(ch) = piano::channel(s) else { return true };
    let sel = s.piano.selection(s.pattern, Some(ch));
    let all = piano::notes(s);
    let mine: Vec<usize> = (0..all.len()).filter(|&i| all[i].channel == ch).collect();
    let mut rng = s.piano.rng;
    let one = |rng: &mut u64| mine.get((next(rng) % mine.len().max(1) as u64) as usize).copied();
    let colour = |n: &Note| n.group & 0x0F; // the colour group: byte 19's low nibble
    let now = s.piano.last_controls.map_or(0, |n| colour(&n));
    let new: Vec<usize> = match letter {
        "i" => mine.iter().copied().filter(|i| !sel.contains(i)).collect(),
        "r" => one(&mut rng).into_iter().collect(),
        "m" => {
            let half: Vec<usize> = mine.iter().copied().filter(|_| next(&mut rng) & 1 == 1).collect();
            if half.is_empty() { one(&mut rng).into_iter().collect() } else { half }
        }
        _ => mine.iter().copied().filter(|&i| colour(&all[i]) == now).collect(),
    };
    s.piano.rng = rng;
    s.piano.select_notes(s.pattern, ch, new);
    app.invalidate();
    true
}

/// Ctrl+Enter (spec: ui/piano-keys.md §4 rule 12): the time selection becomes the selected notes' span (first start to
/// last end) and the play-start marker goes to its start; nothing selected: nothing.
pub fn span_to_range(s: &mut State) {
    let sel = s.piano.selection(s.pattern, piano::channel(s));
    let all = piano::notes(s);
    let picked: Vec<&Note> = sel.iter().filter_map(|&i| all.get(i)).collect();
    let (Some(a), Some(b)) = (picked.iter().map(|n| n.position).min(), picked.iter().map(|n| n.position + piano::shown_len(s, n)).max()) else { return };
    s.piano.range = Some((a, b));
    s.piano.marker = a;
}

/// Select the channel `dir` rows away, wrapping; `with_notes` skips channels without notes in the pattern (§11).
pub(crate) fn cycle_channel(app: &mut App, dir: i32, with_notes: bool) -> bool {
    let s = &mut app.state;
    let n = s.project.channels.len();
    if n == 0 {
        return true;
    }
    let mut row = s.selected_channel.min(n - 1);
    for _ in 0..n {
        row = (row as i32 + dir).rem_euclid(n as i32) as usize;
        if !with_notes || has_notes(s, row) {
            s.message = Some(target(s, row));
            break;
        }
    }
    app.invalidate();
    true
}

/// Whether a channel rack row has notes in the current pattern.
fn has_notes(s: &State, row: usize) -> bool {
    let ch = s.project.channels[row].index;
    piano::notes(s).iter().any(|nt| nt.channel == ch)
}

pub(crate) fn channel_name(s: &State, row: usize) -> String {
    s.project.channels[row].name.clone().unwrap_or_else(|| format!("Channel {}", row + 1))
}

/// Make `row` the piano roll's channel; the rack selects it. Returns the status message.
pub fn target(s: &mut State, row: usize) -> String {
    s.selected_channel = row;
    s.rack.select_only(row);
    s.piano.clear_selection();
    format!("Piano roll: {}", channel_name(s, row))
}

/// Every tick, with Auto locate on (spec: ui/piano-target-channel.md §2): when the current pattern changed, the first
/// rack channel with notes in the new pattern becomes the piano roll's channel; a pattern without notes changes
/// nothing. Returns whether it switched.
pub fn locate_tick(s: &mut State) -> bool {
    let pat = s.pattern();
    if s.piano.locate_seen == Some(pat) {
        return false;
    }
    let first = s.piano.locate_seen.is_none();
    s.piano.locate_seen = Some(pat);
    if !s.piano.auto_locate || first {
        return false;
    }
    let Some(row) = (0..s.session.project.channels.len()).find(|&r| has_notes(s, r)) else { return false };
    if row == s.selected_channel {
        return false;
    }
    s.message = Some(target(s, row));
    true
}

/// The title's channel menu (spec: ui/piano-target-channel.md §2, §5): the channels with notes in the pattern,
/// then one section per rack filter group and Unsorted; a ✓ marks the channels with notes.
pub fn target_menu(s: &State, x: f32, y: f32) -> Popup {
    let n = s.project.channels.len();
    let row_item = |row: usize| {
        let it = PItem::new(channel_name(s, row), Cmd::Piano(NCmd::Target(row)));
        if has_notes(s, row) { it.mark(Mark::Check(true)) } else { it }
    };
    let head = |name: String| PItem { label: name.into(), ..PItem::head("") };
    let mut items = vec![
        item("Mute channel",NCmd::ChannelMute).mark(Mark::Check(s.project.channels.get(s.selected_channel).is_some_and(|c|!c.enabled))),
        item("Solo channel",NCmd::ChannelSolo).mark(Mark::Check(crate::rack::solo_active(s, s.selected_channel))),
        PItem::head("Current pattern")];
    items.extend((0..n).filter(|&r| has_notes(s, r)).map(row_item));
    for g in &s.rack.groups {
        let rows: Vec<usize> = g.members.iter().copied().filter(|&r| r < n).collect();
        if !rows.is_empty() {
            items.push(head(g.name.clone()));
            items.extend(rows.into_iter().map(row_item));
        }
    }
    let unsorted: Vec<usize> = (0..n).filter(|r| !s.rack.groups.iter().any(|g| g.members.contains(r))).collect();
    if !unsorted.is_empty() {
        items.push(PItem::head("Unsorted"));
        items.extend(unsorted.into_iter().map(row_item));
    }
    items.push(PItem::sep());
    // In the pattern editor Auto locate has nothing to follow (a pattern is not a song): off.
    let auto = item("Auto locate", NCmd::AutoLocate).mark(Mark::Check(s.piano.auto_locate));
    items.push(if s.song_mode { auto } else { auto.off() });
    Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() }
}

/// Run a command; returns a status message.
pub fn run(app: &mut App, cmd: NCmd) -> Option<String> {
    // A root picked while the Scale highlighting menu is open keeps the menu where it was (the scale comes next).
    if !matches!(cmd, NCmd::ScaleRoot(_)) {
        app.state.playlist.popup = None;
    }
    if let NCmd::MenuKey(key,ctrl,shift,alt)=cmd {
        use winit::keyboard::{Key,NamedKey};
        let key=match key {"Delete"=>Key::Named(NamedKey::Delete),"Left"=>Key::Named(NamedKey::ArrowLeft),"Right"=>Key::Named(NamedKey::ArrowRight),"Up"=>Key::Named(NamedKey::ArrowUp),"Down"=>Key::Named(NamedKey::ArrowDown),v=>Key::Character(v.into())};
        let previous=(app.ctrl,app.shift,app.alt);app.shift=shift;
        app.key(&key,ctrl,alt);
        (app.ctrl,app.shift,app.alt)=previous;
        return None;
    }
    let s = &mut app.state;
    // Quick quantize, Discard lengths and Quick chop use the piano roll's snap (spec: ui/piano-snap.md §6,
    // ui/global-snap.md §3).
    let unit = crate::piano_snap::unit(s);
    let done = |changed: bool, what: &str| if changed { format!("Piano roll: {what}") } else { format!("Piano roll: {what}: nothing to change") };
    let msg = match cmd {
        NCmd::MidiWarp => {
            if crate::piano_warp::available(s) {
                s.piano.midi_warp = !s.piano.midi_warp;
                s.piano.warp_preview = None;
                app.invalidate();
            }
            return None;
        }
        NCmd::PartColor(row, color) => {
            set_part_color(s, row, color);
            app.invalidate();
            return None;
        }
        NCmd::CustomPartColor(row) => {
            if let Some(channel) = s.project.channels.get(row) {
                let palette = s.featured_palette().unwrap_or(&app.theme.colors);
                let color = piano::part_color_for_palette(palette, channel.index, channel.rack.piano_part_color);
                crate::patterns::open_piano_part_color(s, row, app.mouse, color);
                app.invalidate();
            }
            return None;
        }
        NCmd::MenuKey(..)=>unreachable!(),
        NCmd::Properties(i)=>{app.open_note_props(i);return None;},
        NCmd::NoteColorMenu=>{s.playlist.popup=Some(crate::piano_note_mode::menu(s,app.mouse.0,app.mouse.1));app.invalidate();return None;},
        NCmd::NoteColor(n)=>{crate::piano_note_mode::choose_color(s,n);app.invalidate();return None;},
        NCmd::ApplyNoteColor=>{crate::piano_note_mode::apply_selection(s,None);app.invalidate();return None;},
        NCmd::SelectedNoteType(n)=>{crate::piano_note_mode::apply_selection(s,Some(n));app.invalidate();return None;},
        NCmd::DrawSlide=>{s.piano.draw_slide=!s.piano.draw_slide;app.invalidate();return None;},
        NCmd::DrawPorta=>{s.piano.draw_porta=!s.piano.draw_porta;app.invalidate();return None;},
        NCmd::EndSession=>{s.piano.clip_session=None;s.piano.scroll_x=0.;s.piano.clear_selection();app.invalidate();return None;}
        NCmd::SessionPart(i,ch)=>{
            let clip=s.piano.clip_session.as_ref()?.clip(s,i)?;
            let os_model::ClipSource::Pattern(n)=clip.source else{return None;};
            let row=s.project.channels.iter().position(|c|c.index==ch)?;
            s.piano.clip_session.as_mut()?.active=i;
            crate::patterns::select(s,n);s.selected_channel=row;s.rack.select_only(row);s.piano.clear_selection();s.piano.dirty=true;
            app.invalidate();return None;
        }
        NCmd::Layer(p,ch,edit)=>{
            s.piano.clip_session=None;
            if edit {
                if let Some(row)=s.project.channels.iter().position(|c|c.index==ch){
                    if let Some(prev)=piano::channel(s){s.piano.layers.insert((s.pattern,prev));}
                    crate::patterns::select(s,p);s.selected_channel=row;s.rack.select_only(row);s.piano.select(p,ch,Vec::new());s.piano.layers.insert((p,ch));s.piano.dirty=true;
                }
            }else if !s.piano.layers.remove(&(p,ch)){s.piano.layers.insert((p,ch));}
            app.invalidate();return None;
        }
        NCmd::ChannelMute=>{let row=s.selected_channel;crate::rack::toggle_mute(s,row);return None;},
        NCmd::ChannelSolo=>{let row=s.selected_channel;crate::rack::solo(s,row);return None;},
        NCmd::Transfer(row,copy)=>return Some(transfer(s,row,copy)),
        NCmd::Tool(tool)=>{s.piano.choose_tool(tool);return None;},
        NCmd::PreviewHeight(height) => {
            crate::prefs::set_text(PREVIEW_HEIGHT_PREF, &height.clamp(1, 3).to_string());
            app.invalidate();
            return None;
        }
        NCmd::KeyboardWidth(width)=>{crate::prefs::set_text("piano_keyboard_width", &width.clamp(71,180).to_string());app.invalidate();return None;},
        NCmd::KeyboardStyle(classic)=>{crate::prefs::set_text("piano_keyboard_style",if classic{"classic"}else{"piano"});app.invalidate();return None;},
        NCmd::View(key) => {
            let default = crate::workspace_visibility::default_shown(key);
            crate::prefs::set_text(key, if view_on(key, default) { "0" } else { "1" });
            return None;
        }
        NCmd::Zoom(n)=>{zoom_key(app,n);return None;},
        NCmd::PlacePattern => return Some(crate::playlist::place_current_pattern(app)),
        NCmd::ControllerLane(number) => {
            if piano::controller_lanes(s).contains(&number) {
                s.piano.select_lane(piano::Lane::MidiCc(number));
                s.piano.event_focus = true;
            }
            return None;
        }
        NCmd::Lane(i)=>{s.piano.select_lane(piano::Lane::ALL[i.min(piano::Lane::ALL.len()-1)]);s.piano.event_focus=true;return None;},
        NCmd::Quantize { strength, starts_only } => {
            let k = f32::from(strength.min(100)) / 100.0;
            // Without a unit ((none), Events, Markers) nothing changes.
            let grid=crate::piano_snap::detail(s);
            let ch = unit.is_some_and(|u| apply(s, |_, ns| ns.into_iter().map(|mut n| {
                let Some(grid)=grid else{return quantize(n,u,k,starts_only)};
                let start=grid.snap(n.position.into(),false);
                let interpolate=|v:u32,to:u32|(v as f64+(to as f64-v as f64)*f64::from(k)).round() as u32;
                n.position=interpolate(n.position,start);
                if !starts_only && n.length>0{
                    let end=grid.snap(f64::from(start)+f64::from(n.length),false).max(grid.next(start));
                    n.length=interpolate(n.length,end-start).max(1);
                }
                n
            }).collect()));
            done(ch, if starts_only { "quantized start times" } else { "quantized" })
        }
        NCmd::Legato => {
            let end = piano::pattern_end(s);
            done(apply(s, |_, ns| legato(ns, end)), "legato")
        }
        NCmd::QuickChop => done(crate::mpe::chop(s,unit.unwrap_or(1)), "chopped"),
        NCmd::Mute(on) => {
            let f = |ns: Vec<Note>| ns.into_iter().map(|mut n| { n.set_muted(on); n }).collect();
            done(apply(s, |_, ns| f(ns)), if on { "muted" } else { "unmuted" })
        }
        NCmd::Glue => done(apply(s, |_, ns| glue(ns)), "glued"),
        NCmd::DiscardLengths => done(apply(s, |_, ns| ns.into_iter().map(|n| Note { length: unit.unwrap_or(0), ..n }).collect()), "discarded lengths"),
        NCmd::Duplicate => {
            duplicate(s);
            return None;
        }
        NCmd::Strum => {
            app.open_strum();
            return None;
        }
        NCmd::Arpeggiate => {
            app.open_arp();
            return None;
        }
        NCmd::Dialog(tool) => {
            app.open_piano_tool(tool);
            return None;
        }
        NCmd::Ghosts => {
            s.piano.ghosts = !s.piano.ghosts;
            format!("Ghost channels {}", if s.piano.ghosts { "on" } else { "off" })
        }
        NCmd::Highlights => {
            s.piano.highlights = !s.piano.highlights;
            return Some(format!("Note grid highlights {}", if s.piano.highlights { "on" } else { "off" }));
        }
        NCmd::ScaleMenu | NCmd::ScaleRoot(_) => {
            scale_menu(app, cmd, None);
            return None;
        }
        NCmd::Scale(mode) => {
            // A scale takes the root last used; the other modes keep root 0, as FL saves them (§5).
            let root = if (0..os_model::SCALES.len() as i32).contains(&mode) {
                let h = s.session.project.scale_highlight.unwrap_or_default();
                i32::from(if h.is_scale() { h.label_root() } else { s.piano.scale_root })
            } else {
                0
            };
            crate::edit::notes::put_scale_highlight(&mut s.session, os_model::ScaleHighlight { mode, root });
            format!("Scale highlighting: {}", scale_name(mode, root))
        }
        NCmd::PatternSignature => {
            app.edit_roll_signature();
            return None;
        }
        NCmd::AddSignature => {
            app.add_roll_signature();
            return None;
        }
        NCmd::RenameMarker(pattern, index) => {
            crate::playlist::start_edit(s, crate::playlist::EditTarget::PianoMarkerName(pattern, index), app.mouse);
            return None;
        }
        NCmd::DeleteMarker(pattern, index) => {
            change_marker(s, pattern, index, None);
            return None;
        }
        NCmd::MoveMarker(pattern, index, direction) => {
            if pattern == s.pattern
                && let Some(marker) = s.project.pattern(pattern).and_then(|p| p.markers.get(index))
            {
                let tick = marker.position;
                let bar = piano::bar_start(s, tick);
                let next_bar = |tick: u32| s.project.pattern_bar_end(pattern, tick.saturating_add(1));
                let destination = if direction < 0 {
                    if bar == 0 { return None; }
                    piano::bar_start(s, bar - 1)
                } else {
                    next_bar(tick)
                };
                let last = next_bar(destination).saturating_sub(1);
                let moved = destination.saturating_add(tick - bar).min(last);
                change_marker(s, pattern, index, Some(moved));
            }
            return None;
        }
        NCmd::ProjectNumerator => {
            app.edit_project_numerator();
            return None;
        }
        NCmd::AddMarker => {
            let tick = if app.transport.playing() && !app.transport.song() { app.transport.tick() as u32 } else { app.state.piano.marker };
            let pattern = app.state.pattern;
            crate::playlist::start_edit(
                &mut app.state,
                crate::playlist::EditTarget::NewPianoMarker(pattern, tick),
                app.mouse,
            );
            return None;
        }
        NCmd::Snap(p) => return Some(crate::piano_snap::set(s, p)),
        NCmd::StockLength(sn) => return Some(crate::piano_snap::set_length(s, sn)),
        NCmd::AutoLocate => {
            s.piano.auto_locate = !s.piano.auto_locate;
            s.piano.locate_seen = Some(s.pattern());
            return Some(format!("Auto locate {}", if s.piano.auto_locate { "on" } else { "off" }));
        }
        NCmd::Target(row) => {
            if row >= s.project.channels.len() {
                return None;
            }
            let m = target(s, row);
            app.invalidate();
            return Some(m);
        }
        NCmd::Group => {
            let n = crate::note_groups::group(s);
            return Some(if n > 0 {
                format!("Piano roll: grouped {n} notes")
            } else {
                "Piano roll: select two notes or more to group".into()
            });
        }
        NCmd::Ungroup => {
            let n = crate::note_groups::ungroup(s);
            return Some(if n > 0 {
                format!("Piano roll: ungrouped {n} notes")
            } else {
                "Piano roll: no grouped note selected".into()
            });
        }
        NCmd::ScaleSnapNotes => {
            s.piano.scale_snap.notes = !s.piano.scale_snap.notes;
            return Some(format!("Snap to scale {}", if s.piano.scale_snap.notes { "on" } else { "off" }));
        }
        NCmd::ScaleSnapDevices => {
            let on = &mut s.piano.scale_snap.midi_devices;
            *on = !*on;
            return Some(format!("Snap incoming MIDI (all devices) {}", if *on { "on" } else { "off" }));
        }
        NCmd::ScaleSnapTyping => {
            let on = &mut s.piano.scale_snap.midi_typing;
            *on = !*on;
            return Some(format!("Snap incoming MIDI (typing keyboard) {}", if *on { "on" } else { "off" }));
        }
        NCmd::Stamp(pick) => {
            let st = s.piano.stamp.get_or_insert_with(Default::default);
            st.pick = pick;
            if st.on() {
                s.piano.tool = piano::Tool::Draw;
            }
            return Some(match pick {
                crate::chord_stamp::Pick::None => "Stamp: (none)".into(),
                crate::chord_stamp::Pick::Named(i) => format!("Stamp: {}", crate::chord_stamp::NAMED[i].0),
                crate::chord_stamp::Pick::Advanced(k) => format!("Stamp: {}", crate::chord_stamp::advanced_label(k)),
                crate::chord_stamp::Pick::Scale(i) => format!("Stamp: {}", os_model::SCALES[i].0),
                crate::chord_stamp::Pick::Perc(i) => format!("Stamp: {}", crate::chord_stamp::PERCUSSIONS[i].0),
                crate::chord_stamp::Pick::SlideUp => "Stamp: Slide up".into(),
            });
        }
        NCmd::ChordName => {
            s.piano.chord_name = !s.piano.chord_name;
            return Some(format!("Show chord name for selection {}", if s.piano.chord_name { "on" } else { "off" }));
        }
        NCmd::StampOnlyOne => {
            let st = s.piano.stamp.get_or_insert_with(Default::default);
            st.only_one = !st.only_one;
            return Some(format!("Stamp: only one {}", if st.only_one { "on" } else { "off" }));
        }
        NCmd::NewSlide | NCmd::NewPorta => {
            let slide = cmd == NCmd::NewSlide;
            let on = piano::toggle_new_type(s, slide);
            return Some(format!(
                "Piano roll: new notes {} {}",
                if slide { "slide" } else { "portamento" },
                if on { "on" } else { "off" }
            ));
        }
    };
    s.piano.dirty = true;
    Some(msg)
}

/// A Scale highlighting mode as its menu names it, a scale with its root ("D Major (Ionian)").
pub fn scale_name(mode: i32, root: i32) -> String {
    match mode {
        -1 => "Default".into(),
        -2 => "Black notes".into(),
        -3 => "Automatic".into(),
        m => match usize::try_from(m).ok().and_then(|i| os_model::SCALES.get(i)) {
            Some((n, _)) => format!("{} {n}", os_model::NOTE_NAMES[root.rem_euclid(12) as usize]),
            None => "Black notes".into(),
        },
    }
}

/// The name a new time marker of `pattern` starts with.
pub fn marker_name(s: &State, pattern: u16) -> String {
    let count = s.project.pattern(pattern).map_or(0, |p| {
        p.markers.iter().filter(|m| m.kind == 0).count()
    });
    format!("Marker {}", count + 1)
}

/// Add time marker `name` to `pattern` at `tick` snapped down to a step (§10a). Saved with the pattern
/// (flp/events/patterns.md, metadata block), kept sorted by position.
pub fn add_marker(s: &mut State, pattern: u16, tick: u32, name: &str) {
    let step = u32::from(s.project.ppq.max(4)) / 4;
    let tick = tick - tick % step;
    crate::history::record(s, "Add piano roll marker", crate::history::Snap::pattern_slot(s, pattern));
    let markers = &mut crate::patterns::pat_mut(s, pattern).markers;
    let at = markers.partition_point(|m| m.position <= tick);
    markers.insert(at, os_model::TimeMarker::new(tick, name));
    s.piano.dirty = true;
}

fn change_marker(s: &mut State, pattern: u16, index: usize, position: Option<u32>) {
    let Some(marker) = s.project.pattern(pattern).and_then(|p| p.markers.get(index)) else { return };
    if marker.kind != 0 || position == Some(marker.position) {
        return;
    }
    let label = if position.is_some() { "Move piano roll marker" } else { "Delete piano roll marker" };
    crate::history::record(s, label, crate::history::Snap::pattern_slot(s, pattern));
    let markers = &mut crate::patterns::pat_mut(s, pattern).markers;
    let mut marker = markers.remove(index);
    if let Some(tick) = position {
        marker.position = tick;
        let at = markers.partition_point(|m| m.position <= tick);
        markers.insert(at, marker);
    }
    s.piano.dirty = true;
}

/// Ctrl+B (§9): copy the selection (or every note of the channel) right after its end. With a time selection (§10) the
/// copies move by the range's length instead, so the space before and after the notes inside it is kept, and the range
/// moves on over them (as in the playlist); an empty range only moves on.
pub fn duplicate(s: &mut State) {
    let range = s.piano.range.filter(|(a, b)| b > a);
    let idx = match range {
        Some(_) => s.piano.selection(s.pattern, piano::channel(s)),
        None => piano::targets(s),
    };
    let all = piano::notes(s);
    let clip: Vec<Note> = idx.iter().filter_map(|&i| all.get(i).copied()).collect();
    let start = clip.iter().map(|n| n.position).min();
    let end = clip.iter().map(|n| n.position + piano::shown_len(s, n)).max();
    if let Some((r0, r1)) = range {
        let span = r1 - r0;
        if let Some(a) = start {
            piano::paste(s, &clip, a + span);
        }
        s.piano.range = Some((r0 + span, r1 + span));
        s.piano.dirty = true;
    } else if let (Some(a), Some(b)) = (start, end) {
        piano::paste(s, &clip, b.max(a + 1));
        s.piano.dirty = true;
    }
}

/// Replace the target notes (the selection, or every note of the channel) with `f(state, targets)`, as one undo
/// step; a selection then holds the resulting notes. Returns false when nothing changed.
fn apply(s: &mut State, f: impl FnOnce(&State, Vec<Note>) -> Vec<Note>) -> bool {
    apply_as(s, f, Some("Piano roll edit"))
}

/// `apply`, its undo step named `step`; none for a tool's preview (spec: ui/piano-strum.md §1).
pub(crate) fn apply_as(s: &mut State, f: impl FnOnce(&State, Vec<Note>) -> Vec<Note>, step: Option<&'static str>) -> bool {
    let Some(ch) = piano::channel(s) else { return false };
    let idx = piano::targets(s);
    if idx.is_empty() {
        return false;
    }
    let had_sel = !s.piano.selection(s.pattern, Some(ch)).is_empty();
    let all = piano::notes(s);
    let picked: Vec<Note> = idx.iter().filter_map(|&i| all.get(i).copied()).collect();
    let out = f(s, picked.clone());
    if out == picked {
        return false;
    }
    if let Some(name) = step {
        piano::snapshot_as(s, name);
    }
    let p = piano::pattern_mut(s);
    let mut notes: Vec<Note> = p.notes.iter().enumerate().filter(|(i, _)| !idx.contains(i)).map(|(_, n)| *n).collect();
    let start = notes.len();
    notes.extend(out);
    let end = notes.len();
    p.notes = notes;
    if had_sel {
        s.piano.select_notes(s.pattern, ch, (start..end).collect());
    } else {
        s.piano.clear_notes_selection();
    }
    piano::finish_edit(s);
    s.piano.dirty = true;
    true
}

fn len_of(n: &Note, step: u32) -> u32 {
    if n.length == 0 { step } else { n.length }
}

/// Move the start `k` (0..=1) of the way to the nearest `step` line; unless `starts_only`, round the length to
/// whole steps the same way (at least one step).
pub fn quantize(mut n: Note, step: u32, k: f32, starts_only: bool) -> Note {
    let st = step as f32;
    let pos = n.position as f32;
    n.position = (pos + ((pos / st).round() * st - pos) * k).round().max(0.0) as u32;
    if !starts_only && n.length > 0 {
        let len = n.length as f32;
        let q = ((len / st).round() * st).max(st);
        n.length = (len + (q - len) * k).round().max(1.0) as u32;
    }
    n
}

/// Each note lasts until the next later start among `notes`, the last ones until `end` (the pattern's end); slide notes
/// keep their length and are no next start (spec: ui/piano-keys.md §4 rule 5).
pub fn legato(notes: Vec<Note>, end: u32) -> Vec<Note> {
    let mut starts: Vec<u32> = notes.iter().filter(|n| !n.slide()).map(|n| n.position).collect();
    starts.sort_unstable();
    starts.dedup();
    notes
        .into_iter()
        .map(|mut n| {
            let next = starts.iter().copied().find(|&t| t > n.position).unwrap_or(end);
            if !n.slide() && next > n.position {
                n.length = next - n.position;
            }
            n
        })
        .collect()
}

/// Cut every note into `size`-tick pieces counted from its own start, the last piece keeping what is left (spec:
/// ui/piano-keys.md §4 rule 6).
pub fn chop_from_start(notes: Vec<Note>, size: u32) -> Vec<Note> {
    let size = size.max(1);
    let mut out = Vec::new();
    for n in notes {
        let end = n.position + n.length;
        let mut at = n.position;
        while at + size < end {
            out.push(Note { position: at, length: size, ..n });
            at += size;
        }
        out.push(Note { position: at, length: end.max(at) - at, ..n });
    }
    out
}

/// Join notes of the same key that touch or overlap into one (the first note's properties).
pub fn glue(mut notes: Vec<Note>) -> Vec<Note> {
    notes.sort_by_key(|n| (n.key, n.position));
    let mut out: Vec<Note> = Vec::new();
    for n in notes {
        if let Some(last) = out.last_mut().filter(|l| l.key == n.key && l.length > 0 && n.position <= l.position + l.length) {
            let end = (last.position + last.length).max(n.position + n.length);
            last.length = end - last.position;
            continue;
        }
        out.push(n);
    }
    out
}

/// splitmix64: a small, good-enough generator for humanizing.
pub(crate) fn next(rng: &mut u64) -> u64 {
    *rng = rng.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *rng;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Auto locate (spec: ui/piano-target-channel.md §2): ticked, a change of pattern shows the first channel with
    /// notes in the new pattern; unticked, or in a pattern without notes, the channel stays.
    #[test]
    fn auto_locate_follows_the_pattern() {
        let mut app = App::new(None);
        let n = app.state.session.project.channels.len();
        assert!(n >= 3);
        let (p1, p2) = (app.state.pattern(), app.state.pattern() + 1);
        app.state.selected_channel = 0;
        assert!(!locate_tick(&mut app.state), "the first look only notes the pattern");
        app.state.set_pattern(p2);
        crate::edit::notes::pattern_mut(&mut app.state.session).notes.clear();
        let ch = app.state.session.project.channels[2].index;
        piano::add_note(&mut app.state, ch, 0, 60);
        assert!(!locate_tick(&mut app.state) && app.state.selected_channel == 0, "off: the channel stays");
        run(&mut app, NCmd::AutoLocate);
        assert!(app.state.piano.auto_locate && !locate_tick(&mut app.state), "ticking it moves nothing by itself");
        app.state.set_pattern(p1);
        crate::edit::notes::pattern_mut(&mut app.state.session).notes.clear();
        assert!(!locate_tick(&mut app.state), "a pattern without notes: the channel stays");
        app.state.set_pattern(p2);
        assert!(locate_tick(&mut app.state));
        assert_eq!(app.state.selected_channel, 2);
    }

    /// Scale highlighting ▸ (spec: ui/piano-scale-highlighting.md §1): a scale takes the root last picked, a root
    /// turns a chosen scale and keeps the menu open, the other modes keep root 0 and check no root.
    #[test]
    fn scale_highlighting_menu() {
        use crate::playlist::{run as menu_run, Cmd};
        use os_model::ScaleHighlight as H;
        let mut app = App::new(None);
        let radios = |app: &App| -> (Vec<String>, Vec<String>) {
            let items = scale_items(&app.state);
            let on = |it: &&PItem| matches!(it.mark, Mark::Radio(true));
            let col = items.iter().position(|i| i.col).unwrap();
            (items[..col].iter().filter(on).map(|i| i.label.to_string()).collect(), items[col..].iter().filter(on).map(|i| i.label.to_string()).collect())
        };
        assert_eq!(radios(&app), (vec![], vec!["Black notes".to_string()]), "a new project: Black notes, no root");
        let view = tools_menu(&app.state, 0.0, 0.0).items;
        let hl = view.iter().find(|i| i.label == "Note grid highlights").unwrap();
        assert_eq!((hl.key, hl.mark), ("Alt+B", Mark::Check(true)));
        assert!(view.iter().any(
            |i| i.label == "Scale highlighting" && i.children.len() == 1 + 12 + 2 + 3 + 4 + os_model::SCALES.len()
        ));
        // Snap to scale's switches head the Scale column (spec: ui/piano-scale-snap.md §1).
        let items = scale_items(&app.state);
        let col = items.iter().position(|i| i.col).unwrap();
        assert_eq!(
            (items[col + 2].label.as_ref(), items[col + 3].label.as_ref()),
            ("Snap PR notes to scale", "Snap incoming MIDI")
        );
        assert_eq!(
            items[col + 3].children.iter().map(|i| i.label.as_ref()).collect::<Vec<_>>(),
            ["Snap all devices", "Typing to piano keyboard"]
        );
        assert_eq!(items[col + 3].children[0].cmd, Cmd::Piano(NCmd::ScaleSnapDevices));

        // A root while Black notes is checked is kept for the next scale; the menu stays where it was.
        app.state.playlist.popup = Some(Popup { x: 40.0, y: 50.0, items: scale_items(&app.state), sub: None, scroll: [0; 2] , cascade: Vec::new()});
        menu_run(&mut app, Cmd::Piano(NCmd::ScaleRoot(2)));
        let p = app.state.playlist.popup.as_ref().expect("a root keeps the menu open");
        assert_eq!((p.x, p.y), (40.0, 50.0));
        assert_eq!(app.state.session.project.scale_highlight, None, "nothing chosen yet");
        menu_run(&mut app, Cmd::Piano(NCmd::Scale(0)));
        assert!(app.state.playlist.popup.is_none());
        assert_eq!(app.state.session.project.scale_highlight, Some(H { mode: 0, root: 2 }), "D Major");
        assert_eq!(radios(&app), (vec!["D".to_string()], vec!["Major (Ionian)".to_string()]));
        menu_run(&mut app, Cmd::Piano(NCmd::ScaleRoot(5)));
        assert_eq!(app.state.session.project.scale_highlight, Some(H { mode: 0, root: 5 }), "a root turns the scale");
        menu_run(&mut app, Cmd::Piano(NCmd::Scale(H::AUTOMATIC)));
        assert_eq!(app.state.session.project.scale_highlight, Some(H { mode: H::AUTOMATIC, root: 0 }));
        assert_eq!(radios(&app).0, Vec::<String>::new());
        assert!(app.state.session.dirty, "the setting is the project's");

        let m = run(&mut app, NCmd::Highlights);
        assert_eq!((app.state.piano.highlights, m.as_deref()), (false, Some("Note grid highlights off")));
        run(&mut app, NCmd::Highlights);
        assert!(app.state.piano.highlights);
    }

    /// The Chord Stamp menu (spec: ui/piano-chord-stamp.md §1, §2): FL's headings, the 13 named chords, Advanced ▸ with
    /// the 66 chords in two columns, the 37 scales; Shift+N picks (none).
    #[test]
    fn stamp_menu_as_fl() {
        use crate::chord_stamp::Pick;
        let mut app = App::new(None);
        let items = stamp_menu(&app.state, 0.0, 0.0).items;
        let heads: Vec<&str> = items.iter().filter(|i| i.head).map(|i| i.label.as_ref()).collect();
        assert_eq!(heads, ["Melodic - chords", "Melodic - scales", "Percussions", "Special"]);
        let adv = items.iter().find(|i| i.label == "Advanced").unwrap();
        assert_eq!(adv.children.iter().filter(|i| !i.col).count(), 66);
        assert_eq!(adv.children.iter().position(|i| i.col), Some(53));
        let picks =
            items.iter().filter(|i| matches!(i.cmd, Cmd::Piano(NCmd::Stamp(Pick::Named(_) | Pick::Scale(_))))).count();
        assert_eq!(picks, 13 + 37);
        run(&mut app, NCmd::Stamp(Pick::Scale(3)));
        assert!(app.state.piano.stamp.is_some_and(|s| s.on()));
        app.shift = true;
        assert!(key(&mut app, &winit::keyboard::Key::Character("N".into()), false, false));
        assert_eq!(app.state.piano.stamp.map(|s| s.pick), Some(Pick::None), "Shift+N");
    }

    pub fn note(pos: u32, len: u32, key: u16) -> Note {
        Note { length: len, key, ..Note::step(0, pos) }
    }

    fn spans(ns: &[Note]) -> Vec<(u32, u32, u16)> {
        ns.iter().map(|n| (n.position, n.length, n.key)).collect()
    }

    #[test]
    fn copied_chord_does_not_drag_an_existing_destination_group() {
        let mut app = App::new(None);
        let s = &mut app.state;
        s.session.project = crate::locked::Locked::new(crate::app::test_project());
        s.selected_channel = 0;
        let grouped = Note { unk14: 1, ..note(0, 96, 60) };
        piano::pattern_mut(s).notes = vec![
            grouped, Note { key: 64, ..grouped }, Note { channel: 1, position: 192, ..grouped },
        ];
        s.piano.select(s.pattern, 0, vec![0, 1]);
        transfer(s, 1, true);
        let dest: Vec<_> = piano::notes(s).iter().filter(|n| n.channel == 1).collect();
        assert_eq!(dest.len(), 3);
        assert_ne!(dest[0].unk14, dest[2].unk14);
        assert_eq!(dest[0].unk14, dest[1].unk14);
        assert_ne!(dest[0].unk14, 0);
    }

    #[test] fn batch2_channel_controls_and_transfer_preserve_notes_and_undo(){
        let mut a=App::new(None);a.state.session.project=crate::locked::Locked::new(crate::app::test_project());a.state.selected_channel=0;
        let mut n=note(37,93,64);n.velocity=81;n.pan=19;n.mod_x=55;n.fine_pitch=123;
        piano::pattern_mut(&mut a.state).notes=vec![n,note(200,24,67)];
        a.state.piano.select(a.state.pattern,0,vec![0]);
        let before=piano::notes(&a.state).to_vec();transfer(&mut a.state,1,true);
        assert!(piano::notes(&a.state).contains(&n));assert!(piano::notes(&a.state).contains(&Note{channel:1,..n}));
        crate::history::undo(&mut a.state);assert_eq!(piano::notes(&a.state),before);
        a.state.piano.select(a.state.pattern,0,vec![0]);transfer(&mut a.state,1,false);
        assert!(!piano::notes(&a.state).contains(&n));assert!(piano::notes(&a.state).contains(&Note{channel:1,..n}));
        crate::history::undo(&mut a.state);assert_eq!(piano::notes(&a.state),before);
        run(&mut a,NCmd::ChannelMute);assert!(!a.state.project.channels[0].enabled);assert!(a.state.piano.dirty);
        run(&mut a,NCmd::ChannelMute);assert!(a.state.project.channels[0].enabled);
        run(&mut a,NCmd::ChannelSolo);assert!(a.state.project.channels[0].enabled);assert!(a.state.project.channels[1..].iter().all(|c|!c.enabled));
        assert_eq!(piano::notes(&a.state),before);
    }
    #[test]
    fn quantize_moves_to_the_grid() {
        let n = quantize(note(30, 40, 60), 24, 1.0, false);
        assert_eq!((n.position, n.length), (24, 48));
        let n = quantize(note(30, 40, 60), 24, 1.0, true);
        assert_eq!((n.position, n.length), (24, 40), "start times only");
        let n = quantize(note(40, 10, 60), 24, 0.5, false);
        assert_eq!((n.position, n.length), (44, 17), "half way: 40 -> 48, 10 -> 24");
    }

    #[test]
    fn legato_chop_glue() {
        let l = legato(vec![note(0, 10, 60), note(0, 10, 64), note(48, 10, 62), note(96, 5, 60)], 384);
        assert_eq!(spans(&l), vec![(0, 48, 60), (0, 48, 64), (48, 48, 62), (96, 288, 60)], "the last note: to the pattern's end");
        // Ctrl+U counts from each note's start (FL 26: F5 581+30 -> 581+24, 605+6; D6 520+72 -> three of 24).
        let c = chop_from_start(vec![note(581, 30, 65), note(520, 72, 74), note(0, 24, 62), note(48, 0, 60)], 24);
        assert_eq!(spans(&c), vec![(581, 24, 65), (605, 6, 65), (520, 24, 74), (544, 24, 74), (568, 24, 74), (0, 24, 62), (48, 0, 60)]);
        let g = glue(vec![note(24, 24, 60), note(0, 24, 60), note(60, 10, 60), note(48, 10, 62)]);
        assert_eq!(spans(&g), vec![(0, 48, 60), (60, 10, 60), (48, 10, 62)]);
    }

    /// Ctrl+L as FL 26 does it (spec: ui/piano-keys.md §2 "Editing"): slide notes stay and are no next start; the
    /// last notes last until the pattern's end.
    #[test]
    fn legato_skips_slides_and_ends_at_the_pattern_end() {
        let mut slide = note(96, 24, 64);
        slide.set_slide(true);
        let l = legato(vec![note(0, 96, 60), slide, note(384, 48, 72), note(800, 48, 60)], 1152);
        assert_eq!(spans(&l), vec![(0, 384, 60), (96, 24, 64), (384, 416, 72), (800, 352, 60)]);
    }
    #[test]
    fn imported_controller_lane_edits_only_its_own_midi_events() {
        use os_model::ControlPoint;
        let mut app = App::new(None);
        *app.state.project = crate::app::test_project();
        app.state.selected_channel = 0;
        let ch = piano::channel(&app.state).unwrap();
        let untouched = ControlPoint::performance(24, ch, [0xb2, 75, 38]);
        let original = ControlPoint::performance(24, ch, [0xb2, 74, 62]);
        let pitch = ControlPoint::performance(24, ch, [0xe2, 0, 64]);
        piano::pattern_mut(&mut app.state).controls = vec![untouched, original, pitch];
        assert_eq!(piano::controller_lanes(&app.state), [74, 75]);
        let popup = controller_popup(&app.state, 0., 0.);
        assert_eq!(popup.items.iter().map(|item| item.label.as_ref()).collect::<Vec<_>>(), ["CC74", "CC75"]);
        run(&mut app, NCmd::ControllerLane(74));
        let lane = app.state.piano.lane;
        assert_eq!(lane, piano::Lane::MidiCc(74));
        let param = lane.param().unwrap();
        piano::snapshot(&mut app.state);
        piano::set_control(&mut app.state, ch, param, 24, 97);
        let changed = ControlPoint::performance(24, ch, [0xb2, 74, 97]);
        assert_eq!(piano::controls(&app.state), [untouched, changed, pitch]);
        let file = os_flp::project::create(&app.state.project).unwrap();
        let reloaded = os_flp::project::load(&file).unwrap();
        assert!(reloaded.pattern(app.state.pattern).unwrap().controls.contains(&changed));
        crate::history::undo(&mut app.state).unwrap();
        assert_eq!(piano::controls(&app.state), [untouched, original, pitch]);
        crate::history::redo(&mut app.state).unwrap();
        assert_eq!(piano::erase_controls(&mut app.state, ch, param, 24, 24), 1);
        assert_eq!(piano::controls(&app.state), [untouched, pitch]);
    }

    #[test]
    fn pitch_bend_lane_keeps_14_bit_values_channels_and_cc1_across_edits() {
        use os_model::ControlPoint as C;
        use winit::keyboard::Key;

        let mut app = App::new(None);
        *app.state.project = crate::app::test_project();
        app.state.z = vec![crate::app::Win::PianoRoll];
        let lane = piano::Lane::PitchBend;
        run(&mut app, NCmd::Lane(piano::Lane::ALL.iter().position(|&l| l == lane).unwrap()));
        assert_eq!(app.state.piano.lane, lane);
        let param = lane.param().unwrap();
        let ch = piano::channel(&app.state).unwrap();
        let bend = C::performance(15, ch, [0xe3, 37, 76]);
        let second = C::performance(15, ch, [0xe7, 0, 64]);
        let cc1 = C::performance(15, ch, [0xb3, 1, 62]);
        piano::pattern_mut(&mut app.state).controls = vec![bend, second, cc1];
        assert_eq!(piano::control_value(&bend), 9765);
        let panel = os_ui::Rect::new(0., 0., 100., 128.);
        assert_eq!(lane.control_at(panel, panel.cy(), 0), 8192);
        assert_eq!(lane.control_at(panel, panel.y, 0), 16383);
        assert_eq!(lane.control_at(panel, panel.bottom(), 0), 0);
        piano::set_control_from(&mut app.state, ch, param, 15, 1234, Some(bend));
        let changed = C::performance(15, ch, [0xe3, 82, 9]);
        assert_eq!(piano::controls(&app.state), [changed, second, cc1]);

        app.state.piano.range = Some((15, 16));
        app.key(&Key::Character("c".into()), true, false);
        app.state.piano.marker = 120;
        app.state.piano.marker_placed = true;
        app.key(&Key::Character("v".into()), true, false);
        let copy = C::performance(120, ch, [0xe3, 82, 9]);
        let copy2 = C::performance(120, ch, [0xe7, 0, 64]);
        assert_eq!(piano::controls(&app.state), [changed, second, cc1, copy, copy2]);
        crate::history::undo(&mut app.state).unwrap();
        assert_eq!(piano::controls(&app.state), [changed, second, cc1]);
        crate::history::redo(&mut app.state).unwrap();

        let file = os_flp::project::create(&app.state.project).unwrap().to_bytes().unwrap();
        let back = os_flp::project::load(&os_flp::FlpFile::parse(&file).unwrap()).unwrap();
        assert_eq!(back.pattern(app.state.pattern).unwrap().controls, piano::controls(&app.state));
        assert_eq!(piano::erase_controls(&mut app.state, ch, param, 15, 120), 4);
        assert_eq!(piano::controls(&app.state), [cc1]);
    }

    #[test]
    fn piano_cc_range_copies_notes_and_silence_and_pastes_in_one_undo() {
        use os_model::ControlPoint as C;
        use winit::keyboard::Key;

        let mut app = App::new(None);
        *app.state.project = crate::app::test_project();
        app.state.z = vec![crate::app::Win::PianoRoll];
        app.state.piano.lane = piano::Lane::Modulation;
        app.state.piano.event_focus = true;
        let param = piano::Lane::Modulation.param().unwrap();
        let other_param = piano::Lane::Breath.param().unwrap();
        let bar = app.state.project.bar_ticks();
        let source_note = Note { length: 42, velocity: 62, ..Note::step(0, 24) };
        let notes = vec![source_note, Note::step(1, 2 * bar)];
        let controls = vec![C::new(72, 0, param, C::RAMP | 32), C::new(96, 0, other_param, 40), C::new(120, 1, param, 10)];
        let pattern = piano::pattern_mut(&mut app.state);
        pattern.notes = notes.clone();
        pattern.controls = controls.clone();
        let press = |app: &mut App, key: &str| app.key(&Key::Character(key.into()), true, false);

        press(&mut app, "a");
        assert_eq!(app.state.piano.range, Some((0, bar)));
        assert_eq!(app.state.piano.selection(app.state.pattern, Some(0)), vec![0]);
        press(&mut app, "c");
        app.state.piano.marker = bar;
        app.state.piano.marker_placed = true;
        press(&mut app, "v");
        assert_eq!(app.state.piano.range, Some((bar, bar * 2)));
        let copied_note = Note { position: bar + 24, ..source_note };
        let copied_point = C::new(bar + 72, 0, param, C::RAMP | 32);
        assert!(piano::notes(&app.state).contains(&copied_note));
        assert!(piano::controls(&app.state).contains(&copied_point));
        assert_eq!(piano::notes(&app.state).len(), 3);
        assert_eq!(piano::controls(&app.state).len(), 4);
        crate::history::undo(&mut app.state).unwrap();
        assert_eq!(piano::notes(&app.state), notes);
        assert_eq!(piano::controls(&app.state), controls);
        crate::history::redo(&mut app.state).unwrap();
        assert!(piano::notes(&app.state).contains(&copied_note));
        assert!(piano::controls(&app.state).contains(&copied_point));

        let saved = os_flp::project::create(&app.state.project).unwrap().to_bytes().unwrap();
        let reopened = os_flp::project::load(&os_flp::FlpFile::parse(&saved).unwrap()).unwrap();
        let pattern = reopened.pattern(app.state.pattern).unwrap();
        assert!(pattern.notes.iter().any(|n| (n.position, n.key, n.channel) == (copied_note.position, copied_note.key, copied_note.channel)));
        assert!(pattern.controls.contains(&copied_point));

        app.state.piano.range = Some((12, 144));
        press(&mut app, "c");
        piano::rescale(&mut app.state, 96, 192);
        assert_eq!(app.state.piano.event_clipboard_range, Some((24, 288)));
        assert_eq!(app.state.piano.event_clipboard_notes[0].position, 48);
        assert_eq!(app.state.piano.event_clipboard[0].position, 144);
    }

    #[test]
    fn piano_channel_event_clipboard_isolated_undo_and_ppq() {
        use winit::keyboard::{Key,NamedKey};
        use os_model::ControlPoint as C;
        let mut a=App::new(None);a.state.session.project=crate::locked::Locked::new(crate::app::test_project());
        a.state.z=vec![crate::app::Win::PianoRoll];
        a.state.piano.event_focus=true;a.state.piano.lane=piano::Lane::ChanVolume;
        let notes=vec![Note::step(0,0),Note::step(1,0)];
        piano::pattern_mut(&mut a.state).notes=notes.clone();
        let original=vec![C::new(12,0,C::VOLUME,1000),C::new(36,0,C::VOLUME,8000),C::new(36,0,C::PAN,7000),C::new(12,1,C::VOLUME,9000)];
        piano::pattern_mut(&mut a.state).controls=original.clone();
        a.state.piano.range=Some((0,24));
        a.key(&Key::Character("c".into()),true,false);
        assert_eq!(a.state.piano.event_clipboard,vec![original[0]]);
        a.state.piano.marker=96;a.state.piano.marker_placed=true;
        a.key(&Key::Character("v".into()),true,false);
        assert!(piano::controls(&a.state).contains(&C::new(96,0,C::VOLUME,1000)));
        assert_eq!(piano::notes(&a.state),notes);
        crate::history::undo(&mut a.state);assert_eq!(piano::controls(&a.state),original);
        a.state.piano.range=Some((0,24));
        a.key(&Key::Character("x".into()),true,false);
        assert_eq!(piano::controls(&a.state).len(),3);
        crate::history::undo(&mut a.state);assert_eq!(piano::controls(&a.state),original);
        a.key(&Key::Character("a".into()),true,false);
        a.key(&Key::Named(NamedKey::Delete),false,false);
        assert_eq!(piano::controls(&a.state),&original[2..]);
        assert_eq!(piano::notes(&a.state),notes);
        crate::history::undo(&mut a.state);
        piano::rescale(&mut a.state,96,192);
        assert_eq!(a.state.piano.event_clipboard[0].position,24);
        // A note-grid focus still copies all note properties unchanged.
        a.state.piano.event_focus=false;
        let p=piano::pattern_mut(&mut a.state);p.notes[0].velocity=23;p.notes[0].pan=99;p.notes[0].fine_pitch=88;p.notes[0].mod_x=17;
        a.state.piano.select(1,0,vec![0]);
        a.key(&Key::Character("c".into()),true,false);
        assert_eq!(a.state.piano.clipboard,vec![piano::notes(&a.state)[0]]);
    }

}

/// Transfer only explicitly selected notes in the same pattern, preserving their complete records.
fn transfer(s:&mut State,row:usize,copy:bool)->String {
    let Some(source)=piano::channel(s) else{return "No source channel".into()};
    let Some(dest)=s.project.channels.get(row).filter(|c|c.index!=source && !matches!(c.kind,os_model::ChannelKind::Automation)).map(|c|c.index) else{return "Choose another instrument channel".into()};
    let selected=s.piano.selection(s.pattern,Some(source)).clone();
    let notes=piano::notes(s);
    let indices:Vec<usize>=selected.into_iter().filter(|&i|notes.get(i).is_some_and(|n|n.channel==source)).collect();
    if indices.is_empty(){return "Select notes to send first".into();}
    let picked:Vec<Note>=indices.iter().map(|&i|Note{channel:dest,..notes[i]}).collect();
    let count=picked.len();
    piano::snapshot_as(s,if copy{"Copy notes to channel"}else{"Move notes to channel"});
    let pattern=piano::pattern_mut(s);
    if !copy {pattern.notes=pattern.notes.iter().enumerate().filter(|(i,_)|!indices.contains(i)).map(|(_,n)|*n).collect();}
    let start = pattern.notes.len();
    pattern.notes.extend(picked);
    crate::note_groups::regroup_copies(&mut pattern.notes, start);
    s.piano.clear_notes_selection();piano::finish_edit(s);s.piano.dirty=true;
    format!("{} {count} notes to {}",if copy{"Copied"}else{"Moved"},channel_name(s,row))
}
