// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Community theme library. The network only sees portable visual settings and
//! the two public labels. Applying is an explicit action, independent of browsing.
use crate::{
    app::{Action, App, State, Ui},
    icons::Icon,
    theme_library::{NameEdit, NameTarget},
    views::browser::{Item, Row},
};
use os_theme::{Color, Design, Palette, fl};
use os_ui::{Font, Rect};
use serde::Deserialize;
use serde_json::json;
use std::{
    io::{Read, Write},
    path::Path,
    sync::mpsc,
    time::Duration,
};

pub const VISIBLE: &str = "visible_shared-themes";
pub const SHARE: &str = "Share theme";
pub const TAB: usize = 14;
pub const HEADER: f32 = 34.;
pub const HEIGHT: f32 = 80.;
/// The shared library's address. ML Studio's library is on ML Studio's own server, which AQUILA never contacts, so
/// AQUILA has none: the Themes tab and Share theme are hidden (`visible`).
const ENDPOINT: Option<&str> = None;
const UPGRADE: &str = "Update AQUILA to use this theme.";
const SAVE_ERROR: &str = "Could not save this theme.";
const INVALID: &str = "Invalid theme data. Refresh and try again.";
const OFFLINE: &str = "Library offline. Try again later.";
const KEY_ERROR: &str = "Cannot access your theme sharing key.";
type Result<T> = std::result::Result<T, &'static str>;

pub fn visible() -> bool {
    ENDPOINT.is_some() && crate::workspace_visibility::shown(VISIBLE)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Refresh,
    Apply(u64),
    Remove(u64),
    Confirm(u64),
    Cancel,
}

#[derive(Clone, Deserialize)]
struct Entry {
    id: u64,
    name: String,
    author: String,
    icon: [u32; 5],
    mine: bool,
}
#[derive(Deserialize)]
struct Catalog {
    items: Vec<serde_json::Value>,
}
#[derive(Deserialize)]
struct Download {
    text: String,
}
enum Job {
    Refresh,
    Share {
        name: String,
        author: String,
        text: String,
    },
    Use(Entry),
    Remove(u64),
}
enum Reply {
    List(Vec<Entry>),
    Theme(Entry, String),
}
#[derive(Default)]
pub struct Library {
    items: Vec<Entry>,
    pending: Option<mpsc::Receiver<Result<Reply>>>,
    sharing: bool,
    removing: bool,
    status: Option<&'static str>,
    confirm: Option<u64>,
    pub author: String,
}
impl Library {
    pub fn sharing(&self) -> bool {
        self.sharing
    }
}

