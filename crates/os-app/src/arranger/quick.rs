// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Playlist clip commands share the Arranger's guide, player and Undo paths.
use super::*;
use os_model::timeline::TempoMap;

pub(crate) struct Pending {
    clip: Clip,
    window: (f64, f64),
    source: String,
    tempo: TempoMap,
    grid: meter::Grid,
    arrangement: u16,
    roles: Vec<u8>,
    preset: Option<band::Preset>,
    worker: mpsc::Receiver<Result<guide::Guide, String>>,
    pub(super) open_after: bool,
}

fn source_id(s: &State, clip: &Clip) -> Option<String> {
    match clip.source {
        ClipSource::Channel(id) => s.project.channel(id)?.sample_path.clone(),
        ClipSource::Pattern(id) => s.project.pattern(id).map(fingerprint),
    }
}

pub(crate) fn start(app: &mut App, index: usize, mask: u8) -> Option<String> {
    custom(app, index, mask, None)
}

pub(super) fn custom(
    app: &mut App,
    index: usize,
    mask: u8,
    preset: Option<band::Preset>,
) -> Option<String> {
    let role = mask.trailing_zeros() as usize;
    let group = mask.count_ones() > 1 || preset.is_some();
    let name = if group { "the band" } else { *ROLES.get(role)? };
    if role >= PLAYERS
        || mask > 31
        || (group && !band::visible())
        || !crate::workspace_visibility::shown(VISIBLE)
    {
        return None;
    }
    let s = &mut app.state;
    let clip = pl::clips(s)
        .get(index)
        .filter(|c| !c.muted && c.length > 0)?
        .clone();
    let track = Some(clip.track);
    let range = Some((clip.position, clip.end()));
    if !crate::workspace_visibility::shown(QUICK_VISIBLE) {
        s.playlist.sel = vec![index];
        open_workspace(app, track, mask, true, range);
        return None;
    }
    if let Some(job) = &mut s.playlist.arranger_pending {
        if job.clip != clip {
            return Some("Finishing the previous Arranger clip. Try again in a moment.".into());
        }
        if preset.is_some() || job.preset.is_some() {
            return Some("Finishing your custom band. Try again in a moment.".into());
        }
        if !job.roles.contains(&mask) {
            job.roles.push(mask);
        }
        return Some(format!("Analyzing the clip for {name}…"));
    }
    let arrangement = s.project.arrangement()?.number;
    let cfg = initial_settings(s, track, track, mask, range);
    let grid = meter::Grid::of(&s.project);
    if grid
        .lines(clip.position, clip.end(), s.project.bar_ticks().max(1))
        .len()
        > 512
    {
        return Some("Select a clip of up to 512 bars for ML Arranger.".into());
    }
    let Some(source) = source_id(s, &clip) else {
        return Some("Choose an audio or pattern clip with a playable source.".into());
    };
    let extra = band::extra_tracks(s, preset.as_ref(), mask, clip.track);
    let Some(worker) = guide::analyze_tracks(s, &cfg, &[], Some(&clip), &extra) else {
        return Some("The clip has no playable guide material.".into());
    };
    s.playlist.arranger_pending = Some(Pending {
        window: pl::window(s, &clip),
        source,
        clip,
        tempo: s.project.tempo_map(s.tempo),
        grid,
        arrangement,
        roles: vec![mask],
        preset,
        worker,
        open_after: false,
    });
    Some(format!("Analyzing the clip for {name}…"))
}

