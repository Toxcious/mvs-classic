//! (the port's own) The Chaos Wheel's own rules, the `Chaos_*` keys of `mvs_mutators::ALL`: no mutator of the build
//! does what they do, so each is a check the sim makes where it counts (a jump, a hit's knockback, a damage record,
//! a dodge, a tick on the ground) and the view makes for Ghosts. A rule is on all match when the set-up's mutators
//! list its key (the Mutators row), for a window while the wheel has it on (`wheel::window_has`), or for a window
//! while a Gauntlet run's wave event has it on (`modes::gauntlet::events::window`). The wheel runs Bomb Rain and
//! Projectile Party itself, on the item area's spawner (`wheel::start_items`). A Gauntlet run's cards set some rules
//! on its player alone (Heavyweight and Featherweight as a share of the knockback, Moon Jump, Dodge Frenzy:
//! `modes::gauntlet::seams`; Vampire: `modes::gauntlet::lifesteal`), so their readers ask for one fighter.
//!
//! The rules act on the match's fighters (`pawns::match_fighters`: the players, or a mode World's pawns). What is on
//! is read off the set-up, the wheel's state and the run's event, Wind's gusts, Black Hole's opening, Rising Lava's
//! and Flood's height off the match's tick. The one state of their own is a fighter's `body.wet` (Flood's splash).
//!
//! A custom stage's sea (`StageData.sea`) is here too: its tide, geysers, rip current and drifting raft, off the
//! tick, with one state of its own, which players an eruption launched (`SeaOwn`).

use crate::combat::buffs;
use crate::fighter::FighterId;
use crate::world::World;
use crate::world::stage::StageOwn;
use crate::{Real, State};

/// One of the port's own rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// Jumps twice as high.
    MoonJump,
    /// Every fighter takes `FEATHERWEIGHT` times the knockback.
    Featherweight,
    /// Every fighter takes `HEAVYWEIGHT` times the knockback.
    Heavyweight,
    /// Damage a fighter deals heals `VAMPIRE` of it off its own.
    Vampire,
    /// A dodge spends no dodge meter, and air dodges never run out.
    DodgeFrenzy,
    /// The item spawner drops bombs only (the wheel's).
    BombRain,
    /// The item spawner drops thrown items only (the wheel's).
    ProjectileParty,
    /// Rising Lava: lava rises from the blast box's bottom over the main floor and sinks again (`lava_level`);
    /// a fighter that touches it takes `LAVA_DAMAGE` and is bounced up.
    LavaFloor,
    /// Fighters are hidden but while they attack or are hit, and at a short flash each second (the view's).
    Ghosts,
    /// The ground keeps `ICE` of its friction and braking.
    IceRink,
    /// Wind: gusts of `WIND_GUST` ticks, each after a warning of `WIND_WARN`, blow every live player one way
    /// (`gust_at`), harder in the air, so a launch carries further downwind.
    Wind,
    /// Black Hole (key `Chaos_Magnet`): a hole over the stage's middle (`hole_at`) pulls every live player in,
    /// harder the nearer; its core deals `HOLE_DAMAGE` and throws the fighter out.
    BlackHole,
    /// Flood: clear tropical water rises from the blast box's bottom over the main floor and drains again
    /// (`water_at`); fighters in it float, swim and move against its drag.
    Flood,
    /// Storm Flood: Flood's water as a storm sea (rain, lightning, swells): the same rules, its own look and sound.
    StormFlood,
    /// Blackout: the picture goes dark but for a pool of light on each fighter (`blackout_at`, the view's). Nothing
    /// a fighter does changes.
    Blackout,
    // Only the wheel activates these rules.
    Revenge,
    Overload,
    ComboBreaker,
    Pickpocket,
    SeventhHeaven,
    Showoff,
    PressureCooker,
    HighRoller,
    BuyNowPayLater,
    TrickShot,
}

impl Rule {
    pub const ALL: [Rule; 25] = [
        Rule::MoonJump,
        Rule::Featherweight,
        Rule::Heavyweight,
        Rule::Vampire,
        Rule::DodgeFrenzy,
        Rule::BombRain,
        Rule::ProjectileParty,
        Rule::LavaFloor,
        Rule::Ghosts,
        Rule::IceRink,
        Rule::Wind,
        Rule::BlackHole,
        Rule::Flood,
        Rule::StormFlood,
        Rule::Blackout,
        Rule::Revenge,
        Rule::Overload,
        Rule::ComboBreaker,
        Rule::Pickpocket,
        Rule::SeventhHeaven,
        Rule::Showoff,
        Rule::PressureCooker,
        Rule::HighRoller,
        Rule::BuyNowPayLater,
        Rule::TrickShot,
    ];

    /// The rule's key in `mvs_mutators::ALL` and a set-up's mutators.
    pub fn key(self) -> &'static str {
        match self {
            Rule::MoonJump => "Chaos_MoonJump",
            Rule::Featherweight => "Chaos_Featherweight",
            Rule::Heavyweight => "Chaos_Heavyweight",
            Rule::Vampire => "Chaos_Vampire",
            Rule::DodgeFrenzy => "Chaos_DodgeFrenzy",
            Rule::BombRain => "Chaos_BombRain",
            Rule::ProjectileParty => "Chaos_ProjectileParty",
            Rule::LavaFloor => "Chaos_LavaFloor",
            Rule::Ghosts => "Chaos_Ghosts",
            Rule::IceRink => "Chaos_IceRink",
            Rule::Wind => "Chaos_Wind",
            Rule::BlackHole => "Chaos_Magnet",
            Rule::Flood => "Chaos_Flood",
            Rule::StormFlood => "Chaos_StormFlood",
            Rule::Blackout => "Chaos_Blackout",
            Rule::Revenge => "Chaos_Revenge",
            Rule::Overload => "Chaos_Overload",
            Rule::ComboBreaker => "Chaos_ComboBreaker",
            Rule::Pickpocket => "Chaos_Pickpocket",
            Rule::SeventhHeaven => "Chaos_SeventhHeaven",
            Rule::Showoff => "Chaos_Showoff",
            Rule::PressureCooker => "Chaos_PressureCooker",
            Rule::HighRoller => "Chaos_HighRoller",
            Rule::BuyNowPayLater => "Chaos_BuyNowPayLater",
            Rule::TrickShot => "Chaos_TrickShot",
        }
    }

    /// The rule of a key, None for a key of the build's.
    pub fn of_key(key: &str) -> Option<Rule> {
        Rule::ALL.into_iter().find(|r| r.key() == key)
    }

    /// The item spawner's list the rule keeps of the stage's (Random Items' own list), None for a rule that is no
    /// spawner's.
    pub fn items(self) -> Option<&'static [&'static str]> {
        match self {
            Rule::BombRain => Some(&BOMBS),
            Rule::ProjectileParty => Some(&THROWN),
            _ => None,
        }
    }
}

