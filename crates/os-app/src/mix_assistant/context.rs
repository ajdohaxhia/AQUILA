// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::*;
use os_model::{AutoPoint, Channel, ChannelKind, Clip, ClipSource, target};

pub(super) fn vocal_compressor(a: &Addition, tracks: &[Track]) -> bool {
    matches!(a.recipe.fx, Fx::Opto | Fx::Fet | Fx::Compressor)
        && tracks
            .iter()
            .any(|t| t.id == a.track && matches!(t.role, Role::LeadVocal | Role::BackingVocal))
}

pub(super) fn check_vocal(app: &mut App, additions: Vec<Addition>, attempt: u8) {
    let source = app.mix_assistant.source.as_ref().unwrap();
    let project = source.render.clone();
    let rate = source.rate;
    let f = form(app).unwrap();
    let a = f.analysis.as_ref().unwrap();
    let isolated: Vec<_> = additions
        .iter()
        .filter(|p| p.recipe.fx == Fx::Gain || vocal_compressor(p, &a.tracks))
        .cloned()
        .collect();
    let request = RenderRequest {
        report_levels: false,
        span: f.span(),
        tracks: isolated
            .iter()
            .filter(|p| p.recipe.fx != Fx::Gain)
            .map(|p| usize::from(p.track))
            .collect(),
        excerpt_at: Some(a.baseline.excerpt_at),
        effects: preview_effects(&isolated),
        wave: None,
    };
    queue(
        app,
        &processing::with_processing(&project, &isolated),
        rate,
        request,
        Stage::VocalDetector(additions, attempt),
    );
}

fn loud_reduction(before: &Level, after: &Level, makeup: f64) -> Option<f64> {
    let gate = before.rms(0.75).max(-55.) as f32;
    let differences = before
        .frames
        .iter()
        .zip(&after.frames)
        .filter(|(a, b)| a.rms >= gate && b.rms.is_finite())
        .map(|(a, b)| f64::from(a.rms - b.rms) + makeup);
    (differences.clone().count() >= 4).then(|| quality::quantile(differences, 0.5))
}

fn threshold_raw(db: f64) -> f64 {
    let (lo, hi) = os_engine::effects::dynamics::RANGES[8];
    f64::from(
        lemon_limiter::params::parse_text(
            lemon_limiter::params::DEFS[8].text,
            &db.clamp(-60., -2.).to_string(),
            lo,
            hi,
        )
        .unwrap(),
    )
}

