//! (the port's own) Personal stakes during a Chaos Wheel window. All progress belongs to the fighter,
//! including during Body Swap. A fresh life starts with no debt, no taunt and an empty set of hits.

use crate::fighter::FighterId;
use crate::world::own_rules::Rule;
use crate::world::{wheel, wheel_combat};
use crate::{Real, State, World};

pub(crate) mod moves;
mod timed;

pub use moves::Moves;
pub use timed::Timed;

const RULES: [Rule; 5] = [Rule::Showoff, Rule::PressureCooker, Rule::HighRoller, Rule::BuyNowPayLater, Rule::TrickShot];

#[derive(Default, Debug)]
pub struct Risk {
    /// Immutable match seed. The dice leave both the wheel's draws and the fighters' random streams alone.
    pub seed: i32,
    pub players: Vec<Player>,
    pub results: Vec<Outcome>,
}

// Like Combat, preserve older replay hashes when none of these rules is in play.
impl crate::state::StateHash for Risk {
    fn hash_state(&self, h: &mut crate::state::StateHasher) {
        let Self { seed, players, results } = self;
        if !players.is_empty() || !results.is_empty() {
            seed.hash_state(h);
            players.hash_state(h);
            results.hash_state(h);
        }
    }
}

impl Clone for Risk {
    fn clone(&self) -> Self {
        let mut copy = Self::default();
        copy.clone_from(self);
        copy
    }

    fn clone_from(&mut self, source: &Self) {
        let Self { seed, players, results } = source;
        self.seed = *seed;
        self.players.clone_from(players);
        self.results.clone_from(results);
    }
}

#[derive(State, Debug, Default)]
pub struct Player {
    pub timed: Timed,
    pub moves: Moves,
}

/// Lasting through a window change, including a roll on the same tick as a bill.
#[derive(State, Debug, Default)]
pub struct Outcome {
    pub slot: i32,
    pub until: i32,
    pub burst: bool,
    pub face: i32,
    pub paid: bool,
    pub owed: bool,
}

fn result(w: &mut World, slot: usize, duration: i32) -> &mut Outcome {
    let until = w.flow.tick + duration;
    let results = &mut w.wheel.as_mut().expect("a wheel window").risk.results;
    results.push(Outcome { slot: i32::try_from(slot).expect("a player slot"), until, ..Outcome::default() });
    results.last_mut().expect("just added")
}

fn active(w: &World) -> bool {
    w.wheel.as_ref().is_some_and(|s| !s.risk.players.is_empty())
}

pub(super) fn begin(w: &mut World) {
    if RULES.into_iter().any(|r| wheel::window_has(w, r.key())) {
        let n = w.players.len();
        w.wheel.as_mut().expect("a wheel window").risk.players.resize_with(n, Player::default);
        timed::begin(w);
    }
}

/// A Lab reset or the end of the match cancels the wager. A normal window change settles it first.
pub(super) fn end(w: &mut World, settle: bool) {
    if !settle && let Some(s) = &mut w.wheel {
        s.risk.results.clear();
    }
    if active(w) {
        if settle {
            timed::end(w);
        }
        w.wheel.as_mut().expect("a wheel window").risk.players.clear();
    }
}

pub(super) fn spawned(w: &mut World, f: FighterId) {
    let Some(s) = &mut w.wheel else { return };
    let Some(slot) = w.players.iter().position(|&p| p == f) else { return };
    s.risk.results.retain(|c| usize::try_from(c.slot).ok() != Some(slot));
    let Some(player) = s.risk.players.get_mut(slot) else { return };
    *player = Player::default();
    timed::spawned(w, slot);
}

pub(super) fn damage(w: &mut World, dealer: FighterId, victim: FighterId, amount: Real) {
    if !active(w) {
        return;
    }
    let Some((a, b)) = wheel_combat::opponents(w, dealer, victim) else { return };
    timed::damage(w, a, amount);
    moves::hurt(w, b, a);
}

pub(super) fn tick(w: &mut World) {
    if let Some(s) = &mut w.wheel {
        s.risk.results.retain(|c| c.until > w.flow.tick);
    }
    if active(w) && !w.flow.match_over {
        moves::tick(w);
        timed::tick(w);
    }
}
