// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Single-bed ADM BWF subset. Only metadata occupies memory during streaming.
use crate::{
    layout::Layout,
    place::{Object, Position, Point, BinauralMode},
    bw64,
};
use std::io::{self, Write, Seek, Read, Error, ErrorKind};
use quick_xml::{Reader, events::Event};

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    #[test]
    fn supported_beds_and_object_limit() -> io::Result<()> {
        for bed in [Layout::Stereo, Layout::FiveOne, Layout::SevenOne, Layout::SevenOneTwo] {
            let scene = Scene { bed, objects: vec![] };
            let (xml, bindings) = scene.metadata(1)?;
            assert_eq!(parse(xml.as_bytes(), &bindings, 1)?, scene);
        }
        let object = Object {
            points: vec![Point { seconds: 0., position: Position::default() }],
            size: 0.,
            mode: BinauralMode::Off,
        };
        let scene = Scene { bed: Layout::SevenOneTwo, objects: vec![object.clone(); 118] };
        let (xml, bindings) = scene.metadata(48000)?;
        assert_eq!(parse(xml.as_bytes(), &bindings, 48000)?, scene);
        assert!(Scene { objects: vec![object; 119], ..scene }.metadata(48000).is_err());
        Ok(())
    }

    #[test]
    fn round_trip() -> io::Result<()> {
        let scene = Scene {
            bed: Layout::SevenOneTwo,
            objects: vec![Object {
                points: vec![
                    Point { seconds: 0., position: Position::new(-1., 1., 0.) },
                    Point { seconds: 0.5, position: Position::new(1., 0., 1.) },
                ],
                size: 0.25,
                mode: BinauralMode::Off,
            }],
        };
        let (xml, chna) = scene.metadata(48000)?;
        assert!(xml.contains("AO_100b") && xml.contains("RC_Lts") && xml.contains("0.005208"));
        assert_eq!(parse(xml.as_bytes(), &chna, 48000)?, scene);
        assert!(parse(&xml.as_bytes()[..100], &chna, 48000).is_err());
        assert!(parse(xml.as_bytes(), &[], 48000).is_err());
        assert!(scene.metadata(24001).is_err());
        let damaged = xml.replace("RC_Lts", "RC_Rts");
        assert!(parse(damaged.as_bytes(), &chna, 48000).is_err());
        let mut writer = scene.writer(Cursor::new(Vec::new()), 48000)?;
        let block = [-8388608, 8388607, 1, 2, -1, 0, 4, 5, 6, 7, 8];
        for _ in 0..48000 {
            writer.write_samples(&block)?;
        }
        let (decoded, mut reader) = open(writer.finish()?)?;
        assert_eq!(decoded, scene);
        let mut samples = [0; 11];
        for _ in 0..48000 {
            assert_eq!(reader.read_samples(&mut samples)?, 11);
            assert_eq!(samples, block);
        }
        Ok(())
    }
}

// Public master profile v1.1 tables 2-11, 2-14 and 2-21 (MediaArea).
// PCM order differs from the monitor bus, notably the side and rear pairs.
const BED: [(&str, &str, [i8; 3]); 12] = [
    ("L", "Left", [-1, 1, 0]),
    ("R", "Right", [1, 1, 0]),
    ("C", "Center", [0, 1, 0]),
    ("LFE", "LFE", [-1, 1, -1]),
    ("Lss", "LeftSideSurround", [-1, 0, 0]),
    ("Rss", "RightSideSurround", [1, 0, 0]),
    ("Lrs", "LeftRearSurround", [-1, -1, 0]),
    ("Rrs", "RightRearSurround", [1, -1, 0]),
    ("Lts", "LeftTopSurround", [-1, 0, 1]),
    ("Rts", "RightTopSurround", [1, 0, 1]),
    ("Ls", "LeftSurround", [-1, -1, 0]),
    ("Rs", "RightSurround", [1, -1, 0]),
];

#[derive(Debug, PartialEq)]
pub struct Scene {
    pub bed: Layout,
    pub objects: Vec<Object>,
}

fn invalid() -> Error {
    Error::new(ErrorKind::InvalidData, "Unsupported or inconsistent ADM BWF")
}
fn time(us: u64) -> String {
    format!("{:02}:{:02}:{:02}.{:06}", us / 3600000000, us / 60000000 % 60, us / 1000000 % 60, us % 1000000)
}

