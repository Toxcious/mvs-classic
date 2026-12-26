//! Timeline presentation. Read continuous layers from the displayed
//! snapshot. Only a live tick can enqueue a pulse, each one once.
use mvs_sim::package::script::time::{Cue, Key, cues};
use mvs_view::free_cam::FreeCam;

/// The most ticks a rollback of a match of `slots` players runs again.
pub(crate) fn redo(slots: usize) -> i32 {
    use mvs_net::session::{keep_behind_for, max_prediction_for};
    i32::try_from(max_prediction_for(slots) + keep_behind_for(slots)).expect("a few ticks")
}

#[derive(Default)]
pub(crate) struct Pulses {
    // One ledger per match revision. Offline confirmation is monotonic.
    newest: Option<i32>,
    seen: Vec<Key>,
    pending: Vec<Key>,
    // Online the displayed tick is a prediction: the ticks a correction can move a timeline by.
    redo: Option<i32>,
    // A six-tick layer can end before remote inputs arrive. Keep its one-shot
    // sound from the corrected line, even when there is no longer a visual.
    sounds: Option<Sounds>,
}

#[derive(Default)]
struct Sounds {
    // At most one mixed pulse per tick. Unconfirmed ticks are bounded by the prediction window.
    predicted: Vec<(u32, i32)>,
    last: Option<i32>,
    ready: bool,
}

impl Sounds {
    fn step(&mut self, tick: u32, pulse: Option<i32>) {
        while self.predicted.last().is_some_and(|&(t, _)| t >= tick) {
            self.predicted.pop();
        }
        if let Some(world_tick) = pulse {
            self.predicted.push((tick, world_tick));
        }
    }

    fn release(&mut self, confirmed: u32, catching_up: bool) {
        let n = self.predicted.partition_point(|&(tick, _)| tick < confirmed);
        for (_, world_tick) in self.predicted.drain(..n) {
            // KO zoom can hold the same world tick for several session ticks.
            self.ready |= self.last != Some(world_tick);
            self.last = Some(world_tick);
        }
        self.ready &= !catching_up;
    }
}

impl Pulses {
    /// `slots`: an online match's players, whose timelines a rollback can start again a few ticks off.
    pub(crate) fn new(slots: Option<usize>) -> Self {
        Self { redo: slots.map(redo), ..Self::default() }
    }

    /// The cue's pulse is due: at its tick, or online up to a rollback's depth later (a remote player's move first
    /// shows some ticks after its start).
    fn due(&self, c: &Cue) -> bool {
        let late = |redo: i32| c.pulse_at.is_some_and(|at| c.age >= at && i32::from(c.age - at) <= redo);
        c.pulse || self.redo.is_some_and(late)
    }

    /// Whether `k` is the cue's pulse. Online a correction moves a timeline's start; one that begins after the whole
    /// length of the other is another.
    fn same(&self, k: &Key, c: &Cue) -> bool {
        let Some(redo) = self.redo else { return *k == c.key };
        let moved = i64::from(k.start.abs_diff(c.key.start));
        // A stock loss clears the timeline. A new stock can begin the same one before the old duration expires.
        (k.owner, k.generation, k.ordinal) == (c.key.owner, c.key.generation, c.key.ordinal)
            && moved <= i64::from(redo)
            && moved < i64::from(c.ticks)
    }

    fn confirm(&mut self, active: impl Iterator<Item = Cue>) -> bool {
        let mut sound = false;
        for c in active {
            if !self.due(&c) {
                continue;
            }
            if self.newest.is_some_and(|t| t > c.key.tick) {
                continue;
            }
            if self.newest != Some(c.key.tick) {
                // (offline only the same tick comes twice)
                let from = c.key.tick - 2 * self.redo.unwrap_or(0);
                self.seen.retain(|k| self.redo.is_some() && k.tick >= from);
                self.newest = Some(c.key.tick);
            }
            // The layer's pulse, corrected to another tick, was played.
            if !self.seen.iter().any(|k| self.same(k, &c)) {
                self.seen.push(c.key);
                self.pending.push(c.key);
                sound |= c.sound;
            }
        }
        sound
    }

