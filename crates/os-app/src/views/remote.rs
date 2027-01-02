// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The AQUILA Remote desktop panel: switch, network interface, address, pairing code and devices with permissions.
// spec: ui/remote.md

use os_ui::{Color, Rect};

use super::FrameInfo;
use crate::app::{Action, State, Ui};
use crate::remote_web::{self as rm, WebAct};
use crate::views::fnt;

const PANEL_W: f32 = 760.0;
const PANEL_H: f32 = 600.0;

fn button(ui: &mut Ui, r: Rect, label: &str, action: Action, on: bool, hint: &str) -> bool {
    let t = ui.t;
    let hot = ui.hit(r, action, hint.to_string());
    let face = if on { t.accent } else if hot { t.button_hi } else { t.button };
    ui.c.fill_rrect(r, 5.0, face);
    let ink = if on { t.glyph } else { t.text };
    ui.c.text_center(fnt(12.0), r, ink, label);
    hot
}

pub fn paint(ui: &mut Ui, s: &State, _f: &FrameInfo) {
    let r = &s.remote;
    if !r.open {
        return;
    }
    let t = ui.t;
    let (w, h) = ui.c.size();
    let shade = Rect::new(0.0, 0.0, w, h);
    ui.hit(shade, Action::RemoteX(WebAct::Close), "");
    ui.c.fill_rect(shade, Color::rgb(0).with_alpha(120));
    let panel = Rect::new(
        ((w - PANEL_W) / 2.0).max(8.0).round(),
        ((h - PANEL_H) / 2.0).max(8.0).round(),
        PANEL_W.min(w - 16.0),
        PANEL_H.min(h - 16.0),
    );
    super::sheet(ui, panel);
    ui.hit(panel, Action::Swallow, "");
    let x = panel.x + 20.0;
    let inner_w = panel.w - 40.0;
    let mut y = panel.y + 14.0;

    ui.c.text(fnt(17.0).bold(), x, y, t.text, "Remote");
    let close = Rect::new(panel.right() - 34.0, y - 2.0, 22.0, 22.0);
    button(ui, close, "×", Action::RemoteX(WebAct::Close), false, "Close");
    y += 28.0;

    let on = r.server.is_some();
    button(ui, Rect::new(x, y, 150.0, 26.0), if on { "Remote: on" } else { "Remote: off" }, Action::RemoteX(WebAct::Toggle), on, "Let a phone or tablet on this local network control AQUILA (off by default)");
    if on {
        ui.c.fill_circle(x + 164.0, y + 13.0, 4.0, t.record);
    }
    let status = if on {
        format!("Listening only on the local network at {}. Trusted-LAN HTTP: do not expose this port to the internet.", rm::address(s))
    } else {
        "Off by default. Turn on to choose the local interface and show the pairing code.".to_string()
    };
    ui.c.text_clip(fnt(12.0), x + (if on { 178.0 } else { 162.0 }), y + 5.0, inner_w - 180.0, t.text_dim, &status);
    y += 36.0;

    // Network interfaces.
    ui.c.text(fnt(12.0), x, y + 6.0, t.text_dim, "Interface");
    let mut ix = x + 70.0;
    if r.interfaces.is_empty() {
        ui.c.text_clip(fnt(12.0), ix, y + 6.0, inner_w - 70.0, t.text_dim, "No network interface found");
    } else {
        for (i, name) in r.interfaces.iter().take(4).enumerate() {
            let w = (ui.c.text_width(fnt(12.0), name) + 22.0).max(80.0);
            button(ui, Rect::new(ix, y, w, 24.0), name, Action::RemoteX(WebAct::Interface(i)), r.selected == i, "The local network interface Remote listens on");
            ix += w + 6.0;
        }
    }
    y += 34.0;

    // Pairing code, address and QR code.
    let card = Rect::new(x, y, inner_w, 156.0);
    ui.c.fill_rect(card, t.window_body.shade(-0.22));
    ui.c.stroke_rrect(card, 0.0, 1.0, t.window_border);
    let text_w = inner_w - 172.0;
    ui.c.text(fnt(12.0), card.x + 14.0, card.y + 10.0, t.text_dim, "Open this address on the phone or tablet, or scan the QR code");
    ui.c.text_clip(fnt(16.0).bold(), card.x + 14.0, card.y + 30.0, text_w, t.text, &rm::address(s));
    if let Some(server) = &r.server {
        let code = server.pairing_code();
        let secs = os_remote::pair_seconds_left(server);
        ui.c.text(fnt(12.0), card.x + 14.0, card.y + 56.0, t.text_dim, "Pairing code (one use)");
        ui.c.text(fnt(28.0).bold(), card.x + 14.0, card.y + 72.0, t.accent, &code);
        ui.c.text_clip(fnt(12.0), card.x + 144.0, card.y + 82.0, text_w - 130.0, t.text_dim, &format!("valid for {}:{:02} · enter this code in the page", secs / 60, secs % 60));
        if let Some(qr) = os_remote::qr::encode(&rm::address(s)) {
            let box_side = 120.0;
            let bx = card.right() - box_side - 10.0;
            let by = card.y + 12.0;
            ui.c.fill_rect(Rect::new(bx, by, box_side, box_side), Color::rgb(0xffffff));
            let quiet = 4usize;
            let total = qr.size + quiet * 2;
            let cell = (box_side / total as f32).floor().max(1.0);
            let off = ((box_side - cell * total as f32) / 2.0).floor();
            for py in 0..qr.size {
                for px in 0..qr.size {
                    if qr.dark(px, py) {
                        let rx = bx + off + (px + quiet) as f32 * cell;
                        let ry = by + off + (py + quiet) as f32 * cell;
                        ui.c.fill_rect(Rect::new(rx, ry, cell.ceil(), cell.ceil()), Color::rgb(0x000000));
                    }
                }
            }
            ui.c.text_center(fnt(10.0), Rect::new(bx, by + box_side + 3.0, box_side, 14.0), t.text_dim, "Scan to open Remote");
        }
        button(ui, Rect::new(card.x + 14.0, card.y + 114.0, 112.0, 24.0), "New code", Action::RemoteX(WebAct::Regenerate), false, "Regenerate the pairing code; the old code stops working");
        button(ui, Rect::new(card.x + 134.0, card.y + 114.0, 110.0, 24.0), "Revoke all", Action::RemoteX(WebAct::RevokeAll), false, "Disconnect every remote device and make a new code");
    } else {
        ui.c.text_clip(fnt(13.0), card.x + 14.0, card.y + 60.0, text_w, t.text_dim, "Turn Remote on to get an address, a QR code and a one-use pairing code for your phone, tablet or another computer.");
    }
    y += 166.0;

    // Devices waiting for the owner's confirmation.
    if !r.pending.is_empty() {
        ui.c.text(fnt(13.0).bold(), x, y, t.accent, &format!("Waiting for confirmation ({})", r.pending.len()));
        y += 22.0;
        for (i, p) in r.pending.iter().enumerate().take(3) {
            let row = Rect::new(x, y, inner_w, 42.0);
            ui.c.fill_rect(row, t.window_body.shade(-0.18));
            ui.c.stroke_rrect(row, 0.0, 1.0, t.window_border);
            ui.c.text_clip(fnt(13.0).bold(), row.x + 10.0, row.y + 5.0, 220.0, t.text, &p.name);
            ui.c.text_clip(fnt(11.0), row.x + 10.0, row.y + 23.0, 280.0, t.text_dim, "entered the pairing code; no session yet");
            button(ui, Rect::new(row.right() - 196.0, row.y + 9.0, 96.0, 24.0), "Confirm", Action::RemoteX(WebAct::ConfirmPending(i)), false, "Confirm this device: transport and lyrics only until you allow more");
            button(ui, Rect::new(row.right() - 94.0, row.y + 9.0, 84.0, 24.0), "Deny", Action::RemoteX(WebAct::DenyPending(i)), false, "Refuse this device");
            y += 48.0;
        }
    }

    // Connected devices and permissions.
    ui.c.text(fnt(13.0).bold(), x, y, t.text, &format!("Connected devices ({})", r.devices.len()));
    y += 22.0;
    if r.devices.is_empty() {
        ui.c.text_clip(fnt(12.0), x, y, inner_w, t.text_dim, "No device is paired. Pairing needs the one-time code shown above.");
        y += 30.0;
    } else {
        for (i, d) in r.devices.iter().enumerate().take(5) {
            let row = Rect::new(x, y, inner_w, 54.0);
            ui.c.fill_rect(row, t.window_body.shade(-0.18));
            ui.c.stroke_rrect(row, 0.0, 1.0, t.window_border);
            ui.c.text_clip(fnt(13.0).bold(), row.x + 10.0, row.y + 8.0, 160.0, t.text, &d.name);
            let online = d.last_seen.elapsed().as_secs() < 15;
            ui.c.text(fnt(11.0), row.x + 10.0, row.y + 28.0, if online { t.accent } else { t.text_dim }, if online { "Connected" } else { "Idle" });
            let mut px = row.x + 178.0;
            for (pi, perm) in os_remote::ALL_PERMISSIONS.iter().enumerate() {
                let has = d.permissions.iter().any(|p| p == perm);
                let label = match *perm {
                    "transport" => "Transport",
                    "record" => "Record",
                    "mixer" => "Mixer",
                    "vocals" => "Vocals",
                    "listen" => "Listen",
                    _ => "Lyrics",
                };
                let w = (ui.c.text_width(fnt(11.0), label) + 16.0).max(54.0);
                button(ui, Rect::new(px, row.y + 14.0, w, 24.0), label, Action::RemoteX(WebAct::Permission(i, pi)), has, "Allow this device to use this part of AQUILA");
                px += w + 4.0;
            }
            let dc = Rect::new(row.right() - 86.0, row.y + 14.0, 76.0, 24.0);
            button(ui, dc, "Disconnect", Action::RemoteX(WebAct::Disconnect(i)), false, "End this device's session");
            y += 60.0;
        }
        if r.devices.len() > 5 {
            ui.c.text(fnt(11.0), x, y, t.text_dim, &format!("and {} more", r.devices.len() - 5));
            y += 18.0;
        }
    }

    let err = r.error.clone().or_else(|| s.message.clone());
    if let Some(msg) = err {
        ui.c.text_clip(fnt(12.0), x, panel.bottom() - 32.0, inner_w, if r.error.is_some() { t.record } else { t.glyph }, &msg);
    } else {
        ui.c.text_clip(fnt(11.0), x, panel.bottom() - 30.0, inner_w, t.text_dim, "Scanned pages are served from inside AQUILA itself. No files, shell, plugins or operating-system control are exposed.");
    }
}
