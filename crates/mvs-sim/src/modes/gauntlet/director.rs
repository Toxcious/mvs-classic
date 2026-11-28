//! The Gauntlet's director: the curve of the waves (one row per wave), the enemies' spawns and the run's beats
//! (`docs/gauntlet-plan.md` "The run", "The curve"). The port's own: no line ports a Blueprint.
//!
//! A wave spawns its quota of enemies, never more than its alive cap at once, one at most every [`SPAWN_GAP`] ticks,
//! at the stage start furthest from the player (`crowd::spawn_point`), with the respawn's spawn invulnerability. An
//! enemy is a character of the run's cast, a match bot at a level drawn from the row's, the row's starting damage,
//! and the enemy tier's class (`classes::TIERS`), which its projectiles and thrown items take too. The wave ends when
//! its quota is rung out.
//!
//! Elites (from wave 3, [`Row::elites`] of a wave's spawns, spaced evenly through it, [`is_elite`]): one combat
//! mutator drawn from [`Elite::ALL`] (the build's mutator classes, the wheel's reworks with them) and the arcade's
//! Nemesis buff for its eyes, its own mods made neutral (`nemesis`): an elite's strength is its mutator and the
//! row's tier.
//!
//! Bosses ([`Boss`]): wave 5 a Hard mini-boss (the arcade's MidBoss aura, Heavy Hitters), wave 10 a Giant Hard with
//! Shields Up, wave 15 an elite pack of three, wave 20 a Giant Expert (MidBoss, Shields Up), the run's one Expert. A
//! boss wave's quota is its boss (the pack's three): the adds ([`Row::adds`], Easy, [`ADD_DAMAGE`]) come beside it,
//! count for no quota, and leave at the clear. A boss takes [`BOSS_KNOCKBACK`] of its knockback under
//! [`BOSS_FLOOR`] damage ([`taken_knockback`]).
//!
//! Themed waves ([`THEME_CHANCE`] of a plain wave from [`THEME_FROM`]): a horde of one character, a Miniature swarm
//! (the alive cap [`SWARM_CAP`] more), a Giant pair ([`PAIR`] Giants at the Hard level, the wave's quota).
//!
//! The numbers are a first set, by eye (the plan's table), not yet tuned by play.
// Unverified: the quotas, caps, levels, starting damage, dealt damage, elite counts and event chances of the rows
// below are the plan's first set (its ranges spread by eye over the waves), not yet tuned by a play test.

use crate::Real;
use crate::combat::buffs::{self, spawn_buff};
use crate::fighter::FighterId;
use crate::modes::crowd::{self, EnemySpawn};
use crate::names::Name;
use crate::setup::MatchMode;
use crate::world::World;
use mvs_data::value::{Props, Value};

use super::classes::{TIERS, Tier};
use super::{Elite, EnemyTier, GauntletRun, Theme, apply, events, run, run_mut};

/// A boss wave's kind.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Boss {
    /// Wave 5: a Hard mini-boss, the MidBoss aura and Heavy Hitters.
    Mini,
    /// Wave 10: a Giant Hard with Shields Up.
    Giant,
    /// Wave 15: three elites at once.
    Pack,
    /// Wave 20: a Giant Expert, the MidBoss aura and Shields Up.
    Final,
}

/// One wave of the curve.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Row {
    /// The ring-outs that clear the wave (and the enemies it spawns, adds aside).
    pub quota: i32,
    /// The most enemies alive at once (a boss wave's: its boss and adds).
    pub cap: i32,
    /// The enemies' match bot levels (`BtBot::match_bot`: 1 Easy, 2 Medium, 3 Hard, 4 Expert): each enemy draws one
    /// of the three (a row of one level lists it thrice).
    pub levels: [i32; 3],
    /// An enemy's starting damage.
    pub damage: Real,
    /// The enemies' tier: their dealt damage multiplier.
    pub tier: Tier,
    /// The elites among the wave's spawns.
    pub elites: i32,
    /// The chance in 100 of an event (`events::draw`).
    pub event: i32,
    /// The wave's boss, or None.
    pub boss: Option<Boss>,
    /// A boss wave's adds alive at most, and the least ticks between two.
    pub adds: i32,
    pub add_every: i32,
}

