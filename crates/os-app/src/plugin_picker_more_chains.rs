// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Effect chains for everything besides the lead voice, and more voices: written as the vocal ones are, in the language of
//! `vocals`. Each was played on a recording of what it is for and brought back to the level it came in at.

use super::{Band::*, Echoes::*, Ratio::*, Recipe, Step::{self, *}, Time, chamber, double, echo, fet, hall, level, opto, plate, room, DOTTED, EIGHTH, QUARTER, SIXTEENTH};

pub const VOICES: [Recipe; 18] = [
    Recipe { name: "Podcast – Close and Even", words: "speech interview streaming", steps: &[
        Hush(60.), breath!("-28 dB", "12 dB"), rider_smooth!("-18 dB", "7 dB", "-6 dB"), Eq(&[LowCut(75.), Bell(-2., 250.)]), level(-26., 7.1), DeEss(70.), air!("10 kHz", "22%", "16%", "18%", "35%")] },
    Recipe { name: "Audiobook – Warm and Still", words: "speech narration reading", steps: &[
        Hush(60.), breath_gentle!("-32 dB", "11 dB"), rider_smooth!("-20 dB", "6 dB", "-5 dB"), Eq(&[LowCut(65.), Low(1.5, 150.), Bell(-1.5, 3200.)]), Level { threshold: -28., ratio: 2.5, attack: 15., release: 250., gain: 6.8 }, DeEss(65.)] },
    Recipe { name: "Announcer – Big and Loud", words: "radio speech trailer", steps: &[
        Hush(50.), breath!("-28 dB", "10 dB"), rider!("-17 dB", "6 dB", "-6 dB"), Eq(&[LowCut(55.), Low(3., 120.), Bell(-3., 380.), Bell(2.5, 3600.)]), fet(R8, 5., 6., -9.), Fx { effect: "ML Saturator", knobs: &[("Drive", "8 dB"), ("Character", "Soft"), ("Mix", "35%")], mix: 100. }, level(-22., 2.6), DeEss(75.), air!("10 kHz", "28%", "26%", "22%", "40%")] },
    Recipe { name: "Backing Vocals – Behind the Lead", words: "choir harmony", steps: &[
        Hush(40.), Eq(&[LowCut(180.), Bell(-3., 2600.), High(3., 12000.)]), level(-28., 16.2), DeEss(80.), doubler!("4 voices", "20 ms", "10.0 ct", "130%", "42%"), plate(2.4, 0., 26.)] },
    Recipe { name: "Harmonies – Wide Choir", words: "backing stack", steps: &[
        Hush(40.), breath_gentle!("-32 dB", "8 dB"), rider_smooth!("-19 dB", "5 dB", "-4 dB"), Eq(&[LowCut(150.), Bell(-2., 400.)]), level(-27., 8.8), DeEss(80.), air!("20 kHz", "34%", "10%", "10%", "35%"), doubler!("4 voices", "19 ms", "8.5 ct", "135%", "32%"), Fx { effect: "ML Width", knobs: &[("Width", "110%"), ("Mono below", "250 Hz")], mix: 100. }, hall(2.8, 20., 24.)] },
    Recipe { name: "Ad-Libs – Telephone Ping-Pong", words: "throw phone", steps: &[
        Hush(40.), breath!("-29 dB", "9 dB"), rider!("-18 dB", "5 dB", "-5 dB"), Eq(&[LowCut(500.), Bell(4., 1600.), HighCut(3400.)]), Fx { effect: "ML Saturator", knobs: &[("Drive", "14 dB"), ("Character", "Crisp")], mix: 100. }, level(-24., 5.8), echo(EIGHTH, 35., 28., PingPong)] },
    Recipe { name: "Rap Doubles – Thick and Tucked", words: "hip-hop layer", steps: &[
        Hush(40.), Eq(&[LowCut(130.), Bell(-2., 300.), High(-2., 9000.)]), fet(All, 7., 6., -16.), Fx { effect: "ML Saturator", knobs: &[("Drive", "10 dB"), ("Character", "Soft"), ("Mix", "50%")], mix: 100. }, level(-24., 4.9), doubler!("4 voices", "18 ms", "9.0 ct", "125%", "38%")] },
    Recipe { name: "Rock – Edge and Slap", words: "band indie", steps: &[
        Hush(40.), breath!("-28 dB", "10 dB"), rider!("-17 dB", "6 dB", "-6 dB"), Eq(&[LowCut(90.), Bell(-2., 300.), Bell(2.5, 2800.)]), fet(R4, 4., 5., -8.), Fx { effect: "ML Saturator", knobs: &[("Drive", "9 dB"), ("Character", "Crisp"), ("Mix", "40%")], mix: 100. }, level(-20., 6.7), DeEss(70.), air!("10 kHz", "26%", "28%", "12%", "46%"), echo(Time::Ms(105.), 10., 14., Centre), room(0.7, 0., 10.)] },
    Recipe { name: "Metal – Scream in Your Face", words: "growl hardcore", steps: &[
        Hush(40.), Fx { effect: "ML Gate", knobs: &[("Threshold", "-46 dB"), ("Hold", "40 ms"), ("Release", "120 ms"), ("Range", "-40 dB")], mix: 100. }, rider!("-17 dB", "5 dB", "-6 dB"), Eq(&[LowCut(120.), Bell(-4., 480.), Bell(3., 4200.)]), fet(All, 6., 6., -16.), Fx { effect: "ML Saturator", knobs: &[("Drive", "14 dB"), ("Character", "Diode"), ("Mix", "50%")], mix: 100. }, level(-22., 7.6), DeEss(80.), air!("10 kHz", "22%", "30%", "8%", "52%"), room(0.5, 0., 9.)] },
    Recipe { name: "Country – Bright and Honest", words: "folk americana", steps: &[
        Hush(40.), rider_smooth!("-18 dB", "5 dB", "-5 dB"), Eq(&[LowCut(85.), Bell(-2., 350.), Bell(2., 4200.)]), opto(33., 35.), level(-20., 6.5), DeEss(70.), air!("16 kHz", "34%", "20%", "12%", "38%"), plate(1.4, 15., 12.)] },
    Recipe { name: "Gospel – Open and Big", words: "choir worship", steps: &[
        Hush(40.), breath_gentle!("-32 dB", "8 dB"), rider_smooth!("-18 dB", "5 dB", "-5 dB"), Eq(&[LowCut(80.), Bell(-1.5, 300.)]), level(-22., 9.2), DeEss(75.), air!("40 kHz", "40%", "14%", "18%", "32%"), doubler!("2 voices", "14 ms", "6.0 ct", "115%", "18%"), chamber(2.2, 20., 14.), hall(3., 35., 16.)] },
    Recipe { name: "Jazz – Smoky Room", words: "swing club ballad", steps: &[
        Hush(40.), breath_gentle!("-34 dB", "7 dB"), rider_smooth!("-19 dB", "5 dB", "-4 dB"), Eq(&[LowCut(60.), Low(1.5, 180.), High(-1.5, 9000.)]), opto(30., 34.), Tape { hot: 2., dark: 25. }, level(-18., 3.9), air!("20 kHz", "18%", "6%", "28%", "35%"), room(1.1, 5., 14.)] },
    Recipe { name: "Opera – Concert Hall", words: "classical lyric theatre", steps: &[
        Hush(40.), rider_smooth!("-20 dB", "4 dB", "-4 dB"), Eq(&[LowCut(70.)]), Level { threshold: -20., ratio: 1.6, attack: 60., release: 500., gain: 4.6 }, air!("40 kHz", "22%", "6%", "14%", "20%"), hall(3.4, 30., 28.)] },
    Recipe { name: "House – Filtered and Dotted", words: "club edm", steps: &[
        Hush(40.), breath!("-29 dB", "10 dB"), rider!("-17 dB", "5 dB", "-5 dB"), Eq(&[LowCut(200.), Bell(2., 2500.)]), level(-24., 8.3), Fx { effect: "ML Saturator", knobs: &[("Drive", "9 dB"), ("Character", "Soft"), ("Mix", "40%")], mix: 100. }, DeEss(75.), air!("16 kHz", "42%", "26%", "4%", "44%"), doubler!("2 voices", "14 ms", "7.0 ct", "120%", "20%"), echo(DOTTED, 35., 22., PingPong), plate(1.8, 10., 16.)] },
    Recipe { name: "Reggaeton – Tuned and Bright", words: "latin perreo", steps: &[
        Hush(40.), breath!("-29 dB", "10 dB"), rider!("-17 dB", "5 dB", "-5 dB"), Tune(95.), Eq(&[LowCut(95.), Bell(-3., 280.)]), fet(R8, 6., 6., -9.), level(-20., 6.2), DeEss(80.), air!("16 kHz", "42%", "24%", "8%", "45%"), echo(EIGHTH, 20., 12., Centre), plate(1.6, 10., 14.)] },
    Recipe { name: "Afrobeats – Smooth Space", words: "amapiano african", steps: &[
        Hush(40.), rider!("-18 dB", "5 dB", "-5 dB"), Tune(75.), Eq(&[LowCut(85.), Bell(-2., 300.)]), opto(34., 35.), level(-20., 8.7), DeEss(75.), air!("20 kHz", "36%", "16%", "14%", "38%"), doubler!("2 voices", "14 ms", "6.0 ct", "115%", "22%"), echo(QUARTER, 22., 12., PingPong), hall(2., 20., 14.)] },
    Recipe { name: "Spoken Word – Old Radio", words: "vintage gramophone", steps: &[
        Hush(40.), breath!("-30 dB", "9 dB"), rider_smooth!("-18 dB", "5 dB", "-5 dB"), Eq(&[LowCut(350.), Bell(5., 1500.), HighCut(3600.)]), Fx { effect: "ML Saturator", knobs: &[("Drive", "12 dB"), ("Character", "Diode"), ("Mix", "60%")], mix: 100. }, Tape { hot: 4., dark: 40. }, level(-24., 5.)] },
    Recipe { name: "Whisper – Right by the Ear", words: "asmr breathy", steps: &[
        Hush(40.), Eq(&[LowCut(100.), Bell(-2., 350.)]), Level { threshold: -38., ratio: 2.5, attack: 5., release: 150., gain: 15.4 }, DeEss(90.), air!("40 kHz", "42%", "12%", "22%", "30%"), room(0.5, 0., 6.)] },
];