pub(super) fn finish_vocal(
    app: &mut App,
    mut additions: Vec<Addition>,
    attempt: u8,
    rendered: Render,
) {
    let source = app.mix_assistant.source.as_ref().unwrap();
    let project = source.render.clone();
    let rate = source.rate;
    let mut changed = false;
    for a in &mut additions {
        let f = form(app).unwrap();
        let tracks = &f.analysis.as_ref().unwrap().tracks;
        if !vocal_compressor(a, tracks) {
            continue;
        }
        let t = tracks.iter().find(|t| t.id == a.track).unwrap();
        let Some(output) = rendered.levels.get(&a.track) else {
            return static_balance(app, "The vocal compressor silenced a track.");
        };
        let mut recipe = a.recipe.clone();
        let optical = recipe.fx == Fx::Opto;
        let makeup = if optical {
            recipe
                .values
                .iter()
                .find(|(n, _)| *n == "Gain")
                .map_or(0., |(_, v)| 40. + 80.8 * (v.max(0.1) / 1000.).log10())
        } else {
            0.
        };
        let Some(actual) = loud_reduction(&t.level, output, makeup) else {
            continue;
        };
        let target = recipe.target_reduction.unwrap_or(actual);
        let error = target - actual;
        let mut adjusted = false;
        let native = recipe.fx == Fx::Compressor;
        if error.abs() > 0.85 && attempt < (if native { 4 } else { 2 }) {
            let drive = (error * 1.7).clamp(-8., 8.);
            for (key, v) in &mut recipe.values {
                let next = match *key {
                    "Peak Reduction" => (*v + drive * 10. / 0.55).round().clamp(0., 1000.),
                    "Input" => (*v + drive * 10.).round().clamp(-480., 0.),
                    "Output" => (*v - drive * 10.).round().clamp(-480., 0.),
                    "Comp threshold" => threshold_raw(
                        db(f64::from(os_engine::effects::dynamics::level(
                            *v as i32, 7.,
                        ))) - drive,
                    ),
                    _ => continue,
                };
                adjusted |= next != *v;
                *v = next;
            }
        }
        // Quiet recordings can run out of optical detector drive. Use the
        // stock threshold compressor in the same slot, then measure it too.
        if !adjusted
            && optical
            && error > 2.
            && attempt <= 2
            && t.fx_choices.get(&Fx::Opto) != Some(&true)
            && t.fx_choices.get(&Fx::Compressor) != Some(&false)
        {
            let fader = db(fader_gain(
                project
                    .mixer
                    .iter()
                    .find(|m| m.index == t.id)
                    .and_then(|m| m.volume)
                    .unwrap_or(0.8),
            ));
            recipe = processing::recipe_for(Fx::Compressor, t, &project, 100, f.genre, None);
            recipe.target_reduction = Some(target);
            for (key, v) in &mut recipe.values {
                if *key == "Comp threshold" {
                    *v = threshold_raw(t.level.rms(0.8) - fader - target / 0.75);
                }
                if *key == "Comp ratio" {
                    let (lo, hi) = os_engine::effects::dynamics::RANGES[9];
                    *v = f64::from(
                        lemon_limiter::params::parse_text(
                            lemon_limiter::params::DEFS[9].text,
                            "4",
                            lo,
                            hi,
                        )
                        .unwrap(),
                    );
                }
            }
            recipe.reason = format!(
                "Quiet vocal: 4:1 compressor, targeting {target:.1} dB after optical drive reached its limit"
            );
            adjusted = true;
        }
        if adjusted {
            match processing::prepare(app, vec![(a.track, vec![recipe])], &project, rate) {
                Ok(mut r) => {
                    let mut next = r.remove(0);
                    next.slot = a.slot;
                    *a = next;
                    changed = true;
                    continue;
                }
                Err(e) => return static_balance(app, &e),
            }
        }
        a.measured_vocal = Some(actual);
    }
    if changed {
        return check_vocal(app, additions, attempt + 1);
    }
    for a in &mut additions {
        if let Some(actual) = a.measured_vocal {
            a.recipe.reason.push_str(&format!(
                " · {:.1} dB measured on loud vocal phrases before wet-mix review",
                actual
            ));
        }
    }
    let stage = Stage::ProcessSources(additions.clone(), false);
    queue_check(app, &project, rate, &[], &additions, stage, None);
}

fn kick_for<'a>(f: &'a Form, bass: &Track) -> Option<&'a Level> {
    if bass.role != Role::Bass {
        return None;
    }
    let mut kicks = f
        .analysis
        .as_ref()?
        .tracks
        .iter()
        .filter(|t| t.role == Role::Kick && t.protected != Some("Outside Master mix"));
    let first = kicks.next()?;
    kicks.next().is_none().then_some(&first.level)
}

fn kick_activity(bass: &Level, kick: &Level) -> Option<Vec<bool>> {
    let kick_gate = (kick.rms(0.85) - 12.).max(-55.) as f32;
    let bass_gate = (bass.rms(0.75) - 15.).max(-60.) as f32;
    let active: Vec<_> = bass
        .frames
        .iter()
        .zip(&kick.frames)
        .map(|(b, k)| {
            k.rms >= kick_gate
                && b.rms >= bass_gate
                && k.bands[0].max(k.bands[1]) > k.rms - 15.
                && b.bands[0].max(b.bands[1]) > b.rms - 15.
        })
        .collect();
    let hits = active.iter().filter(|x| **x).count();
    let between = bass
        .frames
        .iter()
        .zip(&active)
        .filter(|(b, on)| b.rms >= bass_gate && !**on)
        .count();
    (hits >= 8 && between >= hits / 2 && between >= 12).then_some(active)
}

pub(super) fn pulsed_bass(f: &Form, t: &Track) -> bool {
    f.rides_enabled && kick_for(f, t).is_some_and(|kick| kick_activity(&t.level, kick).is_some())
}

