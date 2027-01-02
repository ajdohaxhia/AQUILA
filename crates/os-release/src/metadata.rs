// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Release metadata: editable project/track fields, format validation and JSON / CSV / text export. Identifiers are
//! never invented: empty fields stay empty and validation only checks the shape of values the user typed.

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Metadata {
    pub artist: String,
    pub featuring: String,
    pub title: String,
    pub release_title: String,
    pub version: String,
    pub songwriters: String,
    pub composers: String,
    pub producers: String,
    pub mixing_engineer: String,
    pub mastering_engineer: String,
    pub label: String,
    pub copyright: String,
    pub phonographic_copyright: String,
    pub isrc: String,
    pub upc_ean: String,
    pub release_date: String,
    pub genre: String,
    pub language: String,
    pub explicit: bool,
    pub bpm: String,
    pub musical_key: String,
    pub credits: String,
    pub royalty_splits: String,
    /// Which picture is its cover and how the words stand on it, as the program's `covers` writes it: nothing that is exported.
    pub cover: String,
}

pub const FIELDS: &[(&str, &str)] = &[
    ("artist", "Artist name"),
    ("featuring", "Featuring artists"),
    ("title", "Song title"),
    ("release_title", "Release title"),
    ("version", "Version"),
    ("songwriters", "Songwriters"),
    ("composers", "Composers"),
    ("producers", "Producers"),
    ("mixing_engineer", "Mixing engineer"),
    ("mastering_engineer", "Mastering engineer"),
    ("label", "Record label"),
    ("copyright", "Copyright"),
    ("phonographic_copyright", "Phonographic copyright"),
    ("isrc", "ISRC"),
    ("upc_ean", "UPC/EAN"),
    ("release_date", "Release date"),
    ("genre", "Genre"),
    ("language", "Language"),
    ("bpm", "BPM"),
    ("musical_key", "Musical key"),
    ("credits", "Credits"),
    ("royalty_splits", "Royalty split notes"),
];

impl Metadata {
    pub fn get(&self, key: &str) -> &str {
        match key {
            "artist" => &self.artist,
            "featuring" => &self.featuring,
            "title" => &self.title,
            "release_title" => &self.release_title,
            "version" => &self.version,
            "songwriters" => &self.songwriters,
            "composers" => &self.composers,
            "producers" => &self.producers,
            "mixing_engineer" => &self.mixing_engineer,
            "mastering_engineer" => &self.mastering_engineer,
            "label" => &self.label,
            "copyright" => &self.copyright,
            "phonographic_copyright" => &self.phonographic_copyright,
            "isrc" => &self.isrc,
            "upc_ean" => &self.upc_ean,
            "release_date" => &self.release_date,
            "genre" => &self.genre,
            "language" => &self.language,
            "bpm" => &self.bpm,
            "musical_key" => &self.musical_key,
            "credits" => &self.credits,
            "royalty_splits" => &self.royalty_splits,
            _ => "",
        }
    }

    pub fn set(&mut self, key: &str, value: &str) {
        let v = value.trim().to_owned();
        match key {
            "artist" => self.artist = v,
            "featuring" => self.featuring = v,
            "title" => self.title = v,
            "release_title" => self.release_title = v,
            "version" => self.version = v,
            "songwriters" => self.songwriters = v,
            "composers" => self.composers = v,
            "producers" => self.producers = v,
            "mixing_engineer" => self.mixing_engineer = v,
            "mastering_engineer" => self.mastering_engineer = v,
            "label" => self.label = v,
            "copyright" => self.copyright = v,
            "phonographic_copyright" => self.phonographic_copyright = v,
            "isrc" => self.isrc = v.to_ascii_uppercase(),
            "upc_ean" => self.upc_ean = v,
            "release_date" => self.release_date = v,
            "genre" => self.genre = v,
            "language" => self.language = v,
            "bpm" => self.bpm = v,
            "musical_key" => self.musical_key = v,
            "credits" => self.credits = v,
            "royalty_splits" => self.royalty_splits = v,
            _ => {}
        }
    }

    /// Shape validation. Empty optional fields are allowed; typed identifiers are checked strictly.
    pub fn validate(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.title.trim().is_empty() {
            out.push("Song title is missing".into());
        }
        if self.artist.trim().is_empty() {
            out.push("Artist name is missing".into());
        }
        let isrc = self.isrc.trim();
        if !isrc.is_empty() && !valid_isrc(isrc) {
            out.push(format!("ISRC \"{isrc}\" should be 2 country letters + 3 registrant characters + 5 digits (e.g. CC-XXX-YY-NNNNN)"));
        }
        let upc = self.upc_ean.trim();
        if !upc.is_empty() && !valid_upc_ean(upc) {
            out.push(format!("UPC/EAN \"{upc}\" should be 12 or 13 digits with a valid check digit"));
        }
        if !self.bpm.trim().is_empty() {
            match self.bpm.trim().parse::<f64>() {
                Ok(b) if (20.0..=999.0).contains(&b) => {}
                _ => out.push(format!("BPM \"{}\" should be a number between 20 and 999", self.bpm.trim())),
            }
        }
        if !self.release_date.trim().is_empty() && !valid_date(self.release_date.trim()) {
            out.push(format!("Release date \"{}\" should be YYYY-MM-DD or YYYY", self.release_date.trim()));
        }
        out
    }

    /// JSON kept in the project file with the song.
    pub fn to_store(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".into())
    }

