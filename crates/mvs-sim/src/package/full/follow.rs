//! A physical body can ride a teammate's capsule until its creator retrieves it.
//! Pickup gates apply only to new contacts. Scripted transfers bypass the gates.
use super::{decisions, entities, equipment, status};
use crate::{
    Real, World,
    actors::{ActorId, ActorRef, scripted::ScriptedBody},
    combat::phases::alive,
    fighter::{
        FighterId, actor_y, cap_half, cap_radius, capsule_half, common::char_data,
        control::game_mode_cooldown_disabled, facing,
    },
    math::{max, narrow},
    names::Name,
    registry::signals::FighterSignal,
    world::{flow::reset_pass, spawning::k2_destroy_actor},
};
use mvs_collision::{Ground, capsule::capsule_gap};
use mvs_data::CharData;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Follow {
    #[serde(default)]
    mesh: Option<String>,
    radius: Real,
    half_height: Real,
    pickup_box: Option<[Real; 2]>,
    standing_z: Real,
    crouching_z: Real,
    #[serde(default)]
    owner_delay: u16,
    #[serde(default)]
    settle_frames: u16,
    #[serde(default)]
    ally_pickup: bool,
    #[serde(default)]
    pub(super) ally_after_bounce: bool,
    #[serde(default)]
    pub(super) grant_status: bool,
    #[serde(default)]
    pub(super) equipment: bool,
    #[serde(default)]
    forward_damage: bool,
}

impl Follow {
    pub(super) fn validate(&self, d: &CharData) -> Result<(), String> {
        if let Some(tag) = &self.mesh
            && (!equipment::cue_name(tag) || !d.def.sub_meshes.contains(&tag.to_lowercase()))
        {
            return Err(format!("follow.mesh needs a declared submesh, got {tag}"));
        }
        if !(0.01..=65535.).contains(&self.radius)
            || !(self.radius..=65535.).contains(&self.half_height)
            || self.pickup_box.is_some_and(|b| b.iter().any(|v| !(0.01..=65535.).contains(v)))
        {
            return Err("follow needs a positive pickup capsule and optional box with positive half extents".into());
        }
        if !(-65535.0..=65535.).contains(&self.standing_z) || !(-65535.0..=65535.).contains(&self.crouching_z) {
            return Err("follow standing_z and crouching_z must be within -65535..65535".into());
        }
        if self.owner_delay > 36000 || self.settle_frames > 36000 {
            return Err("follow owner_delay and settle_frames must be within 0..36000 frames".into());
        }
        if self.ally_after_bounce && !self.ally_pickup {
            return Err("follow.ally_after_bounce requires ally_pickup".into());
        }
        if self.grant_status && !status::supports_follow(d) {
            return Err("follow.grant_status requires a follow status".into());
        }
        if self.equipment && !(equipment::installed(d) && equipment::has_cooldown(d)) {
            return Err("follow.equipment requires an attachment with cooldown".into());
        }
        Ok(())
    }

    // ReceiveActorBeginOverlap @15743. Either the capsule or the box
    // can start the contact, and leaving both ends it.
    fn overlaps(&self, [bx, by]: [Real; 2], [x, y]: [Real; 2], r: Real, hh: Real, size: Real) -> bool {
        let radius = self.radius * size;
        let half = self.half_height * size;
        let dy = max((y - by).abs() - max(hh - r, 0.) - max(half - radius, 0.), 0.);
        if ((x - bx) * (x - bx) + dy * dy).sqrt() < r + radius {
            return true;
        }
        let Some([ex, ey]) = self.pickup_box else { return false };
        let rect = Ground {
            left: f64::from(bx - ex),
            right: f64::from(bx + ex),
            bottom: f64::from(by - ey),
            top: f64::from(by + ey),
        };
        capsule_gap(x, y, r, hh, &rect) < f64::from(r)
    }

    fn gate(&self, owner: bool, age: i32, bounced: bool) -> bool {
        if owner {
            // The body ages before movement. The Delay opens the gate
            // after the overlap pass of its final frame.
            age > i32::from(self.owner_delay)
        } else {
            self.ally_pickup && (!self.ally_after_bounce || bounced)
        }
    }
}

