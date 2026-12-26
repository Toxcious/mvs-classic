//! A shot can hand off to a local body, change its steering after reflection
//! and pulse on exit. The guest chooses its trajectory, child and end actions.
mod contact;
mod pulse;
#[cfg(feature = "package-parity")]
mod reference;
#[cfg(test)]
mod tests;
pub(crate) use contact::moved;
pub(crate) use pulse::{explode, pulse};
#[cfg(feature = "package-parity")]
pub(crate) use reference::project;

use super::{
    decisions, objects,
    pilot::{self, Feedback},
};
use crate::{
    Real, World,
    actors::{
        ActorRef, Projectile, ProjectileId,
        projectile::{self, ProjectileExt, class_p},
        scripted::RelayState,
    },
    combat::hit::knockback::timer_ticks,
    fighter::FighterId,
    math::to_int32,
    registry::props::{flag, num_or},
};
use mvs_data::{CharData, Props};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Relay {
    radius: Real,
    /// An explicit packet follows the incoming velocity and uses overlaps.
    /// Without it, trace with the shot's packet and omit its last direct hit.
    impact: Option<Impact>,
    guidance: Option<Guidance>,
    contact: Option<Contact>,
    #[serde(default)]
    pause_ticks: i32,
    reflect_scale: Option<Real>,
    reflect_sound: Option<(String, i32)>,
    #[serde(default)]
    feedback: Feedback,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Impact {
    hit: Props,
    minimum_vertical: Real,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Guidance {
    aim_tick: i32,
    boost_tick: i32,
    magnitude: Real,
    missing_tick: i32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Contact {
    /// Each body can present up to two upright capsules [radius, half height].
    bodies: std::collections::BTreeMap<u8, Vec<[Real; 2]>>,
    radius: Real,
    damage: [Real; 3],
    montage: Option<String>,
    effect_scale: Real,
}

impl Relay {
    pub(crate) fn validate(&self, d: &CharData) -> Result<(), String> {
        self.feedback.validate()?;
        let tick = |t| (1..=3600).contains(&t);
        let scale = |x| (0.01..=100.).contains(&x);
        if !(0.1..=4096.).contains(&self.radius)
            || !(0..=3600).contains(&self.pause_ticks)
            || self.reflect_scale.is_some_and(|x| !scale(x))
            || self.reflect_sound.as_ref().is_some_and(|(key, t)| {
                key.trim().is_empty() || key.len() > 192 || key.chars().any(char::is_control) || !tick(*t)
            })
        {
            return Err("relay: invalid radius, reflection or delay".into());
        }
        if let Some(g) = self.guidance
            && (!tick(g.aim_tick)
                || !tick(g.boost_tick)
                || !tick(g.missing_tick)
                || !(0. ..=1_000_000.).contains(&g.magnitude))
        {
            return Err("relay.guidance: invalid activation tick or magnitude".into());
        }
        if let Some(row) = &self.impact {
            if self.contact.is_some() || !(0. ..=1.).contains(&row.minimum_vertical) {
                return Err("relay.impact requires a vertical minimum in 0..1 and no contact override".into());
            }
            objects::check_fields("relay.impact.hit", "shot_hit", &row.hit)?;
        }
        if let Some(c) = &self.contact {
            if !(0.1..=4096.).contains(&c.radius)
                || !scale(c.effect_scale)
                || !c.damage.iter().all(|n| (0. ..=65535.).contains(n))
                || c.montage
                    .as_ref()
                    .is_some_and(|name| !d.fighter.actor_montages.as_ref().is_some_and(|m| m.contains_key(name)))
            {
                return Err("relay.contact: invalid radius, damage, effect scale or local montage".into());
            }
            if c.bodies.is_empty() || c.bodies.len() > 32 {
                return Err("relay.contact needs 1..32 local bodies".into());
            }
            for (&role, capsules) in &c.bodies {
                if role >= crate::actors::classes::ROLE_COUNT
                    || !d.fighter.actors.as_ref().is_some_and(|m| m.contains_key(&format!("@body:{role}")))
                    || !(1..=2).contains(&capsules.len())
                    || capsules.iter().any(|&[r, h]| !(0.1..=2048.).contains(&r) || !(r..=2048.).contains(&h))
                {
                    return Err(format!("relay.contact: role {role} needs a declared body and 1..2 upright capsules"));
                }
            }
        }
        Ok(())
    }
}

fn state(p: &Projectile) -> Option<&RelayState> {
    let ProjectileExt::ScriptedShot(s) = &p.ext else { return None };
    s.relay.as_deref()
}

fn state_mut(p: &mut Projectile) -> Option<&mut RelayState> {
    let ProjectileExt::ScriptedShot(s) = &mut p.ext else { return None };
    s.relay.as_deref_mut()
}

/// Run after the guest's Begin operations so the home target is already set.
pub(crate) fn begin(w: &mut World, id: ProjectileId) {
    let Some(c) = decisions::relay(w, ActorRef::Projectile(id)) else { return };
    let feedback = c.feedback.clone();
    let Some(p) = w.actors.projectiles.get(id) else { return };
    if p.dead || state(p).is_some() {
        return;
    }
    let props = class_p(w, p);
    let life = num_or(props, "InitialLifeSpan", 0.);
    let expiry = if life > 0. { to_int32(timer_ticks(Some(life))) + 1 } else { -1 };
    let aim_down = flag(props, "AimDownProjectileMovement");
    let Some(p) = w.actors.projectiles.get_mut(id) else { return };
    let ProjectileExt::ScriptedShot(s) = &mut p.ext else { return };
    s.relay = Some(Box::new(RelayState {
        expiry,
        pause: 0,
        aim_down,
        handler: p.hit.clone(),
        charged: None,
        over: Vec::new(),
        hit: None,
        missing: s.home_target.is_none(),
        reflect_sound: 0,
    }));
    feedback.start(w, id);
    moved(w, id);
}

pub(crate) fn step(w: &mut World, id: ProjectileId) -> bool {
    let Some(p) = w.actors.projectiles.get(id) else { return false };
    let Some(r) = state(p) else { return false };
    if p.reflect.is_none() && r.expiry >= 0 && p.age >= r.expiry {
        return true;
    }
    let Some(c) = decisions::relay(w, ActorRef::Projectile(id)) else { return false };
    let guidance = c.guidance;
    let sound = if r.reflect_sound == 1 { c.reflect_sound.as_ref().map(|(key, _)| key.clone()) } else { None };
    let Some(p) = w.actors.projectiles.get_mut(id) else { return false };
    let ProjectileExt::ScriptedShot(s) = &mut p.ext else { return false };
    let Some(r) = s.relay.as_mut() else { return false };
    if r.pause > 0 {
        r.pause -= 1;
    }
    if let Some(g) = guidance {
        if p.age == g.aim_tick {
            r.aim_down = true;
        }
        if p.age == g.boost_tick {
            s.home_mag = g.magnitude;
        }
        if r.missing && p.age == g.missing_tick {
            return true;
        }
    }
    if r.reflect_sound > 0 {
        r.reflect_sound -= 1;
    }
    if let Some(ev) = sound {
        pilot::sound(w, id, &ev);
    }
    false
}

pub(crate) fn paused(w: &World, id: ProjectileId) -> bool {
    w.actors.projectiles.get(id).and_then(state).is_some_and(|s| s.pause > 0)
}

pub(crate) fn hit_enemy(w: &mut World, id: ProjectileId, f: FighterId) {
    if let Some(r) = w.actors.projectiles.get_mut(id).and_then(state_mut) {
        r.hit = Some(ActorRef::Fighter(f));
    }
}

// Flight timers occupy words 24..=29. Keep this flag separate from the
// spent shot's arm flag, which changes the next reflection's pause.
const REFLECTED: usize = 30;

pub(crate) fn multicast(w: &mut World, a: ActorRef, _by: FighterId, pause: bool) {
    let ActorRef::Projectile(id) = a else { return };
    let Some(c) = decisions::relay(w, a) else { return };
    let (ticks, scale, delay) = (c.pause_ticks, c.reflect_scale, c.reflect_sound.as_ref().map_or(0, |v| v.1));
    let steer = c.guidance.is_some();
    let Some(p) = w.actors.projectiles.get_mut(id) else { return };
    let ProjectileExt::ScriptedShot(s) = &mut p.ext else { return };
    let Some(r) = s.relay.as_mut() else { return };
    s.entity.words[REFLECTED] = 1;
    if pause && r.pause == 0 {
        r.pause = ticks;
    }
    if steer {
        r.aim_down = false;
    }
    if r.reflect_sound == 0 {
        r.reflect_sound = delay;
    }
    if let Some(value) = scale {
        projectile::set_actor_scale(p, value);
    }
}

// Keep the variable packet separate from the handler until reflection sends
// the variable back with the parent's actual damage and knockback multipliers.
pub(crate) fn reflected(w: &mut World, id: ProjectileId) {
    let Some(p) = w.actors.projectiles.get_mut(id) else { return };
    let ProjectileExt::ScriptedShot(s) = &mut p.ext else { return };
    let Some(r) = s.relay.as_mut() else { return };
    if let Some(v) = &mut r.charged {
        v.base_knock_back = scaled(v.base_knock_back, r.handler.base_knock_back, p.hit.base_knock_back);
        v.damage = scaled(v.damage, r.handler.damage, p.hit.damage);
        p.hit.clone_from(v);
    }
    r.handler.clone_from(&p.hit);
}

fn scaled(current: Option<Real>, before: Option<Real>, after: Option<Real>) -> Option<Real> {
    let factor = before.filter(|&b| b != 0.).map_or(1., |b| after.unwrap_or(0.) / b);
    let value = current.unwrap_or(0.) * factor;
    if value.is_finite() { Some(value) } else { current }
}

pub(crate) fn stop(w: &mut World, id: ProjectileId) {
    let a = ActorRef::Projectile(id);
    if w.actors.projectiles.get(id).and_then(state).is_some()
        && super::entities::state(w, a).is_some_and(|s| !s.ended)
        && let Some(c) = decisions::relay(w, a)
        && c.feedback.looping.is_some()
    {
        c.feedback.clone().stop(w, id);
    }
}
