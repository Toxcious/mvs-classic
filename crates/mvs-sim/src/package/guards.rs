//! Stateless branch conditions. The pawn owns their names and arguments, so
//! bind interns them with the rest of the definition, outside rollback state.
use crate::{
    World,
    combat::buffs,
    fighter::{self, FighterId},
    names::Name,
};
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

fn identifier(s: &str) -> bool {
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
        let key = format!("{PREFIX}{name}");
        let rule = Value::Obj([(kind.into(), Value::Str(arg))].into_iter().collect());
        if pawn.insert(key, rule).is_some() {
            return Err(format!("{}: guards[{i}].name duplicates {name}", data.key));
        }
    }
    Ok(())
}

pub(crate) fn lookup(w: &World, f: FighterId, c: Name) -> Option<(&str, Name)> {
    let key = w.names.str(c);
    if !key.starts_with(PREFIX) || !mvs_data::is_package_key(w.names.str(w.fighter(f).ch)) {
        return None;
    }
    let (kind, arg) = w.char_data(f).fighter.pawn.get(key)?.as_obj()?.first()?;
    Some((kind, w.names.get(arg.as_str()?)?))
}

pub(crate) fn check(w: &World, f: FighterId, c: Name) -> Option<bool> {
    let (kind, arg) = lookup(w, f, c)?;
    Some(match kind {
        EQUIPPED => fighter::has_equipped(w, f, arg),
        EXACT => buffs::buff_of(w, f, arg).is_some(),
        BUFF => buffs::has_buff(w, f, arg),
        _ => return None,
    })
}
