// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Compare ADM structure by local names and identities, not XML serialization.
//! Only the order of PCM bindings and blocks has playback significance.
use super::*;
use std::collections::BTreeMap;

fn bad(message: impl Into<String>) -> Error {
    Error::new(ErrorKind::InvalidData, message.into())
}

#[derive(Default, Debug, PartialEq)]
struct Node {
    name: String,
    attrs: BTreeMap<String, String>,
    text: String,
    children: Vec<Node>,
}

impl Node {
    fn attr(&self, key: &str) -> io::Result<&str> {
        self.attrs.get(key).map(String::as_str).ok_or_else(|| bad(format!("{}: missing {key}", self.name)))
    }
    fn children(&self, name: &'static str) -> impl Iterator<Item = &Node> {
        self.children.iter().filter(move |n| n.name == name)
    }
    fn key(&self) -> (&str, Option<&String>) {
        let id = self
            .attrs
            .iter()
            .find(|(k, _)| k.ends_with("ID") || matches!(k.as_str(), "UID" | "coordinate"))
            .map(|(_, v)| v);
        (&self.name, id)
    }
    fn normalize(&mut self) -> io::Result<()> {
        self.children.sort_by(|a, b| a.key().cmp(&b.key()));
        self.text = self.text.trim().to_owned();
        if matches!(self.name.as_str(), "width" | "depth" | "height" | "position" | "cartesian" | "jumpPosition") {
            self.text = number(&self.text)?.to_string();
        }
        for (key, value) in &mut self.attrs {
            match key.as_str() {
                "rtime" | "duration" | "start" | "end" => *value = clock(value)?.to_string(),
                "interpolationLength" => *value = number(value)?.to_string(),
                _ => {}
            }
        }
        Ok(())
    }
}

fn number(value: &str) -> io::Result<f64> {
    value.trim().parse::<f64>().ok().filter(|v| v.is_finite()).ok_or_else(|| bad("Invalid ADM number"))
}

fn clock(value: &str) -> io::Result<u64> {
    let mut fields = value.split(':');
    let mut next = || fields.next().ok_or_else(invalid);
    let h = next()?.parse::<u32>().map_err(|_| invalid())?;
    let m = next()?.parse::<u32>().map_err(|_| invalid())?;
    let s = number(next()?)?;
    if fields.next().is_some() || h >= 100 || m >= 60 || !(0.0..60.).contains(&s) {
        return Err(bad("Invalid ADM time"));
    }
    Ok((u64::from(h) * 3600 + u64::from(m) * 60) * 1_000_000 + (s * 1e6).round() as u64)
}

fn tree(bytes: &[u8]) -> io::Result<Node> {
    let mut reader = Reader::from_reader(bytes);
    reader.config_mut().expand_empty_elements = true;
    let mut stack = vec![Node::default()];
    let mut remaining = 1_000_000usize;
    loop {
        match reader.read_event().map_err(|e| bad(format!("ADM XML: {e}")))? {
            Event::Start(e) => {
                if stack.len() > 32 || remaining == 0 {
                    return Err(bad("ADM XML structure too large"));
                }
                remaining -= 1;
                let name = std::str::from_utf8(e.local_name().as_ref()).map_err(|_| invalid())?.to_owned();
                let mut node = Node { name, ..Node::default() };
                for a in e.attributes() {
                    let a = a.map_err(|_| invalid())?;
                    let key = std::str::from_utf8(a.key.as_ref()).map_err(|_| invalid())?;
                    if key == "xmlns"
                        || key.starts_with("xmlns:")
                        || key.ends_with("Name")
                        || key.ends_with("schemaLocation")
                    {
                        continue;
                    }
                    let value = std::str::from_utf8(&a.value).map_err(|_| invalid())?;
                    if node.attrs.insert(key.to_owned(), value.to_owned()).is_some() {
                        return Err(invalid());
                    }
                }
                stack.push(node);
            }
            Event::Text(t) => stack
                .last_mut()
                .ok_or_else(invalid)?
                .text
                .push_str(std::str::from_utf8(t.as_ref()).map_err(|_| invalid())?),
            Event::CData(t) => stack
                .last_mut()
                .ok_or_else(invalid)?
                .text
                .push_str(std::str::from_utf8(t.as_ref()).map_err(|_| invalid())?),
            Event::End(_) => {
                let mut node = stack.pop().ok_or_else(invalid)?;
                node.normalize()?;
                stack.last_mut().ok_or_else(invalid)?.children.push(node);
            }
            Event::Eof => break,
            Event::Decl(_) | Event::Comment(_) | Event::PI(_) => {}
            _ => return Err(bad("Unsupported XML declaration or entity in ADM")),
        }
    }
    if stack.len() != 1 || stack[0].children.len() != 1 || !stack[0].text.trim().is_empty() {
        return Err(bad("Incomplete ADM XML"));
    }
    stack.pop().and_then(|mut n| n.children.pop()).ok_or_else(invalid)
}

