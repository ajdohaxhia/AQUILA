// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::{App, Result, index, number, text, track, uint};
use crate::{history, mixer, params, playlist};
use os_model::{AutoMode, AutoPoint, Project};
use serde_json::{Value, json};
use std::collections::{BTreeSet, VecDeque};

pub(crate) fn visible() -> bool {
    crate::workspace_visibility::shown("visible_mcp-studio-tools")
}
pub(crate) fn read_only(name: &str, a: &Value) -> bool {
    matches!(name, "lemon_plugin_target" | "lemon_signal_flow")
        || name == "lemon_measure" && a["op"] == "status"
        || name == "lemon_edit_batch" && a["op"] == "preview"
}
pub(crate) struct Preview {
    token: String,
    project: Project,
    edits: Value,
    before: Value,
}
pub(crate) fn tools() -> Vec<Value> {
    let s = json!({"type":"string"});
    let i = json!({"type":"integer","minimum":0});
    let n = json!({"type":"number"});
    let selector = json!({"plugin":s,"hosted_key":i,"parameter":s,"index":i});
    let mut fields = selector.clone();
    for (k, v) in [
        (
            "kind",
            json!({"enum":["volume","parameter","create","curve"]}),
        ),
        ("track", i.clone()),
        ("channel", i.clone()),
        ("value", n.clone()),
        ("display", s.clone()),
        ("delta_db", n.clone()),
        ("start_tick", i.clone()),
        ("end_tick", i.clone()),
        ("start_beat", n.clone()),
        ("end_beat", n.clone()),
        (
            "points",
            json!({"type":"array","items":{"type":"object","properties":{"beat":n,"value":n,"display":s,"mode":{"enum":["Single","Hold","Smooth","Double","HalfSine","Single2","Double2","Single3","Double3","Pulse","Wave","Stairs","SmoothStairs"]},"tension":n},"required":["beat"],"additionalProperties":false}}),
        ),
    ] {
        fields[k] = v;
    }
    let tool = |name: &str, description: &str, properties: Value, required: Value| json!({"name":name,"description":description,"inputSchema":{"type":"object","properties":properties,"required":required,"additionalProperties":false}});
    vec![
        tool(
            "lemon_plugin_target",
            "Find an exact named host plugin and parameter; disambiguate with hosted_key or index. Returns host display units, normalized value, automation target and linked clip-local curves.",
            selector,
            json!([]),
        ),
        tool(
            "lemon_edit_batch",
            "Preview 1..64 edits then apply the returned token once as one Undo. volume: track and value or delta_db. parameter: plugin+parameter or hosted_key+index, and value or exact numeric display text. create: plugin parameter or mixer track (volume), start_tick/end_tick in song time, optional points in beats relative to clip start. curve: channel, inclusive start_beat/end_beat in clip-local beats and replacement points; empty removes points inside range. Curves edit the shared automation source. A preview is invalidated by changes to its source.",
            json!({"op":{"enum":["preview","apply"]},"token":s,"edits":{"type":"array","items":{"type":"object","properties":fields,"required":["kind"],"additionalProperties":false}}}),
            json!(["op"]),
        ),
        tool(
            "lemon_measure",
            "Measure the stopped song over [start_tick,end_tick), with Master and up to 32 mixer insert IDs. Start returns a job ID; poll status. Reports rendered audio, integrated LUFS, true peak, samples at/above full scale, and silence.",
            json!({"op":{"enum":["start","status"]},"job":s,"tracks":{"type":"array","items":i},"start_tick":i,"end_tick":i}),
            json!(["op"]),
        ),
        tool(
            "lemon_signal_flow",
            "Trace a channel row or Mixer track downstream through sends to Master. Reports mute, zero gain, disconnected outputs and sidechain-only sends. Optional completed measurement job adds signal levels from that render.",
            json!({"row":i,"track":i,"job":s}),
            json!([]),
        ),
    ]
}
fn target(app: &App, a: &Value) -> Result<(usize, usize, u32)> {
    let mut found = Vec::new();
    for (&key, host) in &app.plugins.hosted {
        if a.get("hosted_key").is_some() && a["hosted_key"].as_u64() != Some(key as u64) {
            continue;
        }
        if let Some(name) = a["plugin"].as_str() {
            if !host.name.eq_ignore_ascii_case(name) {
                continue;
            }
        }
        if let Some(list) = app.state.params.lists.get(&key) {
            for (i, p) in list.params.iter().enumerate() {
                if p.hidden || a.get("index").is_some() && a["index"].as_u64() != Some(i as u64) {
                    continue;
                }
                if let Some(name) = a["parameter"].as_str() {
                    if !p.name.eq_ignore_ascii_case(name) {
                        continue;
                    }
                }
                found.push((key, i));
            }
        }
    }
    if found.len() != 1 {
        return Err(format!(
            "{} matches. Use lemon_state and lemon_parameter read to choose an exact hosted_key and parameter index.",
            found.len()
        ));
    }
    let (k, i) = found[0];
    Ok((
        k,
        i,
        params::target_of(&app.state, k, i).ok_or("Parameter has no automation target")?,
    ))
}
fn numeric_display(v: &str) -> Option<(f64, String)> {
    let v = v.trim();
    let end = v
        .find(|c: char| !c.is_ascii_digit() && !matches!(c, '-' | '+' | '.'))
        .unwrap_or(v.len());
    let mut val = v[..end].parse::<f64>().ok()?;
    let mut unit = v[end..].trim().to_lowercase();
    if unit == "khz" {
        val *= 1000.;
        unit = "hz".into();
    }
    if unit == "s" {
        val *= 1000.;
        unit = "ms".into();
    }
    Some((val, unit))
}
fn plugin_display(app: &App, target: os_model::target::Target, value: f64) -> Option<String> {
    let (key, index) = params::key_of(&app.state, target)?;
    let host = app.plugins.hosted.get(&key)?.plugin.lock().ok()?;
    let info = host.param_info(index)?;
    format_parameter(&*host, &info, value)
}

