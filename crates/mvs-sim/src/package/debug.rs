//! Opt-in package diagnostics. As with the bot log, observe only a tool's
//! step on this thread. Nothing here is copied into the world or its hash.
use super::slots;
use crate::{InputState, World, fighter::FighterId};
use std::{cell::RefCell, collections::BTreeMap};

#[derive(Debug, Clone)]
pub struct Move {
    pub frames: u16,
    pub windows: BTreeMap<String, [f64; 2]>,
    pub cancels: Vec<Cancel>,
}
#[derive(Debug, Clone)]
pub struct Cancel {
    pub window: String,
    pub target: String,
    pub button: String,
    pub direction: String,
    pub guards: Vec<String>,
}
pub type Moves = BTreeMap<String, Move>;

/// Called only on the already validated move source.
pub fn describe(source: &str) -> Result<Moves, String> {
    super::moves::describe(source)
}

fn local_name<'a>(montage: &'a str, id: &str) -> &'a str {
    montage.strip_prefix('@').and_then(|s| s.strip_prefix(id)).and_then(|s| s.strip_prefix('.')).unwrap_or(montage)
}

impl super::Definition {
    /// One diagnostic entry per distinct attack root. Input variants sharing
    /// the same montage share its position in the inspector and trial log.
    pub fn simulation_moves(&self) -> Moves {
        let fighter = &self.0.fighter;
        let mut moves = Moves::new();
        for key in ["AttacksNormalGround", "AttacksNormalAir", "AttacksSpecialGround", "AttacksSpecialAir"] {
            let Some(rows) = fighter.pawn.get(key).and_then(mvs_data::Value::as_arr) else { continue };
            for row in rows {
                let Some(name) = row.as_obj().and_then(|p| p.get("AttackMontage")).and_then(mvs_data::Value::as_str)
                else {
                    continue;
                };
                let Some(montage) = fighter.montages.get(name) else { continue };
                // This display counter saturates for clips longer than a u16 can show.
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let frames = ((montage.length * 60.).ceil() as u16).max(1);
                moves.insert(
                    local_name(name, &self.0.key).to_owned(),
                    Move { frames, windows: BTreeMap::new(), cancels: Vec::new() },
                );
            }
        }
        moves
    }
}

/// Both tools report the same name whether the montage was authored
/// directly or qualified by the short move compiler.
pub fn move_details<'a>(
    w: &'a World,
    f: FighterId,
    montage: &'a str,
    moves: Option<&'a Moves>,
) -> Option<(&'a str, &'a Move)> {
    let name = local_name(montage, w.names.str(w.fighter(f).ch));
    let data = moves.and_then(|m| m.get(name)).or_else(|| super::script::borrowed_details(w, f, montage))?;
    Some((name, data))
}

#[derive(Debug)]
pub enum Event {
    Script { phase: String, fuel: u32, issue: Option<String> },
    Write { slot: usize, old: i32, new: i32, source: String, op: String },
    Spawn { actor: String },
    Aim { degrees: f32 },
    Dropped { actor: String, limit: usize },
    Expired { slot: usize },
}

struct Sink {
    world: *const World,
    fighter: FighterId,
    events: Vec<Event>,
}
thread_local! {
    static LOG:RefCell<Option<Sink>>=const{RefCell::new(None)};
}

pub(super) fn note(w: &World, f: FighterId, event: impl FnOnce() -> Event) {
    LOG.with_borrow_mut(|log| {
        if let Some(s) = log
            && s.fighter == f
            && std::ptr::eq(s.world, w)
        {
            s.events.push(event());
        }
    });
}

/// Filter out predictions in cloned worlds. Restore the previous sink even on unwind.
pub fn step(w: &mut World, inputs: &[InputState], f: FighterId) -> Vec<Event> {
    struct Restore(Option<Sink>);
    impl Drop for Restore {
        fn drop(&mut self) {
            LOG.set(self.0.take());
        }
    }
    let _reset = Restore(LOG.replace(Some(Sink { world: w, fighter: f, events: Vec::new() })));
    w.step(inputs);
    LOG.take().expect("active log").events
}

pub fn kind(w: &World, f: FighterId, slot: usize) -> &str {
    slots::fields(w.char_data(f))[slot].as_obj().expect("slot")["kind"].as_str().expect("kind")
}

pub fn expression(w: &World, f: FighterId, name: &str) -> String {
    let data = w.char_data(f);
    let (kind, arg) = data.fighter.pawn[&format!("@guard.{name}")].as_obj().expect("guard").first().expect("rule");
    if matches!(kind.as_str(), "charged" | "grounded" | "holding_down") {
        return kind.to_owned();
    }
    if kind == "perk" {
        return format!("perk({})", arg.as_obj().expect("perk")["id"].as_str().expect("id"));
    }
    if kind == "charge_at_least" {
        return format!("charge >= {}%", arg.as_f64().expect("compiled percent"));
    }
    if let Some(list) = arg.as_arr() {
        let keys: Vec<_> = list.iter().filter_map(|s| s.as_str()).map(|s| s.trim_start_matches("@guard.")).collect();
        return match kind.as_str() {
            "not" => format!("!{}", keys[0]),
            "all" => keys.join(" && "),
            _ => keys.join(" || "),
        };
    }
    if let Some(p) = arg.as_obj() {
        let slot = slots::fields(data)[slots::index(p)].as_obj().expect("slot");
        let op = match p["op"].as_str().expect("op") {
            "eq" => "==",
            "ne" => "!=",
            "lt" => "<",
            "le" => "<=",
            "gt" => ">",
            "ge" => ">=",
            _ => unreachable!(),
        };
        let v = slots::int(p, "value");
        let value = if slot["kind"].as_str() == Some("flag") { (v != 0).to_string() } else { v.to_string() };
        return format!("{} {op} {value}", slot["name"].as_str().expect("name"));
    }
    format!("{kind}({})", arg.as_str().expect("tag or class"))
}
