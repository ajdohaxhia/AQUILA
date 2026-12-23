// SPDX-License-Identifier: GPL-3.0-or-later
//! Native faceplate laid out from the supplied interactive ML 12-bit Sampler concept.
mod faceplate;

use super::{
    Assign, Audition, AutoSlice, BANK_SIZE, Controls, Document, Engine, KEY_RANGE, Mode, PAD_COUNT,
    Shared, TRIM_SCALE,
    dsp::{self, ROOT_KEY},
    library,
    media::{BANKS, Prepared, slice_bounds},
    rj950,
};
use nih_plug::prelude::*;
use nih_plug_egui::{
    create_egui_editor,
    egui::{self, *},
};
use std::{
    path::PathBuf,
    sync::{Arc, OnceLock, atomic::Ordering},
};

pub const WIDTH: u32 = 1000;
pub const HEIGHT: u32 = 610;
const INK: Color32 = Color32::from_rgb(240, 231, 212);
const DIM: Color32 = Color32::from_rgb(193, 189, 174);
const PANEL: Color32 = Color32::from_rgb(36, 32, 27);
const NEAR_BLACK: Color32 = Color32::from_rgb(16, 14, 11);
const PAD_SIZE: f32 = 92.0;
const WAVE: [f32; 4] = [335.0, 126.0, 625.0, 129.0];

#[derive(Clone, Copy)]
enum FileAction {
    Load(Option<usize>, Mode),
    KitFolder,
    ExportMidi,
}

struct PendingDialog {
    action: FileAction,
    engine: Engine,
    worker: std::thread::JoinHandle<Option<PathBuf>>,
}

impl FileAction {
    fn pick(self, engine: Engine) -> Option<PathBuf> {
        let mut dialog = rfd::FileDialog::new();
        if !matches!(self, Self::ExportMidi)
            && let Some(root) = library::root(engine).filter(|path| path.is_dir())
        {
            dialog = dialog.set_directory(root);
        }
        match self {
            Self::Load(..) => dialog
                .add_filter("Audio", &["wav", "mp3", "aif", "aiff", "flac", "ogg", "wv"])
                .pick_file(),
            Self::KitFolder => dialog.pick_folder(),
            Self::ExportMidi => dialog
                .set_file_name("ML 12 Bit Pads.mid")
                .add_filter("MIDI", &["mid"])
                .save_file(),
        }
    }
}

#[derive(Default)]
struct ViewState {
    marker: Option<usize>,
    menu_marker: Option<usize>,
    menu_time: Option<f32>,
    played_key: Option<u8>,
    panning_wave: bool,
    wave: WaveView,
    pad_rename: Option<(Mode, usize, String)>,
    textures: [Option<TextureHandle>; 2],
    hardware: Option<TextureHandle>,
    bezel: Option<TextureHandle>,
    kits: Option<Arc<OnceLock<Result<Vec<library::Kit>, String>>>>,
    report: String,
    kit_menu: bool,
    clipping_until: f64,
    pending_edit: bool,
    dialog: Option<PendingDialog>,
}

#[derive(Default)]
struct WaveView {
    source: Option<Arc<dsp::Audio>>,
    start: f32,
    zoom: u8,
}

impl WaveView {
    fn update_source(&mut self, audio: &Arc<dsp::Audio>) {
        if self
            .source
            .as_ref()
            .is_none_or(|old| !Arc::ptr_eq(old, audio))
        {
            *self = Self {
                source: Some(audio.clone()),
                ..Self::default()
            };
        }
    }

    fn width(&self) -> f32 {
        1.0 / (1 << self.zoom) as f32
    }

    fn set_zoom(&mut self, zoom: u8, center: f32) {
        self.zoom = zoom.min(9);
        let width = self.width();
        self.start = (center - width * 0.5).clamp(0.0, 1.0 - width);
    }

    fn pan(&mut self, delta: f32) {
        self.start = (self.start + delta).clamp(0.0, 1.0 - self.width());
    }
}

impl ViewState {
    fn build_editor(&mut self, ctx: &Context) {
        let ink = os_theme::design::lemon::MAIN;
        os_theme::graphite::install_editor(ctx, Color32::from_rgb(ink.r, ink.g, ink.b));
        // NIH-plug keeps this state when the host reopens the editor with a new egui context.
        self.textures = Default::default();
        self.hardware = None;
        self.bezel = None;
        configure_fonts(ctx);
    }

    fn start_dialog(&mut self, action: FileAction, engine: Engine) {
        if self.dialog.is_some() {
            return;
        }
        // The Windows picker pumps messages. Opening it on this callback's thread
        // lets a new native event re-enter an already borrowed editor.
        match std::thread::Builder::new()
            .name("ML 12 Bit file dialog".into())
            .spawn(move || action.pick(engine))
        {
            Ok(worker) => {
                self.dialog = Some(PendingDialog {
                    action,
                    engine,
                    worker,
                })
            }
            Err(_) => self.report = "Could not open the file dialog.".into(),
        }
    }

    fn finish_dialog(&mut self, doc: &mut Document) {
        if !self
            .dialog
            .as_ref()
            .is_some_and(|dialog| dialog.worker.is_finished())
        {
            return;
        }
        let Some(dialog) = self.dialog.take() else {
            return;
        };
        let path = match dialog.worker.join() {
            Ok(Some(path)) => path,
            Ok(None) => return,
            Err(_) => {
                self.report = "The file dialog could not finish.".into();
                return;
            }
        };
        if doc.engine != dialog.engine && !matches!(dialog.action, FileAction::ExportMidi) {
            self.report = "The engine changed while the file dialog was open.".into();
            return;
        }
        match dialog.action {
            FileAction::Load(pad, mode) => {
                let active = doc.mode;
                doc.mode = mode;
                accept(path, doc, pad, self);
                doc.mode = active;
            }
            FileAction::KitFolder => {
                if let Some(kit) = library::folder_kit(&path, None) {
                    doc.choose_library_kit(kit);
                    self.report.clear();
                } else {
                    self.report = "Choose a folder containing audio files.".into();
                }
            }
            FileAction::ExportMidi => {
                self.report = match std::fs::write(&path, midi_map()) {
                    Ok(()) => {
                        "MIDI map saved. Drop it into the Piano Roll for this instrument.".into()
                    }
                    Err(_) => "Could not save the pad MIDI map.".into(),
                };
            }
        }
    }

    fn surface(&mut self, ctx: &Context, engine: Engine) -> faceplate::Surface {
        if os_theme::stock_editor_theme() != os_theme::StockEditorTheme::Original {
            return faceplate::Surface::graphite(engine);
        }
        let i = usize::from(engine == Engine::S950);
        let texture = self.textures[i].get_or_insert_with(|| faceplate::Surface::load(ctx, engine));
        let hardware = self
            .hardware
            .get_or_insert_with(|| faceplate::Surface::load_hardware(ctx));
        let bezel = self
            .bezel
            .get_or_insert_with(|| faceplate::Surface::load_bezel(ctx));
        faceplate::Surface::new(engine, texture.id(), hardware.id(), bezel.id())
    }

    fn open_kits(&mut self, engine: Engine) {
        let kits = self.kits.insert(Arc::new(OnceLock::new())).clone();
        std::thread::spawn(move || {
            let _ = kits.set(library::open(engine));
        });
    }
}

fn configure_fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    for (name, bytes) in [
        (
            "ML Panel",
            include_bytes!(
                "../../../../crates/os-ui/fonts/Barlow/BarlowSemiCondensed-SemiBold.ttf"
            )
            .as_slice(),
        ),
        (
            "ML Caption",
            include_bytes!("../../../../crates/os-ui/fonts/Barlow/BarlowSemiCondensed-Regular.ttf")
                .as_slice(),
        ),
    ] {
        fonts
            .font_data
            .insert(name.into(), Arc::new(FontData::from_static(bytes)));
    }
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "ML Panel".into());
    fonts.families.insert(
        FontFamily::Name("ML Caption".into()),
        vec!["ML Caption".into(), "ML Panel".into()],
    );
    ctx.set_fonts(fonts);
}

pub(super) fn create(p: Arc<Controls>, shared: Arc<Shared>) -> Option<Box<dyn Editor>> {
    create_egui_editor(
        p.screen.clone(),
        ViewState::default(),
        |ctx, view| view.build_editor(ctx),
        move |ctx, setter, view| {
            let now = ctx.input(|i| i.time);
            if shared.clip.swap(false, Ordering::Relaxed) {
                view.clipping_until = now + 0.28;
            }
            let original = p.document.read().unwrap().clone();
            let mut doc = original.clone();
            view.finish_dialog(&mut doc);
            let prepared = shared.playable.read().unwrap().clone();
            CentralPanel::default()
                .frame(Frame::NONE.fill(NEAR_BLACK))
                .show(ctx, |ui| {
                    let face = Face {
                        area: ui.max_rect(),
                        surface: view.surface(ctx, doc.engine),
                        scale: (ui.max_rect().width() / WIDTH as f32)
                            .min(ui.max_rect().height() / HEIGHT as f32)
                            .max(0.1),
                    };
                    face.draw(ui, &p, &shared, &mut doc, &prepared, setter, view);
                });
            if doc != original {
                let applied = {
                    let mut state = p.document.write().unwrap();
                    if *state == original {
                        *state = doc;
                        true
                    } else {
                        false
                    }
                };
                view.pending_edit |= applied;
            }
            if view.pending_edit && !ctx.input(|i| i.pointer.any_down()) {
                change(setter, &p.edit, !p.edit.value());
                view.pending_edit = false;
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(32));
        },
    )
}

pub(super) fn change<P: Param>(setter: &ParamSetter, parameter: &P, value: P::Plain) {
    setter.begin_set_parameter(parameter);
    setter.set_parameter(parameter, value);
    setter.end_set_parameter(parameter);
}

#[derive(Clone, Copy)]
struct ValueRange {
    label: &'static str,
    min: f32,
    max: f32,
    squared: bool,
    reset: Option<f32>,
}