    /// Capture pulses in the same steps the session already runs. A prediction
    /// which held can be confirmed without visiting that World a second time.
    pub(crate) fn advance(
        &mut self,
        session: &mut mvs_net::session::Session,
        w: &mut mvs_sim::World,
        bots: &mut [Option<mvs_sim::ai::bt::BtBot>],
        input: mvs_sim::InputState,
        now: f64,
    ) -> mvs_net::session::Advance {
        let sounds = self.sounds.get_or_insert_with(Sounds::default);
        let from = session.confirmed();
        let adv = session.advance_observed(
            w,
            bots,
            input,
            now,
            Some(&mut |k, world| {
                // The snapshot may also include previously confirmed ticks.
                if k >= from {
                    sounds.step(k, cues(world).find(|c| c.pulse && c.sound).map(|c| c.key.tick));
                }
            }),
        );
        sounds.release(session.confirmed(), adv.catching_up);
        adv
    }

    pub(crate) fn live(&mut self, w: &mvs_sim::World) -> bool {
        // Draw only a layer still visible in the displayed snapshot. A sound
        // can't be undone, so online it comes from the confirmed ticks.
        let local = self.confirm(cues(w));
        self.sounds.as_mut().map_or(local, |s| std::mem::take(&mut s.ready))
    }

    fn take(&mut self, mut active: impl Iterator<Item = Cue>) -> bool {
        if self.pending.is_empty() {
            return false;
        }
        let show = active.any(|c| {
            self.pending.iter().any(|k| {
                let same = match self.redo {
                    None => {
                        (k.owner, k.generation, k.start, k.ordinal)
                            == (c.key.owner, c.key.generation, c.key.start, c.key.ordinal)
                    }
                    Some(_) => self.same(k, &c),
                };
                same && c.key.tick >= k.tick
            })
        });
        self.pending.clear();
        show
    }

    pub(crate) fn flash(&mut self, w: &mvs_sim::World, c: &mut mvs_ui::canvas::Canvas<'_>, reviewing: bool) {
        if self.take(cues(w)) && !reviewing {
            c.rect_fill([0.; 2], c.size.map(f64::from), [0.76, 0.94, 1., 0.46]);
        }
    }
}

fn envelope(c: Cue, alpha: f32) -> f64 {
    let t = (f64::from(c.age) + f64::from(alpha.clamp(0., 1.))) / f64::from(c.ticks);
    4. * t * (1. - t)
}

pub(crate) fn camera(w: &mvs_sim::World, alpha: f32) -> Option<FreeCam> {
    let zoom = cues(w).map(|c| envelope(c, alpha) * f64::from(c.zoom_percent) * 0.01).fold(0., f64::max);
    (zoom > 0.).then(|| FreeCam::new(0., 0., 1. - zoom))
}