/// Moon Jump: the jump's speed and its cut height (twice the height is the speed times the root of two).
pub const MOON_JUMP_SPEED: Real = std::f32::consts::SQRT_2;
pub const MOON_JUMP_HEIGHT: Real = 2.0;
/// Featherweight's and Heavyweight's share of the knockback a fighter takes.
pub const FEATHERWEIGHT: Real = 1.5;
pub const HEAVYWEIGHT: Real = 0.6;
/// Vampire's share of the damage dealt healed.
pub const VAMPIRE: Real = 0.5;
/// Rising Lava: the damage a touch deals and its bounce (a launch straight up).
pub const LAVA_DAMAGE: Real = 10.0;
pub const LAVA_KNOCK_BACK: Real = 2000.0;
pub const LAVA_SCALING: Real = 4.0;
/// Rising Lava: how far over the main floor's top it rises (units), the ticks it takes to rise from the blast box's
/// bottom (at most half a window) and to sink back (at most a quarter of one, the window's last).
pub const LAVA_OVER: Real = 60.0;
pub const LAVA_RISE_TICKS: i32 = 600;
pub const LAVA_SINK_TICKS: i32 = 180;
/// Rising Lava listed in the set-up's mutators (on all match): a rise and sink over `LAVA_ROW_WINDOW` ticks, then
/// `LAVA_ROW_REST` ticks down, from the match's start.
pub const LAVA_ROW_WINDOW: i32 = 1200;
pub const LAVA_ROW_REST: i32 = 600;
/// Rising Lava's touch: the sound posted on the fighter it bounces (the `name!` in `bounce`), behind its hit.
/// The game's side plays the fighter's pain line with it each time, not by the line's chance as for another hit.
// Unverified: the beta has no such rule and so no sound for it; the user picked the shared firewall's ignite by
// ear.
pub const LAVA_HIT_SOUND: &str = "sfx_shared_combat_firewall_ignite";
/// Bomb Rain's and Projectile Party's spawner: the next item, seconds after the one before.
pub const ITEMS_EVERY: Real = 2.0;
/// Ghosts: a hidden fighter shows for `GHOST_FLASH` ticks of every `GHOST_BEAT`.
pub const GHOST_BEAT: i32 = 60;
pub const GHOST_FLASH: i32 = 8;
/// Blackout: the ticks its dark takes to fall at the window's start and to lift at its end.
pub const BLACKOUT_FADE: i32 = 24;
/// Ice Rink's share of the ground's friction, braking friction and braking deceleration.
pub const ICE: Real = 0.1;
/// Wind: the first warning's start after the rule comes on, the warning's and the gust's length and the cycle of one
/// warning and gust (ticks). A gust that would outlast the wheel's window does not come.
pub const WIND_FIRST: i32 = 60;
pub const WIND_WARN: i32 = 90;
pub const WIND_GUST: i32 = 120;
pub const WIND_EVERY: i32 = 330;
/// Wind: the gust's push (units a second) on a fighter on the ground and off it, and its ramp in and out (ticks).
pub const WIND_GROUND: Real = 900.0;
pub const WIND_AIR: Real = 1400.0;
pub const WIND_RAMP_IN: Real = 5.0;
/// Wind: the gust's lift (units a second) on a fighter off the ground, so it swoops them up as it carries them.
pub const WIND_AIR_LIFT: Real = 300.0;
pub const WIND_RAMP_OUT: Real = 24.0;
/// Black Hole: its middle's height over the main floor's top (units; over the whole floor's middle, `floor_middle`),
/// the ticks it takes to open and to close (the window's last), its core's radius and the reach of its pull (units).
pub const HOLE_HEIGHT: Real = 520.0;
pub const HOLE_OPEN: i32 = 60;
pub const HOLE_CLOSE: i32 = 30;
pub const HOLE_CORE: Real = 150.0;
pub const HOLE_REACH: Real = 3200.0;
/// Black Hole: its pull (units a second) at the reach's edge and at the middle (it grows by the square of the
/// nearness), and beyond the reach falling with the distance.
pub const HOLE_PULL_FAR: Real = 300.0;
pub const HOLE_PULL_NEAR: Real = 1600.0;
/// Black Hole: the core's hit, and the share of its throw's way that is up.
pub const HOLE_DAMAGE: Real = 12.0;
pub const HOLE_KNOCK_BACK: Real = 2200.0;
pub const HOLE_SCALING: Real = 4.0;
pub const HOLE_LIFT: Real = 0.35;
/// Black Hole listed in the set-up's mutators (on all match): open `HOLE_ROW_WINDOW` ticks, then closed
/// `HOLE_ROW_REST`, from the match's start.
pub const HOLE_ROW_WINDOW: i32 = 1200;
pub const HOLE_ROW_REST: i32 = 600;
/// Black Hole's core: the sound posted on the fighter it throws, behind its hit (the `name!` in `throw_out`); the
/// game's side plays the fighter's pain line with it.
// Unverified: the beta has no such rule and so no sound for it; the shared large charge hit is picked by its name.
pub const HOLE_HIT_SOUND: &str = "sfx_shared_combat_charge_hit_large";

/// Flood: how far over the main floor's top the water settles (units), the ticks it takes to rise from the blast
/// box's bottom and to drain at its window's end.
pub const WATER_OVER: Real = 230.0;
pub const WATER_RISE_TICKS: i32 = 210;
pub const WATER_DRAIN_TICKS: i32 = 180;
/// Flood listed in the set-up's mutators (on all match): a rise and drain over `WATER_ROW_WINDOW` ticks, then
/// `WATER_ROW_REST` ticks dry, from the match's start.
pub const WATER_ROW_WINDOW: i32 = 1200;
pub const WATER_ROW_REST: i32 = 600;
/// Flood: a fighter's top speed in the water (its walk, run, dash and air drift) as a share of its own, at full depth
/// (`submerged` 1; a shallower fighter keeps more). It still reaches it at once: the water lowers the top speed, not
/// the acceleration.
pub const WATER_SPEED: Real = 0.65;
/// Flood: the fastest a fighter sinks at full depth (units a second), against its own terminal speed out of it.
pub const WATER_FALL: Real = 700.0;
/// Flood: the water's lift on a fighter off the ground, a share of its gravity with the whole capsule under (`immersed`
/// 1). Over 1, a fighter under the surface floats up and rests where the lift meets the gravity, `1 / WATER_LIFT` of
/// its height under (its shoulders at the surface), bobbing there.
pub const WATER_LIFT: Real = 1.2;
/// Flood: the fastest the lift raises a fighter (units a second); a jump or a stroke rises faster on its own, the lift
/// then only bearing its gravity.
pub const WATER_RISE: Real = 400.0;
/// Flood: the water's drag on a fighter's rise and fall, the share of the speed lost a second at full depth.
pub const WATER_DRAG: Real = 3.0;
/// Flood: the drag on a launch in the water (`launch::phys_knockback`), the share of its speed lost a second at full
/// depth on top of the knockback's own friction: a hit sends a fighter as far, then the water stops it sooner.
pub const WATER_KNOCK_DRAG: Real = 2.5;
/// Flood: the stick held down past this (below 0) dives: the lift lets go and the fighter sinks at `WATER_FALL`.
pub const WATER_DIVE: Real = -0.5;
/// Flood: the share of the capsule under the surface (`immersed`) from which a jump off the ground is a swim stroke, and the stroke's speed as a share of the air
/// jump's (its height that share squared). A jump nearer the surface leaps out as high as one out of the water.
pub const WATER_DEEP: Real = 0.95;
pub const WATER_STROKE: Real = 0.6;
/// Flood: the fall speed (units a second) from which a fighter's entry is the big splash.
pub const WATER_SPLASH_FAST: Real = 1200.0;
/// Flood: a projectile's speed lost a second under the surface, and the ticks it lasts there at most before its own
/// lifetime's end comes (it fizzles; one without a lifetime of its own is only slowed).
pub const WATER_PROJECTILE_DRAG: Real = 2.0;
pub const WATER_FIZZLE_TICKS: i32 = 30;
/// Flood: the sounds posted on a fighter (the `name!`s in `water_sound`'s callers): its entry at `WATER_SPLASH_FAST`
/// or faster, a slower entry or its way out, and a swim stroke.
// Unverified: the beta has no such rule and so no sound for it; the splashes and the stroke are picked by name.
pub const WATER_SPLASH_BIG_SOUND: &str = "sfx_map_batcave_batmobile_splash";
pub const WATER_SPLASH_SOUND: &str = "sfx_map_batcave_batmobile_splash_start";
pub const WATER_STROKE_SOUND: &str = "sfx_cha_c018_bubblegun_bubble_small_death";

/// The items each spawner rule keeps of Random Items' list (a class the list lacks is never spawned: its effects
/// and sounds are the list's).
const BOMBS: [&str; 2] = ["Item_Dynamite_C", "Item_ProximityMine_C"];
pub(crate) const THROWN: [&str; 8] = [
    "Item_Snowball_C",
    "Item_SuperSnowball_C",
    "Item_CarWheel_C",
    "Item_Rock_C",
    "Item_Pie_C",
    "Item_DrumStick_C",
    "Item_Basketball_C",
    "Item_BatarangV2_C",
];

/// Whether `r` is on now: listed in the set-up's mutators, on in the wheel's window, or on in a Gauntlet run's event
/// window.
pub fn on(w: &World, r: Rule) -> bool {
    let key = r.key();
    w.setup.mutators.iter().any(|m| m == key) || crate::world::wheel::window_has(w, key) || run_has(w, r)
}

/// Whether a Gauntlet run's event has `r` on now (its window, `modes::gauntlet::events::window`).
fn run_has(w: &World, r: Rule) -> bool {
    crate::modes::gauntlet::events::window(w)
        .is_some_and(|(e, start, len)| e == r && w.flow.tick >= start && w.flow.tick - start < len)
}

/// The share of the knockback fighter `f` takes (Featherweight, Heavyweight; both on: both), and a Gauntlet run's
/// share on top (its player's cards, a boss's ring-out floor: `modes::gauntlet::seams::taken_knockback`).
pub fn taken_knockback(w: &World, f: FighterId) -> Real {
    let mut k = 1.0;
    if on(w, Rule::Featherweight) {
        k *= FEATHERWEIGHT;
    }
    if on(w, Rule::Heavyweight) {
        k *= HEAVYWEIGHT;
    }
    if crate::modes::gauntlet::on(w) {
        k *= crate::modes::gauntlet::seams::taken_knockback(w, f);
    }
    k
}