fn scale(w: &World, f: FighterId) -> Real {
    let h = w.fighter(f).capsule.cap_half_u;
    if h > 0. { cap_half(w, f) / h } else { 1. }
}

// SetFollowingVariables @228, @783. Crouch uses the base CMC's unscaled
// height. Both heights are sampled on attachment and once after settling.
fn offsets(w: &mut World, id: ActorId, f: FighterId, cfg: &Follow) {
    let z = -(capsule_half(w, f) - cfg.standing_z);
    let half = narrow(char_data(w, w.fighter(f).base_ch).def.crouched_half);
    let crouch = -(scale(w, f) * half - cfg.crouching_z);
    if let Some(b) = entities::body_mut(w, id) {
        b.follow_z = z;
        b.crouch_height = crouch;
    }
}

fn place(w: &mut World, id: ActorId, f: FighterId, crouch: bool) {
    let x = w.fighter(f).body.x;
    let y = actor_y(w, f);
    let k = scale(w, f);
    let crouched = crouch && w.fighter(f).capsule.cmc_crouched;
    if let Some(b) = entities::body_mut(w, id) {
        b.x = x;
        b.y = y + (if crouched { b.crouch_height } else { b.follow_z }) * k;
    }
}

pub(super) fn begin(w: &mut World, a: ActorRef) {
    let ActorRef::Actor(id) = a else { return };
    if !entities::live(w, a) {
        return;
    }
    let Some(owner) = entities::body(w, id).map(|b| b.entity.creator) else { return };
    let Some(c) = decisions::follow(w, a) else { return };
    if let Some(tag) = c.mesh
        && let Some(mesh) = w.names.get(&tag)
        && let Some(b) = entities::body_mut(w, id)
    {
        b.entity.anim.mesh = mesh;
    }
    if c.equipment {
        equipment::set_attached(w, owner, false);
    }
}

fn carry(b: &mut ScriptedBody, ally: FighterId, dir: Real, settle: u16) {
    b.carrier = Some(ally);
    b.follow_delay = i32::from(settle);
    b.facing = dir;
    b.vx = 0.;
    b.vy = 0.;
    // Deactivating projectile movement stops velocity but preserves the
    // last sweep and the speed limit. The carrier replaces floor support.
    b.motion.platform = None;
    b.motion.anchor = [0.; 2];
    b.grounded = false;
}

fn detach(b: &mut ScriptedBody) -> Option<FighterId> {
    let ally = b.carrier.take()?;
    b.follow_delay = 0;
    b.follow_z = 0.;
    b.crouch_height = 0.;
    // An explicit transfer can precede the first contact pass. Suppress
    // immediate reacquisition while still touching the previous carrier.
    if !b.follow_inside.contains(&ally) {
        b.follow_inside.push(ally);
    }
    Some(ally)
}

// Body lifetime and status lifetime are independent. Check the carrier
// even after the last stack expires, before changing motion or ammo.
pub(super) fn grant_carried(w: &World, owner: FighterId, ally: FighterId) -> bool {
    let ch = w.fighter(owner).ch;
    w.actors.actors.iter().any(|(id, actor)| {
        let Some(b) = entities::body(w, id) else { return false };
        !actor.dead
            && b.carrier == Some(ally)
            && w.fighters.get(b.entity.creator).is_some_and(|f| f.ch == ch)
            && decisions::follow(w, ActorRef::Actor(id)).is_some_and(|c| c.grant_status)
    })
}

