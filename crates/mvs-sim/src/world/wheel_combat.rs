//! (the port's own) The combat windows and Trick Shot's blast. The clock, marks and short-lived effects live in the
//! wheel's rollback state. A resimulated hit therefore also replaces the old picture of the hit.

use crate::combat::{buffs, hit};
use crate::fighter::FighterId;
use crate::world::own_rules::Rule;
use crate::world::wheel;
use crate::{Real, State, World};

mod blasts;
mod counters;
pub use blasts::COOLDOWN;
pub use counters::STEAL_TICKS;
pub(crate) use counters::{dodged, struck};

pub const RULES: [Rule; 6] =
    [Rule::Revenge, Rule::Overload, Rule::ComboBreaker, Rule::Pickpocket, Rule::SeventhHeaven, Rule::TrickShot];

// Effect numbers in the Combat pixel shader. One fighter can fire both active rules in the same tick.
const REVENGE: i32 = 1;
pub const OVERLOAD: i32 = 2;
const BREAKER: i32 = 3;
const PICKPOCKET: i32 = 4;
const SEVENTH: i32 = 5;
/// A separate cue for the HUD when both shockwaves are in play.
pub const TRICK: i32 = 6;

#[derive(Debug, Default)]
pub struct Combat {
    pub players: Vec<Player>,
    pub seventh: i32,
    pub seventh_at: i32,
    pub cues: Vec<Cue>,
}

// Like an idle KO Zoom, an inactive window adds no words to older replays' desync hashes.
impl crate::state::StateHash for Combat {
    fn hash_state(&self, h: &mut crate::state::StateHasher) {
        let Self { players, seventh, seventh_at, cues } = self;
        if !players.is_empty() {
            players.hash_state(h);
            seventh.hash_state(h);
            seventh_at.hash_state(h);
            cues.hash_state(h);
        }
    }
}

// Reuse each rollback slot's player, hit history and cue storage just as derive(State) does.
impl Clone for Combat {
    fn clone(&self) -> Self {
        let mut copy = Self::default();
        copy.clone_from(self);
        copy
    }

    fn clone_from(&mut self, source: &Self) {
        let Self { players, seventh, seventh_at, cues } = source;
        self.players.clone_from(players);
        self.seventh = *seventh;
        self.seventh_at = *seventh_at;
        self.cues.clone_from(cues);
    }
}

#[derive(State, Debug, Default)]
pub struct Player {
    pub target: Option<i32>,
    pub marked_at: i32,
    pub revenge_ready: i32,
    pub steal_ready: i32,
    pub charge: Real,
    pub recent: Vec<Damage>,
    pub shield_until: i32,
    pub breaker_ready: i32,
    pub overload: bool,
    pub breaker: bool,
}

#[derive(State, Debug, Default)]
pub struct Damage {
    pub tick: i32,
    pub amount: Real,
}

#[derive(State, Debug, Default)]
pub struct Cue {
    pub slot: i32,
    pub kind: i32,
    pub tick: i32,
    pub x: Real,
    pub y: Real,
}

fn state_mut(w: &mut World) -> &mut Combat {
    &mut w.wheel.as_mut().expect("a wheel window").combat
}

fn pair(w: &World, attacker: FighterId, victim: FighterId) -> Option<(usize, usize)> {
    if w.wheel.as_ref()?.combat.players.is_empty() || attacker == victim || w.flow.match_over {
        return None;
    }
    opponents(w, attacker, victim)
}

pub(super) fn opponents(w: &World, attacker: FighterId, victim: FighterId) -> Option<(usize, usize)> {
    let a = w.fighter(attacker);
    let b = w.fighter(victim);
    if a.team.team == b.team.team || a.life.dead > 0.0 || b.life.dead > 0.0 {
        return None;
    }
    let slot = |f| w.players.iter().position(|&p| p == f);
    Some((slot(attacker)?, slot(victim)?))
}

/// Trick Shot shares Overload's radius and shockwave but awards its own damage.
pub(crate) fn trick_blast(w: &mut World, slot: usize) {
    blasts::blast(w, slot, Rule::TrickShot);
}

