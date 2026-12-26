//! Only the 16 values live in a snapshot. The bound pawn owns slot order and rules.
use super::{Definition, guards};
use crate::{World, chars::CharState, fighter::FighterId};
use mvs_data::{CharData, Props, Value};
use serde::Deserialize;

pub(super) const KEY: &str = "@state";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Slot {
    name: String,
    kind: String,
    reset: String,
    initial: Literal,
    min: Option<i32>,
    max: Option<i32>,
    on_end: Option<Vec<super::effects::Action>>,
}

#[derive(Clone, Copy, Deserialize, Debug)]
#[serde(untagged)]
pub enum Literal {
    Integer(i32),
    Flag(bool),
}

pub(super) fn number(n: i32) -> Value {
    Value::Num(f64::from(n))
}
pub(super) fn int(p: &Props, key: &str) -> i32 {
    crate::math::dbl::to_int32(p[key].as_f64().expect("compiled integer"))
}
pub(crate) fn index(p: &Props) -> usize {
    usize::try_from(int(p, "slot")).expect("slot")
}
pub(super) fn fields(d: &CharData) -> &[Value] {
    d.fighter.pawn.get(KEY).and_then(Value::as_arr).unwrap_or_default()
}
pub(super) fn find<'a>(d: &'a CharData, name: &str) -> Result<&'a Props, String> {
    fields(d)
        .iter()
        .filter_map(Value::as_obj)
        .find(|p| p["name"].as_str() == Some(name))
        .ok_or_else(|| format!("unknown slot {name}"))
}
pub(super) fn literal(p: &Props, v: Literal) -> Result<i32, String> {
    match (p["kind"].as_str(), v) {
        (Some("flag"), Literal::Flag(b)) => Ok(i32::from(b)),
        (Some("flag"), _) => Err("expected boolean".into()),
        (_, Literal::Integer(n)) if (int(p, "min")..=int(p, "max")).contains(&n) => Ok(n),
        _ => Err("expected integer within slot bounds".into()),
    }
}
impl Definition {
    pub fn with_state(mut self, state: Vec<Slot>, checks: Vec<super::Guard>) -> Result<Self, String> {
        let d = std::sync::Arc::make_mut(&mut self.0);
        // The inline CharState array must fit the native rollback snapshot.
        if super::full::active(d) || state.len() > 16 || d.fighter.pawn.contains_key(KEY) {
            return Err("state expects one list of up to 16 slots".into());
        }
        let mut names = std::collections::BTreeSet::new();
        let mut rows = Vec::new();
        for (i, s) in state.iter().enumerate() {
            if !guards::identifier(&s.name) || !names.insert(s.name.to_ascii_lowercase()) {
                return Err(format!("state[{i}].name invalid or duplicate"));
            }
            if !matches!(s.reset.as_str(), "stock_loss" | "match_start") {
                return Err(format!("state[{i}].reset expected stock_loss or match_start"));
            }
            let (lo, hi) = match (s.kind.as_str(), s.min, s.max) {
                ("counter" | "meter" | "uses", Some(a), Some(b)) if a <= b => (a, b),
                ("timer" | "meter" | "cooldown" | "uses", None, Some(b @ 1..)) => (0, b),
                ("flag", None, None) => (0, 1),
                _ => return Err(format!("state[{i}].kind invalid or incompatible min/max bounds")),
            };
            let mut p: Props = [
                ("name".into(), Value::Str(s.name.clone())),
                ("kind".into(), Value::Str(s.kind.clone())),
                ("reset".into(), Value::Str(s.reset.clone())),
                ("min".into(), number(lo)),
                ("max".into(), number(hi)),
                ("slot".into(), number(i32::try_from(i).expect("bounded"))),
            ]
            .into();
            let initial = literal(&p, s.initial).map_err(|why| format!("state[{i}].initial {why}"))?;
            p.insert("initial".into(), number(initial));
            rows.push(Value::Obj(p));
        }
        if !rows.is_empty() {
            d.fighter.pawn.insert(KEY.into(), Value::Arr(rows));
        }
        guards::compile(d, checks)?;
        for (i, s) in state.iter().enumerate() {
            if let Some(actions) = &s.on_end {
                if !matches!(s.kind.as_str(), "timer" | "cooldown") {
                    return Err(format!("state[{i}].on_end requires timer"));
                }
                let rows = super::effects::state_list(d, actions).map_err(|e| format!("state[{i}].on_end{e}"))?;
                let Value::Arr(fields) = d.fighter.pawn.get_mut(KEY).expect("slots") else { unreachable!() };
                let Value::Obj(p) = &mut fields[i] else { unreachable!() };
                p.insert("on_end".into(), rows);
            }
        }
        Ok(self)
    }
}

pub(crate) fn reset(w: &mut World, f: FighterId, stock: bool) {
    super::moves::air::reset(w, f);
    super::script::revert(w, f);
    super::script::reset(&mut w.fighter_mut(f).cs, stock);
    super::full::travel::reset(w, f);
    let data = w.data.clone();
    let slots = fields(&data.chars[w.names.str(w.fighter(f).ch)]);
    if slots.is_empty() {
        return;
    }
    let cs = &mut w.fighter_mut(f).cs;
    if !matches!(cs, CharState::Package(_)) {
        *cs = CharState::Package(Default::default());
    }
    let CharState::Package(values) = cs else { unreachable!() };
    for (i, s) in slots.iter().enumerate() {
        let p = s.as_obj().expect("slot");
        if !stock || p["reset"].as_str() == Some("stock_loss") {
            values[i] = int(p, "initial");
        }
    }
}

