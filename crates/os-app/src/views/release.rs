// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The AQUILA Release workspace: eight sections (Overview, Audio analysis, Streaming preview, Deliverables, Metadata,
//! Lyrics, Artwork, Export package). Logic is in `crate::release`; this file paints the panel and registers hits.

use os_ui::{Color, Rect};

use super::FrameInfo;
use crate::app::{Action, State, Ui};
use crate::prefs::language::Language;
use crate::release::{self as rel, RelAct, RelTab, TABS};
use crate::views::fnt;

const PANEL_W: f32 = 840.0;
const PANEL_H: f32 = 620.0;

fn button(ui: &mut Ui, r: Rect, label: &str, action: Action, on: bool, hint: &str) -> bool {
    let t = ui.t;
    let hot = ui.hit(r, action, hint.to_string());
    let face = if on { t.accent } else if hot { t.button_hi } else { t.button };
    ui.c.fill_rrect(r, 5.0, face);
    // On an accent that is light the word is dark.
    let light = 0.2126 * f32::from(face.r) + 0.7152 * f32::from(face.g) + 0.0722 * f32::from(face.b) > 140.0;
    ui.c.text_center(fnt(12.0), r, if !on { t.text } else if light { Color::rgb(0x12140e) } else { t.glyph }, label);
    hot
}

fn line(ui: &mut Ui, x: f32, y: &mut f32, w: f32, _t: &os_theme::Palette, color: Color, text: &str) {
    ui.c.text_clip(fnt(12.0), x, *y, w, color, text);
    *y += 18.0;
}

