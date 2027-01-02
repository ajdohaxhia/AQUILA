# AQUILA Release

Release is AQUILA's preparation workspace for getting a finished song ready for distribution. Open **TOOLS ▸ Release...**
and use its eight sections.

## Overview

Shows the release title and artist, BPM and key, the analysed source, how many deliverables are selected, the lyric line
count and the loaded artwork. **Read from project** copies the title, artist and genre from the song when no release
metadata was saved yet.

## Audio analysis

**Analyse song** renders the open song as the export does (a clone of the song, 48 kHz 24-bit stereo, on the audio thread)
and measures that file on a worker thread. **Choose file...** measures a WAV file you pick instead. Release reports:

- Integrated, short-term and momentary loudness (LUFS), loudness range (LU), true peak (dBTP) and sample peak (dBFS).
- RMS, crest factor, DC offset, stereo correlation, stereo balance, mono compatibility (mono loss).
- Clipping count and timestamps, leading and trailing silence, sample rate, bit depth and a seven-band frequency
  distribution graph.

The measurements follow ITU-R BS.1770 / EBU R128 principles (K-weighting, 400 ms blocks with 75 % overlap, -70 LUFS
absolute gate, -10 LU gate, 10–95 % loudness range, 4x-oversampled true peak). They are offline estimates, not a
certified meter, and the panel says so.

## Streaming preview

Choose a target (streaming -14 LUFS, Apple estimate -16, Spotify estimate -14, YouTube estimate -14, club -9, broadcast
EBU R128 -23, or custom) and toggle **Original** vs **Normalized (estimate)**, **Mono** and **Small speaker**. The
settings are applied to live playback by the audio engine: normalized uses the estimated gain (limited by the true-peak
ceiling), mono folds down to the average of both channels and small speaker filters below about 180 Hz and above about
7 kHz. Exports ignore these settings and the song is never modified by preview. Platform profiles are estimates from
commonly published targets — verify current official documentation before relying on exact platform behavior.

## Deliverables

Select deliverables, then press **Render selected**. Each deliverable is rendered from the open song through the existing
export renderers, into the project's `Releases/Rendered/<Artist> - <Title>/` folder, one after another in a queue.
**Cancel render** stops the queue; the song stays exactly as it was.

Presets: distribution master (48 kHz 24-bit), high-resolution master (96 kHz 24-bit), CD master (44.1 kHz 16-bit with
dither), instrumental (no vocal roles), acapella (vocal roles only), explicit version, performance backing track (no
vocal roles, 44.1 kHz 16-bit), TV mix (no lead vocal), stems (one file per role group), individual tracks (one file per
mixer track with a channel) and preview snippet (30-second MP3). Clean versions are not offered: no user-defined censor
regions exist in this build.

Track and bus roles are Lead vocal, Background vocals, Ad-libs, Drums, Bass, Instruments, Effects and Other. Roles start
from the track or channel name (for example "Lead Vox" is Lead vocal); click a track's role button in the tab to cycle
its role. The panel shows render progress and how many rendered files are ready.

## Metadata

All 22 fields are edited inline: artist, featuring artists, title, release title, version, songwriters, composers,
producers, mixing and mastering engineers, label, copyright, phonographic copyright, ISRC, UPC/EAN, release date,
genre, language, BPM, musical key, credits and royalty split notes, plus the explicit content flag. Click a field, type,
then Enter to accept or Escape to cancel. Each change is one undo step and is saved with the song (in the project file's
`MLRM` chunk); undo/redo and reopening the song restore it. ISRC and UPC/EAN shapes and check digits are checked; no
identifiers are generated for you. **Export JSON**, **Export CSV** and **Export TXT** write the metadata to the project's
`Releases` folder.

## Lyrics

Shows the project's karaoke lyrics with line and word timing, timing offset and validation. Export TXT, LRC, Enhanced LRC,
SRT, WebVTT and TTML. Validation reports overlapping timestamps, invalid durations and missing lyrics. Acceptance by
distributors is not guaranteed.

## Artwork

The song's cover. On the right are thirty-six pictures to choose from, and **Your own picture...** opens a PNG or JPEG from
the computer, whose resolution, aspect ratio and color space are looked at. On the left is the cover as it will be: the
title and the artist of the Metadata tab stand on it, and a click on either writes it there. **Big**, **Film**, **Small** and
**No words** set how they stand. Choose a size (3000, 2048, 1400, 1024 or 600 pixels) and the JPEG's quality (20 to 100),
then **PNG** or **JPEG** writes the cover under the project's `Releases/Artwork` folder, made on a worker thread. The choice
is kept with the song, and the package gets the cover at 3000 pixels; a file of one's own without words goes there as it is.

## Export package

Press **Choose destination...** to pick where the package goes, then **Build release package**. Release writes
`Artist - Title/` there with these folders: Masters, Instrumental, Acapella, Performance, Stems, Artwork, Lyrics,
Metadata, Reports and Checksums. Only audio files that Release rendered from the song go into the package (under their
deliverable folder); raw channel samples are never packaged. Metadata (JSON, CSV, text), lyrics (LRC, TTML, TXT) and the
chosen artwork are included. Package writing runs on a worker thread. It writes `Reports/quality-control.txt`,
`Checksums/SHA256SUMS.txt` (SHA-256 of every file) and a ZIP archive beside the folder. An existing package folder is
never overwritten — a numbered name is used. Missing media and missing deliverable roles are listed in the QC report
rather than invented.
