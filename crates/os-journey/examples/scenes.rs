// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Writes the covers that are there as PNG files, and says how long a frame takes: `scenes <dir> [scale] [seconds]`.

fn main() {
    let arg = |n: usize| std::env::args().nth(n);
    let dir = std::path::PathBuf::from(arg(1).expect("a folder"));
    let (scale, t) = (arg(2).map_or(1.0, |a| a.parse().unwrap()), arg(3).map_or(6.0, |a| a.parse().unwrap()));
    std::fs::create_dir_all(&dir).unwrap();
    for month in 0..12 {
        let begun = std::time::Instant::now();
        let Some(scene) = os_journey::scene::Scene::new(4 * month, scale) else { continue };
        let made = begun.elapsed();
        let (w, h) = os_journey::scene::SIZE;
        let mut c = os_ui::Canvas::new((w * scale) as u32, (h * scale) as u32, scale).unwrap();
        let begun = std::time::Instant::now();
        for k in 0..20 { scene.paint(&mut c, t + k as f32 * 0.03); }
        println!("month {}: made in {:.0} ms, a frame in {:.1} ms", month + 1, made.as_secs_f64() * 1e3, begun.elapsed().as_secs_f64() * 50.0);
        c.pixmap.save_png(dir.join(format!("{:02}.png", month + 1))).unwrap();
    }
}