/// Behind a damage record: Hot Potato's pass (`wheel_events::potato_dealt`), then Vampire: `dealer` heals its
/// share of `damage` dealt to another fighter ([`VAMPIRE`] under the rule; else a Gauntlet run's Vampire's Kiss card
/// on the player, `modes::gauntlet::lifesteal`).
pub fn damage_dealt(w: &mut World, f: FighterId, damage: Real, dealer: Option<FighterId>) {
    crate::world::wheel_events::potato_dealt(w, f, damage, dealer);
    dodge_hit_refund(w, f, damage, dealer);
    if crate::modes::gauntlet::on(w) {
        crate::modes::gauntlet::score::on_damage(w, f, damage, dealer); // (a run's no-hit wave, its damage dealt)
    }
    let Some(d) = dealer.filter(|&d| d != f && damage > 0.0) else { return };
    crate::world::wheel_combat::damage(w, d, f, damage);
    crate::world::wheel_risk::damage(w, d, f, damage);
    let share = if on(w, Rule::Vampire) { VAMPIRE } else { crate::modes::gauntlet::lifesteal(w, d) };
    if w.fighter(d).life.is_minion || share == 0.0 {
        return;
    }
    buffs::apply_healing(w, d, damage * share);
}

/// Whether `f` dodges under Dodge Frenzy: the rule, or a Gauntlet card on the run's player.
fn dodge_frenzy(w: &World, f: FighterId) -> bool {
    super::physics::settings(w, f).unlimited_dodges
        || on(w, Rule::DodgeFrenzy)
        || crate::modes::gauntlet::seams::dodge_frenzy(w, f)
}

/// The air dodges fighter `f` may make in one airtime: the build's, or no limit under Dodge Frenzy.
pub fn air_evade_max(w: &World, f: FighterId) -> Real {
    if dodge_frenzy(w, f) { Real::MAX } else { crate::consts::AIR_EVADE_MAX }
}

/// Whether a dodge of `f` spends the dodge meter (not under Dodge Frenzy, nor with no dodge limit).
pub fn evade_spends(w: &World, f: FighterId) -> bool {
    !dodge_frenzy(w, f) && w.setup.dodge.count != 0
}

/// The meter a dodge spends and a refill gives back: the beta's EVADE_METER_COST (12 to a full meter), or the share
/// that makes the set-up's count; the meter stays MAX_EVADE_COUNT.
pub fn dodge_cost(w: &World) -> Real {
    let n = w.setup.dodge.count;
    if n == crate::setup::BETA_DODGES || n == 0 {
        crate::consts::EVADE_METER_COST
    } else {
        crate::consts::EVADE_METER_COST * Real::from(crate::setup::BETA_DODGES) / Real::from(n)
    }
}

/// The share of EvadeInvulnerabilityRechargeTime the meter's refill waits, or None for no refill over time.
pub fn dodge_recharge_scale(w: &World) -> Option<Real> {
    match w.setup.dodge.recharge {
        0 => None,
        1 => Some(1.5),
        3 => Some(0.5),
        4 => Some(0.25),
        _ => Some(1.0),
    }
}

/// Whether a dodge that spent the meter keeps its whole invulnerability (the Invulnerability row's Steady).
pub fn dodge_steady(w: &World) -> bool {
    w.setup.dodge.steady
}

/// Recharge on Hits: half a dodge back to the fighter that took `damage` from another and to its dealer.
// Deviation: the relaunch (MeterRegeneratedOnDealtHit / OnReceivedHit 0.5) gives it once per hit; the port gives it
// per damage record, so a hit of several records (a multi-hit's each, a burn's ticks) gives it each time.
fn dodge_hit_refund(w: &mut World, f: FighterId, damage: Real, dealer: Option<FighterId>) {
    let Some(d) = dealer.filter(|&d| d != f && damage > 0.0 && w.setup.dodge.on_hits) else { return };
    let back = dodge_cost(w) * 0.5;
    crate::fighter::control::replenish_evade(w, f, back);
    if !w.fighter(d).life.is_minion {
        crate::fighter::control::replenish_evade(w, d, back);
    }
}

/// Whether `f` jumps under Moon Jump: the rule, or a Gauntlet card on the run's player.
pub fn moon_jump(w: &World, f: FighterId) -> bool {
    on(w, Rule::MoonJump) || crate::modes::gauntlet::seams::moon_jump(w, f)
}

/// Ice Rink's share of the ground's friction and braking (`moves::modes`), 1 when off.
pub fn ice(w: &World) -> Real {
    if on(w, Rule::IceRink) { ICE } else { 1.0 }
}

/// The clock of the rule `key` while it is on: the ticks since it came on, the ticks it is on for (None: for good)
/// and the tick it came on. In the set-up's mutators it is on from the match's start, `row` (on, off) ticks over and
/// over when given, else for good; in the wheel, for its window.
fn clock(w: &World, key: &str, row: Option<(i32, i32)>) -> Option<(i32, Option<i32>, i32)> {
    if w.setup.mutators.iter().any(|m| m == key) {
        if w.setup.flow && !w.flow.match_started {
            return None;
        }
        let start = if w.setup.flow { w.flow.match_start_tick } else { 0 };
        let t = w.flow.tick - start;
        return Some(match row {
            Some((on, off)) => {
                let k = t.div_euclid(on + off);
                (t - k * (on + off), Some(on), start + k * (on + off))
            }
            None => (t, None, start),
        });
    }
    if let Some((start, len)) = crate::world::wheel::window_of(w, key) {
        return Some((w.flow.tick - start, Some(len), start));
    }
    // (a Gauntlet run's event: its window, from its wave's start to its close)
    let (_, start, len) = crate::modes::gauntlet::events::window(w).filter(|(r, ..)| r.key() == key)?;
    Some((w.flow.tick - start, Some(len), start))
}

/// Wind's gust: its way, its age and its strength.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gust {
    /// The way it blows (sim x): -1 or 1.
    pub dir: Real,
    /// Ticks since its warning started; the gust itself starts at `WIND_WARN`.
    pub age: Real,
    /// Its push now: 0 through the warning, ramping to 1 and back to 0 at its end.
    pub blow: Real,
}

/// Wind's gust `part` of a tick after this one (the view's, between two ticks: `alpha - 1`), None while Wind is off
/// or between a gust's end and the next warning.
#[allow(clippy::cast_precision_loss)]
pub fn gust_at(w: &World, part: Real) -> Option<Gust> {
    use crate::math::{max, min};
    let (t, len, start) = clock(w, Rule::Wind.key(), None)?;
    let into = t - WIND_FIRST;
    if into < 0 {
        return None;
    }
    let k = into.div_euclid(WIND_EVERY);
    let c = into.rem_euclid(WIND_EVERY);
    if c >= WIND_WARN + WIND_GUST || len.is_some_and(|len| WIND_FIRST + k * WIND_EVERY + WIND_WARN + WIND_GUST > len) {
        return None;
    }
    let age = max(c as Real + part, 0.0);
    let g = age - WIND_WARN as Real;
    let blow =
        if g <= 0.0 { 0.0 } else { max(min(min(g / WIND_RAMP_IN, (WIND_GUST as Real - g) / WIND_RAMP_OUT), 1.0), 0.0) };
    // Each gust's way is drawn off the tick its rule came on and its count, the same on every machine.
    let mut h = start.cast_unsigned().wrapping_mul(2_654_435_761) ^ k.cast_unsigned().wrapping_mul(2_246_822_519);
    h ^= h >> 15;
    h = h.wrapping_mul(2_654_435_761);
    Some(Gust { dir: if (h >> 16) & 1 == 1 { 1.0 } else { -1.0 }, age, blow })
}

/// Wind: each live fighter not in a hit's pause swept (`moves::sweep_move`, the stage's walls stop it) by the gust's
/// push, `WIND_AIR` and a lift of `WIND_AIR_LIFT` off the ground. A fighter on the ground walks off a ledge it is blown over.
fn gusts(w: &mut World) {
    let Some(g) = gust_at(w, 0.0).filter(|g| g.blow > 0.0) else { return };
    push_fighters(w, g.dir, g.blow);
}

/// A gust's push this tick, its way `dir` (-1 or 1) at `blow` of its strength: Wind's (`gusts`) and a stage
/// blizzard's (`winter`), on the match's fighters.
pub(crate) fn push_fighters(w: &mut World, dir: Real, blow: Real) {
    let dt = crate::consts::DT;
    for f in crate::world::pawns::match_fighters(w) {
        let fr = w.fighter(f);
        if fr.life.dead > 0.0 || fr.hit.hitpause > 0.0 {
            continue;
        }
        let x = fr.body.x;
        let (speed, lift) = if crate::fighter::grounded(w, f) { (WIND_GROUND, 0.0) } else { (WIND_AIR, WIND_AIR_LIFT) };
        let ay = crate::fighter::body::actor_y(w, f);
        crate::fighter::moves::sweep_move(w, f, x + dir * speed * blow * dt, ay + lift * blow * dt);
    }
}