pub(super) fn poll(app: &mut App) {
    let s = &mut app.state;
    let Some(job) = &s.playlist.arranger_pending else {
        return;
    };
    let result = match job.worker.try_recv() {
        Ok(result) => result,
        Err(mpsc::TryRecvError::Empty) => return,
        Err(mpsc::TryRecvError::Disconnected) => Err("Arranger analysis stopped.".into()),
    };
    let job = s.playlist.arranger_pending.take().unwrap();
    let clip = &job.clip;
    if s.project.arrangement().map(|a| a.number) != Some(job.arrangement)
        || !pl::clips(s).contains(clip)
        || job.window != pl::window(s, clip)
        || source_id(s, clip).as_ref() != Some(&job.source)
        || job.tempo != s.project.tempo_map(s.tempo)
        || job.grid.0 != meter::Grid::of(&s.project).0
    {
        s.message = Some("The guide or timing changed. Add the player again.".into());
        app.invalidate();
        return;
    }
    let guide = match result {
        Ok(guide) => guide,
        Err(error) => {
            s.message = Some(error);
            app.invalidate();
            return;
        }
    };
    let was_open = app.arranger_open();
    if was_open {
        let mut modal = app.state.dialogs.pop().unwrap();
        if let Body::Arranger(f) = &mut modal.body {
            drafts::save(app, f);
        }
        app.state.dialogs.push(modal);
    }
    let mut created = false;
    let mut messages = Vec::new();
    for mask in job.roles {
        match add_group(app, mask, clip, &guide, job.preset.as_ref()) {
            Ok(()) => {
                created = true;
                messages.push(format!(
                    "{} added to the Playlist",
                    (0..PLAYERS)
                        .filter(|r| mask & (1 << r) != 0)
                        .map(|r| ROLES[r])
                        .collect::<Vec<_>>()
                        .join(" + ")
                ));
            }
            Err(error) => messages.push(error),
        }
    }
    if was_open && created {
        app.close_arranger_for_project_change();
    }
    if job.open_after || was_open && created {
        open_players(app, None, 7);
    }
    app.state.message = Some(messages.join(" · "));
    app.invalidate();
}

fn add_group(
    app: &mut App,
    mask: u8,
    clip: &Clip,
    guide: &guide::Guide,
    preset: Option<&band::Preset>,
) -> Result<(), String> {
    let s = &app.state;
    let mut candidate = s.project.clone();
    let roles = || (0..PLAYERS).filter(|r| mask & (1 << r) != 0);
    let capacity = roles()
        .map(|r| {
            playlist_player(&candidate, r)
                .filter(|c| !c.no_parts)
                .map_or(64, |c| 64usize.saturating_sub(c.sections.len()))
        })
        .min()
        .unwrap_or(0);
    let genre = preset
        .map_or_else(
            || {
                session_data(&candidate)
                    .and_then(|d| serde_json::from_str::<PlayerSessions>(d).ok()?.style_genre)
                    .unwrap_or(0)
            },
            |p| p.genre,
        )
        .min(7);
    let plan = if mask == 1 && preset.is_none() {
        band_plan::drummer(s, clip, guide, genre, capacity)?
    } else {
        band_plan::plan(s, clip, guide, genre, capacity, mask & 1 != 0)?
    };
    let mut selection = Vec::new();
    let mut focus = None;
    let routes = band::routes(s, mask, preset)?;
    for &n in routes.iter().flatten() { crate::bounce_route::reach(&mut candidate, n); }
    for role in roles() {
        let mut player = preset
            .map(|p| p.players[role])
            .unwrap_or_else(|| band::Player::new(role));
        if preset.is_none() && mask.count_ones() > 1 {
            player.listen = band::vocal(s, clip.track);
        }
        let (next, links, first) = add(
            app,
            candidate,
            role,
            clip,
            guide,
            &plan,
            player,
            genre,
            routes[role],
            preset.is_some(),
        )?;
        candidate = next;
        selection.extend(links);
        focus = Some((role, first));
    }
    let view = (
        s.playlist.pos,
        s.playlist.row_h,
        s.playlist_bar_w,
        s.playlist_scroll,
    );
    apply(app, candidate, focus.map(|v| v.0));
    let s = &mut app.state;
    (
        s.playlist.pos,
        s.playlist.row_h,
        s.playlist_bar_w,
        s.playlist_scroll,
    ) = view;
    s.playlist.arranger_focus = focus.map(|(r, i)| (s.project.arrangement().unwrap().number, r, i));
    s.playlist.sel = pl::clips(s)
        .iter()
        .enumerate()
        .filter_map(|(i, c)| selection.iter().any(|l| l.matches(c)).then_some(i))
        .collect();
    Ok(())
}