impl ValueRange {
    const fn new(label: &'static str, min: f32, max: f32) -> Self {
        Self {
            label,
            min,
            max,
            squared: false,
            reset: None,
        }
    }

    const fn squared(self) -> Self {
        Self {
            squared: true,
            ..self
        }
    }

    const fn reset(self, value: f32) -> Self {
        Self {
            reset: Some(value),
            ..self
        }
    }

    fn normalize(self, value: f32) -> f32 {
        let v = ((value - self.min) / (self.max - self.min)).clamp(0.0, 1.0);
        if self.squared { v.sqrt() } else { v }
    }

    fn denormalize(self, v: f32) -> f32 {
        let proportion = if self.squared { v * v } else { v };
        self.min + proportion * (self.max - self.min)
    }

    fn clamp(self, value: f32) -> f32 {
        value.clamp(self.min, self.max)
    }
}

// Each field is tied to the exact control and pad that opened it.
fn edit_field(ui: &mut Ui, id: Id, label: &str, value: &str, reset: Option<f32>) -> Option<String> {
    ui.label(label);
    let previous = ui.data_mut(|data| data.get_temp::<String>(id));
    let opened = previous.is_none();
    let mut text = previous.unwrap_or_else(|| value.into());
    let submit =
        ui.input(|input| input.key_pressed(Key::Enter)) && ui.memory(|memory| memory.has_focus(id));
    let mut field = TextEdit::singleline(&mut text)
        .id(id)
        .desired_width(140.0)
        .show(ui);
    if opened {
        field.response.request_focus();
        field
            .state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(text.chars().count()),
            )));
        field.state.store(ui.ctx(), id);
    }
    let apply = ui.button("Apply").clicked() || submit;
    let reset = reset.filter(|_| ui.button("Reset to 0").clicked());
    ui.data_mut(|data| data.insert_temp(id, text.clone()));
    reset
        .map(|value| value.to_string())
        .or_else(|| apply.then_some(text))
}

fn entry(response: &Response, label: &str, value: &str) -> Option<String> {
    let mut result = None;
    let id = response.id.with("entry");
    response.context_menu(|ui| {
        result = edit_field(ui, id, label, value, None);
        if result.is_some() {
            ui.close_menu();
        }
    });
    if !response.context_menu_opened() {
        response.ctx.data_mut(|data| data.remove::<String>(id));
    }
    result
}

fn control_double_click(response: &Response) -> bool {
    if !response.clicked_by(PointerButton::Primary) {
        return false;
    }
    let Some(pos) = response.interact_pointer_pos() else {
        return false;
    };
    let now = response.ctx.input(|input| input.time);
    let key = response.id.with("double-click");
    response.ctx.data_mut(|data| {
        let double = data
            .get_temp::<(f64, Pos2)>(key)
            .is_some_and(|(at, previous)| now - at <= 0.3 && previous.distance(pos) <= 6.0);
        if double {
            data.remove::<(f64, Pos2)>(key);
        } else {
            data.insert_temp(key, (now, pos));
        }
        double
    })
}

fn edit_on_double(
    ui: &Ui,
    response: &Response,
    label: &str,
    value: &str,
    reset: Option<f32>,
) -> Option<String> {
    let popup = response.id.with("typed-value");
    let field = popup.with("field");
    if control_double_click(response) {
        ui.data_mut(|data| data.remove::<String>(field));
        ui.memory_mut(|mem| mem.open_popup(popup));
    }
    let result = egui::popup_above_or_below_widget(
        ui,
        popup,
        response,
        AboveOrBelow::Above,
        PopupCloseBehavior::CloseOnClickOutside,
        |ui| edit_field(ui, field, label, value, reset),
    )
    .flatten();
    if result.is_some() {
        ui.memory_mut(|mem| mem.close_popup());
    }
    result
}

fn parse_number(value: String) -> Option<f32> {
    value
        .trim()
        .replace(',', ".")
        .parse::<f32>()
        .ok()
        .filter(|v| v.is_finite())
}

fn enter_number(response: &Response, label: &str, value: f32) -> Option<f32> {
    parse_number(entry(response, label, &format!("{value:.4}"))?)
}