/// Black Hole: where it is and how far open.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hole {
    /// Its middle (sim x, y).
    pub x: Real,
    pub y: Real,
    /// 0 to 1 as it opens, 1 while open, back to 0 as it closes.
    pub open: Real,
    /// Ticks since it came on.
    pub age: Real,
}

/// A player stage made of islands or platforms can park its ground below the original blast box.
pub(super) fn parked(w: &World) -> bool {
    w.stage.ground.top <= f64::from(w.stage.ko_box0.z[0]) && super::stage::external(w)
}

/// Treat the lowest playable islands as one deck, centred over their whole span.
/// All landings can disappear during a stage transition.
fn island_deck(w: &World) -> (Real, Real) {
    use crate::math::{max, min};
    let blast = &w.stage.blast;
    let (mut left, mut right, mut top) = (blast.left, blast.right, blast.top);
    crate::ai::support::for_each_top(w, |l, r, y| {
        if y < top {
            (left, right, top) = (l, r, y);
        } else if y == top {
            left = min(left, l);
            right = max(right, r);
        }
    });
    if top == blast.top {
        top = (blast.bottom + blast.top) * 0.5;
    }
    ((left + right) * 0.5, top)
}

fn floor_height(w: &World) -> Real {
    if parked(w) { island_deck(w).1 } else { crate::math::narrow(w.stage.ground.top) }
}

/// Black Hole `part` of a tick after this one (the view's), None while it is off.
#[allow(clippy::cast_precision_loss)]
pub fn hole_at(w: &World, part: Real) -> Option<Hole> {
    use crate::math::{max, min, narrow};
    let (t, len, _) = clock(w, Rule::BlackHole.key(), Some((HOLE_ROW_WINDOW, HOLE_ROW_REST)))?;
    let len = len? as Real;
    let t = t as Real + part;
    if t < 0.0 || t >= len {
        return None;
    }
    let open = max(min(min(t / HOLE_OPEN as Real, (len - t) / HOLE_CLOSE as Real), 1.0), 0.0);
    let (x, y) = if parked(w) { island_deck(w) } else { (floor_middle(w), narrow(w.stage.ground.top)) };
    Some(Hole { x, y: y + HOLE_HEIGHT, open, age: t })
}

/// How far a walking box's top may lie from the main floor's and still be a piece of it (units).
const FLOOR_PIECE_TOP: f64 = 1.0;

/// The middle of the whole main floor: the span of `stage.ground` and every walking box solid of the stage's data
/// (enabled at the match's start) whose top is the ground's, so a floor split into pieces (the Mansion's outer
/// floors and trapdoors, a split EDGE) has its hole over the whole floor's middle, not over one piece's.
fn floor_middle(w: &World) -> Real {
    use crate::consts::SOLID_FLOOR;
    use mvs_data::stage::SolidKind;
    let g = &w.stage.ground;
    let (mut left, mut right, top) = (g.left, g.right, g.top);
    for s in w.data.stage.solids.iter().flatten() {
        if s.kind != SolidKind::Box || s.flags & SOLID_FLOOR == 0 || s.enabled == Some(false) {
            continue;
        }
        if (s.center[2] + s.half_extent[2] - top).abs() > FLOOR_PIECE_TOP {
            continue;
        }
        let (l, r) = (-(s.center[1] + s.half_extent[1]), -(s.center[1] - s.half_extent[1]));
        if l < left {
            left = l;
        }
        if r > right {
            right = r;
        }
    }
    crate::math::narrow((left + right) / 2.0)
}

/// Black Hole: each live player not in a hit's pause or launch pulled toward it (swept, as Wind's push; along the
/// ground only while on it), harder the nearer; one whose middle reaches its core, while it is open, is thrown out.
fn hole(w: &mut World) {
    use crate::math::{max, min};
    let Some(h) = hole_at(w, 0.0).filter(|h| h.open > 0.0) else { return };
    let dt = crate::consts::DT;
    for f in crate::world::pawns::match_fighters(w) {
        let fr = w.fighter(f);
        if fr.life.dead > 0.0 || fr.hit.hitpause > 0.0 || fr.hit.launch.is_some() {
            continue;
        }
        let (x, y) = (fr.body.x, fr.body.y);
        let (dx, dy) = (h.x - x, h.y - y);
        let d = (dx * dx + dy * dy).sqrt();
        if d < HOLE_CORE && h.open >= 1.0 {
            throw_out(w, f, -dx, -dy, d);
            continue;
        }
        if d <= 0.0 {
            continue;
        }
        let pull = if d < HOLE_REACH {
            let near = 1.0 - d / HOLE_REACH;
            HOLE_PULL_FAR + (HOLE_PULL_NEAR - HOLE_PULL_FAR) * near * near
        } else {
            HOLE_PULL_FAR * HOLE_REACH / d
        };
        let step = min(pull * h.open * dt, max(d - HOLE_CORE * 0.5, 0.0));
        let up = if crate::fighter::grounded(w, f) { 0.0 } else { dy / d * step };
        let ay = crate::fighter::body::actor_y(w, f);
        crate::fighter::moves::sweep_move(w, f, x + dx / d * step, ay + up);
    }
}

/// Black Hole's core: a level hit of `HOLE_DAMAGE` throwing `f` out the way (`ox`, `oy`) it is from the middle
/// (`d` away; straight up at the middle), lifted by `HOLE_LIFT`.
fn throw_out(w: &mut World, f: FighterId, ox: Real, oy: Real, d: Real) {
    let (ox, oy) = if d > 1.0 { (ox / d, oy / d + HOLE_LIFT) } else { (0.0, 1.0) };
    let n = (ox * ox + oy * oy).sqrt();
    let dir = crate::fighter::moves::V2 { x: ox / n, y: oy / n };
    rule_hit(
        w,
        f,
        crate::name!("Chaos_Magnet"),
        [HOLE_DAMAGE, HOLE_KNOCK_BACK, HOLE_SCALING],
        dir,
        crate::name!("sfx_shared_combat_charge_hit_large"),
    );
}

/// Rising Lava's surface (sim y) this tick, None while it is off. It rises from the blast box's bottom to
/// `LAVA_OVER` over the main floor's top, stays there, and sinks back by the end of its window.
pub fn lava_level(w: &World) -> Option<Real> {
    lava_level_at(w, 0.0)
}

/// Rising Lava's surface `part` of a tick after this one (the view's, between two ticks: `alpha - 1`).
pub fn lava_level_at(w: &World, part: Real) -> Option<Real> {
    let (t, len, _) = clock(w, Rule::LavaFloor.key(), Some((LAVA_ROW_WINDOW, LAVA_ROW_REST)))?;
    let len = len?;
    let low = w.stage.blast.bottom;
    let high = floor_height(w) + LAVA_OVER;
    let rise = LAVA_RISE_TICKS.min(len / 2).max(1);
    let sink = LAVA_SINK_TICKS.min(len / 4).max(1);
    let (t, len, rise, sink) = (t as Real + part, len as Real, rise as Real, sink as Real);
    Some(if t < 0.0 || t >= len {
        low
    } else if t < rise {
        low + (high - low) * (t / rise)
    } else if t < len - sink {
        high
    } else {
        high - (high - low) * ((t - (len - sink)) / sink)
    })
}

/// Which water a flood is: the same rules, its own look and sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaterStyle {
    /// Flood: clear tropical water.
    Tropical,
    /// Storm Flood: a dark storm sea.
    Storm,
    /// (the port's own) A stage's icy pond: dark, cold water.
    Ice,
}

/// A flood's water: its surface, its kind and how far through its window it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Water {
    /// The surface (sim y).
    pub level: Real,
    pub style: WaterStyle,
    /// Ticks since the water started rising.
    pub age: Real,
    /// How far risen: 0 at the blast box's bottom, 1 settled over the main floor.
    pub risen: Real,
    /// Its extent across (sim x, left and right): a stage sea's `across`, else everywhere.
    pub left: Real,
    pub right: Real,
}

impl Water {
    /// Whether the water is under `x` (sim x).
    pub fn covers(&self, x: Real) -> bool {
        x >= self.left && x <= self.right
    }
}

