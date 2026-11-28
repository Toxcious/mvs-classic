//! The Gauntlet's own buff classes (`Buff_Gauntlet*_C`): class defaults built in code, in the shape of the build's
//! buff data, so the buffs' own passes read them as they read a data class (the dealt and taken damage passes, the
//! speed and ability folds). None is in the build, and none has a hook or a condition of its own (`BuffClass::Data`);
//! the enemy tiers alone are registered, with an empty actor side, so that a spawned actor takes their copy
//! (`combat::elem::spawn_actor_buff`). `fighter::common::buff_def` finds them in a Gauntlet World ([`def`]).
//!
//! A card's levels are stacks of its one class (`combat::perks::give_perk_stack`), as the build's Small perks climb.

use std::sync::LazyLock;

use crate::combat::BuffClass;
use crate::name;
use crate::names::Name;
use crate::registry::entries::{ActorBuffHooks, BuffEntry, BuffHooks};
use crate::registry::{Registry, RegistryError};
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
pub const TIERS: [Tier; 5] = [
    Tier { class: name!("Buff_GauntletEnemyTier60_C"), dealt: 0.6 },
    Tier { class: name!("Buff_GauntletEnemyTier70_C"), dealt: 0.7 },
    Tier { class: name!("Buff_GauntletEnemyTier80_C"), dealt: 0.8 },
    Tier { class: name!("Buff_GauntletEnemyTier90_C"), dealt: 0.9 },
    Tier { class: name!("Buff_GauntletEnemyTier100_C"), dealt: 1.0 },
];
// Unverified: the cards' per-stack values below are set by eye.
/// Thick Skin (card 18): taken damage x0.94 a stack.
pub const THICK_SKIN: Name = name!("Buff_GauntletThickSkin_C");
/// Fleet Foot (card 28): run speed x1.05 a stack (added).
pub const FLEET_FOOT: Name = name!("Buff_GauntletFleetFoot_C");
/// Quick Draw (card 33): ability cooldowns x0.9 a stack (added).
pub const QUICK_DRAW: Name = name!("Buff_GauntletQuickDraw_C");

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
    obj(&[("DamageMod", num(x)), ("DamageModType", num(t))])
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

fn class(mut kv: Vec<(&'static str, Value)>, rest: Vec<(&'static str, Value)>) -> Props {
    kv.extend(rest);
    kv.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()
}

static CLASSES: LazyLock<Vec<(&'static str, Props)>> = LazyLock::new(|| {
    let tiers = TIERS.iter().map(|t| {
        let key = crate::names::code_str(t.class).expect("a name literal");
        let mut kv = base(1.0);
        kv.push(("GiveBuffToSpawnedActors", Value::Bool(true)));
        (key, class(kv, vec![("DealtDamageMods", damage_mods(t.dealt, MULTIPLY))]))
    });
    let mut v: Vec<(&'static str, Props)> = tiers.collect();
    v.extend([
        (
            "Buff_GauntletThickSkin_C",
            class(
                base(3.0),
                vec![
                    ("TakenDamageMods", damage_mods(1.0, MULTIPLY)),
                    ("TakenDamageModPerStack", damage_mods(-0.06, ADD)),
                ],
            ),
        ),
        (
            "Buff_GauntletFleetFoot_C",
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
            "Buff_GauntletQuickDraw_C",
            class(
                base(3.0),
                vec![
                    ("AbilityMods", obj(&[("AbilityCooldownMultiplier", num(1.0))])),
                    ("AbilityModsPerStack", obj(&[("AbilityCooldownMultiplier", num(-0.1))])),
                ],
            ),
        ),
    ]);
    v
});

/// The enemy tiers' entries: no hook, and an actor side so that an enemy's projectiles and thrown items take the
/// tier (GiveBuffToSpawnedActors).
pub fn register(r: &mut Registry) -> Result<(), RegistryError> {
    for t in TIERS {
        let key = crate::names::code_str(t.class).expect("a name literal");
        let entry = BuffEntry::new(BuffClass::Data(t.class), BuffHooks::default());
        r.buffs.enter(key, BuffEntry { actor: Some(ActorBuffHooks::default()), ..entry })?;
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
