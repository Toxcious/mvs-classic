//! Offline Lab review. Only the copy drives the preview. The match retains its own World and controllers.
mod detection;
use super::{MatchCamera, MatchLoop, STEP, Shell, World};
use crate::{
    highlight::keep::Kept,
    lab_tools::{FrameIn, LabTools, Pins},
};
use detection::{Contacts, Detector, HISTORY, Pair};
use mvs_sim::{ai::bt::BtBot, input::NO_INPUT, state::hash_of};
use mvs_ui::menu::MenuInput;
use std::collections::VecDeque;

const INTERVAL: u32 = 30;
const EXTRA: u32 = 60;

#[derive(Clone, Copy)]
struct Tick {
    input: Pair,
    hash: u64,
    hits: usize,
    damage: f64,
}

#[derive(Default)]
struct History {
    tick: u32,
    saves: VecDeque<Kept>,
    frames: VecDeque<Tick>,
    detector: Detector,
    pins: Vec<Option<Pins>>,
    revision: u64,
}

struct Clip {
    root: Kept,
    frames: Vec<Tick>,
    pins: Vec<Option<Pins>>,
    first: u32,
    from: u32,
    end: u32,
    lo: u32,
    hi: u32,
    limit: u32,
}

impl Clip {
    fn last(&self) -> u32 {
        self.root.tick + self.frames.len() as u32 - 1
    }
    fn focus(&self) -> u32 {
        self.first.saturating_sub(30).clamp(self.lo, self.hi)
    }
    fn at(&self, t: u32) -> Tick {
        self.frames[(t - self.root.tick) as usize]
    }
    fn hits(&self) -> usize {
        (self.lo..=self.hi).map(|t| self.at(t).hits).sum()
    }
}

struct Review {
    at: usize,
    state: Kept,
    cam: MatchCamera,
    playing: bool,
    elapsed: f64,
    previous: u32,
    repeat: f64,
    seeks: Vec<(Kept, MatchCamera)>,
    pad: bool,
    slow: bool,
    failed: bool,
}

impl Review {
    fn cursor(&self) -> u32 {
        self.state.tick.saturating_sub(1)
    }
    fn seek(&mut self, c: &Clip, to: u32, aspect: f64) -> bool {
        let reset = to < self.state.tick;
        if reset {
            if let Some((state, cam)) = self.seeks.iter().rev().find(|(state, _)| state.tick <= to) {
                self.state = state.clone();
                self.cam = cam.clone();
                self.cam.rig.resize(aspect);
            } else {
                self.state = c.root.clone();
                self.cam = MatchCamera::new(&self.state.world, aspect);
            }
        }
        while self.state.tick <= to {
            if self.state.tick > c.root.tick
                && self.state.tick.is_multiple_of(INTERVAL)
                && self.seeks.last().is_none_or(|(s, _)| s.tick < self.state.tick)
            {
                self.seeks.push((self.state.clone(), self.cam.clone()));
            }
            let f = c.at(self.state.tick);
            let w = &mut self.state.world;
            w.events.clear();
            LabTools::apply_saved(w, &c.pins);
            crate::replay::play::think(w, &mut self.state.bots, &mut [NO_INPUT; 2], false);
            w.step(&f.input);
            LabTools::apply_saved(w, &c.pins);
            self.cam.step(w);
            self.state.tick += 1;
            if hash_of(w) != f.hash {
                eprintln!("lab review: mismatch at {}", self.cursor());
                self.failed = true;
                self.playing = false;
                break;
            }
        }
        reset
    }
}