/// A flood's water `part` of a tick after this one (the view's, between two ticks: `alpha - 1`), None while no
/// flood is on. It rises from the blast box's bottom to `WATER_OVER` over the main floor's top, eased in and out,
/// stays there, and drains by the end of its window.
pub fn water_at(w: &World, part: Real) -> Option<Water> {
    if let Some(sea) = sea_at(w, part) {
        return Some(sea);
    }
    let (style, (t, len, _)) = [(Rule::Flood, WaterStyle::Tropical), (Rule::StormFlood, WaterStyle::Storm)]
        .into_iter()
        .find_map(|(r, style)| Some((style, clock(w, r.key(), Some((WATER_ROW_WINDOW, WATER_ROW_REST)))?)))?;
    let len = len?;
    let low = w.stage.blast.bottom;
    let high = floor_height(w) + WATER_OVER;
    let rise = WATER_RISE_TICKS.min(len / 2).max(1);
    let drain = WATER_DRAIN_TICKS.min(len / 4).max(1);
    let (t, len, rise, drain) = (t as Real + part, len as Real, rise as Real, drain as Real);
    let ease = |x: Real| x * x * (3.0 - 2.0 * x);
    let risen = if t < 0.0 || t >= len {
        0.0
    } else if t < rise {
        ease(t / rise)
    } else if t < len - drain {
        1.0
    } else {
        1.0 - ease((t - (len - drain)) / drain)
    };
    Some(Water {
        level: low + (high - low) * risen,
        style,
        age: crate::math::max(t, 0.0),
        risen,
        left: Real::MIN,
        right: Real::MAX,
    })
}

/// (the port's own) The stage's sea `part` of a tick after this one (`StageData.sea`, a custom map's), always there:
/// with hazards on and a tide, its surface goes from `low` at the match's start up to `high` and back over each
/// `period`, eased at each turn; with no tide or hazards off it stays halfway. A Flood on such a stage adds nothing.
// Deviation: the beta has no stage of its own with water; the sea is the port's own.
fn sea_at(w: &World, part: Real) -> Option<Water> {
    let sea = w.data.stage.sea.as_ref()?;
    let (low, high) = (crate::math::narrow(sea.low), crate::math::narrow(sea.high));
    let style = match sea.style.as_str() {
        "storm" => WaterStyle::Storm,
        "ice" => WaterStyle::Ice,
        _ => WaterStyle::Tropical,
    };
    // (sim x = -UE Y: the upper UE Y is the left)
    let (left, right) =
        sea.across.map_or((Real::MIN, Real::MAX), |[lo, hi]| (-crate::math::narrow(hi), -crate::math::narrow(lo)));
    // (with the match's flow, the tide waits at `low` through the intro and starts with GO)
    let held = w.setup.flow && !w.flow.match_started;
    let part = if held { 0.0 } else { part };
    let start = if w.setup.flow { w.flow.match_start_tick } else { 0 };
    let t = if held { 0 } else { (w.flow.tick - start).max(0) };
    // (the period in whole ticks: a f64 product and a cast, no float routine)
    #[allow(clippy::cast_possible_truncation)]
    let period = (sea.period * f64::from(crate::consts::TICK_HZ) + 0.5) as i32;
    let share = if !w.setup.allow_hazards || period < 2 {
        0.5
    } else {
        // (`part` may reach back over a period's start: wrapped into the period before it)
        let mut p = (t.rem_euclid(period) as Real + part) / period as Real;
        if p < 0.0 {
            p += 1.0;
        } else if p >= 1.0 {
            p -= 1.0;
        }
        let tri = if p < 0.5 { 2.0 * p } else { 2.0 - 2.0 * p };
        let tri = crate::math::max(0.0, crate::math::min(tri, 1.0));
        tri * tri * (3.0 - 2.0 * tri)
    };
    Some(Water { level: low + (high - low) * share, style, age: t as Real + part, risen: 1.0, left, right })
}

/// (the port's own) A stage sea's geysers: one window of `GEYSER_WINDOW` ticks after another from GO, each with one
/// vent's eruption at a drawn time in it: `GEYSER_TELL` ticks of bubbles, then `GEYSER_BURST` of the column. Never
/// two at once, never at an even spacing.
pub const GEYSER_WINDOW: i32 = 600;
pub const GEYSER_TELL: i32 = 60;
pub const GEYSER_BURST: i32 = 30;
/// The first window's start after GO.
pub const GEYSER_FIRST: i32 = 300;

/// A geyser's eruption: where and how far along.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geyser {
    /// The vent (sim x).
    pub x: Real,
    /// Ticks since its tell started; the column rises at `GEYSER_TELL`.
    pub age: Real,
    /// The vent's index in `StageSea.vents`.
    pub vent: usize,
}

/// The stage sea's geyser erupting `part` of a tick after this one (the view's), None with no vents, hazards off,
/// before GO or between eruptions.
// Deviation: the beta has no geysers; they are the port's own (a custom map's sea).
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
pub fn geyser_at(w: &World, part: Real) -> Option<Geyser> {
    let sea = w.data.stage.sea.as_ref()?;
    if sea.vents.is_empty() || !w.setup.allow_hazards || (w.setup.flow && !w.flow.match_started) {
        return None;
    }
    let start = if w.setup.flow { w.flow.match_start_tick } else { 0 };
    let into = w.flow.tick - start - GEYSER_FIRST;
    if into < 0 {
        return None;
    }
    let k = into.div_euclid(GEYSER_WINDOW);
    let c = into.rem_euclid(GEYSER_WINDOW);
    // Each window's time and vent are drawn off its count, the same on every machine.
    let mut h = k.cast_unsigned().wrapping_mul(2_654_435_761) ^ 0x9E37_79B9;
    h ^= h >> 15;
    h = h.wrapping_mul(2_246_822_519);
    h ^= h >> 13;
    let span = (GEYSER_WINDOW - GEYSER_TELL - GEYSER_BURST).cast_unsigned();
    let at = ((h >> 8) % span).cast_signed();
    let age = (c - at) as Real + part;
    if age < 0.0 || age >= (GEYSER_TELL + GEYSER_BURST) as Real {
        return None;
    }
    let vent = (h % 0xFFFF) as usize % sea.vents.len();
    Some(Geyser { x: -crate::math::narrow(sea.vents[vent]), age, vent })
}

/// (the port's own) A geyser's column while it bursts: a band `GEYSER_HALF` either side of its vent from the blast
/// box's bottom (the sea floor stands over it) up to `GEYSER_OVER` over the sea's surface.
pub const GEYSER_HALF: Real = 80.0;
pub const GEYSER_OVER: Real = 500.0;
/// (the port's own) The column's launch (units a second, straight up, the fighter's rise replaced): enough to take a
/// fighter floating at the low tide's surface over the main island's top.
pub const GEYSER_LAUNCH: Real = 3600.0;
/// (the port's own) The least rise (units a second) the column gives an item lying in it and a projectile flying in
/// it, every tick of its burst.
pub const GEYSER_ITEM_LIFT: Real = 1600.0;
pub const GEYSER_PROJECTILE_LIFT: Real = 1200.0;
/// (the port's own) The rip current's pull (units a second) at its strongest, mid-way down the falling tide, on a
/// swimmer at full depth: well under any swimmer's own speed. It dies out over `RIP_FADE` toward `RIP_SHORE` short
/// of the blast box's side, so it never carries a swimmer out on its own.
pub const RIP_PULL: Real = 160.0;
pub const RIP_SHORE: Real = 600.0;
pub const RIP_FADE: Real = 600.0;

/// (the port's own) A stage sea's own state (`StageOwn::Sea`): which players its geysers launched in the last
/// eruption that came, so each is launched once an eruption.
#[derive(State, Debug, Default)]
pub struct SeaOwn {
    /// That eruption: the tick its tell started.
    pub eruption: i32,
    /// The players it launched, a bit by their place in `World::players`.
    pub launched: u32,
}

/// (the port's own) A custom stage's create (`StageEntry::create`): a sea with vents gets its own state.
/// A stage with winter hazards gets its winter state (`winter::WinterOwn`), its sea's beside it.
pub fn sea_create(w: &mut World) {
    let sea = SeaOwn { eruption: -1, launched: 0 };
    if let Some(s) = crate::world::winter::winter_own(w, sea) {
        if let Some(r) = w.stage_run.as_mut() {
            r.s = StageOwn::Winter(s);
        }
        return;
    }
    if w.data.stage.sea.as_ref().is_some_and(|s| !s.vents.is_empty())
        && let Some(r) = w.stage_run.as_mut()
    {
        r.s = StageOwn::Sea(SeaOwn { eruption: -1, launched: 0 });
    }
}

/// The stage sea's own state: a sea stage's, or a winter stage's beside its winter state.
fn sea_own(w: &mut World) -> Option<&mut SeaOwn> {
    match w.stage_run.as_mut().map(|r| &mut r.s) {
        Some(StageOwn::Sea(s)) => Some(s),
        Some(StageOwn::Winter(s)) => Some(&mut s.sea),
        _ => None,
    }
}

