// Only while this crate is being checked: plays what a file of jobs asks for and leaves raw samples.
use aquila_synths::proof::*;
use nih_plug::prelude::NoteEvent;

use super::*;

#[test]
fn jobs() {
    let Some(path) = std::env::var_os("KEYS_JOBS") else { return };
    let text = std::fs::read_to_string(&path).unwrap();
    let dir = std::path::PathBuf::from(std::env::var_os("KEYS_OUT").unwrap());
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| loop {
                let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(line) = lines.get(k) else { break };
                job(line, &dir);
            });
        }
    });
}

fn job(line: &str, dir: &std::path::Path) {
    let part: Vec<&str> = line.split('\t').collect();
    let (name, rate, block, set, seconds, events) = (part[0], part[1].parse::<f32>().unwrap(), part[2].parse::<usize>().unwrap(), part[3], part[4].parse::<f64>().unwrap(), part.get(5).copied().unwrap_or(""));
    let mut set: Vec<(&str, &str)> = set.split(';').filter(|s| !s.is_empty()).map(|s| s.split_once('=').unwrap()).collect();
    if let Some(k) = set.iter().position(|s| s.0 == "preset") {
        let name = set.remove(k).1;
        let mut all: Vec<(&str, &str)> = super::presets::PRESETS.iter().find(|p| p.0 == name).unwrap_or_else(|| panic!("{name}")).1.to_vec();
        all.extend(set);
        set = all;
    }
    let mut bench = Bench::<Keys>::new(rate, &set);
    let mut events: Vec<(usize, Vec<&str>)> = events.split(';').filter(|e| !e.is_empty()).map(|e| { let p: Vec<&str> = e.split(',').collect(); ((p[0].parse::<f64>().unwrap() * f64::from(rate)).round() as usize, p[1..].to_vec()) }).collect();
    events.sort_by_key(|e| e.0);
    let frames = (seconds * f64::from(rate)).round() as usize;
    let (mut l, mut r) = (vec![0.0f32; frames], vec![0.0f32; frames]);
    let (mut at, mut next) = (0, 0);
    while at < frames {
        while next < events.len() && events[next].0 <= at {
            let e = &events[next].1;
            let v = |k: usize| e[k].parse::<f32>().unwrap();
            match e[0] {
                "on" => bench.on(v(1) as u8, v(2)),
                "off" => bench.off(v(1) as u8),
                "cc" => bench.event(NoteEvent::MidiCC { timing: 0, channel: 0, cc: v(1) as u8, value: v(2) }),
                "bend" => bench.event(NoteEvent::MidiPitchBend { timing: 0, channel: 0, value: v(1) }),
                "press" => bench.event(NoteEvent::MidiChannelPressure { timing: 0, channel: 0, pressure: v(1) }),
                "tempo" => bench.song = Song { tempo: v(1), beats: None },
                "set" => { let (id, value) = e[1].split_once('=').unwrap(); bench.change(&[(id, value)]); }
                "reset" => bench.synth.reset(),
                other => panic!("{other}"),
            }
            next += 1;
        }
        let to = events.get(next).map_or(frames, |e| e.0.min(frames)).min(at + block).max(at + 1);
        bench.synth.set(&bench.steps, &bench.song);
        bench.synth.render(&mut l[at..to], &mut r[at..to], None);
        at = to;
    }
    let mut out = Vec::with_capacity(frames * 8);
    for (a, b) in l.iter().zip(&r) { out.extend(a.to_le_bytes()); out.extend(b.to_le_bytes()); }
    std::fs::write(dir.join(format!("{name}.f32")), out).unwrap();
}
