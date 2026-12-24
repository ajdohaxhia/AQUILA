// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Prepared for test builds only. The master writer deliberately omits this chunk.
//! EBU Tech 3285 Supplement 6 (October 2009), §§2–3 and 4.4.
//! https://tech.ebu.ch/docs/tech/tech3285s6.pdf

use std::io::{self, Write};

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn one_pcm_programme_matches_wire_fields() {
        let info = AudioInfo { programme_id: 0, sample_dbfs: Some(-2.), true_peak_dbtp: Some(-1.) };
        let mut bytes = vec![];
        write_chunk(&mut bytes, &[info]).unwrap();
        assert_eq!(&bytes[..17], b"dbmd\x50\0\0\0\x06\0\0\x01\x08\x46\0\0\x22");
        assert_eq!(bytes.len(), 88);
        assert_eq!(&bytes[17..21], &(-2f32).to_le_bytes());
        assert_eq!(&bytes[25..29], &(-1f32).to_le_bytes());
        for at in [21, 29, 33, 37] {
            assert!(f32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()).is_nan());
        }
        assert_eq!(&bytes[41..85], &[0; 44]);
        assert_eq!(&bytes[85..], &[157, 0, 0]); // checksum, terminator, padding
    }

    #[test]
    fn separate_segments_have_independent_checksums() {
        let info = AudioInfo { programme_id: 1, sample_dbfs: None, true_peak_dbtp: None };
        let mut bytes = vec![];
        write_chunk(&mut bytes, &[info, AudioInfo { programme_id: 2, ..info }]).unwrap();
        assert_eq!(bytes.len(), 162);
        assert_eq!(u32::from_le_bytes(bytes[4..8].try_into().unwrap()), 154);
        for at in [12, 86] {
            assert_eq!(bytes[at], 8);
            assert_eq!(bytes[at + 1..at + 74].iter().copied().fold(0u8, u8::wrapping_add), 0);
        }
        assert_eq!(&bytes[160..], &[0, 0]);
    }

    #[test]
    fn invalid_inputs_leave_output_untouched() {
        let mut bytes = vec![];
        let info = AudioInfo { programme_id: 1, sample_dbfs: None, true_peak_dbtp: None };
        assert!(write_chunk(&mut bytes, &[]).is_err());
        assert!(write_chunk(&mut bytes, &[info, info]).is_err());
        assert!(write_chunk(&mut bytes, &[AudioInfo { true_peak_dbtp: Some(f32::NAN), ..info }]).is_err());
        assert!(bytes.is_empty());
    }

    #[test]
    fn ordinary_master_omits_dbmd() {
        let scene = crate::adm::Scene { bed: crate::layout::Layout::Stereo, objects: vec![] };
        let mut writer = scene.writer(Cursor::new(Vec::new()), 1).unwrap();
        writer.write_samples(&[0, 0]).unwrap();
        let data = writer.finish().unwrap().into_inner();
        assert!(!data.windows(4).any(|s| s == b"dbmd"));
    }
}

/// Measured peaks for one PCM programme, not dual mono. Programme IDs
/// are assigned by the caller (§4.4.1). Missing measurements are explicit.
#[derive(Clone, Copy)]
pub(crate) struct AudioInfo {
    pub programme_id: u8,
    pub sample_dbfs: Option<f32>,
    pub true_peak_dbtp: Option<f32>,
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, "Expected distinct PCM programmes and finite peak readings")
}

/// EBU Tech 3285 Supplement 6, table 45 (p. 35), §4.4.2 table 46 (PCM).
/// Unavailable float values use the all-ones exponent (§§4.4.3–8).
/// Unavailable speech fractions, processor, operation, timestamps and the
/// reserved tail are zero per §4.4. Programme LKFS is not dialogue loudness.
fn audio_info(info: AudioInfo) -> io::Result<[u8; 70]> {
    let mut payload = [0; 70];
    payload[0] = info.programme_id;
    payload[1] = 34;
    let values = [info.sample_dbfs, None, info.true_peak_dbtp, None, None, None];
    for (field, reading) in payload[2..26].chunks_exact_mut(4).zip(values) {
        if reading.is_some_and(|db| !db.is_finite()) {
            return Err(invalid());
        }
        field.copy_from_slice(&reading.unwrap_or(f32::NAN).to_le_bytes());
    }
    Ok(payload)
}

/// Standalone preview of a complete chunk. No call from the export path.
/// EBU Tech 3285 Supplement 6 §§2.1–2.5, 3.1–3.3, tables 1–3.
/// Version 1.0.0.6 (title page). The pad is inside the chunk per table 1.
pub(crate) fn write_chunk(output: &mut impl Write, programmes: &[AudioInfo]) -> io::Result<()> {
    // At most one entry for each byte-sized programme ID in this subset.
    let mut seen = [false; 256];
    if programmes.is_empty() || programmes.len() > seen.len() {
        return Err(invalid());
    }
    let mut body = 0x01000006u32.to_le_bytes().to_vec();
    for &info in programmes {
        let id = usize::from(info.programme_id);
        if seen[id] {
            return Err(invalid());
        }
        seen[id] = true;
        let payload = audio_info(info)?;
        let size = payload.len() as u16;
        body.push(8);
        body.extend(size.to_le_bytes());
        body.extend(payload);
        let sum = payload.into_iter().fold(size as u8, u8::wrapping_add);
        body.push(sum.wrapping_neg());
    }
    body.push(0);
    if body.len() % 2 != 0 {
        body.push(0);
    }
    output.write_all(b"dbmd")?;
    output.write_all(&(body.len() as u32).to_le_bytes())?;
    output.write_all(&body)
}
