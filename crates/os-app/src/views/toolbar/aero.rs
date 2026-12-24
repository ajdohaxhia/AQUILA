// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! FL Aero artwork in toolbar coordinates. Panel placement and input remain in the host.
use super::{Color, Font, Icon, Rect, Ui};
use os_ui::{
    Canvas,
    aero::{self, ICE, SKY, WHITE},
};

const NAVY: Color = Color::rgb(0x003558);
const TURQUOISE: Color = Color::rgb(0x74ffff);

pub(super) fn globe(c: &mut Canvas, x: f32, y: f32) {
    aero::orb(c, x, y, 12., Color::rgb(0x009dff));
    let land = Color::rgb(0xbaffff);
    // Atlantic view, with the sun reflected over the northern hemisphere.
    let coast = |dx: f32, dy: f32| (x + dx, y + dy);
    for shore in [
        &[
            (-10., -3.),
            (-8., -7.),
            (-4., -9.),
            (-1., -7.),
            (-4., -5.),
            (-4., -3.),
            (-6., -2.),
            (-5., 1.),
            (-8., -1.),
        ]
        .map(|(x, y)| coast(x, y))[..],
        &[
            (-5., 0.),
            (-2., 0.),
            (1., 3.),
            (-2., 6.),
            (-3., 9.),
            (-4., 6.),
            (-4., 4.),
            (-6., 2.),
        ]
        .map(|(x, y)| coast(x, y)),
        &[
            (2., -3.),
            (5., -4.),
            (5., -6.),
            (7., -6.),
            (9., -4.),
            (7., -2.),
            (5., -2.),
            (7., 0.),
            (10., 1.),
            (6., 7.),
            (4., 6.),
            (4., 3.),
            (1., 1.),
            (1., -1.),
            (4., -2.),
        ]
        .map(|(x, y)| coast(x, y)),
    ] {
        c.fill_polygon(shore, land.with_alpha(214));
    }
    c.fill_rect_gradient(
        Rect::new(x - 8., y - 10., 15., 9.),
        WHITE.with_alpha(207),
        WHITE.with_alpha(8),
        4.5,
    );
    c.stroke_circle(x, y, 11.4, 1., WHITE.with_alpha(188));
}

pub(super) fn transport_face(c: &mut Canvas, r: Rect, play: bool, on: bool, hover: bool) {
    if !play {
        let tint = if on {
            SKY
        } else if hover {
            Color::rgb(0x90f4ff)
        } else {
            ICE
        };
        aero::glass(c, r.inset(1.), tint, 10.);
        return;
    }
    let disk = r.inset(0.8);
    let radius = disk.w.min(disk.h) * 0.5;
    let (x, y) = (disk.cx(), disk.cy());
    c.fill_circle(
        x,
        y + 0.9,
        radius + 0.7,
        Color::rgb(0x005888).with_alpha(128),
    );
    let (top, bottom) = if on {
        (0x019749, 0x68ff00)
    } else if hover {
        (0x73c900, 0xf2ff46)
    } else {
        (0x3eaa00, 0xd4ff00)
    };
    let top = aero::tint(c, Color::rgb(top), if hover { 0.03 } else { -0.29 });
    let bottom = aero::tint(c, Color::rgb(bottom), if on { 0.39 } else { 0.24 });
    let rim = aero::tint(c, Color::rgb(0x3a8900), -0.42);
    c.fill_rect_gradient(disk, top, bottom, radius);
    c.stroke_circle(x, y, radius - 0.6, 1.2, rim);
    c.stroke_circle(x, y, radius - 1.6, 0.9, WHITE.with_alpha(155));
    c.fill_rect_gradient(
        Rect::new(x - 12., y - 15., 24., 15.),
        WHITE.with_alpha(230),
        WHITE.with_alpha(0),
        7.,
    );
    c.arc(x, y, radius - 3., 0.4, 0.82, 1.7, WHITE.with_alpha(164));
}

