//! (the port's own) The play of the match's pick: the match's moments scored from its events, tick by tick
//! (`docs/experimental.md` "KO Cam"). A moment is the run of one hitter on one victim within the victim's hitstun
//! combo (the sim's own count and damage, `Event::ComboCounts`): each hitter that joins the combo keeps a run of its
//! own and adds the damage of its own hits. Its score is that damage, half again when the victim is rung out within
//! RING_OUT_WITHIN ticks of the run's last hit (every run of the combo that hit it last within that time); below
//! MIN_DAMAGE it is no moment; a tie keeps the earlier.
//!
//! The combo ends where the build resets it: PandaGameMode's ResetHitstunCount timer (0.01 s, the next tick) once
//! the victim's hitstun ends (`mvs_sim::combat::hit::stun_changed`), which the events show as the victim's count or
//! damage back down at its next hit; and at the victim's ring-out. The timer runs from the hitstun's end, not from a
//! hit, so no gap between hits is a rule of its own.
//!
//! Only events: online the confirmed line's events reach it as they do offline (`Keep::note_events`), so the pick
//! is the same on every game of a match.
// Deviation: the bonus for a ring-out off a platform is not scored: the events (`Event::Ko` names the fighter only)
// do not say where the victim was hit from, and the pick reads nothing but the events.

use mvs_sim::{Event, Real};

/// The least damage a moment is (port design: a Hard bot's combos reach about 20).
pub const MIN_DAMAGE: f64 = 20.0;
/// The ticks after the run's last hit a ring-out of its victim counts for it (1 s; port design).
pub const RING_OUT_WITHIN: u32 = 60;
/// The score's factor for a run whose victim was rung out (port design).
pub const RING_OUT_FACTOR: f64 = 1.5;

/// A run's identity: its victim, its hitter, its first hit's tick.
pub type MomentId = (i32, i32, u32);

/// One run: `hitter` (a fighter's id) on `victim`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moment {
    pub victim: i32,
    pub hitter: i32,
    /// The ticks stepped once the run's first hit and its last hit landed (each the tick's step that made them).
    pub first: u32,
    pub last: u32,
    /// The damage of the hitter's hits in the run (each the rise of the victim's hitstun damage it made).
    pub damage: f64,
    /// The tick of the victim's ring-out, when it came within RING_OUT_WITHIN of the run's last hit.
    pub ko: Option<u32>,
}

impl Moment {
    pub fn score(&self) -> f64 {
        if self.ko.is_some() { self.damage * RING_OUT_FACTOR } else { self.damage }
    }

    /// The tick the moment ends at: its ring-out's, else its last hit's.
    pub fn end(&self) -> u32 {
        self.ko.unwrap_or(self.last)
    }

    pub fn id(&self) -> MomentId {
        (self.victim, self.hitter, self.first)
    }
}

/// What a tick's events did to the pick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// A run that is not the best could now pass it with a ring-out: its state before it is worth keeping.
    Candidate(MomentId),
    /// A run is the new best.
    Best(MomentId),
}

/// A run within a combo.
#[derive(Clone, Copy, Debug)]
struct Run {
    moment: Moment,
    candidate: bool,
}

/// A victim's combo under way: its counts as last seen and the run of each hitter in it.
#[derive(Clone, Debug, Default)]
struct Combo {
    count: i32,
    damage: f64,
    runs: Vec<Run>,
}

/// The scored moments of a match.
#[derive(Clone, Debug)]
pub struct Pick {
    /// By victim id.
    combos: Vec<Combo>,
    best: Option<Moment>,
    /// The least damage a moment is (MIN_DAMAGE but in tests of bot matches).
    least: f64,
}

impl Default for Pick {
    fn default() -> Pick {
        Pick { combos: Vec::new(), best: None, least: MIN_DAMAGE }
    }
}

impl Pick {
    /// A pick whose moments are of `least` damage at least.
    pub fn with_least(least: f64) -> Pick {
        Pick { least, ..Pick::default() }
    }

    pub fn best(&self) -> Option<Moment> {
        self.best
    }

    /// The events of the step that made `ticks` ticks stepped, in order; what they changed pushed to `out`.
    pub fn note(&mut self, ticks: u32, events: &[Event], out: &mut Vec<Change>) {
        for e in events {
            match *e {
                Event::ComboCounts { fighter, juggler, hitstun_count, hitstun_damage, .. } => {
                    self.hit(ticks, fighter, juggler, hitstun_count, hitstun_damage, out);
                }
                Event::Ko { fighter } => self.ko(ticks, fighter, out),
                _ => {}
            }
        }
    }

