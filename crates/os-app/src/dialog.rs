// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Dialogs drawn in the main window: message boxes (as FL's message form) and the file dialog (`filedlg`). They replace
//! the system's own dialogs, which some Linux desktops do not have. They do not block: the caller says what happens
//! with the answer (`Then`), which `App::dialog_done` carries out once the dialog closes. While one is open it takes
//! every click, key, wheel turn and drop (`App::modal_open`); `views::dialog` paints them.
// spec: ui/dialogs.md

use std::cell::Cell;
use std::path::PathBuf;

use os_ui::Rect;
use winit::keyboard::{Key, NamedKey};

use crate::app::{Action, App, Drag};
use crate::filedlg::{FileDlg, Focus, Outcome, SortBy, ROW_H};

/// The icon of a message box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Question,
    Warning,
    Error,
    Info,
}

/// A message box button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Yes,
    No,
    Cancel,
    Ok,
}

impl Answer {
    pub fn label(self) -> &'static str {
        match self {
            Answer::Yes => "Yes",
            Answer::No => "No",
            Answer::Cancel => "Cancel",
            Answer::Ok => "Ok",
        }
    }
}

/// A button's accelerator: its label's first letter, pressed without Alt (spec §1e).
fn accel(label: &str) -> char {
    label.chars().next().map_or(' ', |c| c.to_ascii_lowercase())
}

/// The work that waits for a dialog's answer (`App::dialog_done`).
#[derive(Debug, Clone, PartialEq)]
pub enum Then {
    HeadphoneImport,
    LoopStarterLibraryFolder,
    LoopStarterPersonalFolder,
    RecoverProject(PathBuf, String),
    UpdateConnectionHelp,
    /// Opens this address: the file of a newer AQUILA.
    OpenUpdate(String),
    InputBindings(bool),
    SplitPattern(u16),
    MidiControllerPreset(String, bool),
    /// Whether the separation engine of earlier versions, in this folder, may go.
    StemOldEngine(PathBuf),
    VocalDownload(u16),
    VisualizerInstall(crate::visualizer::Target),
    VisualizerProgress,
    VisualizerVideoFile(crate::visualizer_video::Request),
    VisualizerVideoInstall(crate::visualizer_video::Request, PathBuf),
    VisualizerVideoProgress,
    VisualCover(crate::visual_scenes::Key),
    MelliInstall,
    MelliProgress,
    MelliRemove,
    WarpApply,
    ReferenceVideo(f64),
    ReferenceVideoSetup(Option<crate::scoring::video::setup::ImportFile>),
    ReferenceVideoProgress,
    RelinkVideo(os_model::timeline::Video),
    /// What was found in a sample: the song may follow it, or its clip the song.
    UseLoop { bpm: Option<f64>, key: Option<crate::loop_key::Key>, clip: Option<usize> },
    ResetMixerTracks(Vec<u16>),
    ResetSettings,
    MixerPreset(crate::mixer_presets::Scope, Option<(crate::mixer_presets::Faders, bool)>),
    DeleteAllPlaylistTracks(u16),
    DeletePickerSelection(Vec<os_model::ClipSource>),
    VocalReanalyse(u16),
    TrashBrowserSample(PathBuf),
    RemoveBrowserCollection(usize),
    RemoveBrowserCollectionFolder(crate::views::browser::library::CollectionLocation),
    /// Nothing (an information box).
    Nothing,
    StemDownload(usize, crate::stem_separation::Options),
    ExtractMidiDownload(usize),
    ExtractMidiCancel,
    /// The save-changes question before `Next`: Yes saves first, No goes on, Cancel stays.
    Discard(Next),
    /// Where to save the project (Save as, or Save of a project without a file), then `Next` once it is saved.
    SaveProject(Option<Next>),
    /// The Export form's folder button (`App::export_folder_chosen`).
    ExportFolder,
    ReplaceAudioExport(Vec<PathBuf>),
    ReplacePlaylistExport(Vec<PathBuf>),
    OpenProject,
    LoadTheme,
    /// An audio or MIDI file for a new track (`crate::new_tracks`).
    TrackFile,
    /// A song chosen from the Split song card (`crate::new_tracks::split_song`).
    SplitSongFile,
    /// The song to sing, its words, and where to put them (`crate::stage`).
    StageSong,
    StageOwnFiles,
    DjSongs,
    /// The song of which one wants to know how it is made (`crate::how_made`).
    HowMade,
    ClearSongMemory,
    StageWords,
    StageWordsSave,
    StageSetlistAddProject,
    StageSetlistAddFiles,
    StageSetlistAddFolder,
    StageSetlistOpen,
    StageSetlistSave,
    StageSetlistPrepareDir,
    ExportTheme,
    ThemeWallpaper,
    MixerSkinArt(crate::mixer_skin::Part),
    ThemeFont,
    PluginPicture(String),
    ImportEffectChain,
    ExportEffectChain(usize),
    DeleteEffectChain(usize),
    /// VIEW ▸ Background ▸ Set image wallpaper... (`App::set_wallpaper`).
    Wallpaper,
    /// The Arpeggiate dialog's folder button (spec: ui/piano-arpeggiate.md §1).
    ArpPattern,
    /// The Quantize dialog's folder button (spec: ui/piano-quantize.md §1).
    QuantTemplate,
    /// The Chop dialog's folder button (spec: ui/piano-chop.md §1).
    ChopPattern,
    PluginFolder,
    /// The missing files box (`crate::missing`): Find samples... (Yes) or OK.
    MissingFiles,
    ImportReport(usize),
    SaveImportReport,
    RelinkSample(String),
    /// The folder the missing samples are looked for in.
    SampleFolder,
    /// FILE ▸ Export ▸ Zipped loop package...: the zip file (`crate::zipped`).
    ExportZip,
    /// Save preset as... for the plugin with this key (`plugins::Plugins::hosted`).
    SavePreset(usize),
    /// Save channel state as... for this rack row (`crate::channel_states`).
    SaveChannelState(usize),
    /// Import preset... for the plugin with this key.
    ImportPreset(usize),
    /// Rename preset... for the plugin with this key: its current preset file.
    RenamePreset(usize, PathBuf),
    /// The delete question for this preset file of the plugin with this key: Yes deletes it.
    DeletePreset(usize, PathBuf),
    /// Where to save the toolbar's layout as a preset (spec: ui/toolbar-menu.md §8).
    SaveToolbarPreset,
    WorkspaceLayout(bool),
    DeleteWorkspaceLayout(PathBuf),
    MarkerProfile(u8),
    /// The delete question for this toolbar preset file: Yes deletes it.
    DeleteToolbarPreset(PathBuf),
    /// Load sample... for this rack row.
    RackSample(usize),
    BrowserSample,
    /// The replace question of the Save dialog under it: Yes answers that dialog with this path.
    Replace(PathBuf),
    /// File ▸ Browser extra search folders: the folder for this row (`App::search_folder_chosen`).
    BrowserFolder(usize),
    /// Switch all / selected audio clip channels to ▸: Ok sets these rack rows to this stretch method (spec:
    /// ui/channel-switches.md §1).
    StretchClips(Vec<usize>, i32),
    /// The time signature conflict question for this pattern: Yes removes its start marker and opens the dialog
    /// (spec: ui/pattern-time-signature.md §3).
    ReplaceSignature(u16),
    /// The time signature dialog: Accept (Ok) puts numerator / denominator at the start of this pattern (§2).
    Signature(u16, u32, u8, u8),
    /// The same for a song time marker (spec: ui/playlist.md §7a).
    SongSignature(crate::timesig::SongSig, u8, u8),
    /// The project's data folder: its questions and folder pickers (`crate::data_folder`).
    DataFolder(crate::data_folder::DThen),
    /// A control-plane client's proposal: Yes applies it, No discards it (`crate::control::propose`).
    Proposal(u64),
    /// A control-plane client asks to save the project to this file: Yes saves it.
    ClientSave(PathBuf),
    /// The MIDI file to import (`crate::midi_file`); true: from the piano roll.
    MidiImport(bool),
    MergeProject,
    ArrangerMidi,
    ArrangerBassAudio,
    /// Where to export a MIDI file; true: the piano roll's channel.
    MidiExport(bool),
    PatternMidi(u16),
    ScoreEdit,
    ScoreExport(bool),
    ScoreImport,
    /// The file mixer track n's next recording goes to (the disk-record button's right click, `App::rec_file_chosen`).
    RecordTo(u16),
    /// FILE ▸ Export all playlist track groups...: the rendering folder (`crate::group_export`).
    GroupExport,
    /// Live: the audio file picked for a soundboard pad or backing track (`crate::live_pads`).
    LiveFile(Option<usize>),
    /// Live: where to save a setlist (`crate::live`).
    LiveSetlistSave,
    /// Live: which setlist to open (`crate::live`).
    LiveSetlistLoad,
    ReleaseAnalysisFile,
    /// Release: the folder the release package goes into (`crate::release`).
    ReleasePackageDir,
    /// Release: the artwork file picked (`crate::release`).
    ReleaseArtwork,
    /// "Confirm save as" over the Export form: Yes renders over the files there (`App::export_replace`).
    ExportReplace,
    /// "Confirm save as" for Export all playlist track groups into this folder: Yes renders over the files there.
    GroupReplace(PathBuf),
    /// The SoundFont a MIDI file's import plays with Lemon SoundFont Player (`App::midi_font_chosen`).
    MidiFont,
    /// File ▸ FL Studio factory content folder: the folder picked (`App::set_factory_folder`).
    FactoryFolder,
    /// FILE ▸ Save as template...: the template's name, from the save dialog (`crate::project_files`).
    SaveTemplate,
    ReplaceTemplate(PathBuf),
    UseStartupTemplate(String),
    /// FILE ▸ Save to new project folder...: the folder the new project folder goes in.
    NewProjectFolder,
    /// The Delete unused files question: Yes deletes these files, then saves the project.
    DeleteUnused(Vec<PathBuf>),
    /// The External input question for this mixer track: Yes switches it to External input only (spec:
    /// audio/track-io.md §1.4).
    ExtInput(u16),
    /// Prepare for performance mode's question: Ok opens Marker settings (spec: ui/performance-mode.md §1).
    PerfConfirm,
    /// Set up for MIDI export's question: Ok turns the channels into MIDI Out channels (spec: plugins/midi-out.md §6.6).
    MidiExportConfirm,
    /// Marker settings: Accept (Ok) prepares with this count and spacing.
    PerfMarkers(u8, u8),
    /// The update offered (`crate::update`): Install (Yes), Skip this version (No) or Later (Cancel).
    Update(crate::update::Found),
    /// Merge automation clips' links question for these clips (`crate::playlist_merge::links_chosen`): Keep the first
    /// clip's links (Yes), Merge all links (No), Delete all links (Ok) or Cancel.
    MergeAutomation(Vec<usize>),
}

