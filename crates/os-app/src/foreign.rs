// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Import arrangement clips into an editable project while retaining the source session.
use os_model::{ChannelKind, Clip, ClipSource, Note, Pattern, Project};
use roxmltree::Node;
use std::{
    collections::BTreeMap,
    io::Read,
    path::{Path, PathBuf},
};

mod aaf;
mod lmms;

pub(crate) const EXTENSIONS: &[&str] = &["als", "ptx", "pts", "ptf", "aaf", "mmp", "mmpz"];
pub(crate) const LMMS_VISIBILITY: &str = "visible_lmms-import";

type Result<T> = std::result::Result<T, String>;
const MAX_BYTES: u64 = 128 * 1024 * 1024;
const PPQ: f64 = 96.;
pub(crate) fn pt_child(path: &str) -> i32 {
    unsafe extern "C" {
        fn ml_read_pt(path: *const std::ffi::c_char) -> i32;
    }
    if !std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() <= MAX_BYTES) {
        return 1;
    }
    let Ok(path) = std::ffi::CString::new(path) else {
        return 1;
    };
    unsafe { ml_read_pt(path.as_ptr()) }
}

struct Session {
    project: Project,
    report: Vec<String>,
    instruments: BTreeMap<u16, u16>,
}
impl Session {
    fn new(tempo: f64) -> Self {
        let mut p = crate::app::empty_project();
        p.tempo = Some(tempo);
        p.song_mode = Some(true);
        p.patterns.clear();
        p.arrangements.push(os_flp::project::default_arrangement());
        Self {
            project: p,
            report: Vec::new(),
            instruments: BTreeMap::new(),
        }
    }
    fn track(&mut self, row: usize, name: &str) -> Result<u16> {
        if row >= usize::from(crate::playlist::TRACKS) {
            return Err("Session exceeds the Playlist track limit.".into());
        }
        self.project.arrangements[0].tracks[row].name = Some(name.into());
        Ok(row as u16)
    }
    fn channel(&mut self, row: u16, name: &str) -> Result<usize> {
        if self.project.channels.len() >= 4096 {
            return Err("Session exceeds the channel limit.".into());
        }
        let i = crate::app::add_channel(&mut self.project);
        let route = (row + 1).min(crate::mixer::max_insert(&self.project));
        let c = &mut self.project.channels[i];
        c.name = Some(name.into());
        c.mixer_track = route;
        Ok(i)
    }
    fn clip(
        &mut self,
        row: u16,
        name: &str,
        at: f64,
        len: f64,
        source: ClipSource,
        off: f64,
    ) -> Result<()> {
        if !at.is_finite()
            || !len.is_finite()
            || at < 0.
            || len <= 0.
            || (at + len) * PPQ > f64::from(u32::MAX - 1)
        {
            return Err("Unsupported region position or length.".into());
        }
        let mut clip = Clip::new(
            (at * PPQ).round() as u32,
            (len * PPQ).round().max(1.) as u32,
            row,
            source,
        );
        clip.name = Some(name.into());
        if off > 0. {
            clip.window = Some((off, off + len * 60000. / self.project.tempo.unwrap_or(120.)));
        }
        self.project.arrangements[0].clips.push(clip);
        Ok(())
    }
    fn audio(
        &mut self,
        row: u16,
        name: &str,
        path: PathBuf,
        at: f64,
        len: f64,
        offset_ms: f64,
    ) -> Result<()> {
        let file = path.to_string_lossy();
        let id = if let Some(c) = self.project.channels.iter().find(|c| {
            c.kind == ChannelKind::AudioClip
                && c.mixer_track == (row + 1).min(crate::mixer::max_insert(&self.project))
                && c.sample_path.as_deref() == Some(&file)
        }) {
            c.index
        } else {
            let i = self.channel(row, name)?;
            let c = &mut self.project.channels[i];
            c.kind = ChannelKind::AudioClip;
            c.sound.sampler_flags = Some(os_model::ChannelSound::AUDIO_CLIP_FLAGS);
            c.sample_path = Some(file.into_owned());
            c.index
        };
        self.clip(row, name, at, len, ClipSource::Channel(id), offset_ms)
    }
    fn midi(
        &mut self,
        row: u16,
        name: &str,
        at: f64,
        len: f64,
        events: Vec<[f64; 4]>,
    ) -> Result<()> {
        let id = if let Some(&id) = self.instruments.get(&row) {
            id
        } else {
            let label = self.project.arrangements[0].tracks[row as usize]
                .name
                .clone()
                .unwrap_or_else(|| name.into());
            let i = self.channel(row, &label)?;
            let ch = &mut self.project.channels[i];
            ch.kind = ChannelKind::Plugin;
            ch.plugin = Some(crate::osc3::FILE_NAME.into());
            self.instruments.insert(row, ch.index);
            ch.index
        };
        let notes = events
            .into_iter()
            .filter(|e| e.iter().all(|v| v.is_finite()) && e[0] >= 0. && e[0] < len && e[1] > 0.)
            .map(|[pos, gate, key, vel]| Note {
                key: key.clamp(0., 127.) as u16,
                velocity: vel.round().clamp(1., 127.) as u8,
                length: (gate.min(len - pos) * PPQ).round().max(1.) as u32,
                ..Note::step(id, (pos * PPQ).round() as u32)
            })
            .collect();
        self.pattern(row, name, at, len, notes)
    }