const EASY: i32 = 1;
const MEDIUM: i32 = 2;
const HARD: i32 = 3;
/// The Expert's level (`ai::expert::EXPERT_LEVEL`): the final boss's alone.
pub const EXPERT: i32 = 4;

const T60: usize = 0;
const T70: usize = 1;
const T80: usize = 2;
const T90: usize = 3;
const T100: usize = 4;
// (x1.1 and x1.2: the cards track's TIERS entries 5 and 6, flipped to them at the batch's merge; x1.0 until then)
const T110: usize = 4;
const T120: usize = 4;

const fn row(quota: i32, cap: i32, levels: [i32; 3], damage: Real, tier: usize, elites: i32, event: i32) -> Row {
    Row { quota, cap, levels, damage, tier: TIERS[tier], elites, event, boss: None, adds: 0, add_every: 0 }
}

const fn boss(boss: Boss, quota: i32, cap: i32, level: i32, tier: usize, adds: i32, add_every: i32) -> Row {
    let elites = if matches!(boss, Boss::Pack) { quota } else { 0 };
    let tier = TIERS[tier];
    Row { quota, cap, levels: [level; 3], damage: 0.0, tier, elites, event: 0, boss: Some(boss), adds, add_every }
}

const E: [i32; 3] = [EASY; 3];
const EM: [i32; 3] = [EASY, EASY, MEDIUM];
const MM: [i32; 3] = [EASY, MEDIUM, MEDIUM];
const MH: [i32; 3] = [MEDIUM, MEDIUM, HARD];
const HM: [i32; 3] = [MEDIUM, HARD, HARD];

/// The curve, one row per wave (the plan's table).
pub const CURVE: [Row; 20] = [
    row(5, 2, E, 100.0, T60, 0, 0),
    row(6, 3, E, 100.0, T60, 0, 0),
    row(7, 3, E, 80.0, T70, 1, 0),
    row(7, 3, E, 80.0, T70, 1, 25),
    boss(Boss::Mini, 1, 3, HARD, T100, 2, 300),
    row(8, 4, EM, 60.0, T80, 1, 35),
    row(9, 4, EM, 55.0, T80, 1, 35),
    row(9, 4, MM, 45.0, T90, 2, 35),
    row(10, 4, MM, 40.0, T90, 2, 35),
    boss(Boss::Giant, 1, 3, HARD, T100, 2, 300),
    row(10, 5, MH, 30.0, T100, 2, 50),
    row(11, 5, MH, 27.0, T100, 2, 50),
    row(11, 5, HM, 23.0, T100, 3, 50),
    row(12, 5, HM, 20.0, T100, 3, 50),
    boss(Boss::Pack, 3, 3, HARD, T100, 0, 0),
    row(12, 6, HM, 10.0, T110, 3, 60),
    row(13, 6, HM, 7.0, T110, 3, 60),
    row(13, 6, HM, 3.0, T120, 4, 60),
    row(14, 6, HM, 0.0, T120, 4, 60),
    boss(Boss::Final, 1, 4, EXPERT, T120, 3, 1200),
];

/// The row of wave `wave` (from 1); a wave past the table's end plays its last row.
pub fn curve(wave: i32) -> Row {
    let i = usize::try_from(wave - 1).unwrap_or(0).min(CURVE.len() - 1);
    CURVE[i]
}

// Unverified: the beats, the adds', the themes' and the bosses' numbers below are set by eye.
/// The least ticks between two spawns of a wave.
pub const SPAWN_GAP: i32 = 90;
/// The "Wave clear" beat's ticks.
pub const CLEAR_TICKS: i32 = 120;
/// The countdown's ticks before a wave.
pub const COUNTDOWN_TICKS: i32 = 180;
/// A boss wave's add's starting damage and level.
pub const ADD_DAMAGE: Real = 60.0;
pub const ADD_LEVEL: i32 = EASY;
/// A themed wave: the chance in 100 of a plain wave from wave [`THEME_FROM`] on.
pub const THEME_CHANCE: i32 = 20;
pub const THEME_FROM: i32 = 3;
/// A swarm's alive cap more than its row's.
pub const SWARM_CAP: i32 = 2;
/// A Giant pair's enemies (its quota and cap) and their level.
pub const PAIR: i32 = 2;
pub const PAIR_LEVEL: i32 = HARD;

