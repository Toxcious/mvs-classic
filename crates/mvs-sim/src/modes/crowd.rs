//! What the port's own crowd modes share (Waves, `modes::waves`; Gauntlet, `modes::gauntlet`): a player alone on team 0 against a stream of bot
//! enemies spawned and despawned as mode pawns (`world/pawns.rs`). Not in the build: no line here ports a Blueprint.
//!
//! The player is a mode pawn of set-up player 0 (its character, skin, taunts and perks), bound to slot 0 on team 0,
//! held by PlayerController 0, or by a match bot at the player's difficulty where set-up player 0 is a bot (the trace
//! matches and the tuning runs). An enemy is a pawn on team 1 bound to [`ENEMY_SLOT`], held by a match bot, with the
//! respawn's spawn invulnerability, arriving at a stage start away from the player.
//!
//! The arena: a despawned enemy keeps its arena slot (`despawn_pawn`), and a crowd spawns without end, so a spawn
//! takes the slot of an enemy gone for [`REUSE_AFTER`] ticks where there is one (`pawns::spawn_pawn_into`): the World
//! holds at most the enemies of the last [`REUSE_AFTER`] ticks past the ones alive. An id still held to the old enemy
//! (a projectile's owner, the player's last attacker) then reads the new one. A crowd's spawns pass over the minion
//! ids still in use ([`on`], `pawns::spawn_pawn_into`), as the player keeps the first id all run.
// Unverified: that after REUSE_AFTER ticks no holder of a fighter id still reads the old enemy in a way a crowd run
// shows (an actor of the pawn's that outlives it longer would take the new enemy as its owner).

use crate::Real;
use crate::ai::bt::BtBot;
use crate::fighter::FighterId;
use crate::math::to_int32;
use crate::modes::tutorial::pawn::{place_of_loc, starts_with_tag};
use crate::setup::{MatchMode, MatchSetup};
use crate::world::World;
use crate::world::pawns::{self, FirstTicks, PawnCtl, PawnSpawn};

/// The HUD slot every enemy is bound to (`pawns::bind_slot`): the HUD gives a slot's pawns their damage readout,
/// and the app gives this slot a bot's broker. The player is slot 0.
pub const ENEMY_SLOT: i32 = 1;

/// The ticks a despawned enemy's arena slot waits before a spawn takes it.
pub const REUSE_AFTER: i32 = 600;

/// The Actor Tag of the stage starts the enemies arrive at (every map's free-for-all starts and respawns).
const START_TAG: &str = "FreeForAll";

/// Whether the World runs a crowd mode (the shared code's gate on a crowd's pawns: their ids, their slots, their
/// ring-outs).
pub fn on(w: &World) -> bool {
    w.waves.is_some() || w.gauntlet.is_some()
}

/// Whether set-up `s` makes a crowd World (the gate of code that reads the set-up before or without the World).
pub fn in_setup(s: &MatchSetup) -> bool {
    matches!(s.mode, Some(MatchMode::Waves { .. } | MatchMode::Gauntlet { .. }))
}

fn len_real(n: usize) -> Real {
    crate::real(u32::try_from(n).expect("a short list"))
}

/// A draw of `0..n` from the World's rng.
pub fn pick(w: &mut World, n: usize) -> usize {
    usize::try_from(to_int32(w.random_int(len_real(n)))).expect("an index")
}

/// The places the enemies arrive at: the stage's starts of [`START_TAG`], else every start and respawn (sim plane).
pub fn points(w: &World) -> Vec<(Real, Real)> {
    let st = &w.data.stage;
    let mut points: Vec<(Real, Real)> = starts_with_tag(st, START_TAG).iter().map(|s| place_of_loc(&s.loc)).collect();
    if points.is_empty() {
        points = st.spawns.iter().chain(&st.respawns).map(|s| place_of_loc(&s.loc)).collect();
    }
    if points.is_empty() {
        panic!("crowd: the stage has no PlayerStart");
    }
    points
}

/// The player's start: Player1 of the 1v1 starts, as a match's first player, else the first start, else the first
/// of `points`.
pub fn player_start(w: &World, points: &[(Real, Real)]) -> (Real, Real) {
    let st = &w.data.stage;
    st.spawns
        .iter()
        .find(|s| s.tag.as_deref() == Some("Player1") && s.tags.iter().any(|t| t == "1v1"))
        .or_else(|| st.spawns.first())
        .map_or(points[0], |s| place_of_loc(&s.loc))
}

/// The player's pawn at `at`: set-up player 0's character (the default one without), slot 0, team 0, its taunts,
/// held by PlayerController 0 unless a bot holds the seat (`possess_player_bot`), its perks.
pub fn spawn_player(w: &mut World, at: (Real, Real)) -> FighterId {
    let p = w.setup.players.first().cloned().unwrap_or_default();
    let key = p.character.clone().unwrap_or_else(|| crate::world::DEFAULT_CHARACTER.to_owned());
    let character = w.lit(&key);
    let o = PawnSpawn { character, x: at.0, y: at.1, facing_left: at.0 > 0.0, at: FirstTicks::Leftover };
    let f = pawns::spawn_pawn(w, o);
    pawns::bind_slot(w, f, 0);
    {
        let fr = w.fighter_mut(f);
        fr.team.team = 0;
        fr.team.bot_controlled = p.bot;
        fr.controls.bot_controlled = p.bot;
    }
    let taunts: Vec<crate::names::Name> = p.taunts.iter().map(|k| w.lit(k)).collect();
    crate::fighter::anim::set_taunt_slots(w, f, Some(&taunts));
    if !p.bot {
        pawns::possess(w, f, PawnCtl::Player);
    }
    crate::combat::perks::add_player_perks(w, f, 0);
    f
}