// RMS energy in the vocal articulation bands relative to concurrent backing.
// Measure only active words. Instrumental gaps must not request a vocal lift.
fn section_rides(voice: &Level, backing: &[&Level]) -> Vec<(usize, f64)> {
    const SECTION: usize = 100; // two seconds at the observer's 20 ms resolution
    let gate = (voice.rms(0.8) - 18.).max(-60.) as f32;
    let mut sections = Vec::new();
    for (i, chunk) in voice.frames.chunks(SECTION).enumerate() {
        let mut margins = Vec::new();
        let mut bed = Vec::new();
        for (j, v) in chunk.iter().enumerate().filter(|(_, v)| v.rms >= gate) {
            let energy = backing
                .iter()
                .filter_map(|t| t.frames.get(i * SECTION + j))
                .map(|b| 10f64.powf(f64::from(b.bands[3].max(b.bands[4])) / 10.))
                .sum::<f64>();
            let accompaniment = 10. * energy.max(1e-10).log10();
            bed.push(accompaniment);
            margins.push(f64::from(v.bands[3].max(v.bands[4])) - accompaniment);
        }
        sections.push((margins.len() >= 12).then(|| {
            (
                quality::quantile(margins.into_iter(), 0.5),
                quality::quantile(bed.into_iter(), 0.5),
            )
        }));
    }
    if sections.iter().flatten().count() < 2 {
        return Vec::new();
    }
    let clear = quality::quantile(sections.iter().flatten().map(|s| s.0), 0.8);
    let sparse = quality::quantile(sections.iter().flatten().map(|s| s.1), 0.2);
    let mut points = vec![(0, 0.)];
    for (i, section) in sections.into_iter().enumerate() {
        let lift = section.map_or(0., |(margin, bed)| {
            ((clear - margin - 2.)
                .min(bed - sparse - 2.)
                .min(1. - margin)
                * 0.65)
                .clamp(0., 3.)
        });
        let end = ((i + 1) * SECTION).min(voice.frames.len());
        if end - i * SECTION > 4 {
            let ramp = ((end - i * SECTION) / 3).min(18);
            points.push((i * SECTION + ramp, lift));
            points.push((end - ramp, lift));
        }
    }
    points.push((voice.frames.len(), 0.));
    points
}

#[derive(Clone)]
pub(super) struct Ride {
    pub track: u16,
    target: u32,
    name: String,
    lane: u16,
    channel: u16,
    start: u32,
    length: u32,
    points: Vec<AutoPoint>,
    // Selected observer windows for verifying that the proposed ride was audible.
    active: Vec<usize>,
    rest: Vec<usize>,
    band: Option<usize>,
}

fn tick_at(render: &Render, window: usize) -> Option<f64> {
    let frame = (window as f64 * quality::STEP * f64::from(render.rate)).round() as usize;
    let i = render.ticks.partition_point(|(n, _)| *n < frame);
    if i == 0 {
        return render.ticks.first().map(|p| p.1);
    }
    let (lo, t0) = render.ticks[i - 1];
    let Some(&(hi, t1)) = render.ticks.get(i) else {
        return Some(t0);
    };
    Some(t0 + (t1 - t0) * (frame - lo) as f64 / (hi - lo).max(1) as f64)
}