pub fn paint(ui: &mut Ui, s: &State, _f: &FrameInfo) {
    let r = &s.release;
    if !r.open {
        return;
    }
    let t = ui.t;
    let (w, h) = ui.c.size();
    let shade = Rect::new(0.0, 0.0, w, h);
    ui.hit(shade, Action::Release(RelAct::Close), "");
    ui.c.fill_rect(shade, Color::rgb(0).with_alpha(120));
    let panel = Rect::new(((w - PANEL_W) / 2.0).max(8.0).round(), ((h - PANEL_H) / 2.0).max(8.0).round(), PANEL_W.min(w - 16.0), PANEL_H.min(h - 16.0));
    super::sheet(ui, panel);
    ui.hit(panel, Action::Swallow, "");
    let x = panel.x + 18.0;
    let inner_w = panel.w - 36.0;
    let mut y = panel.y + 12.0;

    ui.c.text(fnt(17.0).bold(), x, y, t.text, "Release");
    button(ui, Rect::new(panel.right() - 34.0, y - 2.0, 22.0, 22.0), "×", Action::Release(RelAct::Close), false, "Close");
    y += 28.0;

    // Tabs.
    let mut tx = x;
    let tab_w = ((inner_w - 8.0 * 4.0) / 8.0).max(52.0);
    for (i, (name, _)) in TABS.iter().enumerate() {
        button(ui, Rect::new(tx, y, tab_w, 24.0), name, Action::Release(RelAct::Tab(i)), r.tab == i, "Release workspace section");
        tx += tab_w + 4.0;
    }
    y += 32.0;
    let content_w = inner_w;

    match TABS[r.tab.min(TABS.len() - 1)].1 {
        RelTab::Overview => {
            line(ui, x, &mut y, content_w, t, t.text, &format!("Project: {}", r.metadata.title.trim().if_empty("Untitled")));
            line(ui, x, &mut y, content_w, t, t.text_dim, &format!("Artist: {}", r.metadata.artist.trim().if_empty("(not set)")));
            line(ui, x, &mut y, content_w, t, t.text_dim, &format!("BPM: {}  Key: {}", if r.metadata.bpm.is_empty() { "—" } else { &r.metadata.bpm }, r.metadata.musical_key.trim().if_empty("—")));
            line(ui, x, &mut y, content_w, t, t.text_dim, &format!("Analysis: {}", if r.analysis.is_some() { r.analysis_source.as_str() } else { "run Audio analysis to measure the master" }));
            line(ui, x, &mut y, content_w, t, t.text_dim, &format!("Deliverables selected: {}", r.selected.len()));
            line(ui, x, &mut y, content_w, t, t.text_dim, &format!("Lyrics lines: {}", r.lyrics.lines.len()));
            line(ui, x, &mut y, content_w, t, t.text_dim, &format!("Artwork: {}", r.artwork.as_ref().map(|a| format!("{}×{} {}", a.width, a.height, a.format)).unwrap_or_else(|| "none loaded".into())));
            y += 8.0;
            if button(ui, Rect::new(x, y, 150.0, 28.0), "Read from project", Action::Release(RelAct::ReadProject), false, "Copy title, artist and genre from the project info") {}
            y += 38.0;
            let mut ly = y;
            line(ui, x, &mut ly, content_w, t, t.text_dim, "Menu: Overview, Audio analysis, Streaming preview, Deliverables, Metadata, Lyrics, Artwork and Export package.");
            line(ui, x, &mut ly, content_w, t, t.text_dim, "Measurements follow ITU-R BS.1770 / EBU R128 principles and are estimates, not certified compliance.");
            line(ui, x, &mut ly, content_w, t, t.text_dim, "Streaming profiles are estimates; verify current platform documentation before relying on exact behavior.");
        }
        RelTab::Analysis => {
            if button(ui, Rect::new(x, y, 190.0, 26.0), "Analyse song", Action::Release(RelAct::Analyze), false, "Render the song as the export does and measure it") {}
            if button(ui, Rect::new(x + 196.0, y, 160.0, 26.0), "Choose file...", Action::Release(RelAct::PickAnalysisFile), false, "Measure a WAV file you pick instead") {}
            y += 34.0;
            if r.analysis_pending {
                line(ui, x, &mut y, content_w, t, t.accent, "Analysing on a worker thread...");
            } else if let Some(p) = &r.analysis_pick {
                line(ui, x, &mut y, content_w, t, t.text_dim, &format!("Picked file: {p}"));
            }
            if let Some(a) = &r.analysis {
                line(ui, x, &mut y, content_w, t, t.text, &format!("Source: {}   {:.2} s, {} Hz, {}-bit", r.analysis_source, a.duration_secs, a.sample_rate, a.bit_depth));
                line(ui, x, &mut y, content_w, t, t.text, &format!("Integrated {:.2} LUFS   Short-term max {:.2} / min {:.2} LUFS   Momentary max {:.2} LUFS", a.integrated_lufs, a.short_term_max_lufs, a.short_term_min_lufs, a.momentary_max_lufs));
                line(ui, x, &mut y, content_w, t, t.text, &format!("Loudness range {:.2} LU   True peak {:.2} dBTP   Sample peak {:.2} dBFS", a.loudness_range_lu, a.true_peak_db, a.sample_peak_db));
                line(ui, x, &mut y, content_w, t, t.text, &format!("RMS {:.2} dBFS   Crest {:.2} dB   DC offset {:.5}", a.rms_db, a.crest_db, a.dc_offset));
                line(ui, x, &mut y, content_w, t, t.text, &format!("Stereo correlation {:.2}   Balance {:.2}   Mono loss {:.2} dB", a.stereo_correlation, a.stereo_balance, a.mono_loss_db));
                line(ui, x, &mut y, content_w, t, t.text, &format!("Clipping samples {}   Leading silence {:.2} s   Trailing silence {:.2} s", a.clipping_count, a.leading_silence_secs, a.trailing_silence_secs));
                // Frequency distribution bars.
                ui.c.text(fnt(12.0), x, y, t.text_dim, "Frequency distribution (sub / bass / low-mid / mid / high-mid / presence / air)");
                y += 18.0;
                let bars = Rect::new(x, y, content_w, 54.0);
                ui.c.fill_rect(bars, t.window_body.shade(-0.22));
                let labels = ["Sub", "Bass", "L-Mid", "Mid", "H-Mid", "Pres", "Air"];
                let bw = content_w / 7.0;
                for i in 0..7 {
                    let hgt = (a.band_share[i].clamp(0.0, 1.0) as f32) * (bars.h - 18.0);
                    ui.c.fill_rect(Rect::new(bars.x + i as f32 * bw + 6.0, bars.bottom() - 14.0 - hgt, bw - 12.0, hgt.max(1.0)), t.accent.with_alpha(190));
                    ui.c.text_center(fnt(10.0), Rect::new(bars.x + i as f32 * bw, bars.bottom() - 13.0, bw, 12.0), t.text_dim, labels[i]);
                }
                y += 62.0;
                if a.warnings.is_empty() {
                    line(ui, x, &mut y, content_w, t, t.text_dim, "No warnings.");
                } else {
                    ui.c.text(fnt(12.0).bold(), x, y, if a.warnings.iter().any(|w| w.at_secs.is_some()) { t.accent } else { t.text }, &format!("Warnings ({})", a.warnings.len()));
                    y += 18.0;
                    for w in a.warnings.iter().take(6) {
                        let at = w.at_secs.map(|s| format!(" @ {s:.2} s")).unwrap_or_default();
                        line(ui, x, &mut y, content_w, t, t.text_dim, &format!("• {}{at}", w.text));
                    }
                }
                // Loudness graphs: short-term series preview.
                let graph = Rect::new(x, panel.bottom() - 108.0, content_w, 66.0);
                ui.c.fill_rect(graph, t.window_body.shade(-0.25));
                let series = &a.short_term_series;
                if series.len() > 1 {
                    let finite: Vec<f64> = series.iter().copied().filter(|v| v.is_finite()).collect();
                    let (lo, hi) = finite.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
                    let span = (hi - lo).max(1.0);
                    let mut prev: Option<(f32, f32)> = None;
                    for (i, v) in series.iter().enumerate() {
                        let px = graph.x + 4.0 + (i as f32 / (series.len() - 1).max(1) as f32) * (graph.w - 8.0);
                        let py = graph.bottom() - 6.0 - (((v - lo) / span).clamp(0.0, 1.0) as f32) * (graph.h - 12.0);
                        if let Some((qx, qy)) = prev {
                            ui.c.fill_rect(Rect::new(qx.min(px), qy.min(py), (px - qx).abs().max(1.0), (py - qy).abs().max(1.0)), t.accent);
                        }
                        prev = Some((px, py));
                    }
                    ui.c.text(fnt(10.0), graph.x + 6.0, graph.y + 4.0, t.text_dim, &format!("Short-term loudness  min {:.1}  max {:.1} LUFS", lo, hi));
                }
                line(ui, x, &mut y, content_w, t, t.text_dim, "Offline estimates following ITU-R BS.1770 / EBU R128 principles; not certified compliance.");
            } else {
                line(ui, x, &mut y, content_w, t, t.text_dim, "Analyse song renders the open song as the export does (48 kHz 24-bit stereo), then measures it on a worker thread.");
                line(ui, x, &mut y, content_w, t, t.text_dim, "Or press Choose file... to measure a WAV you pick. Integrated, short-term and momentary LUFS, LRA, true/sample peak, RMS, crest, DC, stereo correlation/balance, mono compatibility, clipping, silence, rate, bit depth, bands.");
            }
        }
        RelTab::Preview => {
            line(ui, x, &mut y, content_w, t, t.text_dim, "Non-destructive monitoring of the analysed master. The project is never modified by preview settings.");
            let mut px = x;
            for (i, p) in os_release::preview::PROFILES.iter().enumerate() {
                if i >= 5 { break; }
                let label = p.name.split(" (").next().unwrap_or(p.name);
                let w = (ui.c.text_width(fnt(11.0), label) + 16.0).max(64.0);
                button(ui, Rect::new(px, y, w, 24.0), label, Action::Release(RelAct::Profile(i)), (r.preview.target_lufs - p.target_lufs).abs() < 0.01 && (r.preview.ceiling_dbtp - p.ceiling_dbtp).abs() < 0.01, p.note);
                px += w + 4.0;
            }
            y += 34.0;
            button(ui, Rect::new(x, y, 110.0, 26.0), "Original", Action::Release(RelAct::Normalize(false)), !r.preview.normalized, "Hear the original");
            button(ui, Rect::new(x + 116.0, y, 150.0, 26.0), "Normalized (estimate)", Action::Release(RelAct::Normalize(true)), r.preview.normalized, "Hear the loudness-normalized preview");
            button(ui, Rect::new(x + 272.0, y, 110.0, 26.0), "Mono", Action::Release(RelAct::Mono), r.preview.mono, "Mono fold-down check");
            button(ui, Rect::new(x + 388.0, y, 160.0, 26.0), "Small speaker", Action::Release(RelAct::Small), r.preview.small_speaker, "Band-limited small speaker simulation");
            y += 36.0;
            line(ui, x, &mut y, content_w, t, t.text, &format!("Target {:.1} LUFS   True-peak ceiling {:.1} dBTP   A/B: original vs normalized (loudness-matched estimate)", r.preview.target_lufs, r.preview.ceiling_dbtp));
            if let Some(e) = rel::estimate(s) {
                line(ui, x, &mut y, content_w, t, t.text, &e.note);
                line(ui, x, &mut y, content_w, t, t.text_dim, &format!("Original {:.2} LUFS / {:.2} dBTP → after gain {:.2} dB, peak {:.2} dBTP{}", e.integrated_lufs, e.true_peak_db, e.effective_gain_db, e.peak_after_db, if e.ceiling_limited { " (ceiling limited)" } else { "" }));
            } else {
                line(ui, x, &mut y, content_w, t, t.text_dim, "Run Audio analysis first to get the estimated gain adjustment.");
            }
            line(ui, x, &mut y, content_w, t, t.text_dim, &os_release::preview::codec_note("mp3", which("ffmpeg")));
            line(ui, x, &mut y, content_w, t, t.text_dim, "Platform names are estimates from commonly published targets; verify current official documentation. No guarantee of exact platform behavior.");
        }
        RelTab::Deliverables => {
            line(ui, x, &mut y, content_w, t, t.text_dim, "Select deliverables, then render them from the open song with the existing export renderers. Missing media is reported, never faked.");
            let n = os_release::deliverables::DELIVERABLES.len();
            for (i, d) in os_release::deliverables::DELIVERABLES.iter().enumerate() {
                let on = r.selected.iter().any(|x| x == d.id);
                let w = ((content_w - 12.0) / 2.0).max(120.0);
                let col = i % 2;
                let row_y = y + (i / 2) as f32 * 28.0;
                button(ui, Rect::new(x + col as f32 * (w + 12.0), row_y, w, 24.0), &format!("{} {}", if on { "✓" } else { " " }, d.name), Action::Release(RelAct::ToggleDeliverable(i)), on, d.description);
            }
            y += ((n + 1) / 2) as f32 * 28.0 + 2.0;
            let bx = x;
            if button(ui, Rect::new(bx, y, 140.0, 26.0), "Render selected", Action::Release(RelAct::RenderSelected), false, "Render the selected deliverables from the open song") {}
            if button(ui, Rect::new(bx + 146.0, y, 120.0, 26.0), "Cancel render", Action::Release(RelAct::CancelRender), false, "Stop the render queue; the song is not changed") {}
            y += 32.0;
            if r.rendering {
                line(ui, x, &mut y, content_w, t, t.accent, &format!("Rendering... progress {:.0}%  queue {}", r.progress * 100.0, r.queue_len));
            } else {
                line(ui, x, &mut y, content_w, t, t.text_dim, &format!("Selected: {}. Rendered files ready: {}. Filename template: {{artist}} - {{title}} - {{deliverable}}.", r.selected.len(), r.rendered.len()));
            }
            // Track and bus roles: click a track to cycle its role.
            let tracks: Vec<u16> = (1..s.project.mixer.len() as u16).filter(|&t| s.project.channels.iter().any(|c| c.mixer_track == t)).take(8).collect();
            let mut rx = x;
            for t in tracks {
                let role = rel::role_of(s, t);
                let label = format!("{}: {}", s.project.mixer.get(t as usize).and_then(|m| m.name.clone()).filter(|n| !n.trim().is_empty()).or_else(|| s.project.channels.iter().find(|c| c.mixer_track == t).and_then(|c| c.name.clone())).unwrap_or_else(|| format!("Track {t}")), role.label());
                let w = (ui.c.text_width(fnt(11.0), &label) + 18.0).min(200.0);
                if rx + w > x + content_w { rx = x; y += 28.0; }
                button(ui, Rect::new(rx, y, w, 24.0), &label, Action::Release(RelAct::CycleRole(t)), false, "Click to change this track's role");
                rx += w + 4.0;
            }
            if rx > x { y += 30.0; }
            line(ui, x, &mut y, content_w, t, t.text_dim, "Roles: Lead vocal, Background vocals, Ad-libs, Drums, Bass, Instruments, Effects, Other.");
            line(ui, x, &mut y, content_w, t, t.text_dim, "Stems render one file per role group; individual tracks render one file per mixer track. Clean versions are not offered: no user-defined censor regions exist in this build.");
        }
        RelTab::Metadata => {
            if button(ui, Rect::new(x, y, 160.0, 25.0), "Read from project", Action::Release(RelAct::ReadProject), false, "Copy title, artist and genre from the project info") {}
            button(ui, Rect::new(x + 166.0, y, 170.0, 25.0), &format!("Explicit content: {}", if r.metadata.explicit { "Yes" } else { "No" }), Action::Release(RelAct::ToggleExplicit), r.metadata.explicit, "Toggle the explicit content flag");
            y += 30.0;
            let fields = os_release::metadata::FIELDS;
            let per_col = (fields.len() + 1) / 2;
            let col_w = (content_w - 10.0) / 2.0;
            let row_h = 22.0;
            let top = y;
            for (i, (key, label)) in fields.iter().enumerate() {
                let col = i / per_col;
                let row = i % per_col;
                let fx = x + col as f32 * (col_w + 10.0);
                let fy = top + row as f32 * row_h;
                let editing = r.editing.as_ref().is_some_and(|e| e.key == *key);
                let v = r.metadata.get(key);
                let text = if editing {
                    let e = r.editing.as_ref().unwrap();
                    format!("{}: {}|", label, e.field.text)
                } else {
                    format!("{}: {}", label, if v.is_empty() { "—" } else { v })
                };
                let hit = ui.hit(Rect::new(fx, fy, col_w, row_h), Action::Release(RelAct::EditField((*key).to_string())), format!("Edit {label}"));
                if editing {
                    ui.c.fill_rect(Rect::new(fx, fy, col_w, row_h), t.accent.with_alpha(50));
                } else if hit {
                    ui.c.fill_rect(Rect::new(fx, fy, col_w, row_h), t.button_hi.with_alpha(90));
                }
                ui.c.text_clip(fnt(11.0), fx + 3.0, fy + 4.0, col_w - 6.0, if editing { t.glyph } else { t.text }, &text);
            }
            y = top + per_col as f32 * row_h + 6.0;
            let problems = r.metadata.validate();
            line(ui, x, &mut y, content_w, t, if problems.is_empty() { t.text_dim } else { t.accent }, &if problems.is_empty() { "Format validation: OK. Identifiers are never generated automatically.".into() } else { format!("Validation: {}", problems.join("; ")) });
            button(ui, Rect::new(x, y, 90.0, 25.0), "Export JSON", Action::Release(RelAct::ExportMetadata(0)), false, "Write metadata.json");
            button(ui, Rect::new(x + 96.0, y, 90.0, 25.0), "Export CSV", Action::Release(RelAct::ExportMetadata(1)), false, "Write metadata.csv");
            button(ui, Rect::new(x + 192.0, y, 90.0, 25.0), "Export TXT", Action::Release(RelAct::ExportMetadata(2)), false, "Write metadata.txt");
            y += 32.0;
            line(ui, x, &mut y, content_w, t, t.text_dim, "Click a field to edit it: Enter accepts, Escape cancels. Every field is saved with the song and is one undo step. Identifiers are never generated.");
        }
        RelTab::Lyrics => {
            line(ui, x, &mut y, content_w, t, t.text_dim, &format!("{} lines{}  Timing offset {:.2} s  (line/word sync from the karaoke lyrics)", r.lyrics.lines.len(), if r.lyrics.lines.iter().any(|l| l.start.is_some()) { " with timing" } else { ", plain" }, r.lyrics.offset_secs));
            for (i, l) in r.lyrics.lines.iter().take(8).enumerate() {
                let tm = l.start.map(|s| format!("{}s", (s * 100.0).round() / 100.0)).unwrap_or_else(|| "—".into());
                line(ui, x, &mut y, content_w, t, t.text, &format!("{}. [{tm}] {}{}", i + 1, l.text, if l.words.is_empty() { String::new() } else { format!("  ({} word timings)", l.words.len()) }));
            }
            if r.lyrics.lines.len() > 8 { line(ui, x, &mut y, content_w, t, t.text_dim, &format!("… {} more", r.lyrics.lines.len() - 8)); }
            y = panel.bottom() - 88.0;
            button(ui, Rect::new(x, y, 100.0, 25.0), "Validate", Action::Release(RelAct::ValidateLyrics), false, "Check overlaps, invalid durations and missing lyrics");
            let formats = ["TXT", "LRC", "eLRC", "SRT", "VTT", "TTML"];
            for (i, name) in formats.iter().enumerate() {
                button(ui, Rect::new(x + 106.0 + i as f32 * 70.0, y, 64.0, 25.0), name, Action::Release(RelAct::ExportLyrics(i as u8)), false, "Export lyrics in this format");
            }
            y += 32.0;
            line(ui, x, &mut y, content_w, t, t.text_dim, "Supports plain lyrics, line-level and word-level sync, background vocals/vocalists, translations, offset, undo via the project's history.");
            line(ui, x, &mut y, content_w, t, t.text_dim, "TXT, LRC, Enhanced LRC, SRT, WebVTT and TTML import/export. Acceptance by distributors is not guaranteed.");
            line(ui, x, &mut y, content_w, t, t.text_dim, &format!("Last validation: {}", if r.qc.is_empty() { "not run".into() } else { format!("{} notes", r.qc.len()) }));
        }
        RelTab::Artwork => cover(ui, s, Rect::new(x, y, content_w, panel.bottom() - y - 12.0)),
        RelTab::Package => {
            if button(ui, Rect::new(x, y, 170.0, 28.0), "Choose destination...", Action::Release(RelAct::ChoosePackageDir), false, "Pick the folder the release package goes into") {}
            if button(ui, Rect::new(x + 176.0, y, 190.0, 28.0), "Build release package", Action::Release(RelAct::BuildPackage), false, "Write Artist - Title folders from rendered files, checksums, QC report and ZIP") {}
            y += 34.0;
            line(ui, x, &mut y, content_w, t, t.text_dim, &format!("Destination: {}", r.package_parent.as_deref().unwrap_or("(choose a folder)")));
            if r.package_busy {
                line(ui, x, &mut y, content_w, t, t.accent, "Writing the package on a worker thread...");
            }
            y += 4.0;
            if let Some(dir) = &r.package_dir {
                line(ui, x, &mut y, content_w, t, t.text, &format!("Package: {dir}"));
                line(ui, x, &mut y, content_w, t, t.text_dim, "Folders: Masters, Instrumental, Acapella, Performance, Stems, Artwork, Lyrics, Metadata, Reports, Checksums.");
                line(ui, x, &mut y, content_w, t, t.text_dim, "Includes SHA-256 checksums (SHA256SUMS.txt), quality-control report and a ZIP archive beside the folder.");
                y += 4.0;
                ui.c.text(fnt(12.0).bold(), x, y, t.accent, &format!("Quality-control notes ({})", r.qc.len()));
                y += 18.0;
                for q in r.qc.iter().take(8) {
                    line(ui, x, &mut y, content_w, t, t.text_dim, &format!("• {q}"));
                }
                if r.qc.len() > 8 { line(ui, x, &mut y, content_w, t, t.text_dim, &format!("… {} more in Reports/quality-control.txt", r.qc.len() - 8)); }
            } else {
                line(ui, x, &mut y, content_w, t, t.text_dim, "Choose where the package goes, then build it. An existing package folder is never overwritten: a numbered name is used.");
                line(ui, x, &mut y, content_w, t, t.text_dim, "Artist - Title/ with Masters, Instrumental, Acapella, Performance, Stems, Artwork, Lyrics, Metadata, Reports and Checksums.");
                line(ui, x, &mut y, content_w, t, t.text_dim, &format!("Only files rendered from the song by Release go into the package ({} ready). Raw channel samples are never packaged.", r.rendered.len()));
                line(ui, x, &mut y, content_w, t, t.text_dim, "ZIP packaging with SHA-256 checksums and a human-readable QC report, written on a worker thread. Basic lyric video export is not included in this build.");
            }
        }
    }
    let footer = s.message.clone().unwrap_or_else(|| "Release: prepare analysis, preview, metadata, lyrics, artwork and deliverables without leaving AQUILA.".into());
    ui.c.text_clip(fnt(12.0), x, panel.bottom() - 28.0, inner_w, t.glyph, &footer);
}

