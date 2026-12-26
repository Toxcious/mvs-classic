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

#[derive(Debug)]
pub enum Event {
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
    if kind == "charged" {
        return "charged".into();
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
