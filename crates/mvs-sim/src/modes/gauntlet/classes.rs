//! The Gauntlet's own buff classes (`Buff_Gauntlet*_C`): class defaults built in code, in the shape of the build's
//! buff data, so the buffs' own passes read them as they read a data class (the dealt and taken damage passes, the
//! speed, charge, size, movement and ability folds). None is in the build. A class with no hook is a
//! `BuffClass::Data`; a class with a condition or a signal of its own (Bully, Finisher, Spec Ops, Back Off, Chain
//! Lightning, Burning Combo, Grappler, Overclock) has a registered `BuffClass::Gauntlet*` and its hooks here. The
//! enemy tiers are registered with an empty actor side, so that a spawned actor takes their copy
//! (`combat::elem::spawn_actor_buff`). `fighter::common::buff_def` finds them all in a Gauntlet World ([`def`]).
//!
//! A card's levels are stacks of its one class (`combat::perks::give_perk_stack`), as the build's Small perks climb.

use std::sync::LazyLock;

use crate::Real;
use crate::actors::ActorRef;
use crate::combat::{BuffClass, BuffRef, HitPacket};
use crate::fighter::FighterId;
use crate::name;
use crate::names::Name;
use crate::registry::entries::{ActorBuffHooks, BuffEntry, BuffHooks};
use crate::registry::signals::{BuffSignal, BuffSignalArg};
use crate::registry::{Registry, RegistryError};
use crate::world::World;
use mvs_data::value::{Props, Value};

/// An enemy tier: the class every enemy of a wave carries (`director::Row::tier`), its dealt damage multiplier in
/// its class defaults, so the copy a spawned actor takes (GiveBuffToSpawnedActors, `combat::elem::grant_spawned_buffs`)
/// deals as the enemy does. Its taken damage stays x1.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Tier {
    pub class: Name,
    pub dealt: f64,
}

/// The tiers the curve uses, one class per dealt multiplier.
// Unverified: the multipliers are set by eye.
pub const TIERS: [Tier; 7] = [
    Tier { class: name!("Buff_GauntletEnemyTier60_C"), dealt: 0.6 },
    Tier { class: name!("Buff_GauntletEnemyTier70_C"), dealt: 0.7 },
    Tier { class: name!("Buff_GauntletEnemyTier80_C"), dealt: 0.8 },
    Tier { class: name!("Buff_GauntletEnemyTier90_C"), dealt: 0.9 },
    Tier { class: name!("Buff_GauntletEnemyTier100_C"), dealt: 1.0 },
    Tier { class: name!("Buff_GauntletEnemyTier110_C"), dealt: 1.1 },
    Tier { class: name!("Buff_GauntletEnemyTier120_C"), dealt: 1.2 },
];
// Unverified: the cards' values below (per stack, a level's stack) are set by eye.
/// Thick Skin (card 18): taken damage x0.94 a stack.
pub const THICK_SKIN: Name = name!("Buff_GauntletThickSkin_C");
/// Fleet Foot (card 28): run speed x1.05 a stack (added).
pub const FLEET_FOOT: Name = name!("Buff_GauntletFleetFoot_C");
/// Quick Draw (card 33): ability cooldowns x0.9 a stack (added).
pub const QUICK_DRAW: Name = name!("Buff_GauntletQuickDraw_C");
/// Bully (card 10): damage x1.1 / 1.2 / 1.3 on the enemy with the most damage (a tie refuses).
pub const BULLY: Name = name!("Buff_GauntletBully_C");
/// Combo Starter (card 15): hitstun x1.1 / 1.2 / 1.3.
pub const COMBO_STARTER: Name = name!("Buff_GauntletComboStarter_C");
/// Finisher (card 16): knockback x1.15 / 1.25 / 1.35 on an enemy at [`FINISHER_AT`] damage or more.
pub const FINISHER: Name = name!("Buff_GauntletFinisher_C");
/// Spec Ops (card 17): damage x1.15 / 1.25 / 1.35 while an ability slot's attack is on.
pub const SPEC_OPS: Name = name!("Buff_GauntletSpecOps_C");
/// Back Off (card 20): a hit taken deals [`BACK_OFF_DAMAGE`] back to its dealer.
pub const BACK_OFF: Name = name!("Buff_GauntletBackOff_C");
/// Feather Fall (card 30): falling acceleration x0.9 / 0.8 / 0.7.
pub const FEATHER_FALL: Name = name!("Buff_GauntletFeatherFall_C");
/// Ability Frenzy (card 34): cooldowns x0.1 for [`FRENZY_SECONDS`] after a ring-out.
pub const ABILITY_FRENZY: Name = name!("Buff_GauntletAbilityFrenzy_C");
/// Quick Charge (card 39): charge rate x1.25 / 1.5 / 1.75.
pub const QUICK_CHARGE: Name = name!("Buff_GauntletQuickCharge_C");
/// Chain Lightning (card 46): every [`CHAIN_EVERY`]rd juggle hit, [`CHAIN_STACKS`] Electric stacks on 1 / 2 / 3
/// other enemies within [`CHAIN_RADIUS`] of the victim.
pub const CHAIN_LIGHTNING: Name = name!("Buff_GauntletChainLightning_C");
/// Burning Combo (card 47): the 5th / 4th / 3rd juggle hit sets the victim on fire (Buff_Fire).
pub const BURNING_COMBO: Name = name!("Buff_GauntletBurningCombo_C");
/// Momentum (card 52), one class per level: damage +3 / 4 / 5 % a stack, a stack per ring-out, up to 5, for
/// [`MOMENTUM_SECONDS`] after the last.
pub const MOMENTUM: [Name; 3] =
    [name!("Buff_GauntletMomentum1_C"), name!("Buff_GauntletMomentum2_C"), name!("Buff_GauntletMomentum3_C")];
