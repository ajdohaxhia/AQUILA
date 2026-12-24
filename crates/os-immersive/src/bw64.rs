// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Streaming BW64 subset, uncompressed interleaved signed PCM, one UID per track.
//! ITU-R BS.2088-2 Annex 1 §§2.1, 2.4, 2.6, 3–5, 8. The caller supplies raw
//! axml and chna bodies. XML semantics and UID bindings belong to the ADM layer.

use std::io::{self, Read, Seek, SeekFrom, Write};

// Public master profile v1.1, Table 2-29 (MediaArea sampleRate and bitDepth checks).
// We select 48 kHz from the permitted rates, and use 24-bit PCM throughout.
pub const SAMPLE_RATE: u32 = 48_000;
const SAMPLE_BYTES: u16 = 3;
// Local resource guard, not a format limit. Never allocate from the audio size.
const MAX_XML: usize = 64 * 1024 * 1024;
const BUFFER: usize = 3 * 4096;

fn invalid(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

fn array<const N: usize>(r: &mut impl Read) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    r.read_exact(&mut bytes)?;
    Ok(bytes)
}

// BS.2088-2 Annex 1 §2.6.2: PCM format tag, channels, rate, byte rate, alignment, bits.
fn format(channels: u16) -> io::Result<Vec<u8>> {
    let alignment =
        channels.checked_mul(SAMPLE_BYTES).filter(|&n| n > 0).ok_or_else(|| invalid("Invalid channel count"))?;
    let byte_rate = SAMPLE_RATE.checked_mul(alignment.into()).ok_or_else(|| invalid("Byte rate overflow"))?;
    let mut fmt = Vec::with_capacity(16);
    fmt.extend(1u16.to_le_bytes());
    fmt.extend(channels.to_le_bytes());
    fmt.extend(SAMPLE_RATE.to_le_bytes());
    fmt.extend(byte_rate.to_le_bytes());
    fmt.extend(alignment.to_le_bytes());
    fmt.extend((8 * SAMPLE_BYTES).to_le_bytes());
    Ok(fmt)
}

// BS.2088-2 Annex 1 §8.2: track count, UID count, 40-byte audioIDs (one per track here).
fn validate(channels: u16, axml: &[u8], chna: &[u8]) -> io::Result<()> {
    if axml.is_empty() || axml.len() > MAX_XML || std::str::from_utf8(axml).is_err() {
        return Err(invalid("Expected UTF-8 ADM metadata"));
    }
    let count = channels.to_le_bytes();
    if chna.len() != 4 + 40 * usize::from(channels) || chna[..2] != count || chna[2..4] != count {
        return Err(invalid("Inconsistent channel assignment"));
    }
    let mut seen = vec![false; usize::from(channels) + 1];
    for id in chna[4..].chunks_exact(40) {
        let index = u16::from_le_bytes([id[0], id[1]]);
        if index == 0
            || index > channels
            || seen[usize::from(index)]
            || !id[2..14].starts_with(b"ATU_")
            || !id[6..14].iter().all(u8::is_ascii_hexdigit)
            || id[39] != 0
        {
            return Err(invalid("Invalid track assignment"));
        }
        seen[usize::from(index)] = true;
    }
    Ok(())
}

fn chunk(w: &mut impl Write, tag: &[u8; 4], body: &[u8]) -> io::Result<()> {
    let len = u32::try_from(body.len()).map_err(|_| invalid("Oversized metadata"))?;
    w.write_all(tag)?;
    w.write_all(&len.to_le_bytes())?;
    w.write_all(body)?;
    if len % 2 == 1 {
        w.write_all(&[0])?;
    }
    Ok(())
}

pub struct Writer<W> {
    output: W,
    channels: u16,
    data_start: u64,
    data_bytes: u64,
    expected_frames: Option<u64>,
}

