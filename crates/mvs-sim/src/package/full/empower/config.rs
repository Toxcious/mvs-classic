//! A grant is a health pack, with optional armor, team support, a cooldown
//! and a second damage modifier that lasts for one attack window.
use super::{ALLY, ATTACK, GUARD};
use crate::{package::full::status::base, registry::props::num};
use mvs_data::{CharData, Props, Value, fighter::Map};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::package::full) struct Empower {
    duration: f64,
    health: [f64; 2],
    armor: Option<Armor>,
    allies: Option<Allies>,
    attack: Option<Attack>,
    cooldown_slot: Option<u8>,
    #[serde(default)]
    resist_holds: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Armor {
    amount: f64,
    #[serde(default)]
    resist_pierce: bool,
    #[serde(default)]
    suppress_pause: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Allies {
    duration: f64,
    radius: f64,
    health: f64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Attack {
    duration: f64,
    damage: f64,
    knockback: f64,
}

fn timed(field: &str, seconds: f64) -> Result<Props, String> {
    if !(0.001..=600.).contains(&seconds) {
        return Err(format!("status.empower{field}.duration expected 0.001..600 seconds"));
    }
    let mut row = base();
    row.insert("BuffDuration".into(), Value::Num(seconds));
    Ok(row)
}

impl Empower {
    pub(in crate::package::full) fn install(self, d: &mut CharData, rows: &mut Map<Props>) -> Result<(), String> {
        let mut guard = timed("", self.duration)?;
        let [lo, hi] = self.health;
        if !(0.001..=65535.).contains(&lo) || !(lo..=65535.).contains(&hi) {
            return Err("status.empower.health expected two increasing values in 0.001..65535 or a fixed pair".into());
        }
        guard.insert("@min_health".into(), Value::Num(lo));
        guard.insert("@max_health".into(), Value::Num(hi));
        guard.insert("@resist_holds".into(), Value::Bool(self.resist_holds));
        if let Some(slot) = self.cooldown_slot {
            if usize::from(slot) >= d.def.abilities.len() {
                return Err(format!("status.empower.cooldown_slot unknown ability {slot}"));
            }
            guard.insert("@cooldown_slot".into(), Value::Num(slot.into()));
        }
        if let Some(armor) = self.armor {
            if !(0.001..=65535.).contains(&armor.amount) {
                return Err("status.empower.armor.amount expected 0.001..65535".into());
            }
            let pack = [
                ("ArmorType".into(), Value::Str(GUARD.into())),
                ("ArmorAmount".into(), Value::Num(armor.amount)),
                ("CanOverride".into(), Value::Bool(true)),
                ("MaxHits".into(), Value::Num(0.)),
                ("KnockBackThreshold".into(), Value::Num(0.)),
                ("DamageResistanceMultiplier".into(), Value::Num(1.)),
                ("KnockBackResistanceMultiplier".into(), Value::Num(0.)),
                ("HitStunResistanceMultiplier".into(), Value::Num(0.)),
            ];
            guard.insert("ArmorStruct".into(), Value::Obj(pack.into()));
            guard.insert("@resist_pierce".into(), Value::Bool(armor.resist_pierce));
            guard.insert("@suppress_pause".into(), Value::Bool(armor.suppress_pause));
        }
        if let Some(allies) = self.allies {
            if !(0.001..=65535.).contains(&allies.health) || !(0.0..=65535.).contains(&allies.radius) {
                return Err("status.empower.allies expected health in 0.001..65535 and radius in 0..65535".into());
            }
            let mut share = timed(".allies", allies.duration)?;
            share.insert("@health".into(), Value::Num(allies.health));
            // An ally need not have the same character or even be a package.
            // Its buff and health pack share the sender-qualified class name.
            let class = format!("@status.{}.#guard_ally", d.key);
            guard.insert("@ally".into(), Value::Str(class.clone()));
            guard.insert("@radius".into(), Value::Num(allies.radius));
            rows.insert(class, share);
        }
        if let Some(attack) = self.attack {
            if !(0.0..=100.).contains(&attack.damage) || !(0.0..=100.).contains(&attack.knockback) {
                return Err("status.empower.attack expected damage and knockback multipliers in 0..100".into());
            }
            let mut bonus = timed(".attack", attack.duration)?;
            let multiply = Value::Str("BuffModType::NewEnumerator2".into());
            let mods = [
                ("DamageMod".into(), Value::Num(attack.damage)),
                ("DamageModType".into(), multiply.clone()),
                ("KnockBackMod".into(), Value::Num(attack.knockback)),
                ("KnockBackModType".into(), multiply),
            ];
            bonus.insert("DealtDamageMods".into(), Value::Obj(mods.into()));
            rows.insert(ATTACK.into(), bonus);
        }
        rows.insert(GUARD.into(), guard);
        Ok(())
    }
}

pub(in crate::package::full) fn local(name: &str) -> bool {
    matches!(name, GUARD | ATTACK | ALLY)
}

pub(in crate::package::full) fn notify(class: &str, p: &Props) -> Result<(), String> {
    match class {
        "@self_damage" => {
            if p.len() != 1 || num(p, "PerSecond").is_none_or(|v| !(0.001..=65535.).contains(&v)) {
                return Err("@self_damage requires only PerSecond in 0.001..65535".into());
            }
        }
        "@empower" | "@empower_attack" | "@empower_consume" if p.is_empty() => {}
        _ => return Err(format!("{class}: expected an empty guard window")),
    }
    Ok(())
}

pub(in crate::package::full) fn validate_links(d: &CharData) -> Result<(), String> {
    let rows = |class: &str| d.fighter.buffs.as_ref().is_some_and(|b| b.contains_key(class));
    let mut grant = false;
    let mut spend = false;
    for (name, m) in &d.fighter.montages {
        for (i, n) in m.notifies.iter().enumerate() {
            match n.cls.as_str() {
                "@empower" => grant = true,
                "@empower_attack" => {
                    if !rows(ATTACK) {
                        return Err(format!("{name}.notifies[{i}]: @empower_attack requires status.empower.attack"));
                    }
                    spend = true;
                }
                "@empower_consume" => {}
                _ => continue,
            }
            if !rows(GUARD) {
                return Err(format!("{name}.notifies[{i}]: {} requires status.empower", n.cls));
            }
        }
    }
    if rows(GUARD) && !grant {
        return Err("status.empower needs an @empower window".into());
    }
    if rows(ATTACK) && !spend {
        return Err("status.empower.attack needs an @empower_attack window".into());
    }
    Ok(())
}