/// The geyser's column (sim x, left and right; y, bottom and top) while one bursts this tick, with its eruption's
/// tick (its tell's start).
#[allow(clippy::cast_possible_truncation, reason = "a whole number of ticks at part 0")]
fn column(w: &World) -> Option<(Real, Real, Real, Real, i32)> {
    let g = geyser_at(w, 0.0).filter(|g| g.age >= GEYSER_TELL as Real)?;
    let level = water(w)?.level;
    let eruption = w.flow.tick - g.age as i32;
    Some((g.x - GEYSER_HALF, g.x + GEYSER_HALF, w.stage.blast.bottom, level + GEYSER_OVER, eruption))
}

/// A stage sea's geysers (the port's own), through each burst: a live player not in a hit's pause, launch or hitstun
/// and colliding, whose capsule is in the column, is launched straight up (`moves::net_impulse`, the build's
/// LaunchSelf path: no damage, no hitstun), once an eruption; an item lying free in it and a projectile flying free
/// in it rise at `GEYSER_ITEM_LIFT` / `GEYSER_PROJECTILE_LIFT` at least.
// Deviation: the beta has no geysers; they are the port's own (a custom map's sea).
fn geysers(w: &mut World) {
    use crate::math::max;
    let Some((l, r, bottom, top, eruption)) = column(w) else { return };
    let launched = sea_own(w).map(|s| {
        if s.eruption != eruption {
            s.eruption = eruption;
            s.launched = 0;
        }
        s.launched
    });
    if let Some(mut bits) = launched {
        let fs = crate::world::pawns::match_fighters(w);
        for (k, &f) in fs.iter().enumerate() {
            // The stage mask keeps its original slots. Sandbox bots have no fixed slot.
            let extra = w.sandbox.is_some() && k >= w.players.len();
            if !extra && k >= 32 {
                break;
            }
            let bit = if extra { 0 } else { 1u32 << k };
            let fr = w.fighter(f);
            if bits & bit != 0 || fr.life.dead > 0.0 || fr.hit.hitpause > 0.0 || fr.hit.launch.is_some() {
                continue;
            }
            if crate::fighter::in_hitstun(w, f) || crate::fighter::body::no_collision(w, f) {
                continue;
            }
            // (held: carried, thrown or with no move, as the Flood's lift skips it)
            if fr.moves.move_none || crate::fighter::moves::is_flying(w, f) {
                continue;
            }
            let (half, rad) = (crate::fighter::body::cap_half(w, f), crate::fighter::body::cap_radius(w, f));
            let b = &w.fighter(f).body;
            if b.x + rad < l || b.x - rad > r || b.y - half > top || b.y + half < bottom {
                continue;
            }
            if extra && !crate::sandbox::crowd::first_geyser_launch(w, f, eruption) {
                continue;
            }
            crate::fighter::moves::net_impulse(w, f, 0.0, GEYSER_LAUNCH, false, true, 0.0, false, 0.0);
            bits |= bit;
        }
        if let Some(s) = sea_own(w) {
            s.launched = bits;
        }
    }
    let inside = |x: Real, y: Real| x >= l && x <= r && y >= bottom && y <= top;
    let ids: Vec<_> = w.actors.items.ids().collect();
    for id in ids {
        let Some(it) = w.actors.items.get_mut(id) else { continue };
        if it.dead || it.held || it.flying || it.mobility.is_some() || it.no_collision == Some(true) {
            continue;
        }
        if inside(it.x, it.y) {
            it.vy = max(it.vy, GEYSER_ITEM_LIFT);
        }
    }
    let ids: Vec<_> = w.actors.projectiles.ids().collect();
    for id in ids {
        let Some(p) = w.actors.projectiles.get_mut(id) else { continue };
        if p.dead || p.attached || !p.moving {
            continue;
        }
        if inside(p.x, p.y) {
            p.vy = max(p.vy, GEYSER_PROJECTILE_LIFT);
        }
    }
}

/// Where the stage sea's tide is in its period this tick (0 at low tide, a half at high tide, to 1), None with no
/// tide, hazards off or before GO: `sea_at`'s clock.
#[allow(clippy::cast_precision_loss)]
fn tide_phase(w: &World) -> Option<Real> {
    let sea = w.data.stage.sea.as_ref()?;
    if !w.setup.allow_hazards || (w.setup.flow && !w.flow.match_started) {
        return None;
    }
    let start = if w.setup.flow { w.flow.match_start_tick } else { 0 };
    let t = (w.flow.tick - start).max(0);
    #[allow(clippy::cast_possible_truncation)]
    let period = (sea.period * f64::from(crate::consts::TICK_HZ) + 0.5) as i32;
    (period >= 2).then(|| t.rem_euclid(period) as Real / period as Real)
}

/// The stage sea's islands' span (sim x, left and right): the floor's box and the solids whose tops stand over the
/// low tide.
fn islands(w: &World) -> Option<(Real, Real)> {
    use crate::math::{max, min, narrow};
    let sea = w.data.stage.sea.as_ref()?;
    let fl = &w.data.stage.floor;
    let floor = std::iter::once((&fl.center, &fl.half_extent));
    let boxes = floor.chain(w.data.stage.solids.iter().flatten().map(|s| (&s.center, &s.half_extent)));
    let mut span: Option<(Real, Real)> = None;
    for (c, h) in boxes {
        if c[2] + h[2] <= sea.low {
            continue;
        }
        let (a, b) = (narrow(-(c[1] + h[1])), narrow(-(c[1] - h[1])));
        span = Some(span.map_or((a, b), |(l, r)| (min(l, a), max(r, b))));
    }
    span
}

/// A stage sea's rip current (the port's own): while the tide falls, a live swimmer not in a hit's pause or launch
/// and colliding, past the islands' outer edges, is swept outward (as Wind's push) by `RIP_PULL`, by its depth and
/// by how fast the tide falls (none at its turns), dying out toward the blast box's side.
// Deviation: the beta has no sea and no current; it is the port's own (a custom map's sea).
fn rip(w: &mut World) {
    use crate::math::{max, min};
    let Some(p) = tide_phase(w).filter(|&p| p > 0.5) else { return };
    let (Some((l, r)), Some(wa)) = (islands(w), water(w)) else { return };
    let q = (p - 0.5) * 2.0;
    let pull = RIP_PULL * 4.0 * q * (1.0 - q);
    if pull <= 0.0 {
        return;
    }
    let (bl, br) = (w.stage.blast.left, w.stage.blast.right);
    let dt = crate::consts::DT;
    for f in crate::world::pawns::match_fighters(w) {
        let fr = w.fighter(f);
        if fr.life.dead > 0.0 || fr.hit.hitpause > 0.0 || fr.hit.launch.is_some() {
            continue;
        }
        if crate::fighter::body::no_collision(w, f) {
            continue;
        }
        let d = submerged(w, f, &wa);
        let x = w.fighter(f).body.x;
        let (dir, room) = if x > r {
            (1.0, br - RIP_SHORE - x)
        } else if x < l {
            (-1.0, x - (bl + RIP_SHORE))
        } else {
            continue;
        };
        let fade = max(0.0, min(room / RIP_FADE, 1.0));
        if d <= 0.0 || fade <= 0.0 {
            continue;
        }
        let ay = crate::fighter::body::actor_y(w, f);
        crate::fighter::moves::sweep_move(w, f, x + dir * pull * d * fade * dt, ay);
    }
}

/// (the port's own) A drifting platform's place (`StageData.platforms[..].drift`, a raft) this tick, as its box's
/// offset from where it is placed (sim x, y; `cx` its placed centre, `top` its placed top): its top `freeboard` over
/// the stage sea's surface (where it is placed with no sea), its centre toward `to` and back over its period from GO,
/// eased at each end. With hazards off it stays where it is placed, on the calm sea.
// Deviation: the beta has no floating platform; the raft is the port's own (a custom map's sea).
#[allow(clippy::cast_precision_loss)]
pub fn drift_offset(w: &World, d: &mvs_data::stage::PlatformDrift, cx: Real, top: Real) -> (Real, Real) {
    use crate::math::{max, min, narrow};
    let dy = sea_at(w, 0.0).map_or(0.0, |wa| wa.level + narrow(d.freeboard) - top);
    let held = !w.setup.allow_hazards || (w.setup.flow && !w.flow.match_started);
    let start = if w.setup.flow { w.flow.match_start_tick } else { 0 };
    let t = if held { 0 } else { (w.flow.tick - start).max(0) };
    #[allow(clippy::cast_possible_truncation)]
    let period = (d.period * f64::from(crate::consts::TICK_HZ) + 0.5) as i32;
    if period < 2 {
        return (0.0, dy);
    }
    let p = t.rem_euclid(period) as Real / period as Real;
    let tri = max(0.0, min(if p < 0.5 { 2.0 * p } else { 2.0 - 2.0 * p }, 1.0));
    let share = tri * tri * (3.0 - 2.0 * tri);
    (share * (-narrow(d.to) - cx), dy)
}

