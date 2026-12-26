//! A shot can home on a companion, turn at its racket, and acquire a
//! new damage packet on reflection. The guest chooses which contacts
//! advance the rally. The projectile parent still owns movement and hits.

use super::{decisions, entities, pilot, steering::Steering, supply};
use crate::{
    Real, World,
    actors::{
        ActorId, ActorRef, Projectile, ProjectileExt, ProjectileId,
        actor_montage::{montage_play, montage_stop},
        projectile::{self, reflect_boxes_on, set_actor_scale, set_bounciness, set_gravity_scale},
        scripted::{Rally, ScriptedShot},
    },
    fighter::FighterId,
    math::{max, min, ue::size},
    names::Name,
    world::spawning::destroy_projectile,
};
use mvs_data::{CharData, Value};
use serde::{Deserialize, Serialize};
use strike::Strike;

#[cfg(feature = "package-parity")]
mod reference;
mod strike;
#[cfg(test)]
mod tests;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Windows {
    racket: String,
    serve: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Volley {
    pub(super) bodies: Vec<u8>,
    pub(super) windows: Windows,
    loop_montage: String,
    swing_montage: String,
    spawn_reach: Real,
    #[serde(default)]
    idle_homing: bool,
    contact_box: [Real; 2],
    capsule: [Real; 2],
    swing_z: Real,
    swing_radius: Real,
    swing: Strike,
    returning: Steering,
    rebound: Steering,
    max_bounces: u8,
    reflected_bounces: u8,
    scale: Real,
    carried_scale: Real,
    carried_hit_scale: Real,
    reflected: Strike,
    bounce_sound: Option<String>,
    return_sound: Option<String>,
    reflected_sound: Option<String>,
    hit_sound: Option<String>,
}

impl Volley {
    fn check(&self) -> Result<(), String> {
        if self.bodies.is_empty()
            || self.bodies.len() > 32
            || self.bodies.iter().enumerate().any(|(i, b)| *b >= 32 || self.bodies[..i].contains(b))
        {
            return Err("volley.bodies needs distinct companion roles in 0..31".into());
        }
        let length = |v: &Real| (0.01..=65535.).contains(v);
        if !self.contact_box.iter().all(length)
            || !self.capsule.iter().all(length)
            || self.capsule[0] > self.capsule[1]
            || !length(&self.swing_radius)
            || !(0. ..=65535.).contains(&self.spawn_reach)
            || !(-65535. ..=65535.).contains(&self.swing_z)
        {
            return Err(
                "volley needs positive extents, radius <= half height and bounded swing and spawn distances".into()
            );
        }
        if !matches!(self.returning, Steering::Return { .. }) || !matches!(self.rebound, Steering::Bounce { .. }) {
            return Err("volley.returning needs return steering and rebound needs bounce steering".into());
        }
        if [self.scale, self.carried_scale, self.carried_hit_scale].iter().any(|s| !(0.01..=16.).contains(s))
            || !self.swing.valid()
            || !self.reflected.valid()
        {
            return Err("volley needs scales in 0.01..16 and bounded swing and reflected strikes".into());
        }
        for sound in
            [&self.bounce_sound, &self.return_sound, &self.reflected_sound, &self.hit_sound].into_iter().flatten()
        {
            if !super::equipment::cue_name(sound) {
                return Err("volley sound needs a local pkg_ or indexed event".into());
            }
        }
        Ok(())
    }

    pub(super) fn validate(&self, d: &CharData) -> Result<(), String> {
        self.check()?;
        self.returning.check(d)?;
        self.rebound.check(d)?;
        let m = d.fighter.actor_montages.as_ref().ok_or("volley needs actor montages")?;
        if !m.contains_key(&self.loop_montage) || !m.contains_key(&self.swing_montage) {
            return Err("volley.loop_montage and swing_montage must name declared actor montages".into());
        }
        let window = |name: &str| {
            m.values().any(|row| {
                row.notifies.iter().any(|n| {
                    n.cls == "AnimNotify_PlayMontageNotifyWindow"
                        && n.p.get("NotifyName").and_then(Value::as_str) == Some(name)
                })
            })
        };
        if !window(&self.windows.racket)
            || self.windows.serve.as_ref().is_some_and(|s| s == &self.windows.racket || !window(s))
        {
            return Err("volley.windows needs distinct actor notify windows".into());
        }
        Ok(())
    }

