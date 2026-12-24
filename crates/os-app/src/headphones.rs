// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Headphone correction lives only at the physical output, never in Engine/export/project state.
use crate::{
    app::App,
    dialog::{Body, Field},
    settings_file,
};
#[cfg(not(test))]
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Mutex,
};
use std::{io::Read, sync::mpsc, time::Duration};

pub const CATALOG: &str = include_str!("../assets/headphones/catalog.tsv");
const REV: &str = include_str!("../assets/headphones/REVISION");
pub(crate) const AUTO_GAIN_VISIBILITY: &str = "visible_headphones_auto_gain";
pub(crate) const IMPORT_VISIBILITY: &str = "visible_headphone-profile-import";
const PERSONAL: &str = "headphones_personal_profiles";
const AUTO_GAIN: &str = "headphones_auto_gain";
const H200_PATH: &str = "oratory1990/bundled-adam-h200";

const HPM1000_PATH: &str = "SeokHwan-BAE1234/bundled-behringer-hpm1000";
const G522_NAME: &str = "Logitech G522 LIGHTSPEED";
const G522_PATH: &str = "GadgetryTech/bundled-logitech-g522-lightspeed";
const HD668B_PATH: &str = "oratory1990/over-ear/Superlux%20HD%20668B";

fn bundled_text(path: &str) -> Option<&'static str> {
    match path {
        H200_PATH => Some(include_str!("../assets/headphones/adam-audio-h200.txt")),
        HPM1000_PATH => Some(include_str!("../assets/headphones/behringer-hpm1000.txt")),
        G522_PATH => Some(include_str!("../assets/headphones/logitech-g522-lightspeed.txt")),
        HD668B_PATH => Some(include_str!("../assets/headphones/superlux-hd668b.txt")),
        _ => None,
    }
}

pub fn is_bundled(path: &str) -> bool {
    bundled_text(path).is_some()
}

