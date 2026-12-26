// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The factory presets. They are kept as files among those of the other plug-ins, which the test
//! `the_presets_are_the_ones_written_here` writes.

use aquila_synths::proof::Presets;

pub const PRESETS: Presets = &[
    ("Default", &[]),
    ("Tine/Late set", &[("bell", "85"), ("distance", "42"), ("release", "280 ms"), ("bass", "2"), ("treble", "-1"), ("drive", "26"), ("tremolo", "38"), ("rate", "4.6"), ("output", "-0.5")]),
    ("Tine/Glass ballad", &[("bell", "165"), ("hardness", "64"), ("place", "62"), ("distance", "66"), ("decay", "130"), ("release", "520 ms"), ("treble", "4"), ("bass", "-1"), ("drive", "24"), ("chorus", "58"), ("output", "-1.5")]),
    ("Tine/Bark", &[("touch", "-15"), ("hardness", "70"), ("place", "30"), ("distance", "16"), ("drive", "42"), ("treble", "2"), ("bell", "90"), ("chorus", "0"), ("output", "-1")]),
    ("Tine/Side to side", &[("tremolo", "78"), ("rate", "5.4"), ("drive", "32"), ("cabinet", "On"), ("bass", "1"), ("treble", "2"), ("chorus", "0"), ("output", "-1.5")]),
    ("Tine/Slow phaser", &[("phaser", "66"), ("speed", "0.25"), ("drive", "24"), ("bell", "115"), ("distance", "40"), ("chorus", "0"), ("output", "1")]),
    ("Tine/Felt and wood", &[("touch", "20"), ("hardness", "6"), ("bell", "40"), ("noise", "78"), ("distance", "62"), ("treble", "-4"), ("bass", "1"), ("drive", "10"), ("release", "380 ms"), ("chorus", "0"), ("output", "-0.5")]),
    ("Tine/Octave whisper", &[("place", "2"), ("distance", "34"), ("bell", "125"), ("chorus", "32"), ("release", "450 ms"), ("drive", "12"), ("output", "-1")]),
    ("Tine/Small speaker", &[("cabinet", "On"), ("drive", "60"), ("bass", "-2"), ("treble", "3"), ("tremolo", "36"), ("way", "Level"), ("rate", "6"), ("chorus", "0"), ("output", "1")]),
    ("Tine/Dusty loop", &[("treble", "-9"), ("bass", "3"), ("drive", "46"), ("wear", "80"), ("noise", "62"), ("hardness", "30"), ("chorus", "26"), ("release", "160 ms"), ("output", "-1")]),
    ("Tine/Night drive stab", &[("decay", "36"), ("release", "90 ms"), ("distance", "30"), ("drive", "36"), ("chorus", "46"), ("bell", "60"), ("treble", "2"), ("output", "1.5")]),
    ("Reed/Dry and close", &[("model", "Reed"), ("noise", "46"), ("drive", "30"), ("release", "120 ms"), ("bass", "1"), ("chorus", "0"), ("output", "1")]),
    ("Reed/Soul tremolo", &[("model", "Reed"), ("tremolo", "56"), ("way", "Level"), ("rate", "5.8"), ("drive", "42"), ("cabinet", "On"), ("chorus", "0"), ("output", "1")]),
    ("Reed/Kitchen radio", &[("model", "Reed"), ("cabinet", "On"), ("drive", "58"), ("bass", "-5"), ("treble", "4"), ("wear", "50"), ("hardness", "60"), ("chorus", "0"), ("output", "2.5")]),
    ("Reed/Soft verse", &[("model", "Reed"), ("touch", "22"), ("hardness", "20"), ("distance", "78"), ("bell", "70"), ("chorus", "22"), ("treble", "-2"), ("release", "240 ms"), ("drive", "12"), ("output", "3")]),
    ("Reed/On fire", &[("model", "Reed"), ("drive", "84"), ("cabinet", "On"), ("distance", "24"), ("treble", "2"), ("bass", "-3"), ("decay", "130"), ("chorus", "0"), ("output", "0.5")]),
    ("Reed/Hollow pipe", &[("model", "Reed"), ("place", "100"), ("bell", "20"), ("hardness", "16"), ("distance", "30"), ("tremolo", "24"), ("rate", "5.2"), ("way", "Level"), ("decay", "180"), ("release", "260 ms"), ("chorus", "0"), ("output", "0.5")]),
    ("Reed/Swirl", &[("model", "Reed"), ("phaser", "78"), ("speed", "0.55"), ("chorus", "20"), ("drive", "34"), ("output", "2")]),
    ("Reed/Toy box", &[("model", "Reed"), ("bell", "175"), ("hardness", "78"), ("decay", "46"), ("bass", "-8"), ("treble", "3"), ("place", "12"), ("distance", "64"), ("chorus", "0"), ("output", "-4.5")]),
    ("Clav/Sixteenths", &[("model", "Clav"), ("touch", "-12"), ("mute", "10"), ("release", "60 ms"), ("drive", "32"), ("treble", "2"), ("chorus", "0")]),
    ("Clav/Rubber band", &[("model", "Clav"), ("pickups", "Neck"), ("mute", "36"), ("drive", "54"), ("bass", "3"), ("hardness", "42"), ("release", "50 ms"), ("chorus", "0"), ("output", "3")]),
    ("Clav/Thin and mean", &[("model", "Clav"), ("pickups", "Thin"), ("drive", "64"), ("treble", "4"), ("cabinet", "On"), ("release", "60 ms"), ("chorus", "0"), ("output", "-3.5")]),
    ("Clav/Phased strut", &[("model", "Clav"), ("pickups", "Neck"), ("phaser", "88"), ("speed", "1.3"), ("drive", "50"), ("mute", "16"), ("release", "60 ms"), ("chorus", "0")]),
    ("Clav/Parlour", &[("model", "Clav"), ("pickups", "Bridge"), ("bell", "150"), ("hardness", "64"), ("decay", "150"), ("release", "220 ms"), ("drive", "30"), ("chorus", "14"), ("noise", "50"), ("treble", "2"), ("output", "-3")]),
    ("Clav/Under the thumb", &[("model", "Clav"), ("pickups", "Neck"), ("mute", "54"), ("bass", "4"), ("drive", "62"), ("treble", "-3"), ("release", "50 ms"), ("chorus", "0"), ("output", "5.5")]),
    ("Clav/Twelve strings", &[("model", "Clav"), ("pickups", "Bridge"), ("chorus", "88"), ("bell", "140"), ("treble", "3"), ("hardness", "58"), ("decay", "160"), ("release", "300 ms"), ("drive", "18"), ("output", "-3.5")]),
    ("Far out/Under water", &[("phaser", "100"), ("speed", "0.1"), ("chorus", "82"), ("treble", "-6"), ("bell", "50"), ("decay", "200"), ("release", "1.6 s"), ("distance", "40"), ("output", "-0.5")]),
    ("Far out/Frozen lake", &[("place", "92"), ("bell", "190"), ("hardness", "82"), ("distance", "72"), ("decay", "300"), ("release", "4 s"), ("chorus", "64"), ("bass", "-4"), ("noise", "0"), ("drive", "4"), ("output", "-1.5")]),
    ("Far out/Left in the rain", &[("model", "Reed"), ("wear", "100"), ("stretch", "100"), ("noise", "90"), ("drive", "62"), ("bell", "130"), ("cabinet", "On"), ("treble", "-3"), ("chorus", "0"), ("output", "2")]),
    ("Far out/Eighths", &[("tremolo", "100"), ("way", "Level"), ("beat", "1/8"), ("drive", "48"), ("distance", "30"), ("decay", "220"), ("release", "700 ms"), ("chorus", "30"), ("output", "0.5")]),
    ("Far out/Steel island", &[("place", "0"), ("bell", "150"), ("hardness", "92"), ("decay", "46"), ("distance", "20"), ("drive", "56"), ("release", "420 ms"), ("bass", "-4"), ("chorus", "18"), ("output", "4.5")]),
];
