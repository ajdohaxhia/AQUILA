#!/usr/bin/env python3
# Copyright (C) 2026 AQUILA contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Apply catalog-driven AQUILA integration for the AQ plugins.

The script only touches generated regions marked with `AQ-...-BEGIN/END` so repeated runs are idempotent.
Run from `codice/`: python3 tools/aq_integrate.py [groups words docs ...]
"""
from __future__ import annotations
import json, re, sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CAT = json.loads((ROOT / "plugins/aq-suite/catalog.json").read_text())
ENTRIES = CAT["entries"]
sys.path.insert(0, str(ROOT / "tools"))
from aq_descriptions import DESCRIPTIONS, HOW  # noqa: E402
from aq_descriptions_it import HOW_IT  # noqa: E402

FX = [e for e in ENTRIES if e["kind"] == "fx"]
INST = [e for e in ENTRIES if e["kind"] == "instrument"]


def active_slugs() -> set[str]:
    """Slugs implemented in the current registry (parsed from `aq_registry!`); only these are integrated."""
    src = (ROOT / "plugins/aq-suite/src/registry.rs").read_text()
    body = src[src.index("aq_registry! {"):]
    body = body[:body.index("\n}")]
    slugs: set[str] = set()
    for m in re.finditer(r"\w+\s*=>\s*\"([a-z0-9-]+)\"", body):
        slugs.add(m.group(1))
    return slugs


def active_entries():
    act = active_slugs()
    return [e for e in ENTRIES if f"aq-{e['slug']}" in act]


def groups() -> None:
    eff_path = ROOT / "crates/os-app/assets/native-effects-groups.json"
    gen_path = ROOT / "crates/os-app/assets/native-generators-groups.json"
    eff = json.loads(eff_path.read_text())
    gen = json.loads(gen_path.read_text())
    act = {e["slug"] for e in active_entries()}
    for e in FX:
        if e["slug"] not in act:
            continue
        g = e["group"]
        if g not in eff:
            eff[g] = []
        if e["name"] not in eff[g]:
            eff[g].append(e["name"])
    for e in INST:
        if e["slug"] not in act:
            continue
        g = e["group"]
        if g == "Drums & Percussion":
            g = "Drums and Percussion"
        if g not in gen:
            gen[g] = []
        if e["name"] not in gen[g]:
            gen[g].append(e["name"])
    eff_path.write_text(json.dumps(eff, indent=2, ensure_ascii=False) + "\n")
    gen_path.write_text(json.dumps(gen, indent=2, ensure_ascii=False) + "\n")


def words() -> None:
    path = ROOT / "crates/os-app/src/plugin_words.rs"
    s = path.read_text()
    lines = ["    // AQ-SUITE-BEGIN"]
    for e in active_entries():
        en, _it, extra = DESCRIPTIONS[e["short"]]
        kw = (e["short"] + " aq " + extra + " " + en).lower()
        kw = re.sub(r"[^a-z0-9àèéìòùüöäëïç'\- ]+", " ", kw)
        kw = " ".join(dict.fromkeys(kw.split()))
        lines.append(f'    ("{e["name"]}", "{kw}"),')
    lines.append("    // AQ-SUITE-END")
    block = "\n".join(lines)
    if "// AQ-SUITE-BEGIN" in s:
        s = re.sub(r"    // AQ-SUITE-BEGIN.*?    // AQ-SUITE-END", lambda _m: block, s, flags=re.S)
    else:
        marker = "\n];\n\n/// The families that whole groups of them belong to."
        assert marker in s, "WORDS array end not found"
        s = s.replace(marker, "\n" + block + marker, 1)
    path.write_text(s)


def docs() -> None:
    # The chapters in the three languages, inserted before "## Menus" so the guide's own flow stays intact.
    en_path = ROOT / "docs/user-guide.md"
    fr_path = ROOT / "docs/user-guide-fr.md"
    for path, lang in ((en_path, "en"), (fr_path, "fr"), (ROOT / "docs/user-guide-it.md", "it")):
        s = path.read_text()
        block = make_doc_block(lang)
        if "<!-- AQ-SUITE-BEGIN -->" in s:
            s = re.sub(r"<!-- AQ-SUITE-BEGIN -->.*?<!-- AQ-SUITE-END -->", lambda _m: block, s, flags=re.S)
        else:
            marker = "## Menu\n" if lang == "it" else "## Menus\n"
            assert marker in s, f"chapter marker missing in {path}"
            s = s.replace(marker, block + "\n" + marker, 1)
        path.write_text(s)


ITALIAN_TO_FRENCH_SIMPLE = {
    "Piano a coda da concerto e felt piano intimo: corde modali inarmoniche con rumore reale di martelletto e pedale, risonanza simpatica, apertura del coperchio e una dinamica ampia.": "Piano à queue de concert et piano feutré intime : cordes modales inharmoniques avec vrai bruit de marteau et de pédale, résonance sympathique, ouverture du couvercle et large dynamique.",
}


def make_doc_block(lang: str) -> str:
    many = len(active_entries())
    title, intro = {
        "en": (f"## AQ Suite — {many} instruments and effects in this build", "Overview: The AQ plug-ins are AQUILA's own instruments and effects. Their windows work alike: the power button, a menu of presets with two settings to compare (A and B), HQ, and the size of the window; the instruments also have a simple page with the few controls that matter most. What is drawn can be worked on with the mouse. The question mark beside the name begins a short tour: five things to try, with the light on the control they speak of. They follow the song's tempo where they move in time, and a song keeps all of their settings."),
        "fr": (f"## Suite AQ — {many} instruments et effets dans cette version", "Overview: Les plug-ins AQ sont les instruments et les effets d'AQUILA. Leurs fenêtres fonctionnent de la même façon : le bouton marche/arrêt, un menu de presets avec deux réglages à comparer (A et B), HQ et la taille de la fenêtre ; les instruments ont aussi une page simple avec les quelques commandes qui comptent le plus. Ce qui est dessiné se règle à la souris. Le point d'interrogation à côté du nom ouvre une petite visite : cinq choses à essayer, avec la lumière sur la commande dont il est question. Ils suivent le tempo du morceau quand ils bougent en mesure, et le morceau garde tous leurs réglages."),
        "it": (f"## Suite AQ: {many} strumenti ed effetti in questa versione", "Overview: I plugin AQ sono gli strumenti e gli effetti di AQUILA. Le loro finestre funzionano allo stesso modo: il pulsante di accensione, un menu di preset con due impostazioni da confrontare (A e B), HQ e la misura della finestra; gli strumenti hanno anche una pagina semplice con i pochi controlli che contano di più. Quello che è disegnato si regola con il mouse. Il punto interrogativo accanto al nome apre un piccolo giro: cinque cose da provare, con la luce sul comando di cui si parla. Seguono il tempo della canzone quando si muovono a tempo, e la canzone conserva tutte le loro impostazioni."),
    }[lang]
    lines = ["<!-- AQ-SUITE-BEGIN -->", title, "", intro, ""]
    try:
        from aq_descriptions_fr import DESCRIPTIONS_FR
    except Exception:
        DESCRIPTIONS_FR = {}
    for e in active_entries():
        en, it, extra = DESCRIPTIONS[e["short"]]
        text = {"en": en, "it": it}.get(lang) or DESCRIPTIONS_FR.get(e["short"], ITALIAN_TO_FRENCH_SIMPLE.get(it, it))
        lines.append(f"### {e['name']}")
        lines.append(f"Keywords: {e['name'].lower()} aq {extra}")
        lines.append(text)
        if how := HOW.get(e["short"]):
            lines += ["", HOW_IT[e["short"]] if lang == "it" else how[0 if lang == "en" else 1]]
        lines.append("")
    lines.append("<!-- AQ-SUITE-END -->")
    return "\n".join(lines)



def artwork() -> None:
    """Add Picker thumbnails for active plugins whose 640 px PNG already exists in the assets folder."""
    p = ROOT / "crates/os-app/src/plugin_artwork.rs"
    src = p.read_text()
    added = 0
    for e in active_entries():
        slug = f"aq-{e['slug']}"
        asset = ROOT / "crates/os-app/assets/plugin-picker" / f"{slug}.png"
        if not asset.exists():
            continue
        needle = f'("{e['name']}", include_bytes!("../assets/plugin-picker/{slug}.png") as &[u8]),'
        if needle in src:
            continue
        marker = '    ].into_iter().filter_map(|(name,bytes)|Canvas::decode_png(bytes)'
        assert marker in src, "plugin_artwork native() end not found"
        src = src.replace(marker, f"        {needle}\n" + marker, 1)
        added += 1
    if added:
        p.write_text(src)
    print("artwork entries added:", added)


def bundle() -> None:
    """Keep tools/bundle-plugins PLUGINS in sync with active AQ wrapper crates (existing entries preserved)."""
    p = ROOT / "tools/bundle-plugins/src/main.rs"
    src = p.read_text()
    start = src.index("const PLUGINS: &[(&str, &str, &str)] =")
    end = src.index("];", start)
    block = src[start:end]
    for e in active_entries():
        slug = f"aq-{e['slug']}"
        if f'("{slug}"' in block:
            continue
        block += f', ("{slug}", "aq_{e["slug"].replace("-", "_")}", "{e["name"]}")'
    src = src[:start] + block + src[end:]
    p.write_text(src)
    print("bundle entries:", len(re.findall(r'\("aq-[^"]+"', block)))



def session() -> None:
    """Register active AQ plugins in os-session (LINKED_EFFECTS / LINKED_INSTRUMENTS / linked CLAP entries)."""
    p = ROOT / "crates/os-session/src/plugins.rs"
    src = p.read_text()
    act = active_entries()
    aq_fx = [e for e in act if e["kind"] == "fx"]
    aq_inst = [e for e in act if e["kind"] == "instrument"]
    # Effects: keep the 60 original entries, replace the generated AQ tail.
    m = re.search(r"pub const LINKED_EFFECTS: \[&str; (\d+)\] = \[(.*?)\n\];", src, re.S)
    assert m, "LINKED_EFFECTS block not found"
    body = m.group(2)
    cut = body.find('\n    "AQ ')
    if cut != -1:
        body = body[:cut]
    # Ensure the original list still ends with a comma line.
    body = body.rstrip()
    if not body.endswith(","):
        body += ","
    for e in aq_fx:
        body += f'\n    "{e["name"]}",'
    new_block = f"pub const LINKED_EFFECTS: [&str; {60 + len(aq_fx)}] = [{body}\n];"
    src = src[:m.start()] + new_block + src[m.end():]
    # Instruments: original six plus generated AQ tail.
    base_inst = '"ML Analog", "ML Keys", "ML Organ", "ML Pluck", "ML Mallet", "ML Drum Synth"'
    names_inst = [base_inst] + [f'"{e["name"]}"' for e in aq_inst]
    src = re.sub(r"pub const LINKED_INSTRUMENTS: \[&str; \d+\] = \[.*?\];",
                 f"pub const LINKED_INSTRUMENTS: [&str; {6 + len(aq_inst)}] = [{', '.join(names_inst)}];", src, count=1, flags=re.S)
    # builtin(): generic own entries (ML + AQ).
    if "let aq_inst = aq_suite::registry::instrument_entries();" in src:
        old_own = None
    else:
        old_own = re.search(r"    static OWN: \[OnceLock<Option<Arc<os_clap::Library>>>; LINKED_INSTRUMENTS\.len\(\)\] = \[const \{ OnceLock::new\(\) \}; LINKED_INSTRUMENTS\.len\(\)\];\n    let own: \[\*const std::ffi::c_void; LINKED_INSTRUMENTS\.len\(\)\] = \[.*?\n    \];\n    for \(\(lib, entry\), name\) in OWN\.iter\(\)\.zip\(own\)\.zip\(LINKED_INSTRUMENTS\) \{ v\.extend\(linked\(lib, entry, name\)\); \}", src, re.S)
        assert old_own, "builtin OWN block not found"
    new_own = """    static OWN: [OnceLock<Option<Arc<os_clap::Library>>>; LINKED_INSTRUMENTS.len()] = [const { OnceLock::new() }; LINKED_INSTRUMENTS.len()];
    let mut own: Vec<(*const std::ffi::c_void, &'static str)> = vec![
        (&ml_analog::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void, "ML Analog"),
        (&ml_keys::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void, "ML Keys"),
        (&ml_organ::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void, "ML Organ"),
        (&ml_pluck::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void, "ML Pluck"),
        (&ml_mallet::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void, "ML Mallet"),
        (&ml_drum_synth::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void, "ML Drum Synth"),
    ];
    let aq_inst = aq_suite::registry::instrument_entries();
    let aq_base = own.len();
    assert_eq!(aq_base + aq_inst.len(), LINKED_INSTRUMENTS.len(), "AQ instrument registry and LINKED_INSTRUMENTS are out of sync");
    for (k, (name, entry)) in aq_inst.iter().enumerate() {
        assert_eq!(*name, LINKED_INSTRUMENTS[aq_base + k], "AQ instrument order differs between aq-suite and os-session");
        own.push((*entry, *name));
    }
    for (lib, (entry, name)) in OWN.iter().zip(own) { v.extend(linked(lib, entry, name)); }"""
    if old_own is not None:
        src = src[:old_own.start()] + new_own + src[old_own.end():]
    # builtin_effects(): AQ entries with offset = LINKED_EFFECTS.len() - aq.len().
    if "let offset = LINKED_EFFECTS.len() - aq.len();" in src:
        old_eff = None
    else:
        old_eff = re.search(r"    let aq = aq_suite::registry::effect_entries\(\);\n    assert_eq!\(aq\.len\(\) \+ 60, LINKED_EFFECTS\.len\(\), \"AQ effect registry and LINKED_EFFECTS are out of sync\"\);\n    for \(k, \(name, entry\)\) in aq\.iter\(\)\.enumerate\(\) \{\n        assert_eq!\(\*name, LINKED_EFFECTS\[60 \+ k\], \"AQ effect order differs between aq-suite and os-session\"\);\n        entries\.push\(Some\(\*entry\)\);\n    \}", src, re.S)
        assert old_eff, "builtin_effects AQ block not found"
    new_eff = """    let aq = aq_suite::registry::effect_entries();
    let offset = LINKED_EFFECTS.len() - aq.len();
    assert_eq!(offset, 60, "AQ effect registry and LINKED_EFFECTS are out of sync");
    for (k, (name, entry)) in aq.iter().enumerate() {
        assert_eq!(*name, LINKED_EFFECTS[offset + k], "AQ effect order differs between aq-suite and os-session");
        entries.push(Some(*entry));
    }"""
    if old_eff is not None:
        src = src[:old_eff.start()] + new_eff + src[old_eff.end():]
    p.write_text(src)
    print("session: LINKED_EFFECTS", 60 + len(aq_fx), "LINKED_INSTRUMENTS", 6 + len(aq_inst))


def main() -> None:
    todo = sys.argv[1:] or ["groups", "words", "docs", "session", "artwork", "bundle"]
    for t in todo:
        {"groups": groups, "words": words, "docs": docs, "session": session, "artwork": artwork, "bundle": bundle}[t]()
        print("updated", t)


if __name__ == "__main__":
    main()
