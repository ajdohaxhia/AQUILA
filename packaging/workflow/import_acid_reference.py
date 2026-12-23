#!/usr/bin/env python3
"""Convert an installed Acid V factory bank into local ML Wave user presets."""

import argparse
import collections
import json
import math
import os
from pathlib import Path
import re
import struct
import tempfile


HEADER = b"OSPRESET 1\nplugin=ML Wave\tid=clap:de.michaellane.ml-wave\tformat=clap\n"
PARAMETER = re.compile(rb"(?<!\S)(\d{1,3}) ([A-Za-z_][A-Za-z_0-9,./-]+) (-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?)(?=\s)")
CONTROLS = ("cutoff", "resonance", "env", "decay", "accent", "slide", "drive")
LANES = ("Pitch", "Octave", "Slide", "Velocity", "Vibrato")
ROOT = Path(__file__).resolve().parents[2]


def read_values(source):
    data = source.read_bytes()
    if not data.startswith(b"22 serialization::archive ") or len(data) > 1024 * 1024:
        raise ValueError(f"Unsupported preset archive: {source}")
    result = {key.decode("ascii"): float(value)
              for length, key, value in PARAMETER.findall(data) if int(length) == len(key)}
    if not all(math.isfinite(value) and 0 <= value <= 1 for value in result.values()):
        # Some unrelated metadata shares the same archive syntax. Only the
        # normalized processor parameters are valid inputs to the conversion.
        result = {key: value for key, value in result.items() if math.isfinite(value) and 0 <= value <= 1}
    return result


def convert(values):
    length = 1 + round(63 * values["Sequencer_SeqLength"])
    polymetric = values["Sequencer_PolyMetryOn"] > 0.5
    lane_lengths = {
        key: 1 + round(15 * values[f"Sequencer_PolyMetrySeqLength{lane}"]) if polymetric else length
        for key, lane in zip(LANES, ("Pitch", "Octave", "Slide", "Accent", "Vibrato"))
    }
    def lane(key, index):
        return values[f"Sequencer_ArpSeq_{key}{1 + index % lane_lengths[key]}"]

    steps = []
    vibrato = 0
    for index in range(length):
        pitch = min(11, round(12 * lane("Pitch", index)))
        octave = round(3 * lane("Octave", index))
        gated = values[f"Sequencer_ArpSeq_State{index + 1}"] > 0.5
        steps.append({"offset": pitch + 12 * octave, "gate": gated,
                      "slide": gated and lane("Slide", index) > 0.5,
                      "accent": gated and lane("Velocity", index) > 0.5})
        if gated and lane("Vibrato", index) > 0.5:
            vibrato |= 1 << index
    steps.extend({"offset": 0, "gate": False, "slide": False, "accent": False}
                 for _ in range(64 - length))

    stepped_rate = round(values["Sequencer_RateSynced"] * 5)
    rate = {0: 4, 1: 4, 2: 4, 3: 0, 4: 1, 5: 3}[stepped_rate]
    if round(values["Sequencer_RateControlType"] * 3) == 2:
        rate = 5 if rate == 0 else 2
    decay = values["FilterEnv303_Decay"]
    cutoff = values["FilterEnv303_Cutoff"]
    extended_cutoff = values["FilterEnv303_CutoffExtend"]
    controls = [
        round(350 + cutoff * (395 + 135 * extended_cutoff)),
        round(1000 * values["Filter303_Resonance"]),
        round(1000 * values["FilterEnv303_EnvMod"]),
        round(65 * math.pow(980 / 65, decay)),
        round(1000 * values["VCAEnv303_AccentAmt"]),
        430,
        round(1000 * values["Distortion_Disto_Drive"]),
    ]
    def byte(key):
        return round(255 * values[key])

    # Volume is normalized on a dB scale in the source. Retain its wide range
    # while leaving room above the cutoff and distortion transients.
    sub = values["Osc303_SubOsc_Volume"]
    pattern = {
        "enabled": True, "engine": "enhanced", "oscillator": True, "filter": True,
        "square": values["Osc303_Waveform"] < 0.5, "key": 0, "scale": 7,
        "rate": rate, "steps": steps[:16],
        "voicing": {
            "length": length, "extra_steps": [steps[i:i + 16] for i in (16, 32, 48)],
            "gate": round(255 * (0.14 + 0.80 * values["Sequencer_GateLength"])),
            "swing": byte("Sequencer_ArpSeq_Swing"),
            "coarse": round(24 * values["Osc303_Coarse"]) - 12,
            "cents": round(198 * values["Osc303_Fine"]) - 99,
            "width": byte("Osc303_SquarePW"), "bass": byte("Filter303_BassBoost"),
            "sub_wave": round(2 * values["Osc303_SubOsc_Waveform"]),
            "sub_octave": round(2 * values["Osc303_SubOsc_Octave"]),
            "sub_level": round(255 * math.pow(10, 76 * (sub - 1) / 20)) if sub else 0,
            "accent_attack": byte("VCAEnv303_AccentAttack"),
            "dist_type": round(13 * values["Distortion_Preset"]),
            "dist_mix": byte("Distortion_DryWet"),
            "vibrato": vibrato, "vibrato_rate": byte("Sequencer_Vibrato_RateUnSynced"),
            "vibrato_depth": byte("Sequencer_Vibrato_Amp"),
        },
    }
    return controls, pattern, effects(values)