    /// The guest can bind a serve's end to an ordinary spawn response.
    pub(super) fn marker(&self, w: &mut World, a: ActorRef, kind: i32, cue: Name) {
        let ActorRef::Actor(id) = a else { return };
        if !matches!(kind, 10 | 11) {
            return;
        }
        let racket = w.names.get(&self.windows.racket) == Some(cue);
        let serve = self.windows.serve.as_deref().and_then(|s| w.names.get(s)) == Some(cue);
        if let Some(b) = entities::body_mut(w, id) {
            if racket {
                b.racket = kind == 10;
            }
            if serve {
                b.serve = kind == 10;
            }
        }
    }

    fn accepts(&self, w: &World, creator: FighterId, id: ActorId) -> bool {
        let Some(b) = entities::body(w, id) else { return false };
        !b.entity.ended
            && self.bodies.contains(&b.entity.role)
            && entities::live(w, ActorRef::Actor(id))
            && w.fighter(b.entity.creator).ch == w.fighter(creator).ch
    }

    fn begin(&self, w: &mut World, id: ProjectileId) {
        let Some(s) = shot(w, id) else { return };
        if s.volley.is_some() {
            return;
        }
        let receiver = s.home_target.filter(|&a| matches!(a, ActorRef::Actor(j) if self.accepts(w,s.entity.creator,j)));
        let Some(s) = shot_mut(w, id) else { return };
        if s.home_target.is_none() {
            s.home_on = self.idle_homing;
            s.home_offset = [0.; 2];
        }
        s.volley = Some(Box::new(Rally { receiver, hit_scale: 1., ..Default::default() }));
        if let Some(ActorRef::Actor(j)) = receiver {
            play(w, j, &self.loop_montage);
            face_owner(w, j);
            if let (Some(b), Some(p)) = (entities::body(w, j), w.actors.projectiles.get(id))
                && size([0., p.x - b.x, p.y - b.y]) <= self.spawn_reach
            {
                self.handoff(w, id, j);
            }
        }
        // The range test is separate from the first physical overlap.
        moved(w, id);
    }

    fn handoff(&self, w: &mut World, id: ProjectileId, j: ActorId) {
        let a = ActorRef::Projectile(id);
        if !entities::live(w, a) || rally(w, id).is_none_or(|r| r.reflected) {
            return;
        }
        if !supply::playing(w, ActorRef::Actor(j)) {
            face_owner(w, j);
            play(w, j, &self.swing_montage);
        }
        let Some(p) = w.actors.projectiles.get_mut(id).filter(|p| !p.dead) else { return };
        let ProjectileExt::ScriptedShot(s) = &mut p.ext else { return };
        let Some(r) = s.volley.as_deref_mut() else { return };
        r.bounces = 1;
        r.returning = p.owner.is_some();
        set_actor_scale(p, self.scale);
        redirect(w, id, &self.returning);
        self.swing.apply(w, j, self.swing_z, self.swing_radius);
    }

    fn bounce(&self, w: &mut World, id: ProjectileId, impact: bool) {
        let Some(s) = shot_mut(w, id) else { return };
        let Some(r) = s.volley.as_deref_mut() else { return };
        let action = advance(r, self.max_bounces, self.reflected_bounces);
        if let Some(key) = &self.bounce_sound {
            pilot::sound(w, id, key);
        }
        match action {
            // A movement impact lets the parent finish its substep. A hit
            // outside movement runs destruction on the spot.
            Action::End if impact => {
                if let Some(p) = w.actors.projectiles.get_mut(id) {
                    p.ended = true;
                }
            }
            Action::End => destroy_projectile(w, id, false),
            Action::Rebound => redirect(w, id, &self.rebound),
            Action::Continue => {}
        }
    }