/// What waits for the save-changes question.
#[derive(Debug, Clone, PartialEq)]
pub enum Next {
    ResetSettings,
    CollaborationJoin(String,String),
    /// Close the window (and the program).
    Close,
    /// macOS: Quit from the menu bar or the Dock (AppKit waits for the answer).
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Quit,
    Update,
    NewProject,
    /// FILE > Open: the open dialog.
    OpenDialog,
    /// A project dropped on the window.
    Open(PathBuf),
    Draft(PathBuf),
    /// Karaoke: this song of the setlist, or its songs prepared into this folder (`crate::stage`).
    SetlistSong(usize),
    SetlistPrepare(PathBuf),
    /// FILE ▸ Import ▸ MIDI file with Start new project: the import of this file (`crate::midi_file`).
    ImportMidi(PathBuf),
    /// FILE ▸ Revert to last backup: this backup opened as the project (`crate::project_files`).
    Revert(PathBuf),
    /// FILE ▸ New from template ▸: a new project from this template file (None: Empty).
    Template(Option<PathBuf>),
    NoTracksTemplate,
    /// A template of the opening window, by its place there.
    StartTemplate(usize),
}

/// A dialog's answer.
#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    Button(Answer),
    /// The file or folder chosen; None: cancelled.
    File(Option<PathBuf>),
    /// Several files or folders chosen; empty: cancelled.
    Files(Vec<PathBuf>),
}

/// A message box (spec §3).
pub struct Msg {
    pub kind: Kind,
    pub title: String,
    /// Runs of text, the highlighted ones (names) marked; "\n" breaks the line.
    pub text: Vec<(String, bool)>,
    pub buttons: Vec<Answer>,
    /// The focused button (Enter / Space press it).
    pub focus: usize,
    pub then: Then,
    /// The "Remember my choice" check at the bottom left: the Manage messages entry it turns off when the box is
    /// answered Ok (or Yes) while it is ticked, and whether it is ticked. None: the box has no such check. Spec:
    /// ui/settings-choices.md "Hints and warnings: Manage messages and Project data size warning (2026-10-16)".
    pub remember: Option<(&'static crate::messages::Message, bool)>,
    /// The buttons' own labels, in the order of `buttons` (empty: the answers' labels, "Yes", "No", ...).
    pub labels: Vec<&'static str>,
    /// Actual completed/total bytes, or a share of `PERCENT`; None leaves ordinary message boxes unchanged.
    pub progress: Option<(u64, u64)>,
}

/// The total of a `Msg::progress` that counts hundredths instead of bytes.
pub const PERCENT: u64 = 100;

impl Msg {
    pub fn new(kind: Kind, title: &str, text: Vec<(String, bool)>, buttons: &[Answer], then: Then) -> Msg {
        Msg { kind, title: title.into(), text, buttons: buttons.to_vec(), focus: 0, then, remember: None, labels: Vec::new(), progress: None }
    }

    /// The same box with buttons labelled `labels` (in the order of its buttons) instead of the answers' names.
    pub fn labelled(mut self, labels: &[&'static str]) -> Msg {
        self.labels = labels.to_vec();
        self
    }

    /// Button `i`'s label.
    pub fn label(&self, i: usize) -> &'static str {
        self.labels.get(i).copied().or_else(|| self.buttons.get(i).map(|b| b.label())).unwrap_or("")
    }

    /// The button Esc and the caption's × press: Cancel, else No, else the last one.
    pub fn escape(&self) -> Answer {
        [Answer::Cancel, Answer::No]
            .into_iter()
            .find(|a| self.buttons.contains(a))
            .or(self.buttons.last().copied())
            .unwrap_or(Answer::Cancel)
    }