def effects(values):
    """Map Acid V's four slots to the existing ML Wave modular rack."""
    if values.get("FX_Enable", 1.0) < 0.5:
        return []
    slots = []
    for slot in range(1, 5):
        def raw(key, default=0.0):
            return values.get(f"FX{slot}_{key}", default)

        def scaled(key, default=0.0):
            return round(1000 * raw(key, default))

        module = round(raw("ModuleType") * 17)
        mix = scaled("Dry_Wet")
        if module == 0 or mix == 0 or raw("Bypass", 1.0) < 0.5:
            continue
        if module == 1:
            kind, mode = 5, 0
            knobs = [scaled("Reverb_E_Size", 0.5), scaled("Reverb_Decay", 0.5),
                     scaled("Reverb_Damping", 0.5), scaled("Reverb_Predelay"), 1000]
        elif module in (2, 3, 4):
            kind, mode = 4, 0
            prefix, time = {2: ("Delay", "DelayTimeMs"), 3: ("TapeEcho", "DelayTime"),
                            4: ("OctaverDelay", "DelayTimeMs")}[module]
            mode = int(raw(prefix + "_StereoMode") > 0.5)
            sync = round(raw(prefix + "_RateType", raw(prefix + "_DelayTimeType")) * 3)
            division = 0
            if sync:
                division = (1, 1, 2, 2, 3, 3, 4, 4, 4)[round(raw(prefix + "_DelayTimeSynced", 0.375) * 8)]
                if sync == 2:
                    division = 6 if division <= 2 else 7
                if sync == 3:
                    division = 5
            knobs = [round(1000 * raw(prefix + "_" + time, 0.42) ** 2),
                     scaled(prefix + "_Feedback", 0.4), scaled(prefix + "_LPFreq", 0.7),
                     scaled(prefix + "_StereoWidth", 0.8), division]
        elif module in (5, 6, 17):
            kind, mode = (10, 2) if module == 17 else (3, int(module == 6))
            prefix = {5: "Chorus", 6: "Juno6Chorus", 17: "SuperUnison"}[module]
            knobs = [scaled(prefix + "_Rate", 0.23), scaled(prefix + "_Depth", 0.47),
                     820, 150, 380]
        elif module in (7, 16):
            kind, mode = 8, int(module == 16)
            knobs = [210, scaled("Flanger_DepthFlanger", 0.45),
                     scaled("Flanger_Chorus_Feedback", 0.55), 280, 800]
        elif module == 8:
            kind, mode = 9, 0
            knobs = [190, 580, 420, scaled("Phaser_Feedback", 0.35), 750]
        elif module in (9, 10):
            kind, mode = 2, int(module == 9)
            knobs = [550, 280, 85, 250, 50]
        elif module == 11:
            kind, mode = 1, 5
            knobs = [130, 700, 500, 500, 1000 - scaled("BitCrusher_Bitdepth", 0.55)]
        elif module == 12:
            kind, mode = 7, 0
            knobs = [scaled("MultiFilter_Cutoff", 0.66),
                     scaled("MultiFilter_Resonance", 0.25), 0, 0, 500]
        elif module == 13:
            kind, mode = 6, 0
            knobs = [scaled("ParamEQ_Gain1", 0.5), scaled("ParamEQ_Gain3", 0.5),
                     scaled("ParamEQ_Gain5", 0.5), 300, 600]
        elif module == 14:
            kind, mode = 13, 0
            knobs = [500, scaled("StereoPan_Pan", 0.50), 600, 300, 0]
        else:
            kind, mode = 1, 1
            knobs = [scaled("Distortion_Drive", 0.45),
                     scaled("Distortion_Filter_Cutoff", 0.65), 500, 470, 0]
        slots.append([kind, len(slots), 1, 1, 1, mode, *knobs, mix])
    return slots