pub const DRUMS: [Recipe; 20] = [
    Recipe { name: "Kick – Tight and Punchy", words: "bass drum rock", steps: &[
        Eq(&[LowCut(30.), Low(2., 60.), Bell(-5., 350.), Bell(3.5, 4000.)]), Fx { effect: "ML Transient Processor", knobs: &[("Transient range", "Full band"), ("Attack", "20%"), ("Release", "-30%"), ("Gain", "0 dB")], mix: 100. }, Fx { effect: "ML Soft Clipper", knobs: &[("Threshold", "-6 dB"), ("Oversampling", "4x")], mix: 100. }, Fx { effect: "ML Gain", knobs: &[("Gain", "0.1 dB")], mix: 100. }] },
    Recipe { name: "Kick – Deep and Round", words: "bass drum soul hip-hop", steps: &[
        Eq(&[Low(3., 60.), Bell(-3., 420.), High(-3., 7000.)]), Fx { effect: "ML Low End", knobs: &[("Range", "80 Hz"), ("Octave below", "-20 dB"), ("Harmonics", "25%")], mix: 100. }, Fx { effect: "ML Bus Comp", knobs: &[("Threshold", "-18 dB"), ("Ratio", "2:1"), ("Attack ms", "30"), ("Release s", "Auto"), ("Makeup", "0.2 dB")], mix: 100. }] },
    Recipe { name: "Kick – Click for Metal", words: "bass drum double", steps: &[
        Fx { effect: "ML Gate", knobs: &[("Threshold", "-34 dB"), ("Hold", "60 ms"), ("Release", "90 ms"), ("Range", "-40 dB")], mix: 100. }, Eq(&[LowCut(40.), Bell(-7., 420.), Bell(7., 5500.)]), Fx { effect: "ML Transient Processor", knobs: &[("Transient range", "Full band"), ("Attack", "30%"), ("Release", "-40%"), ("Gain", "0 dB")], mix: 100. }, Fx { effect: "ML Soft Clipper", knobs: &[("Threshold", "-6 dB"), ("Oversampling", "4x")], mix: 100. }, Fx { effect: "ML Gain", knobs: &[("Gain", "1.1 dB")], mix: 100. }] },
    Recipe { name: "Kick – Club Weight", words: "bass drum house techno 909", steps: &[
        Eq(&[LowCut(25.), Bell(-3., 300.)]), Fx { effect: "ML Saturator", knobs: &[("Drive", "10 dB"), ("Character", "Soft"), ("Mix", "60%")], mix: 100. }, Fx { effect: "ML Low End", knobs: &[("Range", "70 Hz"), ("Octave below", "-14 dB"), ("Harmonics", "30%")], mix: 100. }, Fx { effect: "ML Soft Clipper", knobs: &[("Threshold", "-5 dB"), ("Oversampling", "4x")], mix: 100. }, Fx { effect: "ML Gain", knobs: &[("Gain", "1.8 dB")], mix: 100. }] },
    Recipe { name: "Snare – Crack and Body", words: "rock pop funk", steps: &[
        Eq(&[LowCut(90.), Bell(3., 200.), Bell(-3., 600.), High(4., 5000.)]), Fx { effect: "ML Transient Processor", knobs: &[("Transient range", "Full band"), ("Attack", "15%"), ("Release", "10%"), ("Gain", "0 dB")], mix: 100. }, Fx { effect: "ML Bus Comp", knobs: &[("Threshold", "-26 dB"), ("Ratio", "4:1"), ("Attack ms", "10"), ("Release s", "0.3"), ("Makeup", "-0.5 dB")], mix: 100. }] },
    Recipe { name: "Snare – Big Plate", words: "eighties ballad gated", steps: &[
        Eq(&[LowCut(100.), Bell(2., 220.), High(3., 7000.)]), Fx { effect: "ML Bus Comp", knobs: &[("Threshold", "-26 dB"), ("Ratio", "4:1"), ("Attack ms", "3"), ("Release s", "0.3"), ("Makeup", "4.8 dB")], mix: 100. }, plate(1.9, 10., 32.)] },
    Recipe { name: "Snare – Fat and Dry", words: "seventies soul", steps: &[
        Eq(&[LowCut(70.), Low(4., 200.), Bell(-2., 900.), High(-3., 9000.)]), Fx { effect: "ML Saturator", knobs: &[("Drive", "12 dB"), ("Character", "Soft"), ("Even", "30%")], mix: 100. }, Fx { effect: "ML Transient Processor", knobs: &[("Transient range", "Full band"), ("Attack", "0%"), ("Release", "-35%"), ("Gain", "0 dB")], mix: 100. }, Fx { effect: "ML Gain", knobs: &[("Gain", "3.1 dB")], mix: 100. }] },
    Recipe { name: "Clap – Wide and Bright", words: "trap house", steps: &[
        Eq(&[LowCut(250.), Bell(2., 1200.), High(3., 8000.)]), Fx { effect: "ML Saturator", knobs: &[("Drive", "8 dB"), ("Character", "Crisp"), ("Mix", "50%")], mix: 100. }, Fx { effect: "ML Width", knobs: &[("Width", "110%"), ("Mono below", "250 Hz")], mix: 100. }, room(0.9, 0., 22.), Fx { effect: "ML Gain", knobs: &[("Gain", "-3.4 dB")], mix: 100. }] },
    Recipe { name: "Hats – Crisp and Quiet", words: "hi-hat shaker", steps: &[
        Eq(&[LowCut(350.), Bell(-2., 3500.), High(2., 11000.)]), Fx { effect: "ML Transient Processor", knobs: &[("Transient range", "Full band"), ("Attack", "10%"), ("Release", "-20%"), ("Gain", "0 dB")], mix: 100. }, Fx { effect: "ML Gain", knobs: &[("Gain", "-0.3 dB")], mix: 100. }] },
    Recipe { name: "Cymbals – Smooth and Open", words: "overheads ride crash", steps: &[
        Eq(&[LowCut(250.), Bell(-3., 3200.), High(1.5, 12000.)]), Fx { effect: "ML Bus Comp", knobs: &[("Threshold", "-24 dB"), ("Ratio", "2:1"), ("Attack ms", "30"), ("Release s", "Auto"), ("Makeup", "1.1 dB")], mix: 100. }, Fx { effect: "ML Width", knobs: &[("Width", "60%"), ("Mono below", "300 Hz")], mix: 100. }] },
    Recipe { name: "Toms – Round and Big", words: "fill rock", steps: &[
        Fx { effect: "ML Gate", knobs: &[("Threshold", "-36 dB"), ("Hold", "200 ms"), ("Release", "400 ms"), ("Range", "-40 dB")], mix: 100. }, Eq(&[LowCut(50.), Low(3., 110.), Bell(-6., 450.), Bell(3., 4500.)]), Fx { effect: "ML Transient Processor", knobs: &[("Transient range", "Full band"), ("Attack", "15%"), ("Release", "0%"), ("Gain", "0 dB")], mix: 100. }, room(1.2, 0., 14.), Fx { effect: "ML Gain", knobs: &[("Gain", "0.6 dB")], mix: 100. }] },
    Recipe { name: "Drum Bus – Glue", words: "group cohesion", steps: &[
        Fx { effect: "ML Bus Comp", knobs: &[("Threshold", "-22 dB"), ("Ratio", "4:1"), ("Attack ms", "30"), ("Release s", "0.1"), ("Makeup", "2.9 dB")], mix: 100. }, Fx { effect: "ML Saturator", knobs: &[("Drive", "5 dB"), ("Character", "Soft"), ("Even", "20%")], mix: 100. }] },
    Recipe { name: "Drum Bus – Smashed in Parallel", words: "new york compression", steps: &[
        Fx { effect: "ML Bus Comp", knobs: &[("Threshold", "-36 dB"), ("Ratio", "10:1"), ("Attack ms", "0.3"), ("Release s", "0.1"), ("Makeup", "12 dB"), ("Mix", "40%")], mix: 100. }, Eq(&[LowCut(30.), High(2., 9000.)]), Fx { effect: "ML Gain", knobs: &[("Gain", "2.6 dB")], mix: 100. }] },
    Recipe { name: "Drum Bus – Trap Loud", words: "808 hip-hop", steps: &[
        Fx { effect: "ML Low End", knobs: &[("Range", "70 Hz"), ("Octave below", "Off"), ("Harmonics", "25%")], mix: 100. }, Fx { effect: "ML Soft Clipper", knobs: &[("Threshold", "-4 dB"), ("Oversampling", "4x")], mix: 100. }, Eq(&[Bell(-2., 350.), High(3., 9000.)]), Fx { effect: "ML Gain", knobs: &[("Gain", "-0.4 dB")], mix: 100. }] },
    Recipe { name: "Drum Bus – Lo-Fi Dust", words: "boom bap tape vinyl", steps: &[
        Eq(&[LowCut(50.), Low(2., 120.), HighCut(7000.)]), Fx { effect: "ML Saturator", knobs: &[("Drive", "9 dB"), ("Character", "Diode"), ("Mix", "50%")], mix: 100. }, Tape { hot: 5., dark: 45. }, Fx { effect: "ML Bus Comp", knobs: &[("Threshold", "-22 dB"), ("Ratio", "4:1"), ("Attack ms", "10"), ("Release s", "0.3"), ("Makeup", "4.6 dB")], mix: 100. }] },
    Recipe { name: "Drum Bus – Rock Room", words: "live kit ambience", steps: &[
        Fx { effect: "ML Transient Processor", knobs: &[("Transient range", "Full band"), ("Attack", "10%"), ("Release", "15%"), ("Gain", "0 dB")], mix: 100. }, Fx { effect: "ML Bus Comp", knobs: &[("Threshold", "-22 dB"), ("Ratio", "4:1"), ("Attack ms", "10"), ("Release s", "0.3"), ("Makeup", "0 dB")], mix: 100. }, room(0.9, 0., 22.), Eq(&[Bell(-2., 400.), High(2., 8000.)]), Fx { effect: "ML Gain", knobs: &[("Gain", "4.3 dB")], mix: 100. }] },
    Recipe { name: "Drum Bus – Jazz, Barely There", words: "brushes swing soft", steps: &[
        Eq(&[LowCut(35.), High(1.5, 10000.)]), Tape { hot: 1., dark: 15. }, Fx { effect: "ML Bus Comp", knobs: &[("Threshold", "-20 dB"), ("Ratio", "2:1"), ("Attack ms", "30"), ("Release s", "Auto"), ("Makeup", "0.2 dB")], mix: 100. }, room(0.8, 0., 10.)] },
    Recipe { name: "Drum Bus – House Pump", words: "club disco four", steps: &[
        Fx { effect: "ML Low End", knobs: &[("Range", "60 Hz"), ("Octave below", "-18 dB"), ("Harmonics", "15%")], mix: 100. }, Fx { effect: "ML Bus Comp", knobs: &[("Threshold", "-26 dB"), ("Ratio", "4:1"), ("Attack ms", "30"), ("Release s", "0.1"), ("Makeup", "0 dB")], mix: 100. }, Fx { effect: "ML Soft Clipper", knobs: &[("Threshold", "-5 dB"), ("Oversampling", "4x")], mix: 100. }, Eq(&[High(2.5, 9000.)]), Fx { effect: "ML Gain", knobs: &[("Gain", "4.0 dB")], mix: 100. }] },
    Recipe { name: "Drum Bus – Breakbeat Crunch", words: "jungle dnb big beat", steps: &[
        Fx { effect: "ML Saturator", knobs: &[("Drive", "18 dB"), ("Character", "Crisp"), ("Mix", "45%")], mix: 100. }, Fx { effect: "ML Transient Processor", knobs: &[("Transient range", "Full band"), ("Attack", "15%"), ("Release", "-20%"), ("Gain", "0 dB")], mix: 100. }, Fx { effect: "ML Bus Comp", knobs: &[("Threshold", "-20 dB"), ("Ratio", "4:1"), ("Attack ms", "3"), ("Release s", "0.1"), ("Makeup", "5.2 dB")], mix: 100. }, Eq(&[LowCut(35.), Bell(-2., 500.)])] },
    Recipe { name: "Percussion – Bright and Wide", words: "latin conga shaker", steps: &[
        Eq(&[LowCut(120.), Bell(-2., 500.), High(3., 7000.)]), Fx { effect: "ML Transient Processor", knobs: &[("Transient range", "Full band"), ("Attack", "15%"), ("Release", "0%"), ("Gain", "0 dB")], mix: 100. }, Fx { effect: "ML Width", knobs: &[("Width", "70%"), ("Mono below", "250 Hz")], mix: 100. }, room(0.8, 0., 12.), Fx { effect: "ML Gain", knobs: &[("Gain", "-0.5 dB")], mix: 100. }] },
];