    /// The text without its marks.
    #[cfg(test)]
    pub fn plain(&self) -> String {
        self.text.iter().map(|(t, _)| t.as_str()).collect()
    }
}

/// Text runs for `Msg::text`: `parts` alternate plain and highlighted, starting plain.
pub fn spans(parts: &[&str]) -> Vec<(String, bool)> {
    parts.iter().enumerate().filter(|(_, p)| !p.is_empty()).map(|(i, p)| (p.to_string(), i % 2 == 1)).collect()
}

pub enum Body {
    Collaboration(crate::collaboration::Form),
    ClipFx(u16,usize),
    Immersive(crate::immersive::View),
    Patch(crate::ml_patch::Form),
    Arcade(Box<crate::arcade::Browser>),
    Normalize(crate::clip_normalize::Form),
    StripSilence(crate::strip_silence::Form),
    TransientSlice(crate::playlist::transients::Form),
    MixPrep(Box<crate::mix_prep::Form>),
    VocalAlign(crate::vocal_align::Form),
    Ai,
    VoiceAssistant,
    Headphones(crate::headphones::Form),
    RoutePicker(crate::route_picker::Form),
    Arranger(Box<crate::arranger::Form>),
    MixAssistant(Box<crate::mix_assistant::Form>),
    MixLens(Box<crate::mix_lens::Form>),
    Energy(Box<crate::energy::Form>),
    HowItWas(Box<crate::how_it_was::Form>),
    WhatNow(Box<crate::what_now::Form>),
    HowMade(Box<crate::how_made::Form>),
    Stems(Box<crate::stem_separation::Form>),
    Mouth(Box<crate::mouth::Form>),
    AnalogConsole(crate::analog_console::Form),
    MixerInsert(crate::mixer::InsertTracks),
    Msg(Msg),
    File(Box<FileDlg>),
    /// General ▸ Input ▸ Manage shortcuts (`crate::shortcuts`).
    Shortcuts(crate::shortcuts::Form),
    /// PATTERNS > Set time signature... (`timesig`).
    TimeSig(crate::timesig::SigForm),
    /// Rename project, Save as and New project (`crate::project_forms`).
    Project(crate::project_forms::Form),
    /// Prepare for performance mode's Marker settings (`crate::perform`).
    Markers(crate::perform::MarkerForm),
}

/// A dialog on the stack (`State::dialogs`, bottom to top; only the top one takes input).
pub struct Modal {
    pub body: Body,
    /// Top-left once dragged by its caption (None: centred in the window).
    pub at: Option<(f32, f32)>,
    pub(crate) arranger_size: Option<(f32,f32)>,
    pub(crate) arranger_focused: bool,
    /// Where it was painted last.
    pub rect: Cell<Rect>,
}

impl Modal {
    pub(crate) fn new(body: Body) -> Modal {
        let arranger_focused = matches!(body,Body::Arranger(_));
        Modal { body, at: None, arranger_size: None, arranger_focused, rect: Cell::new(Rect::new(0.0, 0.0, 0.0, 0.0)) }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TextTarget { Name, Path, Project(u8), HeadphoneSearch, RouteSearch, MixerCount, Normalize, SigNumerator, Collaboration(usize), ArcadeSearch }

fn text_field(body: &mut Body, target: TextTarget) -> Option<&mut Field> {
    match (body, target) {
        (Body::File(f), TextTarget::Name) => { f.focus=Focus::Name; f.list_focus=false; Some(&mut f.name) },
        (Body::File(f), TextTarget::Path) => { f.focus=Focus::Path; f.list_focus=false; Some(&mut f.path) },
        (Body::Project(crate::project_forms::Form::Save(f)), TextTarget::Project(i)) if i==0 || (f.info_open && i<=4) => {
            f.focus=i; Some(if i==0 { &mut f.name } else { &mut f.info[usize::from(i)-1] })
        },
        (Body::Project(crate::project_forms::Form::Rename(f)), TextTarget::Project(i)) if i==0 || (i==1 && f.folder_editable()) => {
            f.focus=i; Some(if i==0 { &mut f.name } else { &mut f.folder })
        },
        (Body::Project(crate::project_forms::Form::Export(f)), TextTarget::Project(0)) => Some(&mut f.name),
        (Body::Headphones(f), TextTarget::HeadphoneSearch) => Some(&mut f.search),
        (Body::RoutePicker(f), TextTarget::RouteSearch) => Some(&mut f.search),
        (Body::Arcade(f), TextTarget::ArcadeSearch) => { f.search_focus = true; Some(&mut f.search) },
        (Body::MixerInsert(f), TextTarget::MixerCount) => Some(&mut f.field),
        (Body::TimeSig(f), TextTarget::SigNumerator) => Some(&mut f.num),
        (Body::Normalize(f), TextTarget::Normalize) => Some(&mut f.target),
        (Body::Collaboration(f), TextTarget::Collaboration(i)) => f.focus_field(i),
        _ => None,
    }
}

/// The parts of a dialog that take clicks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DHit {
    TextCaret(TextTarget, usize),
    Collaboration(crate::collaboration::Command),
    ClipFx(crate::clip_effects::Command),
    Immersive(crate::immersive::Hit),
    Patch(crate::ml_patch::Command),
    Arcade(crate::arcade::Command),
    Normalize(crate::clip_normalize::Command),
    StripSilence(crate::strip_silence::Command),
    TransientSlice(crate::playlist::transients::Command),
    MixPrep(crate::mix_prep::Hit),
    VocalAlign(crate::vocal_align::Command),
    AiEnable,
    AiApprove(bool),
    AiRemember,
    AiForget,
    AiSetup,
    Voice(crate::voice_assistant::Button),
    Headphone(usize),
    HeadphoneToggle,
    HeadphoneAutoGain,
    HeadphonePage(bool),
    HeadphoneSearch,
    HeadphoneCredits,
    HeadphoneImport,
    RoutePick(u16),
    PrepDestination(crate::mix_prep::Destination),
    BandAuto,
    Arranger(crate::arranger::Hit),
    MixAssistant(crate::mix_assistant::Hit),
    MixLens(crate::mix_lens::Hit),
    Energy(crate::energy::Hit),
    HowItWas(crate::how_it_was::Hit),
    WhatNow(crate::what_now::Hit),
    HowMade(crate::how_made::Hit),
    Stems(crate::stem_separation::Hit),
    Mouth(crate::mouth::Hit),
    AnalogConsole(crate::analog_console::Hit),
    AnalogConsoleDial(crate::analog_console::Dial),
    RouteSearch,
    MixerCount,
    RoutePage(bool),
    /// The dialog itself (clicks on nothing in particular), its caption (drag), the caption's ×.
    Body,
    Caption,
    ArrangerResize,
    Close,
    /// A message box button (index).
    Button(usize),
    /// A message box's Remember my choice check.
    Remember,
    /// File dialog: Back, Up, New folder, the path and name fields, a place, a row, a column header, the list's empty
    /// part, its scroll bar, the type combo and its entries, the main button and Cancel.
    Back,
    Up,
    NewFolder,
    PathField,
    NameField,
    Place(usize),
    ToggleFavorite,
    RemoveFavorite(usize),
    PlacesBar,
    Row(usize),
    Header(SortBy),
    List,
    Bar,
    Filter,
    FilterItem(usize),
    Accept,
    Cancel,
    /// Manage shortcuts: a row's box (opens its list), an entry of the open list, Reset all and Apply.
    SamplePreview,
    CommandShortcut(usize),
    CommandPage,
    Shortcut(usize),
    ShortcutChoice(usize),
    ResetAll,
    Apply,
    /// Time signature dialog: the denominator's value box (true) or the numerator's; Accept is `Accept`.
    SigValue(bool),
    /// Marker settings: the Spacing box (true) or the Marker count box.
    MarkerValue(bool),
    SigNumerator,
    /// Rename project, Save as and New project: their parts (`crate::project_forms`).
    Form(crate::project_forms::FHit),
}

#[path = "dialog_text.rs"]
pub(crate) mod text;
pub use text::Field;

/// What a key did in the file dialog.
enum FileKey {
    Nothing,
    Outcome(Outcome),
    Cancel,
}

fn file_key(f: &mut FileDlg, key: &Key, ctrl: bool, alt: bool, shift: bool) -> FileKey {
    use NamedKey as N;
    #[cfg(windows)]
    if f.list_focus && !f.filter_open && !alt && crate::workspace_visibility::shown("visible_file-management") {
        let action=match key {
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("c")=>Some((false,"copy")),
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("x")=>Some((false,"cut")),
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("v")=>Some((true,"paste")),
            Key::Named(N::Delete) if !ctrl && !shift=>Some((false,"delete")),
            _=>None,
        };
        if let Some((background,verb))=action {f.explorer_action(background,Some(verb));return FileKey::Nothing;}
        if matches!(key,Key::Named(N::ContextMenu)) || (shift && matches!(key,Key::Named(N::F10))) {
            f.explorer_action(f.sel.is_none(),None);return FileKey::Nothing;
        }
    }
    if f.filter_open {
        match key {
            Key::Named(N::Escape | N::Enter) => f.filter_open = false,
            Key::Named(N::ArrowUp) => f.set_filter(f.filter.saturating_sub(1)),
            Key::Named(N::ArrowDown) => f.set_filter(f.filter + 1),
            _ => {}
        }
        // `set_filter` closes the list; arrows keep it open.
        if matches!(key, Key::Named(N::ArrowUp | N::ArrowDown)) {
            f.filter_open = true;
        }
        return FileKey::Nothing;
    }
    match key {
        Key::Character(c) if ctrl && !alt && c.eq_ignore_ascii_case("l") => {
            f.focus = Focus::Path; f.list_focus = false; f.path.select_all();
        }
        Key::Character(c) if ctrl && shift && !alt && c.eq_ignore_ascii_case("n") => f.new_folder(),
        Key::Named(N::F2) if f.list_focus && crate::workspace_visibility::shown("visible_file-management") => f.begin_rename(),
        Key::Named(N::Escape) if f.cancel_rename() => {},
        Key::Named(N::Escape) => return FileKey::Cancel,
        Key::Named(N::Enter) if f.focus == Focus::Path => f.path_enter(),
        Key::Named(N::Enter) => return FileKey::Outcome(f.accept()),
        Key::Named(N::Tab) => {
            f.list_focus=false;
            f.focus = if f.focus == Focus::Name { Focus::Path } else { Focus::Name };
            if f.focus == Focus::Path {
                f.path.select_all();
            }
        }
        Key::Named(N::ArrowUp) if alt => f.up(),
        Key::Named(N::ArrowLeft) if alt => f.go_back(),
        Key::Named(N::ArrowUp) => f.step(-1),
        Key::Named(N::ArrowDown) => f.step(1),
        Key::Named(N::PageUp) => f.step(-f.page()),
        Key::Named(N::PageDown) => f.step(f.page()),
        Key::Named(N::Home) if f.list_focus => f.step(-(1 << 40)),
        Key::Named(N::End) if f.list_focus => f.step(1 << 40),
        Key::Named(N::F5) => f.reread(),
        // Backspace in an empty name field: the parent folder.
        Key::Named(N::Backspace) if f.list_focus => f.up(),
        _ => {
            let name = f.focus == Focus::Name;
            let field = if name { &mut f.name } else { &mut f.path };
            if field.key_mod(key, ctrl, alt, shift) {
                f.status = None;
                if name {
                    f.list_focus = false;
                    f.name_changed();
                }
            }
        }
    }
    FileKey::Nothing
}

impl App {
    pub(crate) fn file_context_menu(&mut self) {
        if !crate::workspace_visibility::shown("visible_file-management") {return;}
        #[cfg(windows)]
        {
            let action=self.top_hit(self.mouse.0,self.mouse.1).map(|h|h.action.clone());
            if let Some(Modal{body:Body::File(f),..})=self.state.dialogs.last_mut() {
                match action {
                    Some(Action::Dlg(DHit::Row(i)))=>{f.select(i);f.explorer_action(false,None);}
                    Some(Action::Dlg(DHit::List))=>{f.sel=None;f.explorer_action(true,None);}
                    _=>return,
                }
                self.invalidate();
            }
        }
    }
    /// A dialog is open: it takes every click, key, wheel turn and drop.
    pub fn modal_open(&self) -> bool {
        self.state.dialogs.iter().any(|m| !matches!(m.body,Body::Arranger(_)))
    }

    pub(crate) fn arranger_open(&self) -> bool {
        matches!(self.state.dialogs.last().map(|m|&m.body),Some(Body::Arranger(_)))
    }

    pub(crate) fn arranger_focused(&self) -> bool {
        self.arranger_open() && self.state.dialogs.last().is_some_and(|m| m.arranger_focused)
    }

    pub(crate) fn focus_arranger(&mut self, focused:bool) {
        if let Some(m) = self.state.dialogs.last_mut().filter(|m| matches!(m.body,Body::Arranger(_))) {
            m.arranger_focused = focused;
            if !focused && let Body::Arranger(f) = &mut m.body { f.leave_controls(); }
        }
    }

    pub(crate) fn close_arranger_for_project_change(&mut self) {
        self.state.playlist.arranger_pending = None;
        let had_arranger = self.state.dialogs.iter().any(|m| matches!(m.body,Body::Arranger(_)));
        if had_arranger {
            self.state.dialogs.retain(|m|!matches!(m.body,Body::Arranger(_)));
            self.transport.stop_preview();
            self.modal_changed();
        }
    }

    pub(crate) fn resize_arranger(&mut self, origin:Rect, dx:f32, dy:f32) {
        let (sw,sh) = self.state.screen;
        if let Some(m) = self.state.dialogs.last_mut().filter(|m| matches!(m.body,Body::Arranger(_))) {
            let w = (sw-origin.x-3.).max(1.);
            let h = (sh-origin.y-3.).max(1.);
            m.at = Some((origin.x,origin.y));
            m.arranger_size = Some(((origin.w+dx).clamp(670_f32.min(w),w),(origin.h+dy).clamp(530_f32.min(h),h)));
            self.invalidate();
        }
    }

    /// Shows a message box over everything.
    pub(crate) fn show_msg(&mut self, m: Msg) {
        self.state.dialogs.push(Modal::new(Body::Msg(m)));
        self.modal_changed();
    }

    /// Shows a form of the app's own (the time signature dialog) over everything.
    pub(crate) fn show_form(&mut self, body: Body) {
        self.state.dialogs.push(Modal::new(body));
        self.modal_changed();
    }

    /// A message box with Ok only.
    pub(crate) fn tell(&mut self, kind: Kind, title: &str, text: Vec<(String, bool)>) {
        self.show_msg(Msg::new(kind, title, text, &[Answer::Ok], Then::Nothing));
    }

    /// Shows a file dialog; its answer goes to its `then`.
    pub(crate) fn file_dialog(&mut self, dlg: FileDlg) {
        #[cfg(test)]
        if !fake::is_live() {
            let answer = fake::take(dlg.mode == crate::filedlg::Mode::Save);
            return self.dialog_done(dlg.then, Reply::File(answer));
        }
        let mut dlg = dlg.opened();
        // Samples are chosen by ear, which only the dialog drawn here offers.
        if self.native_files && self.studio_skin() && !matches!(dlg.then, Then::RackSample(_) | Then::BrowserSample) { dlg.native = Some(false); }
        self.state.dialogs.push(Modal::new(Body::File(Box::new(dlg))));
        self.modal_changed();
    }

    /// The file dialog that waits for the system's panel, once.
    #[cfg(target_os = "macos")]
    pub(crate) fn wanted_file(&mut self) -> Option<crate::macos::Ask> {
        let language = crate::prefs::language::Language::current();
        let f = self.state.dialogs.iter_mut().find_map(|m| match &mut m.body {
            Body::File(f) if f.native == Some(false) => Some(f),
            _ => None,
        })?;
        f.native = Some(true);
        let kinds = f.filters.iter().filter(|kind| !kind.exts.is_empty()).map(|kind| (language.text(&kind.name).to_owned(), kind.exts.clone())).collect();
        Some(crate::macos::Ask { mode: f.mode, multi: f.multi, title: language.text(&f.title).to_owned(), dir: f.dir.clone(), name: f.name.text.clone(), kinds, kind: f.filter })
    }