    fn pattern(&mut self, row: u16, name: &str, at: f64, len: f64, notes: Vec<Note>) -> Result<()> {
        let number = u16::try_from(self.project.patterns.len() + 1)
            .ok()
            .filter(|n| *n <= crate::patterns::MAX)
            .ok_or("Session exceeds the pattern limit.")?;
        self.project.patterns.push(Pattern {
            number,
            name: Some(name.into()),
            notes,
            ..Default::default()
        });
        self.clip(row, name, at, len, ClipSource::Pattern(number), 0.)
    }
}

fn val<'a>(n: Node<'a, 'a>, name: &str) -> Option<&'a str> {
    n.children()
        .find(|v| v.has_tag_name(name))?
        .attribute("Value")
}
fn num(n: Node<'_, '_>, name: &str, default: f64) -> f64 {
    val(n, name).and_then(|v| v.parse().ok()).unwrap_or(default)
}

fn ableton(path: &Path) -> Result<Session> {
    let source = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut xml = String::new();
    flate2::read::GzDecoder::new(source)
        .take(MAX_BYTES + 1)
        .read_to_string(&mut xml)
        .map_err(|e| e.to_string())?;
    if xml.len() as u64 > MAX_BYTES {
        return Err("Live Set exceeds import size limit.".into());
    }
    let doc = roxmltree::Document::parse(&xml).map_err(|e| e.to_string())?;
    let set = doc
        .descendants()
        .find(|n| n.has_tag_name("LiveSet"))
        .ok_or("Missing LiveSet")?;
    let tempo = set
        .children()
        .find(|n| n.has_tag_name("MasterTrack") || n.has_tag_name("MainTrack"))
        .and_then(|n| n.descendants().find(|n| n.has_tag_name("Tempo")))
        .map(|t| num(t, "Manual", 120.))
        .unwrap_or(120.)
        .clamp(10., 999.);
    let mut s = Session::new(tempo);
    let tracks = set
        .children()
        .find(|n| n.has_tag_name("Tracks"))
        .ok_or("Missing Live tracks")?;
    for (i, t) in tracks
        .children()
        .filter(|n| n.has_tag_name("MidiTrack") || n.has_tag_name("AudioTrack"))
        .enumerate()
    {
        let name = t
            .children()
            .find(|n| n.has_tag_name("Name"))
            .and_then(|n| val(n, "EffectiveName").or_else(|| val(n, "UserName")))
            .unwrap_or("Track");
        let row = s.track(i, name)?;
        for clip in t.descendants().filter(|n| {
            (n.has_tag_name("AudioClip") || n.has_tag_name("MidiClip"))
                && n.ancestors().any(|a| a.has_tag_name("ArrangerAutomation"))
        }) {
            let at = num(clip, "CurrentStart", 0.);
            let len = num(clip, "CurrentEnd", at) - at;
            if len <= 0. || at < 0. {
                continue;
            }
            let label = val(clip, "Name").filter(|s| !s.is_empty()).unwrap_or(name);
            let loop_info = clip.children().find(|n| n.has_tag_name("Loop"));
            let start = loop_info.map_or(0., |l| num(l, "LoopStart", 0.));
            let offset = start + loop_info.map_or(0., |l| num(l, "StartRelative", 0.));
            if clip.has_tag_name("AudioClip") {
                let Some(f) = clip.descendants().find(|n| n.has_tag_name("FileRef")) else {
                    s.report
                        .push(format!("Missing sample reference for {label}"));
                    continue;
                };
                let relative = val(f, "RelativePath")
                    .filter(|v| !v.is_empty())
                    .map(|v| path.parent().unwrap_or(Path::new("")).join(v));
                let absolute = val(f, "Path").filter(|v| !v.is_empty()).map(PathBuf::from);
                if let Some(file) = relative
                    .clone()
                    .filter(|p| p.is_file())
                    .or(absolute)
                    .or(relative)
                {
                    s.audio(row, label, file, at, len, offset.max(0.) * 60000. / tempo)?;
                }
            } else {
                let loop_end = loop_info.map_or(len, |l| num(l, "LoopEnd", len));
                let repeat = loop_info.is_some_and(|l| val(l, "LoopOn") == Some("true"))
                    && loop_end - start > 1. / PPQ;
                let mut events = Vec::new();
                for k in clip.descendants().filter(|n| n.has_tag_name("KeyTrack")) {
                    let key = num(k, "MidiKey", 60.);
                    for e in k.descendants().filter(|n| {
                        n.has_tag_name("MidiNoteEvent") && n.attribute("IsEnabled") != Some("false")
                    }) {
                        let attr = |name, default| {
                            e.attribute(name)
                                .and_then(|s| s.parse::<f64>().ok())
                                .unwrap_or(default)
                        };
                        let tick = attr("Time", 0.);
                        let gate = attr("Duration", 0.25);
                        let mut pos = tick - offset;
                        loop {
                            if pos >= len || !pos.is_finite() {
                                break;
                            }
                            if pos + gate > 0. {
                                events.push([
                                    pos.max(0.),
                                    gate + pos.min(0.),
                                    key,
                                    attr("Velocity", 100.),
                                ]);
                            }
                            if !repeat || tick < start || tick >= loop_end {
                                break;
                            }
                            let next = pos + (loop_end - start);
                            if next <= pos || events.len() > 1_000_000 {
                                return Err("Live clip exceeds note limit.".into());
                            }
                            if next < 0. {
                                pos = next.rem_euclid(loop_end - start);
                            } else {
                                pos = next;
                            }
                        }
                    }
                }
                s.midi(row, label, at, len, events)?;
            }
        }
        if let Some(chain) = t.descendants().find(|n| n.has_tag_name("Devices")) {
            for d in chain.children().filter(Node::is_element) {
                s.report.push(format!(
                    "{name}: {} device settings require manual replacement.",
                    d.tag_name().name()
                ));
            }
        }
    }
    s.report.push("Imported Arrangement audio, MIDI and static tempo. Check clip looping, warp markers, tempo changes, automation, devices and routing against the Live Set.".into());
    Ok(s)
}