fn add(
    app: &App,
    project: Project,
    role: usize,
    clip: &Clip,
    guide: &guide::Guide,
    plan: &[band_plan::Part],
    player: band::Player,
    genre: usize,
    route: Option<u16>,
    custom: bool,
) -> Result<(Project, Vec<Link>, usize), String> {
    let s = &app.state;
    let project_owned = project;
    let project = &project_owned;
    let bar = project.bar_ticks().max(1);
    let track = Some(clip.track);
    let range = Some((clip.position, clip.end()));
    let _sessions = session_data(project)
        .map(serde_json::from_str::<PlayerSessions>)
        .transpose()
        .map_err(|_| "In ML Arranger choose Options > Convert to independent players first.")?;
    if drafts::read(project).players[role].as_ref().is_some_and(drafts::Draft::has_parts) {
        return Err(format!(
            "Apply your {} draft in ML Arranger before adding another part.",
            ROLES[role]
        ));
    }
    let saved = playlist_player(project, role).filter(|cfg| !cfg.no_parts);
    let updating = saved.is_some();
    let mut cfg = saved.unwrap_or_else(|| {
        let settings = initial_settings(s, track, track, 1 << role, range);
        fresh_player(s, settings, role, track, range)
    });
    if updating && (cfg.output[role] == Destination::Internal || !cfg.detached.is_empty()) {
        return Err(format!(
            "Open ML Arranger to edit the existing {} placements.",
            ROLES[role]
        ));
    }
    if role != 0 {
        infer_harmony(&mut cfg, guide, clip.end())?;
        cfg.chart_only = false;
        cfg.scale = None;
    }
    if !updating {
        cfg.genre = genre;
        cfg.sound[role] = player.sound;
        cfg.player_route[role] = route;
    }
    if role == 1 && player.kick > 0 {
        cfg.follow = 1;
    }
    let inserted = insert_parts(
        &mut cfg, updating, role, clip, bar, guide, plan, player, custom,
    )?;
    let first = inserted.start;
    let style_genre = genre;
    let mut candidate = generate(
        app,
        project_owned,
        &Generation {
            capture_drums: false,
            scope: Scope::Insert(inserted.clone()),
            cfg: &cfg,
            edit_role: role,
            section: first,
            independent: true,
            updating,
            guide,
            deleted: &[],
            touched: &[],
            bar,
            style_genre,
            sequences: &[],
        },
    )?;
    let saved =
        read_settings(session_data(&candidate), Some(role)).ok_or("Missing player session")?;
    let new_links: Vec<_> = saved
        .links
        .iter()
        .filter(|l| inserted.contains(&l.section))
        .cloned()
        .collect();
    if new_links.len() != inserted.len()
        || new_links.iter().all(|l| {
            candidate
                .pattern(l.number)
                .is_none_or(|p| p.notes.is_empty())
        })
    {
        return Err("Could not create a complete part for this clip.".into());
    }
    drafts::remove(&mut candidate, role)?;
    if let Some(mut cfg) = read_settings(session_data(&candidate), Some(role)) {
        cfg.player_route[role] = None;
        write_settings(candidate.arrangement_mut().unwrap(), cfg, Some(role), None)?;
    }
    Ok((candidate, new_links, first))
}