/// Giant Growth (card 62): size x1.1 a stack, a stack per [`GROWTH_EVERY`] ring-outs, up to 3.
pub const GIANT_GROWTH: Name = name!("Buff_GauntletGiantGrowth_C");
/// Grappler (card 68): damage x1.15 / 1.25 / 1.35 on an enemy the player holds.
pub const GRAPPLER: Name = name!("Buff_GauntletGrappler_C");
/// Summoner (card 69), on the player's minions: dealt x1.1 / 1.2 / 1.3, taken x0.9 / 0.8 / 0.7 (a stack a level).
pub const SUMMONER: Name = name!("Buff_GauntletSummoner_C");
/// Glass Cannon (cursed X1): dealt and taken x1.35.
pub const GLASS_CANNON: Name = name!("Buff_GauntletGlassCannon_C");
/// Featherweight Pact (cursed X2): knockback dealt x1.3 (the player's lighter body is `Seams::knockback`).
pub const FEATHERWEIGHT_PACT: Name = name!("Buff_GauntletFeatherweightPact_C");
/// Blood Price (cursed X3): dealt x1.25 (its halved heals are `apply::heal_mult`).
pub const BLOOD_PRICE: Name = name!("Buff_GauntletBloodPrice_C");
/// Miniature Me (cursed X5), beside the build's Miniature: run speed x1.15, air control x1.3.
pub const MINIATURE_ME: Name = name!("Buff_GauntletMiniatureMe_C");
/// Overclock (cursed X6): cooldowns x0.5, and an ability slot's attack costs [`OVERCLOCK_COST`] damage at its start.
pub const OVERCLOCK: Name = name!("Buff_GauntletOverclock_C");

/// Finisher's damage floor on its victim.
pub const FINISHER_AT: Real = 100.0;
/// Back Off's damage back by level (stacks).
pub const BACK_OFF_DAMAGE: [Real; 4] = [0.0, 3.0, 5.0, 8.0];
/// Ability Frenzy's and Momentum's life (seconds).
pub const FRENZY_SECONDS: Real = 6.0;
pub const MOMENTUM_SECONDS: Real = 6.0;
/// Chain Lightning's period in a juggle, its reach, and the Electric stacks it gives.
pub const CHAIN_EVERY: i32 = 3;
pub const CHAIN_RADIUS: Real = 500.0;
pub const CHAIN_STACKS: i32 = 2;
/// The ring-outs a Giant Growth stack takes.
pub const GROWTH_EVERY: i32 = 5;
/// Overclock's cost of an ability slot's attack.
pub const OVERCLOCK_COST: Real = 3.0;

