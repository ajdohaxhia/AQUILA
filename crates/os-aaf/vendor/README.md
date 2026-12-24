# craft-libs — read-only AAF subset

Source: https://github.com/storytold/craft-libs, revision abe14c9 (see the full revision in the notices).
Copyright (c) 2026 ArtCraft Team and the craft-libs contributors.
Distributed under LICENSE-MIT or LICENSE-APACHE.

- cfb: input and read modules, plus shared definitions from lib.rs.
- aaf: turnover and seekable preview readers, their metadata and property helpers, and the read options from aaf.rs.
- model.rs and error.rs: composition data and errors from craft-aaf. Display implemented locally in place of the derive dependency.
- path.rs and report.rs: locator decoding and diagnostics from craft-timeline.
- time.rs: integer tick arithmetic and frame conversion from craft-time.

Imports now use local modules. Writers, OMF, non-streaming essence decoding, timecode display, UI helpers and external test support are excluded. The preview always defers audio reads. No craft-audio codecs are included.