pub(super) fn attach(w: &mut World, a: ActorRef, ally: FighterId) -> bool {
    let ActorRef::Actor(id) = a else { return false };
    let Some(cfg) = decisions::follow(w, a) else { return false };
    if !entities::live(w, a) || !w.players.contains(&ally) || !alive(w, ally) {
        return false;
    }
    let Some(b) = entities::body(w, id) else { return false };
    let owner = b.entity.creator;
    if owner == ally {
        return pickup(w, a);
    }
    if b.carrier.is_some()
        || w.fighter(ally).life.is_minion
        || w.fighters.get(owner).is_none_or(|o| o.team.team != w.fighter(ally).team.team)
        || (cfg.grant_status && !status::accepts_follow(w, owner, ally))
    {
        return false;
    }
    let dir = facing(w, ally);
    let Some(b) = entities::body_mut(w, id) else { return false };
    carry(b, ally, dir, cfg.settle_frames);
    super::supply::reload(w, a);
    offsets(w, id, ally, &cfg);
    // PickUpMulticast @2298 initially uses standing Z even during crouch.
    place(w, id, ally, false);
    super::strike::off(w, id);
    if cfg.grant_status {
        status::grant_follow(w, owner, ally);
    }
    true
}

pub(super) fn release(w: &mut World, a: ActorRef) -> bool {
    let ActorRef::Actor(id) = a else { return false };
    let Some(cfg) = decisions::follow(w, a) else { return false };
    if !entities::live(w, a) {
        return false;
    }
    let Some(b) = entities::body_mut(w, id) else { return false };
    let owner = b.entity.creator;
    let Some(ally) = detach(b) else { return false };
    if cfg.grant_status && w.fighters.get(ally).is_some() && w.fighters.get(owner).is_some() {
        status::release_follow(w, owner, ally);
    }
    true
}

pub(super) fn pickup(w: &mut World, a: ActorRef) -> bool {
    let ActorRef::Actor(id) = a else { return false };
    let Some(cfg) = decisions::follow(w, a) else { return false };
    if !entities::live(w, a) {
        return false;
    }
    let Some(b) = entities::body_mut(w, id) else { return false };
    let owner = b.entity.creator;
    let carrier = b.carrier;
    b.follow_return = true;
    if cfg.grant_status
        && let Some(f) = carrier
        && w.fighters.get(f).is_some()
        && w.fighters.get(owner).is_some()
    {
        status::release_follow(w, owner, f);
    }
    k2_destroy_actor(w, a);
    true
}

// Preserve transition order within the actor pass. An earlier player may
// pick up the body and move it before a later player's overlap is tested.
pub(super) fn tick(w: &mut World, a: ActorRef) {
    let ActorRef::Actor(id) = a else { return };
    let Some(cfg) = decisions::follow(w, a) else { return };
    let Some(actor) = w.actors.actors.get(id).filter(|b| !b.dead) else { return };
    let size = actor.size_scale.unwrap_or(1.);
    let Some(b) = entities::body(w, id) else { return };
    // A tether drives motion but leaves the pickup shapes active.
    let owner = b.entity.creator;
    // Keep at most one handle per player. Minions cannot carry the body.
    if b.follow_inside.iter().any(|f| !w.players.contains(f)) {
        let players = w.players.clone();
        if let Some(b) = entities::body_mut(w, id) {
            b.follow_inside.retain(|f| players.contains(f));
        }
    }
    let mut picked_up = false;
    for i in 0..w.players.len() {
        let f = w.players[i];
        let Some(b) = entities::body(w, id) else { return };
        // Pickup destroys the body during this pass. Later contacts
        // close, while earlier ones and the pickup itself stay recorded.
        let on = !picked_up
            && alive(w, f)
            && cfg.overlaps(
                [b.x, b.y],
                [w.fighter(f).body.x, actor_y(w, f)],
                cap_radius(w, f),
                capsule_half(w, f),
                size,
            );
        let Some(b) = entities::body_mut(w, id) else { return };
        if !contact(&mut b.follow_inside, f, on) || !cfg.gate(f == owner, b.entity.age, b.follow_bounced) {
            continue;
        }
        if f == owner {
            picked_up = pickup(w, a);
        } else if b.carrier.is_none() {
            attach(w, a, f);
            if !entities::live(w, a) {
                return;
            }
        }
    }
    if picked_up {
        return;
    }
    let Some(b) = entities::body_mut(w, id) else { return };
    let Some(f) = b.carrier else { return };
    let settle = b.follow_delay == 1;
    if b.follow_delay > 0 {
        b.follow_delay -= 1;
    }
    if !w.players.contains(&f) || !alive(w, f) {
        lost(w, id);
        return;
    }
    if settle {
        offsets(w, id, f, &cfg);
        let dir = facing(w, f);
        if let Some(b) = entities::body_mut(w, id) {
            b.facing = dir;
        }
    }
    place(w, id, f, true);
}