def preset(template, name, controls, pattern, slots):
    state = json.loads(template)
    raw = bytes.fromhex(json.loads(state["fields"]["state"]))
    if len(raw) != 4 + 370 * 4:
        raise ValueError("Unexpected ML Wave factory Init schema")
    raw = bytearray(raw + struct.pack("<12i", 0, 1, 0, 1, 0, *controls))
    if slots:
        struct.pack_into("<i", raw, 4 + 128 * 4, 1)
        state["params"]["fx_rack"] = {"i32": 1}
        for slot, settings in enumerate(slots):
            struct.pack_into("<12i", raw, 4 + (129 + slot * 12) * 4, *settings)
            for index, value in enumerate(settings):
                state["params"][f"fx{slot + 1:02d}_{index}"] = {"i32": value}
    state["fields"]["state"] = json.dumps(raw.hex())
    state["fields"]["ml-wave-acid-v1"] = json.dumps(pattern, separators=(",", ":"))
    state["fields"]["lemon-wave-program-v1"] = json.dumps(
        {"bank": "User", "category": "Acid", "name": name}, ensure_ascii=False)
    for key, value in zip(CONTROLS, controls):
        state["params"][f"acid-{key}"] = {"i32": value}
    body = json.dumps(state, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
    return HEADER + struct.pack("<Q", len(body)) + body


def install(path, payload):
    if path.exists():
        if path.read_bytes() == payload:
            return "reused"
        raise FileExistsError(f"Existing preset has different contents: {path}")
    with tempfile.NamedTemporaryFile(mode="wb", dir=path.parent, suffix=".tmp",
                                     delete=False) as output:
        output.write(payload)
        temporary = Path(output.name)
    try:
        os.link(temporary, path)
    finally:
        temporary.unlink()
    return "created"


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("factory", type=Path, help="Installed Acid V Factory preset directory")
    cli.add_argument("output", type=Path, help="ML Wave User Presets/Acid directory")
    args = cli.parse_args()
    init = ROOT / "plugins/lemon-wave/presets/Night Shift/Init/Init.ospreset"
    template = init.read_bytes().split(b"\n", 2)[2][8:]
    sources = sorted(path for path in args.factory.rglob("*") if path.is_file()
                     and path.suffix == "" and not path.name.startswith("."))
    if not sources:
        raise SystemExit("No installed factory presets found")
    bank = {}
    lengths = collections.Counter()
    for source in sources:
        name = "Acid V - " + re.sub(r'[<>:"/\\|?*\x00-\x1f]', "-", source.name).strip(" .")[:43].rstrip(" .")
        path = args.output / f"{name}.ospreset"
        if path in bank:
            raise ValueError(f"Duplicate converted preset name: {name}")
        controls, pattern, slots = convert(read_values(source))
        bank[path] = preset(template, name, controls, pattern, slots)
        lengths[pattern["voicing"]["length"]] += 1
    for path, data in bank.items():
        if path.exists() and path.read_bytes() != data:
            raise FileExistsError(f"Existing preset has different contents: {path}")
    args.output.mkdir(parents=True, exist_ok=True)
    status = collections.Counter(install(path, data) for path, data in bank.items())
    print(json.dumps({"count": len(bank), "result": status, "pattern_lengths": lengths}, sort_keys=True))


if __name__ == "__main__":
    main()