impl<W: Write + Seek> Writer<W> {
    /// Pass a new empty destination. Discard it on I/O failure.
    pub fn new(mut output: W, channels: u16, axml: &[u8], chna: &[u8]) -> io::Result<Self> {
        let fmt = format(channels)?;
        validate(channels, axml, chna)?;
        if output.seek(SeekFrom::End(0))? != 0 {
            return Err(invalid("Expected an empty destination"));
        }
        // BS.2088-2 Annex 1 §§2.1, 3.2 and 4.2: both sentinels select ds64.
        // 28 bytes = two u64 sizes, zero dummy u64, zero table length u32.
        output.write_all(b"BW64\xff\xff\xff\xffWAVE")?;
        chunk(&mut output, b"ds64", &[0; 28])?;
        chunk(&mut output, b"fmt ", &fmt)?;
        chunk(&mut output, b"chna", chna)?;
        chunk(&mut output, b"axml", axml)?;
        output.write_all(b"data\xff\xff\xff\xff")?;
        let data_start = output.stream_position()?;
        Ok(Self { output, channels, data_start, data_bytes: 0, expected_frames: None })
    }

    /// Require the PCM duration to match the supplied ADM metadata on finalization.
    pub fn expect_frames(self, frames: u64) -> Self {
        Self { expected_frames: Some(frames), ..self }
    }

    /// Interleave complete frames in CHNA track order. No scaling or clipping.
    pub fn write_samples(&mut self, interleaved: &[i32]) -> io::Result<()> {
        if interleaved.len() % usize::from(self.channels) != 0
            || interleaved.iter().any(|&v| !(-8388608..=8388607).contains(&v))
        {
            return Err(invalid("Expected complete signed 24-bit frames"));
        }
        let mut buf = [0; BUFFER];
        for block in interleaved.chunks(BUFFER / 3) {
            let bytes = &mut buf[..block.len() * 3];
            for (dst, sample) in bytes.chunks_exact_mut(3).zip(block) {
                dst.copy_from_slice(&sample.to_le_bytes()[..3]);
            }
            self.output.write_all(bytes)?;
            self.data_bytes =
                self.data_bytes.checked_add(bytes.len() as u64).ok_or_else(|| invalid("Audio size overflow"))?;
        }
        Ok(())
    }

    /// Finalize the two sizes. RIFF padding belongs to the file, never to the audio.
    pub fn finish(mut self) -> io::Result<W> {
        let frames = self.data_bytes / (u64::from(self.channels) * 3);
        if self.expected_frames.is_some_and(|expected| expected != frames) {
            return Err(invalid("Audio duration differs from ADM"));
        }
        let pad = self.data_bytes & 1;
        let end = self
            .data_start
            .checked_add(self.data_bytes)
            .and_then(|n| n.checked_add(pad))
            .ok_or_else(|| invalid("File size overflow"))?;
        if pad == 1 {
            self.output.write_all(&[0])?;
        }
        self.output.seek(SeekFrom::Start(20))?;
        self.output.write_all(&(end - 8).to_le_bytes())?;
        self.output.write_all(&self.data_bytes.to_le_bytes())?;
        self.output.seek(SeekFrom::Start(end))?;
        self.output.flush()?;
        Ok(self.output)
    }
}

/// Holds only metadata and the location of the uncompressed PCM payload.
pub struct Reader<R> {
    input: R,
    pub channels: u16,
    pub frames: u64,
    pub axml: Vec<u8>,
    pub chna: Vec<u8>,
    remaining: u64,
}