// Canonicalize on BOTH sides of the network. Never pass an arbitrary theme file
// to the renderer or re-emit its comments, paths, fonts, images or private data.
fn portable_field(key: &str, v: &str) -> bool {
    if v.is_empty() || v.len() > 64 || v.chars().any(char::is_control) {
        return false;
    }
    if key == fl::COLORS_KEY {
        return matches!(v, "Lemon" | "Citrus");
    }
    if let Some(style) = key.strip_prefix("MLStudioStyle.") {
        if crate::advanced_theme::portable_style(style, v) {
            return true;
        }
        let role = style
            .strip_prefix("icon-")
            .or_else(|| style.strip_prefix("cursor-"));
        if let Some(role) = role {
            let field = if let Some((id, part)) = role.split_once('-') {
                if id.parse::<u8>().is_err() {
                    return false;
                }
                part
            } else {
                role
            };
            return match field {
                "color" => Color::parse(v).is_some(),
                "family" | "mixing" | "size" => v.parse::<u8>().is_ok(),
                _ => false,
            };
        }
        return style == "ui-font" && v.parse::<u8>().is_ok_and(|n| matches!(n, 0..=3 | 5..=7));
    }
    if !key.starts_with("MLStudio") && key.contains('.') {
        return false;
    }
    let mixer = key.strip_prefix("MLStudioMixer.").unwrap_or(key);
    let mixer = ["Original.", "CleanModern.", "Analog."]
        .into_iter()
        .find_map(|s| mixer.strip_prefix(s))
        .unwrap_or(mixer);
    if let Some(color) = mixer.strip_prefix("MLStudioColor.") {
        return Palette::NAMES.contains(&color)
            && matches!(v.len(), 7 | 9)
            && v.starts_with('#')
            && Color::parse(v).is_some();
    }
    if mixer == "MLStudioMixerSkin" {
        return matches!(v, "0" | "1");
    }
    if key.starts_with("MLStudioMixer.") {
        return mixer.split_once('.').is_some_and(|(part, field)| {
            matches!(part, "Knob" | "Fader" | "Button" | "Meter" | "Panel")
                && matches!(field, "Use" | "Inherit" | "Style" | "Detail" | "Edge")
                && v.parse::<u8>().is_ok()
        });
    }
    let k = key.to_ascii_lowercase();
    let indexed = |prefix: &str, max: u8| {
        k.strip_prefix(prefix)
            .and_then(|n| n.parse::<u8>().ok())
            .is_some_and(|i| i < max)
    };
    if !matches!(
        k.as_str(),
        "hue"
            | "saturation"
            | "lightness"
            | "contrast"
            | "text"
            | "textcolor"
            | "selected"
            | "highlight"
            | "mute"
            | "option"
            | "stepeven"
            | "stepodd"
            | "overrideclips"
            | "lightmode"
            | "backmode"
            | "backcolor"
            | "prgridback"
            | "prgridcustom"
            | "prgridcontrast"
            | "plgridback"
            | "plgridcustom"
            | "plgridcontrast"
            | "eegridback"
            | "eegridcustom"
            | "eegridcontrast"
    ) && !indexed("meter", 6)
        && !indexed("wavespc", 6)
        && !indexed("waveclr", 6)
        && !indexed("notecolor", 16)
    {
        return false;
    }
    v.bytes()
        .all(|c| c.is_ascii_digit() || matches!(c, b'-' | b'.'))
        && v.parse::<f64>().is_ok_and(|n| {
            n.abs()
                <= if matches!(
                    k.as_str(),
                    "hue" | "saturation" | "lightness" | "contrast" | "text"
                ) {
                    360.
                } else {
                    4294967295.
                }
        })
}
fn portable(text: &str, skin: Design) -> String {
    let mut seen = std::collections::HashSet::new();
    let mut fields = Vec::new();
    let mut out = format!(
        "MLStudioThemeVersion=1\nMLStudioExportSkin={}\n",
        skin.key()
    );
    let branded = fl::rebrand_keys(text);
    for line in branded.trim_start_matches('\u{feff}').lines().rev() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        if key.len() <= 85 && portable_field(key, value) && seen.insert(key.to_ascii_lowercase()) {
            fields.push((key, value));
        }
    }
    for (key, value) in fields.into_iter().rev() {
        out.push_str(key);
        out.push('=');
        out.push_str(value);
        out.push('\n');
    }
    out
}
fn swatches(text: &str) -> [u32; 5] {
    let d = crate::advanced_theme::export_skin(text).unwrap_or(Design::Citrus);
    let p = crate::app::skin_theme(d, "Preview", Some(text)).colors;
    [p.browser_list, p.toolbar, p.grid, p.accent, p.text]
        .map(|c| u32::from_be_bytes([0, c.r, c.g, c.b]))
}
pub fn preview(app: &App) -> [u32; 5] {
    swatches(&portable(&app.editor_source_text(), app.design()))
}

fn valid(s: &str, n: usize) -> bool {
    s.trim() == s
        && s.chars().count() <= n
        && !s.ends_with('.')
        && s.chars().any(char::is_alphanumeric)
        && s.chars().all(|c| {
            c.is_alphanumeric() || " _.'()&+-".contains(c) || ('\u{300}'..='\u{36f}').contains(&c)
        })
}

