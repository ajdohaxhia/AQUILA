// Copyright (C) 2026 Michael Lane
// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

/// What Repair has at hand while its strip is open.
#[derive(Default)]
struct RepairDesk {
    /// The document's version and the range all of it is about.
    about: Option<(u64, (usize, usize))>,
    /// That range's peak and clipping level, being looked up.
    scan: Option<std::sync::mpsc::Receiver<(f32, Option<f32>)>>,
    job: Option<repair::Job>,
    /// The newest result.
    made: Option<Repaired>,
    /// What the player holds instead of the document, and its peaks for the wave area.
    heard: Option<(Arc<Sample>, Peaks)>,
    /// On its way to the clip the sample came from: the strip's result, or the document as it is.
    sent: Option<(Arc<crate::cleanup_link::Session>, Option<Repaired>)>,
}

/// A result, and what it was made of.
type Repaired = (repair::Work, repair::Made);

impl Drop for Logic {
    /// What was only being tried out does not play on without its window.
    fn drop(&mut self) {
        self.repair_close();
    }
}

impl Logic {
    /// The way back to the clip the sample came from, while that can take it.
    fn link(&self) -> Option<Arc<crate::cleanup_link::Session>> {
        self.shared.cleanup_link.lock().unwrap().clone().filter(|l| l.active.load(Ordering::Acquire))
    }

    /// A sample that came from a clip came to be repaired, or for the tool that it was sent for.
    fn repair_linked(&mut self) {
        use crate::cleanup_link::Tool;
        let Some(link) = self.link() else { return };
        let tool = *link.tool.lock().unwrap();
        if let Some(Tool::Menu(tool)) = tool {
            self.run_tool(tool);
            return;
        }
        self.repair_open();
        if let (Some(p), Some(Tool::Declick)) = (&mut self.view.repair, tool) {
            (p.set.declip, p.set.declick) = (false, true);
        }
    }

    /// Another sample is taking the place of the clip's: there is no way back any more.
    fn repair_unlink(&mut self) {
        self.repair_close();
        self.desk.sent = None;
        *self.shared.cleanup_link.lock().unwrap() = None;
    }

    fn repair_open(&mut self) {
        if self.shared.armed.load(Ordering::Acquire) || self.doc(|d| d.frames() == 0) {
            self.hint = "Repair: load a sample, or stop recording first".into();
        } else if repair::visible() {
            let (linked, learned) = (self.link().is_some(), self.noise.is_some());
            self.view.repair = Some(repair::Panel { linked, learned, gain: 1.0, ..Default::default() });
        }
    }

    /// Closes the strip: the document is as it was, and what played in its place stops.
    fn repair_close(&mut self) {
        let heard = self.view.repair.as_ref().is_some_and(|p| p.heard.is_some());
        if heard && self.shared.playing.load(Ordering::Relaxed) {
            self.play_pause();
        }
        self.unhear();
        self.view.repair = None;
        self.desk = RepairDesk { sent: self.desk.sent.take(), ..Default::default() };
        if matches!(self.drag, Some(Drag::Fix { .. })) {
            self.drag = None;
        }
    }

    /// Gives the player the document back.
    fn unhear(&mut self) {
        self.desk.heard = None;
        if self.view.repair.as_mut().is_some_and(|p| p.heard.take().is_some()) {
            self.shared.preview(None);
        }
    }

    // What the controls do.

    fn repair_down(&mut self, f: Fix, y: f32, btn: Btn, dbl: bool) -> Vec<Act> {
        let acts = vec![Act::Repaint];
        self.repair_sync();
        let Some(p) = &mut self.view.repair else { return acts };
        if p.locked && !matches!(f, Fix::Cancel | Fix::Close) {
            return acts;
        }
        let was = p.set;
        let s = &mut p.set;
        match f {
            _ if f.is_dial() => {
                if btn == Btn::Left && !dbl {
                    self.drag = Some(Drag::Fix { f, y, v: p.dial(f), was });
                } else {
                    p.reset(f);
                }
                self.hint = p.hint(f);
            }
            _ if btn != Btn::Left => {}
            Fix::Declip => s.declip ^= true,
            Fix::Declick => s.declick ^= true,
            Fix::Denoise => s.denoise ^= true,
            Fix::Deverb => s.deverb ^= true,
            Fix::AutoLevel => (s.level, s.declip) = (None, true),
            Fix::General | Fix::Vocal => (s.room.vocal, s.deverb) = (f == Fix::Vocal, true),
            Fix::AutoNoise => {
                (p.learned, s.denoise) = (false, true);
                if self.noise.take().is_some() {
                    self.repair_changed();
                }
            }
            Fix::Learn => self.repair_learn(),
            // The one that is lit: play and pause.
            Fix::Hear(h) if p.heard == Some(h) => self.play_pause(),
            Fix::Hear(Heard::Original) => {
                if let Some(job) = &mut self.desk.job {
                    job.then = Then::Hear(Heard::Original);
                }
                self.hear(Heard::Original);
            }
            Fix::Hear(h) => self.repair_then(Then::Hear(h)),
            Fix::Apply => self.repair_then(Then::Apply),
            Fix::Track => self.repair_then(Then::Track),
            Fix::Cancel => {
                self.desk.job = None;
                self.repair_fail(String::new());
            }
            Fix::Close => self.repair_close(),
            _ => {}
        }
        if self.view.repair.as_ref().is_some_and(|p| p.set != was) {
            self.repair_changed();
        }
        acts
    }