/// A flood's water this tick, None while no flood is on or it is down at the blast box's bottom.
pub fn water(w: &World) -> Option<Water> {
    water_at(w, 0.0).filter(|wa| wa.risen > 0.0)
}

/// How deep `f` is in a flood's water `wa`: 0 with its feet at or over the surface, 1 with its middle under it
/// (clamped), its feet `body.y - cap_half`, its middle `body.y`; 0 inside a stage's whole pond ice
/// (`winter::ice_keeps_dry`).
pub fn submerged(w: &World, f: FighterId, wa: &Water) -> Real {
    if !wa.covers(w.fighter(f).body.x) || crate::world::winter::ice_keeps_dry(w, f) {
        return 0.0;
    }
    let half = crate::fighter::body::cap_half(w, f);
    let feet = w.fighter(f).body.y - half;
    if half <= 0.0 { 0.0 } else { crate::math::max(0.0, crate::math::min((wa.level - feet) / half, 1.0)) }
}

/// The share of `f`'s capsule under a flood's surface `wa` (0 to 1, feet to top): the lift's and the stroke's depth.
pub fn immersed(w: &World, f: FighterId, wa: &Water) -> Real {
    if !wa.covers(w.fighter(f).body.x) || crate::world::winter::ice_keeps_dry(w, f) {
        return 0.0;
    }
    let half = crate::fighter::body::cap_half(w, f);
    let feet = w.fighter(f).body.y - half;
    if half <= 0.0 { 0.0 } else { crate::math::max(0.0, crate::math::min((wa.level - feet) / (2.0 * half), 1.0)) }
}

/// How deep `f` is in a flood's water now (`submerged`), 0 with no flood on and for a dead fighter.
pub fn water_depth(w: &World, f: FighterId) -> Real {
    match water(w) {
        Some(wa) if w.fighter(f).life.dead <= 0.0 => submerged(w, f, &wa),
        _ => 0.0,
    }
}

/// Flood's share of `f`'s top speed (`fighter::max_walk`, the dash's push): 1 out of the water, down to
/// `WATER_SPEED` at full depth.
pub fn water_speed(w: &World, f: FighterId) -> Real {
    let d = water_depth(w, f);
    if d <= 0.0 { 1.0 } else { 1.0 - (1.0 - WATER_SPEED) * d }
}

/// Flood's cap on `f`'s fall (`moves::cap_fall`): its terminal speed `t`, down to `WATER_FALL` at full depth.
pub fn water_terminal(w: &World, f: FighterId, t: Real) -> Real {
    let d = water_depth(w, f);
    if d <= 0.0 { t } else { t + (crate::math::min(t, WATER_FALL) - t) * d }
}

/// Flood's drag on a launch (`launch::phys_knockback`): the share of the velocity kept over a substep of `h` seconds,
/// 1 out of the water.
pub fn water_knock_keep(w: &World, f: FighterId, h: Real) -> Real {
    let d = water_depth(w, f);
    if d <= 0.0 { 1.0 } else { 1.0 - crate::math::min(WATER_KNOCK_DRAG * d * h, 1.0) }
}

/// Whether `f` swims: off the ground in a flood's water, where a jump is a stroke and any number of them may be made
/// (`moves::try_jump`).
pub fn swimming(w: &World, f: FighterId) -> bool {
    !crate::fighter::grounded(w, f) && water_depth(w, f) > 0.0
}

/// Flood's share of an air jump's speed (`moves::do_jump`): `WATER_STROKE` for a stroke, `WATER_DEEP` or deeper,
/// else 1.
pub fn stroke_share(w: &World, f: FighterId, air: bool) -> Real {
    let deep = water(w).is_some_and(|wa| w.fighter(f).life.dead <= 0.0 && immersed(w, f, &wa) >= WATER_DEEP);
    if air && !crate::fighter::grounded(w, f) && deep { WATER_STROKE } else { 1.0 }
}

/// A swim stroke's sound on `f`, behind `moves::try_jump`'s jump in the water (a leap out of it has the splash).
pub fn stroke(w: &mut World, f: FighterId) {
    if stroke_share(w, f, true) < 1.0 {
        let b = &w.fighter(f).body;
        let (x, y) = (b.x, b.y);
        water_sound(w, f, crate::name!("sfx_cha_c018_bubblegun_bubble_small_death"), x, y);
    }
}

/// `ev` posted on `f` at (`x`, `y`).
fn water_sound(w: &mut World, f: FighterId, ev: crate::names::Name, x: Real, y: Real) {
    let fighter = w.fighter(f).id;
    w.events.push(crate::Event::Sound { fighter, ev, x: Some(x), y: Some(y), hit: None, pooled: false, key: None });
}

/// Flood's water on each live player and projectile, behind the tick's moves: a fighter crossing the surface splashes
/// (its feet in or out; out, its spent air jumps come back); off the ground and not in a hit's pause, flying or held,
/// the water drags its rise and fall (a launch's is the knockback's, `water_knock_keep`) and lifts it toward
/// `WATER_RISE` unless it dives. Its top speed and fall are the movement's (`water_speed`, `water_terminal`). A
/// projectile under the surface slows and fizzles.
fn flood(w: &mut World) {
    let fs = crate::world::pawns::match_fighters_list(w);
    flood_on(w, &fs);
    crate::world::pawns::put_fighters(w, fs);
}

/// [`flood`] on the fighters `fs`.
fn flood_on(w: &mut World, fs: &[FighterId]) {
    use crate::math::min;
    let Some(wa) = water(w) else {
        for &f in fs {
            w.fighter_mut(f).body.wet = false;
        }
        return;
    };
    let dt = crate::consts::DT;
    for &f in fs {
        if w.fighter(f).life.dead > 0.0 {
            w.fighter_mut(f).body.wet = false;
            continue;
        }
        let d = submerged(w, f, &wa);
        let fr = w.fighter(f);
        let (x, vy, wet) = (fr.body.x, fr.body.vy, fr.body.wet);
        if (d > 0.0) != wet {
            let ev = if wet {
                let j = &mut w.fighter_mut(f).jump;
                j.jumps = j.jumps.min(1); // the air jumps back
                crate::name!("sfx_map_batcave_batmobile_splash_start")
            } else if vy <= -WATER_SPLASH_FAST {
                crate::name!("sfx_map_batcave_batmobile_splash")
            } else {
                crate::name!("sfx_map_batcave_batmobile_splash_start")
            };
            w.fighter_mut(f).body.wet = d > 0.0;
            water_sound(w, f, ev, x, wa.level);
        }
        let fr = w.fighter(f);
        let held = fr.hit.hitpause > 0.0 || fr.moves.move_none || crate::fighter::moves::is_flying(w, f);
        if d <= 0.0 || held || crate::fighter::grounded(w, f) || crate::fighter::body::no_collision(w, f) {
            continue;
        }
        if fr.fast_fall.fast_falling {
            // The water's dive is its own: a fast fall ends in it (`moves::fast_fall_stacks` blocks a new one).
            w.fighter_mut(f).fast_fall.fast_falling = false;
            crate::fighter::moves::fast_fall_end(w, f);
            crate::fighter::moves::set_terminal(w, f, true, 0.0, false);
        }
        let fr = w.fighter(f);
        let kb = fr.hit.kb_mode;
        let dive = fr.controls.inp.y < WATER_DIVE;
        let g = crate::consts::GRAVITY_Z * crate::fighter::moves::gravity_scale(w, f);
        let mut vy = if kb { vy } else { vy * (1.0 - min(WATER_DRAG * d * dt, 1.0)) };
        if !dive && g > 0.0 {
            let up = g * WATER_LIFT * immersed(w, f, &wa) * dt;
            vy = if vy >= WATER_RISE { vy + min(up, g * dt) } else { min(vy + up, WATER_RISE) };
        }
        w.fighter_mut(f).body.vy = vy;
    }
    projectiles_in_water(w, &wa);
}

/// Flood on the projectiles: each live one moving free under the surface `level` slows by `WATER_PROJECTILE_DRAG`,
/// and one with a lifetime of its own running ends `WATER_FIZZLE_TICKS` after it went in at the latest.
fn projectiles_in_water(w: &mut World, wa: &Water) {
    let keep = 1.0 - crate::math::min(WATER_PROJECTILE_DRAG * crate::consts::DT, 1.0);
    let ids: Vec<_> = w.actors.projectiles.ids().collect();
    for id in ids {
        let Some(p) = w.actors.projectiles.get_mut(id) else { continue };
        if p.dead || p.attached || !p.moving || p.y >= wa.level || !wa.covers(p.x) {
            continue;
        }
        p.vx *= keep;
        p.vy *= keep;
        let paused = p.lifetime_pause.as_ref().is_some_and(|x| x.count > 0);
        if p.life_ticks > 0 && !paused {
            p.life_ticks = p.life_ticks.min(p.age + WATER_FIZZLE_TICKS);
        }
    }
}