#[derive(Clone, Copy)]
enum KnobUnits {
    Direct(&'static str),
    Percent(&'static str),
    Rate(Engine),
    VcaAttack,
}

impl KnobUnits {
    fn input(self, response: &Response, value: f32) -> Option<f32> {
        match self {
            Self::Direct(label) => enter_number(response, label, value),
            Self::Percent(label) => enter_number(response, label, value * 100.0).map(|v| v / 100.0),
            Self::Rate(engine) => {
                let shown = engine.capture_rate(value).map_or(value, |hz| hz as f32);
                enter_number(response, "Sample rate (Hz)", shown).map(|hz| {
                    if engine == Engine::Sp1200 {
                        return hz;
                    }
                    if hz >= 32_000.0 {
                        dsp::HARDWARE_RATE
                            + (hz - 32_000.0) * (48_000.0 - dsp::HARDWARE_RATE) / 16_000.0
                    } else {
                        dsp::HARDWARE_RATE
                            - (32_000.0 - hz) * (dsp::HARDWARE_RATE - 4_000.0) / 24_500.0
                    }
                })
            }
            Self::VcaAttack => enter_number(
                response,
                "S950 VCA attack (ms)",
                rj950::attack(value) * 1000.0,
            )
            .map(|ms| ((ms / 1000.0).max(0.0) / 0.145).sqrt() + 0.10),
        }
    }
}

#[derive(Clone, Copy)]
struct Face {
    area: Rect,
    scale: f32,
    surface: faceplate::Surface,
}

impl Face {
    fn pos(self, x: f32, y: f32) -> Pos2 {
        self.area.min + vec2(x, y) * self.scale
    }
    fn rect(self, [x, y, w, h]: [f32; 4]) -> Rect {
        Rect::from_min_size(self.pos(x, y), vec2(w, h) * self.scale)
    }
    fn point(self, absolute: Pos2) -> Pos2 {
        let p = (absolute - self.area.min) / self.scale;
        pos2(p.x, p.y)
    }
    fn text(
        self,
        ui: &Ui,
        x: f32,
        y: f32,
        value: impl ToString,
        size: f32,
        ink: Color32,
        mono: bool,
    ) {
        let family = if mono {
            FontFamily::Monospace
        } else {
            FontFamily::Proportional
        };
        ui.painter().text(
            self.pos(x, y),
            Align2::LEFT_CENTER,
            value,
            FontId::new(size * self.scale, family),
            ink,
        );
    }
    fn box_(self, ui: &Ui, at: [f32; 4], fill: Color32, edge: Color32, r: f32) {
        let area = self.rect(at);
        ui.painter().rect_filled(area, r * self.scale, fill);
        ui.painter().rect_stroke(
            area,
            r * self.scale,
            Stroke::new(self.scale, edge),
            StrokeKind::Inside,
        );
    }
    fn panel(self, ui: &Ui, [x, y, w, _]: [f32; 4], title: &str) {
        ui.painter().line_segment(
            [self.pos(x + 3.0, y + 22.0), self.pos(x + w - 3.0, y + 22.0)],
            Stroke::new(self.scale, self.surface.accent().gamma_multiply(0.88)),
        );
        self.text(ui, x + 10.0, y + 10.5, title, 13.0, INK, false);
    }
    fn button(
        self,
        ui: &mut Ui,
        at: [f32; 4],
        label: &str,
        id: impl std::hash::Hash,
        selected: bool,
    ) -> bool {
        let response = ui.interact(self.rect(at), ui.id().with(id), Sense::click());
        self.keycap(
            ui,
            at,
            selected,
            response.hovered(),
            response.is_pointer_button_down_on(),
        );
        let [x, y, w, h] = at;
        ui.painter().text(
            self.pos(
                x + w / 2.0 + if selected { 1.5 } else { 0.0 },
                y + h / 2.0 - 0.6,
            ),
            Align2::CENTER_CENTER,
            label,
            FontId::new(
                if h < 20.0 { 11.0 } else { 12.0 } * self.scale,
                FontFamily::Proportional,
            ),
            if selected {
                self.surface.display()
            } else {
                INK
            },
        );
        response.clicked()
    }
    fn knob(
        self,
        ui: &mut Ui,
        x: f32,
        y: f32,
        label: &str,
        value: String,
        parameter: &FloatParam,
        setter: &ParamSetter,
        units: KnobUnits,
    ) {
        let r = ui.interact(
            self.rect([x - 27.0, y - 26.0, 54.0, 58.0]),
            ui.id().with(label),
            Sense::click_and_drag(),
        );
        if r.double_clicked() {
            change(setter, parameter, parameter.default_plain_value());
        }
        if let Some(value) = units.input(&r, parameter.unmodulated_plain_value()) {
            setter.begin_set_parameter(parameter);
            setter.set_parameter_normalized(
                parameter,
                parameter.preview_normalized(value).clamp(0.0, 1.0),
            );
            setter.end_set_parameter(parameter);
        }
        if r.drag_started_by(PointerButton::Primary) {
            setter.begin_set_parameter(parameter);
        }
        if r.dragged_by(PointerButton::Primary) {
            let delta =
                os_plugkit::control_input::drag(ui.input(|i| i.pointer.delta().y) / self.scale);
            let fine = ui.input(|i| i.modifiers.shift);
            setter.set_parameter_normalized(
                parameter,
                (parameter.unmodulated_normalized_value()
                    - delta * if fine { 0.001 } else { 0.007 })
                .clamp(0.0, 1.0),
            );
        }
        if r.drag_stopped_by(PointerButton::Primary) {
            setter.end_set_parameter(parameter);
        }
        self.main_knob_face(ui, x, y, label, &value, parameter.unmodulated_normalized_value());
    }
    fn main_knob_face(self, ui: &Ui, x: f32, y: f32, label: &str, value: &str, position: f32) {
        let center = self.pos(x, y);
        let radius = 22.0 * self.scale;
        for i in 0..11 {
            let a = (130.0 + i as f32 * 28.0).to_radians();
            let v = vec2(a.cos(), a.sin());
            ui.painter().line_segment(
                [
                    center + v * (radius + 2.0 * self.scale),
                    center + v * (radius + 3.8 * self.scale),
                ],
                Stroke::new(self.scale, INK.gamma_multiply(0.56)),
            );
        }
        let rotation = (130.0 + 280.0 * position).to_radians();
        self.knob_cap(ui, center, radius, rotation);
        let text = |s: &str, at, ink, size, family| {
            ui.painter().text(
                self.pos(x, at),
                Align2::CENTER_CENTER,
                s,
                FontId::new(size * self.scale, family),
                ink,
            )
        };
        text(
            label,
            y - 35.0,
            Color32::from_rgb(248, 245, 235),
            14.5,
            FontFamily::Proportional,
        );
        text(
            value,
            y + 34.0,
            self.surface.display(),
            10.5,
            FontFamily::Monospace,
        );
    }
    fn slider(
        self,
        ui: &mut Ui,
        at: [f32; 4],
        id: impl std::hash::Hash,
        value: f32,
        vertical: bool,
        range: ValueRange,
    ) -> Option<f32> {
        let area = self.rect(at);
        let r = ui.interact(area, ui.id().with(id), Sense::click_and_drag());
        let painted = if vertical {
            Rect::from_center_size(area.center(), vec2(6.0 * self.scale, area.height()))
        } else {
            Rect::from_center_size(area.center(), vec2(area.width(), 4.0 * self.scale))
        };
        ui.painter().rect_filled(
            painted.expand(self.scale),
            2.0,
            Color32::from_rgba_premultiplied(59, 56, 50, 92),
        );
        ui.painter().rect_filled(painted, 2.0, NEAR_BLACK);
        let v = range.normalize(value);
        let pos = if vertical {
            pos2(area.center().x, area.bottom() - area.height() * v)
        } else {
            pos2(area.left() + area.width() * v, area.center().y)
        };
        let size = if vertical {
            vec2(32.0, 10.0)
        } else {
            vec2(6.0, 12.0)
        };
        let cap = Rect::from_center_size(pos, size * self.scale);
        self.surface.fader(ui.painter(), cap, vertical);
        let typed = if let Some(reset) = range.reset {
            edit_on_double(ui, &r, range.label, &format!("{value:.0}"), Some(reset))
                .and_then(parse_number)
        } else {
            None
        };
        if let Some(value) = typed.or_else(|| enter_number(&r, range.label, value)) {
            return Some(range.clamp(value));
        }
        let drag_speed = os_plugkit::control_input::drag(1.0);
        if r.dragged_by(PointerButton::Primary) && drag_speed != 1.0 {
            let delta = ui.input(|i| i.pointer.delta());
            let normalized = if vertical {
                -delta.y / area.height()
            } else {
                delta.x / area.width()
            };
            return Some(range.denormalize((v + normalized * drag_speed).clamp(0.0, 1.0)));
        }
        if (r.clicked() || r.dragged_by(PointerButton::Primary))
            && let Some(pointer) = r.interact_pointer_pos()
        {
            let norm = if vertical {
                (area.bottom() - pointer.y) / area.height()
            } else {
                (pointer.x - area.left()) / area.width()
            };
            Some(range.denormalize(norm.clamp(0.0, 1.0)))
        } else {
            None
        }
    }

    fn draw(
        self,
        ui: &mut Ui,
        p: &Controls,
        shared: &Shared,
        doc: &mut Document,
        data: &Prepared,
        setter: &ParamSetter,
        view: &mut ViewState,
    ) {
        self.chassis(ui);
        let print = INK;
        self.box_(
            ui,
            [31.0, 22.0, 76.0, 25.0],
            NEAR_BLACK,
            self.surface.accent(),
            2.0,
        );
        self.text(ui, 43.5, 34.0, "ML STUDIO", 13.0, INK, false);
        self.text(ui, 120.0, 32.0, "ML 12 BIT", 32.0, print, false);
        ui.painter().text(
            self.pos(121.0, 55.0),
            Align2::LEFT_CENTER,
            "Sampling and slicing",
            FontId::new(12.0 * self.scale, FontFamily::Name("ML Caption".into())),
            print,
        );
        self.box_(
            ui,
            [31.0, 74.0, 938.0, 2.0],
            self.surface.accent().gamma_multiply(0.91),
            Color32::TRANSPARENT,
            0.0,
        );
        self.text(ui, 302.0, 21.0, "ENGINE", 11.0, print, false);
        let switched = self.button(
            ui,
            [300.0, 31.0, 112.0, 24.0],
            doc.engine.name(),
            "engine",
            true,
        );
        self.text(
            ui,
            429.0,
            21.0,
            if doc.mode == Mode::Instrument {
                "ROOT NOTE"
            } else {
                "KIT / BANK"
            },
            11.0,
            print,
            false,
        );
        let bank = if doc.media.library_kit.is_empty() {
            BANKS[doc.media.kit_index(doc.engine)].into()
        } else {
            doc.media.library_kit.chars().take(27).collect::<String>()
        };
        if doc.mode != Mode::Instrument
            && self.button(ui, [427.0, 31.0, 200.0, 24.0], &bank, "kits", view.kit_menu)
        {
            view.kit_menu = !view.kit_menu;
            if view.kit_menu {
                view.open_kits(doc.engine);
            }
        }
        if doc.mode == Mode::Instrument {
            let at = [427.0, 31.0, 122.0, 24.0];
            let response = ui.interact(self.rect(at), ui.id().with("root-note"), Sense::click());
            self.keycap(
                ui,
                at,
                false,
                response.hovered(),
                response.is_pointer_button_down_on(),
            );
            let root = doc.instrument.root();
            self.text(
                ui,
                440.0,
                43.0,
                format!("{} · {root}", note_name(root)),
                12.0,
                INK,
                true,
            );
            if let Some(root) = edit_on_double(
                ui,
                &response,
                "Root MIDI note (24–103)",
                &root.to_string(),
                None,
            )
            .and_then(parse_number)
            .or_else(|| enter_number(&response, "Root MIDI note (24–103)", f32::from(root)))
            {
                doc.instrument.root = (root.round() as u8).clamp(KEY_RANGE, 127 - KEY_RANGE);
            }
            response.on_hover_text("Double-click or right-click to set the root MIDI note");
        }
        for (x, width, mode, label) in [
            (640.0, 101.0, Mode::Drum, "DRUMKIT"),
            (746.0, 106.0, Mode::Chop, "SLICE / CHOP"),
            (857.0, 109.0, Mode::Instrument, "INSTRUMENT"),
        ] {
            if mode == Mode::Instrument
                && doc.mode != mode
                && !os_plugkit::visibility::ml12_instrument()
            {
                continue;
            }
            if self.button(
                ui,
                [x, 30.0, width, 29.0],
                label,
                ("mode", label),
                doc.mode == mode,
            ) {
                doc.mode = mode;
                view.marker = None;
                view.panning_wave = false;
                view.kit_menu = false;
                if let Some(note) = view.played_key.take() {
                    let _ = shared.audition.push(Audition::Release(note));
                }
            }
        }
        self.panel(ui, [31.0, 88.0, 283.0, 119.0], "12-BIT ENGINE");
        let clip = ui.input(|i| i.time) < view.clipping_until;
        self.lamp(ui, 300.0, 99.0, 3.3, clip, Color32::from_rgb(255, 87, 49));
        self.knob(
            ui,
            81.0,
            160.0,
            "DRIVE",
            format!("{:.1}×", p.tone.drive.value()),
            &p.tone.drive,
            setter,
            KnobUnits::Direct("Drive (x)"),
        );
        self.knob(
            ui,
            172.0,
            160.0,
            "S. RATE",
            format!(
                "{:.2} kHz",
                doc.engine
                    .capture_rate(p.tone.rate.value())
                    .map_or(p.tone.rate.value(), |hz| hz as f32)
                    / 1000.0
            ),
            &p.tone.rate,
            setter,
            KnobUnits::Rate(doc.engine),
        );
        self.knob(
            ui,
            262.0,
            160.0,
            "CRUNCH",
            format!("{:.1} bit", p.tone.bits.value()),
            &p.tone.bits,
            setter,
            KnobUnits::Direct("Crunch (bit)"),
        );
        self.panel(ui, [31.0, 218.0, 283.0, 130.0], "FILTER & OUTPUT");
        self.knob(
            ui,
            81.0,
            286.0,
            "CUTOFF",
            format!("{:.1} kHz", p.tone.cutoff.value() / 1000.0),
            &p.tone.cutoff,
            setter,
            KnobUnits::Direct("Cutoff (Hz)"),
        );
        if let (Engine::S950, Some(attack)) = (doc.engine, doc.shared_attack) {
            let ms = attack * 1_000.0;
            let range = ValueRange::new("Default pad attack (ms)", 0.0, rj950::attack(0.92) * 1_000.0)
                .squared().reset(0.0);
            let area = self.rect([145.0, 260.0, 54.0, 58.0]);
            let control = ui.interact(area, ui.id().with("shared-attack"), Sense::click_and_drag());
            self.main_knob_face(ui, 172.0, 286.0, "ATTACK", &format!("{ms:.1} ms"), range.normalize(ms));
            if let Some(value) = self.document_knob_input(ui, &control, ms, range) {
                doc.shared_attack = Some(value / 1_000.0);
            }
            control.on_hover_text("Default Attack for pads without their own Attack value");
        } else {
            let (label, value, units) = if doc.engine == Engine::S950 {
                ("ATTACK", format!("{:.1} ms", rj950::attack(p.tone.resonance.value()) * 1000.0), KnobUnits::VcaAttack)
            } else {
                ("RESONANCE", format!("{:.0}%", p.tone.resonance.value() * 100.0), KnobUnits::Percent("Resonance (%)"))
            };
            self.knob(ui, 172.0, 286.0, label, value, &p.tone.resonance, setter, units);
        }
        self.knob(
            ui,
            262.0,
            286.0,
            "MASTER",
            format!("{:.0}%", p.tone.master.value() * 100.0),
            &p.tone.master,
            setter,
            KnobUnits::Percent("Master (%)"),
        );
        if self.button(
            ui,
            [42.0, 327.0, 106.0, 16.0],
            if doc.engine == Engine::S950 {
                "LINEAR DAC"
            } else {
                "CLASSIC PITCH"
            },
            "classic",
            p.tone.classic.value(),
        ) {
            change(setter, &p.tone.classic, !p.tone.classic.value());
        }
        if self.button(
            ui,
            [220.0, 327.0, 82.0, 16.0],
            "FILTER ON",
            "bypass",
            p.tone.filter.value(),
        ) {
            change(setter, &p.tone.filter, !p.tone.filter.value());
        }
        self.panel(ui, [325.0, 88.0, 644.0, 260.0], "WAVEFORM / SLICES");
        self.controls(ui, p, shared, doc, data, view);
        if doc.mode == Mode::Instrument {
            self.keyboard(ui, shared, doc, view);
        } else {
            self.pads(ui, shared, doc, data, view);
        }
        self.wave(ui, p, shared, doc, data, view);
        self.footer(ui, doc, data, view);
        if view.kit_menu {
            self.kit_menu(ui, doc, view);
        }
        if switched {
            doc.switch_engine(p.tone.resonance.value());
            view.kit_menu = false;
            view.marker = None;
            view.report.clear();
        }
        self.file_drop(ui, doc, view);
        if doc.mode != Mode::Instrument && !ui.ctx().wants_keyboard_input() {
            let keys = [
                Key::Num1,
                Key::Num2,
                Key::Num3,
                Key::Num4,
                Key::Num5,
                Key::Num6,
                Key::Num7,
                Key::Num8,
            ];
            for (i, key) in keys.into_iter().enumerate() {
                if ui.input(|s| s.key_pressed(key)) {
                    strike(shared, doc, doc.bank_start() + i);
                }
            }
        }
    }

    fn kit_menu(self, ui: &Ui, doc: &mut Document, view: &mut ViewState) {
        let mut chosen = None;
        egui::Area::new(ui.id().with("kit-list"))
            .order(Order::Foreground)
            .fixed_pos(self.pos(427.0, 57.0))
            .show(ui.ctx(), |ui| {
                Frame::popup(ui.style()).fill(PANEL).show(ui, |ui| {
                    for (n, label) in BANKS.into_iter().enumerate() {
                        if ui
                            .add_sized([186.0, 20.0], egui::Button::new(label))
                            .clicked()
                        {
                            doc.choose_kit(n);
                            view.kit_menu = false;
                        }
                    }
                    if doc.other != super::EngineBank::default()
                        && ui.button("Swap with saved legacy bank").clicked()
                    {
                        doc.restore_legacy_bank();
                        view.kit_menu = false;
                    }
                    ui.separator();
                    if let Some(kits) = view.kits.as_deref().and_then(OnceLock::get) {
                        match kits {
                            Ok(kits) => {
                                ScrollArea::vertical().max_height(165.0).show(ui, |ui| {
                                    for kit in kits {
                                        if ui
                                            .add_sized([186.0, 20.0], egui::Button::new(&kit.name))
                                            .clicked()
                                        {
                                            chosen = Some(library::Kit {
                                                name: kit.name.clone(),
                                                samples: kit.samples.clone(),
                                            });
                                        }
                                    }
                                });
                            }
                            Err(message) => {
                                ui.label(message);
                            }
                        }
                    } else {
                        ui.label("Preparing sample library…");
                    }
                    if ui
                        .add_sized([186.0, 20.0], egui::Button::new("Load kit folder…"))
                        .clicked()
                    {
                        view.start_dialog(FileAction::KitFolder, doc.engine);
                        view.kit_menu = false;
                    }
                });
            });
        if let Some(kit) = chosen {
            doc.choose_library_kit(kit);
            view.kit_menu = false;
            view.report.clear();
        }
    }

    fn wave(
        self,
        ui: &mut Ui,
        p: &Controls,
        shared: &Shared,
        doc: &mut Document,
        data: &Prepared,
        view: &mut ViewState,
    ) {
        let [x, y, w, h] = WAVE;
        let display_base = match self.surface.engine {
            Engine::Sp1200 => Color32::from_rgb(10, 22, 17),
            Engine::S950 => Color32::from_rgb(27, 20, 13),
        };
        self.display_frame(ui, WAVE, display_base);
        let source = match doc.mode {
            Mode::Drum => data.drums[doc.selected()].as_ref(),
            Mode::Chop => data.loop_audio.as_ref(),
            Mode::Instrument => data.instrument_audio.as_ref(),
        };
        let Some(audio) = source else {
            view.wave = WaveView::default();
            self.text(
                ui,
                x + 12.0,
                y + h * 0.5,
                "DROP OR LOAD A SAMPLE",
                12.0,
                self.surface.display(),
                true,
            );
            return;
        };
        view.wave.update_source(audio);
        let tools = os_plugkit::visibility::ml12_editor_tools();
        if !tools {
            view.wave.set_zoom(0, 0.5);
        }
        let bezel = self.rect(WAVE).shrink(2.0 * self.scale);
        let draw = ui.painter().with_clip_rect(bezel);
        self.shade(
            &draw,
            bezel,
            Color32::from_rgba_premultiplied(8, 10, 9, 24),
            Color32::from_black_alpha(37),
        );
        let base = self.rect([
            x + 2.0,
            y + 23.0,
            w - 4.0,
            h - 26.0,
        ]);
        let act = ui.interact(base, ui.id().with("wave-sample"), Sense::click_and_drag());
        let points_per_fraction = base.width() / view.wave.width();
        let pointer = act.interact_pointer_pos().map(|pos| {
            (view.wave.start + (pos.x - base.left()) / points_per_fraction).clamp(0.0, 0.999_999)
        });
        let cuts = if view.marker.is_some()
            || (data.media.loop_path == doc.media.loop_path && data.media.cuts != doc.media.cuts)
        {
            doc.media.cuts.clone().unwrap_or_else(|| data.cuts.clone())
        } else {
            data.cuts.clone()
        };
        let removed = doc.media.removed_slices;
        let active_cut = |t: f32, include_start: bool| {
            cuts.iter()
                .copied()
                .enumerate()
                .filter(|(i, _)| (include_start || *i != 0) && removed & (1 << i) == 0)
                .min_by(|(_, a), (_, b)| (a - t).abs().total_cmp(&(b - t).abs()))
                .filter(|(_, at)| (at - t).abs() * points_per_fraction < 13.0 * self.scale)
                .map(|(i, _)| i)
        };
        let active_slice = |t: f32| {
            (0..cuts.partition_point(|cut| *cut <= t))
                .rev()
                .find(|i| removed & (1 << i) == 0)
        };
        let chop = doc.mode == Mode::Chop;
        if act.drag_started_by(PointerButton::Primary) {
            view.marker = if chop {
                pointer.and_then(|t| active_cut(t, false))
            } else {
                None
            };
            view.panning_wave = view.marker.is_none();
        }
        if act.dragged_by(PointerButton::Primary) {
            if let (Some(t), Some(i)) = (pointer, view.marker) {
                let mut next = cuts.clone();
                let lo = cuts[i - 1];
                let hi = cuts.get(i + 1).copied().unwrap_or(1.0);
                let margin = ((hi - lo) * 0.2).min(0.002);
                next[i] = t.clamp(lo + margin, hi - margin);
                doc.media.cuts = Some(next);
            } else if view.panning_wave {
                view.wave
                    .pan(-ui.input(|i| i.pointer.delta().x) / points_per_fraction);
            }
        }
        if act.drag_stopped_by(PointerButton::Primary) {
            view.marker = None;
            view.panning_wave = false;
        }
        if act.hovered() && view.wave.zoom > 0 {
            let scroll = ui.input(|i| i.smooth_scroll_delta);
            let delta = if scroll.x.abs() > scroll.y.abs() {
                scroll.x
            } else {
                scroll.y
            };
            view.wave.pan(-delta / points_per_fraction);
        }
        if chop {
            if act.clicked()
                && let Some(i) = pointer.and_then(active_slice)
            {
                strike(shared, doc, i);
            }
            if act.secondary_clicked() {
                view.menu_time = pointer;
                view.menu_marker =
                    pointer.and_then(|t| active_cut(t, true).or_else(|| active_slice(t)));
            }
            act.context_menu(|ui| {
                let count = cuts
                    .iter()
                    .enumerate()
                    .filter(|&(i, _)| removed & (1 << i) == 0)
                    .count();
                if let Some(t) = view.menu_time {
                    let add = count < PAD_COUNT
                        && t > 0.0
                        && !cuts
                            .iter()
                            .enumerate()
                            .any(|(i, &at)| removed & (1 << i) == 0 && (at - t).abs() < 0.00001);
                    if ui.add_enabled(add, Button::new("Add Slice")).clicked() {
                        doc.slice_edit(&cuts, None, Some(t));
                        ui.close_menu();
                    }
                }
                if let Some(i) = view.menu_marker
                    && ui
                        .add_enabled(count > 1, Button::new(format!("Remove Slice {}", i + 1)))
                        .clicked()
                {
                    doc.slice_edit(&cuts, Some(i), None);
                    ui.close_menu();
                }
            });
        }
        let selected = if doc.mode == Mode::Instrument {
            0
        } else {
            doc.selected()
        };
        let selection = if chop {
            let marks = if view.marker.is_some() {
                doc.media.cuts.as_deref().unwrap_or(&cuts)
            } else {
                &cuts
            };
            slice_bounds(marks, doc.media.removed_slices, selected)
        } else {
            Some((0.0, 1.0))
        };
        let mark_center = selection.map_or(0.5, |(a, b)| a + (b - a) * 0.5);
        let center = if view.wave.zoom == 0 {
            mark_center
        } else {
            view.wave.start + view.wave.width() * 0.5
        };
        if tools
            && self.button(
                ui,
                [x + w - 56.0, y + 3.0, 24.0, 17.0],
                "−",
                "wave-zoom-out",
                false,
            )
        {
            view.wave.set_zoom(view.wave.zoom.saturating_sub(1), center);
        }
        if tools
            && self.button(
                ui,
                [x + w - 29.0, y + 3.0, 24.0, 17.0],
                "+",
                "wave-zoom-in",
                false,
            )
        {
            view.wave.set_zoom(view.wave.zoom + 1, center);
        }
        let name = if doc.mode == Mode::Instrument {
            ""
        } else {
            &doc.names[doc.mode.index()][selected]
        };
        let caption = if name.is_empty() || chop {
            audio.name.clone()
        } else {
            name.to_owned()
        };
        draw.with_clip_rect(self.rect([x + 5.0, y + 3.0, w - 118.0, 16.0]))
            .text(
                self.pos(x + 8.0, y + 12.0),
                Align2::LEFT_CENTER,
                caption,
                FontId::new(11.0 * self.scale, FontFamily::Monospace),
                self.surface.display(),
            );
        if tools {
            let zoom = ui.interact(
                self.rect([x + w - 115.0, y + 3.0, 42.0, 17.0]),
                ui.id().with("wave-zoom-reset"),
                Sense::click(),
            );
            self.text(
                ui,
                x + w - 112.0,
                y + 11.0,
                format!("{}×", 1 << view.wave.zoom),
                10.0,
                DIM,
                true,
            );
            if control_double_click(&zoom) {
                view.wave.set_zoom(0, 0.5);
            }
            zoom.on_hover_text("Double-click to reset the waveform zoom");
            if view.wave.zoom > 0 {
                let span = view.wave.width();
                if self.button(ui, [x, y + h + 4.0, 18.0, 12.0], "‹", "wave-left", false) {
                    view.wave.pan(-span * 0.25);
                }
                if self.button(ui, [x + w - 18.0, y + h + 4.0, 18.0, 12.0], "›", "wave-right", false) {
                    view.wave.pan(span * 0.25);
                }
                view.wave.start = self.wave_scroll(
                    ui, [x + 23.0, y + h + 5.0, w - 46.0, 10.0], view.wave.start, span,
                );
            }
        }
        let width = view.wave.width();
        let origin = view.wave.start;
        let screen_x = |t| base.left() + base.width() * (t - origin) / width;
        let display = self.surface.display();
        let draw = draw.with_clip_rect(base);
        let mid = base.center().y;
        let amp = base.height() * 0.47;
        let n = audio.sample.frames() as f32;
        let pad = if doc.mode == Mode::Instrument {
            doc.instrument.pad
        } else {
            doc.pads[doc.mode.index()][selected]
        }
        .checked();
        let region = data.region(doc.mode, selected).filter(|r| Arc::ptr_eq(&r.audio, audio));
        let trimmed = region.as_ref().map(|r| (r.start / n, r.end / n));
        let envelope_region = if view.marker.is_some() {
            selection
        } else {
            trimmed.or(selection)
        };
        let resonance = p.tone.resonance.value();
        let classic = p.tone.classic.value();
        let visible_sample = |t: f32| {
            match (trimmed, selection) {
                (Some((a, b)), Some((lo, hi))) if view.marker.is_none() =>
                    t < lo || t >= hi || (t >= a && t < b),
                _ => true,
            }
        };
        let gain = |t| {
            if let Some((a, b)) = envelope_region
                && t >= a
                && t <= b
            {
                dsp::preview_gain(
                    pad.with_shared_attack(doc.shared_attack),
                    doc.engine,
                    resonance,
                    classic,
                    (t - a) / (b - a),
                    (b - a) * n,
                    audio.sample.rate as f32,
                    view.marker.is_none() && region.as_ref().is_some_and(|r| r.trimmed),
                )
            } else {
                1.0
            }
        };
        if chop && let Some((a, b)) = selection {
            draw.rect_filled(
                Rect::from_min_max(
                    pos2(screen_x(a), base.top()),
                    pos2(screen_x(b), base.bottom()),
                ),
                0.0,
                self.surface.accent().gamma_multiply(0.15),
            );
        }
        if let Some((a, b)) = trimmed
            && selection
                .is_some_and(|(lo, hi)| (a - lo).abs() > 0.00001 || (b - hi).abs() > 0.00001)
        {
            for t in [a, b] {
                let x = screen_x(t);
                draw.line_segment(
                    [pos2(x, base.top()), pos2(x, base.bottom())],
                    Stroke::new(self.scale, display.gamma_multiply(0.65)),
                );
            }
        }
        draw.line_segment(
            [pos2(base.left(), mid), pos2(base.right(), mid)],
            Stroke::new(self.scale, display.gamma_multiply(0.20)),
        );
        let pixels = (base.width() * ui.ctx().pixels_per_point())
            .ceil()
            .clamp(1.0, 2048.0) as usize;
        let at = |i| origin + width * (i as f32 / pixels as f32);
        if width * n <= pixels as f32 {
            let first = (origin * n).floor() as usize;
            let last = ((origin + width) * n).ceil().min(n - 1.0) as usize;
            let points = (first..=last)
                .map(|i| {
                    let t = i as f32 / n;
                    visible_sample(t).then(|| pos2(screen_x(t), mid - audio.mono(i) * gain(t) * amp))
                })
                .collect::<Vec<_>>();
            for segment in points.split(Option::is_none) {
                if segment.len() == 1 {
                    draw.circle_filled(segment[0].unwrap(), self.scale.max(0.8), display);
                } else if segment.len() > 1 {
                    draw.add(Shape::line(segment.iter().flatten().copied().collect(),
                        Stroke::new(self.scale.max(0.8), display)));
                }
            }
        } else {
            for i in 0..pixels {
                let (a, b) = (at(i), at(i + 1));
                let t = (a + b) * 0.5;
                if !visible_sample(t) { continue; }
                let (a, b) = if let Some((lo, hi)) = envelope_region.filter(|&(lo, hi)| t >= lo && t < hi) {
                    (a.max(lo), b.min(hi))
                } else { (a, b) };
                let start = ((a * n).floor() as usize).min(n as usize - 1);
                let end = ((b * n).ceil() as usize).clamp(start + 1, n as usize);
                let (lo, hi) = audio.peaks(start, end);
                let x = screen_x(t);
                let envelope = gain(t) * amp;
                draw.line_segment(
                    [pos2(x, mid - hi * envelope), pos2(x, mid - lo * envelope)],
                    Stroke::new(base.width() / pixels as f32, display),
                );
            }
        }
        if chop {
            let markers = if view.marker.is_some() {
                doc.media.cuts.as_deref().unwrap_or(&cuts)
            } else {
                &cuts
            };
            for (i, &t) in markers.iter().enumerate() {
                let x = screen_x(t);
                if doc.media.removed_slices & (1 << i) != 0 || !base.x_range().contains(x) {
                    continue;
                }
                let ink =
                    self.surface
                        .accent()
                        .gamma_multiply(if i == selected { 1.0 } else { 0.58 });
                draw.line_segment(
                    [pos2(x, base.top()), pos2(x, base.bottom())],
                    Stroke::new(self.scale, ink),
                );
                draw.text(
                    pos2(x + 3.0 * self.scale, base.bottom() - 3.0 * self.scale),
                    Align2::LEFT_BOTTOM,
                    (i + 1).to_string(),
                    FontId::new(9.0 * self.scale, FontFamily::Monospace),
                    display,
                );
            }
        }
    }
    fn wave_scroll(self, ui: &mut Ui, at: [f32; 4], start: f32, span: f32) -> f32 {
        let rail = self.rect(at);
        let response = ui.interact(
            rail,
            ui.id().with("wave-scroll"),
            Sense::click_and_drag(),
        );
        let length = rail.width();
        let thumb_length = (length * span).max(5.0 * self.scale).min(length);
        let travel = length - thumb_length;
        let position = start / (1.0 - span).max(f32::EPSILON) * travel;
        let thumb = Rect::from_min_size(
            rail.left_top() + vec2(position, 0.0),
            vec2(thumb_length, rail.height()),
        );
        ui.painter().rect_filled(rail, 2.0, NEAR_BLACK);
        ui.painter().rect_filled(
            thumb,
            2.0,
            self.surface
                .display()
                .gamma_multiply(if response.hovered() { 0.7 } else { 0.42 }),
        );
        if travel > 0.0
            && (response.clicked() || response.dragged_by(PointerButton::Primary))
            && let Some(pos) = response.interact_pointer_pos()
        {
            let offset = pos.x - rail.left();
            return ((offset - thumb_length * 0.5) / travel).clamp(0.0, 1.0) * (1.0 - span);
        }
        start
    }

    fn pad_knob(
        self,
        ui: &mut Ui,
        x: f32,
        label: &str,
        shown: String,
        value: f32,
        range: ValueRange,
        key: (Mode, usize),
    ) -> Option<f32> {
        let y = 322.0;
        let center = self.pos(x, y);
        let radius = 10.0 * self.scale;
        let id = ui
            .id()
            .with((label, key.0.index(), key.0 == Mode::Instrument, key.1));
        let r = ui.interact(
            self.rect([x - 18.0, y - 11.0, 36.0, 23.0]),
            id,
            Sense::click_and_drag(),
        );
        let angle = (130.0 + 280.0 * range.normalize(value)).to_radians();
        self.knob_cap(ui, center, radius, angle);
        for (yy, text, ink) in [
            (y - 19.0, label, INK),
            (y + 19.0, &shown, self.surface.display()),
        ] {
            ui.painter().text(
                self.pos(x, yy),
                Align2::CENTER_CENTER,
                text,
                FontId::new(10.0 * self.scale, FontFamily::Monospace),
                ink,
            );
        }
        self.document_knob_input(ui, &r, value, range)
    }

    fn document_knob_input(self, ui: &Ui, r: &egui::Response, value: f32, range: ValueRange) -> Option<f32> {
        let typed = if let Some(reset) = range.reset {
            edit_on_double(ui, r, range.label, &format!("{value:.0}"), Some(reset))
                .and_then(parse_number)
        } else {
            None
        };
        if let Some(v) = typed.or_else(|| enter_number(r, range.label, value)) {
            return Some(range.clamp(v));
        }
        let drag = r.id.with("drag-value");
        if r.drag_started_by(PointerButton::Primary) {
            ui.data_mut(|data| data.insert_temp(drag, range.normalize(value)));
        }
        if r.dragged_by(PointerButton::Primary) {
            let delta =
                os_plugkit::control_input::drag(ui.input(|i| i.pointer.delta().y) / self.scale);
            let scale = if ui.input(|i| i.modifiers.shift) {
                0.001
            } else {
                0.007
            };
            let next = ui.data_mut(|data| {
                let next = (data
                    .get_temp::<f32>(drag)
                    .unwrap_or_else(|| range.normalize(value))
                    - delta * scale)
                    .clamp(0.0, 1.0);
                data.insert_temp(drag, next);
                next
            });
            return Some(range.denormalize(next));
        }
        if r.drag_stopped_by(PointerButton::Primary) {
            ui.data_mut(|data| data.remove::<f32>(drag));
        }
        None
    }

    fn controls(
        self,
        ui: &mut Ui,
        p: &Controls,
        shared: &Shared,
        doc: &mut Document,
        data: &Prepared,
        view: &mut ViewState,
    ) {
        let mode = doc.mode;
        let selected = doc.selected();
        let tools = os_plugkit::visibility::ml12_editor_tools();
        if mode == Mode::Chop {
            let bounds = [336.0, 274.0, 118.0, 22.0];
            let r = ui.interact(
                self.rect(bounds),
                ui.id().with("auto-slice"),
                Sense::click(),
            );
            self.keycap(
                ui,
                bounds,
                doc.media.auto_slice != AutoSlice::Off,
                r.hovered(),
                r.is_pointer_button_down_on(),
            );
            self.text(
                ui,
                342.0,
                285.0,
                format!("AUTO-SLICE · {}", doc.media.auto_slice.label()),
                10.0,
                INK,
                true,
            );
            let menu = r.id.with("thresholds");
            if r.clicked() {
                ui.memory_mut(|mem| mem.toggle_popup(menu));
            }
            egui::popup_below_widget(
                ui,
                menu,
                &r,
                PopupCloseBehavior::CloseOnClickOutside,
                |ui| {
                    for option in [
                        AutoSlice::Dull,
                        AutoSlice::Medium,
                        AutoSlice::Sharp,
                        AutoSlice::Off,
                        AutoSlice::Legacy,
                    ] {
                        if ui
                            .selectable_label(option == doc.media.auto_slice, option.label())
                            .clicked()
                        {
                            doc.media.auto_slice = option;
                            if option == AutoSlice::Off {
                                // Turning off detection keeps the current chop positions.
                                let current = if doc.media.loop_path == data.media.loop_path {
                                    &data.cuts[..]
                                } else {
                                    &[0.0][..]
                                };
                                if doc.media.cuts.is_none() {
                                    doc.media.cuts = Some(current.to_vec());
                                }
                            } else {
                                doc.auto_slice();
                            }
                            ui.memory_mut(|mem| mem.close_popup());
                        }
                    }
                    ui.separator();
                    if ui
                        .add(
                            egui::Slider::new(&mut doc.media.sensitivity, 0.0..=1.0)
                                .text("Sensitivity"),
                        )
                        .changed()
                        && doc.media.auto_slice != AutoSlice::Off
                    {
                        doc.auto_slice();
                    }
                },
            );
            if self.button(
                ui,
                [459.0, 274.0, 81.0, 22.0],
                "ZERO CROSS",
                "zero",
                doc.media.zero_cross,
            ) {
                doc.media.zero_cross = !doc.media.zero_cross;
            }
        } else if self.button(
            ui,
            [336.0, 274.0, 114.0, 22.0],
            "LOAD ONE-SHOT",
            "single",
            false,
        ) {
            load_file(doc, (mode == Mode::Drum).then_some(selected), view);
        }
        let root = doc.instrument.root();
        let (pad, trim) = if mode == Mode::Instrument {
            (&mut doc.instrument.pad, &mut doc.media.instrument_trim)
        } else {
            (
                &mut doc.pads[mode.index()][selected],
                &mut doc.media.trim[mode.index()][selected],
            )
        };
        if self.button(
            ui,
            [678.0, 274.0, 72.0, 22.0],
            "REVERSE",
            "reverse",
            pad.reverse,
        ) {
            pad.reverse = !pad.reverse;
        }
        let filter = if pad.use_s950 {
            format!("S950 {:02}", pad.s950)
        } else if doc.engine == Engine::S950 {
            "PAD LP OFF".into()
        } else {
            "SP LP".into()
        };
        if self.button(
            ui,
            [755.0, 274.0, 93.0, 22.0],
            &filter,
            "pad-filter",
            pad.use_s950,
        ) {
            pad.use_s950 = !pad.use_s950;
        }
        if self.button(
            ui,
            [853.0, 274.0, 103.0, 22.0],
            "AUDITION",
            "audition",
            false,
        ) {
            let action = if mode == Mode::Instrument {
                Audition::Key(root)
            } else {
                Audition::Pad(selected)
            };
            let _ = shared.audition.push(action);
        }
        let label = match mode {
            Mode::Drum => format!("PAD {:02}", selected + 1),
            Mode::Chop => format!("CHOP {:02}", selected + 1),
            Mode::Instrument => "ONE-SHOT".into(),
        };
        self.text(ui, 336.0, 312.0, label, 11.0, self.surface.display(), true);
        if mode == Mode::Drum && tools {
            let at = [336.0, 324.0, 89.0, 18.0];
            let r = ui.interact(
                self.rect(at),
                ui.id().with(("output", selected)),
                Sense::click(),
            );
            self.keycap(
                ui,
                at,
                pad.output != 0,
                r.hovered(),
                r.is_pointer_button_down_on(),
            );
            let label = if pad.output == 0 {
                format!("AUTO OUT {:02}", pad.split_output(selected))
            } else {
                format!("OUT {:02}", pad.output)
            };
            self.text(ui, 342.0, 333.0, label, 10.0, INK, true);
            if r.clicked() {
                pad.output = if pad.output == 0 {
                    (selected + 1) as u8
                } else {
                    0
                };
            }
            if let Some(v) = enter_number(&r, "Output 0 (Auto) to 32", f32::from(pad.output)) {
                pad.output = v.round().clamp(0.0, PAD_COUNT as f32) as u8;
            }
            r.on_hover_text(
                "Auto gives each pad its own Mixer insert when split outputs are enabled in the Channel Rack",
            );
        }
        let key = (mode, selected);
        if mode != Mode::Instrument
            && let Some(v) = self.pad_knob(
                ui,
                469.0,
                "TUNE",
                format!("{:+.0} st", pad.tune),
                pad.tune,
                ValueRange::new("Tune (semitones)", -24.0, 24.0).reset(0.0),
                key,
            )
        {
            pad.tune = v.round();
        }
        let attack = dsp::attack_seconds(pad.with_shared_attack(doc.shared_attack), doc.engine, p.tone.resonance.value()) * 1_000.0;
        if let Some(v) = self.pad_knob(
            ui,
            559.0,
            "ATTACK",
            format!("{attack:.1} ms"),
            attack,
            ValueRange::new("Attack (ms)", 0.0, 3000.0).squared(),
            key,
        ) {
            pad.attack = Some(v / 1_000.0);
        }
        let decay = pad.decay;
        if let Some(v) = self.pad_knob(
            ui,
            648.0,
            "DECAY",
            format!("{decay:.2} s"),
            decay,
            ValueRange::new("Decay (seconds)", 0.03, 12.0).squared(),
            key,
        ) {
            pad.decay = v;
        }
        let percent = f32::from(*trim) * 100.0 / TRIM_SCALE;
        if tools
            && let Some(v) = self.pad_knob(
                ui,
                738.0,
                "TRIM",
                format!("{percent:.1}%"),
                percent,
                ValueRange::new("Silence trimming threshold (%)", 0.0, 100.0).squared(),
                key,
            )
        {
            *trim = (v * TRIM_SCALE / 100.0).round() as u16;
        }
        let mix = pad.level * 100.0;
        if let Some(v) = self.pad_knob(
            ui,
            834.0,
            "MIX",
            format!("{mix:.0}%"),
            mix,
            ValueRange::new("Mix (%)", 0.0, 100.0),
            key,
        ) {
            pad.level = v / 100.0;
        }
    }

    fn keyboard(self, ui: &mut Ui, shared: &Shared, doc: &Document, view: &mut ViewState) {
        self.panel(ui, [31.0, 361.0, 938.0, 186.0], "INSTRUMENT KEYBOARD");
        let root = doc.instrument.root();
        let low = root - KEY_RANGE;
        let high = root + KEY_RANGE;
        let black = |note: u8| matches!(note % 12, 1 | 3 | 6 | 8 | 10);
        let whites = (low..=high).filter(|&note| !black(note)).count();
        let panel = self.rect([44.0, 395.0, 911.0, 128.0]);
        let key_width = panel.width() / whites as f32;
        let mut keys = Vec::with_capacity(49);
        let mut column = 0;
        for note in low..=high {
            let seam = panel.left() + column as f32 * key_width;
            let dark = black(note);
            let rect = if dark {
                Rect::from_min_size(
                    pos2(seam - key_width * 0.30, panel.top()),
                    vec2(key_width * 0.60, panel.height() * 0.61),
                )
                .intersect(panel)
            } else {
                column += 1;
                Rect::from_min_size(pos2(seam, panel.top()), vec2(key_width, panel.height()))
            };
            keys.push((note, rect, dark));
        }
        let act = ui.interact(
            panel,
            ui.id().with("instrument-keys"),
            Sense::click_and_drag(),
        );
        let down = act.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down());
        let at = down.then(|| act.interact_pointer_pos()).flatten();
        let hit = at.and_then(|pos| {
            keys.iter()
                .find(|(_, rect, dark)| *dark && rect.contains(pos))
                .or_else(|| {
                    keys.iter()
                        .find(|(_, rect, dark)| !*dark && rect.contains(pos))
                })
                .map(|key| key.0)
        });
        if hit != view.played_key {
            if let Some(note) = view.played_key.take() {
                let _ = shared.audition.push(Audition::Release(note));
            }
            if let Some(note) = hit {
                let _ = shared.audition.push(Audition::Key(note));
            }
            view.played_key = hit;
        }
        let active = shared.notes.load(Ordering::Relaxed);
        for dark in [false, true] {
            for &(note, rect, _) in keys.iter().filter(|key| key.2 == dark) {
                let down = active & (1 << (note - low)) != 0 || hit == Some(note);
                let fill = if down {
                    self.surface.accent()
                } else if dark {
                    NEAR_BLACK
                } else {
                    INK
                };
                ui.painter()
                    .rect_filled(rect.shrink(0.5 * self.scale), self.scale * 1.5, fill);
                if note % 12 == 0 || note == root {
                    let y = rect.bottom() - 13.0 * self.scale;
                    ui.painter().text(
                        pos2(rect.center().x, y),
                        Align2::CENTER_CENTER,
                        note_name(note),
                        FontId::new(10.0 * self.scale, FontFamily::Monospace),
                        if dark { INK } else { NEAR_BLACK },
                    );
                }
            }
        }
    }

    fn pads(self, ui: &mut Ui, shared: &Shared, doc: &mut Document, data: &Prepared, view: &mut ViewState) {
        self.panel(ui, [31.0, 361.0, 938.0, 186.0], "PADS / FADER ASSIGN");
        for (i, (assign, label)) in [
            (Assign::Mix, "MIX"),
            (Assign::Tune, "TUNE"),
            (Assign::Filter, "FILTER"),
        ]
        .into_iter()
        .enumerate()
        {
            if self.button(
                ui,
                [728.0 + 77.0 * i as f32, 363.0, 72.0, 19.0],
                label,
                ("assign", i),
                doc.assign == assign,
            ) {
                doc.assign = assign;
            }
        }
        let bank = doc.bank_start() / BANK_SIZE;
        for i in 0..4 {
            let label = ["A", "B", "C", "D"][i];
            if self.button(
                ui,
                [37.0, 429.0 + i as f32 * 23.0, 41.0, 19.0],
                label,
                ("bank", i),
                bank == i,
            ) {
                doc.selected = i * BANK_SIZE;
            }
        }
        let lit = shared.lights.load(Ordering::Relaxed);
        let start = doc.bank_start();
        for (slot, i) in (start..start + BANK_SIZE).enumerate() {
            let x = pad_x(slot);
            let a = &mut doc.pads[doc.mode.index()][i];
            let (value, range, readout) = match doc.assign {
                Assign::Mix => (
                    a.level * 100.0,
                    ValueRange::new("Mix (%)", 0.0, 100.0),
                    format!("{:.0}%", a.level * 100.0),
                ),
                Assign::Tune => (
                    a.tune,
                    ValueRange::new("Tune (semitones)", -24.0, 24.0).reset(0.0),
                    format!("{:+.0}", a.tune),
                ),
                Assign::Filter if a.use_s950 => (
                    f32::from(a.s950),
                    ValueRange::new("S950 LPF", 0.0, 99.0),
                    format!("LPF {:02}", a.s950),
                ),
                Assign::Filter => (
                    a.filter * 100.0,
                    ValueRange::new("Pad cutoff (%)", 2.0, 100.0),
                    format!("{:.0}%", a.filter * 100.0),
                ),
            };
            ui.painter().text(
                self.pos(x + PAD_SIZE / 2.0, 451.5),
                Align2::CENTER_CENTER,
                readout,
                FontId::new(10.0 * self.scale, FontFamily::Monospace),
                self.surface.display(),
            );
            for j in 0..7 {
                let y = 393.0 + 8.5 * j as f32;
                ui.painter().line_segment(
                    [self.pos(x + 35.0, y), self.pos(x + 59.0, y)],
                    Stroke::new(self.scale, Color32::from_rgb(56, 62, 70)),
                );
            }
            if let Some(value) = self.slider(
                ui,
                [x + 32.0, 393.0, 33.0, 52.0],
                &format!("fader-{i}"),
                value,
                true,
                range,
            ) {
                match doc.assign {
                    Assign::Mix => a.level = value / 100.0,
                    Assign::Tune => a.tune = value.round(),
                    Assign::Filter if a.use_s950 => a.s950 = value.round() as u8,
                    Assign::Filter => a.filter = value / 100.0,
                }
            }
            let active = lit & (1 << i) != 0;
            let area = [x, 461.0, PAD_SIZE, 57.0];
            let r = ui.interact(self.rect(area), ui.id().with(("pad", i)), Sense::click());
            self.pad_cap(
                ui,
                x,
                doc.selected() == i,
                active,
                r.is_pointer_button_down_on(),
                slot,
            );
            self.text(
                ui,
                x + 11.0,
                487.0,
                format!("{:02}", i + 1),
                22.0,
                NEAR_BLACK,
                false,
            );
            self.lamp(
                ui,
                x + PAD_SIZE - 13.0,
                474.0,
                3.5,
                active,
                Color32::from_rgb(255, 90, 50),
            );
            let key = usize::from(ROOT_KEY) + i;
            let labels = [
                "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
            ];
            self.text(
                ui,
                x + 62.0,
                501.5,
                format!("{}{}", labels[key % 12], key / 12),
                10.5,
                NEAR_BLACK,
                false,
            );
            let custom = &doc.names[doc.mode.index()][i];
            let name = if !custom.is_empty() {
                custom.clone()
            } else if doc.mode == Mode::Drum {
                data.drums[i].as_ref().map_or_else(
                    || {
                        if doc.media.drums[i].is_empty() {
                            "Empty".into()
                        } else {
                            "Missing sample".into()
                        }
                    },
                    |a| a.name.chars().take(15).collect::<String>(),
                )
            } else if slice_bounds(&data.cuts, doc.media.removed_slices, i).is_some() {
                format!("CHOP {:02}", i + 1)
            } else {
                "Empty".into()
            };
            let name_area = self.rect([x + 1.0, 525.0, PAD_SIZE - 2.0, 19.0]);
            let id = ui.id().with(("pad-label", doc.mode.index(), i));
            let editing = view.pad_rename.as_ref().is_some_and(|(mode, pad, _)| *mode == doc.mode && *pad == i);
            if editing {
                let (_, _, text) = view.pad_rename.as_mut().unwrap();
                let cancel = ui.input(|input| input.key_pressed(Key::Escape));
                let commit = ui.input(|input| input.key_pressed(Key::Enter));
                let field = ui.put(name_area, TextEdit::singleline(text).id(id).clip_text(true));
                if cancel || commit || field.lost_focus() {
                    if !cancel {
                        doc.names[doc.mode.index()][i] = text.trim().chars().take(80).collect();
                    }
                    view.pad_rename = None;
                }
            } else {
                let rename = ui.interact(name_area, id, Sense::click());
                let clicked = rename.clicked();
                rename.on_hover_text("Click to rename pad");
                if clicked || control_double_click(&r) {
                    // Egui focus alone does not give the embedded window native key events.
                    view.pad_rename = Some((doc.mode, i, name.clone()));
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
                    ui.memory_mut(|mem| mem.request_focus(id));
                    let mut state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
                    state.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                        egui::text::CCursor::new(0), egui::text::CCursor::new(name.chars().count()),
                    )));
                    state.store(ui.ctx(), id);
                }
                ui.painter().with_clip_rect(name_area).text(
                    self.pos(x + PAD_SIZE / 2.0, 533.5), Align2::CENTER_CENTER, name,
                    FontId::new(11.5 * self.scale, FontFamily::Proportional), INK,
                );
            }
            if r.is_pointer_button_down_on() && ui.input(|input| input.pointer.primary_pressed()) {
                strike(shared, doc, i);
            }
        }
    }

    fn footer(self, ui: &mut Ui, doc: &mut Document, data: &Prepared, view: &mut ViewState) {
        let label = match doc.mode {
            Mode::Chop => "DROP OR LOAD A LOOP",
            Mode::Drum => "DROP OR LOAD A ONE-SHOT FOR THE SELECTED PAD",
            Mode::Instrument => "DROP OR LOAD AN INSTRUMENT ONE-SHOT",
        };
        if self.button(ui, [32.0, 560.0, 665.0, 27.0], label, "load", false) {
            load_file(doc, (doc.mode == Mode::Drum).then(|| doc.selected()), view);
        }
        if doc.mode != Mode::Instrument
            && self.button(
                ui,
                [704.0, 560.0, 151.0, 27.0],
                "EXPORT MIDI MAP",
                "midi",
                false,
            )
        {
            view.start_dialog(FileAction::ExportMidi, doc.engine);
        }
        self.text(
            ui,
            871.0,
            574.0,
            if doc.mode == Mode::Instrument {
                format!(
                    "MIDI {}–{}",
                    doc.instrument.root() - KEY_RANGE,
                    doc.instrument.root() + KEY_RANGE
                )
            } else {
                "MIDI 36–67".into()
            },
            10.5,
            self.surface.display(),
            true,
        );
        self.text(
            ui,
            34.0,
            599.0,
            if data.media != doc.media || data.engine != doc.engine {
                "Preparing samples..."
            } else if data.status.is_empty() {
                if view.report.is_empty() {
                    if doc.engine == Engine::S950 {
                        "RJ-950 DSP"
                    } else {
                        "PITCHER DSP"
                    }
                } else {
                    &view.report
                }
            } else {
                &data.status
            },
            10.0,
            INK,
            true,
        );
    }
    fn file_drop(self, ui: &Ui, doc: &mut Document, view: &mut ViewState) {
        let (pos, paths) = ui.input(|i| {
            (
                i.pointer.hover_pos(),
                i.raw
                    .dropped_files
                    .iter()
                    .filter_map(|f| f.path.clone())
                    .collect::<Vec<_>>(),
            )
        });
        if paths.is_empty() {
            return;
        }
        let at = pos.map(|p| self.point(p));
        let hit = at.and_then(|p| {
            (0..BANK_SIZE).find(|&i| {
                p.x >= pad_x(i) && p.x <= pad_x(i) + PAD_SIZE && (451.0..=526.0).contains(&p.y)
            })
        });
        let target = if doc.mode == Mode::Drum {
            Some(hit.map_or_else(|| doc.selected(), |i| doc.bank_start() + i))
        } else {
            None
        };
        for (i, path) in paths.into_iter().enumerate() {
            if i > 0 && target.is_none() {
                break;
            }
            accept(path, doc, target.map(|n| n + i), view);
        }
    }
}

