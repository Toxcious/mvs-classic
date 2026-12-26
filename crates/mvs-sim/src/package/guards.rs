//! Stateless branch conditions. The pawn owns their names and arguments, so
//! bind interns them with the rest of the definition, outside rollback state.
use super::slots;
use crate::{combat::conditions::Predicate, names::Names, registry::entries::Condition};
use mvs_data::{CharData, Props, Value};

#[derive(serde::Deserialize, Debug)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Guard {
    Perk {
        name: String,
        perk: String,
    },
    Grounded {
        name: String,
    },
    HoldingDown {
        name: String,
    },
    ChargeAtLeast {
        name: String,
        percent: u8,
    },
    Charged {
        name: String,
    },
    Compare {
        name: String,
        slot: String,
        op: String,
        value: slots::Literal,
    },
    All {
        name: String,
        guards: Vec<String>,
    },
    Any {
        name: String,
        guards: Vec<String>,
    },
    Not {
        name: String,
        guard: String,
    },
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

pub(super) fn configured(data: &CharData) -> bool {
    data.fighter.pawn.keys().any(|k| k.starts_with(PREFIX))
}

pub(super) fn identifier(s: &str) -> bool {
    (1..=96).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Perk IDs use the manifest alphabet and length, including hyphens.
pub(super) fn perk_id(id: &str) -> bool {
    (1..=80).contains(&id.len()) && id.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}

pub(super) fn compile(data: &mut CharData, guards: Vec<Guard>) -> Result<(), String> {
    if guards.len() + data.fighter.pawn.keys().filter(|k| k.starts_with(PREFIX)).count() > 64 {
        return Err(format!("{}: guards exceeds 64 entries", data.key));
    }
    for (i, g) in guards.into_iter().enumerate() {
        let path = format!("{}: guards[{i}]", data.key);
        let group = |names: Vec<String>| -> Result<Value, String> {
            if !(1..=8).contains(&names.len()) || names.iter().any(|k| !identifier(k)) {
                return Err(format!("{path}.guards expected 1..8 guard names"));
            }
            Ok(Value::Arr(names.into_iter().map(|n| Value::Str(format!("{PREFIX}{n}"))).collect()))
        };
        let (name, kind, arg) = match g {
            Guard::Perk { name, perk } => {
                if !perk_id(&perk) {
                    return Err(format!("{path}.perk invalid"));
                }
                (name, "perk", Value::Obj([("id".into(), Value::Str(perk))].into()))
            }
            Guard::Grounded { name } => (name, "grounded", Value::Bool(true)),
            Guard::HoldingDown { name } => (name, "holding_down", Value::Bool(true)),
            Guard::ChargeAtLeast { name, percent } => {
                if !(1..=100).contains(&percent) {
                    return Err(format!("{path}.percent expected 1..100"));
                }
                (name, "charge_at_least", Value::Num(f64::from(percent)))
            }
            Guard::Charged { name } => (name, "charged", Value::Bool(true)),
            Guard::Equipped { name, tag } => {
                if !identifier(&tag) {
                    return Err(format!("{path}.tag invalid"));
                }
                (name, EQUIPPED, Value::Str(tag.to_ascii_lowercase()))
            }
            Guard::HasBuff { name, class, exact } => {
                if !identifier(&class) {
                    return Err(format!("{path}.class invalid"));
                }
                (name, if exact { EXACT } else { BUFF }, Value::Str(class))
            }
            Guard::All { name, guards } => (name, "all", group(guards)?),
            Guard::Any { name, guards } => (name, "any", group(guards)?),
            Guard::Not { name, guard } => (name, "not", group(vec![guard])?),
            Guard::Compare { name, slot, op, value } => {
                let field = slots::find(data, &slot).map_err(|why| format!("{path}.slot {why}"))?;
                let v = slots::literal(field, value).map_err(|why| format!("{path}.value {why}"))?;
                if !matches!(op.as_str(), "eq" | "ne")
                    && (field["kind"].as_str() == Some("flag") || !matches!(op.as_str(), "lt" | "le" | "gt" | "ge"))
                {
                    return Err(format!("{path}.op invalid comparison {op}"));
                }
                (
                    name,
                    "compare",
                    Value::Obj(
                        [
                            ("slot".into(), field["slot"].clone()),
                            ("op".into(), Value::Str(op)),
                            ("value".into(), slots::number(v)),
                        ]
                        .into(),
                    ),
                )
            }
        };
        if !identifier(&name) {
            return Err(format!("{path}.name invalid"));
        }
        let key = format!("{PREFIX}{name}");
        let pawn = &mut data.fighter.pawn;
        if pawn.keys().any(|k| k.eq_ignore_ascii_case(&key)) {
            return Err(format!("{path}.name duplicates {name}"));
        }
        pawn.insert(key, Value::Obj([(kind.into(), arg)].into()));
    }
    for key in data.fighter.pawn.keys().filter(|k| k.starts_with(PREFIX)) {
        visit(&data.fighter.pawn, key, &mut Vec::new(), &mut 0).map_err(|why| format!("guards.{key}.guards {why}"))?;
    }
    Ok(())
}

fn visit<'a>(pawn: &'a Props, key: &'a str, path: &mut Vec<&'a str>, visits: &mut usize) -> Result<(), String> {
    if path.contains(&key) {
        return Err(format!("cycle through {key}"));
    }
    *visits += 1;
    if path.len() >= 8 || *visits > 64 {
        return Err(format!("depth exceeds 8 or expanded visits exceed 64 at {key}"));
    }
    let (_, arg) =
        pawn.get(key).and_then(Value::as_obj).and_then(|v| v.first()).ok_or_else(|| format!("unknown guard {key}"))?;
    if let Some(children) = arg.as_arr() {
        path.push(key);
        for child in children {
            visit(pawn, child.as_str().expect("guard"), path, visits)?;
        }
        path.pop();
    }
    Ok(())
}