/// Rising Lava's touch: each live player whose feet are under the surface, not in a hit's pause or launch and not
/// already rising out of it, takes
/// `LAVA_DAMAGE` and a launch straight up. The lava at rest on the blast box's bottom touches no one.
fn lava(w: &mut World) {
    let Some(level) = lava_level(w).filter(|&l| l > w.stage.blast.bottom) else { return };
    for f in crate::world::pawns::match_fighters(w) {
        let fr = w.fighter(f);
        let held = fr.hit.hitpause > 0.0 || fr.hit.launch.is_some();
        if fr.life.dead > 0.0 || held || fr.body.vy > 0.0 || fr.body.y - crate::fighter::body::cap_half(w, f) >= level {
            continue;
        }
        bounce(w, f);
    }
}

/// The lava's bounce: a level hit of `LAVA_DAMAGE` launching `f` straight up, dealt by itself (no one's knockout).
fn bounce(w: &mut World, f: FighterId) {
    rule_hit(
        w,
        f,
        crate::name!("Chaos_LavaFloor"),
        [LAVA_DAMAGE, LAVA_KNOCK_BACK, LAVA_SCALING],
        crate::fighter::moves::V2 { x: 0.0, y: 1.0 },
        crate::name!("sfx_shared_combat_firewall_ignite"),
    );
}

/// An external stage's or mutator's effects must leave intangible and clock-stopped fighters alone.
pub(crate) fn can_apply_effect(w: &World, f: FighterId) -> bool {
    let pawn = w.fighter(f);
    if pawn.life.dead != 0.0
        || pawn.hit.hitpause > 0.0
        || pawn.moves.move_none
        || crate::fighter::body::no_collision(w, f)
    {
        return false;
    }
    #[cfg(feature = "custom-fighters")]
    if crate::package::script::clocks::held(w, f) {
        return false;
    }
    true
}

/// A rule's level hit on `f` named `rule`, dealt by itself (no one's knockout): [damage, base knockback, its
/// scaling] launching it along `dir`, with `sound` posted on it. The hit's pain line is the sound's, which the game's
/// side plays each time (it needs no chance): the hit event carries none.
pub(crate) fn rule_hit(
    w: &mut World,
    f: FighterId,
    rule: crate::names::Name,
    hit: [Real; 3],
    dir: crate::fighter::moves::V2,
    sound: crate::names::Name,
) {
    use crate::combat::HitPacket;
    use crate::combat::packet::DataEnum;
    use crate::fighter::moves::V2;
    let p = HitPacket {
        damage: Some(hit[0]),
        base_knock_back: Some(hit[1]),
        knock_back_scaling: Some(hit[2]),
        hit_reaction: Some(DataEnum::Value(2)),
        hit_pause_time: Some(0.1),
        hit_stun_mult: Some(0.5),
        ignore_facing: Some(true),
        attack_id: Some(0),
        play_on_hit_effects: Some(true),
        additive_kb_mode: Some(DataEnum::Value(0)),
        kb_scaling_starting_dmg: Some(0.0),
        armor_pierce: Some(true),
        kbi_multiplier: Some(1.0),
        ..HitPacket::default()
    };
    let b = &w.fighter(f).body;
    let at = V2 { x: b.x, y: b.y };
    let dealer = crate::actors::ActorRef::Fighter(f);
    crate::combat::hits::apply_level_hit(w, dealer, rule, f, &p, at, dir, &[]);
    let fighter = w.fighter(f).id;
    if let Some(crate::Event::Hit { pain_damage, .. }) =
        w.events.iter_mut().rev().find(|e| matches!(e, crate::Event::Hit { victim, .. } if *victim == fighter))
    {
        *pain_damage = 0.0;
    }
    w.events.push(crate::Event::Sound {
        fighter,
        ev: sound,
        x: Some(at.x),
        y: Some(at.y),
        hit: None,
        pooled: false,
        key: None,
    });
}

/// Ghosts on `f` this tick: hidden but while it attacks, is in hitstun, or flashes.
pub fn ghost_hidden(w: &World, f: FighterId) -> bool {
    on(w, Rule::Ghosts)
        && !crate::fighter::is_attacking(w, f)
        && !crate::fighter::in_hitstun(w, f)
        && w.flow.tick.rem_euclid(GHOST_BEAT) >= GHOST_FLASH
}

/// Blackout's dark `part` of a tick after this one (the view's, between two ticks: `alpha - 1`): 0 to 1 over
/// `BLACKOUT_FADE` ticks from the rule's start, back to 0 over the last `BLACKOUT_FADE` of its window; None while it
/// is off or not yet in. Off the match's tick alone, so a rollback or a replay's seek draws the same.
#[allow(clippy::cast_precision_loss)]
pub fn blackout_at(w: &World, part: Real) -> Option<Real> {
    use crate::math::{max, min};
    let (t, len, _) = clock(w, Rule::Blackout.key(), None)?;
    let t = t as Real + part;
    let fade = BLACKOUT_FADE as Real;
    let end = len.map_or(Real::MAX, |len| (len as Real - t) / fade);
    if t <= 0.0 || end <= 0.0 {
        return None;
    }
    Some(max(min(min(t / fade, end), 1.0), 0.0))
}

/// `ownRulesLatent`: the rules' tick, behind the wheel's in the world's latent pass: Wind's gusts, Black Hole's pull
/// and core, Rising Lava's touch, a stage sea's geysers and rip current, a stage's winter hazards, then Flood's water.
pub fn own_rules_latent(w: &mut World) {
    if w.flow.match_over || (w.setup.flow && !w.flow.match_started) {
        return;
    }
    gusts(w);
    hole(w);
    lava(w);
    geysers(w);
    rip(w);
    crate::world::winter::tick(w);
    flood(w);
}

#[test]
fn geyser_launches_each_sandbox_bot_once_even_when_the_lineup_changes() {
    use crate::sandbox::{self, Behavior, Formation, Spawn, crowd};
    use crate::setup::{MatchPlayer, MatchSetup, TeamStyle};

    let path = mvs_store::dev_store_dir();
    let Ok(store) = mvs_store::Store::open(&path) else {
        eprintln!("no store at {}: skipped", path.display());
        return;
    };
    let mut data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
    data.stage.sea = Some(mvs_data::stage::StageSea {
        low: 0.0,
        high: 0.0,
        period: 0.0,
        style: "tropical".into(),
        across: None,
        vents: vec![0.0],
    });
    let players = vec![MatchPlayer { character: Some("shaggy".into()), ..Default::default() }; 4];
    let setup = MatchSetup { players, team_style: TeamStyle::TwoVsTwo, allow_hazards: true, ..Default::default() };
    let mut w = World::new(data.into(), 7, &setup).unwrap();
    w.stage_run.get_or_insert_default();
    sea_create(&mut w);
    sandbox::enable(&mut w);
    let wave = Spawn {
        formation: Formation::Stack,
        position: Some([0.0, 250.0]),
        behavior: Behavior::Idle,
        count: sandbox::BATCH_LIMIT,
        ..Spawn::default()
    };
    crowd::spawn(&mut w, &wave).unwrap();
    crowd::spawn(&mut w, &wave).unwrap();
    let bots = crowd::extras(&w);
    assert_eq!(bots.len() + w.players.len(), sandbox::MAX_TARGETS);
    w.fighter_mut(bots[0]).body.x = 500.0;
    for tick in GEYSER_FIRST..GEYSER_FIRST + GEYSER_WINDOW {
        w.flow.tick = tick;
        if column(&w).is_some() {
            break;
        }
    }
    geysers(&mut w);
    for &f in &bots[1..] {
        assert!(w.fighter_mut(f).moves.net.take().is_some_and(|impulse| impulse.vy > 0.0));
    }
    // A survivor moves into the missed slot. Only the newly added last bot should launch.
    crowd::remove(&mut w, bots[0]).unwrap();
    crowd::spawn(&mut w, &Spawn { count: 1, ..wave }).unwrap();
    w.flow.tick += 1;
    geysers(&mut w);
    assert!(bots[1..].iter().all(|&f| w.fighter(f).moves.net.is_none()));
    let last = *crowd::extras(&w).last().unwrap();
    assert!(w.fighter(last).moves.net.is_some());
}
