//! The port's own Chaos Wheel rule in the record: the set-up's `wheel` (`{pool, seconds, warn}`) and the World's
//! `rest` key `wheel` (`mvs_sim::world::wheel::WheelState`), present only in a World whose set-up has a wheel. The
//! oracle has no wheel: these keys are the Rust writer's alone, and a wheel trace's baseline is the Rust side's own
//! record.

use mvs_sim::setup::Wheel;
use mvs_sim::world::World;
use mvs_sim::world::wheel::{WheelSaved, WheelState};
use mvs_sim::world::wheel_combat::{Combat, Cue, Damage, Player};
use mvs_sim::world::wheel_risk::{Moves, Outcome, Player as RiskPlayer, Risk, Timed};
use mvs_trace::{Obj, Value};

use crate::conv::{Plain, plain_struct};
use crate::cx::{Lx, Wx};

plain_struct!(WheelSaved { "air" = air, "gravity" = gravity, "held" = held });

plain_struct!(Damage { "tick" = tick, "amount" = amount });
plain_struct!(Cue { "slot" = slot, "kind" = kind, "tick" = tick, "x" = x, "y" = y });
plain_struct!(Player {
    "target" = target,
    "markedAt" = marked_at,
    "revengeReady" = revenge_ready,
    "stealReady" = steal_ready,
    "charge" = charge,
    "recent" = recent,
    "shieldUntil" = shield_until,
    "breakerReady" = breaker_ready,
    "overload" = overload,
    "breaker" = breaker,
});
plain_struct!(Combat {
    "players" = players,
    "seventh" = seventh,
    "seventhAt" = seventh_at,
    "cues" = cues,
});

plain_struct!(Timed {
    "fuseAt" = fuse_at,
    "rollAt" = roll_at,
    "face" = face,
    "debt" = debt,
    "borrowed" = borrowed,
    "paidAt" = paid_at,
});
plain_struct!(Moves {
    "poseUntil" = pose_until,
    "showReady" = show_ready,
    "doubled" = doubled,
    "tricks" = tricks,
    "trickAt" = trick_at,
    "casts" = casts,
    "firstCast" = first_cast,
    "firstActor" = first_actor,
    "pending" = pending,
});
plain_struct!(RiskPlayer { "timed" = timed, "moves" = moves });
plain_struct!(Outcome {
    "slot" = slot, "until" = until, "burst" = burst, "face" = face, "paid" = paid, "owed" = owed,
});
plain_struct!(Risk { "players" = players, "seed" = seed, "results" = results });

plain_struct!(WheelState {
    "also" = also,
    "alsoNext" = also_next,
    "bag" = bag,
    "changeAt" = change_at,
    "current" = current,
    "from" = from,
    "items" = items,
    "next" = next,
    "over" = over,
    "recent" = recent,
    "rng" = rng,
    "saved" = saved,
});

/// A set-up's `wheel` as a header holds it.
pub fn setup_of(v: &serde_json::Value) -> Result<Wheel, String> {
    let m: mvs_trace::WheelSpec = serde_json::from_value(v.clone()).map_err(|e| format!("wheel: {e}"))?;
    let chaos = match m.chaos.as_deref() {
        None => mvs_mutators::ChaosRate::Normal,
        Some(k) => mvs_mutators::ChaosRate::from_key(k).ok_or_else(|| format!("wheel: chaos {k}"))?,
    };
    let (seconds, warn) = (mvs_sim::math::narrow(m.seconds), mvs_sim::math::narrow(m.warn));
    Ok(Wheel { pool: m.pool, seconds, warn, chaos, two: m.two })
}

/// [`setup_of`]'s inverse.
pub fn setup_put(w: &Wheel) -> serde_json::Value {
    let chaos = (w.chaos != mvs_mutators::ChaosRate::Normal).then(|| w.chaos.key().to_owned());
    let (seconds, warn) = (f64::from(w.seconds), f64::from(w.warn));
    let spec = mvs_trace::WheelSpec { pool: w.pool.clone(), seconds, warn, chaos, two: w.two };
    serde_json::to_value(spec).expect("a wheel writes")
}

