//! The port's own Gauntlet mode in the record: the World's `rest` key `gauntlet` (the run, `mvs_sim::modes::
//! gauntlet::GauntletRun`), present only in a World with a Gauntlet run. The oracle has no Gauntlet mode: these keys
//! are the Rust writer's alone, and a Gauntlet trace's baseline is the Rust side's own record.

use mvs_sim::modes::gauntlet::{
    CardId, Chest, Draft, Elite, EnemyTier, Event, GauntletRun, Phase, Rarity, RelicId, RunStats, Seams, Shop,
    ShopSlot, Stock, Theme,
};
use mvs_sim::world::World;
use mvs_trace::{Obj, Value};

use crate::conv::{Plain, Rec, named_enum, plain_struct, text};
use crate::cx::{Lx, Wx};

/// An id of a catalogue's row (a card's, a relic's): a number.
fn id_from(v: &Value, l: &mut Lx, what: &str) -> Option<u16> {
    let n = i32::from_value(v, l)?;
    match u16::try_from(n) {
        Ok(id) => Some(id),
        Err(_) => {
            l.miss(format_args!("a {what} id {n} (no rule to read it)"));
            None
        }
    }
}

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
        id_from(v, l, "card").map(CardId)
    }
}

impl Plain for RelicId {
    fn to_value(&self, _: &Wx) -> Value {
        Value::Num(f64::from(self.0))
    }
    fn load_value(&mut self, v: &Value, l: &mut Lx) {
        if let Some(c) = Self::from_value(v, l) {
            *self = c;
        }
    }
    fn from_value(v: &Value, l: &mut Lx) -> Option<Self> {
        id_from(v, l, "relic").map(RelicId)
    }
}

named_enum!(Rarity, "card rarity", [
    Rarity::Common => "common",
    Rarity::Rare => "rare",
    Rarity::Epic => "epic",
    Rarity::Legendary => "legendary",
    Rarity::Cursed => "cursed",
    Rarity::Evolution => "evolution",
]);

named_enum!(Elite, "Gauntlet elite", [
    Elite::HeavyHitters => "heavyHitters",
    Elite::ShieldsUp => "shieldsUp",
    Elite::IceCharge => "iceCharge",
    Elite::FreezeTouch => "freezeTouch",
    Elite::Giant => "giant",
    Elite::AbilityFrenzy => "abilityFrenzy",
    Elite::DoubleDamage => "doubleDamage",
]);

named_enum!(Theme, "Gauntlet theme", [
    Theme::Horde => "horde",
    Theme::Swarm => "swarm",
    Theme::GiantPair => "giantPair",
]);

/// An enemy's tier: "plain", "boss", or its elite's name.
impl Plain for EnemyTier {
    fn to_value(&self, x: &Wx) -> Value {
        Value::Str(match self {
            EnemyTier::Plain => "plain".to_owned(),
            EnemyTier::Boss => "boss".to_owned(),
            EnemyTier::Elite(e) => Rec::<String>::put(e, x),
        })
    }
    fn load_value(&mut self, v: &Value, l: &mut Lx) {
        if let Some(t) = Self::from_value(v, l) {
            *self = t;
        }
    }
    fn from_value(v: &Value, l: &mut Lx) -> Option<Self> {
        match text(v, l)? {
            "plain" => Some(EnemyTier::Plain),
            "boss" => Some(EnemyTier::Boss),
            e => <Elite as Rec<String>>::make(&e.to_owned(), l).map(EnemyTier::Elite),
        }
    }
}

