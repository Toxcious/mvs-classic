//! Check shared contact effects independently from self grants and roster selection.
use crate::registry::Registry;
use mvs_data::{ContactSources, GameData, Value};
use std::sync::LazyLock;

#[derive(Debug, PartialEq, Eq)]
enum Kind {
    Healing,
    /// Its stacks decay by themselves.
    Decaying,
    /// Lasts as long as the row says, for good at 0.
    Slow,
}

fn classify(data: &GameData, sources: &ContactSources, class: &str) -> Result<Kind, String> {
    static CHAR: LazyLock<Registry> = LazyLock::new(|| {
        let mut r = Registry::empty();
        crate::chars::register(&mut r).expect("fighter registry");
        r
    });
    let props = data.buff_defaults.as_ref().and_then(|b| b.get(class)).ok_or("missing class defaults")?;
    let reg = crate::registry::registry();
    for k in std::iter::once(class).chain(data.buff_supers.get(class).into_iter().flatten().map(String::as_str)) {
        if sources.signature(k) || CHAR.buffs.contains(k) || CHAR.buff_graphs_ported.contains(k) {
            return Err(format!("{k} requires fighter-owned behavior or perk data"));
        }
    }
    if sources.uses(class) < 2 {
        return Err("fewer than two independent fighter sources".into());
    }
    if !matches!(data.buff_supers.get(class).map(Vec::as_slice),Some([root]) if root=="BuffParentActor_C") {
        return Err("unsupported inherited behavior".into());
    }
    // Only the shared taken-damage handler supports this stack-decay layout.
    if let Some(handler) = reg.buffs.get(class) {
        if handler.hooks.taken_cond.is_none()
            || handler.hooks.status.is_none()
            || handler.hooks.begin.is_some()
            || !props.contains_key("StackDecayRate")
            || props.get("IsDebuff").and_then(Value::as_bool) != Some(true)
        {
            return Err("unsupported registered behavior".into());
        }
        super::effects::passive(props, &["IsDebuff", "StackDecayRate", "StackDecayBuffer"])?;
        return Ok(Kind::Decaying);
    }
    if reg.buff_graphs_ported.contains(class) {
        return Err("requires a graph".into());
    }
    if props.contains_key("HealingOnInterval") && props.contains_key("HealingTickTime") {
        super::effects::passive(
            props,
            &["HealingTickTime", "HealingOnInterval", "MaxLifetime", "CanRefresh", "CanOverride", "SFX_Loop_Start"],
        )?;
        return Ok(Kind::Healing);
    }
    super::effects::passive(props, &[])?;
    if props.get("SpeedMod").and_then(Value::as_f64).is_some_and(|s| s > 0. && s < 1.) {
        return Ok(Kind::Slow);
    }
    Err("unsupported passive modifier".into())
}

use super::Definition;
use mvs_data::{CharData, Props};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Contact {
    class: String,
    stacks: u8,
    duration_ms: u16,
    heal_interval_amount: Option<u8>,
}