pub const BASSES: [Recipe; 10] = [
    Recipe { name: "Fingers – Even and Round", words: "electric soul r&b", steps: &[
        Eq(&[LowCut(35.), Bell(-3., 260.), Bell(2., 900.)]), Level { threshold: -24., ratio: 4., attack: 12., release: 160., gain: 8.1 }, Fx { effect: "ML Low End", knobs: &[("Range", "90 Hz"), ("Octave below", "Off"), ("Harmonics", "15%")], mix: 100. }] },
    Recipe { name: "Pick – Rock Grind", words: "electric punk", steps: &[
        Eq(&[LowCut(40.), Bell(-3., 300.), Bell(3., 1500.)]), Fx { effect: "ML Saturator", knobs: &[("Drive", "16 dB"), ("Character", "Crisp"), ("Focus", "+30%"), ("Mix", "45%")], mix: 100. }, Fx { effect: "ML Bus Comp", knobs: &[("Threshold", "-24 dB"), ("Ratio", "4:1"), ("Attack ms", "10"), ("Release s", "0.3"), ("Makeup", "6.8 dB")], mix: 100. }] },
    Recipe { name: "Slap – Bright and Tight", words: "electric funk", steps: &[
        Eq(&[LowCut(40.), Low(3., 90.), Bell(-4., 450.), High(4., 3500.)]), fet(R4, 5., 6., -8.), Level { threshold: -22., ratio: 3., attack: 8., release: 120., gain: 0.9 }] },
    Recipe { name: "Upright – Woody Room", words: "double acoustic jazz", steps: &[
        Eq(&[LowCut(40.), Bell(-2.5, 420.), Bell(2.5, 2800.)]), opto(32., 34.), room(0.6, 0., 10.), Fx { effect: "ML Gain", knobs: &[("Gain", "-0.5 dB")], mix: 100. }] },
    Recipe { name: "Fretless – Slow Chorus", words: "electric ballad", steps: &[
        Eq(&[LowCut(35.), Bell(2.5, 700.), High(-2., 6000.)]), Level { threshold: -24., ratio: 3., attack: 15., release: 200., gain: 11.5 }, double(9., 45.), plate(1.6, 10., 12.)] },
    Recipe { name: "Synth Bass – Thick and Wide", words: "analog reese", steps: &[
        Fx { effect: "ML Saturator", knobs: &[("Drive", "12 dB"), ("Character", "Soft"), ("Mix", "60%")], mix: 100. }, Fx { effect: "ML Low End", knobs: &[("Range", "90 Hz"), ("Octave below", "-10 dB"), ("Harmonics", "20%")], mix: 100. }, Fx { effect: "ML Width", knobs: &[("Width", "70%"), ("Mono below", "220 Hz")], mix: 100. }, Fx { effect: "ML Bus Comp", knobs: &[("Threshold", "-22 dB"), ("Ratio", "4:1"), ("Attack ms", "10"), ("Release s", "0.3"), ("Makeup", "5.0 dB")], mix: 100. }] },
    Recipe { name: "Synth Bass – Squelch and Drive", words: "acid 303", steps: &[
        Fx { effect: "ML Saturator", knobs: &[("Drive", "18 dB"), ("Character", "Crisp"), ("Mix", "60%")], mix: 100. }, Eq(&[LowCut(40.), Bell(3., 1200.)]), Level { threshold: -20., ratio: 3., attack: 5., release: 100., gain: 7.2 }, echo(DOTTED, 25., 12., Centre)] },
    Recipe { name: "Sub – Clean and Steady", words: "808 deep", steps: &[
        Eq(&[LowCut(25.), HighCut(500.)]), Level { threshold: -20., ratio: 4., attack: 15., release: 150., gain: 5.1 }] },
    Recipe { name: "808 – Heard on Small Speakers", words: "trap phone sub", steps: &[
        Fx { effect: "ML Low End", knobs: &[("Range", "90 Hz"), ("Octave below", "Off"), ("Harmonics", "70%")], mix: 100. }, Fx { effect: "ML Saturator", knobs: &[("Drive", "9 dB"), ("Character", "Soft"), ("Even", "40%"), ("Mix", "50%")], mix: 100. }, Fx { effect: "ML Soft Clipper", knobs: &[("Threshold", "-4 dB"), ("Oversampling", "4x")], mix: 100. }, Fx { effect: "ML Gain", knobs: &[("Gain", "0.1 dB")], mix: 100. }] },
    Recipe { name: "808 – Distorted", words: "trap rage phonk sub", steps: &[
        Fx { effect: "ML Saturator", knobs: &[("Drive", "22 dB"), ("Character", "Diode"), ("Mix", "75%")], mix: 100. }, Eq(&[LowCut(28.), HighCut(6500.)]), Fx { effect: "ML Soft Clipper", knobs: &[("Threshold", "-4 dB"), ("Oversampling", "4x")], mix: 100. }, Fx { effect: "ML Gain", knobs: &[("Gain", "3.3 dB")], mix: 100. }] },
];