fn note_name(note: u8) -> String {
    let names = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    format!(
        "{}{}",
        names[usize::from(note % 12)],
        i16::from(note) / 12 - 1
    )
}

fn pad_x(i: usize) -> f32 {
    90.0 + 109.0 * i as f32
}
fn strike(shared: &Shared, doc: &mut Document, i: usize) {
    doc.selected = i.min(PAD_COUNT - 1);
    let _ = shared.audition.push(Audition::Pad(doc.selected));
}
fn load_file(doc: &Document, pad: Option<usize>, view: &mut ViewState) {
    view.start_dialog(FileAction::Load(pad, doc.mode), doc.engine);
}
fn accept(path: PathBuf, doc: &mut Document, pad: Option<usize>, view: &mut ViewState) {
    if pad.is_some_and(|i| i >= PAD_COUNT) {
        return;
    }
    if let Some(path) = path.to_str() {
        doc.load(path, pad);
        view.report.clear();
    } else {
        view.report = "Could not read the sample path.".into();
    }
}
fn midi_map() -> Vec<u8> {
    use os_smf::{Event, Kind, Smf, Track};
    let events = (0..PAD_COUNT as u8)
        .flat_map(|i| {
            let key = ROOT_KEY + i;
            let tick = u32::from(i) * 48;
            [
                Event {
                    tick,
                    kind: Kind::NoteOn {
                        channel: 0,
                        key,
                        velocity: 100,
                    },
                },
                Event {
                    tick: tick + 45,
                    kind: Kind::NoteOff {
                        channel: 0,
                        key,
                        velocity: 0,
                    },
                },
            ]
        })
        .collect();
    os_smf::write(&Smf {
        format: 1,
        ppq: 96,
        tracks: vec![Track { events }],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_selects_bank_d_and_types_whole_tune_and_attack() {
        let ctx = Context::default();
        let mut view = ViewState::default();
        view.build_editor(&ctx);
        let sampler = super::super::Sampler::default();
        let mut doc = Document::default();
        let mut time = 0.0;
        let mut frame = |events, doc: &mut Document, view: &mut ViewState| {
            time += 0.035;
            ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        Pos2::ZERO,
                        vec2(WIDTH as f32, HEIGHT as f32),
                    )),
                    events,
                    time: Some(time),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        let face = Face {
                            area: ui.max_rect(),
                            scale: 1.0,
                            surface: view.surface(ctx, doc.engine),
                        };
                        face.controls(ui, &sampler.p, &sampler.shared, doc, &sampler.audio, view);
                        face.pads(ui, &sampler.shared, doc, &sampler.audio, view);
                        face.wave(ui, &sampler.p, &sampler.shared, doc, &sampler.audio, view);
                    });
                },
            )
        };
        let click = |x, y, button, pressed| {
            let pos = pos2(x, y);
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]
        };
        frame(vec![], &mut doc, &mut view);
        frame(
            click(53.0, 508.0, PointerButton::Primary, true),
            &mut doc,
            &mut view,
        );
        frame(
            click(53.0, 508.0, PointerButton::Primary, false),
            &mut doc,
            &mut view,
        );
        assert_eq!(doc.selected(), 24);
        frame(
            vec![Event::PointerMoved(pos2(469.0, 322.0))],
            &mut doc,
            &mut view,
        );
        for _ in 0..2 {
            frame(
                click(469.0, 322.0, PointerButton::Primary, true),
                &mut doc,
                &mut view,
            );
            frame(
                click(469.0, 322.0, PointerButton::Primary, false),
                &mut doc,
                &mut view,
            );
        }
        frame(vec![], &mut doc, &mut view);
        frame(vec![Event::Text("-5.6".into())], &mut doc, &mut view);
        frame(
            vec![Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            &mut doc,
            &mut view,
        );
        assert_eq!(doc.pads[0][24].tune, -6.0);
        frame(
            vec![Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            &mut doc,
            &mut view,
        );
        frame(
            vec![Event::PointerMoved(pos2(559.0, 322.0))],
            &mut doc,
            &mut view,
        );
        frame(
            click(559.0, 322.0, PointerButton::Secondary, true),
            &mut doc,
            &mut view,
        );
        frame(
            click(559.0, 322.0, PointerButton::Secondary, false),
            &mut doc,
            &mut view,
        );
        frame(vec![], &mut doc, &mut view);
        frame(vec![Event::Text("250".into())], &mut doc, &mut view);
        frame(
            vec![Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            &mut doc,
            &mut view,
        );
        assert_eq!(doc.pads[0][24].attack, Some(0.25));
        frame(
            vec![Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            &mut doc,
            &mut view,
        );
        frame(click(130.0, 533.0, PointerButton::Primary, true), &mut doc, &mut view);
        let opened = frame(click(130.0, 533.0, PointerButton::Primary, false), &mut doc, &mut view);
        assert!(opened.viewport_output[&egui::ViewportId::ROOT].commands.iter()
            .any(|command| matches!(command, egui::ViewportCommand::Focus)));
        frame(vec![], &mut doc, &mut view);
        frame(vec![Event::Text("Bank D Kick".into())], &mut doc, &mut view);
        frame(
            vec![Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            &mut doc,
            &mut view,
        );
        assert_eq!(doc.names[0][24], "Bank D Kick");
        let reopened: Document = serde_json::from_slice(&serde_json::to_vec(&doc).unwrap()).unwrap();
        assert_eq!(reopened.names[0][24], "Bank D Kick");

        doc.selected = 0;
        frame(vec![], &mut doc, &mut view);
        frame(
            click(942.0, 137.0, PointerButton::Primary, true),
            &mut doc,
            &mut view,
        );
        frame(
            click(942.0, 137.0, PointerButton::Primary, false),
            &mut doc,
            &mut view,
        );
        assert_eq!(view.wave.zoom, 1);
        for _ in 0..2 {
            frame(
                click(858.0, 137.0, PointerButton::Primary, true),
                &mut doc,
                &mut view,
            );
            frame(
                click(858.0, 137.0, PointerButton::Primary, false),
                &mut doc,
                &mut view,
            );
        }
        assert_eq!(
            (view.wave.zoom, view.wave.start),
            (0, 0.0)
        );
        doc.mode = Mode::Chop;
        doc.selected = 0;
        frame(vec![], &mut doc, &mut view);
        for (x, y) in [(500.0, 201.0), (219.0, 490.0)] {
            view.wave.set_zoom(1, 0.25);
            let before = (view.wave.zoom, view.wave.start);
            frame(vec![], &mut doc, &mut view);
            frame(click(x, y, PointerButton::Primary, true), &mut doc, &mut view);
            frame(click(x, y, PointerButton::Primary, false), &mut doc, &mut view);
            assert_eq!((view.wave.zoom, view.wave.start), before);
        }
        assert_eq!(doc.selected(), 1);
    }

    #[test]
    fn recreated_editor_uploads_all_faceplate_textures() {
        let mut view = ViewState::default();
        for _ in 0..2 {
            let ctx = Context::default();
            view.build_editor(&ctx);
            let output = ctx.run(RawInput::default(), |ctx| {
                view.surface(ctx, Engine::Sp1200);
            });
            assert_eq!(
                output
                    .textures_delta
                    .set
                    .iter()
                    .filter(|(id, _)| *id != TextureId::default())
                    .count(),
                3
            );
            let output = ctx.run(RawInput::default(), |ctx| {
                view.surface(ctx, Engine::S950);
            });
            assert_eq!(
                output
                    .textures_delta
                    .set
                    .iter()
                    .filter(|(id, _)| *id != TextureId::default())
                    .count(),
                1
            );
        }
    }

    #[test]
    fn cancelled_picker_preserves_media_and_selected_file_targets_original_pad() {
        let mut view = ViewState::default();
        let mut doc = Document::default();
        let original = doc.clone();
        let finish = |view: &mut ViewState, doc: &mut Document, path| {
            let worker = std::thread::spawn(move || path);
            while !worker.is_finished() {
                std::thread::yield_now();
            }
            view.dialog = Some(PendingDialog {
                action: FileAction::Load(Some(2), Mode::Drum),
                engine: doc.engine,
                worker,
            });
            view.finish_dialog(doc);
        };
        finish(&mut view, &mut doc, None);
        assert_eq!(doc, original);
        finish(&mut view, &mut doc, Some(PathBuf::from("sample.wav")));
        assert_eq!(doc.media.drums[2], "sample.wav");
        assert_eq!(doc.selected(), 2);
    }
}
