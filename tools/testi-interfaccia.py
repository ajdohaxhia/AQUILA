#!/usr/bin/env python3
# Copyright (C) 2026 AQUILA contributors
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

"""Elenca i testi visibili dell'interfaccia e la loro copertura italiana.

Uso (dalla radice del repository, oppure da qualunque directory):
    python3 tools/testi-interfaccia.py
    python3 tools/testi-interfaccia.py --solo-mancanti

Il programma legge soltanto sorgenti e TSV, non compila AQUILA. I file attivi
sono quelli raggiungibili da crates/os-app/src/lib.rs; i moduli e gli elementi
#[cfg(test)] sono esclusi. Il riconoscimento dei testi è una ricerca statica
sui punti in cui il codice costruisce voci di menu, etichette, pulsanti,
suggerimenti e messaggi: non pretende di essere il compilatore Rust.
Solo libreria standard di Python 3.
"""
from __future__ import annotations

import argparse
import bisect
import json
import re
import sys
from collections import defaultdict
from pathlib import Path

RADICE = Path(__file__).resolve().parents[1]
SRC = RADICE / "crates" / "os-app" / "src"

# Un commento o un letterale Rust. I gruppi nominati distinguono i letterali
# normali (da cui si leggono i testi) dagli altri token di cui si vuole solo
# conoscere l'estensione.
TOKEN = re.compile(
    r"//[^\n]*|/\*.*?\*/|(?:b|c)?r(?P<he>#*)\"(?P<raw>.*?)\"(?P=he)"
    r"|(?P<norm>\"(?:\\.|[^\"\\])*\")|(?P<char>'(?:\\.|[^'\\])')",
    re.S,
)

# Nomi delle funzioni che disegnano o costruiscono testi visibili. Possono
# essere qualificati (super::button, view::button, PItem::new, ...).
NOMI_UI = {
    "text", "text_center", "text_clip", "text_right", "text_left",
    "label", "button", "checkbox", "radio", "combo", "toggle", "tab",
    "tool", "tool_button", "small_button", "option", "choice",
    "menu_button", "action", "item", "it", "head", "sub", "txt",
    "check", "chip", "spans", "title", "hint", "tooltip", "tip",
    "notice", "prompt", "message", "status", "say", "tell", "ask",
    "warn", "show_msg",
}
# Per questi il testo è il primo argomento.
PRIMO_ARG = {"it", "tr", "head", "item", "title", "txt", "check"}
# Per questi è l'ultimo (il colore, le coordinate, ecc. vengono prima).
ULTIMO_ARG = {"text", "text_center", "text_clip", "text_right", "text_left", "text_width"}
# Per PItem il primo argomento è l'etichetta: il resto è Cmd o figli.
PITEM = {"PItem::new", "PItem::sub", "PItem::head", "PItem::not_yet", "PItem::menu_group"}
# Questi hanno più argomenti visibili (etichetta e suggerimento): si prendono
# tutti i letterali che sono un argomento intero.
TUTTI_GLI_ARG = {
    "button", "label", "checkbox", "radio", "combo", "toggle", "tab",
    "tool", "tool_button", "small_button", "option", "choice", "menu_button",
    "action", "check", "chip", "tooltip", "tip", "notice", "prompt",
    "message", "status", "say", "warn", "ask",
}


def _maschera_codice(s: str) -> str:
    """Sostituisce commenti e letterali con spazi della stessa lunghezza.

    Serve a contare parentesi e virgole senza farsi ingannare dai testi.
    """
    fuori = list(s)
    for m in TOKEN.finditer(s):
        fuori[m.start():m.end()] = " " * (m.end() - m.start())
    return "".join(fuori)


def _letterali(s: str):
    """Yield (start, end, contenuto, tipo) per i letterali di stringa Rust."""
    for m in TOKEN.finditer(s):
        if m.group("norm") is not None:
            yield m.start(), m.end(), m.group("norm")[1:-1], "normale"
        elif m.group("raw") is not None:
            yield m.start(), m.end(), m.group("raw"), "grezzo"