/// A match bot of `level` for the pawn `f`, its first think read as a tutorial's bag's (`possess_bot`).
pub fn bot_ctl(w: &World, f: FighterId, seed: i32, level: i32) -> PawnCtl {
    let Some(trees) = w.bot_trees.clone() else { panic!("crowd: a bot needs World::bot_trees") };
    let mut bot = BtBot::match_bot(seed, &trees, level);
    let cl = &w.fighter(f).clock;
    bot.ticks = 1;
    bot.now = if w.scratch.step_at != 0 { cl.prev_time } else { cl.time };
    bot.fighter_born = cl.creation_time;
    PawnCtl::Bot(Box::new(pawns::bot_ctl(bot, None, None)))
}

/// A bot in the player's seat (set-up player 0 a bot): a match bot at its difficulty, seeded as the app seeds a
/// player's bot (12345 + the slot). The mode calls it at its first latent pass, when the World holds the trees.
pub fn possess_player_bot(w: &mut World, f: FighterId) {
    let Some(p) = w.setup.players.first().filter(|p| p.bot) else { return };
    let level = to_int32(p.difficulty.unwrap_or(0.0));
    let ctl = bot_ctl(w, f, 12345, level);
    pawns::possess(w, f, ctl);
}

/// The place of the next enemy: a draw among `points`, the half furthest from the player (at `px`) along x.
pub fn spawn_point(w: &mut World, points: &[(Real, Real)], px: Real) -> (Real, Real) {
    let mut order: Vec<(Real, Real)> = points.to_vec();
    // (a stable sort: the points' order breaks ties)
    order.sort_by(|a, b| (b.0 - px).abs().total_cmp(&(a.0 - px).abs()));
    let n = order.len().div_ceil(2);
    let i = pick(w, n);
    order[i]
}

/// The arena slot a spawn at `tick` takes: the oldest of `gone` (despawned enemies with the tick each left at,
/// oldest first) gone for [`REUSE_AFTER`] ticks, taken off the list; None for a fresh slot.
pub fn take_gone(gone: &mut Vec<(FighterId, i32)>, tick: i32) -> Option<FighterId> {
    match gone.first() {
        Some(&(g, at)) if at + REUSE_AFTER <= tick => {
            gone.remove(0);
            Some(g)
        }
        _ => None,
    }
}

/// What an enemy spawns with ([`spawn_enemy`]).
pub struct EnemySpawn {
    pub character: crate::names::Name,
    /// Its place (sim plane).
    pub at: (Real, Real),
    /// The player's x: the enemy faces it.
    pub px: Real,
    /// The arena slot it takes ([`take_gone`]), or None.
    pub reuse: Option<FighterId>,
    /// Its starting damage.
    pub damage: Real,
    /// Its match bot's level (`BtBot::match_bot`).
    pub level: i32,
}

/// One enemy (the module's doc): its pawn, slot [`ENEMY_SLOT`], team 1, its starting damage, spawn invulnerability,
/// and a match bot seeded from the World's rng.
pub fn spawn_enemy(w: &mut World, e: EnemySpawn) -> FighterId {
    let (x, y) = e.at;
    let o = PawnSpawn { character: e.character, x, y, facing_left: x > e.px, at: FirstTicks::Leftover };
    let f = pawns::spawn_pawn_into(w, o, e.reuse);
    pawns::bind_slot(w, f, ENEMY_SLOT);
    {
        let fr = w.fighter_mut(f);
        fr.team.team = 1;
        fr.team.bot_controlled = true;
        fr.controls.bot_controlled = true;
        fr.stats.starting_damage = e.damage;
        fr.stats.damage = e.damage;
    }
    crate::fighter::match_side::spawn_invulnerability(w, f);
    let seed = to_int32(w.random_int(2_147_483_648.0));
    let ctl = bot_ctl(w, f, seed, e.level);
    pawns::possess(w, f, ctl);
    f
}

/// An enemy rung out leaves the match for good: the holds it is the instigator of end with it (a match ends them at
/// the respawn, which never comes), its projectiles, items and actors go with it (a respawn would end the Die With
/// Instigator ones, and the rest would play on with no owner in the match: a Garnet marker's bolt, a Bugs
/// dispenser's pies), then its pawn (`despawn_pawn`, keeping its arena slot).
pub fn despawn(w: &mut World, f: FighterId) {
    let victims = w.fighter(f).holds.hold_victims.clone();
    for v in victims {
        if w.fighter(v).holds.hold.as_ref().is_some_and(|h| h.bound) {
            crate::combat::holds::end_hold_buff(w, v);
        }
    }
    crate::world::spawning::destroy_all_spawned(w, f);
    pawns::despawn_pawn(w, f, false);
}