/// One's own cover as it is going to be, and beside it all the pictures there are.
fn cover(ui: &mut Ui, s: &State, r: Rect) {
    let (t, rel_ui, language) = (ui.t, &s.release, Language::current());
    let side = (r.w * 0.5 - 8.0).min(r.h - 92.0).round();
    let big = Rect::new(r.x, r.y, side, side);
    let now = rel::cover(s);
    // A word that is being written is there as it is written; one that is missing says what belongs there.
    let word = |key: &str, missing: &'static str| match rel_ui.editing.as_ref().filter(|e| e.key == key) {
        Some(e) => (format!("{}|", e.field.text), 1.0),
        None => { let said = rel_ui.metadata.get(key).trim(); if said.is_empty() { (language.text(missing).to_owned(), 0.36) } else { (said.to_owned(), 1.0) } }
    };
    let (title, artist) = (word("title", "Title"), word("artist", "Artist"));
    let scale = ui.c.scale;
    let at = ((big.x * scale).round() as i32, (big.y * scale).round() as i32);
    ui.c.fill_rect(big, t.window_body.shade(-0.35));
    if let Some(cover) = now {
        // The picture is kept, and the words that stand on it until another one is written.
        type Base = ((Option<usize>, usize, u32), tiny_skia::Pixmap);
        type Words = (crate::covers::Look, (String, f32), (String, f32));
        thread_local!(static KEPT: std::cell::RefCell<Option<(Base, Option<(Words, crate::covers::Made)>)>> = const { std::cell::RefCell::new(None) });
        let places = KEPT.with_borrow_mut(|kept| {
            let key = (cover.picture, if cover.picture.is_none() { rel_ui.artwork_bytes.len() } else { 0 }, (side * scale).round() as u32);
            if kept.as_ref().is_none_or(|k| k.0.0 != key) {
                let photo = cover.picture.map_or(rel_ui.artwork_bytes.as_slice(), |k| crate::covers::PHOTOS[k]);
                *kept = crate::covers::square(photo, key.2).map(|px| ((key, px), None));
            }
            let (base, made) = kept.as_mut()?;
            let words = (cover.look, title.clone(), artist.clone());
            if made.as_ref().is_none_or(|m| m.0 != words) {
                *made = Some((words, crate::covers::make(base.1.clone(), (&title.0, title.1), (&artist.0, artist.1), cover.look)));
            }
            let made = &made.as_ref()?.1;
            ui.c.lay(&made.px, at.0, at.1);
            Some((made.title, made.artist))
        });
        for (place, key, hint) in places.into_iter().flat_map(|(a, b)| [(a, "title", "Title"), (b, "artist", "Artist")]) {
            let Some(q) = place else { continue };
            let q = Rect::new(big.x + q.x * side - 7.0, big.y + q.y * side - 4.0, q.w * side + 14.0, q.h * side + 8.0);
            let writing = rel_ui.editing.as_ref().is_some_and(|e| e.key == key);
            if ui.hit(q, Action::Release(RelAct::EditField(key.to_owned())), language.text(hint)) || writing { ui.c.stroke_rrect(q, 5.0, 1.0, Color::rgb(0xffffff).with_alpha(if writing { 190 } else { 90 })); }
        }
    } else {
        ui.c.text_center(fnt(15.0), big, t.text_dim, language.text("Choose a picture"));
    }
    ui.c.stroke_rrect(big, 0.0, 1.0, t.window_border);
    let (gap, high) = (6.0, 26.0);
    let mut y = big.bottom() + 10.0;
    if let Some(cover) = now {
        let w = (side - 3.0 * gap) / 4.0;
        for (k, (look, _, name)) in crate::covers::LOOKS.iter().enumerate() {
            button(ui, Rect::new(big.x + k as f32 * (w + gap), y, w, high), language.text(name), Action::Release(RelAct::CoverLook(*look)), cover.look == *look, language.text("How the words stand"));
        }
        y += high + gap;
        let size = rel::ARTWORK_SIZES[rel_ui.artwork_size_idx.min(rel::ARTWORK_SIZES.len() - 1)];
        let mut x = big.x;
        let mut next = |w: f32| { let q = Rect::new(x, y, w, high); x += w + gap; q };
        button(ui, next(w), &format!("{size} × {size}"), Action::Release(RelAct::CycleArtworkSize), false, language.text("How many pixels it has"));
        button(ui, next(w), "PNG", Action::Release(RelAct::ExportArtwork(0)), false, language.text("Saves the cover as a PNG"));
        button(ui, next(w), "JPEG", Action::Release(RelAct::ExportArtwork(1)), false, language.text("Saves the cover as a JPEG"));
        let (small, q) = (24.0, next(w));
        button(ui, Rect::new(q.x, q.y, small, high), "−", Action::Release(RelAct::ArtworkQuality(-1)), false, language.text("A smaller JPEG"));
        ui.c.text_center(fnt(12.0), q, t.text, &format!("{} %", rel_ui.artwork_quality));
        button(ui, Rect::new(q.right() - small, q.y, small, high), "+", Action::Release(RelAct::ArtworkQuality(1)), false, language.text("A better JPEG"));
        y += high + gap;
        let said = if rel_ui.artwork_busy { Some(language.text("Working...").to_owned()) } else { rel_ui.artwork_exports.last().cloned() };
        if let Some(said) = said { ui.c.text_clip(fnt(11.0), big.x, y, side, t.text_dim, &said); }
    }
    // All of them: one picture, cut into the squares one presses.
    let left = big.right() + 16.0;
    let each = ((r.right() - left - 5.0 * gap) / crate::covers::ROW as f32).min((side - 5.0 * gap) / 6.0);
    let wide = (each * scale).round() as u32;
    thread_local!(static SMALL: std::cell::RefCell<Option<(u32, tiny_skia::Pixmap)>> = const { std::cell::RefCell::new(None) });
    for k in 0..crate::covers::PHOTOS.len() {
        let (col, row) = (k % crate::covers::ROW, k / crate::covers::ROW);
        let q = Rect::new(left + col as f32 * (each + gap), big.y + row as f32 * (each + gap), each, each);
        let hot = ui.hit(q, Action::Release(RelAct::Cover(k)), language.text("This picture"));
        ui.c.push_clip(q);
        SMALL.with_borrow_mut(|kept| {
            if kept.as_ref().is_none_or(|k| k.0 != wide) { *kept = crate::covers::sheet(wide * crate::covers::ROW as u32).map(|px| (wide, px)); }
            if let Some((_, px)) = kept { ui.c.lay(px, (q.x * scale).round() as i32 - (col as u32 * wide) as i32, (q.y * scale).round() as i32 - (row as u32 * wide) as i32); }
        });
        ui.c.pop_clip();
        let on = now.is_some_and(|c| c.picture == Some(k));
        if on || hot { ui.c.stroke_rrect(q.outset(if on { 2.0 } else { 0.0 }), 3.0, if on { 2.0 } else { 1.0 }, if on { t.accent } else { Color::rgb(0xffffff).with_alpha(120) }); }
    }
    let own = Rect::new(left, big.bottom() + 10.0, 6.0 * each + 5.0 * gap, high);
    button(ui, own, language.text("Your own picture..."), Action::Release(RelAct::FindArtwork), now.is_some_and(|c| c.picture.is_none()), language.text("A PNG or a JPEG from this computer"));
    if let Some(a) = rel_ui.artwork.as_ref().filter(|_| now.is_some_and(|c| c.picture.is_none())) {
        let mut y = own.bottom() + gap;
        for w in a.warnings() { line(ui, left, &mut y, own.w, t, t.accent, &w); }
    }
}

fn which(tool: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|paths| std::env::split_paths(&paths).any(|p| p.join(tool).is_file()))
}

trait IfEmpty {
    fn if_empty<'a>(&'a self, fallback: &'a str) -> &'a str;
}
impl IfEmpty for str {
    fn if_empty<'a>(&'a self, fallback: &'a str) -> &'a str {
        if self.trim().is_empty() { fallback } else { self.trim() }
    }
}