    fn touches(&self, w: &World, p: &Projectile, j: ActorId) -> bool {
        let Some(b) = entities::body(w, j) else { return false };
        if circle_box([p.x - b.x, p.y - b.y], projectile::capsule_radius(p), self.contact_box) {
            return true;
        }
        if !projectile::hit_collision(p) {
            return false;
        }
        let (x, y) = projectile::hit_xy(w, p);
        let [radius, height] = self.capsule;
        let arm = height - radius;
        let cy = max(b.y - arm, min(y, b.y + arm));
        let (dx, dy, reach) = (x - b.x, y - cy, p.hit_radius + radius);
        dx * dx + dy * dy <= reach * reach
    }
}

/// A return disables steering but retains the target. An ownership
/// transfer clears the component reference separately.
fn redirect(w: &mut World, id: ProjectileId, motion: &Steering) {
    let Some(owner) = w.actors.projectiles.get(id).and_then(|p| p.owner) else { return };
    // A volley returns to the owner's transform even between stocks.
    // Other steering commands still require a live target.
    let Some(f) = w.fighters.get(owner) else { return };
    let to = [f.body.x, crate::fighter::actor_y(w, owner)];
    let Some(s) = shot(w, id).filter(|s| !s.entity.ended) else { return };
    let target = s.home_target;
    let Some(p) = w.actors.projectiles.get_mut(id).filter(|p| !p.dead) else { return };
    motion.return_to(p, to);
    if let Some(s) = shot_mut(w, id) {
        s.home_target = target;
    }
}

fn circle_box([x, y]: [Real; 2], radius: Real, [ex, ey]: [Real; 2]) -> bool {
    let dx = max(x.abs() - ex, 0.);
    let dy = max(y.abs() - ey, 0.);
    dx * dx + dy * dy <= radius * radius
}

#[derive(Debug, PartialEq, Eq)]
enum Action {
    Continue,
    Rebound,
    End,
}

fn advance(r: &mut Rally, normal: u8, reflected: u8) -> Action {
    r.bounces = r.bounces.saturating_add(1);
    if r.bounces > u16::from(if r.reflected { reflected } else { normal }) {
        Action::End
    } else if r.returning || r.reflected {
        Action::Continue
    } else {
        r.returning = true;
        Action::Rebound
    }
}

fn shot(w: &World, id: ProjectileId) -> Option<&ScriptedShot> {
    let ProjectileExt::ScriptedShot(s) = &w.actors.projectiles.get(id)?.ext else { return None };
    Some(s)
}

fn shot_mut(w: &mut World, id: ProjectileId) -> Option<&mut ScriptedShot> {
    let ProjectileExt::ScriptedShot(s) = &mut w.actors.projectiles.get_mut(id)?.ext else { return None };
    Some(s)
}

fn rally(w: &World, id: ProjectileId) -> Option<&Rally> {
    shot(w, id)?.volley.as_deref()
}

fn receiver(w: &World, id: ProjectileId) -> Option<ActorId> {
    let a = rally(w, id)?.receiver?;
    let ActorRef::Actor(j) = a else { return None };
    entities::live(w, a).then_some(j)
}

pub(crate) fn active(w: &World, id: ProjectileId) -> bool {
    rally(w, id).is_some()
}

fn play(w: &mut World, j: ActorId, key: &str) {
    if let Some(name) = w.names.get(key) {
        montage_play(w, ActorRef::Actor(j), name, 1., 0., true);
    }
}

fn stop(w: &mut World, id: ProjectileId) {
    if let Some(j) = receiver(w, id)
        && let Some(cfg) = decisions::volley(w, ActorRef::Projectile(id))
        && let Some(name) = w.names.get(&cfg.loop_montage)
    {
        montage_stop(w, ActorRef::Actor(j), Some(name));
    }
}

fn face_owner(w: &mut World, id: ActorId) {
    let Some(a) = w.actors.actors.get(id) else { return };
    let x = w.fighter(a.owner).body.x;
    if let Some(b) = entities::body_mut(w, id)
        && b.carrier.is_none()
    {
        b.facing = if x < b.x { -1. } else { 1. };
    }
}

pub(crate) fn event(w: &mut World, a: ActorRef, kind: i32, target: Option<ActorRef>) {
    let ActorRef::Projectile(id) = a else { return };
    let Some(cfg) = decisions::volley(w, a) else { return };
    match kind {
        entities::BEGIN => cfg.clone().begin(w, id),
        entities::BOUNCE => cfg.clone().bounce(w, id, true),
        entities::HIT if matches!(target, Some(ActorRef::Fighter(_))) => {
            if rally(w, id).is_some_and(|r| r.reflected) {
                destroy_projectile(w, id, false);
            } else if receiver(w, id).is_none() {
                cfg.clone().bounce(w, id, false);
            }
        }
        entities::END if rally(w, id).is_some_and(|r| !r.reflected) && shot(w, id).is_some_and(|s| s.home_on) => {
            stop(w, id)
        }
        _ => {}
    }
}

pub(crate) fn step(w: &mut World, id: ProjectileId) {
    if rally(w, id).is_some_and(|r| r.receiver.is_some())
        && receiver(w, id).is_none()
        && let Some(s) = shot_mut(w, id)
    {
        s.home_on = false;
    }
}

/// Preserve arena order for simultaneous contacts. An earlier return can
/// change the shot's size and collision state before the next test.
pub(crate) fn moved(w: &mut World, id: ProjectileId) {
    let Some(s) = shot(w, id).filter(|s| s.volley.is_some()) else { return };
    let creator = s.entity.creator;
    let a = ActorRef::Projectile(id);
    let Some(cfg) = decisions::volley(w, a) else { return };
    let ids: Vec<_> = w.actors.actors.iter().filter_map(|(j, _)| cfg.accepts(w, creator, j).then_some(j)).collect();
    if let Some(r) = shot_mut(w, id).and_then(|s| s.volley.as_mut()) {
        r.overlaps.retain(|a| matches!(a,ActorRef::Actor(j) if ids.contains(j)));
    }
    for j in ids {
        let Some(p) = w.actors.projectiles.get(id).filter(|p| !p.dead) else { return };
        let Some(cfg) = decisions::volley(w, a) else { return };
        let inside = cfg.touches(w, p, j);
        let Some(r) = shot_mut(w, id).and_then(|s| s.volley.as_mut()) else { return };
        if enter(r, ActorRef::Actor(j), inside)
            && !r.reflected
            && let Some(cfg) = decisions::volley(w, a)
        {
            cfg.clone().handoff(w, id, j);
        }
    }
}

fn enter(r: &mut Rally, a: ActorRef, inside: bool) -> bool {
    if let Some(i) = r.overlaps.iter().position(|v| *v == a) {
        if !inside {
            r.overlaps.remove(i);
        }
        false
    } else if inside {
        r.overlaps.push(a);
        true
    } else {
        false
    }
}

pub(crate) fn reflected(w: &mut World, a: ActorRef) {
    let ActorRef::Projectile(id) = a else { return };
    let Some(p) = w.actors.projectiles.get_mut(id) else { return };
    let ProjectileExt::ScriptedShot(s) = &mut p.ext else { return };
    let Some(r) = s.volley.as_deref_mut() else { return };
    p.hit_radius /= r.hit_scale;
    r.hit_scale = 1.;
    stop(w, id);
}

pub(crate) fn pause(w: &World, a: ActorRef, by: FighterId, pause: bool) -> bool {
    let ActorRef::Projectile(id) = a else { return pause };
    shot(w, id).filter(|s| s.volley.is_some()).map_or(pause, |s| s.entity.creator != by)
}

pub(crate) fn multicast(w: &mut World, a: ActorRef, by: FighterId, _pause: bool) {
    let ActorRef::Projectile(id) = a else { return };
    let Some(s) = shot_mut(w, id) else { return };
    let Some(r) = s.volley.as_ref() else { return };
    s.home_target = None;
    let creator = s.entity.creator;
    if r.reflected || w.fighter(by).ch != w.fighter(creator).ch {
        return;
    }
    let Some(cfg) = decisions::volley(w, a).cloned() else { return };
    let carried = receiver(w, id).and_then(|j| entities::body(w, j)).is_some_and(|b| b.carrier.is_some());
    let Some(s) = shot_mut(w, id) else { return };
    let Some(r) = s.volley.as_deref_mut() else { return };
    r.reflected = true;
    r.bounces = 0;
    s.home_on = false;
    for key in [&cfg.return_sound, &cfg.reflected_sound].into_iter().flatten() {
        pilot::sound(w, id, key);
    }
    stop(w, id);
    let audio = cfg.hit_sound.as_deref().and_then(|s| w.names.get(s));
    if let Some(p) = w.actors.projectiles.get_mut(id) {
        cfg.upgrade(p, carried, audio);
    }
}

impl Volley {
    fn upgrade(&self, p: &mut Projectile, carried: bool, audio: Option<Name>) {
        set_actor_scale(p, if carried { self.carried_scale } else { self.scale });
        let ProjectileExt::ScriptedShot(s) = &mut p.ext else { return };
        let Some(r) = s.volley.as_deref_mut() else { return };
        let scale = if carried { self.carried_hit_scale } else { 1. };
        p.hit_radius *= scale / r.hit_scale;
        r.hit_scale = scale;
        p.damage_disabled = Some(false);
        self.reflected.upgrade(&mut p.hit, audio);
        set_gravity_scale(p, 0.);
        set_bounciness(p, 1.);
        reflect_boxes_on(p);
    }
}