pub(super) fn record(c: &mut Canvas, r: Rect, dot: Color, armed: bool, live: bool, hot: bool) {
    let (x, y) = (r.cx(), r.cy());
    let rim = if armed || live {
        dot
    } else if hot {
        SKY
    } else {
        ICE
    };
    aero::glass(c, r, rim, r.w * 0.5);
    let size = if live {
        12.
    } else if armed {
        11.
    } else {
        9.5
    };
    c.fill_circle(x, y, size + 1., NAVY.with_alpha(154));
    aero::orb(c, x, y, size, if hot { dot.shade(0.14) } else { dot });
    c.arc(x, y, size - 2., 3.8, 1.25, 1.4, WHITE.with_alpha(213));
    if live {
        c.fill_circle(x, y, 4., dot.shade(-0.65));
    }
}

pub(super) fn mode(c: &mut Canvas, r: Rect, active: bool, hot: bool) {
    if active {
        let top = aero::tint(c, Color::rgb(0x9dfa00), 0.24);
        let bottom = aero::tint(c, Color::rgb(0x50ac00), -0.20);
        let rim = aero::tint(c, Color::rgb(0x4c9700), -0.36);
        c.fill_rect_gradient(r, top, bottom, 6.);
        c.stroke_rrect(r.inset(0.5), 6., 1., rim);
        c.stroke_rrect(r.inset(1.3), 5., 0.8, WHITE.with_alpha(178));
    } else if hot {
        c.fill_rrect(r, 6., WHITE.with_alpha(171));
    }
}

pub(super) fn display(c: &mut Canvas, r: Rect) {
    aero::well(c, r);
    c.fill_rect_gradient(
        Rect::new(r.x + 2., r.y + 2., r.w - 4., r.h * 0.46),
        Color::rgb(0x84ebff).with_alpha(71),
        ICE.with_alpha(0),
        4.,
    );
    c.fill_rrect(
        Rect::new(r.x + 4., r.bottom() - 3., r.w - 8., 1.),
        0.5,
        TURQUOISE.with_alpha(85),
    );
}

// A fixed-width digit cell keeps the clock still between ticks. Fit the full
// bar/minute number and mode tag even after very long recordings.
pub(super) fn clock(ui: &mut Ui, r: Rect, label: &str, value: &str) {
    let c = &mut ui.c;
    let mode = Font::new(8);
    let w = c.text_width(mode, label) + 5.;
    let tag = Rect::new(r.right() - w - 2., r.y, w, r.h);
    c.text_center(mode, tag, ICE, label);
    let field = Rect::new(r.x + 4., r.y, tag.x - r.x - 6., r.h);
    let count = value.len() as f32;
    let k = (field.w / ((count - 2.) * 14. + 12.)).min(1.1);
    if k < 0.72 {
        let font = c.fit_font(Font::new(17), value, field.w);
        c.text_center(font, field, TURQUOISE, value);
        return;
    }
    let mut x = field.cx() - ((count - 2.) * 14. + 12.) * k * 0.5;
    let y = field.cy() - 10. * k;
    for digit in value.bytes() {
        if digit == b':' {
            for dy in [6., 14.] {
                c.fill_circle(x + 3. * k, y + dy * k, 1.4 * k, TURQUOISE);
            }
            x += 6. * k;
            continue;
        }
        let bits =
            [0x3f, 0x06, 0x5b, 0x4f, 0x66, 0x6d, 0x7d, 0x07, 0x7f, 0x6f][(digit - b'0') as usize];
        for (i, (ax, ay, bx, by)) in [
            (3., 1., 10., 1.),
            (12., 2.8, 12., 8.3),
            (12., 11.7, 12., 17.2),
            (3., 19., 10., 19.),
            (1., 11.7, 1., 17.2),
            (1., 2.8, 1., 8.3),
            (3., 10., 10., 10.),
        ]
        .into_iter()
        .enumerate()
        {
            if bits & (1 << i) == 0 {
                continue;
            }
            let origin = x + if digit == b'1' { -2. } else { 1.5 } * k;
            let points = [
                (origin + ax * 0.84 * k, y + ay * k),
                (origin + bx * 0.84 * k, y + by * k),
            ];
            c.rounded_polyline(&points, 3.8 * k, TURQUOISE.with_alpha(36));
            c.rounded_polyline(&points, 2.1 * k, TURQUOISE);
        }
        x += 14. * k;
    }
}