pub(super) fn rides(
    f: &Form,
    project: &Project,
    audio: &Render,
    moves: &[Move],
    additions: &[Addition],
) -> Vec<Ride> {
    if !f.rides_enabled {
        return Vec::new();
    }
    let Some(a) = f.analysis.as_ref() else {
        return Vec::new();
    };
    let Some(arr) = project.arrangement() else {
        return Vec::new();
    };
    let mut result = Vec::new();
    let Some(&(end_frame, end_tick)) = audio.ticks.last() else {
        return result;
    };
    let start = audio.ticks[0].1.round().max(0.) as u32;
    let end = (end_tick.round() as u32).min(arr.clips.iter().map(|c| c.end()).max().unwrap_or(0));
    if end <= start || end_frame == 0 {
        return result;
    }
    let ppq = f64::from(project.ppq.max(1));
    let mut free = (0..crate::playlist::TRACKS).filter(|&lane| {
        !arr.clips.iter().any(|c| c.track == lane)
            && !project
                .instrument_lanes
                .iter()
                .any(|l| l.1 == arr.number && l.2 == lane)
            && arr
                .tracks
                .iter()
                .find(|r| r.number == u32::from(lane) + 1)
                .is_none_or(|r| {
                    r.enabled
                        && !r.grouped
                        && !r.folder
                        && !r.locked
                        && r.attached_mixer.is_none()
                        && r.comp.is_none()
                        && r.frozen.is_none()
                })
    });
    let Some(first_channel) = project
        .channels
        .iter()
        .map(|c| c.index)
        .max()
        .unwrap_or(0)
        .checked_add(1)
    else {
        return result;
    };
    for t in &a.tracks {
        if !processing_eligible(t, &f.selected, f.selection_only) {
            continue;
        }
        let Some(level) = audio.levels.get(&t.id) else {
            continue;
        };
        let target;
        let name;
        let neutral;
        let band;
        let changes;
        if f.level_pass == LevelPass::Balance
            && f.strength >= 70
            && t.role == Role::LeadVocal
            && processing::focus_for(f).is_some_and(|leader| leader.id == t.id)
            && f.focus != Some(t.id)
            && !fader_controlled(project, t.id)
            && !project
                .patterns
                .iter()
                .flat_map(|p| &p.controls)
                .any(|c| decode(c.kind) == Target::MixerVolume(t.id))
        {
            let bed: Vec<_> = a
                .tracks
                .iter()
                .filter(|p| {
                    p.id != t.id
                        && !p.role.is_bus()
                        && p.role != Role::Return
                        && p.protected != Some("Outside Master mix")
                })
                .filter_map(|p| audio.levels.get(&p.id))
                .collect();
            neutral = moves
                .iter()
                .find(|m| m.track == t.id)
                .map(|m| m.value)
                .unwrap_or_else(|| {
                    project
                        .mixer
                        .iter()
                        .find(|m| m.index == t.id)
                        .and_then(|m| m.volume)
                        .unwrap_or(0.8)
                });
            // Keep the normal fader's headroom and leave room for intersample peaks.
            let headroom = (-1. - level.true_peak)
                .min(db(fader_gain(1.) / fader_gain(neutral)))
                .max(0.);
            changes = section_rides(level, &bed)
                .into_iter()
                .map(|(n, db)| (n, db.min(headroom)))
                .collect::<Vec<_>>();
            name = format!("{} · Mix vocal ride", t.name);
            target = target::mixer(t.id, target::MIXER_VOLUME);
            band = None;
        } else if let Some(eq) = additions.iter().find(|p| {
            p.track == t.id
                && p.recipe.fx == Fx::Eq
                && p.recipe
                    .values
                    .iter()
                    .any(|(key, v)| *key == "Band 4 level" && *v == 0.)
        }) {
            let Some(kick) = kick_for(f, t) else { continue };
            let Some(mask) = kick_activity(level, kick) else {
                continue;
            };
            let Some(index) = eq.plugin.lock().ok().and_then(|p| {
                (0..p.param_count())
                    .find(|i| p.param_info(*i).is_some_and(|v| v.name == "Band 4 level"))
            }) else {
                continue;
            };
            target = target::slot_param(t.id, eq.slot, index as u16);
            neutral = 0.5;
            name = format!("{} · Mix kick clearance", t.name);
            let hz = eq
                .recipe
                .values
                .iter()
                .find(|(k, _)| *k == "Band 4 freq")
                .map(|x| x.1);
            band = Some(
                if hz == Some(os_engine::effects::eq::freq_pos(quality::HZ[1])) {
                    1
                } else {
                    0
                },
            );
            let mut curve = vec![(0, 0.)];
            let mut depth = 0.0f64;
            for (i, on) in mask.into_iter().enumerate() {
                let next = if on {
                    -2.5 * f64::from(f.strength) / 100.
                } else {
                    (depth + 0.65).min(0.)
                };
                if next != depth {
                    if i > 0 {
                        curve.push((i - 1, depth));
                    }
                    curve.push((i, next));
                    depth = next;
                }
            }
            curve.push((level.frames.len(), 0.));
            changes = curve;
        } else {
            continue;
        }
        let active: Vec<_> = changes
            .iter()
            .filter(|(_, d)| d.abs() >= 0.65)
            .map(|(n, _)| *n)
            .collect();
        if active.is_empty() {
            continue;
        }
        // Sample the middle of flat, unaffected passages, after the release.
        let rest = changes
            .windows(2)
            .filter(|w| w[0].1 == 0. && w[1].1 == 0. && w[1].0 > w[0].0 + 3)
            .map(|w| (w[0].0 + w[1].0) / 2)
            .collect();
        let Some(lane) = free.next() else { break };
        let Some(channel) = first_channel.checked_add(result.len() as u16) else {
            break;
        };
        let mut points = vec![AutoPoint::new(0., neutral)];
        for &(n, delta) in &changes {
            let Some(tick) = tick_at(audio, n) else {
                continue;
            };
            let beat = (tick - f64::from(start)) / ppq;
            if beat <= 0. || tick >= f64::from(end) {
                continue;
            }
            let value = if band.is_some() {
                neutral + delta / processing::EQ_SPAN
            } else {
                0.8 * (10. * fader_gain(neutral) * gain(delta)).ln_1p() / 11f64.ln()
            };
            if points.last().is_some_and(|p| beat <= p.beat) {
                continue;
            }
            points.push(AutoPoint::new(beat, value.clamp(0., 1.)));
        }
        if points.len() < 2 {
            continue;
        }
        points[0].flag = 0;
        let release = f64::from(end - start - 1) / ppq;
        if points.last().unwrap().beat < release {
            points.push(AutoPoint::new(release, neutral));
        }
        points.push(AutoPoint::new(f64::from(end - start) / ppq, neutral));
        result.push(Ride {
            track: t.id,
            target,
            name,
            lane,
            channel,
            start,
            length: end - start,
            points,
            active,
            rest,
            band,
        });
    }
    result
}