/// The World's rest key of the rule (none without a wheel).
pub fn rest_put(w: &World, x: &Wx, o: &mut Vec<(&'static str, Value)>) {
    if let Some(st) = &w.wheel {
        o.push(("wheel", st.to_value(x)));
        if !st.combat.players.is_empty() {
            o.push(("wheelCombat", st.combat.to_value(x)));
        }
        if !st.risk.players.is_empty() || !st.risk.results.is_empty() {
            o.push(("wheelRisk", st.risk.to_value(x)));
        }
    }
}

/// [`rest_put`]'s inverse: the rule's state where the World has a wheel.
pub fn rest_load(w: &mut World, ob: &Obj, l: &mut Lx) {
    let v = ob.get("wheel");
    if v.is_some() != w.wheel.is_some() {
        l.miss(format_args!("the wheel in the record {}, in the World {}", v.is_some(), w.wheel.is_some()));
    }
    if let (Some(v), Some(st)) = (v, w.wheel.as_mut()) {
        l.at("wheel", |l| st.load_value(v, l));
        if let Some(combat) = ob.get("wheelCombat") {
            l.at("wheelCombat", |l| st.combat.load_value(combat, l));
        } else {
            st.combat = Combat::default();
        }
        if let Some(risk) = ob.get("wheelRisk") {
            l.at("wheelRisk", |l| st.risk.load_value(risk, l));
        } else {
            // An idle frame still needs the match seed for its next High Roller window.
            st.risk.players.clear();
            st.risk.results.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wheel_reads_back() {
        let mut w = Wheel::of(vec!["Mutator_Giant".to_owned()]);
        assert_eq!(setup_of(&setup_put(&w)), Ok(w.clone()));
        w.chaos = mvs_mutators::ChaosRate::Rare;
        w.two = true;
        assert_eq!(setup_of(&setup_put(&w)), Ok(w));
    }

    #[test]
    fn risk_round_trip_clears_the_players_but_keeps_the_seed_between_windows() {
        use mvs_sim::setup::{MatchPlayer, MatchSetup};
        use mvs_sim::state::hash_of;

        let player = |c: &str| MatchPlayer { character: Some(c.to_owned()), ..MatchPlayer::default() };
        let setup = MatchSetup {
            players: vec![player("shaggy"), player("superman")],
            wheel: Some(Wheel::of(vec!["Chaos_HighRoller".to_owned()])),
            ..MatchSetup::default()
        };
        let Some(mut h) = crate::harness::fresh(&setup, 73) else { return };
        h.step_recorded();
        let Value::Obj(idle) = h.record().world.rest else { panic!("world rest") };
        assert!(idle.get("wheelRisk").is_none());

        mvs_sim::world::wheel::change_to(&mut h.w, Some(0));
        let risk = &mut h.w.wheel.as_mut().unwrap().risk;
        risk.players[0].timed = Timed { fuse_at: 21, roll_at: 45, face: 3, borrowed: 32.5, debt: 4.0, paid_at: 16 };
        risk.players[1].moves = Moves {
            pose_until: 37,
            show_ready: 81,
            doubled: true,
            tricks: 2,
            trick_at: 18,
            casts: vec![3, 5],
            first_cast: 3,
            first_actor: 7,
            pending: true,
        };
        risk.results.push(Outcome { slot: 1, until: 27, face: 6, ..Outcome::default() });
        let expected = hash_of(risk);
        let Value::Obj(active) = h.record().world.rest else { panic!("world rest") };
        let mut l = Lx::new(&h.w, &h.book);
        rest_load(&mut h.w, &idle, &mut l);
        let risk = &mut h.w.wheel.as_mut().unwrap().risk;
        assert!(risk.players.is_empty());
        assert_eq!(risk.seed, 73);
        risk.seed = 0;
        rest_load(&mut h.w, &active, &mut l);
        assert!(l.misses.is_empty(), "the load missed {:?}", l.misses);
        assert_eq!(hash_of(&h.w.wheel.as_ref().unwrap().risk), expected);
    }
}