/// The build's classes the hooks give.
const ELECTRIC: Name = name!("Buff_Damage_Electric_C");
const FIRE: Name = name!("Buff_Fire_C");

/// The BuffModType values as the sim reads a number (`combat::buffs::mod_type`): 1 multiply, 2 add.
const MULTIPLY: f64 = 1.0;
const ADD: f64 = 2.0;

fn obj(kv: &[(&str, Value)]) -> Value {
    Value::Obj(kv.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect())
}

fn num(n: f64) -> Value {
    Value::Num(n)
}

/// A damage mod struct (`DealtDamageMods`, `TakenDamageMods`): damage `x` of type `t`, the rest untouched.
pub fn damage_mods(x: f64, t: f64) -> Value {
    mods("DamageMod", x, t)
}

/// A damage mod struct with field `k` (DamageMod, KnockBackMod, HitStunMod ...) at `x` of type `t`.
fn mods(k: &str, x: f64, t: f64) -> Value {
    obj(&[(k, num(x)), (&format!("{k}Type"), num(t))])
}

/// The life every class shares: no life timer of its own (a card lasts the run), stacks up to `max`.
fn base(max: f64) -> Vec<(&'static str, Value)> {
    vec![
        ("BuffDuration", num(0.0)),
        ("CurrentStackAmount", num(1.0)),
        ("SpawnedStackCount", num(1.0)),
        ("MaxStacks", num(max)),
        ("CanStack", Value::Bool(max > 1.0)),
    ]
}

/// A class whose life a ring-out restarts ([`base`] with CanRefresh and AlwaysRefresh).
fn timed(max: f64) -> Vec<(&'static str, Value)> {
    let mut v = base(max);
    v.push(("CanRefresh", Value::Bool(true)));
    v.push(("AlwaysRefresh", Value::Bool(true)));
    v
}

fn class(mut kv: Vec<(&'static str, Value)>, rest: Vec<(&'static str, Value)>) -> Props {
    kv.extend(rest);
    kv.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()
}

/// A class of `max` stacks whose dealt mod `k` is `at1` at one stack and `per` more a stack.
fn dealt_stacked(max: f64, k: &str, at1: f64, per: f64) -> Props {
    class(
        base(max),
        vec![("DealtDamageMods", mods(k, at1 - per, MULTIPLY)), ("DealtDamageModPerStack", mods(k, per, ADD))],
    )
}

fn key_of(n: Name) -> &'static str {
    crate::names::code_str(n).expect("a name literal")
}