    fn combo(&mut self, victim: i32) -> Option<&mut Combo> {
        let i = usize::try_from(victim).ok()?;
        if self.combos.len() <= i {
            self.combos.resize(i + 1, Combo::default());
        }
        self.combos.get_mut(i)
    }

    fn hit(&mut self, ticks: u32, victim: i32, hitter: i32, count: i32, damage: Real, out: &mut Vec<Change>) {
        if hitter == victim {
            return;
        }
        let d = f64::from(damage);
        let Some(c) = self.combo(victim) else { return };
        // The combo goes on while the victim's counts only grow; a count back down is the reset.
        // Unverified: a hit that adds no hitstun to a combo of one hitstun hit (the count 1 again) is taken as a new
        // combo: after a reset, the first hitstun hit shows the same count, and the two cannot be told apart.
        if count < c.count || d < c.damage || (count == c.count && count <= 1) {
            *c = Combo::default();
        }
        let rise = d - c.damage;
        c.count = count;
        c.damage = d;
        let i = match c.runs.iter().position(|r| r.moment.hitter == hitter) {
            Some(i) => i,
            None => {
                let moment = Moment { victim, hitter, first: ticks, last: ticks, damage: 0.0, ko: None };
                c.runs.push(Run { moment, candidate: false });
                c.runs.len() - 1
            }
        };
        let r = &mut c.runs[i];
        r.moment.last = ticks;
        r.moment.damage += rise;
        self.score(victim, i, false, out);
    }

    /// The victim's ring-out: every run of its combo that hit it within RING_OUT_WITHIN scores half again; the combo
    /// ends.
    fn ko(&mut self, ticks: u32, victim: i32, out: &mut Vec<Change>) {
        let Some(c) = self.combo(victim) else { return };
        let n = c.runs.len();
        for r in &mut c.runs {
            if ticks.saturating_sub(r.moment.last) <= RING_OUT_WITHIN {
                r.moment.ko = Some(ticks);
            }
        }
        for i in 0..n {
            self.score(victim, i, true, out);
        }
        if let Some(c) = self.combo(victim) {
            *c = Combo::default();
        }
    }