pub const GUITARS: [Recipe; 18] = [
    Recipe { name: "Clean – Jangle and Chorus", words: "electric indie dream", steps: &[
        Eq(&[LowCut(110.), Bell(-2., 350.), Bell(3., 4500.)]), Level { threshold: -26., ratio: 3., attack: 10., release: 150., gain: 7.2 }, double(8., 45.), plate(1.8, 10., 16.)] },
    Recipe { name: "Clean – Tight Funk", words: "electric disco rhythm", steps: &[
        Eq(&[LowCut(140.), Bell(-3., 400.), Bell(3., 3200.)]), fet(R4, 4., 6., -8.), Fx { effect: "ML Transient Processor", knobs: &[("Transient range", "Full band"), ("Attack", "15%"), ("Release", "0%"), ("Gain", "0 dB")], mix: 100. }, Fx { effect: "ML Gain", knobs: &[("Gain", "-1.1 dB")], mix: 100. }] },
    Recipe { name: "Clean – Endless Ambience", words: "electric post-rock swell", steps: &[
        Eq(&[LowCut(100.), High(1.5, 6000.)]), Level { threshold: -28., ratio: 3., attack: 20., release: 300., gain: 10. }, double(7., 35.), echo(DOTTED, 45., 35., PingPong), hall(6., 30., 45.)] },
    Recipe { name: "Blues – Edge of Breakup", words: "electric tube", steps: &[
        Eq(&[LowCut(90.), Bell(3., 900.)]), Fx { effect: "ML Saturator", knobs: &[("Drive", "18 dB"), ("Character", "Soft"), ("Even", "50%")], mix: 100. }, Eq(&[LowCut(90.), Bell(2., 2600.), HighCut(4800.)]), Level { threshold: -22., ratio: 2.5, attack: 15., release: 200., gain: 0.2 }, room(0.8, 5., 14.)] },
    Recipe { name: "Rock – Crunchy Rhythm", words: "electric overdrive", steps: &[
        Eq(&[LowCut(110.), Bell(3., 1000.)]), Fx { effect: "ML Saturator", knobs: &[("Drive", "22 dB"), ("Character", "Crisp"), ("Even", "25%")], mix: 100. }, Eq(&[LowCut(90.), Bell(2., 2600.), HighCut(4800.)]), Fx { effect: "ML Bus Comp", knobs: &[("Threshold", "-22 dB"), ("Ratio", "4:1"), ("Attack ms", "10"), ("Release s", "0.3"), ("Makeup", "3.1 dB")], mix: 100. }, room(0.6, 0., 8.)] },
    Recipe { name: "Metal – Tight Wall", words: "electric high gain djent", steps: &[
        Fx { effect: "ML Gate", knobs: &[("Threshold", "-44 dB"), ("Hold", "30 ms"), ("Release", "60 ms"), ("Range", "-70 dB")], mix: 100. }, Eq(&[LowCut(120.), Bell(5., 1100.)]), Fx { effect: "ML Saturator", knobs: &[("Drive", "34 dB"), ("Character", "Diode")], mix: 100. }, Eq(&[LowCut(80.), Low(3., 120.), Bell(-4., 500.), HighCut(5200.)]), Fx { effect: "ML Soft Clipper", knobs: &[("Threshold", "-6 dB"), ("Oversampling", "4x")], mix: 100. }, Fx { effect: "ML Gain", knobs: &[("Gain", "0.4 dB")], mix: 100. }] },
    Recipe { name: "Lead – Singing Sustain", words: "electric solo overdrive", steps: &[
        fet(R8, 5., 6., -8.), Eq(&[LowCut(110.), Bell(4., 1100.)]), Fx { effect: "ML Saturator", knobs: &[("Drive", "26 dB"), ("Character", "Soft"), ("Even", "35%")], mix: 100. }, Eq(&[LowCut(90.), Bell(2., 2600.), HighCut(4800.)]), echo(Time::Ms(380.), 25., 18., Centre), hall(1.9, 20., 16.), Fx { effect: "ML Gain", knobs: &[("Gain", "-1.9 dB")], mix: 100. }] },
    Recipe { name: "Fuzz – Thick and Wild", words: "electric stoner psychedelic", steps: &[
        Fx { effect: "ML Saturator", knobs: &[("Drive", "26 dB"), ("Character", "Fold"), ("Even", "40%")], mix: 100. }, Eq(&[LowCut(80.), Bell(-2., 3500.), HighCut(3600.)]), Level { threshold: -22., ratio: 3., attack: 10., release: 150., gain: 1.8 }, plate(1.4, 5., 12.)] },
    Recipe { name: "Surf – Dripping Spring", words: "electric sixties reverb", steps: &[
        Eq(&[LowCut(120.), Bell(3., 2800.), High(2., 6000.)]), Fx { effect: "ML Saturator", knobs: &[("Drive", "10 dB"), ("Character", "Soft"), ("Mix", "50%")], mix: 100. }, plate(2.6, 0., 48.), Fx { effect: "ML Gain", knobs: &[("Gain", "-2.9 dB")], mix: 100. }] },
    Recipe { name: "Shoegaze – Wall of Sound", words: "electric noise dream", steps: &[
        Fx { effect: "ML Saturator", knobs: &[("Drive", "24 dB"), ("Character", "Crisp"), ("Even", "20%")], mix: 100. }, Eq(&[LowCut(90.), Bell(2., 2600.), HighCut(4800.)]), double(14., 60.), hall(6.5, 10., 60.), Level { threshold: -24., ratio: 3., attack: 10., release: 300., gain: 5.2 }] },
    Recipe { name: "Dub – Skank and Echo", words: "electric reggae ska", steps: &[
        Eq(&[LowCut(260.), Bell(3., 1500.), HighCut(6000.)]), echo(DOTTED, 55., 40., Worn), plate(2., 0., 16.), Fx { effect: "ML Gain", knobs: &[("Gain", "0.4 dB")], mix: 100. }] },
    Recipe { name: "Jazz Box – Dark and Close", words: "electric swing hollow", steps: &[
        Eq(&[LowCut(70.), Bell(1.5, 250.), HighCut(5500.)]), opto(30., 34.), room(0.7, 5., 10.), Fx { effect: "ML Gain", knobs: &[("Gain", "-1.2 dB")], mix: 100. }] },
    Recipe { name: "Psychedelic – Slow Phaser", words: "electric seventies", steps: &[
        Eq(&[LowCut(90.)]), Fx { effect: "ML Saturator", knobs: &[("Drive", "10 dB"), ("Character", "Soft"), ("Mix", "60%")], mix: 100. }, Preset { effect: "Lemon Phaser", preset: "Classic", mix: 100. }, echo(Time::Ms(420.), 30., 18., Worn), Fx { effect: "ML Gain", knobs: &[("Gain", "-0.5 dB")], mix: 100. }] },
    Recipe { name: "Rotary – Swirling Clean", words: "electric cabinet leslie", steps: &[
        Eq(&[LowCut(90.)]), Fx { effect: "ML Rotor", knobs: &[("Speed", "Slow"), ("Drive", "6 dB")], mix: 100. }, plate(1.4, 0., 10.), Fx { effect: "ML Gain", knobs: &[("Gain", "0.6 dB")], mix: 100. }] },
    Recipe { name: "Acoustic – Strummed and Bright", words: "folk pop steel", steps: &[
        Eq(&[LowCut(110.), Bell(-3., 230.), High(3., 9000.)]), Fx { effect: "ML Bus Comp", knobs: &[("Threshold", "-26 dB"), ("Ratio", "2:1"), ("Attack ms", "10"), ("Release s", "0.3"), ("Makeup", "5.6 dB")], mix: 100. }, plate(1.2, 10., 10.)] },
    Recipe { name: "Acoustic – Fingers Up Close", words: "folk fingerstyle steel", steps: &[
        Eq(&[LowCut(75.), Bell(-2.5, 300.), Bell(2., 5000.)]), opto(30., 34.), room(0.7, 0., 9.), Fx { effect: "ML Gain", knobs: &[("Gain", "-1.0 dB")], mix: 100. }] },
    Recipe { name: "Acoustic – Sparkling and Wide", words: "folk twelve-string", steps: &[
        Eq(&[LowCut(120.), Bell(-2., 400.)]), Excite(20.), double(5., 25.), hall(2.2, 20., 18.), Fx { effect: "ML Gain", knobs: &[("Gain", "5.3 dB")], mix: 100. }] },
    Recipe { name: "Nylon – Soft Hall", words: "classical flamenco bossa", steps: &[
        Eq(&[LowCut(70.), Bell(-1.5, 350.), High(1.5, 7000.)]), Level { threshold: -26., ratio: 2., attack: 20., release: 300., gain: 6.4 }, hall(2.4, 20., 20.)] },
];

