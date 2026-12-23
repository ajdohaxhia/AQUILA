// SPDX-License-Identifier: GPL-3.0-or-later
//! The ML Arcade catalogue opens from the channel and hosts a single original synth.
use crate::{
    app::App,
    dialog::{Answer, Body, Field, Reply},
    plugins::{Available, Hosted, Plugins},
};
use ml_arcade::{
    NAME, Synth,
    instrument::{Factory, Instance, Status},
};
use os_host::{Descriptor, Library, Plugin};
use os_model::{Channel, ChannelKind};
use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::keyboard::{Key, NamedKey};

pub const VISIBILITY: &str = "visible_ml-arcade";

pub fn is(channel: &Channel) -> bool {
    channel.kind == ChannelKind::Plugin && channel.plugin.as_deref() == Some(NAME)
}

pub fn is_builtin(desc: &Descriptor) -> bool {
    desc.id == NAME && crate::project_plugins::is_builtin(desc)
}

pub fn builtin() -> Option<Available> {
    let desc = ml_arcade::instrument::descriptor(std::env::current_exe().ok()?);
    Some(Available {
        lib: Arc::new(Factory(desc.clone())),
        desc,
    })
}

// Keep the bytes in one code generation unit. Expanding this as a constant at
// multiple call sites can put two entire banks into a release executable.
#[inline(never)]
fn embedded_bank() -> &'static [u8] {
    include_bytes!(concat!(env!("OUT_DIR"), "/ml-arcade-bank.zip"))
}

fn bank_dir() -> Option<std::path::PathBuf> {
    if !embedded_bank().is_empty() {
        static BANK: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
        return BANK.get_or_init(|| {
            use sha2::{Digest, Sha256};
            let content_id = format!("{:x}", Sha256::digest(embedded_bank()));
            let directory = os_paths::user_dir()?.join("Builtin Plugins").join(NAME);
            install_bank(&directory, &content_id, embedded_bank())
                .inspect_err(|error| eprintln!("{NAME}: Could not install built-in instruments: {error}"))
                .ok()
        }).clone();
    }
    let exe = std::env::current_exe().ok()?;
    let directory = exe.parent()?;
    #[cfg(target_os = "macos")]
    let directory = directory.parent()?.join("Resources");
    Some(directory.join("Builtin Plugins").join(NAME))
}

/// Publish an extracted bank only after every file has been written. Concurrent
/// starts may finish the same extraction, but neither will see a partial bank.
fn install_bank(root: &std::path::Path, content_id: &str, data: &[u8]) -> std::io::Result<std::path::PathBuf> {
    use std::{fs, io};
    let bank = root.join(content_id);
    if bank.is_dir() {
        return Ok(bank);
    }
    let mut archive = zip::ZipArchive::new(io::Cursor::new(data))?;
    fs::create_dir_all(root)?;
    let staging = tempfile::tempdir_in(root)?;
    archive.extract(staging.path())?;
    for synth in ml_arcade::catalogue() {
        if os_vst3::find_bundles(&[staging.path().join(&synth.id)]).len() != 1 {
            return Err(io::Error::new(io::ErrorKind::InvalidData, format!("missing or ambiguous {} bundle", synth.upstream_name)));
        }
    }
    match fs::rename(staging.path(), &bank) {
        Ok(()) => Ok(bank),
        Err(_) if bank.is_dir() => Ok(bank),
        Err(error) => Err(error),
    }
}

pub fn is_managed(desc: &Descriptor) -> bool {
    desc.vendor == "swtdr34mz"
        && ml_arcade::catalogue()
            .iter()
            .any(|synth| synth.matches(desc))
        && bank_dir().is_some_and(|root| desc.path.starts_with(root))
}

pub fn bundled() -> Vec<Available> {
    let Some(folder) = bank_dir() else {
        return Vec::new();
    };
    ml_arcade::catalogue()
        .iter()
        .filter_map(|synth| {
            // The original bundle name must match the executable inside it.
            // Several release filenames differ from their displayed titles.
            let directory = folder.join(&synth.id);
            let [bundle]: [std::path::PathBuf; 1] =
                os_vst3::find_bundles(&[directory]).try_into().ok()?;
            let desc = Descriptor {
                format: os_host::Format::Vst3,
                id: synth.vst3_component()?.into(),
                name: synth.upstream_name.clone(),
                vendor: "swtdr34mz".into(),
                version: String::new(),
                kind: os_host::Kind::Instrument,
                features: vec!["Instrument".into(), "Synth".into()],
                path: bundle,
            };
            Some(crate::plugins::lazy_available(desc))
        })
        .collect()
}