#[derive(Default)]
pub(super) struct Attempts {
    history: History,
    clips: VecDeque<Clip>,
    review: Option<Box<Review>>,
    notice: Option<(usize, f64, u32)>,
    empty_until: f64,
}
impl Attempts {
    /// Allocate on the first enabled frame only. Disabling drops snapshots and saved clips together.
    pub(super) fn set_enabled(slot: &mut Option<Box<Self>>, enabled: bool) {
        if enabled != slot.is_some() {
            *slot = enabled.then(Box::default);
        }
    }
    pub(super) fn reviewing(&self) -> bool {
        self.review.is_some()
    }
    pub(super) fn cut(&mut self) {
        self.save();
        self.history = History::default();
        for c in &mut self.clips {
            c.limit = c.last();
        }
    }
    pub(super) fn before(&mut self, w: &World, bots: &[Option<BtBot>], tools: Option<&LabTools>) {
        let pins = tools.map_or(&[][..], |t| t.pins.as_slice());
        let revision = tools.map_or(0, |t| t.revision);
        if self.history.revision != revision || self.history.pins != pins {
            self.cut();
            self.history.revision = revision;
            self.history.pins = pins.to_vec();
        }
        let h = &mut self.history;
        if h.tick.is_multiple_of(INTERVAL) {
            if h.tick >= HISTORY + EXTRA + INTERVAL {
                h.saves.pop_front();
                h.frames.drain(..INTERVAL as usize);
            }
            h.saves.push_back(Kept { tick: h.tick, world: w.clone(), bots: bots.to_vec() });
        }
    }
    pub(super) fn after(&mut self, w: &World, input: Pair) {
        let h = &mut self.history;
        let s = Contacts::read(w);
        let f = Tick { input, hash: hash_of(w), hits: s.hits, damage: s.damage };
        for c in &mut self.clips {
            if h.tick <= c.limit && h.tick == c.last() + 1 {
                c.frames.push(f)
            }
        }
        h.frames.push_back(f);
        let done = h.detector.observe(w, h.tick, input[0], &s);
        h.tick += 1;
        if done {
            self.save();
        }
    }
    fn save(&mut self) {
        let h = &mut self.history;
        let Some(a) = h.detector.active.take() else { return };
        let end = h.tick - 1;
        let Some(root) = h.saves.iter().rev().find(|k| k.tick <= a.from.saturating_sub(EXTRA)).or(h.saves.front())
        else {
            return;
        };
        let frames = h.frames.iter().skip((root.tick - h.saves[0].tick) as usize).copied().collect();
        let from = a.from.max(root.tick);
        if self.clips.len() == 5 {
            self.clips.pop_back();
        }
        self.clips.push_front(Clip {
            root: root.clone(),
            frames,
            pins: h.pins.clone(),
            first: a.first,
            from,
            end,
            lo: from,
            hi: end,
            limit: end + EXTRA,
        });
        self.empty_until = 0.;
        let c = &self.clips[0];
        let damage = (a.first..=a.last).map(|t| c.at(t).damage).sum();
        self.notice = Some((a.hits, damage, a.last - a.first + 1));
    }
    fn select(&mut self, at: usize, aspect: f64, pad: bool) {
        let c = &self.clips[at];
        let mut r = Box::new(Review {
            at,
            state: c.root.clone(),
            cam: MatchCamera::new(&c.root.world, aspect),
            playing: true,
            elapsed: 0.,
            previous: u32::MAX,
            repeat: 0.,
            seeks: Vec::new(),
            pad,
            slow: false,
            failed: false,
        });
        r.seek(c, c.focus(), aspect);
        self.review = Some(r);
    }
    // Presentation ticks follow the frame clock, including on a paused Lab menu.
    fn control(&mut self, input: FrameIn, escape: bool, dt: f64, aspect: f64) -> Action {
        let r = self.review.as_mut().unwrap();
        let buttons = input.pad.map_or(0, |p| p.buttons);
        let edge = buttons & !r.previous;
        r.previous = buttons;
        let key =
            |s: &str| input.menu.iter().any(|e| matches!(e,MenuInput::Key{key,down:true,repeat:false,..} if *key==s));
        if edge != 0 {
            r.pad = true
        } else if input.menu.iter().any(|e| matches!(e, MenuInput::Key { down: true, .. })) {
            r.pad = false
        }
        let down = |s: &str, n: u32| key(s) || edge & (1 << n) != 0;
        if escape || down("Escape", 1) {
            return Action::Close;
        }
        let i = r.at;
        if down("Up", 4) || down("Down", 5) {
            let j =
                if down("Up", 4) { (i + 1) % self.clips.len() } else { (i + self.clips.len() - 1) % self.clips.len() };
            let pad = r.pad;
            self.select(j, aspect, pad);
            return Action::Reset;
        }
        if r.failed {
            return Action::Hold;
        }
        let c = &mut self.clips[i];
        let cur = r.cursor();
        let mut to = cur;
        if down("I", 6) {
            c.lo = cur.min(c.hi);
            r.playing = false;
        }
        if down("O", 7) {
            c.hi = cur.max(c.lo);
            r.playing = false;
        }
        if down("U", 11) {
            c.lo = c.from;
            c.hi = c.end;
            r.playing = false;
        }
        if down("S", 10) {
            r.slow = !r.slow
        }
        let step = buttons & (3 << 14);
        let repeat = step != 0 && r.repeat <= 0.;
        if step == 0 {
            r.repeat = 0.25
        } else if repeat {
            r.repeat = 0.05
        } else {
            r.repeat -= dt;
        }
        let arrow = |s: &str, b: u32| {
            down(s, b)
                || repeat && step & (1 << b) != 0
                || input.menu.iter().any(|e| matches!(e,MenuInput::Key{key,down:true,repeat:true,..} if *key==s))
        };
        if arrow("Left", 14) || arrow("Right", 15) {
            r.playing = false;
            to = if arrow("Left", 14) { cur.saturating_sub(1).max(c.root.tick) } else { (cur + 1).min(c.last()) };
        } else if down("R", 2) || down("F", 3) {
            to = if down("R", 2) { c.lo } else { c.focus() };
            r.playing = true;
            r.elapsed = 0.;
        } else if down("SpaceBar", 0) || key("Enter") {
            r.playing = !r.playing;
            if r.playing && (cur >= c.hi || cur < c.lo) {
                to = c.lo
            }
        } else if r.playing {
            r.elapsed += dt * if r.slow { 0.25 } else { 1. };
            while r.elapsed >= STEP && to < c.hi {
                r.elapsed -= STEP;
                to += 1;
            }
            if to >= c.hi {
                r.playing = false;
                r.elapsed = 0.;
            }
        }
        if cur == to {
            return Action::Hold;
        }
        if r.seek(c, to, aspect) { Action::Reset } else { Action::Step }
    }
}
enum Action {
    Hold,
    Close,
    Step,
    Reset,
}

