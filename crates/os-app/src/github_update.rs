// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Whether there is a newer AQUILA. GitHub is asked, and only when somebody clicks Check for updates: never at start, never by
//! itself. Nothing is told about the computer or who sits at it, and nothing is downloaded: the browser does that.

use std::io::Read;
use std::sync::mpsc;
use std::time::Duration;

const LATEST: &str = "https://api.github.com/repos/ajdohaxhia/AQUILA/releases/latest";
/// What the answer may lead to. Anything else in it is not opened.
const OURS: &str = "https://github.com/ajdohaxhia/AQUILA/releases/";
/// More than an answer ever is.
const MOST: u64 = 1 << 20;

/// The end of this system's file, the best first.
const FILES: &[&str] = if cfg!(windows) {
    &["-windows-x86_64-setup.exe", "-windows-x86_64.zip"]
} else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    &["-macos-arm64.zip"]
} else if cfg!(target_os = "macos") {
    &["-macos-x86_64.zip"]
} else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
    &["-linux-arm64.AppImage", "-linux-arm64.tar.gz"]
} else {
    &["-linux-x86_64.AppImage", "-linux-x86_64.tar.gz"]
};

/// Inside a Flatpak the file to install next is a Flatpak again.
const FLATPAK: &[&str] = if cfg!(target_arch = "aarch64") { &["-linux-arm64.flatpak"] } else { &["-linux-x86_64.flatpak"] };

fn files() -> &'static [&'static str] {
    if cfg!(target_os = "linux") && std::path::Path::new("/.flatpak-info").exists() { FLATPAK } else { FILES }
}

/// A release: its version, what it brings and where this system's file is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Release { pub version: String, pub notes: Vec<String>, pub file: String }

#[derive(serde::Deserialize)]
struct Told { tag_name: String, #[serde(default)] body: String, #[serde(default)] html_url: String, #[serde(default)] assets: Vec<Asset> }
#[derive(serde::Deserialize)]
struct Asset { name: String, browser_download_url: String }

/// Asks on a thread of its own.
pub(crate) fn ask() -> mpsc::Receiver<Result<Release, String>> {
    let (told, answer) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = told.send(fetch().and_then(|text| read(&text, files())));
        os_clap::wake();
    });
    answer
}

fn fetch() -> Result<String, String> {
    if cfg!(test) { return Err("no network in tests".into()); }
    let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(10)).timeout(Duration::from_secs(20)).build();
    let answer = agent.get(LATEST).set("User-Agent", "AQUILA").set("Accept", "application/vnd.github+json").call().map_err(|e| match e {
        ureq::Error::Status(403 | 429, _) => "GitHub was asked too often from this connection. Try again in an hour.".to_string(),
        ureq::Error::Status(code, _) => format!("GitHub answered with error {code}."),
        ureq::Error::Transport(_) => "GitHub could not be reached. Is there an internet connection?".to_string(),
    })?;
    let mut text = String::new();
    answer.into_reader().take(MOST).read_to_string(&mut text).map_err(|e| e.to_string())?;
    Ok(text)
}

fn read(text: &str, files: &[&str]) -> Result<Release, String> {
    let told: Told = serde_json::from_str(text).map_err(|_| "GitHub's answer could not be read.".to_string())?;
    let version = told.tag_name.strip_prefix("aquila-v").filter(|v| !numbers(v).is_empty()).ok_or("GitHub's answer could not be read.")?.to_owned();
    let file = files.iter().find_map(|end| told.assets.iter().find(|a| a.name.ends_with(end))).map(|a| a.browser_download_url.clone())
        .filter(|at| at.starts_with(OURS)).or_else(|| Some(told.html_url).filter(|at| at.starts_with(OURS)))
        .unwrap_or_else(|| crate::updates::RELEASES.to_owned());
    // The first sentence of each change says what it is.
    let notes = told.body.lines().filter_map(|line| line.trim().strip_prefix("- "))
        .map(|line| line.split_once(". ").map_or(line, |(first, _)| first).trim_end_matches('.').to_owned()).collect();
    Ok(Release { version, notes, file })
}

/// `2026.12.30.1` as numbers, which compare as versions do; nothing for what is not one.
fn numbers(version: &str) -> Vec<u64> {
    version.split('.').map(|part| part.parse().ok()).collect::<Option<_>>().unwrap_or_default()
}

pub(crate) fn newer(version: &str, than: &str) -> bool { numbers(version) > numbers(than) }

#[cfg(test)]
mod tests {
    use super::*;