static CLASSES: LazyLock<Vec<(&'static str, Props)>> = LazyLock::new(|| {
    let tiers = TIERS.iter().map(|t| {
        let mut kv = base(1.0);
        kv.push(("GiveBuffToSpawnedActors", Value::Bool(true)));
        (key_of(t.class), class(kv, vec![("DealtDamageMods", damage_mods(t.dealt, MULTIPLY))]))
    });
    let mut v: Vec<(&'static str, Props)> = tiers.collect();
    let ability = |x: f64| ("AbilityMods", obj(&[("AbilityCooldownMultiplier", num(x))]));
    let size = |x: f64| obj(&[("MultSizeMod", obj(&[("X", num(x)), ("Y", num(x)), ("Z", num(x))]))]);
    v.extend([
        (
            key_of(THICK_SKIN),
            class(
                base(3.0),
                vec![
                    ("TakenDamageMods", damage_mods(1.0, MULTIPLY)),
                    ("TakenDamageModPerStack", damage_mods(-0.06, ADD)),
                ],
            ),
        ),
        (
            key_of(FLEET_FOOT),
            class(
                base(3.0),
                vec![
                    ("SpeedMod", num(1.0)),
                    ("SpeedModType", num(MULTIPLY)),
                    ("SpeedModPerStack", num(0.05)),
                    ("SpeedModPerStackType", num(ADD)),
                ],
            ),
        ),
        (
            key_of(QUICK_DRAW),
            class(
                base(3.0),
                vec![ability(1.0), ("AbilityModsPerStack", obj(&[("AbilityCooldownMultiplier", num(-0.1))]))],
            ),
        ),
        (key_of(BULLY), dealt_stacked(3.0, "DamageMod", 1.1, 0.1)),
        (key_of(COMBO_STARTER), dealt_stacked(3.0, "HitStunMod", 1.1, 0.1)),
        (key_of(FINISHER), dealt_stacked(3.0, "KnockBackMod", 1.15, 0.1)),
        (key_of(SPEC_OPS), dealt_stacked(3.0, "DamageMod", 1.15, 0.1)),
        (key_of(GRAPPLER), dealt_stacked(3.0, "DamageMod", 1.15, 0.1)),
        (key_of(BACK_OFF), class(base(3.0), vec![])),
        (key_of(CHAIN_LIGHTNING), class(base(3.0), vec![])),
        (key_of(BURNING_COMBO), class(base(3.0), vec![])),
        (
            key_of(FEATHER_FALL),
            class(
                base(3.0),
                vec![
                    ("MiscMovementMods", obj(&[("MultFallingAcceleration", num(1.0))])),
                    ("MiscMovementModsPerStack", obj(&[("MultFallingAcceleration", num(-0.1))])),
                ],
            ),
        ),
        (key_of(ABILITY_FRENZY), class(timed(1.0), vec![ability(0.1)])),
        (
            key_of(QUICK_CHARGE),
            class(
                base(3.0),
                vec![
                    ("ChargeMod", num(1.0)),
                    ("ChargeModType", num(MULTIPLY)),
                    ("ChargeModPerStack", num(0.25)),
                    ("ChargeModPerStackType", num(ADD)),
                ],
            ),
        ),
        (key_of(GIANT_GROWTH), class(base(3.0), vec![("SizeMods", size(1.0)), ("SizeModsPerStack", size(0.1))])),
        (
            key_of(SUMMONER),
            class(
                base(3.0),
                vec![
                    ("DealtDamageMods", damage_mods(1.0, MULTIPLY)),
                    ("DealtDamageModPerStack", damage_mods(0.1, ADD)),
                    ("TakenDamageMods", damage_mods(1.0, MULTIPLY)),
                    ("TakenDamageModPerStack", damage_mods(-0.1, ADD)),
                ],
            ),
        ),
        (
            key_of(GLASS_CANNON),
            class(
                base(1.0),
                vec![
                    ("DealtDamageMods", damage_mods(1.35, MULTIPLY)),
                    ("TakenDamageMods", damage_mods(1.35, MULTIPLY)),
                ],
            ),
        ),
        (key_of(FEATHERWEIGHT_PACT), class(base(1.0), vec![("DealtDamageMods", mods("KnockBackMod", 1.3, MULTIPLY))])),
        (key_of(BLOOD_PRICE), class(base(1.0), vec![("DealtDamageMods", damage_mods(1.25, MULTIPLY))])),
        (
            key_of(MINIATURE_ME),
            class(
                base(1.0),
                vec![
                    ("SpeedMod", num(1.15)),
                    ("SpeedModType", num(MULTIPLY)),
                    ("MiscMovementMods", obj(&[("MultAirControlMod", num(1.3))])),
                ],
            ),
        ),
        (key_of(OVERCLOCK), class(base(1.0), vec![ability(0.5)])),
    ]);
    for (m, per) in MOMENTUM.iter().zip([0.03, 0.04, 0.05]) {
        let p = class(
            timed(5.0),
            vec![("DealtDamageMods", damage_mods(1.0, MULTIPLY)), ("DealtDamageModPerStack", damage_mods(per, ADD))],
        );
        v.push((key_of(*m), p));
    }
    v
});