// Keep the detected changes at their performed times. The tonal center is a
// fallback for leading rests and monophonic passages with no chord labels.
pub(super) fn infer_harmony(cfg: &mut Settings, guide: &guide::Guide, end_tick: u32) -> Result<(), String> {
    let mut profile = [0.; 12];
    let mut first = None;
    for (i, chord) in guide.chords.iter().enumerate() {
        let Some((root, tones)) = music::harmony(&chord.symbol) else {
            continue;
        };
        first.get_or_insert((root, chord));
        let end = guide.spans.get(i).map_or_else(
            || guide.chords.get(i + 1).map_or(end_tick, |c| c.tick), |v| v.1);
        let duration = f64::from(end.saturating_sub(chord.tick));
        for tone in tones {
            profile[tone.rem_euclid(12) as usize] += duration;
        }
        profile[root.rem_euclid(12) as usize] += duration;
    }
    if first.is_none() {
        for &(_, note) in &guide.melody {
            profile[usize::from(note % 12)] += 1.;
        }
    }
    let estimate = os_dsp::snaptune::estimate_key(profile);
    if let Some((root, chord)) = first {
        let minor = music::pitch(&chord.symbol)
            .is_some_and(|(_, quality)| quality.starts_with('m') && !quality.starts_with("maj"));
        let (key, mode) = estimate.unwrap_or((root as u8, if minor { 2 } else { 1 }));
        cfg.key = usize::from(key);
        cfg.progression = if mode == 2 { 2 } else { 0 };
    } else if let Some(&(_, note)) = guide.melody.first() {
        let (key, mode) = estimate.unwrap_or(((note % 12) as u8, 1));
        cfg.key = usize::from(if mode == 2 { (key + 3) % 12 } else { key });
    } else {
        return Err("No clear harmony detected. Choose a pitched guide or use ML Arranger.".into());
    }
    Ok(())
}

fn insert_parts(
    cfg: &mut Settings,
    updating: bool,
    role: usize,
    clip: &Clip,
    bar: u32,
    guide: &guide::Guide,
    plan: &[band_plan::Part],
    player: band::Player,
    custom: bool,
) -> Result<std::ops::Range<usize>, String> {
    let mut ranges = if updating {
        cfg.ranges(bar)
    } else {
        Vec::new()
    };
    let start = clip.position;
    let end = clip.end();
    if ranges.iter().any(|&(a, b)| a < end && b > start) {
        return Err(format!(
            "{} already covers this range. Use Edit in ML Arranger on its clip.",
            ROLES[role]
        ));
    }
    let count = plan.len();
    let at = ranges.partition_point(|&(a, _)| a < start);
    cfg.mode = 0;
    if !updating { cfg.clip_guides.clear(); }
    cfg.clip_guides.push((clip.track, clip.source, start, end - start));
    cfg.source = Some(clip.track);
    cfg.rhythm = cfg.source;
    cfg.player_guides[role] = cfg.source;
    cfg.output[role] = Destination::Both;
    cfg.manual_bars = true;
    cfg.custom_form = true;
    cfg.no_parts = false;
    let mut template = cfg.clone();
    template.sections();
    if !updating {
        cfg.sections.clear();
    }
    for link in &mut cfg.links {
        if link.section >= at {
            link.section += count;
        }
    }
    for (i, part) in plan.iter().enumerate() {
        let lines = &part.lines;
        let mut section = template.sections[i % 2].clone();
        section.bars = (lines.len() - 1) as u32;
        section.name = part.name.clone();
        let d = &mut section.direction;
        d.strength[role] = if custom {
            player.follow
        } else {
            (68i16 + 10 * i16::from(part.energy)) as u8
        };
        d.band = Some(player);
        d.techniques[role] = if player.style < 4 { player.style } else { 0 };
        d.dynamics[role] = part.energy;
        d.density[role] = part.energy;
        if let Some(groove) = performance::match_guide(role, cfg.genre, lines, &guide.accents) {
            d.player_grooves[role] = Some(groove);
        }
        if role == 0 {
            d.rhythm_id = part.groove.clone();
            d.drums = Some(drums::Style { steady_bar: part.steady_bar, ..Default::default() });
        }
        section.seeds[role] = section.seeds[role].wrapping_add(i as u32 * 37);
        cfg.sections.insert(at + i, section);
        ranges.insert(at + i, (lines[0], *lines.last().unwrap()));
    }
    cfg.start = ranges[0].0;
    let mut previous = cfg.start;
    for (part, (a, b)) in cfg.sections.iter_mut().zip(ranges) {
        part.playlist_timing = Some((i64::from(a) - i64::from(previous), b - a));
        previous = b;
    }
    cfg.length = previous - cfg.start;
    Ok(at..at + count)
}