fn owner(dir: &Path, create: bool) -> Result<Option<String>> {
    let file = dir.join("theme-owner.key");
    if !file.try_exists().map_err(|_| KEY_ERROR)? {
        if !create {
            return Ok(None);
        }
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).map_err(|_| KEY_ERROR)?;
        let token = bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
        std::fs::create_dir_all(dir).map_err(|_| KEY_ERROR)?;
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts.open(&file).map_err(|_| KEY_ERROR)?;
        f.write_all(token.as_bytes())
            .and_then(|_| f.sync_all())
            .map_err(|_| KEY_ERROR)?;
    }
    let token = std::fs::read_to_string(file).map_err(|_| KEY_ERROR)?;
    if token.len() != 64 || !token.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(KEY_ERROR);
    }
    Ok(Some(token))
}
// Schema 1 is additive. Missing values keep the renderer's defaults. Unknown
// visual overrides can be skipped, but private keys and future major versions
// must never enter the profile or replace the active theme.
fn validated_download(raw: &[u8]) -> Result<String> {
    let Download { text } = serde_json::from_slice(raw).map_err(|_| INVALID)?;
    if text.len() > 49152 || !text.ends_with('\n') {
        return Err(INVALID);
    }
    let mut lines = text.lines();
    let version = lines
        .next()
        .and_then(|s| s.strip_prefix("MLStudioThemeVersion="))
        .and_then(|v| v.parse::<u32>().ok())
        .ok_or(INVALID)?;
    if version > 1 {
        return Err(UPGRADE);
    }
    if version != 1 {
        return Err(INVALID);
    }
    let skin = lines
        .next()
        .and_then(|s| s.strip_prefix("MLStudioExportSkin="))
        .ok_or(INVALID)?;
    let design = Design::parse(skin).ok_or(UPGRADE)?;
    let mut seen = std::collections::HashSet::new();
    let mut compatible = false;
    for line in lines {
        let (key, value) = line.split_once('=').ok_or(INVALID)?;
        if key.len() > 85
            || value.len() > 64
            || !key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            || value.chars().any(char::is_control)
            || !seen.insert(key.to_ascii_lowercase())
            || seen.len() > 898
        {
            return Err(INVALID);
        }
        if portable_field(key, value) {
            compatible = true;
            continue;
        }
        if let Some(token) = key.strip_prefix("MLStudioColor.") {
            if !Palette::NAMES.contains(&token) && Color::parse(value).is_some() {
                continue;
            }
        }
        if key.starts_with("MLStudioStyle.") && !value.is_empty() {
            continue;
        }
        return Err(INVALID);
    }
    if !compatible {
        return Err(UPGRADE);
    }
    Ok(portable(&text, design))
}

fn request(job: Job, dir: &Path) -> Result<Reply> {
    let endpoint = ENDPOINT.ok_or(OFFLINE)?;
    let payload = match &job {
        Job::Refresh => json!({"action":"list"}),
        Job::Share { name, author, text } => {
            json!({"action":"share","name":name,"author":author,"text":text,"icon":swatches(text)})
        }
        Job::Use(e) => json!({"action":"get","id":e.id}),
        Job::Remove(id) => json!({"action":"remove","id":id}),
    };
    let agent = ureq::AgentBuilder::new()
        .redirects(0)
        .timeout(Duration::from_secs(12))
        .build();
    let mut req = agent
        .post(endpoint)
        .set("Content-Type", "application/json")
        .set("User-Agent", "AQUILA-Themes/1");
    if !matches!(job, Job::Use(_))
        && let Some(key) = owner(dir, matches!(job, Job::Share { .. }))?
    {
        req = req.set("X-ML-Theme-Key", &key);
    }
    let res = req
        .send_bytes(&serde_json::to_vec(&payload).map_err(|_| INVALID)?)
        .map_err(|err| match err {
            ureq::Error::Status(409, _) => "You shared this name already. Choose another.",
            ureq::Error::Status(429, _) => "Sharing limit reached. Try again later.",
            ureq::Error::Status(404, _) => "Theme unavailable. Refresh the list.",
            ureq::Error::Status(400 | 413, _) => "Check the names and theme format.",
            ureq::Error::Status(507, _) => "Theme library is full.",
            _ => OFFLINE,
        })?;
    if res.status() != 200 {
        return Err(OFFLINE);
    }
    let mut bytes = Vec::new();
    res.into_reader()
        .take(524289)
        .read_to_end(&mut bytes)
        .map_err(|_| OFFLINE)?;
    if bytes.len() > 524288 {
        return Err(INVALID);
    }
    if let Job::Use(entry) = job {
        let text = validated_download(&bytes)?;
        let mut entry = entry;
        entry.name = save_copy(dir, &entry.name, &text)?;
        return Ok(Reply::Theme(entry, text));
    }
    let Catalog { items } = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
    if items.len() > 1000 {
        return Err(INVALID);
    }
    Ok(Reply::List(
        items
            .into_iter()
            .filter_map(|row| serde_json::from_value::<Entry>(row).ok())
            .filter(|e| {
                e.id != 0
                    && valid(&e.name, 48)
                    && valid(&e.author, 32)
                    && e.icon.iter().all(|&c| c <= 0xffffff)
            })
            .collect(),
    ))
}

