//! Pay at montage start, never once per iteration of section zero. Both
//! selection paths read the same row. The same native counters reset on
//! landing, wall slide and respawn.
use super::*;
use crate::{
    World,
    fighter::{self, FighterId},
    names::Name,
};

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum Capacity {
    Count(u16),
    Mode(String),
}

pub(crate) const AVAILABLE: &str = "@air.available";
pub(crate) const READY: &str = "@air.ready";
const CAP: &str = "@air.max";

pub(super) fn configure(d: &mut CharData, cap: Option<&Capacity>) -> Result<(), String> {
    let value = match cap {
        None => return Ok(()),
        Some(Capacity::Count(n)) => f64::from(*n),
        Some(Capacity::Mode(m)) if m == "unlimited" => -1.,
        Some(Capacity::Mode(m)) => return Err(format!("air_specials {m:?} expected an unsigned count or unlimited")),
    };
    d.fighter.pawn.insert(CAP.into(), Value::Num(value));
    Ok(())
}
pub(crate) fn reset(w: &mut World, f: FighterId) {
    if let Some(n) = w.char_data(f).fighter.pawn.get(CAP).and_then(Value::as_f64) {
        // Keep the cue in step with the package allowance. Unlimited
        // does not accumulate a counter in the first place.
        w.fighter_mut(f).air.air_special_max_set = Some(if n < 0. { f32::MAX } else { crate::math::narrow(n) });
    }
}
pub(crate) fn unlimited(w: &World, f: FighterId) -> bool {
    w.char_data(f).fighter.pawn.get(CAP).and_then(Value::as_f64) == Some(-1.)
}
pub(crate) fn available(w: &World, f: FighterId) -> bool {
    !w.fighter(f).holds.holding_enemy
        && (unlimited(w, f) || crate::real(w.fighter(f).air.air_specials) < fighter::air_special_max(w, f))
}
impl Move {
    fn special(&self) -> bool {
        self.air && self.button == "special"
    }
    pub(super) fn entry_checks(&self, d: &CharData) -> Result<Vec<Option<String>>, String> {
        let mut keys = checks(d, &self.guards)?;
        if self.needs_use.unwrap_or(self.special()) {
            keys.push(Some(AVAILABLE.into()));
        }
        if self.air_cooldown.is_some() {
            keys.push(Some(READY.into()));
        }
        Ok(keys)
    }
}
pub(super) fn install(m: &Move, d: &mut CharData, events: &mut Vec<Notify>) -> Result<(), String> {
    let need = m.needs_use.unwrap_or(m.special());
    let spend = m.spend_use.unwrap_or(m.special() && !m.spend_on_end);
    if m.pickup.is_some() && (need || m.air_cooldown.is_some()) {
        return Err("pickup uses the item manager and cannot check needs_use or air_cooldown".into());
    }
    if need {
        d.fighter.pawn.insert(AVAILABLE.into(), Value::Bool(true));
    }
    if spend {
        events[0].p.insert("@spend".into(), Value::Bool(true));
    }
    if m.refund_use {
        events[0].p.insert("@refund".into(), Value::Bool(true));
    }
    if m.spend_on_end && d.fighter.pawn.get(CAP).and_then(Value::as_f64) != Some(-1.) {
        events.push(state("AnimNotify_IncrementAirSpecial_C", [0, m.frames], Props::new(), m.frames));
    }
    if let Some(ticks) = m.air_cooldown {
        if ticks == 0 {
            return Err("air_cooldown 0 must be positive or omitted".into());
        }
        d.fighter.pawn.insert(READY.into(), Value::Bool(true));
        events.push(state(
            "AnimNotify_SetAirAttackCoolDown_C",
            [0, 1],
            [("AirAttackCoolDown".into(), Value::Num(seconds(ticks)))].into(),
            m.frames,
        ));
    }
    Ok(())
}

pub(crate) fn started(w: &mut World, f: FighterId, name: Name) {
    let Some(m) = fighter::anim::montage_data(w, f, name) else { return };
    let Some(flag) = m.notifies.iter().find(|n| n.cls == "AnimNotify_isAttackingFlag_C") else { return };
    let (pay, give) = (flag.p.contains_key("@spend"), flag.p.contains_key("@refund"));
    if pay && !unlimited(w, f) && w.fighter(f).air.air_specials < i32::MAX {
        fighter::control::increment_air_special(w, f);
    }
    if give {
        let air = &mut w.fighter_mut(f).air;
        air.air_specials = (air.air_specials - 1).max(0);
    }
}