    fn repair_wheel(&mut self, f: Fix, notches: f32) {
        if let Some(p) = self.view.repair.as_mut().filter(|p| f.is_dial() && !p.locked) {
            p.turn(f, p.dial(f) + os_plugkit::control_input::wheel(notches) / 64.0);
            self.hint = p.hint(f);
            self.repair_changed();
        }
    }

    /// Learns the noise from the selection, which goes then: the noise is all over the sample.
    fn repair_learn(&mut self) {
        let picked = self.doc(|d| d.sel.is_some());
        let learned = picked && self.acquire_noise();
        let Some(p) = &mut self.view.repair else { return };
        if learned {
            (p.learned, p.set.denoise) = (true, true);
            self.doc(|d| d.sel = None);
            self.repair_changed();
        } else {
            p.message = if picked { self.hint.clone() } else { "Select some noise first".into() };
        }
    }

    // The result: made when it is asked for, and again when something else is asked of it.

    fn repair_work(&self) -> Option<repair::Work> {
        let set = self.view.repair.as_ref()?.set;
        let noise = self.noise.clone();
        self.doc(|d| Some(repair::Work { source: d.sample.clone(), version: d.version, range: d.range()?, set, noise }))
    }

    /// Does `then` with the result, once it is there.
    fn repair_then(&mut self, then: Then) {
        let Some(work) = self.repair_work() else { return };
        let Some(p) = &mut self.view.repair else { return };
        p.message.clear();
        p.locked = !matches!(then, Then::Hear(_));
        if self.desk.made.as_ref().is_some_and(|m| m.0.same(&work)) {
            self.desk.job = None;
            return self.repair_done(then);
        }
        match &mut self.desk.job {
            Some(job) if job.work.same(&work) => job.then = then,
            job => {
                p.busy = Some(0);
                let tops = self.desk.made.as_ref().filter(|m| m.0.same_tops(&work)).map(|m| m.1.declipped.clone());
                *job = Some(repair::Job::start(work, tops, then));
            }
        }
    }

    /// The settings or the range are others: a running job starts over; what plays plays on until it is made anew.
    fn repair_changed(&mut self) {
        let playing = self.shared.playing.load(Ordering::Relaxed);
        let Some(p) = &mut self.view.repair else { return };
        p.message.clear();
        match (&self.desk.job, p.heard) {
            (Some(job), _) => self.repair_then(job.then),
            (_, None | Some(Heard::Original)) => {}
            (_, Some(h)) if playing => self.repair_then(Then::Hear(h)),
            _ => self.unhear(),
        }
    }

    fn repair_done(&mut self, then: Then) {
        let Some((work, made)) = &self.desk.made else { return };
        let Some(p) = &mut self.view.repair else { return };
        p.busy = None;
        if Arc::ptr_eq(&work.source, &made.sample) {
            let only = repair::Settings { declip: true, declick: false, denoise: false, deverb: false, ..work.set };
            let why = if work.set == only { "No clipping found" } else { "Nothing to repair" };
            return self.repair_fail(why.into());
        }
        match then {
            // Asked for while the job was at work, it plays already.
            Then::Hear(Heard::Original) if p.heard == Some(Heard::Original) => {}
            Then::Hear(h) => self.hear(h),
            Then::Apply => {
                let made = self.desk.made.take();
                self.repair_commit(made);
            }
            Then::Track => {
                let made = self.desk.made.take();
                self.return_to_track(made);
            }
        }
    }