    /// The system's panel closed with `paths`; without a panel (`None` when it could not open) the dialog is drawn here.
    #[cfg(target_os = "macos")]
    pub(crate) fn files_chosen(&mut self, paths: Option<Option<Vec<PathBuf>>>) {
        let shown = self.state.dialogs.iter().position(|m| matches!(&m.body, Body::File(f) if f.native == Some(true)));
        let Some(at) = shown else { return };
        let Some(paths) = paths else {
            if let Body::File(f) = &mut self.state.dialogs[at].body { f.native = None; }
            return self.invalidate();
        };
        let multi = matches!(&self.state.dialogs[at].body, Body::File(f) if f.multi);
        // Whatever opened over it meanwhile stays.
        let modal = self.state.dialogs.remove(at);
        self.state.dialogs.push(modal);
        let reply = if multi {
            Reply::Files(paths.unwrap_or_default())
        } else {
            Reply::File(paths.and_then(|mut v| v.pop()))
        };
        self.answer(reply);
        self.invalidate();
    }

    /// Closes the top dialog with `reply` and carries out what waited for it.
    pub(crate) fn answer(&mut self, reply: Reply) {
        let Some(m) = self.state.dialogs.pop() else { return };
        if matches!(self.drag, Some(Drag::MixLens | Drag::Energy | Drag::Mouth | Drag::ArrangerStrength{..} | Drag::Dialog { .. } | Drag::DialogBar { .. } | Drag::DialogText(_) | Drag::MergeScroll { .. } | Drag::AnalogConsoleDial(..))) {
            self.drag = None;
        }
        self.modal_changed();
        let then = match m.body {
            Body::VoiceAssistant => { crate::voice_assistant::close(self); return; }
            Body::Arranger(mut f) => {crate::arranger::drafts::save(self,&mut f);self.transport.stop_preview();self.invalidate();return;}
            Body::MixAssistant(_) => { crate::mix_assistant::closed(self); return; }
            Body::MixLens(form) => { crate::mix_lens::closed(self, &form); return; }
            Body::HowItWas(form) => { crate::how_it_was::closed(self, form); return; }
            Body::WhatNow(form) => { crate::what_now::closed(self, form); return; }
            Body::HowMade(form) => { crate::how_made::closed(self, &form); return; }
            Body::Mouth(form) => { crate::mouth::closed(self, &form); return; }
            Body::AnalogConsole(_) | Body::Energy(_) | Body::Stems(_) => return,
            Body::VocalAlign(_) => { crate::vocal_align::closed(self); return; }
            Body::Collaboration(_) | Body::Normalize(_) | Body::StripSilence(_) | Body::TransientSlice(_) | Body::MixPrep(_) | Body::Patch(_) | Body::Arcade(_) | Body::ClipFx(..) | Body::Immersive(_)=>{self.drag=None;return;},
            Body::Msg(m) => {
                // The External input question remembers either answer (`prefs::EXTERNAL_INPUT`, Settings ▸ Recording).
                if let (Then::ExtInput(_), Some((_, true)), Reply::Button(a @ (Answer::Yes | Answer::No))) =
                    (&m.then, m.remember, &reply)
                {
                    crate::prefs::set_choice(&crate::prefs::EXTERNAL_INPUT, if *a == Answer::Yes { 1 } else { 2 });
                }
                // Ok with Remember my choice ticked turns the message off; Cancel never does.
                else if let Some((entry, true)) = m.remember {
                    if matches!(reply, Reply::Button(Answer::Ok | Answer::Yes)) {
                        crate::messages::set(entry, false);
                    }
                }
                m.then
            }
            Body::File(f) => {
                if matches!(f.then,Then::RackSample(_) | Then::BrowserSample) && f.preview_last.is_some(){crate::browser_preview::dismiss(self);}
                if let Reply::File(Some(p)) = &reply {
                    f.remember(p);
                }
                f.then
            }
            Body::Shortcuts(f) => return self.shortcuts_closed(&f, reply == Reply::Button(Answer::Ok)),
            Body::Project(f) => return self.form_closed(f, reply),
            Body::MixerInsert(form) => {
                if reply == Reply::Button(Answer::Ok) && let Some(count) = form.count() {
                    crate::mixer::confirm_insert_tracks(self, form.after, count);
                }
                return;
            }
            Body::Headphones(_) | Body::RoutePicker(_) | Body::Ai => return,
            Body::TimeSig(f) => {
                // Its value list goes with it.
                self.state.playlist.popup = None;
                let Some(num) = f.numerator().filter(|_| reply == Reply::Button(Answer::Ok)) else { return };
                match f.target {
                    crate::timesig::Target::Song(at) => Then::SongSignature(at, num, f.den),
                    crate::timesig::Target::Pattern(n) => Then::Signature(n, 0, num, f.den),
                    crate::timesig::Target::PatternAt(n, tick) => Then::Signature(n, tick, num, f.den),
                    crate::timesig::Target::Project => {
                        let (_, steps) = self.state.project.bar();
                        self.state.message = self.set_bar(u16::from(num), steps);
                        self.sync_live();
                        return;
                    }
                }
            }
            Body::Markers(f) => {
                self.state.playlist.popup = None;
                Then::PerfMarkers(f.count, f.spacing)
            }
        };
        // The replace question answers the Save dialog under it.
        if let Then::Replace(p) = then {
            if reply == Reply::Button(Answer::Yes) {
                self.answer(Reply::File(Some(p)));
            }
            return;
        }
        self.dialog_done(then, reply);
    }

    /// What Esc and the caption's × answer.
    fn escape_reply(&self) -> Option<Reply> {
        Some(match &self.state.dialogs.last()?.body {
            Body::Msg(m) => Reply::Button(m.escape()),
            Body::File(_) => Reply::File(None),
            Body::Collaboration(_) | Body::Normalize(_) | Body::StripSilence(_) | Body::TransientSlice(_) | Body::MixPrep(_) | Body::Patch(_) | Body::Arcade(_) | Body::ClipFx(..) | Body::Immersive(_) | Body::VocalAlign(_) | Body::Shortcuts(_) => Reply::Button(Answer::Cancel),
            Body::TimeSig(_) | Body::Markers(_) => Reply::Button(Answer::Cancel),
            Body::Project(_) | Body::Headphones(_) | Body::RoutePicker(_) | Body::Arranger(_) | Body::MixAssistant(_) | Body::MixLens(_) | Body::Energy(_) | Body::HowItWas(_) | Body::WhatNow(_) | Body::HowMade(_) | Body::Stems(_) | Body::Mouth(_) | Body::AnalogConsole(_) | Body::MixerInsert(_) | Body::Ai | Body::VoiceAssistant => Reply::Button(Answer::Cancel),
        })
    }

    fn top_file(&mut self) -> Option<&mut FileDlg> {
        match &mut self.state.dialogs.last_mut()?.body {
            Body::File(f) => Some(f),
            Body::Collaboration(_) | Body::Normalize(_) | Body::StripSilence(_) | Body::TransientSlice(_) | Body::MixPrep(_) | Body::Patch(_) | Body::Arcade(_) | Body::ClipFx(..) | Body::Immersive(_) | Body::VocalAlign(_) | Body::Msg(_) | Body::Shortcuts(_) | Body::TimeSig(_) | Body::Markers(_) | Body::Project(_) | Body::Headphones(_) | Body::RoutePicker(_) | Body::Arranger(_) | Body::MixAssistant(_) | Body::MixLens(_) | Body::Energy(_) | Body::HowItWas(_) | Body::WhatNow(_) | Body::HowMade(_) | Body::Stems(_) | Body::Mouth(_) | Body::AnalogConsole(_) | Body::MixerInsert(_) | Body::Ai | Body::VoiceAssistant => None,
        }
    }

    fn file_outcome(&mut self, o: Outcome) {
        match o {
            Outcome::Stay => {}
            Outcome::Done(p) => self.answer(Reply::File(Some(p))),
            Outcome::Replace(p) => {
                let name = p.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                let mut m = Msg::new(
                    Kind::Warning,
                    "Confirm save as",
                    spans(&["", &name, " already exists.\nDo you want to replace it?"]),
                    &[Answer::Yes, Answer::No],
                    Then::Replace(p),
                );
                // Replacing loses the file: Enter alone does not.
                m.focus = 1;
                self.show_msg(m);
            }
        }
    }

    pub(crate) fn dialog_text_drag(&mut self, target: TextTarget, x: f32) {
        let nearest = text::nearest(self, x, |action| match *action {
            Action::Dlg(DHit::TextCaret(t, p)) if t == target => Some(p), _ => None,
        });
        if let (Some(pos),Some(m))=(nearest,self.state.dialogs.last_mut()) {
            if let Some(f)=text_field(&mut m.body,target) { f.place(pos,true); }
        }
    }