def _attributi_prima(s: str, i: int) -> str:
    """Gli attributi esterni immediatamente prima della posizione i."""
    j = i
    while j > 0 and s[j - 1].isspace():
        j -= 1
    chunks = []
    while j > 0 and s[j - 1] == "]":
        # Trova la parentesi quadra aperta corrispondente, rispettando stringhe.
        depth = 0
        k = j - 1
        while k >= 0:
            if s[k] == "]":
                depth += 1
            elif s[k] == "[":
                depth -= 1
                if depth == 0:
                    break
            k -= 1
        if k <= 0 or s[k - 1] != "#":
            break
        chunks.append(s[k - 1:j])
        j = k - 2
        while j >= 0 and s[j].isspace():
            j -= 1
    return " ".join(reversed(chunks))


def _test_solo(attrs: str) -> bool:
    """Vero per #[cfg(test)] o #[cfg(all(test, ...))]."""
    if re.search(r"#\[cfg\(\s*test\s*\)\]", attrs):
        return True
    return re.search(r"#\[cfg\(\s*all\([^\]]*\btest\b", attrs) is not None


def _intervalli_test(s: str) -> list[tuple[int, int]]:
    """Intervalli di elementi controllati da #[cfg(test)] o cfg(all(test...)).

    Comprende moduli di test in fondo ai file, funzioni e prove sparse. Le
    parentesi si contano sul testo mascherato, quindi i graffi dentro i
    letterali non alterano il risultato.
    """
    mascherato = _maschera_codice(s)
    out = []
    for m in re.finditer(r"#\s*\[", s):
        # trova la ] corrispondente
        depth = 0
        j = m.start()
        while j < len(s):
            if s[j] == "[":
                depth += 1
            elif s[j] == "]":
                depth -= 1
                if depth == 0:
                    j += 1
                    break
            j += 1
        attrs = s[m.start():j]
        if not _test_solo(attrs):
            continue
        k = j
        while k < len(s) and s[k].isspace():
            k += 1
        # altri attributi dopo questo
        while k < len(s) and s.startswith("#[", k):
            depth = 0
            l = k
            while l < len(s):
                if s[l] == "[":
                    depth += 1
                elif s[l] == "]":
                    depth -= 1
                    if depth == 0:
                        l += 1
                        break
                l += 1
            k = l
            while k < len(s) and s[k].isspace():
                k += 1
        if k >= len(s):
            continue
        # trova la fine dell'elemento: ; semplice oppure blocco { ... }
        if s[k] == ";":
            out.append((m.start(), k + 1))
            continue
        # cerca la prima { o ; fuori da parentesi/stringhe, sulla striscia mascherata
        p = k
        while p < len(s) and mascherato[p] not in "{;":
            p += 1
        if p >= len(s):
            continue
        if mascherato[p] == ";":
            out.append((m.start(), p + 1))
            continue
        depth = 0
        q = p
        while q < len(s):
            if mascherato[q] == "{":
                depth += 1
            elif mascherato[q] == "}":
                depth -= 1
                if depth == 0:
                    q += 1
                    break
            q += 1
        out.append((m.start(), min(q, len(s))))
    return out


def _senza_test(s: str) -> str:
    """Sostituisce ogni elemento di test con spazi, conservando gli indici."""
    if "#[cfg" not in s:
        return s
    chars = list(s)
    for a, b in _intervalli_test(s):
        # non copre i ritorni a capo: le righe restano numerate
        for i in range(a, b):
            if chars[i] != "\n":
                chars[i] = " "
    return "".join(chars)