pub fn catalog() -> &'static Vec<(&'static str, &'static str)> {
    static C: std::sync::OnceLock<Vec<(&str, &str)>> = std::sync::OnceLock::new();
    C.get_or_init(|| {
        // Append bundled entries so the pinned AutoEq cache indices stay valid.
        CATALOG
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .chain([
                ("ADAM Audio H200", H200_PATH),
                ("Behringer HPM1000", HPM1000_PATH),
                (G522_NAME, G522_PATH),
            ])
            .collect()
    })
}
#[derive(Clone, Copy, Default, Debug)]
pub struct Band {
    kind: u8,
    hz: f64,
    db: f64,
    q: f64,
}
#[derive(Clone, Copy, Debug)]
pub struct Profile {
    bands: [Band; 12],
    count: usize,
    preamp: f64,
}
impl Default for Profile {
    fn default() -> Self {
        Self {
            bands: [Band::default(); 12],
            count: 0,
            preamp: 0.,
        }
    }
}
pub fn parse(text: &str) -> Result<Profile, String> {
    let mut p = Profile::default();
    let mut pre = false;
    for l in text.lines() {
        let w: Vec<_> = l.split_whitespace().collect();
        if l.trim_start().starts_with("Filter") && w.first()!=Some(&"Filter") {
            return Err("Invalid headphone filter header".into());
        }
        if w.first() == Some(&"Preamp:") {
            p.preamp = w
                .get(1)
                .and_then(|s| s.parse().ok())
                .ok_or("Invalid preamp")?;
            pre = true;
        } else if w.first() == Some(&"Filter") {
            if w.len() != 12
                || w[2] != "ON"
                || w[4] != "Fc"
                || w[6] != "Hz"
                || w[7] != "Gain"
                || w[9] != "dB"
                || w[10] != "Q"
            {
                return Err("Unsupported headphone filter".into());
            }
        }
    }
    // The AutoEq text has 12 whitespace-delimited fields in each filter line.
    p.count = 0;
    for l in text.lines().filter(|l| l.split_whitespace().next()==Some("Filter")) {
        let w: Vec<_> = l.split_whitespace().collect();
        let kind = match w[3] {
            "PK" => 0,
            "LSC" => 1,
            "HSC" => 2,
            _ => return Err("Unsupported filter type".into()),
        };
        let num = |i: usize| -> Result<f64, String> {
            w[i].parse().map_err(|_| "Invalid filter value".into())
        };
        let b = Band {
            kind,
            hz: num(5)?,
            db: num(8)?,
            q: num(11)?,
        };
        if !b.hz.is_finite()
            || !(10. ..=24000.).contains(&b.hz)
            || !b.db.is_finite()
            || b.db.abs() > 30.
            || !b.q.is_finite()
            || !(0.05..=30.).contains(&b.q)
            || p.count == 12
        {
            return Err("Unsafe headphone profile".into());
        }
        p.bands[p.count] = b;
        p.count += 1;
    }
    if !pre || !p.preamp.is_finite() || !(-60. ..=0.).contains(&p.preamp) || p.count == 0 {
        return Err("Incomplete headphone profile".into());
    }
    Ok(p)
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct PersonalProfile { name: String, text: String }

fn personal_profiles() -> Vec<PersonalProfile> {
    settings_file::get(PERSONAL).and_then(|s| serde_json::from_str::<Vec<PersonalProfile>>(&s).ok())
        .unwrap_or_default().into_iter().take(64)
        .filter(|p| p.name.len() <= 160 && p.text.len() <= 16384 && parse(&p.text).is_ok()).collect()
}

// OLLO's individual XPS files are EQ data, not Microsoft XPS documents.
fn xps_text(text: &str) -> Result<String, String> {
    let doc = roxmltree::Document::parse(text).map_err(|_| "Invalid XPS calibration XML")?;
    let root = doc.root_element();
    if root.tag_name().name() != "struct" { return Err("Not an XPS headphone calibration profile".into()); }
    let mut bands = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for node in root.children().filter(|n| n.is_element()) {
        let index = node.tag_name().name().strip_prefix("Band_").and_then(|s| s.parse::<u8>().ok())
            .filter(|i| (1..=12).contains(i)).ok_or("Unsupported XPS calibration band")?;
        if !seen.insert(index) { return Err("Duplicate XPS calibration band".into()); }
        let field = |name| -> Result<&str, String> {
            let mut found = node.children().filter(|n| n.is_element() && n.tag_name().name() == name);
            let value = found.next().and_then(|n| n.text()).ok_or_else(|| format!("Missing XPS {name}"))?;
            if found.next().is_some() { return Err(format!("Duplicate XPS {name}")); }
            Ok(value.trim())
        };
        if node.children().filter(|n| n.is_element()).any(|n| !["Type", "Freq", "Gain", "Q"].contains(&n.tag_name().name())) {
            return Err("Unsupported XPS calibration field".into());
        }
        let kind = match field("Type")? { "PEAK" => "PK", "LOW_SHELF" => "LSC", "HIGH_SHELF" => "HSC", _ => return Err("Unsupported XPS filter type".into()) };
        let number = |name| -> Result<f64, String> { field(name)?.parse().map_err(|_| format!("Invalid XPS {name}")) };
        let (hz, db, q) = (number("Freq")?, number("Gain")?, number("Q")?);
        if !hz.is_finite() || !(0. ..=24000.).contains(&hz) || !db.is_finite() || db.abs()>30. || !q.is_finite() || !(0.05..=30.).contains(&q) {
            return Err("Unsafe XPS calibration values".into());
        }
        // Manufacturer files use sub-audible frequencies as inactive, zero-gain placeholders.
        if db == 0. { continue; }
        if hz < 10. { return Err("Unsupported active XPS filter frequency".into()); }
        bands.push((kind, hz, db, q));
    }
    if seen.is_empty() { return Err("XPS profile has no calibration bands".into()); }
    let headroom = bands.iter().map(|(_,_,db,_)| db.max(0.)).sum::<f64>();
    if headroom > 60. { return Err("XPS profile requires excessive headroom".into()); }
    if bands.is_empty() { bands.push(("PK", 1000., 0., 1.)); }
    let mut result = format!("Preamp: -{headroom} dB\n");
    for (i,(kind,hz,db,q)) in bands.iter().enumerate() {
        result.push_str(&format!("Filter {}: ON {kind} Fc {hz} Hz Gain {db} dB Q {q}\n", i+1));
    }
    parse(&result)?;
    Ok(result)
}

#[derive(Default)]
pub struct Form {
    pub search: Field,
    pub results: Vec<usize>,
    pub scroll: usize,
    pub selected: usize,
    personal: Vec<PersonalProfile>,
}
impl Form {
    pub fn new() -> Self {
        let mut f = Self { personal: personal_profiles(), ..Self::default() };
        f.filter();
        f
    }
    pub fn filter(&mut self) {
        let compact = |text: &str| text.chars().filter(|c| c.is_alphanumeric()).collect::<String>();
        let query = self.search.text.to_lowercase();
        let terms: Vec<_> = query.split_whitespace().collect();
        let compact_terms: Vec<_> = terms.iter().map(|term| compact(term)).collect();
        self.results = catalog().iter().map(|(name,_)| *name)
            .chain(self.personal.iter().map(|p| p.name.as_str()))
            .enumerate()
            .filter(|(_, name)| {
                let name = name.to_lowercase();
                if terms.iter().all(|term| name.contains(*term)) {
                    return true;
                }
                let name = compact(&name);
                compact_terms.iter().all(|term| !term.is_empty() && name.contains(term))
            })
            .map(|(i, _)| i)
            .collect();
        self.scroll = 0;
        self.selected = 0;
    }
    pub fn entry(&self, i: usize) -> Option<(&str, &str)> {
        if let Some(&(name,path)) = catalog().get(i) { Some((name,path)) }
        else { self.personal.get(i.checked_sub(catalog().len())?).map(|p| (p.name.as_str(), "Personal")) }
    }
    pub fn scroll(&mut self, delta: isize) {
        self.scroll = self
            .scroll
            .saturating_add_signed(delta)
            .min(self.results.len().saturating_sub(10));
    }
}
pub struct UiState {
    pub name: String,
    pub on: bool,
    pub auto_gain: bool,
    pub status: String,
    profile: Option<Profile>,
    makeup: f64,
    text: String,
}
impl Default for UiState {
    fn default() -> Self {
        let name = settings_file::get("headphones_model").unwrap_or_default();
        let text = settings_file::get("headphones_profile")
            .and_then(|s| serde_json::from_str::<String>(&s).ok())
            .unwrap_or_default();
        let profile = parse(&text).ok();
        let on =
            profile.is_some() && settings_file::get("headphones_on").as_deref() == Some("true");
        let state = Self {
            name,
            on,
            auto_gain: settings_file::flag(AUTO_GAIN, true),
            status: String::new(),
            profile,
            makeup: profile.map(level_match).unwrap_or(1.),
            text,
        };
        state.apply();
        state
    }
}
impl UiState {
    fn apply(&self) {
        publish(self.profile.unwrap_or_default(), self.on, self.auto_gain.then_some(self.makeup));
    }

    fn save(&self) {
        settings_file::write_all(&[
            ("headphones_model".into(), self.name.clone()),
            ("headphones_on".into(), self.on.to_string()),
            (
                "headphones_profile".into(),
                serde_json::to_string(&self.text).unwrap(),
            ),
        ]);
    }
}
pub struct Job {
    rx: mpsc::Receiver<Result<(String, String, Profile, f64), String>>,
}
pub fn open(app: &mut App) {
    app.show_form(Body::Headphones(Form::new()));
}
pub fn toggle(app: &mut App) {
    if app.state.headphones.profile.is_none() {
        if app
            .state
            .dialogs
            .iter()
            .any(|m| matches!(m.body, Body::Headphones(_)))
        {
            app.state.headphones.status = "Choose a headphone model from the list first.".into();
            app.invalidate();
        } else {
            open(app);
        }
        return;
    }
    let s = &mut app.state.headphones;
    s.on = !s.on;
    s.apply();
    s.save();
    app.invalidate();
}

pub(crate) fn toggle_auto_gain(app: &mut App) {
    let s = &mut app.state.headphones;
    s.auto_gain = !s.auto_gain;
    if s.on {
        s.apply();
    }
    settings_file::set_flag(AUTO_GAIN, s.auto_gain);
    app.invalidate();
}

pub fn select(app: &mut App, index: usize) {
    let personal = personal_profiles();
    let choice = if let Some(&(name,_))=catalog().get(index) { Some((name.to_owned(),None)) }
        else { index.checked_sub(catalog().len()).and_then(|i| personal.get(i)).map(|p| (p.name.clone(),Some(p.text.clone()))) };
    let Some((name, personal_text)) = choice else { return };
    if app.headphone_job.is_some() {
        return;
    }
    if let Some(m) = app.state.dialogs.last_mut() {
        if let Body::Headphones(f) = &mut m.body {
            if let Some(n) = f.results.iter().position(|&i| i == index) {
                f.selected = n;
            }
        }
    }
    app.state.headphones.status = format!("Loading {name}...");
    let (tx, rx) = mpsc::channel();
    app.headphone_job = Some(Job { rx });
    std::thread::spawn(move || {
        let result = personal_text.map_or_else(|| load(index), Ok).and_then(|text| {
            let profile = parse(&text)?;
            Ok((name, text, profile, level_match(profile)))
        });
        let _ = tx.send(result);
    });
    app.invalidate();
}

pub(crate) fn import_dialog(app: &mut App) {
    if !crate::workspace_visibility::shown(IMPORT_VISIBILITY) || app.headphone_job.is_some() { return; }
    let dialog = crate::filedlg::FileDlg::new(crate::filedlg::Mode::Open,
        "Import headphone profile", "headphone-profile", crate::dialog::Then::HeadphoneImport)
        .filter("Headphone calibration", &["xps", "txt"]);
    app.file_dialog(dialog);
}

pub(crate) fn import_done(app: &mut App, path: &std::path::Path) {
    let result = (|| -> Result<usize, String> {
        if app.headphone_job.is_some() { return Err("Wait for the current profile to finish loading.".into()); }
        let mut text=String::new();
        std::fs::File::open(path).map_err(|_| "Could not open the headphone profile")?
            .take(16385).read_to_string(&mut text).map_err(|_| "Profile must be UTF-8 text")?;
        if text.len()>16384 { return Err("Profile is too large (maximum 16 KiB)".into()); }
        let text=match path.extension().and_then(|s|s.to_str()).unwrap_or_default().to_ascii_lowercase().as_str() {
            "xps" => xps_text(&text)?, "txt" => {parse(&text)?;text}, _ => return Err("Choose an XPS calibration or AutoEq TXT profile".into()),
        };
        let mut profiles=personal_profiles();
        let index=if let Some(i)=profiles.iter().position(|p| p.text==text) {i} else {
            if profiles.len()>=64 {return Err("The personal profile library is full (64 profiles).".into());}
            let stem=path.file_stem().and_then(|s|s.to_str()).unwrap_or("Imported profile");
            let mut bytes=0;
            let stem:String=stem.chars().filter(|c|!c.is_control()).take(80)
                .take_while(|c|{bytes+=c.len_utf8();bytes<=120}).collect();
            let base=format!("{} (personal)",if stem.is_empty(){"Imported profile"}else{&stem});
            let mut name=base.clone();let mut number=2;
            while profiles.iter().any(|p|p.name==name) {name=format!("{base} {number}");number+=1;}
            let i=profiles.len();profiles.push(PersonalProfile{name,text});i
        };
        settings_file::write_all(&[(PERSONAL.into(),serde_json::to_string(&profiles).unwrap())]);
        for modal in &mut app.state.dialogs {
            if let Body::Headphones(f)=&mut modal.body {
                f.personal=profiles.clone();f.search.set("");f.filter();
                if let Some(pos)=f.results.iter().position(|&i|i==catalog().len()+index) {
                    f.selected=pos;f.scroll=pos.saturating_sub(9);
                }
            }
        }
        Ok(catalog().len()+index)
    })();
    match result { Ok(i)=>select(app,i), Err(e)=>app.state.headphones.status=e }
    app.invalidate();
}
/// Exercise the same search and loader used by the headphone selector in packaged builds.
pub(crate) fn verify_packaged() {
    let mut form = Form::new();
    for query in ["G522", G522_NAME] {
        form.search.set(query);
        form.filter();
        let index = form.results.iter().copied()
            .find(|&index| catalog().get(index) == Some(&(G522_NAME, G522_PATH)))
            .expect("G522 appears in headphone search results");
        assert!(is_bundled(G522_PATH));
        let profile = parse(&load(index).expect("G522 loads offline")).expect("G522 correction parses");
        assert_eq!(profile.count, 7);
        assert_eq!(profile.preamp, -7.2);
    }
    println!("Logitech G522 LIGHTSPEED offline headphone profile verified");
}

fn load(index: usize) -> Result<String, String> {
    let (_, path) = catalog()[index];
    if let Some(text) = bundled_text(path) {
        parse(text)?;
        return Ok(text.to_owned());
    }
    let cache = os_paths::user_dir().map(|p| {
        p.join("Headphone profiles")
            .join(REV.trim())
            .join(format!("{index}.txt"))
    });
    if let Some(p) = cache.as_ref() {
        if let Ok(s) = std::fs::read_to_string(p) {
            if parse(&s).is_ok() {
                return Ok(s);
            }
        }
    }
    let text = fetch(path)?;
    if let Some(p) = cache {
        if let Some(parent) = p.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(p, &text);
    }
    Ok(text)
}
fn fetch(path: &str) -> Result<String, String> {
    let file = path.rsplit('/').next().ok_or("Missing profile path")?;
    let url=format!("https://raw.githubusercontent.com/jaakkopasanen/AutoEq/{}/results/{path}/{file}%20ParametricEQ.txt",REV.trim());
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(20))
        .build();
    let response=agent.get(&url).call().map_err(|_|"Could not download this profile. Check your connection and try again. Your current correction is unchanged.".to_string())?;
    let mut text = String::new();
    response
        .into_reader()
        .take(16385)
        .read_to_string(&mut text)
        .map_err(|e| e.to_string())?;
    if text.len() > 16384 {
        return Err("Profile is too large".into());
    }
    parse(&text)?;
    Ok(text)
}
pub fn tick(app: &mut App) {
    let Some(job) = app.headphone_job.as_ref() else {
        return;
    };
    let result = match job.rx.try_recv() {
        Ok(v) => v,
        Err(mpsc::TryRecvError::Empty) => return,
        Err(_) => Err("Profile download stopped. Please try again.".into()),
    };
    app.headphone_job = None;
    let s = &mut app.state.headphones;
    match result {
        Ok((name, text, profile, makeup)) => {
            s.name = name;
            s.on = true;
            s.profile = Some(profile);
            s.makeup = makeup;
            s.text = text;
            s.status = format!("{} loaded", s.name);
            s.apply();
            s.save();
        }
        Err(e) => s.status = e,
    }
    app.invalidate();
}
#[derive(Clone, Copy, Default)]
struct Config {
    profile: Profile,
    on: bool,
    makeup: Option<f64>,
}
#[cfg(not(test))]
static CONFIG: Mutex<Config> = Mutex::new(Config {
    profile: Profile {
        bands: [Band {
            kind: 0,
            hz: 0.,
            db: 0.,
            q: 0.,
        }; 12],
        count: 0,
        preamp: 0.,
    },
    on: false,
    makeup: None,
});
#[cfg(not(test))]
static GENERATION: AtomicU64 = AtomicU64::new(1);
#[cfg(test)]
thread_local! {static TEST_CONFIG:std::cell::Cell<(u64,Config)>=std::cell::Cell::new((1,Config::default()));}
fn publish(profile: Profile, on: bool, makeup: Option<f64>) {
    let config = Config { profile, on, makeup };
    #[cfg(test)]
    TEST_CONFIG.with(|c| c.set((c.get().0 + 1, config)));
    #[cfg(not(test))]
    if let Ok(mut c) = CONFIG.lock() {
        *c = config;
        GENERATION.fetch_add(1, Ordering::Release);
    }
}
fn config_changed(previous: u64) -> Option<(u64, Config)> {
    #[cfg(test)]
    return TEST_CONFIG.with(|c| {
        let (g, v) = c.get();
        (g != previous).then_some((g, v))
    });
    #[cfg(not(test))]
    {
        let g = GENERATION.load(Ordering::Acquire);
        if g == previous {
            return None;
        }
        CONFIG.try_lock().ok().map(|c| (g, *c))
    }
}
#[derive(Clone, Copy, Default)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    z: [[f64; 2]; 2],
}
impl Biquad {
    fn new(b: Band, rate: u32) -> Self {
        let a = 10f64.powf(b.db / 40.);
        let w = std::f64::consts::TAU * b.hz.min(rate as f64 * 0.45) / rate.max(1) as f64;
        let c = w.cos();
        let alpha = w.sin() / (2. * b.q);
        let t = 2. * a.sqrt() * alpha;
        let (bb, aa) = match b.kind {
            1 => (
                [
                    a * ((a + 1.) - (a - 1.) * c + t),
                    2. * a * ((a - 1.) - (a + 1.) * c),
                    a * ((a + 1.) - (a - 1.) * c - t),
                ],
                [
                    (a + 1.) + (a - 1.) * c + t,
                    -2. * ((a - 1.) + (a + 1.) * c),
                    (a + 1.) + (a - 1.) * c - t,
                ],
            ),
            2 => (
                [
                    a * ((a + 1.) + (a - 1.) * c + t),
                    -2. * a * ((a - 1.) + (a + 1.) * c),
                    a * ((a + 1.) + (a - 1.) * c - t),
                ],
                [
                    (a + 1.) - (a - 1.) * c + t,
                    2. * ((a - 1.) - (a + 1.) * c),
                    (a + 1.) - (a - 1.) * c - t,
                ],
            ),
            _ => (
                [1. + alpha * a, -2. * c, 1. - alpha * a],
                [1. + alpha / a, -2. * c, 1. - alpha / a],
            ),
        };
        Self {
            b: bb.map(|v| v / aa[0]),
            a: [aa[1] / aa[0], aa[2] / aa[0]],
            z: [[0.; 2]; 2],
        }
    }
    fn sample(&mut self, x: f64, ch: usize) -> f64 {
        let y = self.b[0] * x + self.z[ch][0];
        self.z[ch][0] = self.b[1] * x - self.a[0] * y + self.z[ch][1];
        self.z[ch][1] = self.b[2] * x - self.a[1] * y;
        y
    }
}
// Calibrate once per profile against a pink reference with the same loudness meter used
// by the app's loudness tools. The resulting trim stays constant as the music changes.
fn level_match(profile: Profile) -> f64 {
    use ebur128::{EbuR128, Mode};
    use std::sync::OnceLock;

    const RATE: u32 = 48_000;
    static REFERENCE: OnceLock<Vec<f32>> = OnceLock::new();
    let reference = REFERENCE.get_or_init(|| {
        let mut seed = 12345u32;
        let mut white = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / (1u32 << 23) as f32 - 1.
        };
        // Voss-McCartney pink noise. Update one octave row per sample and add white
        // noise so the reference still has energy near the top of the spectrum.
        let mut rows = [0.; 12];
        let mut sum = 0.;
        (1..=RATE).map(|n| {
            let row = (n.trailing_zeros() as usize).min(rows.len() - 1);
            let value = white();
            sum += value - rows[row];
            rows[row] = value;
            (sum + white()) / (rows.len() + 1) as f32
        }).collect()
    });
    let mut chain = Chain::new(Config { profile, on: true, makeup: None }, RATE);
    let corrected: Vec<_> = reference.iter().map(|&x| chain.sample(f64::from(x), 0) as f32).collect();
    let loudness = |samples: &[f32]| -> Option<f64> {
        let mut meter = EbuR128::new(1, RATE, Mode::M).ok()?;
        meter.add_frames_f32(samples).ok()?;
        meter.loudness_momentary().ok().filter(|db| db.is_finite())
    };
    let db = loudness(reference).zip(loudness(&corrected))
        .map_or(-profile.preamp, |(dry, wet)| dry - wet)
        .clamp(-12., 12.);
    10f64.powf(db / 20.)
}