fn cue(w: &mut World, slot: usize, kind: i32, x: Real, y: Real) {
    let tick = w.flow.tick;
    let slot = i32::try_from(slot).expect("a player slot");
    let cues = &mut state_mut(w).cues;
    cues.retain(|c| c.slot != slot || c.kind != kind);
    cues.push(Cue { slot, kind, tick, x, y });
}

pub(super) fn begin(w: &mut World) {
    if RULES.into_iter().any(|r| wheel::window_has(w, r.key())) {
        let n = w.players.len();
        let combat = state_mut(w);
        combat.players.resize_with(n, Player::default);
        combat.seventh_at = -60;
    }
}

pub(super) fn end(w: &mut World) {
    if w.wheel.as_ref().is_some_and(|s| !s.combat.players.is_empty()) {
        blasts::clear(w);
        *state_mut(w) = Combat::default();
    }
}

/// A new pawn has already lost the old one's invulnerability counts. Forget both directions of a mark.
pub(super) fn spawned(w: &mut World, f: FighterId) {
    let Some(s) = &mut w.wheel else { return };
    let c = &mut s.combat;
    if c.players.is_empty() {
        return;
    }
    let Some(i) = w.players.iter().position(|&p| p == f) else { return };
    c.players[i] = Player::default();
    let slot = i32::try_from(i).expect("a player slot");
    for p in &mut c.players {
        if p.target == Some(slot) {
            p.target = None;
        }
    }
    c.cues.retain(|v| v.slot != slot);
}

pub(super) fn damage(w: &mut World, dealer: FighterId, victim: FighterId, amount: Real) {
    blasts::damage(w, dealer, victim, amount);
}

pub(super) fn tick(w: &mut World) {
    let tick = w.flow.tick;
    let combat = state_mut(w);
    if combat.players.is_empty() {
        return;
    }
    combat.cues.retain(|c| tick - c.tick < 45);
    blasts::tick(w);
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Gauges {
    pub revenge: Real,
    pub charge: Real,
    pub breaker: Real,
}

/// Time left on the mark this viewer could claim.
pub fn revenge(w: &World, target: FighterId, viewer: FighterId) -> Real {
    let Some((a, b)) = pair(w, viewer, target) else { return 0.0 };
    let me = &w.wheel.as_ref().expect("combat window").combat.players[a];
    if me.target != i32::try_from(b).ok() || w.flow.tick < me.revenge_ready {
        return 0.0;
    }
    let age = w.flow.tick - me.marked_at;
    if (0..180).contains(&age) { crate::real(180 - age) / 180.0 } else { 0.0 }
}

/// A shared screen shows the longest mark still payable on this fighter.
pub fn gauges(w: &World, f: FighterId) -> Gauges {
    let Some(state) = w.wheel.as_ref().map(|s| &s.combat).filter(|c| !c.players.is_empty()) else {
        return Gauges::default();
    };
    let Some(i) = w.players.iter().position(|&p| p == f) else { return Gauges::default() };
    let player = &state.players[i];
    let revenge = if wheel::window_has(w, Rule::Revenge.key()) {
        w.players.iter().map(|&v| revenge(w, f, v)).fold(0.0, crate::math::max)
    } else {
        0.0
    };
    Gauges {
        revenge,
        charge: player.charge / blasts::CHARGE,
        breaker: player.recent.iter().map(|d| d.amount).sum::<Real>() / blasts::BREAK,
    }
}

/// The seventh pip stays lit for a moment, unless a new hit starts the next count.
pub fn seventh(w: &World) -> Option<(u8, i32)> {
    let c = &w.wheel.as_ref()?.combat;
    if c.players.is_empty() || !wheel::window_has(w, Rule::SeventhHeaven.key()) {
        return None;
    }
    let age = w.flow.tick - c.seventh_at;
    let n = if c.seventh == 0 && age < 21 { 7 } else { u8::try_from(c.seventh).expect("seven pips") };
    Some((n, age))
}