    /// A click on a part of the top dialog.
    pub(crate) fn dialog_click(&mut self, h: DHit) {
        self.invalidate();
        let (x, y) = self.mouse;
        if let DHit::Arranger(hit @ crate::arranger::Hit::Band(crate::arranger::band::Action::Energy(..)))=h {
            self.drag=Some(Drag::ArrangerEdit{hit,x,y,bars:0});
            crate::arranger::command(self,hit);
            return;
        }
        if let DHit::Arranger(hit @ crate::arranger::Hit::Band(crate::arranger::band::Action::Point(..)))=h {
            self.drag=Some(Drag::ArrangerEdit{hit,x,y,bars:0});
            return;
        }
        if let DHit::Arranger(crate::arranger::Hit::Chart(hit)) = h
            && crate::arranger::chord_chart::press(self,hit,x,y) { return; }
        if let DHit::Arranger(hit) = h && crate::arranger::clip_edit::press(self,hit,x,y) { return; }
        let clip_tick = if matches!(h, DHit::Arranger(crate::arranger::Hit::PickSection(_) | crate::arranger::Hit::Resize(..))) {
            self.arranger_timeline_tick(x, y)
        } else { None };
        let chord_tick = if matches!(h, DHit::Arranger(crate::arranger::Hit::Chart(crate::arranger::chord_chart::Hit::Span(..)))) {
            self.arranger_chord_tick(x, y)
        } else { None };
        let Some(m) = self.state.dialogs.last_mut() else { return };
        let r = m.rect.get();
        if let Body::Arcade(browser) = &mut m.body
            && !matches!(h, DHit::Arcade(crate::arcade::Command::Tile(_))) {
            browser.cancel_click();
        }
        // The type list closes on a click anywhere else.
        if let Body::File(f) = &mut m.body {
            if f.filter_open && !matches!(h, DHit::FilterItem(_) | DHit::Filter) {
                f.filter_open = false;
                return;
            }
        }
        // So does a Manage shortcuts list.
        if let Body::Shortcuts(f) = &mut m.body {
            if f.open.is_some() && !matches!(h, DHit::ShortcutChoice(_) | DHit::Shortcut(_)) {
                f.open = None;
                return;
            }
        }
        match h {
            DHit::TextCaret(target, pos) => {
                if let Some(f)=text_field(&mut m.body,target) { f.place(pos,self.shift); self.drag=Some(Drag::DialogText(target)); }
            },
            DHit::Collaboration(c)=>crate::collaboration::command(self,c),
            DHit::AiEnable=>crate::ai_control::enable(self),
            DHit::AiApprove(yes)=>crate::ai_control::approve(self,yes),
            DHit::AiRemember=>self.state.ai.remember=!self.state.ai.remember,
            DHit::AiForget=>crate::ai_control::forget(self),
            DHit::AiSetup=>crate::ai_control::setup(self),
            DHit::Voice(button) => crate::voice_assistant::button(self, button),
            DHit::Arranger(crate::arranger::Hit::Notes(hit @ (
                crate::arranger::note_editor::Hit::Grid(..) | crate::arranger::note_editor::Hit::Note(..)
                | crate::arranger::note_editor::Hit::Velocity(_) | crate::arranger::note_editor::Hit::Pan(..)
            ))) => crate::arranger::note_editor::press(self,hit),
            DHit::Arranger(crate::arranger::Hit::ListThumb(grid, offset, scale, limit)) => {
                self.drag = Some(Drag::ArrangerList {grid,offset,scale,limit,y});
            }
            DHit::Arranger(hit @ crate::arranger::Hit::Styles(crate::arranger::styles::Hit::Choose(index))) => {
                crate::arranger::command(self,hit);
                self.drag = Some(Drag::ArrangerStyle {index,x,y});
            }
            DHit::Arranger(hit @ crate::arranger::Hit::Chart(crate::arranger::chord_chart::Hit::Source(source))) => {
                let pointer=if matches!(source,crate::arranger::chord_chart::Source::Block(_)) {self.arranger_chord_tick(x,y)} else {None};
                crate::arranger::command(self, hit);
                self.drag = Some(Drag::ArrangerChord { source, pointer, x, y });
            }
            DHit::Arranger(crate::arranger::Hit::Chart(crate::arranger::chord_chart::Hit::Span(..))) => {
                if let Some(tick) = chord_tick {
                    crate::arranger::command(self,crate::arranger::Hit::Chart(crate::arranger::chord_chart::Hit::Select(tick)));
                }
            }
            DHit::Arranger(crate::arranger::Hit::VolumeKnob) => {
                if let Body::Arranger(f)=&m.body { self.drag=Some(Drag::ArrangerVolume{y,start:f.player_volume(&self.state.session.project),changed:false}); }
            }
            DHit::Arranger(crate::arranger::Hit::Menu(Some(crate::arranger::Picker::Mixer))) => {
                self.drag=Some(Drag::ArrangerRoute{origin:(x,y)});
            }
            DHit::Arranger(crate::arranger::Hit::StrengthKnob) => {
                if let Body::Arranger(f)=&m.body {self.drag=Some(Drag::ArrangerStrength{y,start:f.strength()});}
            }
            DHit::Arranger(hit @ crate::arranger::Hit::PickSection(_)) => {
                let workspace=matches!(&m.body,Body::Arranger(f) if f.section_drag());
                let legacy_slice = matches!(&m.body,Body::Arranger(f) if f.slicing() && !f.edits_clips());
                crate::arranger::command(self,hit);
                if legacy_slice {
                    if let Some(tick) = clip_tick { crate::arranger::command(self,crate::arranger::Hit::SliceClip(self.arranger_slice_tick(tick))); }
                } else if workspace {
                    self.drag=Some(Drag::ArrangerEdit{hit,x,y,bars:clip_tick.unwrap_or(0)});
                }
            }
            DHit::Arranger(hit @ crate::arranger::Hit::SongZoomEdge { .. }) => {
                self.drag = Some(Drag::ArrangerEdit { hit, x, y, bars: 0 });
            }
            DHit::Arranger(hit @ crate::arranger::Hit::PanSong(_, offset)) => {
                self.drag = Some(Drag::ArrangerEdit { hit, x, y, bars: offset });
            }
            DHit::Arranger(hit @ crate::arranger::Hit::Resize(i,_)) => {
                let bars=if let Body::Arranger(f)=&m.body{f.section_bars(i)}else{return};
                let slice = matches!(&m.body,Body::Arranger(f) if f.slicing());
                crate::arranger::command(self,crate::arranger::Hit::PickSection(i));
                if slice {
                    if let Some(tick) = clip_tick { crate::arranger::command(self,crate::arranger::Hit::SliceClip(self.arranger_slice_tick(tick))); }
                } else {
                    self.drag=Some(Drag::ArrangerEdit{hit,x,y,bars});
                }
            }
            DHit::Arranger(hit @ crate::arranger::Hit::GridCell(_,_,_,false)) => {self.drag=Some(Drag::ArrangerEdit{hit,x,y,bars:0});}
            DHit::Arranger(hit) => crate::arranger::command(self,hit),
            DHit::MixAssistant(hit) => crate::mix_assistant::command(self, hit),
            DHit::MixLens(hit) => crate::mix_lens::command(self, hit, x, y),
            DHit::Energy(hit) => crate::energy::command(self, hit, x, y),
            DHit::HowItWas(hit) => crate::how_it_was::command(self, hit),
            DHit::WhatNow(hit) => crate::what_now::command(self, hit),
            DHit::HowMade(hit) => crate::how_made::command(self, hit, x),
            DHit::Stems(hit) => crate::stem_separation::command(self, hit),
            DHit::Mouth(hit) => crate::mouth::command(self, hit, x, y),
            DHit::AnalogConsole(hit) => crate::analog_console::hit(self, hit),
            DHit::AnalogConsoleDial(dial) => {
                self.drag = Some(Drag::AnalogConsoleDial(dial, y));
            }
            DHit::PrepDestination(choice) => crate::mix_prep::pick_destination(self, choice),
            DHit::BandAuto=>crate::arranger::band::picked(self,None),
            DHit::RoutePick(t)=>{
                if matches!(&m.body, Body::RoutePicker(f) if f.band.is_some()) {
                    return crate::arranger::band::picked(self,Some(t));
                }
                if matches!(&m.body, Body::RoutePicker(f) if f.prep.is_some()) {
                    return crate::mix_prep::pick_destination(self, crate::mix_prep::Destination::Track(t));
                }
                let target=if let Body::RoutePicker(f)=&m.body {Some((f.row, f.rack.clone()))} else {None};
                if let Some((row, rack))=target {
                    self.answer(Reply::Button(Answer::Ok));
                    if let Some((rows, spread)) = rack {
                        self.state.message = crate::rack_controls::route(&mut self.state, &rows, t, spread);
                        self.sync_live(); self.invalidate();
                    } else { self.route_sample_to(row,t); }
                }
            }
            DHit::MixerCount => {
                if let Body::MixerInsert(form) = &mut m.body {
                    form.field.select_all();
                }
            }
            DHit::RouteSearch=>{if let Body::RoutePicker(f)=&mut m.body {f.search.select_all();}}
            DHit::RoutePage(next)=>{if let Body::RoutePicker(f)=&mut m.body {f.scroll(if next {4}else{-4});}}
            DHit::HeadphoneCredits => self.tell(Kind::Info,"Headphone profile credits",spans(&[
                "Behringer HPM1000: listening preset by SeokHwan-BAE1234.\nhttps://github.com/jaakkopasanen/AutoEq/issues/1053\n\n",
                "ADAM Audio H200: Harman Target by oratory1990 via OPRA, an open headphone EQ database.\nhttps://github.com/opra-project/OPRA\nCC BY-SA 4.0: https://creativecommons.org/licenses/by-sa/4.0/\nML Studio converted the filter format and adjusted the preamp for monitoring headroom.\n\n",
                include_str!("../assets/headphones/AutoEq-LICENSE.txt"),
            ])),
            DHit::Headphone(i) => crate::headphones::select(self,i),
            DHit::HeadphoneImport => crate::headphones::import_dialog(self),
            DHit::HeadphoneToggle => crate::headphones::toggle(self),
            DHit::HeadphoneAutoGain => crate::headphones::toggle_auto_gain(self),
            DHit::HeadphoneSearch => {if let Body::Headphones(f)=&mut m.body {f.search.select_all();}},
            DHit::HeadphonePage(next) => {if let Body::Headphones(f)=&mut m.body {f.scroll(if next {10}else{-10});}},
            DHit::Body | DHit::List if !matches!(m.body, Body::File(_)) => {}
            DHit::ArrangerResize => self.drag = Some(Drag::ArrangerResize { rect:r, x, y }),
            DHit::Caption => self.drag = Some(Drag::Dialog { dx: x - r.x, dy: y - r.y }),
            DHit::Close | DHit::Cancel if matches!(m.body, Body::Stems(_)) => crate::stem_separation::command(self, crate::stem_separation::Hit::Close),
            DHit::Close | DHit::Cancel if matches!(m.body,Body::Arranger(_)) =>
                crate::arranger::command(self,crate::arranger::Hit::Close),
            DHit::Close | DHit::Cancel => {
                if crate::mix_assistant::is_open(self) {
                    return crate::mix_assistant::command(self, crate::mix_assistant::Hit::Close);
                }
                if let Some(reply) = self.escape_reply() {
                    self.answer(reply);
                }
            }
            DHit::Remember => {
                if let Body::Msg(Msg { remember: Some((_, ticked)), .. }) = &mut m.body {
                    *ticked = !*ticked;
                }
            }
            DHit::Button(i) => {
                let a = match &m.body {
                    Body::Msg(msg) => msg.buttons.get(i).copied(),
                    Body::Collaboration(_) | Body::Normalize(_) | Body::StripSilence(_) | Body::TransientSlice(_) | Body::MixPrep(_) | Body::Patch(_) | Body::Arcade(_) | Body::ClipFx(..) | Body::Immersive(_) | Body::VocalAlign(_) | Body::File(_) | Body::Shortcuts(_) | Body::TimeSig(_) | Body::Markers(_) | Body::Project(_) | Body::Headphones(_) | Body::RoutePicker(_) | Body::Arranger(_) | Body::MixAssistant(_) | Body::MixLens(_) | Body::Energy(_) | Body::HowItWas(_) | Body::WhatNow(_) | Body::HowMade(_) | Body::Stems(_) | Body::Mouth(_) | Body::AnalogConsole(_) | Body::MixerInsert(_) | Body::Ai | Body::VoiceAssistant => None,
                };
                if let Some(a) = a {
                    self.answer(Reply::Button(a));
                }
            }
            // Manage shortcuts: Apply keeps the form and closes; a box opens or closes its list; an entry is picked
            // (a swap within its group, `Form::pick`); Reset all fills in the defaults.
            DHit::Apply => self.answer(Reply::Button(Answer::Ok)),
            DHit::ClipFx(c)=>crate::clip_effects::command(self,c),
            DHit::Immersive(hit)=>crate::immersive::press(self,hit,x,y),
            DHit::Patch(c)=>crate::ml_patch::command(self,c),
            DHit::Arcade(c)=>crate::arcade::command(self,c),
            DHit::Normalize(c)=>crate::clip_normalize::command(self,c),
            DHit::MixPrep(c) => crate::mix_prep::command(self, c),
            DHit::StripSilence(c)=>crate::strip_silence::command(self,c),
            DHit::TransientSlice(c) => crate::playlist::transients::command(self, c),
            DHit::VocalAlign(c) => crate::vocal_align::command(self, c),
            DHit::CommandShortcut(i)=>{if let Body::Shortcuts(f)=&mut m.body{f.capture=Some(i);f.open=None;f.notice="Press a shortcut. Backspace clears; Esc cancels.".into();}}
            DHit::CommandPage=>{if let Body::Shortcuts(f)=&mut m.body{f.page=(f.page+1)%crate::shortcuts::COMMANDS.len().div_ceil(crate::shortcuts::COMMAND_PAGE);f.capture=None;}}
            DHit::SamplePreview => {
                if let Body::File(f)=&mut m.body {f.preview=!f.preview;if !f.preview {crate::browser_preview::dismiss(self);}else{f.preview_last=None;}}
            }
            DHit::Shortcut(_) | DHit::ShortcutChoice(_) | DHit::ResetAll => {
                let Body::Shortcuts(f) = &mut m.body else { return };
                match h {
                    DHit::Shortcut(row) => f.open = if f.open == Some(row) { None } else { Some(row) },
                    DHit::ShortcutChoice(v) => {
                        if let Some(row) = f.open.take() {
                            if row == crate::shortcuts::ROWS.len() {
                                if v < crate::shortcuts::PROFILE_CHOICES.len() { f.profile = v; }
                            } else {
                                f.pick(row, v);
                            }
                        }
                    }
                    _ => f.reset(),
                }
            }
            // The time signature dialog (spec: ui/pattern-time-signature.md §1-2).
            DHit::SigNumerator => {
                if let Body::TimeSig(f) = &mut m.body {
                    f.num.select_all();
                }
            }
            DHit::SigValue(den) => self.sig_list(den),
            DHit::Accept if matches!(&m.body, Body::MixerInsert(form) if form.count().is_some()) =>
                self.answer(Reply::Button(Answer::Ok)),
            DHit::Accept if matches!(&m.body, Body::TimeSig(f) if f.numerator().is_some()) || matches!(&m.body, Body::Markers(_)) =>
                self.answer(Reply::Button(Answer::Ok)),
            // Prepare for performance mode's Marker settings (spec: ui/performance-mode.md §1).
            DHit::MarkerValue(spacing) => self.marker_list(spacing),
            // Rename project, Save as and New project: a part that closes the form answers it.
            DHit::Form(h) => {
                if let Some(reply) = self.form_click(h) {
                    self.answer(reply);
                }
            }
            _ => {
                let Some(f) = self.top_file() else { return };
                let out = match h {
                    DHit::Back => {
                        f.go_back();
                        Outcome::Stay
                    }
                    DHit::Up => {
                        f.up();
                        Outcome::Stay
                    }
                    DHit::NewFolder => {
                        f.new_folder();
                        Outcome::Stay
                    }
                    DHit::PathField => {
                        if f.focus != Focus::Path {
                            f.focus = Focus::Path;
                            f.path.select_all();
                        }
                        Outcome::Stay
                    }
                    DHit::NameField => {
                        f.focus = Focus::Name;
                        f.list_focus = false;
                        Outcome::Stay
                    }
                    DHit::Place(i) => {
                        if let Some(p) = f.places.get(i).map(|p| p.path.clone()) {
                            f.go(p);
                        }
                        Outcome::Stay
                    }
                    DHit::ToggleFavorite => {
                        f.toggle_favorite();
                        Outcome::Stay
                    }
                    DHit::RemoveFavorite(i) => {
                        f.remove_favorite(i);
                        Outcome::Stay
                    }
                    DHit::Row(i) => f.click_row(i),
                    DHit::Header(by) => {
                        f.sort_by(by);
                        Outcome::Stay
                    }
                    DHit::List => {
                        f.sel = None;
                        f.list_focus = false;
                        Outcome::Stay
                    }
                    DHit::Bar | DHit::PlacesBar => {
                        let places = h == DHit::PlacesBar;
                        let (v, total, s0) = if places {
                            (f.places_view.get(), f.places_height(), f.places_scroll)
                        } else {
                            (f.view.get(), f.entries.len() as f32 * ROW_H, f.scroll)
                        };
                        let ratio = if v.h > 0.0 { total / v.h } else { 0.0 };
                        self.drag = Some(Drag::DialogBar { y0: y, s0, ratio, places });
                        Outcome::Stay
                    }
                    DHit::Filter => {
                        f.filter_open = !f.filter_open;
                        Outcome::Stay
                    }
                    DHit::FilterItem(i) => {
                        f.set_filter(i);
                        Outcome::Stay
                    }
                    DHit::Accept if f.focus == Focus::Path => {
                        f.path_enter();
                        Outcome::Stay
                    }
                    DHit::Accept => f.accept(),
                    _ => Outcome::Stay,
                };
                self.file_outcome(out);
            }
        }
    }

