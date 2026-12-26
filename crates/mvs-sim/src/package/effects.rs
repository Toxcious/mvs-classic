//! Immutable rules on the pawn and montage. Actions update only simulation state.
use crate::{
    World,
    combat::{buffs, perks},
    fighter::{self, FighterId},
};
use mvs_data::{CharData, Props, Value};
use serde::Deserialize;

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Rules {
    hit_given: Vec<Action>,
    hit_taken: Vec<Action>,
    start: Vec<Action>,
    stock_loss: Vec<Action>,
    respawn: Vec<Action>,
    pickup: Vec<Action>,
    throw: Vec<Action>,
    drop: Vec<Action>,
    quick_charge: Vec<String>,
    rage: Vec<Action>,
    rage_end: Vec<Action>,
}

pub(super) const GIVEN: &str = "@effect.hit_given";
pub(super) const TAKEN: &str = "@effect.hit_taken";
pub(crate) const START: &str = "@effect.start";
pub(crate) const LOSS: &str = "@effect.stock_loss";
pub(crate) const RESPAWN: &str = "@effect.respawn";
pub(crate) const PICKUP: &str = "@effect.pickup";
pub(crate) const DROP: &str = "@effect.drop";
pub(crate) const LAUNCH: &str = "@package.throw";
pub(crate) const THROW: &str = "@effect.throw";
const QUICK: &str = "@effect.quick_charge";
pub(crate) const RAGE: &str = "@effect.rage";
pub(crate) const END: &str = "@effect.rage_end";
pub(crate) const NOTIFY: &str = "@package.effects";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Action {
    op: String,
    target: String,
    when: Option<String>,
    value: Option<super::Literal>,
    ticks: Option<i32>,
    choices: Option<Vec<Choice>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Choice {
    value: i32,
    weight: u16,
}

impl Rules {
    pub(super) fn install(self, d: &mut CharData) -> Result<(), String> {
        for (key, actions) in [(GIVEN, self.hit_given), (TAKEN, self.hit_taken)] {
            if !actions.is_empty() {
                let rows = state_list(d, &actions).map_err(|why| format!("effects.{}{}", &key[8..], why))?;
                d.fighter.pawn.insert(key.into(), rows);
            }
        }
        if !self.quick_charge.is_empty() {
            if self.quick_charge.len() > 8 {
                return Err("effects.quick_charge exceeds 8 guards".into());
            }
            let mut keys = Vec::new();
            for name in self.quick_charge {
                let key = format!("@guard.{name}");
                if !d.fighter.pawn.contains_key(&key) {
                    return Err(format!("effects.quick_charge unknown guard {name}"));
                }
                keys.push(Value::Str(key));
            }
            d.fighter.pawn.insert(QUICK.into(), Value::Arr(keys));
        }
        for (key, actions) in [
            (START, self.start),
            (LOSS, self.stock_loss),
            (RESPAWN, self.respawn),
            (PICKUP, self.pickup),
            (THROW, self.throw),
            (DROP, self.drop),
            (RAGE, self.rage),
            (END, self.rage_end),
        ] {
            if !actions.is_empty() {
                let rows = compile(d, &actions).map_err(|why| format!("effects.{}{}", &key[8..], why))?;
                d.fighter.pawn.insert(key.into(), rows);
            }
        }
        Ok(())
    }
}

impl Action {
    pub(super) fn cost(target: &str, op: &str, value: Option<i32>, ticks: Option<i32>) -> Self {
        Self {
            op: op.into(),
            target: target.into(),
            when: None,
            value: value.map(super::Literal::Integer),
            ticks,
            choices: None,
        }
    }
    fn state_row(&self, d: &CharData) -> Result<Props, String> {
        use super::{
            Literal,
            slots::{find, int, literal, number},
        };
        let field = find(d, &self.target).map_err(|e| format!(".target {e}"))?;
        let kind = field["kind"].as_str().expect("kind");
        let (lo, hi) = (int(field, "min"), int(field, "max"));
        let mut p: Props = [("slot".into(), field["slot"].clone()), ("op".into(), Value::Str(self.op.clone()))].into();
        let value = match (self.op.as_str(), self.value, self.ticks, &self.choices) {
            ("set", Some(v), None, None) if !matches!(kind, "timer" | "cooldown") => {
                literal(field, v).map_err(|e| format!(".value {e}"))?
            }
            ("add", Some(Literal::Integer(n)), None, None) if matches!(kind, "counter" | "meter" | "uses") => {
                p.insert("min".into(), number(lo));
                p.insert("max".into(), number(hi));
                n
            }
            ("start", None, Some(n), None) if matches!(kind, "timer" | "cooldown") && (1..=hi).contains(&n) => n,
            ("cycle", None, None, None) if kind == "counter" => {
                p.insert("min".into(), number(lo));
                p.insert("max".into(), number(hi));
                0
            }
            ("clear", None, None, None) if lo <= 0 && hi >= 0 => 0,
            // Bound scans per draw. Keep the sum representable in the native RNG.
            ("pick", None, None, Some(rows)) if kind == "counter" && (1..=64).contains(&rows.len()) => {
                let mut total = 0;
                let mut choices = Vec::new();
                for (i, c) in rows.iter().enumerate() {
                    if !(lo..=hi).contains(&c.value) {
                        return Err(format!(".choices[{i}].value outside counter bounds"));
                    }
                    total += i32::from(c.weight);
                    if c.weight == 0 || total > 65535 {
                        return Err(format!(".choices[{i}].weight needs positive weights totaling <=65535"));
                    }
                    choices.push(Value::Obj([("value".into(), number(c.value)), ("end".into(), number(total))].into()));
                }
                p.insert("choices".into(), Value::Arr(choices));
                total
            }
            _ => return Err(format!(".op {} incompatible with {kind}, bounds or value/ticks/choices", self.op)),
        };
        p.insert("value".into(), number(value));
        Ok(p)
    }
}

pub(super) fn state_list(d: &CharData, actions: &[Action]) -> Result<Value, String> {
    compile_list(d, actions, true)
}
pub(super) fn compile(d: &CharData, actions: &[Action]) -> Result<Value, String> {
    compile_list(d, actions, false)
}
fn compile_list(d: &CharData, actions: &[Action], state_only: bool) -> Result<Value, String> {
    // Multiple hit or timer callbacks can run in a single tick.
    if !(1..=64).contains(&actions.len()) {
        return Err(" expected 1..64 actions".into());
    }
    let mut rows = Vec::new();
    for (i, a) in actions.iter().enumerate() {
        let guard = |s: &str| d.fighter.pawn.get(&format!("@guard.{s}"));
        let mut p = if matches!(a.op.as_str(), "set" | "add" | "start" | "pick" | "clear" | "cycle") {
            a.state_row(d).map_err(|why| format!("[{i}]{why}"))?
        } else {
            if state_only || a.value.is_some() || a.ticks.is_some() || a.choices.is_some() {
                return Err(format!("[{i}].op incompatible with state action"));
            }
            let (kind, arg) = guard(&a.target)
                .and_then(Value::as_obj)
                .and_then(|v| v.first())
                .ok_or_else(|| format!("[{i}].target unknown guard {}", a.target))?;
            let class = arg.as_str().ok_or_else(|| format!("[{i}].target needs an equipment or buff guard"))?;
            // Shape here, capabilities at preparation when the base store is available.
            match (a.op.as_str(), kind.as_str()) {
                ("equip" | "consume", "equipped")
                | ("buff" | "remove", "has_buff" | "exact_buff")
                | ("perk", "exact_buff") => (),
                _ => return Err(format!("[{i}].op {} unsupported for {} ({class})", a.op, a.target)),
            }
            let mut p = Props::new();
            p.insert("op".into(), Value::Str(a.op.clone()));
            p.insert("arg".into(), arg.clone());
            p
        };
        if let Some(name) = &a.when {
            guard(name).ok_or_else(|| format!("[{i}].when unknown guard {name}"))?;
            p.insert("when".into(), Value::Str(format!("@guard.{name}")));
        }
        rows.push(Value::Obj(p));
    }
    Ok(Value::Arr(rows))
}

/// Explicit guards replace the native perk and mesh checks for package charge moves.
pub(crate) fn quick_charge(w: &mut World, f: FighterId) -> bool {
    let data = w.data.clone();
    let pawn = &data.chars[w.names.str(w.fighter(f).ch)].fighter.pawn;
    let Some(Value::Arr(keys)) = pawn.get(QUICK) else { return false };
    keys.iter().all(|key| {
        let c = w.names.get(key.as_str().expect("compiled guard")).expect("bound guard");
        fighter::anim::branches::cond(w, f, c)
    })
}

pub(crate) fn fire(w: &mut World, f: FighterId, key: &str) {
    if key == LOSS || key == START || key == RESPAWN {
        super::script::marks::stock_loss(w, f);
        super::script::time::clear(w, f);
        super::script::clocks::clear(w, f);
        super::script::history::clear(w, f);
        super::script::portals::clear(w, f);
        super::script::bodies::clear(w, f);
        super::script::helpers::clear(w, f);
        super::script::links::interrupt(w, f);
    }
    if !mvs_data::is_package_key(w.names.str(w.fighter(f).ch)) {
        return;
    }
    if key == START || key == RESPAWN {
        super::slots::reset(w, f, key == RESPAWN);
    }
    if key == LOSS {
        super::script::revert(w, f);
        super::actors::stock_loss(w, f);
    }
    let data = w.data.clone();
    if let Some(rows) = data.chars[w.names.str(w.fighter(f).ch)].fighter.pawn.get(key) {
        apply_from(w, f, rows, key.trim_start_matches("@effect."));
    }
}

pub(crate) fn apply(w: &mut World, f: FighterId, rows: &Value) {
    apply_from(w, f, rows, "move");
}

pub(super) fn apply_from(w: &mut World, f: FighterId, rows: &Value, source: &str) {
    for row in rows.as_arr().expect("compiled actions") {
        let p = row.as_obj().expect("compiled action");
        let name = |v: &Value| w.names.get(v.as_str().expect("compiled name")).expect("bound argument");

        if let Some(test) = p.get("when").map(name)
            && !fighter::anim::branches::cond(w, f, test)
        {
            continue;
        }
        if p.contains_key("slot") {
            super::slots::change(w, f, p, source);
            continue;
        }
        let arg = w.names.get(p["arg"].as_str().expect("compiled name")).expect("bound argument");
        match p["op"].as_str().expect("compiled operation") {
            "equip" => {
                if !fighter::has_equipped(w, f, arg) {
                    fighter::equip_add(w, f, arg);
                }
            }
            "consume" => fighter::equip_remove(w, f, arg),
            "buff" => {
                buffs::spawn_buff(w, f, arg, 1., None, Some(f), false, None);
            }
            "perk" => {
                if buffs::buff_of(w, f, arg).is_none() {
                    perks::give_perk_stack(w, f, arg, 1);
                }
            }
            "remove" => {
                buffs::remove_buff(w, f, Some(arg), None);
            }
            _ => unreachable!("validated operation"),
        }
    }
}

/// The general table is built only from PerkData without AssociatedCharacter.
/// Require a direct grant there. A helper reached through a graph is not proof of
/// ownership. Signature parts are never consulted, even if their pawn is present.
pub(super) fn grantable(data: &mvs_data::GameData, class: &str) -> Result<(), String> {
    let p = data.buff_defaults.as_ref().and_then(|b| b.get(class)).ok_or("missing class defaults")?;
    if !data.perks.perks.values().any(|e| e.buffs.iter().any(|k| k == class)) {
        return Err("no shared perk grant (fighter-owned perks and indirect classes are read-only)".into());
    }
    let reg = crate::registry::registry();
    for key in std::iter::once(class).chain(data.buff_supers.get(class).into_iter().flatten().map(String::as_str)) {
        if reg.buffs.contains(key) || reg.buff_graphs_ported.contains(key) {
            return Err(format!("{key} requires registered behaviour or hooks"));
        }
    }
    passive(p, &[])
}

pub(super) fn passive(p: &Props, extensions: &[&str]) -> Result<(), String> {
    // Only the passive stat layout of BuffParentActor is implemented by this
    // grant. Reject unknown extensions as well as actor and graph fields.
    for field in p.keys() {
        if extensions.contains(&field.as_str()) {
            continue;
        }
        if field.contains("Spawn") && field != "SpawnedStackCount" || field.contains("ActorClass") {
            return Err(format!("actor spawn field {field}"));
        }
        if !matches!(
            field.as_str(),
            "StateInfo"
                | "BuffDuration"
                | "CurrentStackAmount"
                | "MaxStacks"
                | "SpawnedStackCount"
                | "StackDecayGate"
                | "DealtDamageMods"
                | "TakenDamageMods"
                | "SpeedMod"
                | "SpeedModType"
                | "Stun"
                | "JumpMods"
                | "EvadeMods"
                | "AbilityMods"
                | "MiscMovementMods"
                | "MiscCombatMods"
                | "SizeMods"
                | "DealtDamageModPerStack"
                | "TakenDamageModPerStack"
                | "JumpModsPerkStack"
                | "EvadeModsPerStack"
                | "AbilityModsPerStack"
                | "MiscMovementModsPerStack"
                | "MiscCombatModsPerStack"
                | "ChargeMod"
                | "SizeModsPerStack"
                | "DestroyBuffWhenOwnerDefeated"
                | "LifeTimer"
                | "StackLifeTimer"
                | "MinStackTimer"
                | "HeadSizeMultiplier"
                | "bAlwaysRelevant"
                | "bCanBeDamaged"
                | "bReplicates"
                | "CanStack"
                | "RemoteRole"
        ) {
            return Err(format!("unsupported state field {field}"));
        }
    }
    Ok(())
}

pub(super) fn validate(data: &mvs_data::GameData, d: &CharData) -> Result<(), String> {
    let check = |rows: &Value, field: &str| {
        for (i, row) in rows.as_arr().expect("compiled actions").iter().enumerate() {
            let p = row.as_obj().expect("action");
            if matches!(p["op"].as_str(), Some("buff" | "perk" | "remove")) {
                let class = p["arg"].as_str().expect("class");
                grantable(data, class).map_err(|why| format!("{field}[{i}].target {class}: {why}"))?;
            }
        }
        Ok::<(), String>(())
    };
    for key in [START, LOSS, RESPAWN, PICKUP, THROW, DROP, RAGE, END] {
        if let Some(rows) = d.fighter.pawn.get(key) {
            check(rows, key)?;
        }
    }
    for (name, m) in &d.fighter.montages {
        for n in &m.notifies {
            if n.cls == NOTIFY
                && let Some(rows) = n.p.get("actions")
            {
                check(rows, &format!("{name}.actions at {}s", n.t))?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "needs MVS_STORE"]
    fn grant_inventory() {
        let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
        let mut data = mvs_data::GameData::load(&store, &[], "trainingroomsmall").unwrap();
        data.buff_defaults = Some(mvs_data::shared(&store, mvs_data::path::BUFF_DEFAULTS).unwrap());
        for k in data.buff_defaults.as_ref().unwrap().keys() {
            if grantable(&data, k).is_ok() {
                println!("grant {k}");
            }
        }
        let class = "Buff_Perk_AbilityCooldownReduction_Small_C";
        assert!(grantable(&data, class).is_ok());
        for field in ["SpawnClass", "PawnState"] {
            let table = std::sync::Arc::make_mut(data.buff_defaults.as_mut().unwrap());
            table[class].insert(field.into(), Value::Bool(true));
            assert!(grantable(&data, class).unwrap_err().contains(field));
            std::sync::Arc::make_mut(data.buff_defaults.as_mut().unwrap())[class].shift_remove(field);
        }
    }
}