/// A shop slot's stock: its name, a relic's or a card's with its id after a space ("card 12").
impl Plain for Stock {
    fn to_value(&self, _: &Wx) -> Value {
        Value::Str(match self {
            Stock::Reroll => "reroll".to_owned(),
            Stock::Banish => "banish".to_owned(),
            Stock::Heal => "heal".to_owned(),
            Stock::SecondWind => "secondWind".to_owned(),
            Stock::Relic(id) => format!("relic {}", id.0),
            Stock::Card(id) => format!("card {}", id.0),
        })
    }
    fn load_value(&mut self, v: &Value, l: &mut Lx) {
        if let Some(t) = Self::from_value(v, l) {
            *self = t;
        }
    }
    fn from_value(v: &Value, l: &mut Lx) -> Option<Self> {
        let s = text(v, l)?;
        let id = |rest: &str| rest.parse::<u16>().ok();
        let stock = match s.split_once(' ') {
            None => match s {
                "reroll" => Some(Stock::Reroll),
                "banish" => Some(Stock::Banish),
                "heal" => Some(Stock::Heal),
                "secondWind" => Some(Stock::SecondWind),
                _ => None,
            },
            Some(("relic", rest)) => id(rest).map(|n| Stock::Relic(RelicId(n))),
            Some(("card", rest)) => id(rest).map(|n| Stock::Card(CardId(n))),
            Some(_) => None,
        };
        if stock.is_none() {
            l.miss(format_args!("{s:?} is not a shop stock"));
        }
        stock
    }
}

plain_struct!(ShopSlot { "bought" = bought, "price" = price, "stock" = stock });
plain_struct!(Shop { "opened" = opened, "slots" = slots });
plain_struct!(Chest { "at" = at, "dropped" = dropped });
plain_struct!(RunStats {
    "bestCombo" = best_combo,
    "bosses" = bosses,
    "damageDealt" = damage_dealt,
    "elites" = elites,
    "noHitWaves" = no_hit_waves,
    "ringOuts" = ring_outs,
});
plain_struct!(Seams { "dodgeFrenzy" = dodge_frenzy, "knockback" = knockback, "moonJump" = moon_jump });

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

plain_struct!(Draft { "cards" = cards, "floor" = floor, "opened" = opened });

plain_struct!(GauntletRun {
    "addsAt" = adds_at,
    "banished" = banished,
    "banishes" = banishes,
    "begun" = begun,
    "build" = build,
    "chests" = chests,
    "draft" = draft,
    "drops" = drops,
    "endTick" = end_tick,
    "enemies" = enemies,
    "event" = event,
    "eventAt" = event_at,
    "eventEnd" = event_end,
    "gold" = gold,
    "goldPart" = gold_part,
    "gone" = gone,
    "hit" = hit,
    "horde" = horde,
    "itemsNext" = items_next,
    "level" = level,
    "nextSpawn" = next_spawn,
    "out" = out,
    "phase" = phase,
    "phaseAt" = phase_at,
    "picks" = picks,
    "player" = player,
    "points" = points,
    "quota" = quota,
    "relics" = relics,
    "rerolls" = rerolls,
    "rerollsBought" = rerolls_bought,
    "rungOut" = rung_out,
    "score" = score,
    "seams" = seams,
    "secondWind" = second_wind,
    "secondWindUsed" = second_wind_used,
    "shop" = shop,
    "spawned" = spawned,
    "stats" = stats,
    "theme" = theme,
    "tiers" = tiers,
    "wave" = wave,
    "xp" = xp,
    "xpPart" = xp_part,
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

/// A trace match's late start (its spec's `gauntletFrom`: `{"wave": n, "level": n, "gold": n, "secondWind": b}`),
/// read where the World of a trace is made (`world_for`), so the match reaches a late wave's elites, events, boss
/// and shop in a short run (`mvs_sim::modes::gauntlet::start_at`; Second Wind held where `secondWind`). The game has
/// no such setting. Nothing without the key.
pub fn from_spec(w: &mut World, spec: &serde_json::Value) {
    let s = &spec["gauntletFrom"];
    let n = |k: &str| s[k].as_i64().and_then(|v| i32::try_from(v).ok());
    if let Some(wave) = n("wave") {
        mvs_sim::modes::gauntlet::start_at(w, wave, n("level").unwrap_or(0), n("gold").unwrap_or(0));
        if let Some(r) = w.gauntlet.as_deref_mut() {
            r.second_wind = s["secondWind"].as_bool() == Some(true);
        }
    }
}