/// Use the user's pack, tint or per-icon replacement in preference to factory artwork.
pub(super) fn shortcut(c: &mut Canvas, icon: Icon, r: Rect) -> bool {
    if c.icon_pack() != 0 || c.icon_color().is_some() || c.icon_override(icon as usize) != (0, None)
    {
        return false;
    }
    let (x, y) = (r.cx() - 10., r.cy() - 10.5);
    let box_at = |dx: f32, dy: f32, w: f32, h: f32| Rect::new(x + dx, y + dy, w, h);
    match icon {
        Icon::PianoRoll => {
            let frame = box_at(0., 1., 20., 18.);
            c.fill_rect_gradient(frame, NAVY, Color::rgb(0x567695), 3.);
            for i in 0..5 {
                let key = box_at(1. + i as f32 * 3.65, 3., 3.2, 14.6);
                c.fill_rect_gradient(key, ICE, WHITE, 0.65);
            }
            for i in [1, 2, 4] {
                c.fill_rrect(
                    box_at(i as f32 * 3.65, 2., 2., 9.5),
                    0.6,
                    Color::rgb(0x001631),
                );
            }
        }
        Icon::Browser => {
            c.fill_rrect(box_at(0., 3., 9., 6.), 1.8, Color::rgb(0xc87800));
            c.fill_rrect(box_at(0., 5., 19., 13.), 1.8, Color::rgb(0xe58400));
            c.fill_rrect(box_at(2., 6., 15., 9.), 1., WHITE);
            c.fill_polygon(
                &[
                    (x, y + 18.),
                    (x + 3., y + 8.),
                    (x + 21., y + 8.),
                    (x + 18., y + 18.),
                ],
                Color::rgb(0xaa5b00),
            );
            c.fill_polygon(
                &[
                    (x + 1., y + 17.),
                    (x + 3.8, y + 8.8),
                    (x + 20., y + 8.8),
                    (x + 17.5, y + 17.),
                ],
                Color::rgb(0xffbb00),
            );
            c.fill_polygon(
                &[
                    (x + 3., y + 13.),
                    (x + 4., y + 9.),
                    (x + 20., y + 9.),
                    (x + 18.5, y + 12.),
                ],
                Color::rgb(0xffed67),
            );
        }
        Icon::Mixer => {
            for (dx, dy) in [(3., 5.), (10., 13.), (17., 8.)] {
                c.fill_rrect(box_at(dx - 1., 1., 2., 18.), 1., NAVY);
                let cap = box_at(dx - 3., dy - 2.5, 6., 5.);
                c.fill_rect_gradient(cap, WHITE, SKY, 1.3);
                c.stroke_rrect(cap, 1.3, 1., NAVY);
                c.fill_cell(box_at(dx - 2., dy, 4., 1.), NAVY);
            }
        }
        Icon::Playlist | Icon::ChannelRack => {
            let frame = box_at(0., 1., 20., 18.);
            c.fill_rect_gradient(frame, Color::rgb(0x2d709c), NAVY, 3.);
            for row in 0..3 {
                let dy = 3. + row as f32 * 5.3;
                if icon == Icon::Playlist {
                    c.fill_rrect(box_at(2., dy, 3., 3.), 0.7, WHITE);
                    let width = [9., 6., 11.][row];
                    c.fill_rect_gradient(box_at(7., dy, width, 3.), WHITE, SKY, 1.);
                } else {
                    for col in 0..4 {
                        let tint = if (col + row) % 3 == 0 {
                            aero::lime(c)
                        } else {
                            SKY
                        };
                        c.fill_rect_gradient(
                            box_at(2. + col as f32 * 4.3, dy, 3., 3.),
                            tint.shade(0.5),
                            tint,
                            0.8,
                        );
                    }
                }
            }
        }
        _ => return false,
    }
    true
}