pub(super) fn insert(project: &mut Project, rides: &[Ride]) {
    for r in rides {
        let value = r.points[0].value;
        project.channels.push(Channel { id: os_model::Id::NONE, lemon_icon: None,
            index: r.channel,
            kind: ChannelKind::Automation,
            name: Some(r.name.clone()),
            plugin: None,
            plugin_state: None,
            midi_out_cc_map: None,
            color: None,
            enabled: true,
            // An automation clip's volume and pan are the highest and the lowest value it plays.
            volume: 1.,
            pan: -1.,
            pitch_cents: 0,
            mixer_track: 0,
            sample_path: None,
            layer_children: Vec::new(),
            envelopes: Default::default(),
            rack: Default::default(),
            misc: Default::default(),
            sound: Default::default(),
        });
        let mut automation = os_flp::project::new_automation(
            r.channel,
            r.target,
            value,
            r.points.last().unwrap().beat,
        );
        automation.points = r.points.clone();
        project.automations.push(automation);
        project.arrangement_mut().unwrap().clips.push(Clip::new(
            r.start,
            r.length,
            r.lane,
            ClipSource::Channel(r.channel),
        ));
    }
}

pub(super) fn verified(
    tracks: &[Track],
    baseline: &Render,
    plain: &Render,
    after: &Render,
    moves: &[Move],
    additions: &[Addition],
    rides: &[Ride],
) -> bool {
    let issues = quality::validate_proposal(baseline, after, tracks, moves, additions, Some(plain));
    let extra = quality::validate_proposal(plain, after, tracks, &[], &[], None);
    #[cfg(test)]
    for i in issues.iter().chain(&extra) {
        eprintln!("Automation review: track {} {}", i.track, i.reason);
    }
    issues.is_empty() && extra.is_empty() && rides.iter().all(|r| {
            let Some((a, b)) = plain.levels.get(&r.track).zip(after.levels.get(&r.track)) else {
                return false;
            };
            let improvement = quality::quantile(
                r.active.iter().filter_map(|&n| {
                    let (old, new) = a.frames.get(n).zip(b.frames.get(n))?;
                    Some(f64::from(match r.band {
                        Some(k) => old.bands[k] - new.bands[k],
                        None => new.rms - old.rms,
                    }))
                }),
                0.6,
            );
            let rest_drift = quality::quantile(
                r.rest.iter().filter_map(|&n| {
                    let (old, new) = a.frames.get(n).zip(b.frames.get(n))?;
                    (old.rms > -60.).then(|| f64::from((new.rms - old.rms).abs()))
                }),
                0.5,
            );
            #[cfg(test)]
            eprintln!("Automation track {} active change {improvement:.2} dB, between changes {rest_drift:.2} dB",r.track);
            improvement > 0.15 && rest_drift < 0.5
        })
}