    /// A key press while a dialog is open (repeats included).
    pub(crate) fn dialog_key(&mut self, key: &Key, ctrl: bool, alt: bool) {
        self.invalidate();
        let shift = self.shift;
        let arranger_tool = self.arranger_open().then(||
            crate::arranger::clip_edit::default_tool_key(key, ctrl, alt, shift)
                .filter(|_| crate::input_bindings::arranger_keys(&self.state, key, ctrl, alt, shift).is_none())
        ).flatten();
        let Some(m) = self.state.dialogs.last_mut() else { return };
        match &mut m.body {
            Body::Collaboration(_)=>crate::collaboration::key(self,key,ctrl,alt),
            Body::Normalize(_)=>{crate::clip_normalize::key(self,key,ctrl,alt);}
            Body::MixPrep(_) => crate::mix_prep::key(self, key, ctrl, alt, self.shift),
            Body::StripSilence(_)=>{crate::strip_silence::key(self,key,ctrl,alt);}
            Body::TransientSlice(_) => crate::playlist::transients::key(self, key),
            Body::VocalAlign(_) => { if matches!(key, Key::Named(NamedKey::Escape)) { self.answer(Reply::Button(Answer::Cancel)); } }
            Body::Patch(_)=>crate::ml_patch::key(self,key,ctrl,alt),
            Body::Arcade(_)=>crate::arcade::key(self,key,ctrl,alt),
            Body::HowItWas(_) => crate::how_it_was::key(self, key),
            Body::WhatNow(_) => crate::what_now::key(self, key),
            Body::HowMade(_) => crate::how_made::key(self, key),
            Body::Stems(_) => crate::stem_separation::key(self, key),
            Body::ClipFx(..) | Body::Immersive(_) | Body::Ai | Body::VoiceAssistant | Body::MixLens(_) | Body::Energy(_) | Body::Mouth(_) => {
                if matches!(key, Key::Named(NamedKey::Escape)) { self.answer(Reply::Button(Answer::Cancel)); }
            }
            Body::MixerInsert(form) => match key {
                Key::Named(NamedKey::Escape) => self.answer(Reply::Button(Answer::Cancel)),
                Key::Named(NamedKey::Enter) if form.count().is_some() => self.answer(Reply::Button(Answer::Ok)),
                Key::Character(c) if !ctrl && !c.bytes().all(|b| b.is_ascii_digit()) => {}
                Key::Named(NamedKey::Space) => {}
                _ => { form.field.key_mod(key, ctrl, alt, shift); }
            },
            Body::Arranger(f) if f.band.is_some() => {
                if let Some(action)=f.band.as_mut().unwrap().key(key,ctrl,alt,shift) {
                    crate::arranger::command(self,crate::arranger::Hit::Band(action));
                }
            }
            Body::Arranger(f) if f.rename.is_some() => match key {
                Key::Named(NamedKey::Escape|NamedKey::Enter)=>crate::arranger::command(self,crate::arranger::Hit::FinishRename(matches!(key,Key::Named(NamedKey::Enter)))),
                _=>{f.rename.as_mut().unwrap().key_limited(key,ctrl,alt,shift,64);}
            },
            Body::Arranger(f) if f.styles_open() => {
                if matches!(key, Key::Named(NamedKey::Escape)) {
                    crate::arranger::styles_back(self);
                } else {
                    f.rhythm_search_key(key, ctrl, alt, shift);
                }
            }
            Body::Arranger(f) if f.rhythm_search_open() => {
                if matches!(key, Key::Named(NamedKey::Escape)) {
                    crate::arranger::command(self, crate::arranger::Hit::Menu(None));
                } else {
                    f.rhythm_search_key(key, ctrl, alt, shift);
                }
            }
            Body::Arranger(f) if f.edits_clips()
                && let Some(tool) = arranger_tool
                && (!f.note_editor_focused() || matches!(tool, crate::playlist::PlTool::Paint | crate::playlist::PlTool::Slice)) =>
            {
                if let Some(hit)=crate::arranger::clip_edit::tool_hit(tool) {
                    crate::arranger::command(self,hit);
                }
            }
            Body::Arranger(f) if f.menu_open() => {
                if matches!(key, Key::Named(NamedKey::Escape)) {
                    crate::arranger::command(self, crate::arranger::Hit::Menu(None));
                }
            }
            Body::Arranger(f) if f.tools_open() => match key {
                Key::Named(NamedKey::Escape) => crate::arranger::tools_back(self),
                Key::Named(NamedKey::Enter) => crate::arranger::tools_preview(self),
                _ => {}
            },
            Body::Arranger(_) if matches!(key,Key::Named(NamedKey::Escape)) && matches!(self.drag,Some(Drag::ArrangerChordMarquee)) => {
                crate::arranger::chord_chart::finish_marquee(self,true);
            }
            Body::Arranger(_) if matches!(key,Key::Named(NamedKey::Escape)) && matches!(self.drag,Some(Drag::ArrangerMarquee{..})) => {
                crate::arranger::clip_edit::finish(self,true);
            }
            Body::Arranger(_) if matches!(key,Key::Named(NamedKey::Escape)) && matches!(self.drag,Some(Drag::ArrangerNotes)) => {
                crate::arranger::note_editor::cancel(self);
            }
            Body::Arranger(f) if matches!(key, Key::Named(NamedKey::Escape))
                && matches!(self.drag, Some(Drag::ArrangerEdit { .. } | Drag::ArrangerStyle { .. } | Drag::ArrangerChord { .. } | Drag::ArrangerResizeEdge { .. } | Drag::ArrangerChordBrush{..})) => {
                self.drag = None;
                f.drag_label = None;
                f.set_drag_preview(None, None);
                f.edge_preview=None;
                f.chord_drag(None);
                self.invalidate();
            }
            Body::Arranger(f) if f.note_editor_focused() => {
                if !crate::arranger::note_editor::keyboard(self,key,ctrl,alt) {
                    use crate::arranger::Hit;
                    match key {
                        Key::Named(NamedKey::Escape) if !crate::arranger::note_editor::cancel(self) =>
                            crate::arranger::command(self,Hit::Close),
                        Key::Named(NamedKey::Space) if self.transport.preview_status().0 =>
                            crate::arranger::command(self,Hit::Stop),
                        Key::Named(NamedKey::Enter | NamedKey::Space) =>
                            crate::arranger::command(self,Hit::PreviewBar),
                        _ => {}
                    }
                }
            }
            Body::Arranger(f) if f.chord_editor_focused() => {
                crate::arranger::chord_chart::key(self,key,ctrl,alt,shift);
            }
            Body::Arranger(f) if ctrl && !f.edits_clips() && f.section_drag() && matches!(key,Key::Character(k) if matches!(k.to_lowercase().as_str(),"c"|"x"|"v"|"z"|"y")) => {
                if let Key::Character(k) = key {
                    use crate::arranger::Hit;
                    crate::arranger::command(self, match k.to_lowercase().as_str() { "z" if !shift => Hit::UndoSection, "z"|"y" => Hit::RedoSection, "x" => Hit::CutSection, "v" => Hit::PasteSection, _ => Hit::CopySection });
                }
            }
            Body::Arranger(f) if f.edits_clips() => {
                crate::arranger::clip_edit::keyboard(self,key,ctrl,alt,shift);
            }
            Body::Arranger(_) => match key {
                Key::Named(NamedKey::Escape) => crate::arranger::command(self, crate::arranger::Hit::Close),
                Key::Named(NamedKey::Enter) if shift => crate::arranger::command(self, crate::arranger::Hit::PreviewBar),
                Key::Named(NamedKey::Enter) => crate::arranger::command(self, crate::arranger::Hit::Preview),
                _ => {}
            },
            Body::AnalogConsole(_) => match key {
                Key::Named(NamedKey::Escape) => crate::analog_console::hit(self, crate::analog_console::Hit::Close),
                Key::Named(NamedKey::Enter) => crate::analog_console::hit(self, crate::analog_console::Hit::Apply),
                _ => {}
            },
            Body::MixAssistant(_) => {
                use crate::mix_assistant::Hit;
                match key {
                    Key::Named(NamedKey::Escape) => crate::mix_assistant::command(self, Hit::Close),
                    Key::Named(NamedKey::Enter) => crate::mix_assistant::primary(self),
                    Key::Named(NamedKey::PageDown) => crate::mix_assistant::command(self, Hit::Page(true)),
                    Key::Named(NamedKey::PageUp) => crate::mix_assistant::command(self, Hit::Page(false)),
                    _ => {}
                }
            }
            Body::RoutePicker(f)=>{
                if matches!(key,Key::Named(NamedKey::Escape)){self.answer(Reply::Button(Answer::Cancel));}
                else if matches!(key, Key::Named(NamedKey::Enter)) && (f.prep.is_some() || f.band.is_some()) {
                    let query = f.search.text.trim();
                    let choice = if query.eq_ignore_ascii_case("auto") {
                        Some(crate::mix_prep::Destination::Auto)
                    } else if query.eq_ignore_ascii_case("new") {
                        Some(crate::mix_prep::Destination::New)
                    } else {
                        query.parse::<u16>().ok().or_else(|| match f.shown.as_slice() {
                            [i] => Some(f.tracks[*i].index),
                            _ => None,
                        }).map(crate::mix_prep::Destination::Track)
                    };
                    if f.band.is_some(){
                        match choice{
                            Some(crate::mix_prep::Destination::Auto)=>crate::arranger::band::picked(self,None),
                            Some(crate::mix_prep::Destination::Track(id))=>crate::arranger::band::picked(self,Some(id)),
                            _=>{}
                        }
                    } else if let Some(choice) = choice { crate::mix_prep::pick_destination(self, choice); }
                }
                else if f.search.key_mod(key,ctrl,alt,shift){f.filter();}
            }
            Body::Headphones(f) => {
                match key {
                    Key::Named(NamedKey::Escape)=>self.answer(Reply::Button(Answer::Cancel)),
                    Key::Named(NamedKey::Enter)=>{let i=f.results.get(f.selected).copied();if let Some(i)=i {crate::headphones::select(self,i);}},
                    Key::Named(NamedKey::ArrowUp | NamedKey::ArrowDown | NamedKey::PageUp | NamedKey::PageDown)=>{
                        let d=match key {Key::Named(NamedKey::ArrowUp)=>-1,Key::Named(NamedKey::ArrowDown)=>1,Key::Named(NamedKey::PageUp)=>-10,_=>10};
                        f.selected=f.selected.saturating_add_signed(d).min(f.results.len().saturating_sub(1));
                        if f.selected<f.scroll {f.scroll=f.selected;} else if f.selected>=f.scroll+10 {f.scroll=f.selected-9;}
                    },
                    _=>{if f.search.key_mod(key,ctrl,alt,shift) {f.filter();}}
                }
            }
            Body::Msg(msg) => {
                let n = msg.buttons.len().max(1);
                let press = match key {
                    Key::Named(NamedKey::Tab) => {
                        msg.focus = if shift { (msg.focus + n - 1) % n } else { (msg.focus + 1) % n };
                        None
                    }
                    Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowUp) => {
                        msg.focus = msg.focus.saturating_sub(1);
                        None
                    }
                    Key::Named(NamedKey::ArrowRight | NamedKey::ArrowDown) => {
                        msg.focus = (msg.focus + 1).min(n - 1);
                        None
                    }
                    Key::Named(NamedKey::Escape) => Some(msg.escape()),
                    // It only waits for a work: a key meant for something else, the space bar above all, does not stop it.
                    _ if msg.buttons == [Answer::Cancel] => None,
                    Key::Named(NamedKey::Enter | NamedKey::Space) => msg.buttons.get(msg.focus).copied(),
                    Key::Character(c) if !ctrl => {
                        let c = c.chars().next().map(|c| c.to_ascii_lowercase());
                        (0..msg.buttons.len()).find(|&i| Some(accel(msg.label(i))) == c).map(|i| msg.buttons[i])
                    }
                    _ => None,
                };
                if let Some(a) = press {
                    self.answer(Reply::Button(a));
                }
            }
            Body::File(f) => match file_key(f, key, ctrl, alt, shift) {
                FileKey::Nothing => {}
                FileKey::Outcome(o) => self.file_outcome(o),
                FileKey::Cancel => self.answer(Reply::File(None)),
            },
            // Manage shortcuts: Esc closes an open list, else the window (as its ×).
            Body::Shortcuts(f) => {
                if f.capture_key(key,ctrl,alt,shift){return;}
                if matches!(key, Key::Named(NamedKey::Escape)) && f.open.take().is_none() {
                    self.answer(Reply::Button(Answer::Cancel));
                }
            }
            // Esc closes an open value list first, then the dialog (as its ×); Enter presses Accept, its only button.
            Body::Markers(_) => match key {
                Key::Named(NamedKey::Escape) if self.state.playlist.popup.is_some() => self.state.playlist.popup = None,
                Key::Named(NamedKey::Escape) => self.answer(Reply::Button(Answer::Cancel)),
                Key::Named(NamedKey::Enter) if self.state.playlist.popup.is_none() => self.answer(Reply::Button(Answer::Ok)),
                _ => {}
            },
            Body::TimeSig(f) => {
                let list = self.state.playlist.popup.is_some();
                match key {
                    Key::Named(NamedKey::Escape) if list => self.state.playlist.popup = None,
                    Key::Named(NamedKey::Escape) => self.answer(Reply::Button(Answer::Cancel)),
                    Key::Named(NamedKey::Enter) if !list && f.numerator().is_some() =>
                        self.answer(Reply::Button(Answer::Ok)),
                    Key::Character(c) if !ctrl && !c.bytes().all(|b| b.is_ascii_digit()) => {}
                    Key::Named(NamedKey::Space) => {}
                    _ if !list => { f.num.key_limited(key, ctrl, alt, shift, 8); }
                    _ => {}
                }
            }
            Body::Project(_) => {
                if let Some(reply) = self.form_key(key, ctrl, alt) {
                    self.answer(reply);
                }
            }
        }
    }