impl Scene {
    pub fn bed_order(&self) -> io::Result<&'static [usize]> {
        match self.bed {
            Layout::Stereo => Ok(&[0, 1]),
            Layout::FiveOne => Ok(&[0, 1, 2, 3, 10, 11]),
            Layout::SevenOne => Ok(&[0, 1, 2, 3, 4, 5, 6, 7]),
            Layout::SevenOneTwo => Ok(&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9]),
            _ => Err(invalid()),
        }
    }
    pub fn writer<W: Write + Seek>(&self, out: W, frames: u64) -> io::Result<bw64::Writer<W>> {
        let (xml, chna) = self.metadata(frames)?;
        bw64::Writer::new(out, (self.bed_order()?.len() + self.objects.len()) as u16, xml.as_bytes(), &chna)
            .map(|w| w.expect_frames(frames))
    }
}
impl Scene {
    // Master v1.1 tables 2-1, 2-22, 2-26, 2-27, 2-29 and §3.2–3.4.
    // BS.2076 Annex 1 §6 identifiers. BS.2088-2 Annex 1 §8 track records.
    pub fn metadata(&self, frames: u64) -> io::Result<(String, Vec<u8>)> {
        let order = self.bed_order()?;
        if frames == 0 || frames >= 48000 * 360000 || self.objects.len() > 118 {
            return Err(invalid());
        }
        let duration = (frames * 1000000 + 24000) / 48000;
        let end = time(duration);
        let n = (order.len() + self.objects.len()) as u16;
        let mut chna = n.to_le_bytes().repeat(2);
        let mut xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><ebuCoreMain xmlns="urn:ebu:metadata-schema:ebuCore_2016"><coreMetadata><format><audioFormatExtended><audioProgramme audioProgrammeID="APR_1001" audioProgrammeName="Master" start="00:00:00.00000" end="{end}">"#
        );
        let mut contents = String::new();
        let mut objects = String::new();
        let mut packs = String::new();
        let mut channels = String::new();
        let mut streams = String::new();
        let mut tracks = String::new();
        let mut uids = String::new();
        let mut index = 0u16;
        for i in 0..=self.objects.len() {
            let content = 0x1001 + i;
            let id = if i == 0 { 0x1001 } else { 0x100a + i };
            let (kind, ty, count) =
                if i == 0 { ("DirectSpeakers", "0001", order.len()) } else { ("Objects", "0003", 1) };
            let pack = format!("AP_{ty}{content:04x}");
            xml += &format!("<audioContentIDRef>ACO_{content:04x}</audioContentIDRef>");
            contents += &format!(
                r#"<audioContent audioContentID="ACO_{content:04x}" audioContentName="Mix{i}"><dialogue mixedContentKind="0">2</dialogue><audioObjectIDRef>AO_{id:04x}</audioObjectIDRef></audioContent>"#
            );
            objects += &format!(
                r#"<audioObject audioObjectID="AO_{id:04x}" audioObjectName="Mix{i}" start="00:00:00.00000" duration="{end}"><audioPackFormatIDRef>{pack}</audioPackFormatIDRef>"#
            );
            packs += &format!(
                r#"<audioPackFormat audioPackFormatID="{pack}" audioPackFormatName="Mix{i}" typeLabel="{ty}" typeDefinition="{kind}">"#
            );
            for j in 0..count {
                index += 1;
                let code = format!("{ty}{:04x}", 0x1000 + index);
                let uid = format!("ATU_{index:08x}");
                let track = format!("AT_{code}_01");
                chna.extend(index.to_le_bytes());
                chna.extend(uid.as_bytes());
                chna.extend(track.as_bytes());
                chna.extend(pack.as_bytes());
                chna.push(0);
                objects += &format!("<audioTrackUIDRef>{uid}</audioTrackUIDRef>");
                packs += &format!("<audioChannelFormatIDRef>AC_{code}</audioChannelFormatIDRef>");
                let (name, blocks) = if i == 0 {
                    let (label, name, xyz) = BED[order[j]];
                    let pos = coordinates(xyz.map(f32::from));
                    (
                        format!("RoomCentric{name}"),
                        format!(
                            r#"<audioBlockFormat audioBlockFormatID="AB_{code}_00000001"><speakerLabel>RC_{label}</speakerLabel>{pos}</audioBlockFormat>"#
                        ),
                    )
                } else {
                    (format!("Object{i}"), blocks(&self.objects[i - 1], &code, duration)?)
                };
                channels += &format!(
                    r#"<audioChannelFormat audioChannelFormatID="AC_{code}" audioChannelFormatName="{name}" typeLabel="{ty}" typeDefinition="{kind}">{blocks}</audioChannelFormat>"#
                );
                streams += &format!(
                    r#"<audioStreamFormat audioStreamFormatID="AS_{code}" audioStreamFormatName="PCM_{name}" formatLabel="0001" formatDefinition="PCM"><audioChannelFormatIDRef>AC_{code}</audioChannelFormatIDRef><audioTrackFormatIDRef>{track}</audioTrackFormatIDRef></audioStreamFormat>"#
                );
                tracks += &format!(
                    r#"<audioTrackFormat audioTrackFormatID="{track}" audioTrackFormatName="PCM_{name}" formatLabel="0001" formatDefinition="PCM"><audioStreamFormatIDRef>AS_{code}</audioStreamFormatIDRef></audioTrackFormat>"#
                );
                uids += &format!(
                    r#"<audioTrackUID UID="{uid}" sampleRate="48000" bitDepth="24"><audioTrackFormatIDRef>{track}</audioTrackFormatIDRef><audioPackFormatIDRef>{pack}</audioPackFormatIDRef></audioTrackUID>"#
                );
            }
            objects += "</audioObject>";
            packs += "</audioPackFormat>";
        }
        xml += "</audioProgramme>";
        for section in [contents, objects, packs, channels, streams, tracks, uids] {
            xml += &section;
        }
        xml += "</audioFormatExtended></format></coreMetadata></ebuCoreMain>";
        Ok((xml, chna))
    }
}