def _moduli_attivi() -> list[Path]:
    """Segue i mod dichiarati in lib.rs e nei moduli (senza test-only)."""
    visti: set[Path] = set()
    coda = [SRC / "lib.rs"]
    mancanti = []
    attr_mod = re.compile(
        r"((?:\s*#\[[^\]]*\]\s*)*)\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+([A-Za-z_]\w*)\s*;",
        re.M,
    )
    while coda:
        p = coda.pop()
        try:
            p = p.resolve()
        except OSError:
            pass
        if p in visti:
            continue
        if not p.exists():
            mancanti.append(str(p))
            continue
        visti.add(p)
        testo = p.read_text(errors="replace")
        base = SRC if p.name == "lib.rs" else (p.parent if p.name == "mod.rs" else p.parent / p.stem)
        for m in attr_mod.finditer(testo):
            attrs, nome = m.group(1), m.group(2)
            if _test_solo(attrs):
                continue
            pa = re.search(r'#\[path\s*=\s*"([^"]+)"', attrs)
            if pa:
                cand = p.parent / pa.group(1)
                if cand.suffix != ".rs":
                    cand = cand.with_suffix(".rs")
            else:
                cand = base / nome
                for c in (cand.with_suffix(".rs"), cand / "mod.rs"):
                    if c.exists():
                        cand = c
                        break
                else:
                    cand = cand.with_suffix(".rs")
            coda.append(cand)
    if mancanti:
        print("Moduli non trovati:", *mancanti, sep="\n  ", file=sys.stderr)
    return sorted(visti)


def _chiamate_e_parentesi(mascherato: str):
    """Mappa ogni '(' -> fine, genitore e nome della chiamata."""
    stack = []
    fine = {}
    genitore = {}
    nome = {}
    for i, ch in enumerate(mascherato):
        if ch == "(":
            genitore[i] = stack[-1] if stack else None
            stack.append(i)
            pre = mascherato[max(0, i - 240):i].rstrip()
            mm = re.search(r"([A-Za-z_]\w*(?:::[A-Za-z_]\w*)*)$", pre)
            nome[i] = mm.group(1) if mm else ""
        elif ch == ")" and stack:
            fine[stack.pop()] = i
    return fine, genitore, nome


def _paren_che_contiene(st: int, opens: list[int], fine: dict, genitore: dict):
    idx = bisect.bisect_right(opens, st) - 1
    while idx >= 0:
        o = opens[idx]
        if fine.get(o, 10**12) > st:
            return o
        p = genitore.get(o)
        if p is None:
            return None
        idx = bisect.bisect_left(opens, p)
    return None


def _argomento_intero(mascherato: str, o: int, st: int, en: int, fine: dict) -> tuple[int, int]:
    """(indice, numero di argomenti) se il letterale occupa tutto un argomento.

    Se il letterale è dentro un'altra espressione (format!, if, ...), non è un
    argomento intero e restituisce (-1, 0).
    """
    depth = 0
    idx = 0
    ultima = o
    for j in range(o + 1, st):
        c = mascherato[j]
        if c in "([{":
            depth += 1
        elif c in ")]}":
            depth -= 1
        elif c == "," and depth == 0:
            ultima = j
            idx += 1
    if mascherato[ultima + 1:st].strip():
        return -1, 0
    # dopo il letterale: solo spazi fino alla virgola o alla chiusura esterna
    depth = 0
    for j in range(en, fine.get(o, len(mascherato))):
        c = mascherato[j]
        if c in "([{":
            depth += 1
        elif c in ")]}":
            depth -= 1
        elif depth == 0 and c in ",)":
            if mascherato[en:j].strip():
                return -1, 0
            break
    # numero di argomenti di primo livello
    depth = 0
    argc = 1
    for j in range(o + 1, fine.get(o, len(mascherato))):
        c = mascherato[j]
        if c in "([{":
            depth += 1
        elif c in ")]}":
            depth -= 1
        elif c == "," and depth == 0:
            argc += 1
    return idx, argc