    pub(crate) fn sample_dialog_preview(&mut self) {
        let Some(Modal{body:Body::File(f),..})=self.state.dialogs.last_mut() else{return};
        if !matches!(f.then,Then::RackSample(_) | Then::BrowserSample)||!f.preview{return;}
        let path=f.sel.and_then(|i|f.entries.get(i)).filter(|e|!e.dir).map(|e|f.dir.join(&e.name));
        if path==f.preview_last{return;}
        f.preview_last=path.clone();
        if let Some(path)=path.filter(|p|p.extension().is_some_and(|e|["wav","mp3","flac","ogg","aif","aiff","wv","rx2","rex","rcy"].iter().any(|x|e.eq_ignore_ascii_case(x)))) {
            self.preview_sample(&path.to_string_lossy());
        }else{crate::browser_preview::dismiss(self);}
    }

    /// The wheel over a dialog scrolls the folder shortcuts or the file list.
    pub(crate) fn dialog_wheel(&mut self, dy: f32) {
        if crate::project_merge::wheel(self, dy) { return; }
        if crate::immersive::wheel(self, dy) { return; }
        if matches!(self.state.dialogs.last().map(|m| &m.body), Some(Body::Arcade(_))) {
            return crate::arcade::wheel(self, dy);
        }
        if matches!(self.state.dialogs.last().map(|d| &d.body), Some(Body::MixPrep(_))) {
            crate::mix_prep::wheel(self, dy);
            return;
        }
        if let Some(Modal { body: Body::MixAssistant(form), .. }) = self.state.dialogs.last_mut() {
            form.scroll((-dy * 3.0).round() as isize);
            self.invalidate();
            return;
        }
        if let Some(Modal{body:Body::RoutePicker(f),..})=self.state.dialogs.last_mut(){f.scroll((-dy).round() as isize);self.invalidate();return;}

        if let Some(Modal{body:Body::Headphones(f),..})=self.state.dialogs.last_mut(){f.scroll((-dy*3.).round() as isize);self.invalidate();return;}

        let (x, y) = self.mouse;
        if let Some(f) = self.top_file() {
            if f.places_view.get().contains(x, y) {
                f.scroll_places(f.places_scroll - dy * 3.0 * crate::filedlg::PLACE_H);
            } else {
                f.scroll -= dy * 3.0 * ROW_H;
                f.clamp_scroll();
            }
            self.invalidate();
        }
    }