/// The enemy tiers' entries (no hook, and an actor side so that an enemy's projectiles and thrown items take the
/// tier: GiveBuffToSpawnedActors), and the hooked card classes'.
pub fn register(r: &mut Registry) -> Result<(), RegistryError> {
    for t in TIERS {
        let entry = BuffEntry::new(BuffClass::Data(t.class), BuffHooks::default());
        r.buffs.enter(key_of(t.class), BuffEntry { actor: Some(ActorBuffHooks::default()), ..entry })?;
    }
    type Dealt = fn(&mut World, ActorRef, FighterId, FighterId, &HitPacket, BuffRef, bool) -> bool;
    type On = fn(&mut World, FighterId, BuffRef, BuffSignal, &BuffSignalArg) -> bool;
    let dealt = |c: Dealt| BuffHooks { dealt_cond: Some(c), ..BuffHooks::default() };
    let on = |c: On| BuffHooks { on: Some(c), ..BuffHooks::default() };
    let hooked: [(BuffClass, BuffHooks); 8] = [
        (BuffClass::GauntletBully, dealt(bully)),
        (BuffClass::GauntletFinisher, dealt(finisher)),
        (BuffClass::GauntletSpecOps, dealt(spec_ops)),
        (BuffClass::GauntletGrappler, dealt(grappler)),
        (BuffClass::GauntletBackOff, on(back_off)),
        (BuffClass::GauntletChainLightning, on(chain_lightning)),
        (BuffClass::GauntletBurningCombo, on(burning_combo)),
        (BuffClass::GauntletOverclock, on(overclock)),
    ];
    for (c, hooks) in hooked {
        let key = c.registered_name().expect("a registered class");
        r.buffs.enter(key, BuffEntry::new(c, hooks))?;
    }
    Ok(())
}

/// The class defaults of the Gauntlet's own class `cls` (a class name), or None for another class.
pub fn def(cls: &str) -> Option<&'static Props> {
    if !cls.starts_with("Buff_Gauntlet") {
        return None;
    }
    CLASSES.iter().find(|(k, _)| *k == cls).map(|(_, p)| p)
}

/// Every own class's name (the tests' sweep).
pub fn all() -> impl Iterator<Item = &'static str> {
    CLASSES.iter().map(|(k, _)| *k)
}

// ---- the hooks

/// The buff's stacks now (0 once it left its list).
fn stacks_of(w: &World, b: BuffRef) -> i32 {
    crate::combat::buffs::buff(w, b).map_or(0, |x| crate::math::to_int32(x.stacks))
}

/// The run's enemies in the match (none outside a run).
fn enemies(w: &World) -> &[FighterId] {
    w.gauntlet.as_deref().map_or(&[], |r| r.enemies.as_slice())
}

/// A class's own BuffDuration (0: none).
fn duration_of(w: &World, f: FighterId, cls: Name) -> Real {
    crate::fighter::common::buff_def(w, ActorRef::Fighter(f), cls)
        .and_then(|p| p.get("BuffDuration"))
        .and_then(Value::as_f64)
        .map_or(0.0, crate::math::narrow)
}

/// Bully's condition: the victim, an enemy of the run, has more damage than every other enemy.
fn bully(w: &mut World, v: ActorRef, _o: FighterId, _dl: FighterId, _h: &HitPacket, _b: BuffRef, _hb: bool) -> bool {
    let ActorRef::Fighter(v) = v else { return false };
    let es = enemies(w);
    let top = w.fighter(v).stats.damage;
    es.contains(&v) && !es.iter().any(|&o| o != v && w.fighter(o).stats.damage >= top)
}

/// Finisher's condition: the victim at [`FINISHER_AT`] damage or more.
fn finisher(w: &mut World, v: ActorRef, _o: FighterId, _dl: FighterId, _h: &HitPacket, _b: BuffRef, _hb: bool) -> bool {
    matches!(v, ActorRef::Fighter(v) if w.fighter(v).stats.damage >= FINISHER_AT)
}

/// Spec Ops' condition: the owner's attack is an ability slot's (`Abilities::attack_slot`).
// Unverified: the attack slot is read as the hit's; a projectile's hit after its move ended reads the move on now.
fn spec_ops(w: &mut World, _v: ActorRef, o: FighterId, _dl: FighterId, _h: &HitPacket, _b: BuffRef, _hb: bool) -> bool {
    w.fighter(o).abilities.attack_slot >= 0
}