    /// There is no result, for the reason `why`: the strip is as before, and a former result does not play on.
    fn repair_fail(&mut self, why: String) {
        let Some(p) = &mut self.view.repair else { return };
        (p.busy, p.locked, p.message) = (None, false, why);
        if p.heard != Some(Heard::Original) {
            self.unhear();
        }
    }

    /// Has the player hold version `h`, all of them as loud as the result will be, and plays it: from where playback
    /// is, if something plays already.
    fn hear(&mut self, h: Heard) {
        let now = self.repair_work();
        let made = self.desk.made.as_ref().filter(|m| now.is_some_and(|w| w.same(&m.0)));
        let (sample, gain) = match (h, made) {
            (Heard::Original, _) => (self.doc(|d| d.sample.clone()), made.map_or(1.0, |m| m.1.gain)),
            (Heard::Repaired, Some((_, made))) => (made.sample.clone(), made.gain),
            (Heard::Difference, Some((work, made))) => {
                (Arc::new(repair::difference(&work.source, &made.sample)), made.gain)
            }
            _ => return,
        };
        let Some(p) = &mut self.view.repair else { return };
        let start = p.heard.replace(h) != Some(h) && !self.shared.playing.load(Ordering::Relaxed);
        p.gain = gain;
        self.desk.heard = (h != Heard::Original).then(|| {
            let ch: Vec<&[f32]> = sample.ch.iter().map(|c| c.as_slice()).collect();
            (sample.clone(), Peaks::new(&ch))
        });
        self.shared.preview(Some((sample, gain)));
        if start {
            self.play_pause();
        }
    }

    /// Puts a result in the document's place, and closes the strip: what plays plays on.
    fn repair_commit(&mut self, made: Option<Repaired>) {
        if let Some((work, made)) = made {
            let fits = self.doc(|d| {
                let same = d.version == work.version && Arc::ptr_eq(&d.sample, &work.source);
                if same {
                    d.apply_repair(&made.sample, made.gain);
                }
                same
            });
            if fits {
                self.unhear();
                self.repair_close();
                self.hint = "Repaired".into();
                if made.gain < 1.0 {
                    self.hint += &format!(", {:.1} dB lower to make room for the peaks", -20.0 * made.gain.log10());
                }
            }
        }
    }

    // The way back to the clip.

    /// Sends the clip the sample came from the strip's result, or else the document as it is.
    fn return_to_track(&mut self, made: Option<Repaired>) {
        if self.desk.sent.is_some() {
            return;
        }
        let sample = made.as_ref().map_or_else(|| self.doc(|d| d.sample.clone()), |m| m.1.sample.clone());
        let link = self.link().filter(|_| !self.shared.armed.load(Ordering::Acquire));
        let (message, sent) = match link.filter(|l| l.submit(sample)) {
            Some(link) => (link.message(), Some((link, made))),
            None => ("The clip cannot take it back any more; open it from the Playlist again".into(), None),
        };
        match &mut self.view.repair {
            Some(p) => (p.locked, p.message) = (sent.is_some(), message),
            None => self.hint = message,
        }
        self.desk.sent = sent;
    }

    fn poll_sent(&mut self) {
        if self.desk.sent.as_ref().is_none_or(|(link, _)| link.pending.load(Ordering::Acquire)) {
            return;
        }
        let Some((link, made)) = self.desk.sent.take() else { return };
        if link.applied.load(Ordering::Acquire) {
            // The clip has it: the document gets it too.
            self.repair_commit(made);
            self.hint = link.message();
        } else if self.view.repair.is_some() {
            self.repair_fail(link.message());
        } else {
            self.hint = link.message();
        }
    }

    // With every timer tick, and before painting.

    /// Follows the document: the strip goes when there is nothing to repair or another panel opens, and looks again at
    /// another sample or range.
    fn repair_sync(&mut self) {
        if self.view.repair.is_none() {
            return;
        }
        let other = self.view.amp.is_some() || self.view.stretch.is_some() || self.shared.armed.load(Ordering::Acquire);
        let (now, sample) = self.doc(|d| (d.range().map(|r| (d.version, r)), d.sample.clone()));
        let Some(now) = now.filter(|_| !other) else { return self.repair_close() };
        if self.desk.about == Some(now) || matches!(self.drag, Some(Drag::Select { .. })) {
            return;
        }
        let edited = self.desk.about.replace(now).is_some_and(|(version, _)| version != now.0);
        self.desk.scan = Some(repair::scan(sample, now.1));
        if edited {
            (self.desk.job, self.desk.made) = (None, None);
            self.unhear();
        }
        let sent = self.desk.sent.is_some();
        let Some(p) = &mut self.view.repair else { return };
        if edited {
            (p.busy, p.locked) = (None, sent);
        } else if !p.locked {
            self.repair_changed();
        }
    }