/// The arcade's mid-boss aura (Giant Gizmo's round), a boss's.
pub const MID_BOSS: &str = "Buff_Arcade_MidBoss_C";
/// The arcade's Hard Nemesis (a Rivals round), an elite's eyes.
pub const NEMESIS: &str = "Buff_AXBotEnemyHardNemesis_C";

/// The director's pass of a Fight: one enemy of the quota where the wave has one to spawn, room under its cap and
/// the gap passed; else a boss wave's add on its own clock.
pub fn spawn_pass(w: &mut World) {
    let tick = w.flow.tick;
    let r = run(w);
    let row = curve(r.wave);
    let alive = i32::try_from(r.enemies.len()).expect("a short list");
    if tick < r.next_spawn || alive >= cap(r, row) {
        return;
    }
    if r.spawned < quota(r, row) {
        let n = r.spawned;
        spawn_wave_enemy(w, row, n);
        let r = run_mut(w);
        r.spawned += 1;
        r.next_spawn = tick + SPAWN_GAP;
        if r.spawned == 1 {
            r.adds_at = tick + SPAWN_GAP;
        }
        return;
    }
    if row.adds > 0 && adds_alive(r) < row.adds && tick >= r.adds_at {
        spawn_add(w, row);
        let r = run_mut(w);
        r.next_spawn = tick + SPAWN_GAP;
        r.adds_at = tick + row.add_every;
    }
}

/// The wave's quota: its row's, a Giant pair's [`PAIR`].
pub fn quota(r: &GauntletRun, row: Row) -> i32 {
    if r.theme == Some(Theme::GiantPair) { PAIR } else { row.quota }
}

/// The wave's alive cap: its row's, a swarm's [`SWARM_CAP`] more, a Giant pair's [`PAIR`].
pub fn cap(r: &GauntletRun, row: Row) -> i32 {
    match r.theme {
        Some(Theme::Swarm) => row.cap + SWARM_CAP,
        Some(Theme::GiantPair) => PAIR,
        _ => row.cap,
    }
}

/// Whether enemy `f` is an add of the wave on (a Plain enemy of a boss wave with adds): its ring-out counts for no
/// quota.
pub fn is_add(r: &GauntletRun, f: FighterId) -> bool {
    curve(r.wave).adds > 0 && tier_of(r, f) == EnemyTier::Plain
}

fn adds_alive(r: &GauntletRun) -> i32 {
    i32::try_from(r.enemies.iter().filter(|&&e| is_add(r, e)).count()).expect("a short list")
}

/// Whether the `n`th spawn (from 0) of a wave of `quota` with `elites` elites is one: spaced evenly, the last one
/// always.
pub fn is_elite(n: i32, quota: i32, elites: i32) -> bool {
    quota > 0 && (n + 1) * elites / quota > n * elites / quota
}

/// The character of the next enemy: a horde's, else a draw from the run's cast (the default character with none,
/// which no set-up makes: a wave never stalls).
fn character(w: &mut World) -> Name {
    let cast = w.setup.mode.as_ref().map_or(&[][..], MatchMode::cast).to_vec();
    let key = if cast.is_empty() {
        crate::world::DEFAULT_CHARACTER.to_owned()
    } else if run(w).theme == Some(Theme::Horde) {
        let i = usize::try_from(run(w).horde).unwrap_or(0).min(cast.len() - 1);
        cast[i].clone()
    } else {
        let i = crowd::pick(w, cast.len());
        cast[i].clone()
    };
    w.lit(&key)
}

/// One enemy at a stage start away from the player, at `level` and `damage`, with the row's tier class (and Low
/// Gravity's buff while that event is on).
fn spawn_one(w: &mut World, row: Row, level: i32, damage: Real) -> FighterId {
    let character = character(w);
    let px = run(w).player.map_or(0.0, |p| w.fighter(p).body.x);
    let points = run(w).points.clone();
    let at = crowd::spawn_point(w, &points, px);
    let tick = w.flow.tick;
    let reuse = crowd::take_gone(&mut run_mut(w).gone, tick);
    let f = crowd::spawn_enemy(w, EnemySpawn { character, at, px, reuse, damage, level });
    spawn_buff(w, f, row.tier.class, 0.0, Some(1), Some(f), true, None);
    run_mut(w).enemies.push(f);
    if events::low_gravity(w) {
        mutator(w, f, events::LOW_GRAVITY);
    }
    f
}