fn contact(inside: &mut Vec<FighterId>, f: FighterId, on: bool) -> bool {
    if !on {
        inside.retain(|x| *x != f);
        return false;
    }
    if inside.contains(&f) {
        return false;
    }
    inside.push(f);
    true
}

fn lost(w: &mut World, id: ActorId) {
    if let Some(b) = entities::body_mut(w, id) {
        b.follow_rung = true;
        k2_destroy_actor(w, ActorRef::Actor(id));
    }
}

#[allow(clippy::too_many_arguments, reason = "the WorldActorHooks fighter signal")]
pub(super) fn signal(
    w: &mut World,
    id: ActorId,
    f: FighterId,
    sig: FighterSignal,
    flag: bool,
    num: Real,
    _tag: Name,
    by: Option<FighterId>,
) {
    let a = ActorRef::Actor(id);
    if !entities::live(w, a) || entities::body(w, id).and_then(|b| b.carrier) != Some(f) {
        return;
    }
    match sig {
        FighterSignal::Facing => {
            if let Some(b) = entities::body_mut(w, id) {
                b.facing = if flag { -1. } else { 1. };
            }
            place(w, id, f, true);
        }
        FighterSignal::AdjustedVisibility => {
            if let Some(b) = entities::body_mut(w, id) {
                b.follow_hidden = num > 0.;
            }
        }
        FighterSignal::ExitedArena => lost(w, id),
        FighterSignal::TakeAnyDamage if decisions::follow(w, a).is_some_and(|c| c.forward_damage) => {
            let causer = ActorRef::Fighter(by.unwrap_or(f));
            if !super::life::damage(w, id, num, causer, true) {
                entities::damaged(w, a, num, causer);
            }
        }
        _ => {}
    }
}

// EndPlay @7704, @8271. Owner retrieval and ordinary loss while carried
// return the equipment immediately. A ring-out instead starts the cooldown.
pub(super) fn end(w: &mut World, a: ActorRef) {
    let ActorRef::Actor(id) = a else { return };
    if reset_pass(w) || !decisions::follow(w, a).is_some_and(|c| c.equipment) {
        return;
    }
    let Some(b) = entities::body(w, id) else { return };
    let owner = b.entity.creator;
    if w.fighters.get(owner).is_none() {
        return;
    }
    if returns(b.follow_return, b.carrier.is_some(), b.follow_rung, game_mode_cooldown_disabled(w, owner)) {
        let Some(actor) = w.actors.actors.get(id) else { return };
        let cls = actor.cls;
        equipment::recover(w, owner, cls);
    } else {
        equipment::start_cooldown(w, owner);
    }
}

fn returns(retrieved: bool, carried: bool, rung: bool, instant: bool) -> bool {
    retrieved || instant || (carried && !rung)
}

#[cfg(feature = "package-parity")]
pub(super) fn project(d: &CharData) -> Follow {
    use crate::registry::props::{num, obj};
    let components = &d.fighter.actors.as_ref().unwrap()["Jerry_SpawnedActor_C"].components;
    let capsule = obj(components, "Capsule").unwrap();
    let extent = obj(obj(components, "Box").unwrap(), "BoxExtent").unwrap();
    Follow {
        mesh: Some("JerryMesh".into()),
        radius: num(capsule, "CapsuleRadius").unwrap(),
        half_height: num(capsule, "CapsuleHalfHeight").unwrap(),
        pickup_box: Some([num(extent, "Y").unwrap(), num(extent, "Z").unwrap()]),
        standing_z: 80.,
        crouching_z: 40.,
        owner_delay: 30,
        settle_frames: 6,
        ally_pickup: true,
        ally_after_bounce: true,
        equipment: true,
        grant_status: true,
        forward_damage: true,
    }
}

#[cfg(test)]
mod tests;