pub(crate) fn dim(w: &mvs_sim::World, c: &mut mvs_ui::canvas::Canvas<'_>, alpha: f32) {
    let amount = cues(w).map(|c| envelope(c, alpha) * f64::from(c.dim_percent) * 0.01).fold(0., f64::max);
    if amount > 0. {
        c.rect_fill([0.; 2], c.size.map(f64::from), [0.015, 0.02, 0.09, amount]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_sounds_survive_corrections_only_on_the_confirmed_line() {
        let mut s = Sounds::default();
        s.step(12, Some(12));
        s.release(12, false);
        assert!(!s.ready);
        s.step(10, None);
        s.release(13, false);
        assert!(!s.ready, "a predicted pulse was taken back");
        s.step(14, Some(14));
        s.step(14, Some(14));
        s.step(21, None);
        s.release(14, false);
        assert!(!s.ready);
        s.release(22, false);
        assert!(std::mem::take(&mut s.ready), "the short effect already ended");
        s.step(22, Some(14));
        s.release(23, false);
        assert!(!s.ready, "confirmed only once");
        s.step(24, Some(24));
        s.release(25, true);
        s.release(26, false);
        assert!(!s.ready, "a spectator stays quiet during catch-up");
    }

    #[test]
    fn retained_pulses_play_once_and_abandoned_layers_leave_no_flash() {
        let mut p = Pulses::default();
        let cue = Cue {
            key: Key { owner: 0, generation: 1, start: 120, tick: 122, ordinal: 0 },
            age: 2,
            ticks: 6,
            zoom_percent: 15,
            dim_percent: 48,
            pulse: true,
            pulse_at: Some(2),
            sound: true,
        };
        assert_eq!(envelope(cue, 1.), 1.);
        assert!(p.confirm([cue].into_iter()));
        assert!(!p.confirm([cue].into_iter()));
        assert!(p.take([cue].into_iter()));
        assert!(!p.take([cue].into_iter()));
        assert!(!p.confirm([cue].into_iter()));
        let mut next = cue;
        next.key.tick += 10;
        next.key.start += 10;
        assert!(p.confirm([next].into_iter()));
        assert!(!p.take(std::iter::empty()));
        assert!(!p.confirm([cue].into_iter()));
        assert!(Pulses::default().confirm([cue].into_iter()));
    }

    #[test]
    fn a_pulse_a_rollback_moved_does_not_play_again() {
        let cue = |start: i32| Cue {
            key: Key { owner: 0, generation: 1, start, tick: start + 2, ordinal: 0 },
            age: 2,
            ticks: 6,
            zoom_percent: 0,
            dim_percent: 0,
            pulse: true,
            pulse_at: Some(2),
            sound: true,
        };
        let mut p = Pulses::new(Some(2));
        assert!(p.confirm([cue(120)].into_iter()));
        assert!(!p.confirm([cue(123)].into_iter()));
        assert!(p.confirm([Cue { key: Key { owner: 1, ..cue(123).key }, ..cue(123) }].into_iter()));
        assert!(p.confirm([cue(200)].into_iter()));
        assert!(!p.confirm([cue(203)].into_iter()));
        // a remote move first seen two ticks past its pulse: late, once, and no flash once it was taken back
        let late = |tick: i32| Cue { age: 4, pulse: false, key: Key { tick, ..cue(300).key }, ..cue(300) };
        assert!(p.confirm([late(304)].into_iter()));
        assert!(!p.confirm([late(305)].into_iter()));
        assert!(!p.take(std::iter::empty()));
        assert!(!Pulses::default().confirm([late(304)].into_iter()));
        // the next one, begun after the whole length of the last
        assert!(p.confirm([cue(306)].into_iter()));
        let respawned = Cue { key: Key { generation: 2, ..cue(309).key }, ..cue(309) };
        assert!(!p.take([respawned].into_iter()), "a new stock cannot draw an old flash");
        assert!(p.confirm([respawned].into_iter()));
        assert!(p.take([respawned].into_iter()));
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn lab_correction_removes_the_camera_and_does_not_repeat_the_pulse() {
    use mvs_sim::InputState;
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let plan = super::Plan::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/lab-fighters").as_path(),
    )
    .unwrap();
    let k = super::tests::key(plan, "mod.example.eclipse", "shaggy");
    let mut w = k.bind(k.data(&store).unwrap(), &store).unwrap();
    let idle = InputState::default();
    for _ in 0..118 {
        w.step(&[idle; 2]);
    }
    for (i, x) in [0., 360.].into_iter().enumerate() {
        let id = w.players[i];
        let b = &mut w.fighter_mut(id).body;
        b.x = x;
        b.prev_x = x;
    }
    let before = w.clone();
    w.step(&[InputState { special: true, ..idle }, idle]);
    w.step(&[idle; 2]);
    w.step(&[idle; 2]);
    let saved = w.clone();
    w.step(&[idle; 2]);
    let mut p = Pulses::default();
    assert!(camera(&w, 1.).is_some());
    assert!(p.live(&w));
    assert!(p.take(cues(&w)));
    w.clone_from(&saved);
    w.step(&[idle; 2]);
    assert!(!p.live(&w));
    assert!(!p.take(cues(&w)));
    w.clone_from(&before);
    for _ in 0..4 {
        w.step(&[idle; 2]);
    }
    assert!(camera(&w, 1.).is_none());
    assert!(!p.live(&w));
}