pub(super) fn change(w: &mut World, f: FighterId, p: &Props, source: &str) {
    let slot = index(p);
    let CharState::Package(values) = &w.fighter(f).cs else { return };
    let n = int(p, "value");
    let new = match p["op"].as_str().expect("op") {
        "cycle" => {
            if values[slot] == int(p, "max") {
                int(p, "min")
            } else {
                values[slot] + 1
            }
        }
        "add" => values[slot].saturating_add(n).clamp(int(p, "min"), int(p, "max")),
        "pick" => {
            let draw = crate::math::to_int32(w.random_int(crate::real(n)));
            let row = p["choices"]
                .as_arr()
                .expect("choices")
                .iter()
                .filter_map(Value::as_obj)
                .find(|c| draw < int(c, "end"))
                .expect("draw below total");
            int(row, "value")
        }
        _ => n,
    };
    if let CharState::Package(values) = &mut w.fighter_mut(f).cs {
        let old = std::mem::replace(&mut values[slot], new);
        super::debug::note(w, f, || super::debug::Event::Write {
            slot,
            old,
            new,
            source: source.into(),
            op: p["op"].as_str().expect("op").into(),
        });
    }
}

pub(crate) fn tick(w: &mut World, f: FighterId) {
    let owner = w.fighter(f);
    if !matches!(owner.cs, CharState::Package(_)) || w.scratch.closed || owner.life.dead > 0. || owner.hit.hitpause > 0.
    {
        return;
    }
    let data = w.data.clone();
    let slots = fields(&data.chars[w.names.str(owner.ch)]);
    let CharState::Package(values) = &mut w.fighter_mut(f).cs else { unreachable!() };
    let mut due = [None; 16];
    for (i, s) in slots.iter().enumerate() {
        let p = s.as_obj().expect("slot");
        if matches!(p["kind"].as_str(), Some("timer" | "cooldown")) && values[i] > 0 {
            values[i] -= 1;
            if values[i] == 0 {
                due[i] = Some(p);
            }
        }
    }
    for timer in due.into_iter().flatten() {
        let name = timer["name"].as_str().expect("timer");
        super::debug::note(w, f, || super::debug::Event::Expired { slot: index(timer) });
        super::script::queue(w, f, 6, super::script::key(name));
        if let Some(rows) = timer.get("on_end") {
            super::effects::apply_from(w, f, rows, name);
        }
    }
}

pub(crate) fn hit(
    w: &mut World,
    owner: Option<FighterId>,
    vic: FighterId,
    damage: crate::Real,
    event: mvs_script::Event,
) {
    if owner == Some(vic) || damage <= 0. {
        return;
    }
    super::script::links::interrupt(w, vic);
    let v = w.fighter(vic);
    let credit = !v.life.is_minion && owner.is_some_and(|o| w.fighter(o).team.team != v.team.team);
    let taken = v.life.dead <= 0. && matches!(v.cs, CharState::Package(_));
    let given =
        owner.filter(|&f| credit && w.fighter(f).life.dead <= 0. && matches!(w.fighter(f).cs, CharState::Package(_)));
    if let Some(f) = given {
        super::effects::fire(w, f, super::effects::GIVEN);
    }
    if taken {
        super::effects::fire(w, vic, super::effects::TAKEN);
    }
    if let Some(f) = given {
        super::script::given(w, f, damage, event);
    }
    if taken {
        super::script::taken(w, vic, damage, event);
    }
}

/// Lab reads the displayed snapshot without advancing a condition or drawing a random number.
#[derive(Debug, PartialEq, Eq)]
pub enum Reading<'a> {
    Slot { name: &'a str, value: i32, min: i32, max: i32, stock: bool, paused: bool },
    Guard { name: &'a str, pass: bool },
}

pub fn inspect(w: &World, f: FighterId) -> Vec<Reading<'_>> {
    let owner = w.fighter(f);
    let mut out = Vec::new();
    if let CharState::Package(values) = &owner.cs {
        for (i, s) in fields(w.char_data(f)).iter().enumerate() {
            let p = s.as_obj().expect("slot");
            out.push(Reading::Slot {
                name: p["name"].as_str().expect("name"),
                value: values[i],
                min: int(p, "min"),
                max: int(p, "max"),
                stock: p["reset"].as_str() == Some("stock_loss"),
                paused: matches!(p["kind"].as_str(), Some("timer" | "cooldown"))
                    && values[i] > 0
                    && (w.scratch.closed || owner.life.dead > 0. || owner.hit.hitpause > 0.),
            });
        }
    }
    // The guards in the order the package declares them.
    for key in w.char_data(f).fighter.pawn.keys() {
        if let Some(name) = key.strip_prefix("@guard.")
            && let Some(id) = w.names.get(key)
            && let Some(crate::registry::entries::Condition::Shared(pred)) = w.names.conditions.get(&(owner.ch, id))
        {
            out.push(Reading::Guard { name, pass: pred.test(w, f) });
        }
    }
    out
}

/// Display values from the same snapshot used for the pose.
pub struct Gauge<'a> {
    pub name: &'a str,
    pub kind: &'a str,
    pub current: i32,
    pub max: i32,
}
pub fn gauges(w: &World, f: FighterId) -> Vec<Gauge<'_>> {
    let CharState::Package(values) = &w.fighter(f).cs else { return Vec::new() };
    fields(w.char_data(f))
        .iter()
        .filter_map(|row| {
            let p = row.as_obj()?;
            let kind = p["kind"].as_str()?;
            matches!(kind, "meter" | "cooldown" | "uses").then(|| Gauge {
                name: p["name"].as_str().expect("slot"),
                kind,
                current: values[index(p)],
                max: int(p, "max"),
            })
        })
        .collect()
}