fn matches_template(node: &Node, expected: &Node) -> io::Result<()> {
    if node.name != expected.name
        || node.text != expected.text
        || node.attrs != expected.attrs
        || node.children.len() != expected.children.len()
    {
        return Err(bad(format!("Unsupported ADM element or inconsistent value: {} {:?}", node.name, node.key().1)));
    }
    for (a, b) in node.children.iter().zip(&expected.children) {
        matches_template(a, b)?;
    }
    Ok(())
}

pub(super) fn decode(xml: &[u8], chna: &[u8], frames: u64) -> io::Result<Scene> {
    let root = tree(xml)?;
    let mut format = &root;
    for name in ["coreMetadata", "format", "audioFormatExtended"] {
        format = format.children(name).next().ok_or_else(|| bad(format!("Missing {name}")))?;
    }
    let mut count = 0;
    let mut objects = vec![];
    for channel in format.children("audioChannelFormat") {
        match channel.attr("typeLabel")? {
            "0001" => count += 1,
            "0003" => {
                if objects.len() >= 118 {
                    return Err(bad("More than 118 mono objects"));
                }
                let mut object = Object { points: vec![], size: 0., mode: BinauralMode::Off };
                for block in channel.children("audioBlockFormat") {
                    let seconds = block.attr("rtime")?.parse::<u64>().map_err(|_| invalid())? as f64 / 1e6;
                    let mut position = Position::default();
                    for p in block.children("position") {
                        let v = number(&p.text)? as f32;
                        match p.attr("coordinate")? {
                            "X" => position.x = v,
                            "Y" => position.y = v,
                            "Z" => position.z = v,
                            _ => return Err(bad("Expected Cartesian X Y Z")),
                        }
                    }
                    if let Some(width) = block.children("width").next() {
                        object.size = number(&width.text)? as f32
                    }
                    object.points.push(Point { seconds, position });
                }
                object.validate().map_err(bad)?;
                objects.push(object);
            }
            other => return Err(bad(format!("Unsupported ADM channel type {other}"))),
        }
    }
    let bed = match count {
        2 => Layout::Stereo,
        6 => Layout::FiveOne,
        8 => Layout::SevenOne,
        10 => Layout::SevenOneTwo,
        _ => return Err(bad(format!("Unsupported bed with {count} channels"))),
    };
    let scene = Scene { bed, objects };
    let (expected, bindings) = scene.metadata(frames)?;
    if bindings.len() != chna.len() || bindings[..4] != chna[..4] {
        return Err(bad("ADM track count differs from chna"));
    }
    let mut seen = [false; 129];
    for record in chna[4..].chunks_exact(40) {
        let index = usize::from(u16::from_le_bytes([record[0], record[1]]));
        if index == 0
            || index > 128
            || std::mem::replace(&mut seen[index], true)
            || bindings.get(4 + (index - 1) * 40..4 + index * 40) != Some(record)
        {
            return Err(bad("Inconsistent chna track binding"));
        }
    }
    matches_template(&root, &tree(expected.as_bytes())?)?;
    Ok(scene)
}
