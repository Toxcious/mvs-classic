//! Stateless branch conditions. The pawn owns their names and arguments, so
//! bind interns them with the rest of the definition, outside rollback state.
use crate::{combat::conditions::Predicate, names::Names, registry::entries::Condition};
use mvs_data::{CharData, Value};

#[derive(serde::Deserialize, Debug)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Guard {
    Equipped {
        name: String,
        tag: String,
    },
    HasBuff {
        name: String,
        class: String,
        #[serde(default)]
        exact: bool,
    },
}

const PREFIX: &str = "@guard.";
const EQUIPPED: &str = "equipped";
const BUFF: &str = "has_buff";
const EXACT: &str = "exact_buff";

pub(super) fn identifier(s: &str) -> bool {
    (1..=96).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

pub(super) fn compile(data: &mut CharData, guards: Vec<Guard>) -> Result<(), String> {
    let pawn = &mut data.fighter.pawn;
    if guards.len() + pawn.keys().filter(|k| k.starts_with(PREFIX)).count() > 64 {
        return Err(format!("{}: guards exceeds 64 entries", data.key));
    }
    for (i, g) in guards.into_iter().enumerate() {
        let (name, kind, field, arg) = match g {
            Guard::Equipped { name, tag } => (name, EQUIPPED, "tag", tag.to_ascii_lowercase()),
            Guard::HasBuff { name, class, exact } => (name, if exact { EXACT } else { BUFF }, "class", class),
        };
        for (k, v) in [("name", &name), (field, &arg)] {
            if !identifier(v) {
                return Err(format!(
                    "{}: guards[{i}].{k} expects 1 to 96 ASCII letters, digits or underscores",
                    data.key
                ));
            }
        }
        if kind != EQUIPPED && arg != "Buff_SlowDown_C" {
            return Err(format!("{}: guards[{i}].class unknown shared buff {arg}", data.key));
        }
        let key = format!("{PREFIX}{name}");
        let rule = Value::Obj([(kind.into(), Value::Str(arg))].into_iter().collect());
        if pawn.insert(key, rule).is_some() {
            return Err(format!("{}: guards[{i}].name duplicates {name}", data.key));
        }
    }
    Ok(())
}

pub(super) fn needs_buff(data: &CharData) -> bool {
    data.fighter.pawn.iter().any(|(key, value)| {
        key.starts_with(PREFIX) && value.as_obj().is_some_and(|p| p.contains_key(BUFF) || p.contains_key(EXACT))
    })
}

/// Only for translating native references during package compilation.
/// The native registry remains authoritative for native fighters.
pub const ALIASES: &[(&str, Predicate<&str>)] = &[
    // chars/shaggy/state.rs rock reads exactly the lower-case equipment tag.
    ("RockEquippedCondition_C", Predicate::Equipped("rockmesh")),
    // chars/shaggy/mod.rs extra_hungry uses buff_of (live and exact, no children).
    ("IsExtraHungryPerk_C", Predicate::HasBuff { class: "Buff_Shaggy_ExtraHungry_C", exact: true }),
];

pub(crate) fn bind(names: &mut Names, data: &CharData) {
    if !mvs_data::is_package_key(&data.key) {
        return;
    }
    let owner = names.intern(&data.key);
    for (key, value) in &data.fighter.pawn {
        if !key.starts_with(PREFIX) {
            continue;
        }
        let (kind, arg) = value.as_obj().and_then(|v| v.first()).expect("compiled guard");
        let arg = names.intern(arg.as_str().expect("compiled argument"));
        let predicate = match kind.as_str() {
            EQUIPPED => Predicate::Equipped(arg),
            BUFF | EXACT => Predicate::HasBuff { class: arg, exact: kind == EXACT },
            _ => unreachable!("validated guard"),
        };
        let id = names.intern(key);
        names.conditions.insert((owner, id), Condition::Shared(predicate));
    }
}
