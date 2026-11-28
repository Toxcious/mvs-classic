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
    "banished" = banished,
    "banishes" = banishes,
    "begun" = begun,
    "build" = build,
    "draft" = draft,
    "endTick" = end_tick,
    "enemies" = enemies,
    "event" = event,
    "gold" = gold,
    "goldPart" = gold_part,
    "gone" = gone,
    "level" = level,
    "nextSpawn" = next_spawn,
    "out" = out,
    "phase" = phase,
    "phaseAt" = phase_at,
    "picks" = picks,
    "player" = player,
    "points" = points,
    "quota" = quota,
    "rerolls" = rerolls,
    "rungOut" = rung_out,
    "score" = score,
    "spawned" = spawned,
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

// ---- headless runs (the tuning arena `gauntlet-arena` and the tests)

/// A Gauntlet set-up with a bot in the player's seat at `level` (the tuning arena's, the tests' and the trace's
/// player; the game's player is the local one, `mvs_sim::modes::gauntlet::setup`). A run's data, World and step are
/// the Waves runs' (`crate::waves`).
pub fn bot_setup(character: &str, level: i32, cast: Vec<String>) -> mvs_sim::setup::MatchSetup {
    let player = mvs_sim::setup::MatchPlayer {
        character: Some(character.to_owned()),
        difficulty: Some(mvs_sim::real(level)),
        ..mvs_sim::setup::MatchPlayer::default()
    };
    let mut s = mvs_sim::modes::gauntlet::setup(player, cast);
    s.players[0].bot = true;
    s
}