fn format_parameter(
    host: &dyn os_host::Plugin,
    info: &os_host::ParamInfo,
    value: f64,
) -> Option<String> {
    let text = host.param_text(info.id, value)?;
    if !info.unit.trim().is_empty() && text.trim().parse::<f64>().is_ok() {
        Some(format!("{} {}", text.trim(), info.unit.trim()))
    } else {
        Some(text)
    }
}
fn setting(app: &App, target: Option<u32>, v: &Value) -> Result<f64> {
    if v.get("display").is_none() {
        return number(v, "value", 0., 1.);
    }
    if v.get("value").is_some() {
        return Err("Choose display or normalized value".into());
    }
    let desired = text(v, "display")?;
    let (goal, unit) = numeric_display(desired)
        .ok_or("Use numeric plugin display text with units or a normalized value")?;
    let t = os_model::target::decode(target.ok_or("This target requires a normalized value")?);
    let (key, index) = params::key_of(&app.state, t).ok_or("Plugin parameter unavailable")?;
    let host = app
        .plugins
        .hosted
        .get(&key)
        .ok_or("Plugin unavailable")?
        .plugin
        .lock()
        .map_err(|_| "Plugin unavailable")?;
    let info = host
        .param_info(index)
        .ok_or("Plugin parameter unavailable")?;
    let read = |v| {
        format_parameter(&*host, &info, v)
            .and_then(|s| numeric_display(&s))
            .filter(|(_, u)| u == &unit)
            .map(|(v, _)| v)
            .ok_or("Plugin display units cannot be matched. Use a normalized value.")
    };
    let (mut lo, mut hi) = (0., 1.);
    let (low, high) = (read(lo)?, read(hi)?);
    if goal < low.min(high) || goal > low.max(high) {
        return Err("Value outside plugin display range".into());
    }
    for _ in 0..32 {
        let mid = (lo + hi) / 2.;
        let actual = read(mid)?;
        if (actual - goal).abs() < 1e-7 {
            return Ok(mid);
        }
        if (actual < goal) == (low < high) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    for value in [0., lo, hi, 1.] {
        if (read(value)? - goal).abs() < 1e-7 {
            return Ok(value);
        }
    }
    Err(
        "Plugin cannot represent the requested display value exactly. Use a normalized value."
            .into(),
    )
}
fn ticks(a: &Value) -> Result<(u32, u32)> {
    let start = uint(a, "start_tick", u32::MAX as u64)? as u32;
    let end = uint(a, "end_tick", u32::MAX as u64)? as u32;
    if end <= start {
        return Err("end_tick must follow start_tick".into());
    }
    Ok((start, end))
}
fn points(app: &App, a: &Value, t: Option<u32>, lo: f64, hi: f64) -> Result<Vec<AutoPoint>> {
    let src = a["points"]
        .as_array()
        .filter(|p| p.len() <= 4096)
        .ok_or("Expected up to 4096 points")?;
    let mut out = Vec::new();
    for v in src {
        let mut p = AutoPoint::new(number(v, "beat", lo, hi)?, setting(app, t, v)?);
        if let Some(m) = v.get("mode") {
            if !m.is_string() {
                return Err("Expected named curve mode".into());
            }
            p.mode =
                serde_json::from_value::<AutoMode>(m.clone()).map_err(|_| "Unknown curve mode")?;
        }
        if v.get("tension").is_some() {
            p.tension = number(v, "tension", -1., 1.)? as f32;
        }
        out.push(p);
    }
    out.sort_by(|a, b| a.beat.total_cmp(&b.beat));
    if out.windows(2).any(|p| p[0].beat == p[1].beat) {
        return Err("Duplicate point position".into());
    }
    Ok(out)
}
enum Edit {
    Volume(u16, f64),
    Param(usize, usize, f64),
    Curve(u16, Vec<AutoPoint>),
    Create(u32, String, f64, (u32, u32), Option<Vec<AutoPoint>>),
}
fn writable(app: &App, k: usize, i: usize, auto: bool) -> Result<()> {
    let host = &app.plugins.hosted[&k];
    let p = host
        .plugin
        .lock()
        .map_err(|_| "Plugin unavailable")?
        .param_info(i)
        .ok_or("Parameter unavailable")?;
    if p.read_only || p.hidden || auto && !p.automatable || mixer::locked_effect(&app.state, k) {
        return Err("Plugin parameter is locked or unavailable for this edit".into());
    }
    Ok(())
}
fn plan(app: &App, edits: &Value) -> Result<(Vec<Edit>, Value)> {
    let items = edits
        .as_array()
        .filter(|a| !a.is_empty() && a.len() <= 64)
        .ok_or("Need 1..64 edits")?;
    let additions = items.iter().filter(|e| e["kind"] == "create").count();
    let next = app
        .state
        .project
        .channels
        .iter()
        .map(|c| usize::from(c.index) + 1)
        .max()
        .unwrap_or(0);
    if next + additions > 65536 {
        return Err("No free automation channel IDs".into());
    }
    let mut ops = Vec::new();
    let mut details = Vec::new();
    let mut seen = BTreeSet::new();
    for a in items {
        let kind = text(a, "kind")?;
        let (op, id, summary) = match kind {
            "volume" => {
                let t = track(app, a, "track")?;
                if mixer::locked(&app.state, t) {
                    return Err("Mixer track locked".into());
                }
                let before = mixer::track(&app.state, t).unwrap().volume.unwrap_or(0.8);
                let v = if a.get("delta_db").is_some() {
                    if a.get("value").is_some() {
                        return Err("Choose value or delta_db".into());
                    }
                    let gain = os_engine::laws::fader_gain(before)
                        * 10f64.powf(number(a, "delta_db", -120., 120.)? / 20.);
                    if gain > os_engine::laws::fader_gain(1.) {
                        return Err("Requested gain exceeds fader range".into());
                    }
                    let (mut l, mut h) = (0., 1.);
                    for _ in 0..40 {
                        let m = (l + h) / 2.;
                        if os_engine::laws::fader_gain(m) < gain {
                            l = m
                        } else {
                            h = m
                        }
                    }
                    h
                } else {
                    number(a, "value", 0., 1.)?
                };
                (
                    Edit::Volume(t, v),
                    format!("volume:{t}"),
                    json!({"track":t,"name":mixer::name(&app.state,t),"before":before,"after":v}),
                )
            }
            "parameter" => {
                let (k, i, t) = target(app, a)?;
                writable(app, k, i, false)?;
                let old =
                    params::param_value(&app.state, k, i).ok_or("Current parameter unavailable")?;
                let val = setting(app, Some(t), a)?;
                (
                    Edit::Param(k, i, val),
                    format!("parameter:{t}"),
                    json!({"target":t,"name":params::clip_name(&app.state,k,i),"before":old,"after":val,"display":plugin_display(app,os_model::target::decode(t),val)}),
                )
            }
            "create" => {
                let (t, name, v) = if a.get("track").is_some() {
                    let t = track(app, a, "track")?;
                    if mixer::locked(&app.state, t) {
                        return Err("Track locked".into());
                    }
                    (
                        os_model::target::mixer(t, os_model::target::MIXER_VOLUME),
                        format!("{} volume", mixer::name(&app.state, t)),
                        mixer::track(&app.state, t).unwrap().volume.unwrap_or(0.8),
                    )
                } else {
                    let (k, i, t) = target(app, a)?;
                    writable(app, k, i, true)?;
                    (
                        t,
                        params::clip_name(&app.state, k, i),
                        params::param_value(&app.state, k, i).ok_or("Value unavailable")?,
                    )
                };
                let span = ticks(a)?;
                let pts = if a.get("points").is_some() {
                    let p = points(
                        app,
                        a,
                        Some(t),
                        0.,
                        f64::from(span.1 - span.0) / f64::from(app.state.project.ppq.max(1)),
                    )?;
                    if p.is_empty() {
                        return Err("New curve needs at least one point".into());
                    }
                    Some(p)
                } else {
                    None
                };
                let summary = json!({"target":t,"name":name,"span":span,"initial":v,"points":pts});
                (
                    Edit::Create(t, name, v, span, pts),
                    format!("create:{t}:{}", span.0),
                    summary,
                )
            }
            "curve" => {
                let c = uint(a, "channel", 65535)? as u16;
                let auto = app
                    .state
                    .project
                    .automations
                    .iter()
                    .find(|v| v.channel == c)
                    .ok_or("Automation channel not found")?;
                let lo = number(a, "start_beat", 0., 100000.)?;
                let hi = number(a, "end_beat", lo, 100000.)?;
                let t = (auto.targets.len() == 1).then(|| auto.targets[0]);
                let mut out = points(app, a, t, lo, hi)?;
                let summary = json!({"channel":c,"targets":auto.targets,"range":[lo,hi],"removed":auto.points.iter().filter(|p|p.beat>=lo&&p.beat<=hi).collect::<Vec<_>>(),"inserted":out});
                out.extend(
                    auto.points
                        .iter()
                        .copied()
                        .filter(|p| p.beat < lo || p.beat > hi),
                );
                out.sort_by(|a, b| a.beat.total_cmp(&b.beat));
                if out.is_empty() {
                    return Err("Automation requires at least one point".into());
                }
                (Edit::Curve(c, out), format!("curve:{c}"), summary)
            }
            _ => return Err("Unknown batch edit kind".into()),
        };
        if !seen.insert(id) {
            return Err("Combine overlapping edits to the same target into one operation".into());
        }
        ops.push(op);
        details.push(summary);
    }
    Ok((ops, details.into()))
}
fn batch(app: &mut App, a: &Value) -> Result<Value> {
    if app.state.rec.recording() || app.audio_rec.is_some() {
        return Err("Finish recording before editing".into());
    }
    match text(a, "op")? {
        "preview" => {
            let (_, before) = plan(app, &a["edits"])?;
            let token = crate::ai_control::random()?;
            app.ai_runtime.as_mut().unwrap().preview = Some(Preview {
                project: app.state.project.clone(),
                edits: a["edits"].clone(),
                token: token.clone(),
                before: before.clone(),
            });
            Ok(json!({"token":token,"changes":before}))
        }
        "apply" => {
            let token = text(a, "token")?;
            let r = app.ai_runtime.as_mut().unwrap();
            if !r.preview.as_ref().is_some_and(|p| p.token == token) {
                return Err("Unknown or consumed preview".into());
            }
            let p = r.preview.take().unwrap();
            if p.project != app.state.project {
                return Err("Project changed. Preview again.".into());
            }
            let (ops, before) = plan(app, &p.edits)?;
            if before != p.before {
                return Err("A target changed. Preview again.".into());
            }
            let previous = app.state.history.begin_sequence();
            if ops
                .iter()
                .any(|op| matches!(op, Edit::Create(..) | Edit::Curve(..)))
                && app
                    .state
                    .project
                    .arrangement()
                    .is_none_or(|a| a.tracks.len() < usize::from(playlist::TRACKS))
            {
                let before = app.state.project.arrangements.clone();
                history::record(
                    &mut app.state,
                    "AI arrangement setup",
                    history::Snap::PatternArrangements(before),
                );
            }
            let mut created = Vec::new();
            for op in ops {
                match op {
                    Edit::Volume(t, v) => {
                        history::fader(&mut app.state, t, false);
                        mixer::track_mut(&mut app.state, t).unwrap().volume = Some(v);
                    }
                    Edit::Param(k, i, v) => {
                        if let Some(reason) = app.params_cmd(params::PCmd::Set(k, i, v)) {
                            while app.state.history.done() > 0 {
                                if history::undo(&mut app.state).is_none() {
                                    break;
                                }
                            }
                            app.state.history = previous;
                            app.sync_live();
                            app.invalidate();
                            return Err(reason);
                        }
                    }
                    Edit::Curve(c, out) => {
                        playlist::snapshot(&mut app.state);
                        app.state
                            .project
                            .automations
                            .iter_mut()
                            .find(|v| v.channel == c)
                            .unwrap()
                            .points = out;
                    }
                    Edit::Create(t, name, v, span, pts) => {
                        let c = playlist::create_automation_on(
                            &mut app.state,
                            t,
                            &name,
                            v,
                            None,
                            true,
                            Some(span),
                        );
                        if let Some(p) = pts {
                            app.state
                                .project
                                .automations
                                .iter_mut()
                                .find(|a| a.channel == c)
                                .unwrap()
                                .points = p;
                        }
                        created.push(c);
                    }
                }
            }
            crate::history::end_sequence(&mut app.state, previous, "AI batch edit");
            Ok(json!({"applied":before,"created_channels":created}))
        }
        _ => Err("Choose preview or apply".into()),
    }
}
fn flow(app: &App, a: &Value) -> Result<Value> {
    let s = &app.state;
    let mut channel = Value::Null;
    let start = if a.get("row").is_some() {
        if a.get("track").is_some() {
            return Err("Choose a row or track".into());
        }
        let row = index(a, "row", s.project.channels.len())?;
        let c = &s.project.channels[row];
        channel = json!({"row":row,"name":c.name,"enabled":c.enabled,"volume":c.volume});
        c.mixer_track
    } else {
        track(app, a, "track")?
    };
    let measured = if let Some(job) = a["job"].as_str() {
        let (_, r) = app
            .ai_runtime
            .as_ref()
            .and_then(|r| r.measurement.as_ref())
            .filter(|(id, r)| id == job && r["status"] == "done")
            .ok_or("Completed measurement not found")?;
        r["tracks"].as_array()
    } else {
        None
    };
    let mut queue = VecDeque::from([start]);
    let mut seen = BTreeSet::new();
    let mut nodes = Vec::new();
    let mut findings = Vec::new();
    if channel["enabled"] == false || channel["volume"].as_f64() == Some(0.) {
        findings.push(json!({"row":channel["row"],"reason":"channel muted or at zero gain"}));
    }
    while let Some(id) = queue.pop_front() {
        if !seen.insert(id) {
            continue;
        }
        let m = mixer::track(s, id).ok_or("Route references missing Mixer track")?;
        let mut sends = Vec::new();
        if id != 0 {
            for &dst in &m.routes {
                let gain = mixer::send(s, id, dst).unwrap_or(0.);
                sends.push(json!({"to":dst,"level":gain,"sidechain_only":gain==0.}));
                if gain > 0. {
                    queue.push_back(dst);
                }
            }
        }
        let reading = measured.and_then(|all| all.iter().find(|v| v["track"] == id));
        let audible = mixer::audible(s, id);
        if !audible {
            findings.push(json!({"track":id,"reason":"muted"}));
        }
        if m.volume == Some(0.) {
            findings.push(json!({"track":id,"reason":"fader at zero"}));
        }
        if id != 0 && sends.iter().all(|v| v["sidechain_only"] == true) {
            findings.push(json!({"track":id,"reason":"no audible output route"}));
        }
        if reading.is_some_and(|v| v["silent"] == true) {
            findings.push(json!({"track":id,"reason":"silent during measured range"}));
        }
        nodes.push(json!({"track":id,"name":mixer::name(s,id),"muted":!audible,"fader":m.volume.unwrap_or(0.8),"no_audio_output":id!=0 && sends.iter().all(|v|v["sidechain_only"]==true),"sends":sends,"measured":reading}));
    }
    Ok(
        json!({"source_channel":channel,"findings":findings,"nodes":nodes,"has_audio_route_to_master":seen.contains(&0),"measurement_job":a.get("job")}),
    )
}
pub(crate) fn call(app: &mut App, name: &str, a: &Value) -> Result<Value> {
    if !visible() {
        return Err("Advanced AI tools are hidden in Workspace Visibility".into());
    }
    match name {
        "lemon_plugin_target" => {
            let (k, i, t) = target(app, a)?;
            let v = params::param_value(&app.state, k, i);
            let mut curves = Vec::new();
            for source in app
                .state
                .project
                .automations
                .iter()
                .filter(|a| a.targets.contains(&t))
            {
                let mut placements = Vec::new();
                for arrangement in &app.state.project.arrangements {
                    for clip in arrangement
                        .clips
                        .iter()
                        .chain(&arrangement.timeline.arranger_clips)
                    {
                        if clip.source == os_model::ClipSource::Channel(source.channel) {
                            placements.push(json!({"arrangement":arrangement.number,"track":clip.track,
                                "start_tick":clip.position,"end_tick":clip.position.saturating_add(clip.length),
                                "source_window_beats":clip.window,"muted":clip.muted}));
                        }
                    }
                }
                curves.push(json!({"channel":source.channel,"points":source.points,
                    "targets":source.targets,"placements":placements}));
            }
            Ok(
                json!({"hosted_key":k,"index":i,"name":params::clip_name(&app.state,k,i),
                "target":t,"value":v,"display":v.and_then(|v| plugin_display(app,os_model::target::decode(t),v)),
                "curves":curves}),
            )
        }
        "lemon_edit_batch" => batch(app, a),
        "lemon_signal_flow" => flow(app, a),
        "lemon_measure" => match text(a, "op")? {
            "start" => {
                let span = ticks(a)?;
                let ids = a["tracks"]
                    .as_array()
                    .filter(|l| l.len() <= 32)
                    .ok_or("Supply up to 32 Mixer track IDs")?;
                let mut tracks = BTreeSet::new();
                for id in ids {
                    let t = track(app, &json!({"track":id}), "track")?;
                    if t != 0 {
                        tracks.insert(t as usize);
                    }
                }
                crate::mix_assistant::mcp_measure(
                    app,
                    (span.0.into(), span.1.into()),
                    tracks.into_iter().collect(),
                )
            }
            "status" => {
                let job = text(a, "job")?;
                app.ai_runtime
                    .as_ref()
                    .and_then(|r| r.measurement.as_ref())
                    .filter(|(id, _)| id == job)
                    .map(|(_, r)| r.clone())
                    .ok_or_else(|| "Measurement job not found".into())
            }
            _ => Err("Choose start or status".into()),
        },
        _ => Err("Unknown tool".into()),
    }
}