#[derive(serde::Deserialize)]
struct PtRegion {
    midi: bool,
    row: u16,
    track: String,
    name: String,
    file: String,
    start: i64,
    length: i64,
    offset: i64,
    notes: Vec<[u64; 4]>,
}
#[derive(serde::Deserialize)]
struct PtSession {
    rate: f64,
    regions: Vec<PtRegion>,
}
fn protools(path: &Path) -> Result<Session> {
    let mut cmd = std::process::Command::new(std::env::current_exe().map_err(|e| e.to_string())?);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    use std::{
        io::{Seek, SeekFrom},
        process::Stdio,
        time::{Duration, Instant},
    };
    let mut output = tempfile::tempfile().map_err(|e| e.to_string())?;
    let writer = output.try_clone().map_err(|e| e.to_string())?;
    let mut child = cmd
        .arg("--read-pro-tools")
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::from(writer))
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let started = Instant::now();
    loop {
        if started.elapsed() > Duration::from_secs(30)
            || output.metadata().map_or(true, |m| m.len() > MAX_BYTES)
        {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Pro Tools session exceeds the import limit.".into());
        }
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            if !status.success() {
                return Err("Unsupported or damaged Pro Tools session.".into());
            }
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    output.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    let data: PtSession =
        serde_json::from_reader(output.take(MAX_BYTES)).map_err(|e| e.to_string())?;
    if !data.rate.is_finite() || data.rate <= 0. {
        return Err("Invalid Pro Tools session rate.".into());
    }
    let mut session = Session::new(120.);
    let mut rows = BTreeMap::new();
    for r in data.regions {
        let next = rows.len();
        let row = *rows.entry((r.midi, r.row)).or_insert(next);
        let row = session.track(row, &r.track)?;
        if r.midi {
            let notes: Vec<_> = r
                .notes
                .into_iter()
                .map(|[p, l, k, v]| [p as f64 / 960000., l as f64 / 960000., k as f64, v as f64])
                .collect();
            let len = notes
                .iter()
                .map(|n| n[0] + n[1])
                .fold(0., f64::max)
                .max(r.length as f64 / 960000.);
            if len > 0. {
                session.midi(row, &r.name, r.start as f64 / 960000., len, notes)?;
            }
        } else if r.length > 0 && !r.file.is_empty() {
            let folder = path.parent().unwrap_or(Path::new(""));
            let filename = Path::new(&r.file)
                .file_name()
                .ok_or("Invalid Pro Tools audio reference")?;
            let file = folder.join("Audio Files").join(filename);
            session.audio(
                row,
                &r.name,
                file,
                r.start as f64 * 2. / data.rate,
                r.length as f64 * 2. / data.rate,
                r.offset as f64 * 1000. / data.rate,
            )?;
        }
    }
    session.report.push("Imported Pro Tools audio regions at their original time in seconds and MIDI at its musical position. The initial tempo is 120 BPM. Review the session tempo map, plugins, routing and automation.".into());
    Ok(session)
}