/// The `n`th spawn (from 0) of the wave's quota: a boss, an elite, a themed or a plain enemy.
fn spawn_wave_enemy(w: &mut World, row: Row, n: i32) {
    let theme = run(w).theme;
    let level = match (row.boss, theme) {
        (Some(_), _) => row.levels[0],
        (None, Some(Theme::GiantPair)) => PAIR_LEVEL,
        _ => row.levels[crowd::pick(w, 3)],
    };
    let damage = if theme == Some(Theme::GiantPair) { 0.0 } else { row.damage };
    let f = spawn_one(w, row, level, damage);
    let tier = match row.boss {
        Some(Boss::Pack) => EnemyTier::Elite(draw_elite(w)),
        Some(_) => EnemyTier::Boss,
        None if theme != Some(Theme::GiantPair) && is_elite(n, row.quota, row.elites) => {
            EnemyTier::Elite(draw_elite(w))
        }
        None => EnemyTier::Plain,
    };
    match theme {
        Some(Theme::Swarm) => mutator(w, f, "Mutator_Miniature"),
        Some(Theme::GiantPair) => mutator(w, f, "Mutator_Giant"),
        _ => {}
    }
    match tier {
        EnemyTier::Elite(e) => {
            mutator(w, f, elite_mutator(e));
            nemesis(w, f);
        }
        EnemyTier::Boss => boss_buffs(w, f, row.boss.expect("a boss row")),
        EnemyTier::Plain => {}
    }
    if tier != EnemyTier::Plain {
        run_mut(w).tiers.push((f, tier));
    }
    apply::on_enemy_spawn(w, f, tier);
}

/// A boss wave's add.
fn spawn_add(w: &mut World, row: Row) {
    let f = spawn_one(w, row, ADD_LEVEL, ADD_DAMAGE);
    apply::on_enemy_spawn(w, f, EnemyTier::Plain);
}

/// An elite's mutator drawn from the World's rng.
fn draw_elite(w: &mut World) -> Elite {
    Elite::ALL[crowd::pick(w, Elite::ALL.len())]
}

/// The build's mutator an elite carries (the wheel's reworks are bound by the class: `combat::mutator_buffs`).
pub fn elite_mutator(e: Elite) -> &'static str {
    match e {
        Elite::HeavyHitters => "Mutator_Boost_AttacksBreakArmor",
        Elite::ShieldsUp => "Mutator_GreyHealth",
        Elite::IceCharge => "Mutator_Boost_ChargeFreeze",
        Elite::FreezeTouch => "Mutator_Boost_IceGauntlets",
        Elite::Giant => "Mutator_Giant",
        Elite::AbilityFrenzy => "Mutator_Boost_CooldownReductionLarge",
        Elite::DoubleDamage => "Mutator_Boost_WeakenOnHit",
    }
}

/// A boss's buffs: the MidBoss aura (the arcade's, as the build has it), the Giant, Heavy Hitters, Shields Up.
// Unverified: the MidBoss aura's strength (x2 damage, x1.5 knockback, x0.75 taken, x1.3 speed) on a run's boss, on
// top of the row's tier, is the build's for Giant Gizmo's round, not tuned for a run.
fn boss_buffs(w: &mut World, f: FighterId, b: Boss) {
    let (mid, giant, heavy, shield) = match b {
        Boss::Mini => (true, false, true, false),
        Boss::Giant => (false, true, false, true),
        Boss::Final => (true, true, false, true),
        Boss::Pack => (false, false, false, false),
    };
    if mid {
        let cls = w.lit(MID_BOSS);
        spawn_buff(w, f, cls, 0.0, Some(1), Some(f), true, None);
    }
    let muts = [(giant, "Mutator_Giant"), (heavy, "Mutator_Boost_AttacksBreakArmor"), (shield, "Mutator_GreyHealth")];
    for (_, key) in muts.into_iter().filter(|(on, _)| *on) {
        mutator(w, f, key);
    }
}