#[derive(Clone, Copy)]
struct Chain {
    filters: [Biquad; 12],
    count: usize,
    gain: f64,
    peak_gain: f64,
    release: f64,
}
impl Default for Chain {
    fn default() -> Self {
        Self {
            filters: [Biquad::default(); 12],
            count: 0,
            gain: 1.,
            peak_gain: 1.,
            release: 0.,
        }
    }
}
impl Chain {
    fn new(c: Config, rate: u32) -> Self {
        if !c.on {
            return Self::default();
        }
        let mut s = Self {
            gain: 10f64.powf(c.profile.preamp / 20.) * c.makeup.unwrap_or(1.),
            release: if c.makeup.is_some() { 1. - (-1. / (f64::from(rate) * 0.05)).exp() } else { 0. },
            ..Self::default()
        };
        s.count = c.profile.count;
        for (f, b) in s.filters.iter_mut().zip(c.profile.bands).take(s.count) {
            *f = Biquad::new(b, rate);
        }
        s
    }
    fn sample(&mut self, mut v: f64, ch: usize) -> f64 {
        v *= self.gain;
        for f in &mut self.filters[..self.count] {
            v = f.sample(v, ch);
        }
        v
    }

    fn frame(&mut self, [left, right]: [f64; 2]) -> [f64; 2] {
        let l = self.sample(left, 0);
        let r = self.sample(right, 1);
        if self.release == 0. {
            return [l, r];
        }
        // A linked sample-peak ceiling protects the device output without delaying live audio.
        const CEILING: f64 = 0.9885531; // -0.1 dBFS
        let peak = l.abs().max(r.abs());
        self.peak_gain += (1. - self.peak_gain) * self.release;
        if peak > CEILING {
            self.peak_gain = self.peak_gain.min(CEILING / peak);
        }
        [l * self.peak_gain, r * self.peak_gain]
    }
}
/// Fixed storage, no allocation or blocking lock in the device callback. Crossfades old/new chains.
pub struct Processor {
    rate: u32,
    generation: u64,
    current: Chain,
    old: Chain,
    fade: usize,
    total: usize,
}
impl Default for Processor {
    fn default() -> Self {
        Self {
            rate: 48000,
            generation: 0,
            current: Chain::default(),
            old: Chain::default(),
            fade: 0,
            total: 960,
        }
    }
}
impl Processor {
    pub fn set_rate(&mut self, rate: u32) {
        self.rate = rate.max(1);
        self.total = (self.rate / 50).max(1) as usize;
        self.generation = 0;
    }
    pub fn process(&mut self, out: &mut [f32]) {
        if let Some((g, c)) = config_changed(self.generation) {
            self.old = self.current;
            self.current = Chain::new(c, self.rate);
            self.fade = self.total;
            self.generation = g;
        }
        if self.fade == 0 && self.current.count == 0 {
            return;
        }
        for pair in out.chunks_exact_mut(2) {
            let wet = 1. - self.fade as f64 / self.total as f64;
            let input = [f64::from(pair[0]), f64::from(pair[1])];
            let mut output = self.current.frame(input);
            if self.fade > 0 {
                let old = self.old.frame(input);
                for ch in 0..2 {
                    output[ch] = old[ch] * (1. - wet) + output[ch] * wet;
                }
            }
            pair[0] = output[0] as f32;
            pair[1] = output[1] as f32;
            self.fade = self.fade.saturating_sub(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn individual_xps_import_preserves_filters_and_rejects_unsafe_data() {
        let xml="<struct><Band_1><Type>LOW_SHELF</Type><Freq>105</Freq><Gain>2</Gain><Q>0.5</Q></Band_1><Band_2><Type>PEAK</Type><Freq>1</Freq><Gain>0</Gain><Q>0.5</Q></Band_2><Band_3><Type>PEAK</Type><Freq>400</Freq><Gain>-1.25</Gain><Q>1.2</Q></Band_3></struct>";
        let text=xps_text(xml).unwrap();let p=parse(&text).unwrap();
        assert_eq!(p.count,2);assert_eq!(p.preamp,-2.);
        assert_eq!((p.bands[0].kind,p.bands[0].hz,p.bands[0].db,p.bands[0].q),(1,105.,2.,0.5));
        assert_eq!((p.bands[1].kind,p.bands[1].hz,p.bands[1].db,p.bands[1].q),(0,400.,-1.25,1.2));
        for bad in [xml.replace("<Gain>2</Gain>","<Gain>NaN</Gain>"),xml.replace("<Freq>105</Freq>","<Freq>1</Freq>"),xml.replace("LOW_SHELF","UNKNOWN"),xml.replace("Band_3","Band_1"),"<struct/>".into(),"<FixedDocument/>".into()] {
            assert!(xps_text(&bad).is_err(),"{bad}");
        }
        for rate in [44_100,48_000,96_000] {
            let mut chain=Chain::new(Config{profile:p,on:true,makeup:None},rate);
            assert!((0..rate).all(|n|chain.sample((f64::from(n)*0.1).sin()*0.1,0).is_finite()));
        }
    }

    #[test]
    fn headphone_text_import_rejects_malformed_headers_without_panicking() {
        for line in ["Filters", "Filterjunk", "Filter", "Filter 1: ON", "Filter 1: ON PK Fc NaN Hz Gain 2 dB Q 1"] {
            let text=format!("Preamp: -2 dB\n{line}");
            assert!(parse(&text).is_err(),"{text}");
        }
        assert_eq!(parse("Preamp: -2 dB\n  Filter 1: ON PK Fc 1000 Hz Gain 2 dB Q 1").unwrap().count,1);
    }

    #[test]
    fn personal_headphone_import_is_private_reselectable_and_failure_preserves_correction() {
        crate::transport::headless();
        let mut app=App::new(None);open(&mut app);
        let project=app.state.project.clone();
        let path=std::env::temp_dir().join("synthetic-headphone-calibration.xps");
        std::fs::write(&path,"<struct><Band_1><Type>PEAK</Type><Freq>1000</Freq><Gain>-2</Gain><Q>1</Q></Band_1></struct>").unwrap();
        import_done(&mut app,&path);
        let deadline=std::time::Instant::now()+Duration::from_secs(8);
        while app.headphone_job.is_some() { tick(&mut app);assert!(std::time::Instant::now()<deadline);std::thread::sleep(Duration::from_millis(5)); }
        assert!(app.state.headphones.name.contains("synthetic-headphone-calibration"));
        assert!(app.state.headphones.on);assert_eq!(app.state.project,project);
        assert_eq!(personal_profiles().len(),1);
        import_done(&mut app,&path);
        while app.headphone_job.is_some() {tick(&mut app);std::thread::sleep(Duration::from_millis(5));}
        assert_eq!(personal_profiles().len(),1,"reimport selects the same calibration");
        let saved=app.state.headphones.text.clone();
        std::fs::write(&path,"invalid profile").unwrap();import_done(&mut app,&path);
        assert_eq!(app.state.headphones.text,saved);assert!(app.state.headphones.on);
        assert!(app.state.headphones.status.contains("Invalid"));
        let mut form=Form::new();form.search.set("synthetic headphone");form.filter();
        assert_eq!(form.results,vec![catalog().len()]);
        let restored=UiState::default();assert_eq!(restored.text,saved);assert!(restored.on);
        assert_eq!(app.state.project,project);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn unicode_headphone_names_survive_private_library_reload() {
        crate::transport::headless();
        let mut app=App::new(None);
        let path=std::env::temp_dir().join(format!("{}.XPS","耳機🎧".repeat(15)));
        std::fs::write(&path,"<struct><Band_1><Type>HIGH_SHELF</Type><Freq>6000</Freq><Gain>1</Gain><Q>0.5</Q></Band_1></struct>").unwrap();
        import_done(&mut app,&path);
        let deadline=std::time::Instant::now()+Duration::from_secs(8);
        while app.headphone_job.is_some(){tick(&mut app);assert!(std::time::Instant::now()<deadline);std::thread::sleep(Duration::from_millis(5));}
        let library=personal_profiles();assert_eq!(library.len(),1);
        assert!(library[0].name.len()<=160);assert_eq!(app.state.headphones.name,library[0].name);
        let mut form=Form::new();form.search.set("耳機");form.filter();assert_eq!(form.results,vec![catalog().len()]);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    #[ignore="requires a privately supplied headphone calibration; runs with an isolated ML Studio profile"]
    fn individual_headphone_fixture_imports_without_changing_project_or_original_file() {
        crate::transport::headless();
        let path=std::path::PathBuf::from(std::env::var_os("ML_STUDIO_HEADPHONE_FIXTURE").unwrap());
        let original=std::fs::read(&path).unwrap();
        let mut app=App::new(None);let project=app.state.project.clone();
        open(&mut app);import_done(&mut app,&path);
        let deadline=std::time::Instant::now()+Duration::from_secs(8);
        while app.headphone_job.is_some(){tick(&mut app);assert!(std::time::Instant::now()<deadline);std::thread::sleep(Duration::from_millis(5));}
        assert!(app.state.headphones.profile.is_some());assert!(app.state.headphones.on);
        assert_eq!(app.state.project,project);assert_eq!(std::fs::read(path).unwrap(),original);
        assert_eq!(UiState::default().text,app.state.headphones.text);
    }
    #[test]
    fn headphone_profile_download() {
        if std::env::var_os("LEMON_HEADPHONE_NETWORK").is_none() {
            return;
        }
        let (_, path) = catalog()
            .iter()
            .find(|(n, _)| *n == "Sennheiser HD 650")
            .unwrap();
        let text = fetch(path).unwrap();
        assert_eq!(parse(&text).unwrap().count, 10);
    }
    #[test]
    fn hd668b_search_finds_the_existing_offline_profile() {
        let mut form = Form::new();
        let catalog_index = CATALOG.lines()
            .position(|line| line.split_once('\t').is_some_and(|(_, path)| path == HD668B_PATH))
            .unwrap();
        for query in ["HD668B", "Superlux HD 668B", "Superlux HD-668B"] {
            form.search.set(query);
            form.filter();
            assert_eq!(form.results.first(), Some(&catalog_index), "{query}");
            assert!(form.results.iter().any(|&i| {
                catalog()[i].0 == "Superlux HD 668B (velour earpads)" && !is_bundled(catalog()[i].1)
            }), "The separate velour profile remains available");
        }
        assert!(is_bundled(HD668B_PATH));
        let text = load(catalog_index).unwrap();
        assert_eq!(text, bundled_text(HD668B_PATH).unwrap());
        let profile = parse(&text).unwrap();
        assert_eq!(profile.count, 10);
        assert_eq!(profile.preamp, -6.3);
        for rate in [44_100, 48_000, 96_000, 192_000] {
            let mut chain = Chain::new(Config { profile, on: true, makeup: None }, rate);
            let dc = (0..rate / 2).map(|_| chain.sample(1.0, 0)).last().unwrap();
            assert!(dc.is_finite() && (0.98..1.0).contains(&dc), "{rate}: {dc}");
        }
    }

    #[test]
    fn headphone_auto_gain_matches_loudness_and_protects_monitor_peaks() {
        let flat = parse("Preamp: -9 dB\nFilter 1: ON PK Fc 1000 Hz Gain 0 dB Q 1").unwrap();
        let gain = level_match(flat);
        assert!((20. * gain.log10() - 9.).abs() < 0.001);
        for profile in [
            parse(bundled_text(H200_PATH).unwrap()).unwrap(),
            parse(bundled_text(HPM1000_PATH).unwrap()).unwrap(),
            parse(include_str!("../assets/headphones/test-hd650.txt")).unwrap(),
        ] {
            let db = 20. * level_match(profile).log10();
            assert!(db > 3. && db < 12., "expected meaningful makeup for this profile: {db:.2} dB");
        }

        for rate in [44100, 48000, 96000, 192000] {
            let profile = parse("Preamp: -9 dB\nFilter 1: ON PK Fc 1000 Hz Gain 9 dB Q 3").unwrap();
            publish(profile, true, Some(level_match(profile)));
            let mut processor = Processor::default();
            processor.set_rate(rate);
            let samples = |amp: f32| -> Vec<f32> {
                (0..rate / 2).flat_map(|n| {
                    let sample = (std::f64::consts::TAU * 1000. * f64::from(n) / f64::from(rate)).sin() as f32 * amp;
                    [sample, sample * 0.3]
                }).collect()
            };
            let mut hot = samples(0.95);
            processor.process(&mut hot);
            assert!(hot.iter().all(|v| v.abs() < 0.989));
            for frame in hot.chunks_exact(2) {
                assert!((frame[0] * 0.3 - frame[1]).abs() < 1e-6, "linked stereo preserves balance");
            }
            let mut quiet = samples(0.05);
            processor.process(&mut quiet);
            let end = &quiet[quiet.len() - rate as usize / 4..];
            assert!(end.iter().any(|v| v.abs() > 0.08), "the guard releases after a peak");
            publish(profile, false, None);
            let mut dry = samples(0.05);
            let expected = dry.clone();
            processor.process(&mut dry);
            let fade_samples = 2 * (rate / 50) as usize;
            assert_eq!(&dry[fade_samples..], &expected[fade_samples..]);
        }
    }

    #[test]
    fn headphone_profiles_audio_and_bypass() {
        assert_eq!(catalog().len(), CATALOG.lines().filter(|line| line.contains('\t')).count() + 3);
        let index = catalog().iter().position(|entry| entry.0 == "Behringer HPM1000").unwrap();
        let hpm = parse(&load(index).unwrap()).unwrap();
        assert_eq!((hpm.count, hpm.preamp), (11, -6.5));
        let p = parse(include_str!("../assets/headphones/test-hd650.txt")).unwrap();
        assert_eq!(p.count, 10);
        assert_eq!(p.preamp, -6.1);
        for bad in [
            "Preamp: NaN dB\nFilter 1: ON PK Fc 1000 Hz Gain 6 dB Q 1",
            "Preamp: 10 dB\nFilter 1: ON PK Fc 1000 Hz Gain 6 dB Q 1",
            "Preamp: -6 dB\nFilter 1: ON PK Fc 1000 Hz Gain 6 dB Q 0",
            "<html>oops</html>",
        ] {
            assert!(parse(bad).is_err());
        }
        // Known -6 dB preamp and +6 dB peaking filter: unity at its centre, attenuated away from it.
        let p = parse("Preamp: -6 dB\nFilter 1: ON PK Fc 1000 Hz Gain 6 dB Q 2").unwrap();
        for rate in [44100, 48000, 96000, 192000] {
            for (hz, want) in [(1000., 1.), (50., 0.501)] {
                let mut c = Chain::new(
                    Config {
                        profile: p,
                        on: true,
                        makeup: None,
                    },
                    rate,
                );
                let mut input = 0.;
                let mut output = 0.;
                for n in 0..rate / 2 {
                    let x = (std::f64::consts::TAU * hz * n as f64 / rate as f64).sin() * 0.2;
                    let y = c.sample(x, 0);
                    assert!(y.is_finite());
                    if n > rate / 4 {
                        input += x * x;
                        output += y * y;
                    }
                }
                assert!(
                    ((output / input).sqrt() - want).abs() < 0.005,
                    "rate {rate}, freq {hz}"
                );
            }
            // Verify the shelf types reach their expected low/high-frequency gains too.
            for (kind, hz, want) in [(1, 20., 2.), (1, 18000., 1.), (2, 20., 1.), (2, 18000., 2.)] {
                let mut b = Biquad::new(
                    Band {
                        kind,
                        hz: 1000.,
                        db: 6.0206,
                        q: 0.707,
                    },
                    rate,
                );
                let mut input = 0.;
                let mut output = 0.;
                for n in 0..rate {
                    let x = (std::f64::consts::TAU * hz * n as f64 / rate as f64).sin() * 0.1;
                    let y = b.sample(x, 0);
                    if n > rate / 2 {
                        input += x * x;
                        output += y * y;
                    }
                }
                assert!(((output / input).sqrt() - want).abs() < 0.01);
            }
        }
        let path =
            std::env::temp_dir().join(format!("lemon-headphone-export-{}.wav", std::process::id()));
        let audio: Vec<_> = (0..22050)
            .flat_map(|i| {
                let v = (i as f32 * 0.073).sin() * 0.15;
                [v, v * 0.7]
            })
            .collect();
        os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&path).unwrap(), 44100, &audio)
            .unwrap();
        let mut project = crate::app::test_project();
        let ch = &mut project.channels[0];
        ch.kind = os_model::ChannelKind::AudioClip;
        ch.sample_path = Some(path.to_string_lossy().into_owned());
        ch.mixer_track = 1;
        ch.sound.sampler_flags = Some(os_model::ChannelSound::AUDIO_CLIP_FLAGS);
        project
            .arrangements
            .push(os_flp::project::default_arrangement());
        project.arrangements[0].clips.push(os_model::Clip::new(
            0,
            96,
            0,
            os_model::ClipSource::Channel(0),
        ));
        let render = || {
            let mut lib = os_engine::SampleLibrary::new(None);
            let mut engine =
                os_engine::Engine::new(&project, &mut lib, 44100, os_engine::PlayMode::Song);
            engine.set_span(0, 96);
            engine.render_all(96)
        };
        publish(p, false, None);
        let before = render();
        assert!(before.iter().any(|v| v.abs() > 0.001));
        publish(p, true, Some(level_match(p)));
        assert_eq!(
            before,
            render(),
            "offline export never receives headphone correction"
        );
        let _ = std::fs::remove_file(path);
        let mut dsp = Processor::default();
        dsp.set_rate(48000);
        publish(p, true, None);
        let mut b = vec![0.1; 9600];
        dsp.process(&mut b);
        assert!(b.iter().all(|v| v.is_finite()));
        assert!((b[9598] - 0.0501187).abs() < 0.0001);
        publish(p, false, None);
        let mut dry = vec![0.1; 9600];
        dsp.process(&mut dry);
        assert_eq!(dry[9598], 0.1);
        assert!(
            (dry[0] - b[9598]).abs() < 0.0001,
            "bypass starts without a step"
        );
        let raw = vec![0.2, -0.1, 0.3, -0.2];
        let mut got = raw.clone();
        dsp.process(&mut got);
        assert_eq!(got, raw, "bypass is bit exact after crossfade");
        let mut search = Form::new();
        search.search.set("sennheiser 650");
        search.filter();
        assert!(search
            .results
            .iter()
            .any(|&i| catalog()[i].0 == "Sennheiser HD 650"));
        search.search.set("adam h200");
        search.filter();
        assert_eq!(search.results.len(), 1);
        let h200 = parse(&load(search.results[0]).unwrap()).unwrap();
        assert_eq!(h200.count, 9);
        assert_eq!(h200.preamp, -6.);
        search.search.set("not a real headphone zzzz");
        search.filter();
        assert!(search.results.is_empty());
    }
}
