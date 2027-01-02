#!/usr/bin/env python3
# Copyright (C) 2026 AQUILA contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Create the thin CLAP/VST3 wrapper crates that build the bundled AQ plugins, and make them members of the workspace.

The DSP and UI live once in `plugins/aq-suite`; each `plugins/aq-<slug>` crate only exports its one plugin type so
tools/bundle-plugins can produce a normal `.clap`/`.vst3` bundle with its own bundle id. Only the plug-ins of
`registry.rs` are built: the crates of those still to be written are in `plugins/` but name a type that does not exist
yet, so they stay out of the workspace. Run from `codice/`.
"""
import re
from aq_integrate import ROOT, active_entries

CARGO = '''[package]
name = "aq-{slug}"
description = "AQ {short}: {about}"
version.workspace = true
edition.workspace = true
license.workspace = true

[lib]
crate-type = ["cdylib", "lib"]

[dependencies]
nih_plug = {{ git = "https://github.com/robbert-vdh/nih-plug.git", default-features = false, features = ["vst3"] }}
aq-suite = {{ path = "../aq-suite" }}
'''

LIB = '''// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! {name}: standalone CLAP/VST3 wrapper around the shared AQ Suite implementation.

pub use aq_suite::plugins::{module}::Plugin;
pub type {type_name} = aq_suite::{wrapper}<Plugin>;

use nih_plug::prelude::*;
nih_export_clap!({type_name});
nih_export_vst3!({type_name});
'''


def type_name(short: str) -> str:
    # "AQ Grand Piano" -> GrandPiano, "FM Lab" -> FmLab, "Acid Bass" -> AcidBass
    # "Lo-Fi Box" -> LoFiBox
    words = []
    for w in re.split(r"[^A-Za-z0-9]+", short):
        if w.isupper():
            words.append(w)
        else:
            words.append(w[:1].upper() + w[1:])
    out = "".join(words)
    if out[:1].isdigit():
        out = "Aq" + out
    return out


def members(slugs: list[str]) -> None:
    """The workspace builds the shared crates and the wrappers of these plug-ins, and no other AQ crate."""
    path = ROOT / "Cargo.toml"
    text = path.read_text()
    start = text.index("members = [") + len("members = [")
    end = text.index("]", start)
    suite = '"plugins/aq-suite"'
    rest = [m for m in text[start:end].split(", ") if not m.startswith('"plugins/aq-') or m in ('"plugins/aq-dsp"', '"plugins/aq-ui"', suite)]
    at = rest.index(suite) + 1
    rest[at:at] = [f'"plugins/aq-{s}"' for s in slugs]
    path.write_text(text[:start] + ", ".join(rest) + text[end:])


def main() -> None:
    entries = active_entries()
    for e in entries:
        slug = e["slug"]
        crate = ROOT / "plugins" / f"aq-{slug}"
        (crate / "src").mkdir(parents=True, exist_ok=True)
        wrapper = "AqFx" if e["kind"] == "fx" else "AqInstrument"
        about = e["about"] if "about" in e else f"{e['category']} for AQUILA's free studio."
        (crate / "Cargo.toml").write_text(CARGO.format(slug=slug, short=e["short"], about=about))
        (crate / "src/lib.rs").write_text(LIB.format(name=e["name"], module=e["module"], wrapper=wrapper, type_name=type_name(e["short"])))
    members([e["slug"] for e in entries])
    print("wrappers", len(entries))


if __name__ == "__main__":
    main()