    fn poll_repair(&mut self) {
        self.poll_sent();
        self.repair_sync();
        let Some(p) = &mut self.view.repair else { return };
        if let Some(Ok((peak, found))) = self.desk.scan.as_ref().map(|rx| rx.try_recv()) {
            (p.peak, p.found) = (peak, found);
            self.desk.scan = None;
        }
        let Some(job) = &self.desk.job else { return };
        p.busy = Some(job.progress.percent.load(Ordering::Relaxed));
        let Ok(made) = job.rx.try_recv() else { return };
        let (work, then) = (job.work.clone(), job.then);
        self.desk.job = None;
        match made {
            Ok(made) => {
                self.desk.made = Some((work, made));
                self.repair_done(then);
            }
            Err(why) => self.repair_fail(why),
        }
    }
}

#[cfg(test)]
mod repair_tests {
    use super::*;
    use crate::signals::{music, voice};

    const RATE: u32 = 44100;

    fn paint(l: &mut Logic) {
        let (w, h) = l.size();
        l.paint(&mut Canvas::new(w, h, 1.0).unwrap());
    }

    /// The editor with `ch` in it.
    fn logic(ch: Vec<Vec<f32>>) -> (Logic, Arc<Sample>) {
        let params = Arc::new(TeslaParams::default());
        let sample = Sample::from_channels(RATE, ch, Format::Float32);
        params.shared.restore(state::Saved { sample, ..Default::default() });
        let mut l = Logic::new(params);
        paint(&mut l);
        let s = l.doc(|d| d.sample.clone());
        (l, s)
    }

    /// A take 6 dB too loud, clipped at full scale.
    fn take(seconds: f64) -> (Logic, Arc<Sample>) {
        logic(
            [music(seconds, RATE), voice(seconds, RATE)]
                .map(|x| x.iter().map(|v| (v * 2.0).clamp(-1.0, 1.0)).collect())
                .into(),
        )
    }

    fn open(l: &mut Logic) {
        l.key(Key::Char('U'), Mods { ctrl: true, ..Mods::default() });
        paint(l);
        assert!(l.view.repair.is_some());
    }

    fn panel(l: &Logic) -> &repair::Panel {
        l.view.repair.as_ref().expect("the strip is open")
    }

    fn at(l: &Logic, t: Target) -> (f32, f32) {
        let h = l.hits.iter().rev().find(|h| h.t == t).unwrap_or_else(|| panic!("no hit {t:?}"));
        (h.r.cx(), h.r.cy())
    }

    fn press(l: &mut Logic, f: Fix, btn: Btn, dbl: bool) {
        let (x, y) = at(l, Target::Repair(f));
        l.down(x, y, btn, Mods::default(), dbl);
        l.up(btn);
        paint(l);
    }

    fn click(l: &mut Logic, f: Fix) {
        press(l, f, Btn::Left, false);
    }

