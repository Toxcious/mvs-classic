//! The port's own Gauntlet mode in the record: the World's `rest` key `gauntlet` (the run, `mvs_sim::modes::
//! gauntlet::GauntletRun`), present only in a World with a Gauntlet run. The oracle has no Gauntlet mode: these keys
//! are the Rust writer's alone, and a Gauntlet trace's baseline is the Rust side's own record.

use mvs_sim::modes::gauntlet::{CardId, Draft, Event, GauntletRun, Phase};
use mvs_sim::world::World;
use mvs_trace::{Obj, Value};

use crate::conv::{Plain, named_enum, plain_struct};
use crate::cx::{Lx, Wx};

impl Plain for CardId {
    fn to_value(&self, _: &Wx) -> Value {
        Value::Num(f64::from(self.0))
    }
    fn load_value(&mut self, v: &Value, l: &mut Lx) {
        if let Some(c) = Self::from_value(v, l) {
            *self = c;
        }
    }
    fn from_value(v: &Value, l: &mut Lx) -> Option<Self> {
        let n = i32::from_value(v, l)?;
        match u16::try_from(n) {
            Ok(id) => Some(CardId(id)),
            Err(_) => {
                l.miss(format_args!("a card id {n} (no rule to read it)"));
                None
            }
        }
    }
}

named_enum!(Phase, "Gauntlet phase", [
    Phase::Fight => "fight",
    Phase::Clear => "clear",
    Phase::Draft => "draft",
    Phase::Shop => "shop",
    Phase::Countdown => "countdown",
    Phase::Won => "won",
    Phase::Fell => "fell",
]);

named_enum!(Event, "Gauntlet event", [
    Event::ItemRain => "itemRain",
    Event::BombRain => "bombRain",
    Event::ProjectileParty => "projectileParty",
    Event::BlackHole => "blackHole",
    Event::IceRink => "iceRink",
    Event::Wind => "wind",
    Event::RisingLava => "risingLava",
    Event::LowGravity => "lowGravity",
    Event::Featherweight => "featherweight",
    Event::Ghosts => "ghosts",
    Event::Flood => "flood",
]);

plain_struct!(Draft { "cards" = cards, "opened" = opened });

plain_struct!(GauntletRun {
    "banishes" = banishes,
    "begun" = begun,
    "build" = build,
    "draft" = draft,
    "endTick" = end_tick,
    "event" = event,
    "gold" = gold,
    "level" = level,
    "phase" = phase,
    "picks" = picks,
    "player" = player,
    "quota" = quota,
    "rerolls" = rerolls,
    "rungOut" = rung_out,
    "score" = score,
    "wave" = wave,
    "xp" = xp,
});

/// The World's rest key of a Gauntlet run (none outside one).
pub fn rest_put(w: &World, x: &Wx, o: &mut Vec<(&'static str, Value)>) {
    if let Some(run) = &w.gauntlet {
        o.push(("gauntlet", run.to_value(x)));
    }
}

/// [`rest_put`]'s inverse: the run's state where the World has a run.
pub fn rest_load(w: &mut World, ob: &Obj, l: &mut Lx) {
    let v = ob.get("gauntlet");
    if v.is_some() != w.gauntlet.is_some() {
        l.miss(format_args!("the Gauntlet run in the record {}, in the World {}", v.is_some(), w.gauntlet.is_some()));
    }
    if let (Some(v), Some(run)) = (v, w.gauntlet.as_deref_mut()) {
        l.at("gauntlet", |l| run.load_value(v, l));
    }
}