/// The classes the rows name, each with the target (`ally`) and whether a row leaves its duration at 0 (`open`).
const NEEDS: &str = "@contact.requirements";
pub(super) fn compile(d: &mut CharData, rows: &[Contact], actor: bool, props: &mut Props) -> Result<(), String> {
    if rows.len() > 4 {
        return Err("contact exceeds four rows".into());
    }
    let mut hits = Vec::new();
    for (i, c) in rows.iter().enumerate() {
        if !super::guards::identifier(&c.class) {
            return Err(format!("contact[{i}].class invalid"));
        }
        if c.stacks > 10 {
            return Err(format!("contact[{i}].stacks exceeds 10"));
        }
        if c.duration_ms > 30000 {
            return Err(format!("contact[{i}].duration_ms exceeds 30000"));
        }
        let ally = c.heal_interval_amount.is_some();
        let demands = d.fighter.pawn.entry(NEEDS.into()).or_insert_with(|| Value::Obj(Props::new()));
        let Value::Obj(demands) = demands else { unreachable!() };
        let old = demands.get(&c.class).and_then(Value::as_obj);
        if old.is_some_and(|o| o["ally"] != Value::Bool(ally)) {
            return Err(format!("contact[{i}].class conflicting target"));
        }
        let open = c.duration_ms == 0 || old.is_some_and(|o| o["open"] == Value::Bool(true));
        let demand = [("ally".into(), Value::Bool(ally)), ("open".into(), Value::Bool(open))].into();
        demands.insert(c.class.clone(), Value::Obj(demand));
        let mut row: Props = [
            ("AppliedBuffs".into(), Value::Str(c.class.clone())),
            ("StackCount".into(), Value::Num(f64::from(c.stacks))),
            ("BuffDuration".into(), Value::Num(f64::from(c.duration_ms) / 1000.)),
            ("ApplyBuffHit?".into(), Value::Bool(true)),
            ("ApplyBuffAlly?".into(), Value::Bool(ally)),
            ("ApplyBuffEnemy?".into(), Value::Bool(!ally)),
        ]
        .into();
        if let Some(amount) = c.heal_interval_amount {
            if !actor
                || props.contains_key("periodic")
                || !(1..=20).contains(&amount)
                || c.duration_ms == 0
                || c.stacks == 0
            {
                return Err(format!(
                    "contact[{i}].heal_interval_amount needs one actor row, 1..20, positive duration and stacks"
                ));
            }
            row.insert("amount".into(), Value::Num(f64::from(amount)));
            props.insert("periodic".into(), Value::Obj(row));
        } else {
            hits.push(Value::Obj(row));
        }
    }
    if !hits.is_empty() {
        props.insert(
            if actor { "On Hit Buffs" } else { "OnHitBuffs" }.into(),
            Value::Obj([("OnHitBuffs".into(), Value::Arr(hits))].into()),
        );
    }
    Ok(())
}

impl Definition {
    pub fn needs_contacts(&self) -> bool {
        self.0.fighter.pawn.contains_key(NEEDS)
    }

    /// Carry only approved defaults with the package. This also supplies
    /// peer lookup for a native victim without the effect in its own graph.
    pub fn resolve_contacts(&mut self, data: &GameData, sources: &ContactSources) -> Result<(), String> {
        let Some(rows) = self.0.fighter.pawn.get(NEEDS).and_then(Value::as_obj) else { return Ok(()) };
        let mut buffs = mvs_data::fighter::Map::new();
        for (k, v) in rows {
            let kind = classify(data, sources, k).map_err(|why| format!("contact.class {k}: {why}"))?;
            let v = v.as_obj().expect("compiled demand");
            if (kind == Kind::Healing) != (v["ally"] == Value::Bool(true)) {
                return Err(format!("contact.class {k}: healing requires an ally row and debuffs require enemy hits"));
            }
            if kind == Kind::Slow && v["open"] == Value::Bool(true) {
                return Err(format!("contact.duration_ms {k}: a slow needs a duration, at 0 it never ends"));
            }
            buffs.insert(k.clone(), data.buff_defaults.as_ref().expect("checked")[k].clone());
        }
        std::sync::Arc::make_mut(&mut self.0).fighter.buffs = Some(buffs);
        Ok(())
    }
}

pub(super) fn validate(data: &GameData, d: &CharData) -> Result<(), String> {
    if let Some(rows) = d.fighter.pawn.get(NEEDS).and_then(Value::as_obj) {
        for k in rows.keys() {
            if !d.fighter.buffs.as_ref().is_some_and(|b| b.contains_key(k))
                || !data.buff_defaults.as_ref().is_some_and(|b| b.contains_key(k))
            {
                return Err(format!("contact.class {k}: unresolved before binding"));
            }
        }
    }
    Ok(())
}

#[test]
#[ignore = "needs MVS_STORE"]
fn contact_inventory() {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let mut data = GameData::load(&store, &[], "trainingroomsmall").unwrap();
    data.buff_defaults = Some(mvs_data::shared(&store, mvs_data::path::BUFF_DEFAULTS).unwrap());
    let sources = ContactSources::read(&store).unwrap();
    for class in data.buff_defaults.as_ref().unwrap().keys() {
        if let Ok(k) = classify(&data, &sources, class) {
            println!("{k:?} {class} {}", sources.uses(class));
        }
    }
    for k in ["Buff_HealOverTime_C", "Buff_Weakened_C", "Buff_SlowDown_C"] {
        classify(&data, &sources, k).unwrap_or_else(|why| panic!("{k}: {why}"));
    }
    for k in ["Buff_ScoobySnack_C", "Buff_Shaggy_ExtraHungry_C", "Buff_ShaggyRageSandwichSize_C"] {
        assert!(classify(&data, &sources, k).is_err());
    }
}