    /// Lets the background work come in.
    fn wait(l: &mut Logic, done: impl Fn(&Logic) -> bool) {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(120);
        while !done(l) {
            assert!(std::time::Instant::now() < end, "it never came");
            l.poll();
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        paint(l);
    }

    fn idle(l: &Logic) -> bool {
        l.desk.job.is_none() && l.desk.scan.is_none()
    }

    fn playing(l: &Logic) -> bool {
        l.shared.playing.load(Ordering::Relaxed)
    }

    /// What the audio thread would play.
    fn heard(l: &Logic) -> (Arc<Sample>, Option<f32>) {
        let mut p = crate::Player::default();
        p.sync(&l.shared);
        (p.sample.clone().unwrap(), p.gain)
    }

    fn peak(s: &Sample) -> f32 {
        repair::peak(s)
    }

    #[test]
    fn compares_the_versions_without_touching_the_document() {
        let (mut l, original) = take(1.5);
        open(&mut l);
        wait(&mut l, idle);
        assert_eq!((panel(&l).found, panel(&l).peak), (Some(1.0), 1.0));
        assert_eq!(panel(&l).text(Fix::Level), "0.0 dB");
        assert!(!playing(&l) && Arc::ptr_eq(&heard(&l).0, &original));

        click(&mut l, Fix::Hear(Heard::Repaired));
        assert!(panel(&l).busy.is_some() && !panel(&l).locked);
        wait(&mut l, idle);
        let (repaired, gain) = heard(&l);
        assert!(playing(&l) && panel(&l).heard == Some(Heard::Repaired) && panel(&l).busy.is_none());
        assert!(peak(&repaired) > 1.2 && gain == Some(1.0 / peak(&repaired)));
        // The document, what the host saves of it, and its undo history know nothing of it.
        assert!(Arc::ptr_eq(&original, &l.doc(|d| d.sample.clone())) && !l.doc(|d| d.can_undo()));
        assert_eq!(l.shared.saved().sample, *original);

        // The others are as loud, and playback goes on.
        click(&mut l, Fix::Hear(Heard::Original));
        assert!(playing(&l) && Arc::ptr_eq(&heard(&l).0, &original) && heard(&l).1 == gain);
        click(&mut l, Fix::Hear(Heard::Difference));
        assert_eq!((heard(&l).0.ch.clone(), heard(&l).1), (repair::difference(&original, &repaired).ch, gain));
        // The one that is lit pauses and plays; Space does the same.
        click(&mut l, Fix::Hear(Heard::Difference));
        assert!(!playing(&l) && panel(&l).heard == Some(Heard::Difference));
        l.key(Key::Space, Mods::default());
        assert!(playing(&l) && heard(&l).1 == gain);

        // Esc: all is as before.
        l.key(Key::Escape, Mods::default());
        assert!(l.view.repair.is_none() && !playing(&l) && heard(&l).1.is_none());
        assert!(Arc::ptr_eq(&heard(&l).0, &original) && !l.doc(|d| d.can_undo()));
    }

    #[test]
    fn applies_in_one_step_and_turns_down_instead_of_clipping() {
        let (mut l, original) = take(1.5);
        open(&mut l);
        // The very same as was heard, and it plays on.
        click(&mut l, Fix::Hear(Heard::Repaired));
        wait(&mut l, idle);
        let (repaired, gain) = heard(&l);
        click(&mut l, Fix::Apply);
        assert!(l.view.repair.is_none() && playing(&l) && heard(&l).1.is_none());
        assert_eq!(l.doc(|d| d.history()), ["Repair"]);
        let now = l.doc(|d| d.sample.clone());
        let k = gain.unwrap();
        assert!(k < 1.0 && (0.999..=1.0).contains(&peak(&now)), "{k} {}", peak(&now));
        for ((x, y), z) in original.ch.iter().zip(&now.ch).zip(&repaired.ch) {
            assert!(y.iter().zip(z).all(|(y, z)| *y == z * k));
            assert!(x.iter().zip(y).all(|(x, y)| x.abs() >= 1.0 || *y == x * k));
        }
        assert_eq!(l.hint, format!("Repaired, {:.1} dB lower to make room for the peaks", -20.0 * k.log10()));
        l.key(Key::Char('Z'), Mods { ctrl: true, ..Mods::default() });
        assert_eq!(*l.doc(|d| d.sample.clone()), *original);

        // At once, without listening: nothing else can be pressed until it is there.
        let range = (10000, 50000);
        l.doc(|d| d.select(range.0, range.1));
        open(&mut l);
        click(&mut l, Fix::Apply);
        assert!(panel(&l).locked);
        for f in [Fix::Denoise, Fix::Reduction, Fix::Hear(Heard::Original)] {
            click(&mut l, f);
            assert!(panel(&l).set == repair::Settings::default() && panel(&l).heard.is_none() && l.drag.is_none());
        }
        wait(&mut l, |l| l.view.repair.is_none());
        let now = l.doc(|d| d.sample.clone());
        // All of it is turned down, or the range would be too quiet for the rest.
        let k = now.ch[0][5] / original.ch[0][5];
        assert!(k < 1.0 && (0.999..=1.0).contains(&peak(&now)));
        for (x, y) in original.ch.iter().zip(&now.ch) {
            let same = |i: &usize| (y[*i] - x[*i] * k).abs() < 1e-6;
            assert!((0..range.0).chain(range.1 + 1..x.len()).all(|i| same(&i)));
        }
    }

    #[test]
    fn cancels_a_job_and_drops_what_no_longer_fits() {
        let (mut l, original) = take(3.0);
        open(&mut l);
        for then in [Fix::Hear(Heard::Repaired), Fix::Apply] {
            click(&mut l, then);
            let progress = l.desk.job.as_ref().unwrap().progress.clone();
            click(&mut l, Fix::Cancel);
            assert!(progress.stopped() && l.desk.job.is_none());
            assert!(panel(&l).busy.is_none() && !panel(&l).locked && !playing(&l));
        }
        // An edit of the document: neither a job nor a result is of use after it.
        click(&mut l, Fix::Apply);
        l.doc(|d| d.version += 1);
        wait(&mut l, idle);
        assert!(!panel(&l).locked && !l.doc(|d| d.can_undo()));
        click(&mut l, Fix::Hear(Heard::Repaired));
        wait(&mut l, idle);
        assert!(heard(&l).1.is_some());
        l.doc(|d| d.version += 1);
        paint(&mut l);
        assert!(heard(&l).1.is_none() && panel(&l).heard.is_none());
        // Another range: what plays plays on, until it is made anew.
        click(&mut l, Fix::Hear(Heard::Repaired));
        wait(&mut l, idle);
        let whole = heard(&l).0;
        l.doc(|d| d.select(20000, 60000));
        l.poll();
        assert!(l.desk.job.is_some() && Arc::ptr_eq(&heard(&l).0, &whole));
        wait(&mut l, idle);
        let part = heard(&l).0;
        assert!(
            part.ch[0][..20000] == original.ch[0][..20000] && part.ch[0][20000..60000] != original.ch[0][20000..60000]
        );
        // Closing during a job, and the whole editor with it.
        l.key(Key::Char('A'), Mods { ctrl: true, ..Mods::default() });
        click(&mut l, Fix::Deverb);
        let progress = l.desk.job.as_ref().unwrap().progress.clone();
        click(&mut l, Fix::Close);
        assert!(progress.stopped() && l.view.repair.is_none() && !playing(&l));
        assert!(Arc::ptr_eq(&original, &l.doc(|d| d.sample.clone())));
        open(&mut l);
        click(&mut l, Fix::Hear(Heard::Original));
        let shared = l.shared.clone();
        assert!(shared.preview.lock().unwrap().is_some());
        drop(l);
        assert!(shared.preview.lock().unwrap().is_none() && !shared.playing.load(Ordering::Relaxed));
    }

    #[test]
    fn turning_a_dial_turns_its_tool_on_and_asks_for_another_result() {
        let (mut l, _) = take(1.0);
        open(&mut l);
        wait(&mut l, idle);
        click(&mut l, Fix::Hear(Heard::Repaired));
        wait(&mut l, idle);
        let first = heard(&l).0;
        let (x, y) = at(&l, Target::Repair(Fix::Reduction));
        l.down(x, y, Btn::Left, Mods::default(), false);
        l.moved(x, y - 50.0, Mods::default());
        assert!(panel(&l).set.denoise && panel(&l).set.noise.amount == 0.75 && l.desk.job.is_none());
        assert_eq!(l.hint, "Noise reduction: -45 dB");
        l.up(Btn::Left);
        // The old one plays until the new one is there; the tops are not done again.
        assert!(l.desk.job.is_some() && Arc::ptr_eq(&heard(&l).0, &first));
        wait(&mut l, idle);
        assert!(!Arc::ptr_eq(&heard(&l).0, &first) && playing(&l));
        assert!(Arc::ptr_eq(&l.desk.made.as_ref().unwrap().1.declipped, &first));
        press(&mut l, Fix::Reduction, Btn::Left, true);
        assert_eq!(panel(&l).set.noise, Default::default());
        l.wheel(x, y, 4.0, Mods::default());
        assert_eq!(panel(&l).set.noise.amount, 0.5 + 4.0 / 64.0);
        press(&mut l, Fix::Reduction, Btn::Right, false);
        assert_eq!(panel(&l).set.noise, Default::default());
        // Paused, a stale one goes.
        l.key(Key::Space, Mods::default());
        wait(&mut l, idle);
        click(&mut l, Fix::Vocal);
        assert!(panel(&l).set.deverb && panel(&l).set.room.vocal && panel(&l).heard.is_none() && l.desk.job.is_none());
        // The level by hand, and found again.
        l.wheel(at(&l, Target::Repair(Fix::Level)).0, at(&l, Target::Repair(Fix::Level)).1, -8.0, Mods::default());
        assert_eq!(panel(&l).text(Fix::Level), "-3.0 dB");
        click(&mut l, Fix::AutoLevel);
        assert_eq!((panel(&l).set.level, panel(&l).text(Fix::Level).as_str()), (None, "0.0 dB"));
    }

    #[test]
    fn says_so_when_there_is_nothing_to_repair() {
        let (mut l, original) = logic(vec![(0..RATE).map(|i| (i as f32 * 0.05).sin() * 0.5).collect()]);
        open(&mut l);
        wait(&mut l, idle);
        assert_eq!((panel(&l).found, panel(&l).text(Fix::Level).as_str()), (None, "\u{2013}"));
        for f in [Fix::Hear(Heard::Repaired), Fix::Apply] {
            click(&mut l, f);
            wait(&mut l, idle);
            assert_eq!(panel(&l).message, "No clipping found");
            assert!(!playing(&l) && !panel(&l).locked && !l.doc(|d| d.can_undo()));
        }
        assert!(Arc::ptr_eq(&original, &l.doc(|d| d.sample.clone())));
        // Without a sample, or while recording, there is no strip.
        l.shared.armed.store(true, Ordering::Relaxed);
        paint(&mut l);
        assert!(l.view.repair.is_none());
        l.key(Key::Char('U'), Mods { ctrl: true, ..Mods::default() });
        assert!(l.view.repair.is_none() && l.hint.starts_with("Repair: "));
        l.shared.armed.store(false, Ordering::Relaxed);
        open(&mut l);
        l.pick(&MenuReq::Main(MenuId::Tools), Cmd::Tool(ToolCmd::Amp), 0.0, 0.0);
        paint(&mut l);
        assert!(l.view.repair.is_none() && l.view.amp.is_some(), "another panel takes its place");
    }

    #[test]
    fn learns_the_noise_from_the_selection() {
        let (mut l, _) = take(1.0);
        open(&mut l);
        click(&mut l, Fix::Learn);
        assert_eq!((panel(&l).message.as_str(), l.noise.is_none()), ("Select some noise first", true));
        l.doc(|d| d.select(0, 999));
        click(&mut l, Fix::Learn);
        assert!(panel(&l).message.starts_with("Too short") && l.noise.is_none() && !panel(&l).learned);
        l.doc(|d| d.select(0, 9999));
        l.key(Key::Char('U'), Mods { alt: true, ..Mods::default() });
        assert!(l.noise.is_some() && panel(&l).learned && panel(&l).set.denoise && l.doc(|d| d.sel.is_none()));
        // It is kept for the next time, until it is dropped.
        click(&mut l, Fix::Close);
        open(&mut l);
        assert!(panel(&l).learned && !panel(&l).set.denoise);
        click(&mut l, Fix::AutoNoise);
        assert!(l.noise.is_none() && !panel(&l).learned && panel(&l).set.denoise);
    }

    /// A clip sent for one tool opens at that tool, and what the tool made goes back to the clip.
    #[test]
    fn a_clip_sent_for_a_tool_opens_at_it() {
        use crate::cleanup_link::Tool;
        let (_, original) = take(1.0);
        for tool in [Tool::Declip, Tool::Declick, Tool::Menu(ToolCmd::Equalize), Tool::Menu(ToolCmd::VocalIsolate)] {
            let (id, link) = crate::cleanup_link::create();
            *link.tool.lock().unwrap() = Some(tool);
            let saved = state::Saved { sample: (*original).clone(), ..Default::default() };
            let blob = crate::cleanup_link::plugin_state(&saved, id);
            let json: serde_json::Value = serde_json::from_slice(&blob[8..]).unwrap();
            let params = Arc::new(TeslaParams::default());
            params.deserialize_fields(&serde_json::from_value(json["fields"].clone()).unwrap());
            let mut l = Logic::new(params);
            paint(&mut l);
            let on = l.view.repair.as_ref().map(|p| (p.set.declip, p.set.declick));
            let amp = l.view.amp.as_ref().map(|a| (a.eq.is_some(), a.voice.is_some()));
            let wanted = match tool {
                Tool::Declip => (Some((true, false)), None),
                Tool::Declick => (Some((false, true)), None),
                Tool::Menu(t) => (None, Some((t == ToolCmd::Equalize, t == ToolCmd::VocalIsolate))),
            };
            assert_eq!((on, amp), wanted, "{tool:?}");
            l.view.amp = None;
            l.return_to_track(None);
            assert!(link.request.lock().unwrap().is_some(), "{tool:?} has a way back");
        }
    }

    #[test]
    fn a_clip_gets_its_repaired_audio_back() {
        let (_, original) = take(1.0);
        let (id, link) = crate::cleanup_link::create();
        let saved = state::Saved { sample: (*original).clone(), ..Default::default() };
        let blob = crate::cleanup_link::plugin_state(&saved, id);
        let json: serde_json::Value = serde_json::from_slice(&blob[8..]).unwrap();
        let fields = serde_json::from_value(json["fields"].clone()).unwrap();
        let params = Arc::new(TeslaParams::default());
        params.deserialize_fields(&fields);
        assert!(!params.serialize_fields().contains_key(crate::cleanup_link::FIELD));
        // It opens for that, and says so once the clip has it.
        let mut l = Logic::new(params);
        paint(&mut l);
        assert!(panel(&l).linked);
        click(&mut l, Fix::Track);
        wait(&mut l, |l| l.desk.sent.is_some());
        let sent = link.request.lock().unwrap().take().unwrap();
        assert!(link.pending.load(Ordering::Acquire) && panel(&l).locked && peak(&sent) > 1.2);
        assert!(!l.doc(|d| d.can_undo()));
        link.finish("The clip is gone.");
        l.poll();
        assert!(!panel(&l).locked && panel(&l).message == "The clip is gone." && !l.doc(|d| d.can_undo()));
        paint(&mut l);
        click(&mut l, Fix::Track);
        wait(&mut l, |l| l.desk.sent.is_some());
        link.applied.store(true, Ordering::Release);
        link.active.store(false, Ordering::Release);
        link.finish("The clip has it.");
        l.poll();
        assert!(l.view.repair.is_none() && l.hint == "The clip has it.");
        assert_eq!(l.doc(|d| d.history()), ["Repair"]);
        paint(&mut l);
        assert!(!l.view.return_to_track, "once");

        // After other edits, the document as it is.
        let (_, link) = crate::cleanup_link::create();
        *l.shared.cleanup_link.lock().unwrap() = Some(link.clone());
        paint(&mut l);
        let (x, y) = at(&l, Target::ReturnTrack);
        l.down(x, y, Btn::Left, Mods::default(), false);
        l.up(Btn::Left);
        let sent = link.request.lock().unwrap().take().unwrap();
        assert!(Arc::ptr_eq(&sent, &l.doc(|d| d.sample.clone())) && l.view.repair.is_none());
        assert_eq!(l.doc(|d| d.history()), ["Repair"]);
        // Another sample has no way back to that clip.
        l.pick(&MenuReq::Main(MenuId::File), Cmd::New, 0.0, 0.0);
        assert!(l.link().is_none());
    }

    #[test]
    fn the_strip_fits_the_smallest_window() {
        let (mut l, _) = take(2.0);
        let save = |l: &mut Logic, name: &str, k: f32| {
            let (w, h) = l.size();
            let mut c = Canvas::new((w as f32 * k) as u32, (h as f32 * k) as u32, k).unwrap();
            l.paint(&mut c);
            if let Some(dir) = std::env::var_os("OS_SHOT_DIR") {
                c.pixmap.save_png(Path::new(&dir).join(format!("tesla-repair-{name}.png"))).unwrap();
            }
        };
        for (w, h) in [(view::W, view::H), (view::MIN_W, view::MIN_H)] {
            l.resize_to(w, h);
            open(&mut l);
            for linked in [false, true] {
                l.view.repair.as_mut().unwrap().linked = linked;
                for busy in [None, Some(40)] {
                    l.view.repair.as_mut().unwrap().busy = busy;
                    paint(&mut l);
                    let (w, h) = (w as f32, h as f32);
                    let all: Vec<Hit> = l.hits.iter().filter(|h| matches!(h.t, Target::Repair(_))).cloned().collect();
                    assert_eq!(all.len(), 19 + [1, 2][usize::from(linked && busy.is_none())]);
                    for (i, a) in all.iter().enumerate() {
                        assert!(a.r.x >= 0.0 && a.r.y >= 0.0 && a.r.right() <= w && a.r.bottom() <= h, "{:?}", a.t);
                        for b in &all[i + 1..] {
                            let apart = a.r.right() <= b.r.x
                                || b.r.right() <= a.r.x
                                || a.r.bottom() <= b.r.y
                                || b.r.bottom() <= a.r.y;
                            assert!(
                                a.t != b.t && (apart || a.t == Target::Repair(Fix::Panel)),
                                "{:?} on {:?}",
                                a.t,
                                b.t
                            );
                        }
                    }
                }
            }
            l.view.repair.as_mut().unwrap().busy = None;
            wait(&mut l, idle);
            save(&mut l, &format!("{w}"), 1.0);
            click(&mut l, Fix::Hear(Heard::Repaired));
            save(&mut l, &format!("{w}-busy"), 1.0);
            wait(&mut l, idle);
            save(&mut l, &format!("{w}-repaired"), 2.0);
            click(&mut l, Fix::Close);
        }
    }
}