    /// A file dropped on the window while a dialog is open: the file dialog goes there.
    pub(crate) fn dialog_drop(&mut self, p: PathBuf) {
        if let Some(f) = self.top_file() {
            f.dropped(&p);
            self.invalidate();
        }
    }

    /// Drags the top dialog by its caption to top-left (x, y), kept inside the window.
    pub(crate) fn dialog_drag(&mut self, x: f32, y: f32) {
        let (sw, sh) = self.state.screen;
        if let Some(m) = self.state.dialogs.last_mut() {
            let r = m.rect.get();
            m.at = Some((x.min(sw - r.w).max(0.0).round(), y.min(sh - r.h).max(0.0).round()));
            self.invalidate();
        }
    }

    /// Drags one of the file dialog scroll bars.
    pub(crate) fn dialog_scroll(&mut self, scroll: f32, places: bool) {
        if let Some(f) = self.top_file() {
            if places {
                f.scroll_places(scroll);
            } else {
                f.scroll = scroll;
                f.clamp_scroll();
            }
            self.invalidate();
        }
    }

    /// The top message box's title and text.
    #[cfg(test)]
    pub fn top_message(&self) -> Option<(String, String)> {
        match &self.state.dialogs.last()?.body {
            Body::Msg(m) => Some((m.title.clone(), m.plain())),
            Body::Collaboration(_) | Body::Normalize(_) | Body::StripSilence(_) | Body::TransientSlice(_) | Body::MixPrep(_) | Body::Patch(_) | Body::Arcade(_) | Body::ClipFx(..) | Body::Immersive(_) | Body::VocalAlign(_) | Body::File(_) | Body::Shortcuts(_) | Body::TimeSig(_) | Body::Markers(_) | Body::Project(_) | Body::Headphones(_) | Body::RoutePicker(_) | Body::Arranger(_) | Body::MixAssistant(_) | Body::MixLens(_) | Body::Energy(_) | Body::HowItWas(_) | Body::WhatNow(_) | Body::HowMade(_) | Body::Stems(_) | Body::Mouth(_) | Body::AnalogConsole(_) | Body::MixerInsert(_) | Body::Ai | Body::VoiceAssistant => None,
        }
    }
}

/// Tests answer file dialogs without showing them: each one is counted and gets the answer set with `answer` (default:
/// cancelled), and unsaved changes are not asked about. `live(true)` shows them as the user sees them instead.
#[cfg(test)]
pub mod fake {
    use std::{cell::RefCell, path::PathBuf};

    #[derive(Default)]
    struct Files {
        picks: u32,
        saves: u32,
        answer: Option<PathBuf>,
        live: bool,
    }

    thread_local! {
        static FILES: RefCell<Files> = RefCell::default();
    }

    /// The path the next file dialog on this thread returns.
    pub fn answer(path: Option<PathBuf>) {
        FILES.with_borrow_mut(|f| f.answer = path);
    }

    /// File dialogs answered on this thread so far: (open and folder, save).
    pub fn shown() -> (u32, u32) {
        FILES.with_borrow(|f| (f.picks, f.saves))
    }

    /// Dialogs on this thread are shown and answered through the UI; unsaved changes are asked about.
    pub fn live(on: bool) {
        FILES.with_borrow_mut(|f| f.live = on);
    }

    pub fn is_live() -> bool {
        FILES.with_borrow(|f| f.live)
    }

    pub(super) fn take(save: bool) -> Option<PathBuf> {
        FILES.with_borrow_mut(|f| {
            if save {
                f.saves += 1;
            } else {
                f.picks += 1;
            }
            f.answer.take()
        })
    }
}

#[cfg(test)] mod community_preview_tests {
    use super::*;
    #[test]
    fn video_picker_narrows_names_and_accepts_a_unique_match() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path();
        std::fs::create_dir(base.join("Scenes")).unwrap();
        for name in ["North Scene.mp4", "South Scene.mov", "North Scene.txt"] {
            std::fs::write(base.join(name), []).unwrap();
        }
        let mut app = App::new(None);
        fake::live(true);
        crate::scoring::run(&mut app, crate::scoring::Command::ImportVideoAt(0.));
        let Body::File(f) = &mut app.state.dialogs.last_mut().unwrap().body else { panic!("expected Open video dialog") };
        f.go(base.to_owned());
        let shown = |f: &FileDlg| f.entries.iter().map(|e| e.name.clone()).collect::<Vec<_>>();
        let enter = Key::Named(winit::keyboard::NamedKey::Enter);
        let all = Key::Character("a".into());
        file_key(f, &Key::Character("ScEnE".into()), false, false, false);
        assert_eq!(shown(f), ["Scenes", "North Scene.mp4", "South Scene.mov"]);
        assert!(matches!(file_key(f, &enter, false, false, false), FileKey::Outcome(crate::filedlg::Outcome::Stay)));
        file_key(f, &Key::Character(" north".into()), false, false, false);
        assert_eq!(shown(f), ["Scenes", "North Scene.mp4"]);
        let FileKey::Outcome(crate::filedlg::Outcome::Done(path)) = file_key(f, &enter, false, false, false) else { panic!("expected unique match") };
        assert_eq!(path, base.join("North Scene.mp4"));
        file_key(f, &all, true, false, false);
        file_key(f, &Key::Named(winit::keyboard::NamedKey::Backspace), false, false, false);
        assert_eq!(shown(f), ["Scenes", "North Scene.mp4", "South Scene.mov"]);
        file_key(f, &Key::Character("missing".into()), false, false, false);
        assert_eq!(shown(f), ["Scenes"]);
        f.go(base.join("Scenes"));
        assert_eq!(f.name.text, "");
        f.go_back();
        f.name.set(&base.join("South Scene.mov").to_string_lossy());
        f.name_changed();
        assert_eq!(shown(f), ["Scenes", "North Scene.mp4", "South Scene.mov"]);
        assert!(matches!(file_key(f, &enter, false, false, false), FileKey::Outcome(crate::filedlg::Outcome::Done(path)) if path == base.join("South Scene.mov")));
        app.answer(Reply::File(None));
        crate::settings_file::set_flag(crate::scoring::video::FILE_NAME_FILTER, false);
        crate::scoring::run(&mut app, crate::scoring::Command::ImportVideoAt(0.));
        let Body::File(f) = &mut app.state.dialogs.last_mut().unwrap().body else { panic!("expected Open video dialog") };
        f.go(base.to_owned());
        file_key(f, &Key::Character("north".into()), false, false, false);
        assert_eq!(shown(f), ["Scenes", "North Scene.mp4", "South Scene.mov"]);
        fake::live(false);
    }

    #[test] fn community_sampler_preview_cancel_keeps_channel() {
        let mut app=App::new(None);app.state.session.project=crate::locked::Locked::new(crate::app::test_project());
        let before=app.state.project.clone();
        let mut f=crate::filedlg::FileDlg::new(crate::filedlg::Mode::Open,"Load sample","audio",Then::RackSample(0));
        f.dir=std::env::temp_dir();f.entries=vec![crate::filedlg::Entry{name:"lemon-preview-test.wav".into(),dir:false,size:0,modified:None}];f.sel=Some(0);
        app.state.dialogs.push(Modal::new(Body::File(Box::new(f))));
        // Queue decoding only: never open an audio device in this test.
        app.sample_dialog_preview();assert!(app.state.browser_preview.path.is_some());
        assert_eq!(app.state.project,before);
        app.answer(Reply::File(None));
        assert!(app.state.browser_preview.path.is_none());assert!(!app.state.browser_preview.busy());
        assert_eq!(app.state.project,before);assert!(app.state.sample_loads.is_empty());
    }
}

#[cfg(test)]
#[path = "dialog_workflow_tests.rs"]
mod workflow_tests;