fn body(input: &mut impl Read, size: u64, cap: usize) -> io::Result<Vec<u8>> {
    if size > cap as u64 {
        return Err(invalid("Oversized chunk"));
    }
    let mut bytes = vec![0; size as usize];
    input.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn sizes(input: &mut (impl Read + Seek), end: u64) -> io::Result<u64> {
    if &array::<16>(input)? != b"BW64\xff\xff\xff\xffWAVEds64" || u32::from_le_bytes(array(input)?) != 28 {
        return Err(invalid("Unsupported BW64 header"));
    }
    if u64::from_le_bytes(array(input)?) != end - 8 {
        return Err(invalid("Wrong BW64 length"));
    }
    let audio = u64::from_le_bytes(array(input)?);
    let _dummy = array::<8>(input)?;
    if u32::from_le_bytes(array(input)?) != 0 {
        return Err(invalid("Extended metadata sizes unsupported"));
    }
    Ok(audio)
}

impl<R: Read + Seek> Reader<R> {
    /// Scan chunks by seeking over PCM, including when XML follows the audio.
    pub fn new(mut input: R) -> io::Result<Self> {
        let end = input.seek(SeekFrom::End(0))?;
        input.rewind()?;
        let audio = sizes(&mut input, end)?;
        let mut channels = None;
        let mut chna = None;
        let mut axml = None;
        let mut data = None;
        while input.stream_position()? < end {
            let tag = array::<4>(&mut input)?;
            let length = u32::from_le_bytes(array(&mut input)?);
            let start = input.stream_position()?;
            let n = if length == u32::MAX && &tag == b"data" { audio } else { u64::from(length) };
            if n > end - start || n % 2 > end - start - n {
                return Err(invalid("Chunk exceeds file"));
            }
            match &tag {
                b"fmt " if channels.is_none() => {
                    let fmt = body(&mut input, n, 18)?;
                    let [_, _, lo, hi, ..] = fmt.as_slice() else {
                        return Err(invalid("Incomplete format"));
                    };
                    let count = u16::from_le_bytes([*lo, *hi]);
                    if !(fmt.len() == 16 || fmt.len() == 18 && fmt.ends_with(&[0, 0]))
                        || !fmt.starts_with(&format(count)?)
                    {
                        return Err(invalid("Expected 48 kHz PCM24"));
                    }
                    channels = Some(count);
                }
                b"chna" if chna.is_none() => chna = Some(body(&mut input, n, 4 + 40 * usize::from(u16::MAX))?),
                b"axml" if axml.is_none() => axml = Some(body(&mut input, n, MAX_XML)?),
                b"data" if data.is_none() && channels.is_some() => data = Some((start, n)),
                b"fmt " | b"chna" | b"axml" | b"data" | b"ds64" => return Err(invalid("Duplicate or misplaced chunk")),
                _ => {}
            }
            input.seek(SeekFrom::Start(start + n + n % 2))?;
        }
        let (Some(channels), Some(chna), Some(axml), Some((start, n))) = (channels, chna, axml, data) else {
            return Err(invalid("Missing required chunk"));
        };
        validate(channels, &axml, &chna)?;
        let width = u64::from(channels) * 3;
        if n % width != 0 {
            return Err(invalid("Partial audio frame"));
        }
        input.seek(SeekFrom::Start(start))?;
        Ok(Self { input, channels, frames: n / width, axml, chna, remaining: n / 3 })
    }

    /// Returns sample count, or zero at EOF. Reads whole frames only.
    pub fn read_samples(&mut self, buf: &mut [i32]) -> io::Result<usize> {
        let channels = usize::from(self.channels);
        if channels == 0 || buf.len() % channels != 0 || buf.is_empty() && self.remaining != 0 {
            return Err(invalid("Expected a complete frame buffer"));
        }
        let count = (buf.len() as u64).min(self.remaining) as usize;
        let mut scratch = [0; BUFFER];
        for block in buf[..count].chunks_mut(BUFFER / 3) {
            let bytes = &mut scratch[..block.len() * 3];
            self.input.read_exact(bytes)?;
            for (sample, src) in block.iter_mut().zip(bytes.chunks_exact(3)) {
                *sample = i32::from_le_bytes([0, src[0], src[1], src[2]]) >> 8;
            }
        }
        self.remaining -= count as u64;
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn metadata() -> Vec<u8> {
        // BS.2088-2 §8.3, first entry in the example with two tracks.
        let mut bytes = vec![1, 0, 1, 0, 1, 0];
        bytes.extend_from_slice(b"ATU_00000001AT_00010001_01AP_00010002\0");
        bytes
    }

    fn file() -> Vec<u8> {
        let mut w = Writer::new(Cursor::new(Vec::new()), 1, b"<x />", &metadata()).unwrap();
        w.write_samples(&[-8388608, -1]).unwrap();
        w.write_samples(&[8388607]).unwrap();
        w.finish().unwrap().into_inner()
    }

    #[test]
    fn streams_signed_pcm_and_handles_odd_sizes() {
        let bytes = file();
        assert_eq!(&bytes[bytes.len() - 10..], &[0, 0, 128, 255, 255, 255, 255, 255, 127, 0]);
        let mut r = Reader::new(Cursor::new(bytes)).unwrap();
        assert_eq!(r.frames, 3);
        assert_eq!(r.channels, 1);
        assert_eq!(r.axml, b"<x />");
        assert_eq!(r.chna, metadata());
        let mut buf = [0; 2];
        assert_eq!(r.read_samples(&mut buf).unwrap(), 2);
        assert_eq!(buf, [-8388608, -1]);
        assert_eq!(r.read_samples(&mut buf).unwrap(), 1);
        assert_eq!(buf[0], 8388607);
        assert_eq!(r.read_samples(&mut buf).unwrap(), 0);
    }

    #[test]
    fn large_file_uses_64_bit_fields_without_creating_audio() {
        let mut w = Writer::new(Cursor::new(Vec::new()), 1, b"<x />", &metadata()).unwrap();
        // Simulate the byte counter after many writes. The size patch only seeks to the header.
        w.data_bytes = 3 * (1u64 << 32);
        let header = w.finish().unwrap().into_inner();
        assert_eq!(&header[..20], b"BW64\xff\xff\xff\xffWAVEds64\x1c\0\0\0");
        assert_eq!(&header[20..28], &(header.len() as u64 - 8 + 3 * (1u64 << 32)).to_le_bytes());
        assert_eq!(&header[28..36], &(3 * (1u64 << 32)).to_le_bytes());
        assert_eq!(&header[36..48], &[0; 12]);
        assert_eq!(&header[header.len() - 8..], b"data\xff\xff\xff\xff");
    }

    #[test]
    fn rejects_truncation_overflow_and_damaged_chunks() {
        let bytes = file();
        for n in 0..bytes.len() {
            assert!(Reader::new(Cursor::new(&bytes[..n])).is_err());
        }
        for at in [0, 4, 8, 12, 16, 20, 28, 44, 48, 52, 56, 58, 60, 64, 68, 70, 72, 76, 80, 82, 84] {
            let mut bad = bytes.clone();
            bad[at] ^= 1;
            assert!(Reader::new(Cursor::new(bad)).is_err(), "at {at}");
        }
        let mut bad = bytes;
        bad[28..36].copy_from_slice(&u64::MAX.to_le_bytes());
        assert!(Reader::new(Cursor::new(bad)).is_err());
    }

    #[test]
    fn refuses_to_seal_audio_shorter_than_adm() {
        let mut writer = Writer::new(Cursor::new(Vec::new()), 1, b"<x/>", &metadata()).unwrap().expect_frames(2);
        writer.write_samples(&[1]).unwrap();
        assert!(writer.finish().is_err());
    }

    #[test]
    fn rejects_invalid_samples_and_layout_before_writing() {
        let chna = metadata();
        assert!(Writer::new(Cursor::new(Vec::new()), 0, b"<x/>", &chna).is_err());
        assert!(Writer::new(Cursor::new(Vec::new()), 2, b"<x/>", &chna).is_err());
        let mut w = Writer::new(Cursor::new(Vec::new()), 1, b"<x/>", &chna).unwrap();
        assert!(w.write_samples(&[0, 8388608]).is_err());
        assert!(w.write_samples(&[-8388609]).is_err());
        assert_eq!(w.data_bytes, 0);
    }
}