pub(crate) fn read(path: &Path, extension: &str) -> Result<(Project, Vec<String>)> {
    let mut s = match extension {
        "als" => ableton(path)?,
        "ptx" | "pts" | "ptf" => protools(path)?,
        "aaf" => aaf::read(path)?,
        "mmp" | "mmpz" => lmms::read(path, extension == "mmpz")?,
        _ => return Err("Unsupported project format.".into()),
    };
    let editable_lmms = matches!(extension, "mmp" | "mmpz") && !s.project.channels.is_empty();
    if s.project.arrangements[0].clips.is_empty() && !editable_lmms {
        return Err("No supported arrangement clips were found.".into());
    }
    s.project.arrangements[0].clips.sort_by_key(|c| c.position);
    if !s.instruments.is_empty() {
        s.report.push("Imported MIDI uses ML Trio. Choose a replacement for each instrument in Resolve import issues.".into());
    }
    Ok((s.project, s.report))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    #[test]
    fn community_live_set_opens_and_roundtrips_audio_notes_and_offsets() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.als");
        let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gzip.write_all(br#"<Ableton><LiveSet><MasterTrack><Tempo><Manual Value="90"/></Tempo></MasterTrack><Tracks>
        <MidiTrack><Name><EffectiveName Value="Keys"/></Name><ArrangerAutomation><Events><MidiClip>
        <CurrentStart Value="4"/><CurrentEnd Value="8"/><KeyTrack><MidiKey Value="61"/><MidiNoteEvent Time="0.5" Duration="1" Velocity="83"/></KeyTrack>
        </MidiClip></Events></ArrangerAutomation></MidiTrack><AudioTrack><ArrangerAutomation><AudioClip><CurrentStart Value="8"/>
        <CurrentEnd Value="10"/><FileRef><RelativePath Value="Source.wav"/></FileRef></AudioClip></ArrangerAutomation></AudioTrack>
        </Tracks></LiveSet></Ableton>"#).unwrap();
        let original = gzip.finish().unwrap();
        std::fs::write(&path, &original).unwrap();
        let mut app = crate::app::App::new(None);
        app.open(path.clone());
        assert_eq!(
            app.state.project.tempo,
            Some(90.),
            "{:?}",
            app.state.message
        );
        assert_eq!(app.import_report.source.as_ref(), Some(&path));
        let p = &mut app.state.project;
        assert_eq!(p.arrangement().unwrap().clips.len(), 2);
        let note = p.patterns[0].notes[0];
        assert_eq!((note.key, note.position, note.velocity), (61, 48, 83));
        p.channels[0].misc.playback_delay_ms = -42;
        let cc = os_model::ControlPoint::EXPRESSION;
        p.patterns[0].controls = vec![
            os_model::ControlPoint::new(0, note.channel, cc, os_model::ControlPoint::RAMP),
            os_model::ControlPoint::new(4, note.channel, cc, 100),
        ];
        let file = os_flp::project::create(p).unwrap();
        let reopened = os_flp::project::load(&file).unwrap();
        assert_eq!(
            reopened
                .channel(p.channels[0].index)
                .unwrap()
                .misc
                .playback_delay_ms,
            -42,
            "input IDs {:?}, output {:?}, offset chunk {:?}",
            p.channels.iter().map(|c| c.index).collect::<Vec<_>>(),
            reopened
                .channels
                .iter()
                .map(|c| (c.index, c.misc.playback_delay_ms))
                .collect::<Vec<_>>(),
            file.chunks.iter().find(|c| c.tag.0 == *b"MLTD")
        );
        assert_eq!(reopened.patterns[0].controls, p.patterns[0].controls);
        let events = os_model::ControlPoint::expanded(&reopened.patterns[0].controls);
        assert_eq!(
            events
                .iter()
                .map(|c| (c.position, c.value & 127))
                .collect::<Vec<_>>(),
            [(0, 0), (1, 25), (2, 50), (3, 75), (4, 100)]
        );
        let midi = dir.path().join("keys.mid");
        crate::midi_file::write_pattern(&app.state, 1, &midi).unwrap();
        assert!(
            os_smf::read(&std::fs::read(midi).unwrap())
                .unwrap()
                .tracks
                .len()
                >= 2
        );
        assert_eq!(std::fs::read(path).unwrap(), original);
    }
}