pub const INSTRUMENTS: [Recipe; 30] = [
    Recipe { name: "Piano – Bright and Present", words: "grand pop dance", steps: &[
        Eq(&[LowCut(60.), Bell(-3., 320.), High(3.5, 6000.)]), Fx { effect: "ML Bus Comp", knobs: &[("Threshold", "-24 dB"), ("Ratio", "4:1"), ("Attack ms", "10"), ("Release s", "0.3"), ("Makeup", "6.4 dB")], mix: 100. }, plate(1.4, 5., 10.)] },
    Recipe { name: "Piano – Soft Ballad", words: "grand slow", steps: &[
        Eq(&[LowCut(45.), Low(1.5, 180.), High(-2., 6000.)]), Level { threshold: -26., ratio: 2., attack: 25., release: 350., gain: 6. }, hall(2.8, 25., 24.)] },
    Recipe { name: "Piano – Felt and Close", words: "upright neoclassical intimate", steps: &[
        Eq(&[LowCut(50.), Low(2., 200.), HighCut(4500.)]), Tape { hot: 3., dark: 35. }, Level { threshold: -28., ratio: 2.5, attack: 15., release: 250., gain: 5.7 }, room(0.9, 0., 14.)] },
    Recipe { name: "Piano – House Stabs", words: "club rave korg", steps: &[
        Eq(&[LowCut(140.), Bell(3., 2200.)]), fet(R8, 5., 6., -8.), Fx { effect: "ML Saturator", knobs: &[("Drive", "8 dB"), ("Character", "Crisp"), ("Mix", "40%")], mix: 100. }, plate(1., 0., 12.), Fx { effect: "ML Gain", knobs: &[("Gain", "-4.1 dB")], mix: 100. }] },
    Recipe { name: "Piano – Dusty Loop", words: "lo-fi hip-hop sample", steps: &[
        Eq(&[LowCut(110.), HighCut(3800.)]), Fx { effect: "ML Saturator", knobs: &[("Drive", "8 dB"), ("Character", "Diode"), ("Mix", "50%")], mix: 100. }, Tape { hot: 5., dark: 50. }, Level { threshold: -24., ratio: 4., attack: 8., release: 150., gain: 4. }] },
    Recipe { name: "Electric Piano – Slow Phaser", words: "rhodes soul tine", steps: &[
        Eq(&[LowCut(60.), Bell(-2., 300.)]), Preset { effect: "Lemon Phaser", preset: "Subtle", mix: 100. }, Fx { effect: "ML Saturator", knobs: &[("Drive", "8 dB"), ("Character", "Soft"), ("Mix", "60%")], mix: 100. }, plate(1.6, 10., 12.), Fx { effect: "ML Gain", knobs: &[("Gain", "0.9 dB")], mix: 100. }] },
    Recipe { name: "Electric Piano – Drifting Sides", words: "rhodes tremolo pan tine", steps: &[
        Eq(&[LowCut(60.), High(2., 5000.)]), Fx { effect: "ML Orbit", knobs: &[("Turn", "1.5 s"), ("Width", "70%"), ("Room", "10%")], mix: 100. }, double(6., 25.), hall(2., 15., 14.), Fx { effect: "ML Gain", knobs: &[("Gain", "6.3 dB")], mix: 100. }] },
    Recipe { name: "Electric Piano – Growling Reed", words: "wurlitzer soul rock", steps: &[
        Eq(&[LowCut(90.), Bell(3., 1200.)]), Fx { effect: "ML Saturator", knobs: &[("Drive", "18 dB"), ("Character", "Soft"), ("Even", "50%")], mix: 100. }, Fx { effect: "ML Bus Comp", knobs: &[("Threshold", "-24 dB"), ("Ratio", "4:1"), ("Attack ms", "10"), ("Release s", "0.3"), ("Makeup", "2.2 dB")], mix: 100. }, room(0.6, 0., 10.)] },
    Recipe { name: "Clav – Snappy Funk", words: "clavinet wah", steps: &[
        Eq(&[LowCut(110.), Bell(-3., 450.), Bell(3.5, 2600.)]), fet(R4, 4., 6., -8.), Fx { effect: "ML Transient Processor", knobs: &[("Transient range", "Full band"), ("Attack", "15%"), ("Release", "-10%"), ("Gain", "0 dB")], mix: 100. }, Fx { effect: "ML Gain", knobs: &[("Gain", "-5.4 dB")], mix: 100. }] },
    Recipe { name: "Organ – Slow Rotary", words: "hammond gospel leslie", steps: &[
        Eq(&[LowCut(50.)]), Fx { effect: "ML Rotor", knobs: &[("Speed", "Slow"), ("Drive", "5 dB")], mix: 100. }, room(1., 0., 10.), Fx { effect: "ML Gain", knobs: &[("Gain", "0.9 dB")], mix: 100. }] },
    Recipe { name: "Organ – Fast and Dirty", words: "hammond rock leslie", steps: &[
        Fx { effect: "ML Saturator", knobs: &[("Drive", "12 dB"), ("Character", "Crisp"), ("Mix", "60%")], mix: 100. }, Fx { effect: "ML Rotor", knobs: &[("Speed", "Fast"), ("Drive", "14 dB")], mix: 100. }, Fx { effect: "ML Bus Comp", knobs: &[("Threshold", "-20 dB"), ("Ratio", "2:1"), ("Attack ms", "10"), ("Release s", "0.3"), ("Makeup", "3.1 dB")], mix: 100. }] },
    Recipe { name: "Church Organ – Cathedral", words: "pipe sacred", steps: &[
        Eq(&[LowCut(30.), Bell(-2., 400.)]), hall(6.5, 40., 40.), Fx { effect: "ML Gain", knobs: &[("Gain", "1.7 dB")], mix: 100. }] },
    Recipe { name: "Synth Pad – Wide and Slow", words: "ambient strings", steps: &[
        Eq(&[LowCut(120.), Bell(-3., 400.), High(2., 8000.)]), double(7., 45.), Fx { effect: "ML Width", knobs: &[("Width", "80%"), ("Mono below", "250 Hz")], mix: 100. }, hall(4.5, 20., 30.), Fx { effect: "ML Gain", knobs: &[("Gain", "6.5 dB")], mix: 100. }] },
    Recipe { name: "Synth Lead – Big Echo", words: "trance edm solo", steps: &[
        Eq(&[LowCut(150.), Bell(-2., 500.), High(2., 7000.)]), Fx { effect: "ML Saturator", knobs: &[("Drive", "7 dB"), ("Character", "Crisp"), ("Mix", "40%")], mix: 100. }, double(8., 30.), echo(DOTTED, 35., 25., PingPong), hall(2.4, 10., 18.), Fx { effect: "ML Gain", knobs: &[("Gain", "4.4 dB")], mix: 100. }] },
    Recipe { name: "Synth Pluck – Dotted Space", words: "house trance arp", steps: &[
        Eq(&[LowCut(180.), High(3., 7000.)]), Fx { effect: "ML Transient Processor", knobs: &[("Transient range", "Full band"), ("Attack", "8%"), ("Release", "0%"), ("Gain", "0 dB")], mix: 100. }, echo(DOTTED, 40., 28., PingPong), hall(2.6, 10., 22.), Fx { effect: "ML Limiter", knobs: &[("Gain", "-2 dB"), ("Limiter ceiling", "-5 dB")], mix: 100. }] },
    Recipe { name: "Synth Brass – Eighties Hall", words: "analog retro", steps: &[
        Eq(&[LowCut(90.), Bell(2., 1800.)]), double(9., 40.), Fx { effect: "ML Bus Comp", knobs: &[("Threshold", "-22 dB"), ("Ratio", "2:1"), ("Attack ms", "10"), ("Release s", "0.3"), ("Makeup", "7.5 dB")], mix: 100. }, hall(2.6, 25., 26.)] },
    Recipe { name: "Strings – Concert Hall", words: "orchestra section cinematic", steps: &[
        Eq(&[LowCut(50.), Bell(-1.5, 350.), Bell(-1.5, 3000.), High(1.5, 10000.)]), hall(3.6, 30., 34.), Fx { effect: "ML Gain", knobs: &[("Gain", "2.5 dB")], mix: 100. }] },
    Recipe { name: "Strings – Close Section", words: "quartet pop disco", steps: &[
        Eq(&[LowCut(140.), Bell(2.5, 2200.), High(2., 9000.)]), Level { threshold: -26., ratio: 3., attack: 15., release: 250., gain: 7.6 }, room(1., 5., 14.)] },
    Recipe { name: "Solo Violin – Sweet and Singing", words: "fiddle viola", steps: &[
        Eq(&[LowCut(180.), Bell(-3., 3200.), High(-1.5, 9000.)]), Level { threshold: -22., ratio: 2., attack: 20., release: 300., gain: 6.2 }, hall(2.6, 25., 24.)] },
    Recipe { name: "Cello – Dark Wood", words: "solo low strings", steps: &[
        Eq(&[LowCut(55.), Low(2., 160.), Bell(-2., 700.), High(-2., 6000.)]), opto(28., 33.), hall(2.8, 20., 22.), Fx { effect: "ML Gain", knobs: &[("Gain", "1.7 dB")], mix: 100. }] },
    Recipe { name: "Pizzicato – Small Stage", words: "plucked strings", steps: &[
        Eq(&[LowCut(90.), Bell(2.5, 1800.)]), Fx { effect: "ML Transient Processor", knobs: &[("Transient range", "Full band"), ("Attack", "15%"), ("Release", "10%"), ("Gain", "0 dB")], mix: 100. }, room(1.3, 5., 22.), Fx { effect: "ML Gain", knobs: &[("Gain", "-1.6 dB")], mix: 100. }] },
    Recipe { name: "Brass – Tight Section", words: "horns funk ska trumpet", steps: &[
        Eq(&[LowCut(120.), Bell(-2., 500.), Bell(3., 3500.)]), Fx { effect: "ML Bus Comp", knobs: &[("Threshold", "-26 dB"), ("Ratio", "4:1"), ("Attack ms", "3"), ("Release s", "0.3"), ("Makeup", "0 dB")], mix: 100. }, Fx { effect: "ML Saturator", knobs: &[("Drive", "7 dB"), ("Character", "Soft"), ("Mix", "50%")], mix: 100. }, room(0.8, 0., 14.), Fx { effect: "ML Gain", knobs: &[("Gain", "7.5 dB")], mix: 100. }] },
    Recipe { name: "Trumpet – Warm Plate", words: "solo horn jazz", steps: &[
        Eq(&[LowCut(150.), Bell(-3., 2800.), High(-2., 8000.)]), opto(30., 34.), plate(2., 15., 18.), Fx { effect: "ML Gain", knobs: &[("Gain", "-0.5 dB")], mix: 100. }] },
    Recipe { name: "Saxophone – Late Night", words: "solo sax alto tenor", steps: &[
        Eq(&[LowCut(100.), Low(2., 220.), Bell(-2.5, 1200.), High(1.5, 8000.)]), opto(32., 34.), echo(Time::Ms(340.), 20., 12., Centre), hall(2.8, 25., 24.), Fx { effect: "ML Gain", knobs: &[("Gain", "0.6 dB")], mix: 100. }] },
    Recipe { name: "Flute – Air and Space", words: "woodwind solo", steps: &[
        Eq(&[LowCut(220.), Bell(-2., 1000.), High(3., 9000.)]), Level { threshold: -24., ratio: 2., attack: 20., release: 300., gain: 7.5 }, hall(3.2, 25., 28.)] },
    Recipe { name: "Choir – Stone Church", words: "voices sacred ensemble", steps: &[
        Eq(&[LowCut(100.), Bell(-2., 450.), High(2., 9000.)]), hall(5., 40., 40.), Fx { effect: "ML Gain", knobs: &[("Gain", "2.9 dB")], mix: 100. }] },
    Recipe { name: "Mallets – Soft and Round", words: "marimba vibraphone xylophone", steps: &[
        Eq(&[LowCut(60.), Low(2., 200.), High(-2., 5000.)]), Level { threshold: -26., ratio: 2.5, attack: 20., release: 250., gain: 6.3 }, chamber(1.8, 10., 18.)] },
    Recipe { name: "Bells – Far Away", words: "glockenspiel tubular chimes", steps: &[
        Eq(&[LowCut(250.), High(-3., 7000.)]), echo(QUARTER, 35., 25., PingPong), hall(5.5, 50., 50.), Fx { effect: "ML Gain", knobs: &[("Gain", "0.2 dB")], mix: 100. }] },
    Recipe { name: "Harp – Golden Hall", words: "plucked orchestra", steps: &[
        Eq(&[LowCut(60.), Bell(-2., 350.), High(3., 7000.)]), hall(3.2, 25., 28.), Fx { effect: "ML Gain", knobs: &[("Gain", "3.2 dB")], mix: 100. }] },
    Recipe { name: "Kalimba – Dream Echo", words: "thumb piano music box", steps: &[
        Eq(&[LowCut(120.), High(2., 6000.)]), double(6., 25.), echo(DOTTED, 40., 30., PingPong), hall(3., 20., 24.), Fx { effect: "ML Gain", knobs: &[("Gain", "3.3 dB")], mix: 100. }] },
];