    /// Reads metadata stored by [`Metadata::to_store`]; `None` for missing or broken data.
    pub fn from_store(text: &str) -> Option<Metadata> {
        serde_json::from_str::<Metadata>(text).ok()
    }

    pub fn to_json(&self) -> String {
        let mut out = String::from("{\n");
        let mut first = true;
        for (key, _) in FIELDS {
            if !first { out.push_str(",\n"); }
            first = false;
            out.push_str(&format!("  \"{key}\": {}", json_string(self.get(key))));
        }
        out.push_str(",\n  \"explicit\": ");
        out.push_str(if self.explicit { "true" } else { "false" });
        out.push_str("\n}\n");
        out
    }

    pub fn to_csv(&self) -> String {
        let mut out = String::from("field,value\n");
        for (key, _) in FIELDS {
            out.push_str(&format!("{key},{}\n", csv_field(self.get(key))));
        }
        out.push_str(&format!("explicit,{}\n", self.explicit));
        out
    }

    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for (key, label) in FIELDS {
            let v = self.get(key).trim();
            if !v.is_empty() {
                out.push_str(&format!("{label}: {v}\n"));
            }
        }
        out.push_str(&format!("Explicit content: {}\n", if self.explicit { "Yes" } else { "No" }));
        out
    }
}

fn json_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn csv_field(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_owned()
    }
}

pub fn valid_isrc(s: &str) -> bool {
    let clean: String = s.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_uppercase();
    if clean.len() != 12 {
        return false;
    }
    let b = clean.as_bytes();
    b[0..2].iter().all(u8::is_ascii_alphabetic) && b[2..5].iter().all(|c| c.is_ascii_alphanumeric() || *c == b'-') && b[5..12].iter().all(|c| c.is_ascii_alphanumeric())
}

pub fn valid_upc_ean(s: &str) -> bool {
    let digits: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() != 12 && digits.len() != 13 {
        return false;
    }
    let nums: Vec<u32> = digits.chars().filter_map(|c| c.to_digit(10)).collect();
    let check = nums[nums.len() - 1];
    let mut sum = 0u32;
    for (i, d) in nums[..nums.len() - 1].iter().rev().enumerate() {
        sum += d * if i % 2 == 0 { 3 } else { 1 };
    }
    let expect = (10 - (sum % 10)) % 10;
    expect == check
}

pub fn valid_date(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    let num = |x: &str, lo: u32, hi: u32| x.len() == 2 && x.chars().all(|c| c.is_ascii_digit()) && x.parse::<u32>().map_or(false, |v| (lo..=hi).contains(&v));
    match parts.as_slice() {
        [y] => y.len() == 4 && y.chars().all(|c| c.is_ascii_digit()),
        [y, m, d] => y.len() == 4 && y.chars().all(|c| c.is_ascii_digit()) && num(m, 1, 12) && num(d, 1, 31),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validation_checks_identifier_shapes_without_inventing_values() {
        let mut m = Metadata::default();
        assert!(m.validate().iter().any(|s| s.contains("title")));
        m.title = "Song".into();
        m.artist = "Artist".into();
        assert!(m.validate().is_empty());
        m.isrc = "USRC17607839".into();
        assert!(m.validate().is_empty(), "{:?}", m.validate());
        m.isrc = "123".into();
        assert!(m.validate().iter().any(|s| s.contains("ISRC")));
        // EAN-13 sample with valid check digit.
        m.isrc.clear();
        m.upc_ean = "4006381333931".into();
        assert!(m.validate().is_empty(), "{:?}", m.validate());
        m.upc_ean = "4006381333932".into();
        assert!(m.validate().iter().any(|s| s.contains("UPC/EAN")));
        m.upc_ean.clear();
        m.bpm = "120".into();
        assert!(m.validate().is_empty());
        m.bpm = "fast".into();
        assert!(m.validate().iter().any(|s| s.contains("BPM")));
        m.bpm.clear();
        m.release_date = "2026-12-27".into();
        assert!(m.validate().is_empty());
        m.release_date = "27/12/2026".into();
        assert!(m.validate().iter().any(|s| s.contains("date")));
        assert!(!valid_isrc(""));
        assert!(!valid_upc_ean("123"));
    }

    #[test]
    fn stored_metadata_round_trips_every_field() {
        let mut m = Metadata::default();
        for (i, (key, _)) in FIELDS.iter().enumerate() {
            m.set(key, &format!("value {i} for {key}"));
        }
        m.explicit = true;
        let back = Metadata::from_store(&m.to_store()).unwrap();
        assert_eq!(back, m);
        assert!(Metadata::from_store("not json").is_none());
    }

    #[test]
    fn exports_are_escaped_and_complete() {
        let mut m = Metadata::default();
        m.set("artist", "A, \"B\"");
        m.set("title", "Line\nBreak");
        m.set("isrc", "us-rc1-76-07839");
        assert_eq!(m.isrc, "US-RC1-76-07839");
        let json = m.to_json();
        assert!(json.contains("\\\"B\\\""));
        assert!(json.contains("Line\\nBreak"));
        assert!(!json.contains("\"credits\": null"));
        let csv = m.to_csv();
        assert!(csv.contains("\"A, \"\"B\"\"\""));
        assert!(csv.contains("field,value"));
        let text = m.to_text();
        assert!(text.contains("Song title: Line"));
        assert!(text.contains("Explicit content: No"));
    }
}