/// Mutator `key` (a key of the mutators' data, or a class) on `f`, as a match's own gives it
/// (`mutators::apply_mutators_to_fighter`: SpawnBuffActor(class, pawn, pawn, 0 stacks)).
pub fn mutator(w: &mut World, f: FighterId, key: &str) {
    let cls = if key.ends_with("_C") { Some(key.to_owned()) } else { w.data.mutators.map.get(key).cloned() };
    match cls.filter(|c| !c.is_empty()) {
        Some(c) => {
            let cls = w.lit(&c);
            spawn_buff(w, f, cls, 0.0, Some(0), Some(f), true, None);
        }
        None => crate::fighter::common::warn_text(w, &format!("gauntlet: the data has no {key}")),
    }
}

/// The Nemesis buff on elite `f` for its eyes (the renderer's, by the class), its dealt damage, knockback and speed
/// made x1.
// Deviation: the build's Buff_AXBotEnemyHardNemesis deals x2.5 damage and knockback and runs x1.25; a run's elite
// carries it for its look alone, its strength its mutator and the row's tier.
fn nemesis(w: &mut World, f: FighterId) {
    let cls = w.lit(NEMESIS);
    let Some(b) = spawn_buff(w, f, cls, 0.0, Some(1), Some(f), true, None) else { return };
    let one = Value::Num(1.0);
    let keys = ["DamageMod", "DamageModType", "KnockBackMod", "KnockBackModType"];
    let mods = Value::Obj(keys.iter().map(|k| ((*k).to_owned(), one.clone())).collect());
    let values: Props = [
        ("DealtDamageMods".to_owned(), mods),
        ("SpeedMod".to_owned(), one.clone()),
        ("SpeedModType".to_owned(), one.clone()),
    ]
    .into_iter()
    .collect();
    buffs::set_buff_values(w, b, &values);
    buffs::update_states(w, f);
}

/// A wave's quota, counts and theme at its countdown's start (the theme from the World's rng).
pub fn ready_wave(w: &mut World) {
    let wave = run(w).wave;
    let row = curve(wave);
    let theme = if row.boss.is_none() && wave >= THEME_FROM && pct(w) < THEME_CHANCE {
        Some([Theme::Horde, Theme::Swarm, Theme::GiantPair][crowd::pick(w, 3)])
    } else {
        None
    };
    let cast = w.setup.mode.as_ref().map_or(0, |m| m.cast().len());
    let horde = if theme == Some(Theme::Horde) && cast > 0 {
        i32::try_from(crowd::pick(w, cast)).expect("a short cast")
    } else {
        0
    };
    let r = run_mut(w);
    r.theme = theme;
    r.horde = horde;
    r.quota = quota(r, row);
    r.rung_out = 0;
    r.spawned = 0;
    r.adds_at = 0;
}

/// A draw of `0..100` from the World's rng.
pub fn pct(w: &mut World) -> i32 {
    i32::try_from(crowd::pick(w, 100)).expect("under 100")
}

// ---- G2 (`docs/gauntlet-plan.md` "G2 shapes"); owner: sim-a

/// A boss's ring-out floor: under this damage it takes [`BOSS_KNOCKBACK`] of its knockback ([`taken_knockback`]).
// Unverified: the plan's pick, not yet tuned by play.
pub const BOSS_FLOOR: Real = 120.0;
/// A boss's share of the knockback it takes under [`BOSS_FLOOR`].
// Unverified: set by eye.
pub const BOSS_KNOCKBACK: Real = 0.3;

/// The tier of enemy `f`: its entry in `GauntletRun::tiers`, else Plain.
pub fn tier_of(r: &GauntletRun, f: FighterId) -> EnemyTier {
    r.tiers.iter().find(|(e, _)| *e == f).map_or(EnemyTier::Plain, |&(_, t)| t)
}

/// The share of the knockback enemy `f` takes over the rules' (`seams::taken_knockback`): a boss's under
/// [`BOSS_FLOOR`] damage; 1 for another fighter.
pub fn taken_knockback(w: &World, f: FighterId) -> Real {
    match w.gauntlet.as_deref() {
        Some(r) if tier_of(r, f) == EnemyTier::Boss && w.fighter(f).stats.damage < BOSS_FLOOR => BOSS_KNOCKBACK,
        _ => 1.0,
    }
}