def _chiamata_ui(mascherato: str, o: int, nome: str, st: int, en: int, fine: dict) -> bool:
    base = nome.split("::")[-1]
    if nome in PITEM:
        if nome == "PItem::menu_group":
            return False
        idx, _ = _argomento_intero(mascherato, o, st, en, fine)
        return idx == 0
    # crate::prefs::text e simili sono ricerche di preferenze, non disegno.
    if "::" in nome and base == "text":
        return False
    if nome not in NOMI_UI and base not in NOMI_UI:
        return False
    idx, argc = _argomento_intero(mascherato, o, st, en, fine)
    if idx < 0:
        return False
    if nome in ("tell",):
        return True
    if base in PRIMO_ARG:
        return idx == 0
    if base in ULTIMO_ARG:
        return idx == argc - 1
    if base in TUTTI_GLI_ARG:
        return True
    if base == "spans":
        return idx == 0
    return False


def _antenati(o, genitore: dict, nomi_call: dict):
    """I nomi delle chiamate che contengono o, dalla più interna in fuori."""
    while o is not None:
        yield nomi_call.get(o, "")
        o = genitore.get(o)


def _testo_umano(v: str, ha_vecchia_traduzione: bool) -> bool:
    """Filtra chiavi tecniche e identificatori interni."""
    if len(v) < 2 or not re.search(r"[A-Za-zÀ-ÿ]", v):
        return False
    if len(v) > 500 or "\n" in v or "\t" in v or "\\" in v:
        return False
    if v.startswith(("visible_", "http", "/", "../", "./")):
        return False
    if ha_vecchia_traduzione:
        return True
    # Le etichette visibili cominciano per maiuscola o contengono uno spazio.
    return bool(re.search(r"[A-ZÀ-Ý]", v) or " " in v)


def _chiave_rust(raw: str) -> str:
    """Decodifica le sequenze Rust semplici che possono stare in una chiave."""
    def sub(m):
        c = m.group(1)
        if c == "n": return "\n"
        if c == "t": return "\t"
        if c == "r": return "\r"
        if c == "0": return "\0"
        if c == "x": return chr(int(m.group(2), 16))
        if c == "u": return chr(int(m.group(3), 16))
        if c == "\n": return ""
        return c
    return re.sub(r"\\(n|t|r|0|x[0-9a-fA-F]{2}|u\{[0-9a-fA-F]+\}|.)", sub, raw)


def _vecchie_tabelle_italiane() -> dict[str, str]:
    """Le traduzioni italiane già presenti (prima della tabella nuova)."""
    out: dict[str, str] = {}
    # ordine: project, production, editing, come language_catalog::read
    for f in ("language_project.tsv", "language_production.tsv", "language_editing.tsv"):
        for linea in (SRC / f).read_text().splitlines():
            if not linea or linea.startswith("#") or linea.startswith("English source\t"):
                continue
            campi = linea.split("\t")
            if len(campi) == 9:
                out.setdefault(campi[0], campi[5])
    for f in ("language.rs", "language_extra.rs"):
        for riga in (SRC / f).read_text().splitlines():
            m = re.match(r'\s*"((?:\\.|[^"\\])*)"\s*=>\s*\[(.*)\],\s*$', riga)
            if not m:
                continue
            voci = re.findall(r'"((?:\\.|[^"\\])*)"', m.group(2))
            if len(voci) == 5:
                out.setdefault(_chiave_rust(m.group(1)), _chiave_rust(voci[4]))
    return out


def _nuova_tabella_italiana() -> dict[str, str]:
    p = SRC / "language_italian.tsv"
    out = {}
    if not p.exists():
        return out
    for i, linea in enumerate(p.read_text().splitlines(), 1):
        if not linea or linea.startswith("#"):
            continue
        campi = linea.split("\t")
        if len(campi) != 2:
            raise SystemExit(f"{p.name}:{i}: servono due colonne separate da TAB")
        out.setdefault(campi[0], campi[1])
    return out