    /// The run `i` of `victim`'s combo against the best (`closing`: the combo ends with this call).
    fn score(&mut self, victim: i32, i: usize, closing: bool, out: &mut Vec<Change>) {
        let least = self.least;
        let best = self.best;
        let Some(r) = usize::try_from(victim).ok().and_then(|v| self.combos.get_mut(v)?.runs.get_mut(i)) else {
            return;
        };
        let m = r.moment;
        if m.damage < least {
            return;
        }
        match best {
            Some(b) if b.id() == m.id() => self.best = Some(m),
            Some(b) if m.score() <= b.score() => {
                // (a run under way that a ring-out would lift past the best)
                if m.ko.is_none() && !closing && !r.candidate && m.damage * RING_OUT_FACTOR > b.score() {
                    r.candidate = true;
                    out.push(Change::Candidate(m.id()));
                }
            }
            _ => {
                self.best = Some(m);
                out.push(Change::Best(m.id()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(victim: i32, hitter: i32, count: i32, damage: f64) -> Event {
        Event::ComboCounts {
            fighter: victim,
            juggler: hitter,
            juggle_count: count,
            juggle_damage: mvs_sim::math::real(damage),
            hitstun_count: count,
            hitstun_damage: mvs_sim::math::real(damage),
        }
    }

    /// The pick over (tick, events) and every change it made.
    fn picked(ticks: &[(u32, Vec<Event>)]) -> (Pick, Vec<(u32, Change)>) {
        let mut p = Pick::default();
        let mut all = Vec::new();
        let mut out = Vec::new();
        for (t, evs) in ticks {
            p.note(*t, evs, &mut out);
            all.extend(out.drain(..).map(|c| (*t, c)));
        }
        (p, all)
    }

    #[test]
    fn a_run_is_scored_by_its_hitstun_damage() {
        let (p, changes) =
            picked(&[(10, vec![hit(1, 0, 1, 8.0)]), (30, vec![hit(1, 0, 2, 15.0)]), (50, vec![hit(1, 0, 3, 24.0)])]);
        let b = p.best().unwrap();
        assert_eq!((b.victim, b.hitter, b.first, b.last, b.damage, b.ko), (1, 0, 10, 50, 24.0, None));
        assert_eq!(changes, vec![(50, Change::Best((1, 0, 10)))]);
    }

    #[test]
    fn below_the_least_damage_there_is_none() {
        let (p, changes) = picked(&[(10, vec![hit(1, 0, 1, 12.0)]), (20, vec![hit(1, 0, 2, 19.0)])]);
        assert_eq!(p.best(), None);
        assert!(changes.is_empty());
    }

    #[test]
    fn a_ring_out_within_a_second_counts_half_again() {
        let (p, _) = picked(&[
            (10, vec![hit(1, 0, 1, 15.0)]),
            (20, vec![hit(1, 0, 2, 28.0)]),
            (100, vec![hit(2, 0, 1, 10.0)]),
            (110, vec![hit(2, 0, 2, 22.0)]),
            (170, vec![Event::Ko { fighter: 2 }]),
        ]);
        let b = p.best().unwrap();
        assert_eq!((b.victim, b.ko, b.score()), (2, Some(170), 33.0));
        // (a ring-out past the second does not count)
        let (p, _) = picked(&[(10, vec![hit(1, 0, 1, 25.0)]), (71, vec![Event::Ko { fighter: 1 }])]);
        assert_eq!(p.best().unwrap().ko, None);
    }

    #[test]
    fn a_reset_starts_a_new_combo_and_ties_keep_the_earlier() {
        let (p, _) = picked(&[
            (10, vec![hit(1, 0, 1, 10.0)]),
            (20, vec![hit(1, 0, 2, 25.0)]),
            // (the reset put the counts back: a new run of the same pair, as big)
            (200, vec![hit(1, 0, 1, 12.0)]),
            (210, vec![hit(1, 0, 2, 25.0)]),
        ]);
        let b = p.best().unwrap();
        assert_eq!((b.first, b.damage), (10, 25.0));
        // (one hit of one hitstun and another: two runs)
        let (p, _) = picked(&[(10, vec![hit(1, 0, 1, 21.0)]), (200, vec![hit(1, 0, 1, 20.0)])]);
        assert_eq!(p.best().unwrap().first, 10);
    }

    #[test]
    fn each_hitter_keeps_its_own_run_in_a_combo() {
        let (p, _) = picked(&[
            (10, vec![hit(1, 0, 1, 10.0)]),
            // (a teammate joins the victim's combo; the first hitter goes on: each adds its own hits)
            (20, vec![hit(1, 2, 2, 18.0)]),
            (30, vec![hit(1, 0, 3, 28.0)]),
            (40, vec![hit(1, 2, 4, 35.0)]),
            (50, vec![hit(1, 0, 5, 47.0)]),
        ]);
        let b = p.best().unwrap();
        assert_eq!((b.hitter, b.first, b.last, b.damage), (0, 10, 50, 32.0));
        // (the ring-out goes to every run that hit within the second)
        let (p, _) = picked(&[
            (10, vec![hit(1, 0, 1, 12.0)]),
            (20, vec![hit(1, 2, 2, 34.0)]),
            (30, vec![hit(1, 0, 3, 46.0)]),
            (80, vec![Event::Ko { fighter: 1 }]),
        ]);
        let b = p.best().unwrap();
        assert_eq!((b.hitter, b.damage, b.ko), (0, 24.0, Some(80)));
        assert_eq!(b.score(), 36.0);
    }

    #[test]
    fn a_run_a_ring_out_could_lift_past_the_best_is_a_candidate() {
        let (p, changes) = picked(&[
            (10, vec![hit(1, 0, 1, 30.0)]),
            (100, vec![hit(0, 1, 1, 10.0)]),
            (110, vec![hit(0, 1, 2, 24.0)]),
            (150, vec![Event::Ko { fighter: 0 }]),
        ]);
        assert_eq!(
            changes,
            vec![
                (10, Change::Best((1, 0, 10))),
                (110, Change::Candidate((0, 1, 100))),
                (150, Change::Best((0, 1, 100)))
            ]
        );
        assert_eq!(p.best().unwrap().score(), 36.0);
        // (a ring-out ends the combo: the next hit on the victim starts another)
        let (p, _) = picked(&[
            (10, vec![hit(1, 0, 1, 25.0)]),
            (20, vec![Event::Ko { fighter: 1 }]),
            (300, vec![hit(1, 0, 2, 70.0)]),
        ]);
        assert_eq!(p.best().unwrap().first, 300);
    }

    #[test]
    fn hits_of_one_tick_in_order() {
        let (p, changes) = picked(&[(10, vec![hit(1, 0, 1, 12.0), hit(1, 0, 2, 23.0)])]);
        assert_eq!(p.best().unwrap().damage, 23.0);
        assert_eq!(changes, vec![(10, Change::Best((1, 0, 10)))]);
    }
}