    const ANSWER: &str = r#"{"tag_name":"aquila-v2026.12.30.1","html_url":"https://github.com/ajdohaxhia/AQUILA/releases/tag/aquila-v2026.12.30.1",
        "body":"AQUILA 2026.12.30.1, built from 0123.\n\n- Karaoke has an output of its own. Click the microphone.\n- A send before the fader.\n\nMore",
        "assets":[{"name":"AQUILA-2026.12.30.1-windows-x86_64.zip","browser_download_url":"https://github.com/ajdohaxhia/AQUILA/releases/download/w.zip"},
        {"name":"AQUILA-2026.12.30.1-windows-x86_64-setup.exe","browser_download_url":"https://github.com/ajdohaxhia/AQUILA/releases/download/s.exe"},
        {"name":"AQUILA-2026.12.30.1-linux-x86_64.tar.gz","browser_download_url":"https://elsewhere.example/l.tar.gz"}]}"#;

    #[test]
    fn an_answer_names_the_version_its_news_and_this_systems_file() {
        let read = |files: &[&str]| read(ANSWER, files).unwrap();
        let windows = read(&["-windows-x86_64-setup.exe", "-windows-x86_64.zip"]);
        assert_eq!((windows.version.as_str(), windows.file.rsplit('/').next()), ("2026.12.30.1", Some("s.exe")));
        assert_eq!(windows.notes, ["Karaoke has an output of its own", "A send before the fader"]);
        assert!(read(&["-windows-x86_64.zip"]).file.ends_with("w.zip"));
        // A file that is not there, or not ours, leads to the release's own page.
        for files in [["-macos-arm64.zip"], ["-linux-x86_64.tar.gz"]] { assert!(read(&files).file.ends_with("/tag/aquila-v2026.12.30.1"), "{files:?}"); }
        let linux_answer = r#"{"tag_name":"aquila-v2027.1.1.7","html_url":"https://github.com/ajdohaxhia/AQUILA/releases/tag/aquila-v2027.1.1.7",
            "assets":[{"name":"AQUILA-2027.1.1.7-linux-x86_64.tar.gz","browser_download_url":"https://github.com/ajdohaxhia/AQUILA/releases/download/l.tar.gz"},
            {"name":"AQUILA-2027.1.1.7-linux-x86_64.AppImage","browser_download_url":"https://github.com/ajdohaxhia/AQUILA/releases/download/l.AppImage"},
            {"name":"AQUILA-2027.1.1.7-linux-arm64.AppImage","browser_download_url":"https://github.com/ajdohaxhia/AQUILA/releases/download/a.AppImage"}]}"#;
        assert!(super::read(linux_answer, &["-linux-x86_64.AppImage", "-linux-x86_64.tar.gz"]).unwrap().file.ends_with("l.AppImage"));
        assert!(super::read(linux_answer, &["-linux-arm64.AppImage", "-linux-arm64.tar.gz"]).unwrap().file.ends_with("a.AppImage"));
        // A Flatpak takes a Flatpak, and the release's page while there is none.
        assert!(super::read(linux_answer, FLATPAK).unwrap().file.ends_with("/tag/aquila-v2027.1.1.7"));
        let with = linux_answer.replace("l.tar.gz\"}", "l.tar.gz\"},{\"name\":\"AQUILA-2027.1.1.7-linux-x86_64.flatpak\",\"browser_download_url\":\"https://github.com/ajdohaxhia/AQUILA/releases/download/f.flatpak\"},{\"name\":\"AQUILA-2027.1.1.7-linux-arm64.flatpak\",\"browser_download_url\":\"https://github.com/ajdohaxhia/AQUILA/releases/download/g.flatpak\"}");
        assert!(super::read(&with, FLATPAK).unwrap().file.ends_with(if cfg!(target_arch = "aarch64") { "g.flatpak" } else { "f.flatpak" }));
    }

    #[test]
    fn what_is_no_release_of_aquila_is_not_believed() {
        for text in ["", "<html>", "{}", r#"{"tag_name":"v1.0"}"#, r#"{"tag_name":"aquila-vnext"}"#] { assert!(read(text, FILES).is_err(), "{text}"); }
    }

    #[test]
    fn versions_compare_as_numbers() {
        assert!(newer("2026.12.30.1", "2026.12.29.2") && newer("2026.12.29.10", "2026.12.29.9") && newer("2027.1.1.1", "2026.12.31.4"));
        assert!(!newer("2026.12.29.1", "2026.12.29.2") && !newer("2026.12.29.1", "2026.12.29.1"));
    }

    /// Asks GitHub itself.
    #[test]
    #[ignore = "needs the network"]
    fn github_answers() {
        let text = ureq::get(LATEST).set("User-Agent", "AQUILA").call().unwrap().into_string().unwrap();
        let release = read(&text, FILES).unwrap();
        println!("{} {} {:?}", release.version, release.file, release.notes.first());
        assert!(release.file.starts_with(OURS) && !release.notes.is_empty());
    }
}