pub const EFFECTS: [Recipe; 10] = [
    Recipe { name: "Old Telephone", words: "phone call filter", steps: &[
        Eq(&[LowCut(420.), Bell(6., 1700.), HighCut(3000.)]), Fx { effect: "ML Saturator", knobs: &[("Drive", "16 dB"), ("Character", "Crisp")], mix: 100. }, Fx { effect: "ML Gain", knobs: &[("Gain", "3.4 dB")], mix: 100. }] },
    Recipe { name: "Broken Radio", words: "am noise distress", steps: &[
        Eq(&[LowCut(500.), Bell(7., 1900.), HighCut(3200.)]), Fx { effect: "ML Saturator", knobs: &[("Drive", "20 dB"), ("Character", "Fold")], mix: 100. }, Preset { effect: "Lemon Flanger", preset: "Slow", mix: 40. }, Fx { effect: "ML Gain", knobs: &[("Gain", "3.1 dB")], mix: 100. }] },
    Recipe { name: "Under Water", words: "muffled submerged", steps: &[
        Eq(&[Low(3., 200.), HighCut(500.)]), double(18., 70.), hall(3.5, 0., 40.), Fx { effect: "ML Gain", knobs: &[("Gain", "10.3 dB")], mix: 100. }] },
    Recipe { name: "From the Next Room", words: "muffled party neighbour", steps: &[
        Eq(&[LowCut(60.), Low(4., 120.), HighCut(650.)]), room(0.9, 0., 35.), Fx { effect: "ML Gain", knobs: &[("Gain", "2.9 dB")], mix: 100. }] },
    Recipe { name: "Worn Cassette", words: "tape lo-fi wobble", steps: &[
        Eq(&[LowCut(90.), HighCut(6000.)]), Tape { hot: 6., dark: 60. }, double(12., 50.), Fx { effect: "ML Bus Comp", knobs: &[("Threshold", "-22 dB"), ("Ratio", "4:1"), ("Attack ms", "10"), ("Release s", "0.3"), ("Makeup", "7.3 dB")], mix: 100. }] },
    Recipe { name: "Alien Transmission", words: "ring robot sci-fi", steps: &[
        Fx { effect: "ML Frequency Shift", knobs: &[("Shift", "-140 Hz"), ("Stereo", "Opposite"), ("Mix", "70%")], mix: 100. }, Fx { effect: "ML Saturator", knobs: &[("Drive", "10 dB"), ("Character", "Diode"), ("Mix", "50%")], mix: 100. }, echo(SIXTEENTH, 45., 25., PingPong), Fx { effect: "ML Gain", knobs: &[("Gain", "2.6 dB")], mix: 100. }] },
    Recipe { name: "Ghost Choir", words: "octave shimmer haunted", steps: &[
        Shift { pitch: 12, timbre: 4. }, Eq(&[LowCut(300.), High(-3., 6000.)]), double(12., 60.), hall(8., 40., 75.), Fx { effect: "ML Gain", knobs: &[("Gain", "7.8 dB")], mix: 100. }] },
    Recipe { name: "Monster", words: "octave demon horror pitch", steps: &[
        Shift { pitch: -7, timbre: -4. }, Fx { effect: "ML Saturator", knobs: &[("Drive", "14 dB"), ("Character", "Diode"), ("Mix", "50%")], mix: 100. }, Fx { effect: "ML Low End", knobs: &[("Range", "100 Hz"), ("Octave below", "-8 dB"), ("Harmonics", "30%")], mix: 100. }, room(1.4, 0., 20.), Fx { effect: "ML Gain", knobs: &[("Gain", "1.7 dB")], mix: 100. }] },
    Recipe { name: "Spinning Speaker", words: "rotary leslie swirl", steps: &[
        Fx { effect: "ML Rotor", knobs: &[("Speed", "Fast"), ("Drive", "8 dB")], mix: 100. }, Fx { effect: "ML Gain", knobs: &[("Gain", "-0.2 dB")], mix: 100. }] },
    Recipe { name: "Frozen Hall", words: "drone endless pad wash", steps: &[
        Eq(&[LowCut(200.)]), Level { threshold: -30., ratio: 4., attack: 60., release: 500., gain: 6. }, hall(15., 60., 90.), Fx { effect: "ML Gain", knobs: &[("Gain", "0.6 dB")], mix: 100. }] },
];

