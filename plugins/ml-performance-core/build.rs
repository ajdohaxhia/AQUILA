// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

fn time_settings() {
    use std::fmt::Write;
    let mut entries = String::from("&[");
    for i in 0..22 { write!(entries,"LEGACY_TIME[{i}],").unwrap(); }
    let mut setting=|id:String,name:String,min:i32,max:i32,start:i32| {
        writeln!(entries,"Setting {{id:{id:?},name:{name:?},range:({min},{max}),start:{start},magnet:None}},").unwrap();
    };
    for (id,name,max) in [("volume_slot","Volume slot",35),("time_slot","Time slot",35),("curve_shape","Time interpolation",2),("two_bars","Two-bar cycle",1)] {
        setting(id.into(),name.into(),0,max,0);
    }
    for (kind,first,initial) in [("time",0,0),("volume",1,1000)] {
        for slot in first..36 {for point in 0..16 {
            setting(format!("{kind}_{slot}_{point}"),format!("{} {} point {}",kind,slot+1,point+1),0,1000,initial);
        }}
    }
    // Keep every released parameter's index, ID and range stable.
    for (id,name,min,max,start) in [
        ("clock","Clock",0,1,0), ("rate_hz","Free rate",25,1200,200),
        ("trigger","Trigger",0,2,0), ("one_shot","Retrigger playback",0,1,0),
        ("sensitivity","Audio sensitivity",0,1000,500), ("phase_offset","Phase offset",0,999,0),
        ("time_depth","Time depth",0,1000,1000), ("interpolation","Delay interpolation",0,1,0),
        ("sequence","Sequence length",1,8,1),
        ("performance","Performance mode",0,1,0),
        ("performance_pad","Performance pad",0,15,0),
        ("launch_sync","Pad launch quantize",0,1,0),
        ("rhythm_lane","Rhythm lane",0,7,0),
    ] {
        setting(id.into(),name.into(),min,max,start);
    }
    entries.push(']');
    std::fs::write(std::path::Path::new(&std::env::var_os("OUT_DIR").unwrap()).join("time_settings.rs"),entries).unwrap();
}
fn main() {
    time_settings();
}