fn start(app: &mut App, job: Job) -> Result<()> {
    let lib = &mut app.state.shared_themes;
    if lib.pending.is_some() {
        return Err("Please wait for the current request.");
    }
    let dir = crate::app::theme_dir().ok_or(KEY_ERROR)?;
    let sharing = matches!(job, Job::Share { .. });
    let removing = matches!(job, Job::Remove(_));
    let status = match &job {
        Job::Share { author, .. } => {
            lib.author = author.clone();
            "Sharing…"
        }
        Job::Refresh => "Refreshing…",
        Job::Use(_) => "Downloading…",
        Job::Remove(_) => "Removing…",
    };
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("theme-library".into())
        .spawn(move || {
            let _ = tx.send(request(job, &dir));
        })
        .map_err(|_| OFFLINE)?;
    lib.sharing = sharing;
    lib.removing = removing;
    lib.pending = Some(rx);
    lib.status = Some(status);
    lib.confirm = None;
    app.invalidate();
    Ok(())
}

pub fn submit(app: &mut App, edit: &NameEdit) {
    if !visible() || app.state.shared_themes.sharing() {
        return;
    }
    let name = edit.text.text.trim().to_owned();
    let author = edit.author.text.trim().to_owned();
    let result = if !valid(&name, 48) {
        Err("Enter a theme name with 1–48 letters or numbers.")
    } else if !valid(&author, 32) {
        Err("Enter an author with 1–32 letters or numbers.")
    } else {
        let text = portable(&app.editor_source_text(), app.design());
        if text.len() > 49152 || text.lines().count() > 900 {
            Err("Theme exceeds the library limit.")
        } else if text.lines().count() < 3 {
            Err("No portable theme settings found.")
        } else {
            start(app, Job::Share { name, author, text })
        }
    };
    if let Some(e) = app.state.settings.name_edit.as_mut() {
        e.error = result.err();
    }
    app.invalidate();
}

pub fn act(app: &mut App, cmd: Control) {
    if !visible() || app.state.shared_themes.pending.is_some() {
        return;
    }
    let lib = &mut app.state.shared_themes;
    let job = match cmd {
        Control::Refresh => Job::Refresh,
        Control::Apply(id) => {
            let Some(entry) = lib.items.iter().find(|e| e.id == id) else {
                return;
            };
            Job::Use(entry.clone())
        }
        Control::Remove(id) if lib.items.iter().any(|e| e.id == id && e.mine) => {
            lib.confirm = Some(id);
            app.invalidate();
            return;
        }
        Control::Confirm(id) if lib.confirm == Some(id) => Job::Remove(id),
        _ => {
            lib.confirm = None;
            app.invalidate();
            return;
        }
    };
    if let Err(e) = start(app, job) {
        app.state.shared_themes.status = Some(e);
    }
}