pub(crate) fn verify_bank() -> bool {
    if embedded_bank().is_empty() {
        return false;
    }
    let installed = bundled();
    if installed.len() != ml_arcade::catalogue().len() {
        return false;
    }
    let Some(root) = bank_dir() else { return false };
    let Ok(mut expected) = zip::ZipArchive::new(std::io::Cursor::new(embedded_bank())) else { return false };
    for index in 0..expected.len() {
        let Ok(mut file) = expected.by_index(index) else { return false };
        let Some(name) = file.enclosed_name() else { return false };
        let Ok(mut actual) = std::fs::File::open(root.join(name)) else { return false };
        if !same_contents(&mut file, &mut actual).unwrap_or(false) {
            return false;
        }
    }
    println!("Verified all {} installed ML Arcade instruments", installed.len());
    true
}

fn same_contents(expected: &mut impl std::io::Read, actual: &mut impl std::io::Read) -> std::io::Result<bool> {
    use sha2::{Digest, Sha256};
    let mut expected_digest = Sha256::new();
    let mut actual_digest = Sha256::new();
    let expected_len = std::io::copy(expected, &mut expected_digest)?;
    let actual_len = std::io::copy(actual, &mut actual_digest)?;
    Ok(expected_len == actual_len && expected_digest.finalize() == actual_digest.finalize())
}

fn sources(plugins: &Plugins) -> impl Iterator<Item = (&Available, &'static Synth)> {
    let safe_mode = crate::settings_file::flag("external_plugins_disabled", false);
    plugins.available.iter().filter_map(move |available| {
        if safe_mode || plugins.missing.contains(&available.desc.uid()) {
            return None;
        }
        let synth = ml_arcade::catalogue()
            .iter()
            .find(|synth| synth.matches(&available.desc))?;
        Some((available, synth))
    })
}

pub fn instance(plugins: &Plugins, descriptor: Descriptor) -> Instance {
    let libraries = sources(plugins)
        .map(|(available, _)| available.lib.clone())
        .collect::<Vec<Arc<dyn Library>>>();
    Instance::new(descriptor, libraries)
}

pub fn sync(app: &mut App) {
    let Some(index) = app.plugins.index_of(NAME) else {
        return;
    };
    let mut changed = false;
    for row in 0..app.state.project.channels.len() {
        let channel = &app.state.project.channels[row];
        if !is(channel)
            || app.state.hosted_rows.contains(&row)
            || app.native_failed.contains(&row)
            || app.state.pending_plugin.is_some_and(|(key, _)| key == row)
        {
            continue;
        }
        if app.past_deadline() {
            break;
        }
        let state = app.state.project.channels[row].plugin_state.as_deref();
        match app.plugins.create_with(row, index, state) {
            Ok(_) => {
                app.state.hosted_rows.push(row);
                changed = true;
            }
            Err(error) => {
                app.native_failed.push(row);
                app.state.message = Some(format!("ML Arcade could not open this channel. {error}"));
            }
        }
    }
    if changed {
        app.transport.set_instruments(app.plugins.instruments());
        app.state.piano.dirty = true;
    }
}

fn status(app: &App, row: usize) -> Option<Arc<Status>> {
    app.plugins
        .hosted
        .get(&row)?
        .plugin
        .lock()
        .ok()?
        .host_extension()?
        .downcast()
        .ok()
}