impl MatchLoop {
    pub(super) fn open_review(&mut self, sh: &mut Shell, pad: bool) {
        let Some(a) = self.attempts.as_deref_mut() else { return };
        if a.clips.is_empty() {
            a.save();
        }
        if a.clips.is_empty() {
            a.empty_until = self.real + 3.;
            return;
        }
        let [x, y] = sh.swap.size;
        a.select(0, f64::from(x) / f64::from(y), pad);
        self.rumble.stop_all(&mut sh.devices);
        self.menu_list.clear();
        self.fx.clear();
        self.poser.reset();
        self.preview_pose(sh);
    }
    fn preview_pose(&mut self, sh: &mut Shell) {
        if let Some(r) = self.attempts.as_mut().and_then(|a| a.review.as_mut()) {
            self.poser.place(&r.state.world);
            if let Some(renderer) = &mut sh.renderer {
                renderer.scenery_platforms(&r.state.world);
            }
        }
    }
    pub(super) fn review_frame(&mut self, sh: &mut Shell, dt: f64) -> crate::Result<()> {
        let lab = self.lab.as_mut().unwrap();
        let (input, escape, _, _) = lab.frame_input(sh);
        let buttons = input.pad.map_or(0, |p| p.buttons);
        let escape = escape
            || lab.review_key.is_some_and(|k| {
                input.menu.iter().any(|e| matches!(e,MenuInput::Key{key,down:true,repeat:false,..} if *key==k))
            });
        let [x, y] = sh.swap.size;
        let aspect = f64::from(x) / f64::from(y);
        self.menu_list.clear();
        let a = self.attempts.as_mut().unwrap();
        match a.control(input, escape, dt, aspect) {
            Action::Close => {
                lab.resume_after_review(buttons);
                a.review = None;
                sh.devices.resume_all();
                self.poser.reset();
                self.fx.clear();
                self.poser.place(&self.world);
                if let Some(renderer) = &mut sh.renderer {
                    renderer.scenery_platforms(&self.world);
                }
            }
            Action::Hold => {}
            a => {
                if matches!(a, Action::Reset) {
                    self.poser.reset();
                    self.fx.clear();
                }
                self.preview_pose(sh);
                let r = self.attempts.as_ref().unwrap().review.as_ref().unwrap();
                self.poser.set_camera(r.cam.rig.root, r.cam.rig.pov.up);
                self.poser.present(&r.state.world, 1., &mut self.fighters, &mut self.actors);
                self.fx.camera = Some(mvs_render::fx::CameraRoot::of(&r.cam.rig));
                self.fx.step(&r.state.world, &self.fighters, &self.actors)?;
            }
        }
        Ok(())
    }
    // Only draw sees the preview World. Restore the live one even on a renderer error.
    pub(super) fn draw_with_review(&mut self, sh: &mut Shell, dt: f64) -> crate::Result<()> {
        if let Some(r) = self.attempts.as_mut().and_then(|a| a.review.as_mut()) {
            r.cam.rig.resize(f64::from(sh.swap.size[0]) / f64::from(sh.swap.size[1]));
            std::mem::swap(&mut self.world, &mut r.state.world);
            std::mem::swap(&mut self.cam, &mut r.cam);
        }
        let out = self.draw(sh, dt);
        if let Some(r) = self.attempts.as_mut().and_then(|a| a.review.as_mut()) {
            std::mem::swap(&mut self.world, &mut r.state.world);
            std::mem::swap(&mut self.cam, &mut r.cam);
        }
        out
    }
}