fn coordinates([x, y, z]: [f32; 3]) -> String {
    format!(
        r#"<cartesian>1</cartesian><position coordinate="X">{x}</position><position coordinate="Y">{y}</position><position coordinate="Z">{z}</position>"#
    )
}

// Table 2-15 and BS.2076-3 Annex 1 §9.3. Round boundaries, not lengths.
fn blocks(obj: &Object, code: &str, end: u64) -> io::Result<String> {
    obj.validate().map_err(|_| invalid())?;
    let mut xml = String::new();
    let mut start = 0;
    for (i, p) in obj.points.iter().enumerate() {
        let stop = obj.points.get(i + 1).map_or(end, |next| (next.seconds * 1e6).round() as u64);
        if (p.seconds * 1e6).round() as u64 != start || stop > end || stop <= start || (i > 0 && stop - start < 5208) {
            return Err(invalid());
        }
        let interpolation = if i == 0 { "0.000000" } else { "0.005208" };
        let pos = coordinates([p.position.x, p.position.y, p.position.z]);
        let size = obj.size;
        xml += &format!(
            r#"<audioBlockFormat audioBlockFormatID="AB_{code}_{:08x}" rtime="{}" duration="{}">{pos}<width>{size}</width><height>{size}</height><depth>{size}</depth><jumpPosition interpolationLength="{interpolation}">1</jumpPosition></audioBlockFormat>"#,
            i + 1,
            time(start),
            time(stop - start)
        );
        start = stop;
    }
    Ok(xml)
}
/// Read the subset emitted by Scene::metadata. Verify every ID, duration,
/// track binding and element by comparing with a canonical reconstruction.
pub fn parse(xml: &[u8], chna: &[u8], frames: u64) -> io::Result<Scene> {
    let mut reader = Reader::from_reader(xml);
    let mut count = 0;
    let mut objects = Vec::new();
    let mut position = Position::default();
    let mut seconds = 0.;
    let mut dynamic = false;
    let mut axis = None;
    loop {
        match reader.read_event().map_err(|_| invalid())? {
            Event::Start(e) => match e.name().as_ref() {
                b"audioChannelFormat" => {
                    let label = e.try_get_attribute("typeLabel").map_err(|_| invalid())?.ok_or_else(invalid)?;
                    dynamic = label.value.as_ref() == b"0003";
                    if dynamic {
                        if objects.len() >= 118 {
                            return Err(invalid());
                        }
                        objects.push(Object { points: vec![], size: 0., mode: BinauralMode::Off });
                    } else {
                        count += 1;
                    }
                }
                b"audioBlockFormat" if dynamic => {
                    let t = e.try_get_attribute("rtime").map_err(|_| invalid())?.ok_or_else(invalid)?;
                    let value = std::str::from_utf8(&t.value).map_err(|_| invalid())?;
                    let mut parts = value.split(':');
                    let mut number = || parts.next().ok_or_else(invalid)?.parse::<f64>().map_err(|_| invalid());
                    seconds = number()? * 3600. + number()? * 60. + number()?;
                }
                b"position" if dynamic => {
                    let a = e.try_get_attribute("coordinate").map_err(|_| invalid())?.ok_or_else(invalid)?;
                    axis = Some(match a.value.as_ref() {
                        b"X" => 0,
                        b"Y" => 1,
                        b"Z" => 2,
                        _ => return Err(invalid()),
                    });
                }
                b"width" if dynamic => axis = Some(3),
                _ => {}
            },
            Event::Text(t) if axis.is_some() => {
                let val =
                    std::str::from_utf8(t.as_ref()).map_err(|_| invalid())?.parse::<f32>().map_err(|_| invalid())?;
                match axis.take() {
                    Some(0) => position.x = val,
                    Some(1) => position.y = val,
                    Some(2) => position.z = val,
                    _ => objects.last_mut().ok_or_else(invalid)?.size = val,
                }
            }
            Event::End(e) if e.name().as_ref() == b"audioBlockFormat" && dynamic => {
                objects.last_mut().ok_or_else(invalid)?.points.push(Point { seconds, position });
            }
            Event::End(e) if e.name().as_ref() == b"audioChannelFormat" => dynamic = false,
            Event::Eof => break,
            _ => {}
        }
    }
    let bed = match count {
        2 => Layout::Stereo,
        6 => Layout::FiveOne,
        8 => Layout::SevenOne,
        10 => Layout::SevenOneTwo,
        _ => return Err(invalid()),
    };
    let scene = Scene { bed, objects };
    let (expected, bindings) = scene.metadata(frames)?;
    if expected.as_bytes() != xml || bindings != chna {
        return Err(invalid());
    }
    Ok(scene)
}

pub fn open<R: Read + Seek>(source: R) -> io::Result<(Scene, bw64::Reader<R>)> {
    let reader = bw64::Reader::new(source)?;
    let scene = parse(&reader.axml, &reader.chna, reader.frames)?;
    Ok((scene, reader))
}
