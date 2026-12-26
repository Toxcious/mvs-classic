//! The actor's montage player has a separate notify sink. A named proxy
//! marker can run on either mesh. Only the pawn owns a projectile aimer.
use super::{AIMER, CharData, Montage, Notify, NotifyTick, POINT, Timeline, Value, WINDOW};
use crate::actors::classes::scripted_role;
use std::collections::BTreeSet;

impl Timeline {
    pub(super) fn check_actor_montages(&self, d: &CharData) -> Result<(), String> {
        let rows = &self.actor_montages;
        if rows.is_empty() {
            return Ok(());
        }
        if rows.len() > 128 || rows.values().map(|m| m.notifies.len()).sum::<usize>() > 4096 {
            return Err("actor_montages exceeds 128 montages or 4096 notifies".into());
        }
        if !d.fighter.actors.as_ref().is_some_and(|a| a.keys().any(|k| scripted_role(k).is_some())) {
            return Err("actor_montages requires a local scripted actor".into());
        }
        // The same name can occur on the pawn. Each table owns its own copy
        // and must still satisfy every clock, clip and property check.
        let mut seen = BTreeSet::new();
        for (key, m) in rows {
            let path = format!("actor_montages.{key}");
            if !seen.insert(key.to_ascii_lowercase()) {
                return Err(format!("{path}: duplicate actor montage name"));
            }
            if m.blend_in != 0. || m.notifies.len() > 128 {
                return Err(format!("{path}: actor montages need blendIn 0 and at most 128 notifies"));
            }
            for (i, n) in m.notifies.iter().enumerate() {
                match n.cls.as_str() {
                    POINT | WINDOW => {}
                    "Ak_OneShot_C" | "AnimNotify_PlayVFX_C" if n.tick == NotifyTick::Queued => {}
                    _ => return Err(format!("{path}.notifies[{i}].cls: unsupported actor notify or tick {}", n.cls)),
                }
            }
            self.montage(d, key, m).map_err(|why| format!("actor_montages.{why}"))?;
        }
        Ok(())
    }
}

fn aiming(n: &Notify) -> bool {
    n.cls == "AnimNotify_AimItemThrow_C" || n.p.get("AimOn") == Some(&Value::Bool(true))
}

// ProjectileAimer_C is a component of the owner, never a package class.
// activate_aimer only fires the current spawner and only for AimType 0 or 3.
pub(super) fn check(key: &str, m: &Montage) -> Result<(), String> {
    for (i, n) in m.notifies.iter().enumerate() {
        if n.p.get("SpawnedActorClass").and_then(Value::as_str) != Some(AIMER) {
            continue;
        }
        let path = format!("{key}.notifies[{i}].p.SpawnedActorClass");
        if n.tick != NotifyTick::Queued || n.p.get("ActivateOnEnd?") == Some(&Value::Bool(true)) {
            return Err(format!("{path}: activate the current aimer on a queued begin"));
        }
        let mut active = m.notifies.iter().enumerate().filter(|(_, s)| aiming(s) && s.t <= n.t && n.t < s.t + s.dur);
        let Some((index, spawn)) = active.next() else {
            return Err(format!("{path}: no active AimOn spawner"));
        };
        let valid = |index: usize, spawn: &Notify| {
            let class = spawn.p.get("ActorClass").and_then(Value::as_str).and_then(scripted_role);
            let aim = spawn.p.get("AimInfo").and_then(Value::as_obj);
            let kind = aim.and_then(|info| info.get("AimType")).and_then(Value::as_f64).unwrap_or(0.);
            index < i && matches!(class, Some(("@shot", _))) && matches!(kind, 0. | 3.)
        };
        if !valid(index, spawn) {
            return Err(format!("{path}: expected an earlier AimOn shot with AimType 0 or 3"));
        }
        // Spawner::begin saves one previous aimer. A later conditional shot
        // can take priority, and fall back to the first if its guard fails.
        if let Some((j, other)) = active.next() {
            let gated = other
                .p
                .get("Conditions")
                .and_then(Value::as_arr)
                .is_some_and(|conditions| conditions.iter().any(|c| !c.is_null()));
            if !valid(j, other)
                || other.cls != "AnimNotify_ConditionalSpawner_C"
                || !gated
                || spawn.tick != NotifyTick::Queued
                || other.tick != NotifyTick::Queued
                || other.t <= spawn.t
                || active.next().is_some()
            {
                return Err(format!("{path}: only one later conditional AimOn shot may override the current shot"));
            }
        }
    }
    Ok(())
}
