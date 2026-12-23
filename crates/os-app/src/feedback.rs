<<<<<<< HEAD
// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Explicit user-initiated report: a new AQUILA issue on GitHub, prefilled with diagnostics the user reviews before
//! submitting. Nothing is sent until they submit it.
pub const URL:&str="https://github.com/ajdohaxhia/AQUILA/issues/new";
pub fn address()->String {
    let a=crate::audio_cfg::AudioCfg::current();
    let text=format!("AQUILA build: {}\nOS: {} ({})\nConfigured audio backend: {}\nConfigured device: {}\nConfigured sample rate: {}\nConfigured buffer: {}\nMode: {}\nOS version (please add): \nAffected plugin and version (if relevant): ",crate::updates::VERSION,std::env::consts::OS,std::env::consts::ARCH,if a.asio{"ASIO"}else{std::env::consts::OS},a.device.as_deref().unwrap_or("System default"),a.rate.map_or("Device default".into(),|n|n.to_string()),a.buffer.map_or("Device default".into(),|n|if n==0{"Smallest supported".into()}else{n.to_string()}),if a.exclusive{"Exclusive"}else{"Shared / driver default"});
    let encoded:String=text.bytes().map(|b|format!("%{b:02X}")).collect();
    format!("{URL}?body={encoded}")
}
pub fn open()->Result<(),String>{crate::donate::open_url(&address())}
#[cfg(test)]mod tests{
    #[test]fn feedback_diagnostics_are_reviewable_fragment_and_button_is_visible(){
        let address=super::address();assert!(address.starts_with(super::URL));assert!(address.contains("?body="));assert!(!address.contains("michaellanemusic"));
        let mut app=crate::app::App::new(None);
        for width in [1024,1280,1920]{let mut canvas=os_ui::Canvas::new(width,900,1.).unwrap();app.paint(&mut canvas,None);let button=app.hits.iter().find(|h|h.action==crate::app::Action::ReportBug).expect("Visible report button");assert!(button.rect.x>=0.&&button.rect.right()<width as f32);for h in &app.hits{if matches!(h.action,crate::app::Action::Updates|crate::app::Action::Donate){assert!(button.rect.intersect(&h.rect).is_empty(),"toolbar panels must not overlap across either row");}}}
    }
||||||| 1e1823b5
//! User-initiated link to the ML Studio Discord community.
pub const URL: &str = "https://discord.gg/CDYs4rQEk";
pub fn address() -> String { URL.into() }
pub fn open()->Result<(),String>{crate::donate::open_url(&address())}
#[cfg(test)]mod tests{
    #[test]fn feedback_opens_discord_and_button_is_visible(){
        let address=super::address();assert!(address.starts_with(super::URL));assert!(!address.contains('?'));assert_eq!(address, "https://discord.gg/CDYs4rQEk");
        let mut app=crate::app::App::new(None);
        for width in [1024,1280,1920]{let mut canvas=os_ui::Canvas::new(width,900,1.).unwrap();app.paint(&mut canvas,None);let button=app.hits.iter().find(|h|h.action==crate::app::Action::ReportBug).expect("Visible report button");assert!(button.rect.x>=0.&&button.rect.right()<width as f32);for h in &app.hits{if matches!(h.action,crate::app::Action::Updates|crate::app::Action::Donate){assert!(button.rect.intersect(&h.rect).is_empty(),"toolbar panels must not overlap across either row");}}}
    }
=======
//! User-requested copy of the build and platform details in About.
pub const COPY_DETAILS: &str = "Copy build and system details";
pub const COPY_DETAILS_VISIBILITY: &str = "visible_about-copy-system-details";

pub fn copy_details() -> bool {
    let details = format!(
        "ML Studio version {} (build {})\nPlatform: {} ({})",
        crate::updates::display_version(),
        crate::updates::VERSION,
        std::env::consts::OS,
        std::env::consts::ARCH,
    );
    crate::dialog::text::clipboard_set(&details)
>>>>>>> ml-new
}