// The saved copy behaves exactly like a locally created preset. Never replace
// a built-in or local file, even on a case-insensitive filesystem.
fn save_copy(dir: &Path, original: &str, text: &str) -> Result<String> {
    let themes = dir.join("themes");
    std::fs::create_dir_all(&themes).map_err(|_| SAVE_ERROR)?;
    if !valid(original, 48) {
        return Err(INVALID);
    }
    let mut name = original.to_owned();
    let stem = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_uppercase();
    if matches!(stem.as_str(), "CON" | "AUX" | "PRN" | "NUL")
        || (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.chars().count() == 4
    {
        name = format!("Shared {name}");
    }
    let base = name.clone();
    let mut names = std::collections::HashMap::new();
    for entry in std::fs::read_dir(&themes)
        .map_err(|_| SAVE_ERROR)?
        .flatten()
    {
        let path = entry.path();
        if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("flstheme"))
            && let Some(n) = path.file_stem().and_then(|n| n.to_str())
        {
            names.insert(n.to_lowercase(), path);
        }
    }
    for i in 1..=1000 {
        if i > 1 {
            name = format!("{base} ({i})");
        }
        if Design::ALL
            .iter()
            .any(|d| d.name().eq_ignore_ascii_case(&name))
            || os_theme::presets::PRESETS
                .iter()
                .any(|(n, _)| n.eq_ignore_ascii_case(&name))
        {
            continue;
        }
        if let Some(path) = names.get(&name.to_lowercase()) {
            if std::fs::symlink_metadata(path)
                .is_ok_and(|m| m.is_file() && m.len() == text.len() as u64)
                && std::fs::read_to_string(path).as_deref().ok() == Some(text)
            {
                return Ok(path.file_stem().unwrap().to_string_lossy().into_owned());
            }
            continue;
        }
        let path = themes.join(format!("{name}.flstheme"));
        let mut tmp = tempfile::NamedTempFile::new_in(&themes).map_err(|_| SAVE_ERROR)?;
        tmp.write_all(text.as_bytes()).map_err(|_| SAVE_ERROR)?;
        tmp.persist_noclobber(path).map_err(|_| SAVE_ERROR)?;
        return Ok(name);
    }
    Err(SAVE_ERROR)
}

fn install(app: &mut App, entry: &Entry, text: &str) -> Result<String> {
    let name = &entry.name;
    if app.state.browser_tab != TAB || app.state.settings.open || !visible() {
        if app.state.settings.open && app.state.settings.tab == crate::views::settings::THEME {
            app.reload_themes();
        }
        return Ok(format!("Saved {name} in Theme settings"));
    }
    // Apply the validated in-memory copy, never re-read a file that might
    // have changed while the worker was returning. Keep the prior file on I/O errors.
    let design = crate::advanced_theme::export_skin(text).ok_or(INVALID)?;
    let next = crate::app::skin_theme(design, name, Some(text));
    let dir = crate::app::theme_dir().ok_or(SAVE_ERROR)?;
    let mut tmp = tempfile::NamedTempFile::new_in(&dir).map_err(|_| SAVE_ERROR)?;
    tmp.write_all(text.as_bytes()).map_err(|_| SAVE_ERROR)?;
    tmp.persist(dir.join("current.flstheme"))
        .map_err(|_| SAVE_ERROR)?;
    app.theme_mark(crate::theme_library::Step::Other);
    if app.design() != design {
        crate::app::save_design(design);
    }
    app.theme = next;
    app.state.fl_text = Some(text.to_owned());
    app.state.theme_base = Some(text.to_owned());
    if app.state.featured_palette().is_some() {
        app.set_featured(crate::vintage::Featured::Standard, false);
    } else {
        os_theme::set_current(&app.theme.colors);
    }
    crate::wallpaper::forget();
    Ok(format!("Applied {name} by {}", entry.author))
}

pub fn tick(app: &mut App) {
    if app.state.browser_tab == TAB && !visible() {
        app.browser_act(&Action::BrowserTab(0));
    }
    let lib = &mut app.state.shared_themes;
    let Some(rx) = &lib.pending else { return };
    let result = match rx.try_recv() {
        Ok(reply) => reply,
        Err(mpsc::TryRecvError::Empty) => return,
        Err(_) => Err(OFFLINE),
    };
    let sharing = std::mem::take(&mut lib.sharing);
    let removing = std::mem::take(&mut lib.removing);
    lib.pending = None;
    lib.status = None;
    match result {
        Ok(Reply::List(items)) => {
            lib.items = items;
            if app.state.browser_tab == TAB {
                app.state.browser_scroll = 0.;
            }
            if sharing {
                if app
                    .state
                    .settings
                    .name_edit
                    .as_ref()
                    .is_some_and(|e| e.target == NameTarget::Share)
                {
                    app.state.settings.name_edit = None;
                }
                app.state.message = Some("Theme shared in Browser › Themes".into());
            } else if removing {
                app.state.message = Some("Removed from the shared library".into());
            }
        }
        Ok(Reply::Theme(entry, text)) => {
            app.state.message = Some(install(app, &entry, &text).unwrap_or_else(String::from))
        }
        Err(error) => {
            lib.status = Some(error);
            if sharing
                && let Some(e) = app
                    .state
                    .settings
                    .name_edit
                    .as_mut()
                    .filter(|e| e.target == NameTarget::Share)
            {
                e.error = Some(error);
            }
            app.state.message = Some(error.into());
        }
    }
    app.invalidate();
}