pub const MIXES: [Recipe; 7] = [
    Recipe { name: "Mix Bus – Warm Tape", words: "analog master bus", steps: &[
        Eq(&[LowCut(25.), Bell(-1., 350.), High(1., 12000.)]), Tape { hot: 2., dark: 20. }, Fx { effect: "ML Bus Comp", knobs: &[("Threshold", "-18 dB"), ("Ratio", "2:1"), ("Attack ms", "30"), ("Release s", "Auto"), ("Makeup", "0.1 dB")], mix: 100. }] },
    Recipe { name: "Mix Bus – Loud and Modern", words: "pop master bus", steps: &[
        Eq(&[LowCut(28.), Bell(-1.5, 300.), High(2., 10000.)]), Fx { effect: "ML Bus Comp", knobs: &[("Threshold", "-20 dB"), ("Ratio", "4:1"), ("Attack ms", "30"), ("Release s", "Auto"), ("Makeup", "0 dB")], mix: 100. }, Fx { effect: "ML Soft Clipper", knobs: &[("Threshold", "-4 dB"), ("Oversampling", "4x")], mix: 100. }, Fx { effect: "ML Gain", knobs: &[("Gain", "2.3 dB")], mix: 100. }] },
    Recipe { name: "Mix Bus – Open and Wide", words: "stereo master bus", steps: &[
        Eq(&[LowCut(25.), High(1.5, 12000.)]), Fx { effect: "ML Bus Comp", knobs: &[("Threshold", "-18 dB"), ("Ratio", "2:1"), ("Attack ms", "30"), ("Release s", "Auto"), ("Makeup", "1.0 dB")], mix: 100. }, Fx { effect: "ML Width", knobs: &[("Width", "0%"), ("Sides", "125%"), ("Mono below", "160 Hz")], mix: 100. }] },
    Recipe { name: "Mix Bus – Hip-Hop Weight", words: "rap trap master bus", steps: &[
        Fx { effect: "ML Low End", knobs: &[("Range", "70 Hz"), ("Octave below", "-22 dB"), ("Harmonics", "15%")], mix: 100. }, Eq(&[Bell(-1.5, 350.), High(1.5, 9000.)]), Fx { effect: "ML Bus Comp", knobs: &[("Threshold", "-20 dB"), ("Ratio", "2:1"), ("Attack ms", "30"), ("Release s", "Auto"), ("Makeup", "0 dB")], mix: 100. }, Fx { effect: "ML Soft Clipper", knobs: &[("Threshold", "-3 dB"), ("Oversampling", "4x")], mix: 100. }, Fx { effect: "ML Gain", knobs: &[("Gain", "1.1 dB")], mix: 100. }] },
    Recipe { name: "Mix Bus – Acoustic, Hands Off", words: "folk jazz master bus", steps: &[
        Eq(&[LowCut(25.), High(1., 10000.)]), Level { threshold: -18., ratio: 1.5, attack: 30., release: 300., gain: 0.7 }] },
    Recipe { name: "Mix Bus – Club Pump", words: "house techno master bus", steps: &[
        Eq(&[LowCut(28.), Low(1.5, 80.), High(1.5, 10000.)]), Fx { effect: "ML Bus Comp", knobs: &[("Threshold", "-24 dB"), ("Ratio", "4:1"), ("Attack ms", "30"), ("Release s", "0.1"), ("Makeup", "0 dB")], mix: 100. }, Fx { effect: "ML Soft Clipper", knobs: &[("Threshold", "-3 dB"), ("Oversampling", "4x")], mix: 100. }, Fx { effect: "ML Gain", knobs: &[("Gain", "3.8 dB")], mix: 100. }] },
    Recipe { name: "Mix Bus – Match a Reference", words: "reference song tone balance width", steps: &[
        Eq(&[LowCut(25.)]), Fx { effect: "ML Reference", knobs: &[("Amount", "75%")], mix: 100. }] },
];