impl Attempts {
    pub(super) fn overlay(
        &self,
        now: f64,
        menu: bool,
        world: &World,
        key: Option<&'static str>,
        pad: bool,
    ) -> Option<mvs_ui::hud::lab_review::Overlay> {
        use mvs_ui::hud::lab_review::{Overlay, Timeline};
        if let Some(r) = &self.review {
            let c = &self.clips[r.at];
            let first = c.root.tick;
            let ticks =
                c.frames.iter().enumerate().filter(|(_, f)| f.hits != 0).map(|(i, _)| i as u32 + first).collect();
            return Some(Overlay::Review(Timeline {
                number: r.at + 1,
                count: self.clips.len(),
                hits: c.hits(),
                damage: world.fighter(world.players[1]).stats.damage,
                lo: c.lo,
                hi: c.hi,
                first,
                last: c.last(),
                cursor: r.cursor(),
                ticks,
                pad: r.pad,
                slow: r.slow,
                playing: r.playing,
                failed: r.failed,
            }));
        }
        if menu {
            return None;
        }
        let compact = self.history.detector.active.is_some();
        if self.empty_until > now && !compact {
            return Some(Overlay::Empty);
        }
        Some(match self.notice {
            Some((hits, damage, frames)) => Overlay::Saved { hits, damage, frames, key, pad, compact },
            None if compact => Overlay::Recording,
            None => Overlay::Ready,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mvs_sim::setup::{MatchPlayer, MatchSetup};
    use mvs_store::Store;
    use mvs_ui::menu::input::MenuPad;

    #[test]
    fn disabled_has_no_recorder() {
        let mut slot = None;
        for _ in 0..600 {
            Attempts::set_enabled(&mut slot, false);
            assert!(slot.is_none());
        }
        assert_eq!(std::mem::size_of_val(&slot), std::mem::size_of::<usize>());
    }

    #[test]
    fn keep_five_across_resets_and_trim_without_writing_to_training() {
        let Ok(store) = Store::open(mvs_store::dev_store_dir()) else {
            eprintln!("no local store, skipping Lab review");
            return;
        };
        let setup = MatchSetup {
            players: vec![MatchPlayer { character: Some("shaggy".into()), ..Default::default() }; 2],
            ..Default::default()
        };
        let data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
        let mut root = World::new(std::sync::Arc::new(data), 1, &setup).unwrap();
        for _ in 0..90 {
            root.events.clear();
            root.step(&[NO_INPUT; 2]);
        }
        let [p, b] = [root.players[0], root.players[1]];
        root.fighter_mut(p).body.x = -85.;
        root.fighter_mut(b).body.x = 85.;
        use mvs_ui::hud::lab_review::Overlay;
        let mut a = Attempts::default();
        let hud = |a: &Attempts| a.overlay(0., false, &root, Some("F6"), false);
        assert!(matches!(hud(&a), Some(Overlay::Ready)));
        assert!(a.overlay(0., true, &root, None, false).is_none());
        let mut saw_recording = false;
        let aspect = 16. / 9.;
        for i in 0..6 {
            let mut w = root.clone();
            w.fighter_mut(b).stats.damage = i as f32;
            let lead = if i == 5 { 800 } else { 60 };
            for t in 0..lead + 160 {
                let mut x = [NO_INPUT; 2];
                if t >= lead {
                    x[0].x = 1.;
                    x[0].attack = [lead, lead + 16, lead + 32].contains(&t);
                }
                w.events.clear();
                a.before(&w, &[], None);
                w.step(&x);
                a.after(&w, x);
                if a.history.detector.active.is_some() {
                    if i == 0 {
                        assert!(matches!(hud(&a), Some(Overlay::Recording)));
                        saw_recording = true;
                    } else {
                        assert!(matches!(hud(&a), Some(Overlay::Saved { compact: true, .. })));
                    }
                }
            }
            a.cut();
            assert!(saw_recording);
            assert!(matches!(hud(&a), Some(Overlay::Saved { compact: false, .. })));
            assert_eq!(a.clips.len(), (i + 1).min(5));
            let (hits, damage, span) = a.notice.unwrap();
            assert_eq!(hits, 3);
            assert!(damage > 0. && span > 1);
        }
        let hash = hash_of(&root);
        for i in 0..5 {
            a.select(i, aspect, false);
            let c = &a.clips[i];
            let r = a.review.as_mut().unwrap();
            assert_eq!(c.hits(), 3);
            assert_eq!(r.state.world.fighter(b).stats.damage, (5 - i) as f32);
            r.seek(c, c.last(), aspect);
            r.seek(c, c.first, aspect);
            assert!(!r.failed);
        }
        let pad = |buttons| FrameIn { pad: Some(MenuPad { buttons, ..Default::default() }), ..Default::default() };
        a.control(pad(0), false, 0., aspect);
        a.control(pad(1 << 7), false, 0., aspect);
        assert_eq!(a.clips[4].hits(), 1);
        a.control(pad(1 << 11), false, 0., aspect);
        assert_eq!(a.clips[4].hits(), 3);
        a.control(pad(1 << 4), false, 0., aspect);
        assert_eq!(a.review.as_ref().unwrap().at, 0);
        assert_eq!(hash_of(&root), hash);
        let mut slot = Some(Box::new(a));
        Attempts::set_enabled(&mut slot, false);
        assert!(slot.is_none());
        Attempts::set_enabled(&mut slot, true);
        let fresh = slot.unwrap();
        assert!(matches!(hud(&fresh), Some(Overlay::Ready)));
        assert!(fresh.clips.is_empty() && !fresh.reviewing());
    }
}