#[cfg(test)]
pub fn wait(app: &mut App) {
    let now = std::time::Instant::now();
    while app.state.shared_themes.pending.is_some() {
        tick(app);
        assert!(now.elapsed().as_secs() < 20);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(app.state.shared_themes.status, None);
}

#[cfg(test)]
pub fn fixture(app: &App, name: &str) -> Option<(u64, bool)> {
    app.state
        .shared_themes
        .items
        .iter()
        .find(|e| e.name == name)
        .map(|e| (e.id, e.mine))
}

#[test]
fn shared_theme_compatibility_and_interrupted_download() {
    let v1 = "MLStudioThemeVersion=1\nMLStudioExportSkin=Citrus\nHue=12\n";
    let wire = |text: &str| serde_json::to_vec(&json!({"text":text})).unwrap();
    let future = format!("{v1}MLStudioColor.future_accent=#0A0123\nMLStudioStyle.future=Glow\n");
    assert_eq!(validated_download(&wire(&future)).unwrap(), v1);
    assert_eq!(
        validated_download(&wire(&v1.replace("Version=1", "Version=2"))),
        Err(UPGRADE)
    );
    for field in [
        "Hue=NaN",
        "MLStudioFontData=abc",
        "BackPicFilename=/tmp",
        "Text=1e200",
        "MLStudioColor.accent=zz",
        "MLStudioMixer.Button.PNG=abc",
        "Hue=12",
    ] {
        assert_eq!(
            validated_download(&wire(&format!("{v1}{field}\n"))),
            Err(INVALID)
        );
    }
    let bytes = wire(v1);
    for end in 0..bytes.len() {
        assert!(validated_download(&bytes[..end]).is_err());
    }
    assert!(validated_download(&wire(&"x".repeat(49153))).is_err());
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    assert!(save_copy(dir, "../bad", v1).is_err());
    assert_eq!(save_copy(dir, "Independent", v1).unwrap(), "Independent");
    assert_eq!(save_copy(dir, "Independent", v1).unwrap(), "Independent");
    assert_eq!(
        save_copy(dir, "Independent", &v1.replace("12", "22")).unwrap(),
        "Independent (2)"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("themes/Independent.flstheme")).unwrap(),
        v1
    );
}

