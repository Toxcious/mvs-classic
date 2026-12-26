//! Timed ally speed grants and enemy statuses on melee contact. Classes are scoped to the source
//! package because the victim may have an unrelated effect with the same id.
use mvs_data::{CharData, GameData, Props, Value, fighter::Map};
use serde::{Deserialize, Serialize};

const FIRE: &str = "Buff_Fire_C";
const CONFETTI: &str = "Buff_ApplyConfetti_C";

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum CounterIcon {
    Ignite,
    Confetti,
}

impl CounterIcon {
    pub(super) fn install(self, d: &mut CharData, rows: &Map<Props>) -> Result<(), String> {
        if !rows.contains_key(CONFETTI) {
            return Err(format!("status.counter_icon requires {CONFETTI} in status.shared"));
        }
        let material = match self {
            Self::Ignite => "MI_State_Ignite",
            Self::Confetti => "MI_State_Confetti",
        };
        d.fighter.pawn.insert("@counter_icon".into(), Value::Str(material.into()));
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Effect {
    /// Omit for a plain timer. Burning inherits the store's pulse interval,
    /// stack limit, stack decay and combat packet.
    burn: Option<f64>,
    ally_speed: Option<f64>,
    #[serde(default)]
    refresh: bool,
    blocked_by: Option<String>,
}

pub(crate) fn valid(name: &str) -> bool {
    name.strip_prefix("@effect:").and_then(|s| super::markers::index(s, 16)).is_some()
}

fn scope(key: &str, role: &str) -> String {
    format!("@status.{key}.#{role}")
}

pub(super) fn install(d: &CharData, effects: Map<Effect>, rows: &mut Map<Props>) -> Result<(), String> {
    let mut speed_declared = false;
    for (name, e) in &effects {
        if !valid(name) {
            return Err(format!("status.effects.{name} expected @effect:0..15"));
        }
        let mut p = super::base();
        if let Some(v) = e.ally_speed {
            if speed_declared || !(1.0..=1.2).contains(&v) || e.burn.is_some() || e.refresh || e.blocked_by.is_some() {
                return Err(format!("status.effects.{name}.ally_speed expected one standalone bonus in 1..1.2"));
            }
            speed_declared = true;
            p.insert("SpeedMod".into(), Value::Num(v));
            p.insert("SpeedModType".into(), Value::Num(1.));
            p.insert("CanOverride".into(), Value::Bool(true));
        }
        if let Some(v) = e.burn {
            if !(0.01..=10.).contains(&v) || !rows.contains_key(FIRE) {
                return Err(format!("status.effects.{name}.burn expected 0.01..10 and {FIRE} in status.shared"));
            }
            p.insert("@burn".into(), Value::Num(v));
        }
        p.insert("CanRefresh".into(), Value::Bool(e.refresh));
        if let Some(blocker) = &e.blocked_by {
            if !effects.get(blocker).is_some_and(|b| b.ally_speed.is_none()) {
                return Err(format!("status.effects.{name}.blocked_by undeclared effect {blocker}"));
            }
            if let Some(Value::Obj(state)) = p.get_mut("StateInfo") {
                state.insert("BlockerBuffs".into(), Value::Arr(vec![Value::Str(scope(&d.key, blocker))]));
            }
        }
        rows.insert(scope(&d.key, name), p);
    }
    Ok(())
}

pub(super) fn resolve(d: &mut CharData, data: &GameData) -> Result<(), String> {
    let rows = d.fighter.buffs.as_mut().ok_or("status missing")?;
    if rows.contains_key(CONFETTI) {
        // The shared counter selects one of two trusted count rows on the
        // target. Its normal cap grants fire regardless of a marker.
        for key in ["Buff_ConfettiCount_C", "Buff_ConfettiExplosionCount_C", FIRE] {
            if rows.contains_key(key) {
                continue;
            }
            let p = data
                .buff_defaults
                .as_ref()
                .and_then(|b| b.get(key))
                .or_else(|| data.default_char().fighter.buffs.as_ref()?.get(key))
                .ok_or_else(|| format!("status.shared.{CONFETTI} requires {key} in game data"))?;
            let mut props = p.clone();
            if key == "Buff_ConfettiCount_C"
                && let Some(icon) = d.fighter.pawn.get("@counter_icon")
            {
                props.insert("UI_Icon".into(), icon.clone());
            }
            rows.insert(key.into(), props);
        }
    }
    if rows.values().any(|p| p.contains_key("@burn")) {
        let base = rows.get(FIRE).ok_or("missing burn class")?.clone();
        for p in rows.values_mut() {
            if let Some(damage) = p.get("@burn").cloned() {
                let mut burn = base.clone();
                let Some(Value::Obj(hit)) = burn.get_mut("HitDamageOnInterval") else {
                    return Err(format!("status.shared.{FIRE} missing pulse packet"));
                };
                hit.insert("Damage".into(), damage);
                burn.insert("PercentDecayPerTick".into(), Value::Num(1.));
                burn.insert("StateInfo".into(), p["StateInfo"].clone());
                burn.insert("CanRefresh".into(), p["CanRefresh"].clone());
                *p = burn;
            }
        }
    }
    Ok(())
}

fn bind(owner: &str, rows: &Map<Props>, p: &mut Props) -> Result<(), String> {
    let Some(class) = p.get("AppliedBuffs").and_then(Value::as_str).filter(|s| valid(s)) else {
        return Ok(());
    };
    let scoped = scope(owner, class);
    let status = rows.get(&scoped).ok_or_else(|| format!("{class} missing from status.effects"))?;
    if status.contains_key("SpeedMod")
        || ["ApplyBuffSelf?", "ApplyBuffAlly?"].iter().any(|&k| p.get(k) != Some(&Value::Bool(false)))
        || ["ApplyBuffEnemy?", "ApplyBuffHit?"].iter().any(|&k| p.get(k) != Some(&Value::Bool(true)))
    {
        return Err(format!("{class} expected an enemy hit only"));
    }
    let duration = p.get("BuffDuration").and_then(Value::as_f64).unwrap_or(0.);
    // A stack-decaying burn may live on its stack timer alone.
    if !(0.001..=60.).contains(&duration) && !(duration == 0. && status.contains_key("@burn")) {
        return Err(format!("{class} expected a duration in 0.001..60, or zero with burn"));
    }
    p.insert("AppliedBuffs".into(), Value::Str(scoped));
    Ok(())
}

fn bind_ally(owner: &str, rows: &Map<Props>, p: &mut Props) -> Result<(), String> {
    let Some(class) = p.get("Buff").and_then(Value::as_str).filter(|s| valid(s)) else {
        return Ok(());
    };
    let scoped = scope(owner, class);
    if !rows.get(&scoped).is_some_and(|r| r.contains_key("SpeedMod"))
        || p.get("BuffSelf") != Some(&Value::Bool(false))
        || p.get("BuffAllAllies") != Some(&Value::Bool(true))
        || !p.get("BuffDuration").and_then(Value::as_f64).is_some_and(|v| (0.001..=60.).contains(&v))
    {
        return Err(format!("{class} requires a declared ally_speed grant for 0.001..60 seconds"));
    }
    p.insert("Buff".into(), Value::Str(scoped));
    Ok(())
}

pub(super) fn validate_links(d: &mut CharData) -> Result<(), String> {
    let f = &mut d.fighter;
    let rows = f.buffs.as_ref().ok_or("status missing")?;
    let montage = f
        .montages
        .iter_mut()
        .chain(f.actor_montages.iter_mut().flat_map(Map::iter_mut))
        .map(|(key, m)| (key, &mut m.notifies));
    let seq = f.seq_notifies.iter_mut().flat_map(Map::iter_mut).chain(d.def.seq_notifies.iter_mut());
    for (key, list) in montage.chain(seq) {
        for (i, n) in list.iter_mut().enumerate() {
            bind_ally(&d.key, rows, &mut n.p).map_err(|why| format!("{key}.notifies[{i}].Buff: {why}"))?;
            let Some(Value::Obj(p)) = n.p.get_mut("OnHitBuffs") else {
                continue;
            };
            let Some(Value::Arr(contacts)) = p.get_mut("OnHitBuffs") else {
                continue;
            };
            for (j, v) in contacts.iter_mut().enumerate() {
                if let Value::Obj(hit) = v {
                    bind(&d.key, rows, hit).map_err(|why| format!("{key}.notifies[{i}].OnHitBuffs[{j}]: {why}"))?;
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn contact_roles_are_local_to_the_dealer_and_only_hit_enemies() {
        let mut rows = Map::from([(FIRE.to_owned(), Props::new())]);
        let d = crate::package::body("mod.test.effect", Default::default());
        let effects =
            serde_json::from_str(r#"{"@effect:0":{"burn":0.5,"blocked_by":"@effect:1"},"@effect:1":{"refresh":true}}"#)
                .unwrap();
        install(&d, effects, &mut rows).unwrap();
        let mut p:Props=serde_json::from_str(r#"{"AppliedBuffs":"@effect:0","ApplyBuffEnemy?":true,"ApplyBuffHit?":true,"ApplyBuffSelf?":false,"ApplyBuffAlly?":false,"BuffDuration":0}"#).unwrap();
        assert!(bind("mod.test.other", &rows, &mut p).is_err());
        bind(&d.key, &rows, &mut p).unwrap();
        let key = p["AppliedBuffs"].as_str().unwrap();
        assert_eq!(key, "@status.mod.test.effect.#@effect:0");
        assert_eq!(
            rows[key]["StateInfo"].as_obj().unwrap()["BlockerBuffs"],
            Value::Arr(vec![Value::Str(scope(&d.key, "@effect:1"))])
        );
        p.insert("AppliedBuffs".into(), Value::Str("@effect:1".into()));
        assert!(bind(&d.key, &rows, &mut p).is_err());
        p.insert("BuffDuration".into(), Value::Num(1.));
        p.insert("ApplyBuffAlly?".into(), Value::Bool(true));
        assert!(bind(&d.key, &rows, &mut p).is_err());
    }

    #[test]
    fn ally_bonuses_need_a_positive_timer_and_cannot_be_substituted_for_a_hit() {
        let d = crate::package::body("mod.test.ally", Default::default());
        let mut rows = Map::new();
        install(&d, serde_json::from_str(r#"{"@effect:4":{"ally_speed":1.1}}"#).unwrap(), &mut rows).unwrap();
        let mut p: Props =
            serde_json::from_str(r#"{"Buff":"@effect:4","BuffSelf":false,"BuffAllAllies":true,"BuffDuration":0}"#)
                .unwrap();
        assert!(bind_ally(&d.key, &rows, &mut p).is_err());
        p.insert("BuffDuration".into(), Value::Num(4.));
        bind_ally(&d.key, &rows, &mut p).unwrap();
        assert_eq!(p["Buff"].as_str(), Some("@status.mod.test.ally.#@effect:4"));
        let mut hit:Props=serde_json::from_str(r#"{"AppliedBuffs":"@effect:4","ApplyBuffEnemy?":true,"ApplyBuffHit?":true,"ApplyBuffSelf?":false,"ApplyBuffAlly?":false,"BuffDuration":3}"#).unwrap();
        assert!(bind(&d.key, &rows, &mut hit).is_err());
    }

    #[test]
    fn counter_icon_is_a_known_store_material_for_an_installed_counter() {
        let mut d = crate::package::body("mod.test.icon", Default::default());
        let mut rows = Map::new();
        assert!(serde_json::from_str::<CounterIcon>(r#""other""#).is_err());
        assert!(CounterIcon::Ignite.install(&mut d, &rows).is_err());
        rows.insert(CONFETTI.into(), Props::new());
        CounterIcon::Confetti.install(&mut d, &rows).unwrap();
        assert_eq!(d.fighter.pawn["@counter_icon"].as_str(), Some("MI_State_Confetti"));
    }

    #[test]
    fn reject_invalid_effect_references() {
        let d = crate::package::body("mod.test.links", Default::default());
        for v in [
            r#"{"@effect:01":{}}"#,
            r#"{"@effect:16":{}}"#,
            r#"{"@effect:1":{"blocked_by":"@mark:1"}}"#,
            r#"{"@effect:2":{"burn":12}}"#,
        ] {
            let mut rows = Map::from([(FIRE.to_owned(), Props::new())]);
            assert!(install(&d, serde_json::from_str(v).unwrap(), &mut rows).is_err());
        }
    }
}