pub const MASTERS: [Recipe; 8] = [
    Recipe { name: "Mastering – Streaming Level", words: "finish loudness", steps: &[
        Eq(&[LowCut(24.), Bell(-1., 300.), High(1., 11000.)]), Fx { effect: "ML Bus Comp", knobs: &[("Threshold", "-16 dB"), ("Ratio", "2:1"), ("Attack ms", "30"), ("Release s", "Auto"), ("Makeup", "0 dB")], mix: 100. }, Fx { effect: "ML Limiter", knobs: &[("Gain", "5 dB"), ("Limiter ceiling", "-1 dB")], mix: 100. }] },
    Recipe { name: "Mastering – Loud Club", words: "finish edm house loudness", steps: &[
        Eq(&[LowCut(28.), Low(1., 70.), High(1.5, 10000.)]), Fx { effect: "ML Bus Comp", knobs: &[("Threshold", "-18 dB"), ("Ratio", "2:1"), ("Attack ms", "30"), ("Release s", "Auto"), ("Makeup", "0 dB")], mix: 100. }, Fx { effect: "ML Soft Clipper", knobs: &[("Threshold", "-3 dB"), ("Oversampling", "4x")], mix: 100. }, Fx { effect: "ML Limiter", knobs: &[("Gain", "5.5 dB"), ("Limiter ceiling", "-1 dB")], mix: 100. }] },
    Recipe { name: "Mastering – Gentle Acoustic", words: "finish folk jazz classical", steps: &[
        Eq(&[LowCut(20.), High(1., 12000.)]), Level { threshold: -16., ratio: 1.4, attack: 40., release: 400., gain: 1.5 }, Fx { effect: "ML Limiter", knobs: &[("Gain", "3 dB"), ("Limiter ceiling", "-1 dB")], mix: 100. }] },
    Recipe { name: "Mastering – Hip-Hop Weight", words: "finish rap trap loudness", steps: &[
        Fx { effect: "ML Low End", knobs: &[("Range", "60 Hz"), ("Octave below", "Off"), ("Harmonics", "20%")], mix: 100. }, Eq(&[Bell(-1., 350.), High(1.5, 9000.)]), Fx { effect: "ML Soft Clipper", knobs: &[("Threshold", "-3 dB"), ("Oversampling", "4x")], mix: 100. }, Fx { effect: "ML Limiter", knobs: &[("Gain", "5 dB"), ("Limiter ceiling", "-1 dB")], mix: 100. }] },
    Recipe { name: "Mastering – Dark Mix, Brighter", words: "finish dull air", steps: &[
        Eq(&[LowCut(24.), Bell(-1.5, 250.), Bell(1., 3000.), High(3., 9000.)]), Fx { effect: "ML Bus Comp", knobs: &[("Threshold", "-16 dB"), ("Ratio", "2:1"), ("Attack ms", "30"), ("Release s", "Auto"), ("Makeup", "0 dB")], mix: 100. }, Fx { effect: "ML Limiter", knobs: &[("Gain", "4 dB"), ("Limiter ceiling", "-1 dB")], mix: 100. }] },
    Recipe { name: "Mastering – Bright Mix, Warmer", words: "finish harsh thin", steps: &[
        Eq(&[LowCut(20.), Low(1.5, 150.), Bell(-1.5, 3500.), High(-2., 9000.)]), Tape { hot: 2., dark: 25. }, Fx { effect: "ML Limiter", knobs: &[("Gain", "5 dB"), ("Limiter ceiling", "-1 dB")], mix: 100. }] },
    Recipe { name: "Mastering – Ready for Vinyl", words: "finish record cut", steps: &[
        Eq(&[LowCut(32.), High(-1., 13000.)]), Fx { effect: "ML Width", knobs: &[("Width", "0%"), ("Mono below", "200 Hz")], mix: 100. }, Level { threshold: -16., ratio: 1.6, attack: 30., release: 300., gain: 1. }, Fx { effect: "ML Limiter", knobs: &[("Gain", "1 dB"), ("Limiter ceiling", "-2 dB")], mix: 100. }] },
    Recipe { name: "Mastering – Match a Reference", words: "reference song loudness balance tone", steps: &[
        Eq(&[LowCut(25.)]), Fx { effect: "ML Reference", knobs: &[("Amount", "100%")], mix: 100. }] },
];