#[test]
fn shared_theme_portability_and_privacy() {
    let source = "\u{feff}Hue=12\nBackPicFilename=C:/Secret/photo.png\nMLStudioFontData=Secret\nMLStudioMixer.Fader.PNG=Secret\nLemonStudioColor.accent=#FA21F2\nMLStudioStyle.panels=Flat\nMLStudioStyle.icon-color=#22AABB\nComment=Secret\nMLStudioStyle.panels=Secret\n";
    let safe = portable(source, Design::Lemon);
    assert!(!safe.contains("Secret"));
    assert!(safe.contains("MLStudioColor.accent=#FA21F2") && safe.contains("panels=Flat"));
    assert_eq!(portable(&safe, Design::Lemon), safe);
    assert_eq!(swatches(&safe)[3], 0xFA21F2);
    assert!(!valid("../track", 48) && !valid(" ", 32) && valid("Moonlight 2", 48));
    for (name, t) in os_theme::presets::PRESETS {
        let clean = portable(t, Design::Citrus);
        let wire = serde_json::to_vec(&json!({"text": &clean})).unwrap();
        assert_eq!(validated_download(&wire).as_ref(), Ok(&clean), "{name}");
        let before = crate::app::skin_theme(Design::Citrus, name, Some(t)).colors;
        let after = crate::app::skin_theme(Design::Citrus, name, Some(&clean)).colors;
        for &key in Palette::NAMES {
            assert_eq!(before.get(key), after.get(key), "{name} {key}");
        }
    }
}
pub fn icon(ui: &mut Ui, r: Rect, colors: [u32; 5]) {
    let [base, bar, grid, accent, ink] = colors.map(Color::rgb);
    ui.c.fill_rrect(r, 4., base);
    let mut tile = |x: f32, y: f32, w: f32, h: f32, c| {
        ui.c.fill_rrect(
            Rect::new(r.x + x * r.w, r.y + y * r.h, r.w * w, r.h * h),
            1.,
            c,
        )
    };
    tile(0.06, 0.08, 0.88, 0.18, bar);
    tile(0.11, 0.14, 0.21, 0.055, ink);
    for i in 0..3 {
        let y = 0.32 + i as f32 * 0.21;
        tile(0.06, y, 0.17, 0.17, bar);
        tile(0.27, y, 0.67, 0.17, grid);
        tile(
            [0.29, 0.56, 0.38][i],
            y + 0.02,
            [0.39, 0.31, 0.34][i],
            0.13,
            if i == 1 { ink } else { accent },
        );
    }
    ui.c.stroke_rrect(r, 4., 1., ui.t.text.with_alpha(70));
}
fn filtered(s: &State) -> impl Iterator<Item = &Entry> {
    let q = s.browser_search.text.trim().to_lowercase();
    s.shared_themes.items.iter().filter(move |e| {
        q.is_empty() || e.name.to_lowercase().contains(&q) || e.author.to_lowercase().contains(&q)
    })
}
pub fn rows(s: &State) -> Vec<Row> {
    filtered(s)
        .map(|e| Row {
            key: format!("{TAB}:theme/{}", e.id),
            depth: 0,
            label: e.name.clone(),
            icon: Icon::Brush,
            cat: 1,
            open: None,
            bright: true,
            item: Item::None,
            path: None,
        })
        .collect()
}
fn button(ui: &mut Ui, r: Rect, cmd: Control, label: &str, hint: &'static str, enabled: bool) {
    let hover = enabled && ui.hit(r, Action::SharedTheme(cmd), hint);
    ui.c.fill_rrect(
        r,
        4.,
        if hover {
            ui.t.browser_row_hi
        } else {
            ui.t.browser_tabs
        },
    );
    ui.c.stroke_rrect(
        r,
        4.,
        1.,
        if hover {
            ui.t.accent
        } else {
            ui.t.text.with_alpha(50)
        },
    );
    ui.c.text_center(
        Font::new(12),
        r,
        if enabled { ui.t.text } else { ui.t.text_dim },
        label,
    );
}
pub fn paint(ui: &mut Ui, s: &State, r: Rect) {
    let lib = &s.shared_themes;
    let enabled = lib.pending.is_none();
    ui.c.fill_rect(r, ui.t.browser_list);
    ui.hit(r, Action::BrowserList, "Shared themes");
    let caption = match lib.status {
        Some(UPGRADE) => "Update required",
        Some(INVALID) => "Invalid theme",
        Some(OFFLINE) => "Library offline",
        other => other.unwrap_or("Shared themes"),
    };
    ui.c.text_clip(
        Font::new(13).bold(),
        r.x + 8.,
        r.y + 9.,
        (r.w - 84.).max(0.),
        ui.t.text,
        caption,
    );
    button(
        ui,
        Rect::new(r.right() - 70., r.y + 5., 64., 24.),
        Control::Refresh,
        "Refresh",
        "Refresh shared themes",
        enabled,
    );
    let area = Rect::new(
        r.x,
        r.y + HEADER,
        (r.w - 12.).max(0.),
        (r.h - HEADER).max(0.),
    );
    let scroll = s.browser_scroll.max(0.);
    let mut entries = filtered(s).peekable();
    if entries.peek().is_none() {
        let lines = if lib.pending.is_some() {
            ["", ""]
        } else if let Some(error) = lib.status {
            [error, ""]
        } else if !s.browser_search.is_empty() {
            ["No matching themes", "Search by theme or author"]
        } else {
            ["No shared themes yet", "Settings › Theme › Share theme"]
        };
        for (i, line) in lines.into_iter().enumerate() {
            ui.c.text_clip(
                Font::new(12),
                area.x + 8.,
                area.y + 16. + i as f32 * 20.,
                (area.w - 12.).max(0.),
                ui.t.text_dim,
                line,
            );
        }
    }
    ui.c.push_clip(area);
    ui.clip_hit_rect(area, |ui| {
        for (i, e) in entries.enumerate() {
            let y = area.y + i as f32 * HEIGHT - scroll;
            if y + HEIGHT <= area.y {
                continue;
            }
            if y >= area.bottom() {
                break;
            }
            let row = Rect::new(area.x + 4., y + 1., (area.w - 6.).max(0.), HEIGHT - 3.);
            let confirm = lib.confirm == Some(e.id);
            let hover = ui.hit(
                row,
                Action::BrowserList,
                format!("{} by {}", e.name, e.author),
            );
            if hover || confirm {
                ui.c.fill_rrect(row, 4., ui.t.browser_row_hi);
            }
            let w = if area.w < 205. { 32. } else { 48. };
            icon(
                ui,
                Rect::new(row.x + 4., y + 24. - w / 3., w, w * 2. / 3.),
                e.icon,
            );
            let x = row.x + w + 11.;
            let text_w = (row.right() - x - 4.).max(0.);
            ui.c.text_clip(Font::new(13).bold(), x, y + 9., text_w, ui.t.text, &e.name);
            ui.c.text_clip(
                Font::new(12),
                x,
                y + 29.,
                text_w,
                ui.t.text_dim,
                if confirm { "Unshare?" } else { &e.author },
            );
            let bw = (row.w - if e.mine { 68. } else { 8. }).clamp(48., 106.);
            let b = Rect::new(row.x + 4., y + 49., bw, 23.);
            let remove = Rect::new(b.right() + 4., b.y, 56., b.h);
            if confirm {
                button(
                    ui,
                    b,
                    Control::Cancel,
                    "Cancel",
                    "Leave this theme online",
                    true,
                );
                button(
                    ui,
                    remove,
                    Control::Confirm(e.id),
                    "Confirm",
                    "Remove only the online copy",
                    enabled,
                );
            } else {
                button(
                    ui,
                    b,
                    Control::Apply(e.id),
                    if bw < 82. { "Apply" } else { "Apply theme" },
                    "Save a local copy and apply this theme",
                    enabled,
                );
                if e.mine {
                    button(
                        ui,
                        remove,
                        Control::Remove(e.id),
                        "Remove",
                        "Unshare this theme",
                        enabled,
                    );
                }
            }
        }
    });
    ui.c.pop_clip();
    if let Some((track, thumb)) = crate::views::browser::scrollbar(s) {
        let hover = ui.hit(track, Action::BrowserScroll, "Scroll themes");
        ui.c.fill_rrect(
            thumb,
            3.,
            if hover {
                ui.t.text_dim
            } else {
                ui.t.splitter.shade(0.15)
            },
        );
    }
}

#[test]
fn standard_looks_share_only_known_choices_and_bundled_fonts() {
    let source = "MLStudioStyle.window-bar=3036\nMLStudioStyle.mix-mixer=Smooth\nMLStudioStyle.labels-size=+3\nMLStudioStyle.ui-font=6\nMLStudioStyle.window-frame=Unknown\nMLStudioStyle.labels-piano=+99\n";
    let safe = portable(source, Design::Lemon);
    for line in source.lines().take(4) { assert!(safe.contains(line), "{line}"); }
    assert!(!safe.contains("Unknown") && !safe.contains("+99"));
    assert!(!portable_field("MLStudioStyle.ui-font", "4"));
    assert_eq!(validated_download(&serde_json::to_vec(&json!({"text": safe})).unwrap()).unwrap(), safe);
}
