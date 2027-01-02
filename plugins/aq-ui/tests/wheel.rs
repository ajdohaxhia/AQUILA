// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Scrolling over a window turns no knob, unless Ctrl (Command on a Mac) is held or its owner wants it so. Alone in its
//! own program, because the preference is one for all windows.

use aq_ui::lemon_small_fx::control_input::{set_wheel_turns, turns};
use aq_ui::AqTarget;
use os_ui::Canvas;

#[test]
fn a_scroll_turns_nothing_by_accident() {
    let b = aq_ui::demo::standard::binding();
    let (w, h) = b.spec.size.dims();
    let mut c = Canvas::new(w as u32, h as u32, 1.0).expect("canvas");
    b.editor.render_view(&mut c, &b.model());
    let (k, knob) = (b.spec.setting_index("drive").unwrap(), AqTarget::Param("drive".into()));
    let now = || b.steps()[k];
    let was = now();
    set_wheel_turns(false);
    turns(false);
    assert!(!b.editor.wheel_target(&knob, 3.0) && now() == was, "it turned by itself");
    turns(true);
    assert!(b.editor.wheel_target(&knob, if was > 0 { -1.0 } else { 1.0 }) && now() != was, "with the key it turns");
    let was = now();
    turns(false);
    set_wheel_turns(true);
    assert!(b.editor.wheel_target(&knob, if was > 0 { -1.0 } else { 1.0 }) && now() != was, "its owner wants it so");
}