pub fn needs_browser(app: &App, row: usize) -> bool {
    app.state.project.channels.get(row).is_some_and(is)
        && !status(app, row).is_some_and(|status| status.playing)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Command {
    Search,
    Tile(&'static str),
    Page(i8),
    Activate,
}

pub struct Browser {
    row: usize,
    channel_index: u16,
    pub search: Field,
    pub search_focus: bool,
    pub selected: Option<&'static str>,
    first_row: std::cell::Cell<usize>,
    grid: std::cell::Cell<(usize, usize)>,
    last_tile_click: Option<(&'static str, Instant, (f32, f32))>,
    pub installed: BTreeSet<&'static str>,
    pub current: Option<&'static Synth>,
    pub playing: bool,
    pub message: Option<String>,
}

impl Browser {
    pub fn entries(&self) -> impl Iterator<Item = &'static Synth> + use<> {
        ml_arcade::browse(self.search.as_str())
    }

    fn selected_index(&self) -> Option<usize> {
        self.entries()
            .position(|synth| Some(synth.id.as_str()) == self.selected)
    }

    pub fn visible_rows(
        &self,
        columns: usize,
        rows: usize,
        count: usize,
    ) -> std::ops::Range<usize> {
        let changed = self.grid.replace((columns, rows)) != (columns, rows);
        self.first_row
            .set(self.first_row.get().min(self.max_scroll(count)));
        if changed && let Some(index) = self.selected_index() {
            self.reveal(index);
        }
        let first = self.first_row.get() * columns;
        first..(first + rows * columns).min(count)
    }

    fn max_scroll(&self, count: usize) -> usize {
        let (columns, rows) = self.grid.get();
        count.div_ceil(columns).saturating_sub(rows)
    }

    fn reveal(&self, index: usize) {
        let (columns, rows) = self.grid.get();
        let row = index / columns;
        self.first_row.set(
            self.first_row
                .get()
                .clamp((row + 1).saturating_sub(rows), row),
        );
    }

    fn scroll(&mut self, rows: isize) {
        self.last_tile_click = None;
        self.first_row.set(
            self.first_row
                .get()
                .saturating_add_signed(rows)
                .min(self.max_scroll(self.entries().count())),
        );
    }

    fn move_selection(&mut self, tiles: isize) {
        let index = self
            .selected_index()
            .unwrap_or(0)
            .saturating_add_signed(tiles)
            .min(self.entries().count().saturating_sub(1));
        self.selected = self.entries().nth(index).map(|synth| synth.id.as_str());
        self.reveal(index);
        self.search_focus = false;
        self.message = None;
    }

    pub(crate) fn cancel_click(&mut self) {
        self.last_tile_click = None;
    }

    fn tile_click(&mut self, id: &'static str, position: (f32, f32)) -> bool {
        let now = Instant::now();
        let double = self.last_tile_click.is_some_and(|(previous, time, at)| {
            previous == id
                && now.duration_since(time) < Duration::from_millis(450)
                && (at.0 - position.0).abs() <= 8.
                && (at.1 - position.1).abs() <= 8.
        });
        self.last_tile_click = (!double).then_some((id, now, position));
        self.selected = Some(id);
        self.search_focus = false;
        self.message = None;
        double
    }
}

pub fn open(app: &mut App, row: usize) -> bool {
    let Some(channel) = app
        .state
        .project
        .channels
        .get(row)
        .filter(|channel| is(channel))
    else {
        return false;
    };
    if matches!(app.state.dialogs.last().map(|m| &m.body), Some(Body::Arcade(form)) if form.row == row && form.channel_index == channel.index)
    {
        return true;
    }
    let installed: BTreeSet<_> = sources(&app.plugins)
        .map(|(_, synth)| synth.id.as_str())
        .collect();
    let status = status(app, row);
    let fallback = channel
        .plugin_state
        .as_deref()
        .and_then(|bytes| ml_arcade::Patch::read(bytes).ok())
        .and_then(|patch| ml_arcade::find(&patch.synth_id));
    let current = status.as_ref().and_then(|s| s.synth).or(fallback);
    let selected = current
        .map(|synth| synth.id.as_str())
        .or_else(|| {
            ml_arcade::catalogue()
                .iter()
                .find(|synth| installed.contains(synth.id.as_str()))
                .map(|synth| synth.id.as_str())
        })
        .or_else(|| {
            ml_arcade::catalogue()
                .first()
                .map(|synth| synth.id.as_str())
        });
    app.show_form(Body::Arcade(Box::new(Browser {
        row,
        channel_index: channel.index,
        search: Field::default(),
        search_focus: true,
        selected,
        first_row: 0.into(),
        grid: (1, 1).into(),
        last_tile_click: None,
        installed,
        current,
        playing: status.as_ref().is_some_and(|s| s.playing),
        message: status.and_then(|s| s.message.clone()),
    })));
    true
}

fn form(app: &mut App) -> Option<&mut Browser> {
    match &mut app.state.dialogs.last_mut()?.body {
        Body::Arcade(browser) => Some(browser),
        _ => None,
    }
}

pub fn command(app: &mut App, action: Command) {
    let position = app.mouse;
    let Some(browser) = form(app) else { return };
    let activate = match action {
        Command::Search => {
            browser.search_focus = true;
            false
        }
        Command::Tile(id) => browser.tile_click(id, position),
        Command::Page(step) => {
            browser.scroll(isize::from(step) * browser.grid.get().1 as isize);
            false
        }
        Command::Activate => true,
    };
    if activate && let Some(synth) = browser.selected.and_then(ml_arcade::find) {
        let (row, index) = (browser.row, browser.channel_index);
        if !app
            .state
            .project
            .channels
            .get(row)
            .is_some_and(|channel| channel.index == index && is(channel))
        {
            app.answer(Reply::Button(Answer::Cancel));
            return;
        }
        match load(app, row, synth) {
            Ok(()) => {
                app.answer(Reply::Button(Answer::Cancel));
                app.state.pending_open = Some(row);
            }
            Err(error) => {
                if let Some(browser) = form(app) {
                    browser.message = Some(error);
                }
            }
        }
    }
    app.invalidate();
}

fn load(app: &mut App, row: usize, synth: &'static Synth) -> Result<(), String> {
    let available = app
        .plugins
        .available
        .iter()
        .find(|available| is_builtin(&available.desc))
        .ok_or("ML Arcade is unavailable")?;
    let old = status(app, row);
    if old
        .as_ref()
        .is_some_and(|s| s.playing && s.synth.is_some_and(|active| active.id == synth.id))
    {
        return Ok(());
    }

    let mut next = instance(&app.plugins, available.desc.clone());
    let channel = &app.state.project.channels[row];
    if old
        .as_ref()
        .is_some_and(|s| !s.playing && s.synth.is_some_and(|active| active.id == synth.id))
        && let Some(data) = channel.plugin_state.as_deref()
        && !next.load_state(data)
    {
        return Err("ML Arcade could not read the saved patch".into());
    }
    next.select(synth, app.plugins.instrument_rate())?;
    let data = next
        .save_state()
        .ok_or("The synth could not save its initial patch")?;
    let previous = app.plugin_copy(row);
    if old.as_ref().is_some_and(|s| s.playing) && previous.is_none() {
        return Err(
            "The playing synth could not save its patch. Try again when it is idle.".into(),
        );
    }

    crate::history::arcade_synth(&mut app.state, row, previous);
    let prev_name = old
        .as_ref()
        .and_then(|s| s.synth)
        .map(|s| s.ml_name.as_str())
        .unwrap_or(NAME);
    let channel = &mut app.state.project.channels[row];
    if channel
        .name
        .as_deref()
        .is_none_or(|name| name == prev_name || name == NAME)
    {
        channel.name = Some(synth.ml_name.clone());
    }
    channel.plugin_state = Some(data);
    #[cfg(plugin_windows)]
    app.plugins.close_window(row);
    let mut hosted = Hosted::new(next.share());
    hosted.name = synth.ml_name.clone();
    app.plugins.install_preset(row, hosted);
    app.plugins.set_preset(row, None);
    if !app.state.hosted_rows.contains(&row) {
        app.state.hosted_rows.push(row);
    }
    app.transport.set_instruments(app.plugins.instruments());
    app.state.piano.dirty = true;
    app.state.message = Some(format!("Loaded {} in ML Arcade", synth.ml_name));
    Ok(())
}

pub fn wheel(app: &mut App, delta: f32) {
    if let Some(browser) = form(app)
        && delta != 0.
    {
        browser.scroll(if delta > 0. { -1 } else { 1 });
        app.invalidate();
    }
}

pub fn key(app: &mut App, key: &Key, ctrl: bool, alt: bool) {
    let shift = app.shift;
    let Some(browser) = form(app) else { return };
    browser.cancel_click();
    let (columns, rows) = browser.grid.get();
    match key {
        Key::Named(NamedKey::Escape) => app.answer(Reply::Button(Answer::Cancel)),
        Key::Named(NamedKey::Enter) => command(app, Command::Activate),
        Key::Named(NamedKey::ArrowUp) => browser.move_selection(-(columns as isize)),
        Key::Named(NamedKey::ArrowDown) => browser.move_selection(columns as isize),
        Key::Named(NamedKey::ArrowLeft) if !browser.search_focus => browser.move_selection(-1),
        Key::Named(NamedKey::ArrowRight) if !browser.search_focus => browser.move_selection(1),
        Key::Named(NamedKey::PageUp) => browser.move_selection(-((rows * columns) as isize)),
        Key::Named(NamedKey::PageDown) => browser.move_selection((rows * columns) as isize),
        Key::Named(NamedKey::Tab) => browser.search_focus = !browser.search_focus,
        _ if browser.search_focus => {
            let previous = browser.search.text.clone();
            browser.search.key_limited(key, ctrl, alt, shift, 96);
            if browser.search.text != previous {
                browser.first_row.set(0);
                browser.message = None;
                let index = browser.selected_index().unwrap_or(0);
                browser.selected = browser.entries().nth(index).map(|synth| synth.id.as_str());
                browser.reveal(index);
            }
        }
        _ => (),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Action;
    use os_ui::Canvas;
    use std::path::Path;

    fn add_source(app: &mut App, variable: &str) {
        let path = std::env::var_os(variable).expect("path to verified upstream VST3");
        let lib = os_vst3::Module::load(Path::new(&path)).unwrap();
        app.plugins
            .available
            .extend(
                lib.plugins()
                    .iter()
                    .filter(|d| d.is_instrument())
                    .map(|desc| Available {
                        desc: desc.clone(),
                        lib: lib.clone(),
                    }),
            );
    }

    fn preview(app: &mut App, row: usize) -> f32 {
        let mut left = vec![0.; 4096];
        let mut right = left.clone();
        let mut plugin = app.plugins.hosted[&row].plugin.lock().unwrap();
        plugin.reset();
        plugin.note_on(128, 60, 0.8);
        plugin.process(48_000, &mut left, &mut right);
        plugin.note_off(0, 60);
        assert!(left.iter().chain(&right).all(|v| v.is_finite()));
        left.iter()
            .chain(&right)
            .fold(0.0, |peak, v| peak.max(v.abs()))
    }

    fn click_tile(app: &mut App, canvas: &mut Canvas, id: &'static str) {
        app.paint(canvas, None);
        let action = Action::Dlg(crate::dialog::DHit::Arcade(Command::Tile(id)));
        let tile = app
            .hits
            .iter()
            .find(|hit| hit.action == action)
            .expect("visible instrument tile")
            .rect;
        app.mouse_move(tile.cx(), tile.cy());
        app.mouse_down();
        app.mouse_up();
    }

    fn keep_editor_closed_for_headless_test(app: &mut App, row: usize) {
        assert!(form(app).is_none());
        assert_eq!(app.state.pending_open.take(), Some(row));
    }

    #[test]
    #[ignore = "requires two verified SWTD VST3 bundles in ML_ARCADE_SKYLINE_TEST_VST3 and ML_ARCADE_FOUNDRY_TEST_VST3"]
    fn arcade_rack_browser_switch_history_reopen_and_missing_synth() {
        crate::transport::headless();
        let mut app = App::new(None);
        app.plugins = Plugins::builtins();
        app.plugins.set_rate(48_000);
        add_source(&mut app, "ML_ARCADE_SKYLINE_TEST_VST3");
        add_source(&mut app, "ML_ARCADE_FOUNDRY_TEST_VST3");
        let index = app.plugins.index_of(NAME).unwrap();
        let row = app.state.project.channels.len();
        crate::plugin_menu::add_generator(&mut app, index, None);
        app.plugin_tick();
        assert!(form(&mut app).is_some());
        let mut canvas = Canvas::new(1080, 720, 1.).unwrap();
        app.paint(&mut canvas, None);
        assert!(
            app.hits
                .iter()
                .filter(|hit| matches!(
                    hit.action,
                    Action::Dlg(crate::dialog::DHit::Arcade(Command::Tile(_)))
                ))
                .count()
                >= 10
        );
        if let Some(output) = std::env::var_os("ML_ARCADE_PROOF_DIR") {
            canvas
                .pixmap
                .save_png(Path::new(&output).join("Arcade gallery.png"))
                .unwrap();
            app.set_featured(crate::vintage::Featured::FlAero, false);
            let mut scaled = Canvas::new(1350, 900, 1.25).unwrap();
            app.paint(&mut scaled, None);
            scaled
                .pixmap
                .save_png(Path::new(&output).join("Arcade gallery FL Aero.png"))
                .unwrap();
        }
        key(&mut app, &Key::Character("YR-1998".into()), false, false);
        assert_eq!(form(&mut app).unwrap().selected, Some("swtd.yr-1998"));
        click_tile(&mut app, &mut canvas, "swtd.yr-1998");
        assert!(form(&mut app).is_some());
        assert!(!status(&app, row).unwrap().playing);
        assert_eq!(app.state.pending_open, None);
        click_tile(&mut app, &mut canvas, "swtd.yr-1998");
        keep_editor_closed_for_headless_test(&mut app, row);
        let skyline = status(&app, row).unwrap();
        assert_eq!(skyline.synth.unwrap().ml_name, "ML Skyline");
        assert!(skyline.playing && preview(&mut app, row) > 0.001);
        assert_eq!(
            app.state.project.channels[row].name.as_deref(),
            Some("ML Skyline")
        );
        assert!(app.plugins.hosted[&row].plugin.lock().unwrap().has_editor());
        let channel = app.state.project.channels[row].index;
        app.state.project.patterns[0].notes.push(os_model::Note {
            length: 96,
            ..os_model::Note::step(channel, 0)
        });
        let mut arrangement = os_flp::project::default_arrangement();
        arrangement.clips.push(os_model::Clip::new(
            0,
            384,
            0,
            os_model::ClipSource::Pattern(1),
        ));
        app.state.project.arrangements = vec![arrangement];
        app.state.song_mode = true;

        app.open_channel_window(row);
        app.paint(&mut canvas, None);
        let open = Action::Dlg(crate::dialog::DHit::Arcade(Command::Activate));
        assert!(app.hits.iter().any(|hit| hit.action == open));
        let bytes = app.plugins.state(row).unwrap();
        let skyline_indices = {
            let plugin = app.plugins.hosted[&row].plugin.lock().unwrap();
            (0..plugin.param_count())
                .filter(|&i| plugin.param_info(i).is_some())
                .collect::<BTreeSet<_>>()
        };
        assert!(!skyline_indices.is_empty());
        key(&mut app, &Key::Character("PROBLEM 6".into()), false, false);
        click_tile(&mut app, &mut canvas, "swtd.problem-6-vst");
        assert_eq!(
            status(&app, row).unwrap().synth.unwrap().ml_name,
            "ML Skyline"
        );
        click_tile(&mut app, &mut canvas, "swtd.problem-6-vst");
        keep_editor_closed_for_headless_test(&mut app, row);
        assert_eq!(
            status(&app, row).unwrap().synth.unwrap().ml_name,
            "ML Foundry"
        );
        assert!(preview(&mut app, row) > 0.001);
        {
            let plugin = app.plugins.hosted[&row].plugin.lock().unwrap();
            let foundry = (0..plugin.param_count())
                .filter(|&i| plugin.param_info(i).is_some())
                .collect::<BTreeSet<_>>();
            assert!(!foundry.is_empty() && foundry.is_disjoint(&skyline_indices));
        }

        assert_eq!(
            crate::history::undo(&mut app.state),
            Some("Change Arcade synth")
        );
        app.plugin_tick();
        assert_eq!(
            status(&app, row).unwrap().synth.unwrap().ml_name,
            "ML Skyline"
        );
        assert!(crate::history::redo(&mut app.state).is_some());
        app.plugin_tick();
        assert_eq!(
            status(&app, row).unwrap().synth.unwrap().ml_name,
            "ML Foundry"
        );
        assert!(crate::history::undo(&mut app.state).is_some());
        app.plugin_tick();

        let path = std::env::temp_dir().join("Arcade roundtrip.lmn");
        app.save_to(path.clone());
        assert!(path.is_file());
        let mut reopened = App::new(None);
        reopened.plugins = Plugins::builtins();
        reopened.plugins.set_rate(48_000);
        add_source(&mut reopened, "ML_ARCADE_SKYLINE_TEST_VST3");
        reopened.open(path.clone());
        wait_open(&mut reopened);
        assert!(status(&reopened, row).unwrap().playing);
        assert_eq!(reopened.state.project.patterns[0].notes[0].channel, channel);
        assert!(preview(&mut reopened, row) > 0.001);

        let mut missing = App::new(None);
        missing.plugins = Plugins::builtins();
        missing.plugins.set_rate(48_000);
        missing.open(path);
        wait_open(&mut missing);
        let placeholder = status(&missing, row).unwrap();
        assert!(!placeholder.playing && placeholder.synth.is_some());
        assert!(placeholder.message.is_some());
        let restored = ml_arcade::Patch::read(&missing.plugins.state(row).unwrap()).unwrap();
        assert_eq!(
            restored.synth_id,
            ml_arcade::Patch::read(&bytes).unwrap().synth_id
        );
        assert_eq!(
            missing.state.project.channels[row].plugin_state.as_deref(),
            Some(missing.plugins.state(row).unwrap().as_slice())
        );
    }

    fn wait_open(app: &mut App) {
        for _ in 0..300 {
            app.plugin_tick();
            if !app.loading() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("ML Arcade project did not reopen");
    }
}