pub(super) fn perk_name<'a>(owner: &str, name: &'a str) -> &'a str {
    name.strip_prefix(owner).and_then(|id| id.strip_prefix('#')).unwrap_or(name)
}

pub(crate) fn test(w: &crate::World, f: crate::fighter::FighterId, id: crate::names::Name) -> bool {
    match w.names.str(id) {
        super::moves::air::AVAILABLE => return super::moves::air::available(w, f),
        super::moves::air::READY => return w.fighter(f).air.air_attack_available,
        _ => {}
    }
    if let Some(hit) = super::full::predicates::test(w, f, id) {
        return hit;
    }
    let (kind, arg) = w.char_data(f).fighter.pawn[w.names.str(id)].as_obj().expect("guard").first().expect("rule");
    match kind.as_str() {
        "perk" => {
            let perk = arg.as_obj().expect("perk")["id"].as_str().expect("id");
            return usize::try_from(w.fighter(f).id).ok().and_then(|i| w.fixed.perks.get(i)).is_some_and(|ids| {
                ids.iter().any(|&v| perk_name(w.names.str(w.fighter(f).ch), w.names.str(v)) == perk)
            });
        }
        "charged" => return super::moves::sections::charged(w, f),
        "grounded" => return crate::fighter::grounded(w, f),
        "holding_down" => return w.fighter(f).controls.inp.y <= -0.1,
        "charge_at_least" => {
            let percent = crate::math::narrow(arg.as_f64().expect("compiled percent"));
            return super::moves::sections::charge::released_at(w, f, percent / 100.);
        }
        _ => {}
    }
    if let Some(children) = arg.as_arr() {
        let check = |child: &Value| {
            let key = w.names.get(child.as_str().expect("guard")).expect("bound");
            let Condition::Shared(pred) = w.names.conditions[&(w.fighter(f).ch, key)] else { unreachable!() };
            pred.test(w, f)
        };
        return match kind.as_str() {
            "not" => !check(&children[0]),
            "all" => children.iter().all(check),
            "any" => children.iter().any(check),
            _ => unreachable!(),
        };
    }
    let crate::chars::CharState::Package(values) = &w.fighter(f).cs else { return false };
    let p = arg.as_obj().expect("comparison");
    let (a, b) = (values[slots::index(p)], slots::int(p, "value"));
    match p["op"].as_str().expect("operator") {
        "eq" => a == b,
        "ne" => a != b,
        "lt" => a < b,
        "le" => a <= b,
        "gt" => a > b,
        "ge" => a >= b,
        _ => unreachable!(),
    }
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
    super::full::hooks::bind(names, data);
    let owner = names.intern(&data.key);
    for key in [super::moves::air::AVAILABLE, super::moves::air::READY] {
        if data.fighter.pawn.contains_key(key) {
            let id = names.intern(key);
            names.conditions.insert((owner, id), Condition::Shared(Predicate::Package(id)));
        }
    }
    for (key, value) in &data.fighter.pawn {
        if !key.starts_with(PREFIX) {
            continue;
        }
        let (kind, arg) = value.as_obj().and_then(|v| v.first()).expect("compiled guard");
        let arg = names.intern(arg.as_str().unwrap_or(key));
        let predicate = match kind.as_str() {
            EQUIPPED => Predicate::Equipped(arg),
            BUFF | EXACT => Predicate::HasBuff { class: arg, exact: kind == EXACT },
            _ => Predicate::Package(arg),
        };
        let id = names.intern(key);
        names.conditions.insert((owner, id), Condition::Shared(predicate));
    }
}

pub(super) fn classes(d: &CharData) -> impl Iterator<Item = (&str, &str)> {
    d.fighter.pawn.iter().filter_map(|(key, value)| {
        let name = key.strip_prefix(PREFIX)?;
        let (kind, arg) = value.as_obj()?.first()?;
        matches!(kind.as_str(), BUFF | EXACT).then_some((name, arg.as_str()?))
    })
}

#[test]
fn perk_guards_accept_manifest_ids_without_relaxing_guard_names() {
    let owner = "mod.test.guard";
    let guard = |name: &str, perk: &str| {
        super::Definition::new(owner, Default::default())
            .unwrap()
            .with_guards(vec![Guard::Perk { name: name.into(), perk: perk.into() }])
    };
    guard("has_perk", "second-stone").unwrap();
    assert_eq!(perk_name(owner, "mod.test.guard#second-stone"), "second-stone");
    guard("has_perk", &"a".repeat(80)).unwrap();
    for invalid in ["", "has space", "a.b", "a#b", &"a".repeat(81)] {
        assert!(guard("has_perk", invalid).unwrap_err().contains(".perk invalid"));
    }
    assert!(guard("has-perk", "second-stone").unwrap_err().contains(".name invalid"));
}