/// Grappler's condition: the victim held by the owner.
fn grappler(w: &mut World, v: ActorRef, o: FighterId, _dl: FighterId, _h: &HitPacket, _b: BuffRef, _hb: bool) -> bool {
    matches!(v, ActorRef::Fighter(v) if w.fighter(v).holds.hold.as_ref().is_some_and(|h| h.by == o))
}

/// Back Off: a hit by an enemy deals its level's damage back to the dealer.
fn back_off(w: &mut World, f: FighterId, b: BuffRef, s: BuffSignal, a: &BuffSignalArg) -> bool {
    if s != BuffSignal::HitByEnemy {
        return false;
    }
    let Some(d) = a.dealer.filter(|&d| d != f) else { return false };
    let amount = BACK_OFF_DAMAGE[usize::try_from(stacks_of(w, b).clamp(0, 3)).unwrap_or(0)];
    crate::combat::hit::apply_direct_damage(w, d, amount, Some(f));
    false
}

/// The owner's juggle count now (`Attackers::juggle_count`).
// Unverified: HitEnemy is taken to come after the hit's juggle check, so the count holds the hit's own.
fn juggle(w: &World, f: FighterId) -> i32 {
    w.fighter(f).attackers.juggle_count
}

/// Chain Lightning: every [`CHAIN_EVERY`]rd hit of a juggle, [`CHAIN_STACKS`] Electric stacks on the nearest other
/// enemies within [`CHAIN_RADIUS`] of the victim, one a level.
fn chain_lightning(w: &mut World, f: FighterId, b: BuffRef, s: BuffSignal, a: &BuffSignalArg) -> bool {
    let Some(v) = a.victim.filter(|_| s == BuffSignal::HitEnemy) else { return false };
    let n = juggle(w, f);
    if n <= 0 || n % CHAIN_EVERY != 0 {
        return false;
    }
    let reach = usize::try_from(stacks_of(w, b)).unwrap_or(0);
    let (vx, vy) = (w.fighter(v).body.x, w.fighter(v).body.y);
    let mut near: Vec<(Real, FighterId)> = enemies(w)
        .iter()
        .filter(|&&e| e != v)
        .map(|&e| {
            let (dx, dy) = (w.fighter(e).body.x - vx, w.fighter(e).body.y - vy);
            (dx * dx + dy * dy, e)
        })
        .filter(|&(d2, _)| d2 <= CHAIN_RADIUS * CHAIN_RADIUS)
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0)); // (stable: a tie keeps the spawn order)
    for &(_, e) in near.iter().take(reach) {
        let dur = duration_of(w, e, ELECTRIC);
        crate::combat::buffs::spawn_buff(w, e, ELECTRIC, dur, Some(CHAIN_STACKS), Some(f), false, Some(f));
    }
    false
}

/// Burning Combo: the 5th / 4th / 3rd hit of a juggle (by level) sets the victim on fire.
fn burning_combo(w: &mut World, f: FighterId, b: BuffRef, s: BuffSignal, a: &BuffSignalArg) -> bool {
    let Some(v) = a.victim.filter(|_| s == BuffSignal::HitEnemy) else { return false };
    if juggle(w, f) == 6 - stacks_of(w, b) {
        let dur = duration_of(w, v, FIRE);
        crate::combat::buffs::spawn_buff(w, v, FIRE, dur, Some(1), Some(f), false, Some(f));
    }
    false
}

/// Overclock: an ability slot's attack costs its owner [`OVERCLOCK_COST`] damage at its start.
fn overclock(w: &mut World, f: FighterId, _b: BuffRef, s: BuffSignal, _a: &BuffSignalArg) -> bool {
    if s == BuffSignal::IsAttackingStart && w.fighter(f).abilities.attack_slot >= 0 {
        crate::combat::hit::apply_direct_damage(w, f, OVERCLOCK_COST, None);
    }
    false
}