def _candidati():
    """Yield (testo, file, riga, funzione) per i testi visibili trovati."""
    for p in _moduli_attivi():
        grezzo = p.read_text(errors="replace")
        s = _senza_test(grezzo)
        mascherato = _maschera_codice(s)
        fine, genitore, nomi_call = _chiamate_e_parentesi(mascherato)
        opens = sorted(fine)
        visti = set()
        for st, en, v, tipo in _letterali(s):
            if tipo != "normale":
                continue
            if "\n" in v or "\t" in v or "\\" in v or len(v) > 500:
                continue
            if len(v) < 2 or not re.search(r"[A-Za-zÀ-ÿ]", v):
                continue
            o = _paren_che_contiene(st, opens, fine, genitore)
            if o is None:
                continue
            nome = nomi_call.get(o, "")
            base = nome.split("::")[-1]
            visibile = _chiamata_ui(mascherato, o, nome, st, en, fine)
            # Un messaggio può stare in spans(&["..."]) o in Msg::new(...),
            # anche dentro un formato o un vettore: sono comunque parole
            # mostrate nella finestra di conferma.
            if not visibile:
                for a in _antenati(o, genitore, nomi_call):
                    if a.endswith("Msg::new") or a.split("::")[-1] in {"spans", "tell", "ask_discard"}:
                        visibile = True
                        break
            # Campi di una struct o costanti con un nome che dice cosa sono.
            pre = s[max(0, st - 120):st].replace("\n", " ")
            if not visibile and re.search(
                r"\b(?:label|title|hint|tooltip|text|message|description|notice|caption)\s*:\s*$",
                pre,
            ):
                visibile = True
            if not visibile and re.search(
                r"const\s+[A-Z_]*(?:LABEL|TITLE|HINT|TEXT|NOTE|MESSAGE|CAPTION)[A-Z_]*\s*:\s*&str\s*=\s*$",
                pre,
            ):
                visibile = True
            if not visibile and "message = Some(" in pre and pre.rstrip().endswith(("Some(", "format!(")):
                visibile = True
            if not visibile or v in visti:
                continue
            visti.add(v)
            yield v, p.relative_to(RADICE).as_posix(), s.count("\n", 0, st) + 1, nome or base


def _raccogli() -> list[dict]:
    old = _vecchie_tabelle_italiane()
    new = _nuova_tabella_italiana()
    out = []
    gia_visti: set[str] = set()
    for v, file, riga, funzione in _candidati():
        if v in gia_visti:
            continue
        gia_visti.add(v)
        if not _testo_umano(v, v in old):
            continue
        it = old.get(v)
        if it is None:
            it = new.get(v)
        out.append({"testo": v, "file": file, "riga": riga, "funzione": funzione,
                    "italiano": it if it else None})
    # Una voce per testo, nell'ordine del codice (deterministico).
    return sorted(out, key=lambda e: (e["file"], e["riga"], e["testo"]))


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--solo-mancanti", action="store_true", help="stampa soltanto i mancanti")
    ap.add_argument("--json", action="store_true", help="stampa JSON invece del riepilogo")
    args = ap.parse_args()
    voci = _raccogli()
    mancanti = [v for v in voci if not v["italiano"]]
    if args.json:
        print(json.dumps({"totale": len(voci), "tradotti": len(voci) - len(mancanti),
                          "mancanti": mancanti}, ensure_ascii=False, indent=2))
        return 0
    if not args.solo_mancanti:
        con_voce = len(voci) - len(mancanti)
        distinti = sum(1 for e in voci if e["italiano"] is not None and e["italiano"] != e["testo"])
        print(f"Testi visibili: {len(voci)}")
        print(f"Hanno una voce italiana: {con_voce}")
        print(f"Di cui tradotti (diversi dall'inglese): {distinti}")
        print(f"Lasciati in inglese per scelta: {con_voce - distinti}")
        print(f"Mancano: {len(mancanti)}")
        if mancanti:
            print()
    for e in mancanti:
        print(f'{e["file"]}:{e["riga"]}: {e["testo"]}')
    return 0 if not mancanti else 1


if __name__ == "__main__":
    raise SystemExit(main())
