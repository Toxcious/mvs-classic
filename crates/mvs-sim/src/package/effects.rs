//! A package's rules are immutable pawn and montage properties. Only the existing
//! equipment list, buff actors, held item and rage component carry state across steps.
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
}

impl Rules {
    pub(super) fn install(self, d: &mut CharData) -> Result<(), String> {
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

pub(super) fn compile(d: &CharData, actions: &[Action]) -> Result<Value, String> {
    if !(1..=16).contains(&actions.len()) {
        return Err(" expected 1..16 actions".into());
    }
    let mut rows = Vec::new();
    for (i, a) in actions.iter().enumerate() {
        let guard = |s: &str| d.fighter.pawn.get(&format!("@guard.{s}"));
        let (kind, arg) = guard(&a.target)
            .and_then(Value::as_obj)
            .and_then(|v| v.first())
            .ok_or_else(|| format!("[{i}].target unknown guard {}", a.target))?;
        let class = arg.as_str().expect("compiled guard");
        // Reading a class is safe even if it needs native hooks. Granting it
        // requires a reviewed path with no pawn-specific state or actor spawns.
        match (a.op.as_str(), kind.as_str(), class) {
            ("equip" | "consume", "equipped", _) => (),
            ("buff" | "remove", "has_buff" | "exact_buff", "Buff_SlowDown_C") => (),
            ("perk" | "remove", "exact_buff", "Buff_Shaggy_ExtraHungry_C") => (),
            _ => return Err(format!("[{i}].op {} unsupported for {} ({class})", a.op, a.target)),
        }
        let mut p = Props::new();
        p.insert("op".into(), Value::Str(a.op.clone()));
        p.insert("arg".into(), arg.clone());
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
    if !w.names.str(w.fighter(f).ch).starts_with("mod.") {
        return;
    }
    let data = w.data.clone();
    if let Some(rows) = data.chars[w.names.str(w.fighter(f).ch)].fighter.pawn.get(key) {
        apply(w, f, rows);
    }
}

pub(crate) fn apply(w: &mut World, f: FighterId, rows: &Value) {
    for row in rows.as_arr().expect("compiled actions") {
        let p = row.as_obj().expect("compiled action");
        let name = |v: &Value| w.names.get(v.as_str().expect("compiled name")).expect("bound argument");
        let arg = name(&p["arg"]);
        if let Some(test) = p.get("when").map(name)
            && !fighter::anim::branches::cond(w, f, test)
        {
            continue;
        }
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
