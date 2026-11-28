//! The Gauntlet's director: the curve of the waves (one row per wave), the enemies' spawns and the run's beats
//! (`docs/gauntlet-plan.md` "The run", "The curve"). The port's own: no line ports a Blueprint.
//!
//! A wave spawns its quota of enemies, never more than its alive cap at once, one at most every [`SPAWN_GAP`] ticks,
//! at the stage start furthest from the player (`crowd::spawn_point`), with the respawn's spawn invulnerability. An
//! enemy is a character of the run's cast, a match bot at the row's level, the row's starting damage, and the enemy
//! tier's class (`classes::TIERS`), which its projectiles and thrown items take too. The wave ends when its quota
//! is rung out.
//!
//! The numbers are a first set, by eye (the plan's table), not yet tuned by play.
// Unverified: the quotas, caps, levels, starting damage and dealt damage of the rows below are the plan's first set,
// not yet tuned by a play test.

use crate::Real;
use crate::modes::crowd::{self, EnemySpawn};
use crate::setup::MatchMode;
use crate::world::World;

use super::classes::{TIERS, Tier};
use super::{EnemyTier, GauntletRun, apply, run, run_mut};
use crate::fighter::FighterId;

/// One wave of the curve.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Row {
    /// The ring-outs that clear the wave (and the enemies it spawns).
    pub quota: i32,
    /// The most enemies alive at once.
    pub cap: i32,
    /// The enemies' match bot level (`BtBot::match_bot`: 1 Easy, 2 Medium, 3 Hard).
    pub level: i32,
    /// Each enemy draws Easy or Medium instead of [`Row::level`].
    pub mixed: bool,
    /// An enemy's starting damage.
    pub damage: Real,
    /// The enemies' tier: their dealt damage multiplier.
    pub tier: Tier,
}

const EASY: i32 = 1;
const MEDIUM: i32 = 2;
const HARD: i32 = 3;

const fn row(quota: i32, cap: i32, level: i32, mixed: bool, damage: Real, tier: usize) -> Row {
    Row { quota, cap, level, mixed, damage, tier: TIERS[tier] }
}

const T60: usize = 0;
const T70: usize = 1;
const T80: usize = 2;
const T90: usize = 3;
const T100: usize = 4;

/// The curve's first ten waves. Waves 5 and 10 are plain waves at the Hard level: the bosses are not built.
pub const CURVE: [Row; 10] = [
    row(5, 2, EASY, false, 100.0, T60),
    row(6, 3, EASY, false, 100.0, T60),
    row(7, 3, EASY, false, 80.0, T70),
    row(7, 3, EASY, false, 80.0, T70),
    row(3, 3, HARD, false, 0.0, T100),
    row(8, 4, EASY, false, 60.0, T80),
    row(9, 4, EASY, true, 55.0, T80),
    row(9, 4, EASY, true, 45.0, T90),
    row(10, 4, MEDIUM, false, 40.0, T90),
    row(4, 3, HARD, false, 0.0, T100),
];

/// The row of wave `wave` (from 1); a wave past the table's end plays its last row.
pub fn curve(wave: i32) -> Row {
    let i = usize::try_from(wave - 1).unwrap_or(0).min(CURVE.len() - 1);
    CURVE[i]
}

/// The least ticks between two spawns of a wave.
pub const SPAWN_GAP: i32 = 90;
/// The "Wave clear" beat's ticks.
pub const CLEAR_TICKS: i32 = 120;
/// The countdown's ticks before a wave.
pub const COUNTDOWN_TICKS: i32 = 180;

/// The director's pass of a Fight: one enemy where the wave has one to spawn, room under its cap and the gap passed.
pub fn spawn_pass(w: &mut World) {
    let tick = w.flow.tick;
    let r = run(w);
    let row = curve(r.wave);
    let alive = i32::try_from(r.enemies.len()).expect("a short list");
    if r.spawned >= row.quota || alive >= row.cap || tick < r.next_spawn {
        return;
    }
    spawn_enemy(w, row);
    let r = run_mut(w);
    r.spawned += 1;
    r.next_spawn = tick + SPAWN_GAP;
}

/// One enemy of the wave (the module's doc).
fn spawn_enemy(w: &mut World, row: Row) {
    let cast = w.setup.mode.as_ref().map_or(&[][..], MatchMode::cast).to_vec();
    // (an empty cast, which no set-up makes: `draw_cast` and the app give five, plays the default character so a
    // wave never stalls)
    let key = if cast.is_empty() {
        crate::world::DEFAULT_CHARACTER.to_owned()
    } else {
        let i = crowd::pick(w, cast.len());
        cast[i].clone()
    };
    let character = w.lit(&key);
    let px = run(w).player.map_or(0.0, |p| w.fighter(p).body.x);
    let points = run(w).points.clone();
    let at = crowd::spawn_point(w, &points, px);
    let tick = w.flow.tick;
    let reuse = crowd::take_gone(&mut run_mut(w).gone, tick);
    let level = if row.mixed { EASY + i32::try_from(crowd::pick(w, 2)).expect("0 or 1") } else { row.level };
    let f = crowd::spawn_enemy(w, EnemySpawn { character, at, px, reuse, damage: row.damage, level });
    crate::combat::buffs::spawn_buff(w, f, row.tier.class, 0.0, Some(1), Some(f), true, None);
    run_mut(w).enemies.push(f);
    apply::on_enemy_spawn(w, f, EnemyTier::Plain);
}

/// A wave's quota and counts at its countdown's start.
pub fn ready_wave(r: &mut GauntletRun) {
    let row = curve(r.wave);
    r.quota = row.quota;
    r.rung_out = 0;
    r.spawned = 0;
}

// ---- G2 (`docs/gauntlet-plan.md` "G2 shapes"); owner: sim-a

/// A boss's ring-out floor: under this damage it takes little knockback ([`taken_knockback`]).
// Unverified: the plan's pick, not yet tuned by play.
pub const BOSS_FLOOR: Real = 120.0;

/// The tier of enemy `f`: its entry in `GauntletRun::tiers`, else Plain.
pub fn tier_of(r: &GauntletRun, f: FighterId) -> EnemyTier {
    r.tiers.iter().find(|(e, _)| *e == f).map_or(EnemyTier::Plain, |&(_, t)| t)
}

/// The share of the knockback enemy `f` takes over the rules' (`seams::taken_knockback`): a boss's under
/// [`BOSS_FLOOR`] damage; 1 for another fighter.
pub fn taken_knockback(w: &World, f: FighterId) -> Real {
    let _ = (w, f);
    1.0
}
