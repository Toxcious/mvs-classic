//! A moving body's root hit box. Sample dealer velocity before movement,
//! change the packet on impact, then resolve hits in the world actor pass.
#[cfg(test)]
mod tests;

use super::{decisions, entities, objects};
use crate::{
    Real, World,
    actors::{
        ActorId, ActorRef,
        actor_montage::{montage_active, montage_play},
        scripted::{ScriptedBody, StrikeState},
        world_actor::actor_dead,
    },
    combat::{
        BuffClass, HitPacket,
        boxes::WorldSphere,
        elem::{charge_pct, elem_spawn},
        hit::hurt_hit,
        hits::{HitShape, actor_hit_enemy, apply_projectile_hit, dealer, hit_box_actor_hits, projectile_blocks},
        packet::DataVec,
        phases::{alive, can_be_hit_by, give_vbuf, los_blocked, no_hit_by_team, victim_pose},
        spawned_hits::class_rows,
    },
    events::{Event, SoundKey},
    fighter::{
        common::data_of,
        control::{attack_dodged, dodge_over},
        invulnerable,
        moves::V2,
        traces::{OBJ_DAMAGE_DESTRUCTIBLE, OBJ_ITEM_DESTRUCTIBLE, OBJ_PAWN, OBJ_PROJECTILE_DESTRUCTIBLE},
    },
    math::ue::size,
    name,
    names::Names,
    registry::props::flag,
    world::{pawns::match_fighters, spawning::k2_destroy_actor},
};
use mvs_data::{CharData, Props, Value};
use serde::{Deserialize, Serialize};

const LIMIT: usize = 512;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct Strike {
    radius: Real,
    plane_radius: Option<Real>,
    enabled: bool,
    initial_facing: Option<i8>,
    hit: Props,
    #[serde(default)]
    attack_type: u8,
    #[serde(default)]
    clank: bool,
    sustain_bounces: i32,
    #[serde(default)]
    stop_speed: Real,
    bounce_montage: Option<String>,
    bounce_sound: Option<String>,
    land_sound: Option<String>,
    falling: Option<Falling>,
    direction_ticks: Option<i32>,
    disable_ticks: Option<i32>,
    #[serde(default)]
    elemental_proof: bool,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug)]
#[serde(deny_unknown_fields)]
struct Falling {
    base_knock_back: Real,
    knock_back_scaling: Real,
}

impl Strike {
    pub(crate) fn validate(&self, d: &CharData) -> Result<(), String> {
        let valid_radius = |r: Real| (0.01..=65535.).contains(&r);
        if !valid_radius(self.radius) || self.plane_radius.is_some_and(|r| !valid_radius(r)) {
            return Err("strike requires radii in 0.01..65535".into());
        }
        if self.initial_facing.is_some_and(|v| !matches!(v, -1 | 1)) {
            return Err("strike.initial_facing requires -1 or 1".into());
        }
        if self.attack_type > 2
            || !(0..=255).contains(&self.sustain_bounces)
            || !(0.0..=65535.).contains(&self.stop_speed)
        {
            return Err("strike requires attack_type 0..2, sustain_bounces 0..255 and stop_speed 0..65535".into());
        }
        if self.falling.is_some_and(|f| {
            !(0.0..=65535.).contains(&f.base_knock_back) || !(0.0..=65535.).contains(&f.knock_back_scaling)
        }) {
            return Err("strike.falling requires knockback values in 0..65535".into());
        }
        if [self.direction_ticks, self.disable_ticks].into_iter().flatten().any(|t| !(1..=36000).contains(&t)) {
            return Err("strike delays must be in 1..36000 ticks".into());
        }
        if let Some(key) = &self.bounce_montage
            && (self.sustain_bounces == 0 || !d.fighter.actor_montages.as_ref().is_some_and(|m| m.contains_key(key)))
        {
            return Err(format!("strike.bounce_montage needs a sustained bounce and declared actor montage: {key}"));
        }
        if (self.bounce_sound.is_some() && self.sustain_bounces == 0)
            || self.bounce_sound.iter().chain(&self.land_sound).any(|s| !super::equipment::cue_name(s))
        {
            return Err("strike needs a valid sound event and a sustained bounce for bounce_sound".into());
        }
        if self.elemental_proof {
            for name in ["Buff_Elemental_Iceproof_C", "Buff_Elemental_Fireproof_C"] {
                if !d.fighter.buffs.as_ref().is_some_and(|b| b.contains_key(name)) {
                    return Err(format!("strike.elemental_proof requires {name} in status.shared"));
                }
            }
        }
        objects::check_fields("strike.hit", "shot_hit", &self.hit)?;
        if !self.hit.contains_key("Damage") || flag(&self.hit, "HitOnlyOneFighter") {
            return Err("strike.hit requires Damage and does not support HitOnlyOneFighter".into());
        }
        Ok(())
    }

    pub(crate) fn bind(&self, d: &mut CharData, role: u8) -> Result<(), String> {
        let key = format!("@body:{role}");
        let Some(actor) = d.fighter.actors.as_mut().and_then(|a| a.get_mut(&key)) else {
            return Err(format!("strike needs a declared {key}"));
        };
        actor.p.insert("HitBoxDamage".into(), Value::Obj(self.hit.clone()));
        actor.p.insert("ProjectileAttackType".into(), Value::Num(f64::from(self.attack_type)));
        actor.p.insert("CanProjectileClank".into(), Value::Bool(self.clank));
        actor.p.insert("Supports2DHitboxes".into(), Value::Bool(self.plane_radius.is_some()));
        let shape = |field: &str, radius: Real, tag: &str| {
            let profile = [("CollisionProfileName".into(), Value::Str("HitBox".into()))].into();
            Value::Obj(
                [
                    (field.into(), Value::Num(f64::from(radius))),
                    ("ComponentTags".into(), Value::Arr(vec![Value::Str(tag.into())])),
                    ("BodyInstance".into(), Value::Obj(profile)),
                ]
                .into(),
            )
        };
        actor.components.insert("ReflectDamageArea".into(), shape("SphereRadius", self.radius, "HitBox"));
        if let Some(r) = self.plane_radius {
            actor.components.insert("ReflectDamageArea2D".into(), shape("CapsuleRadius", r, "HitBox2D"));
        }
        Ok(())
    }

    fn initial(&self, velocity: [Real; 2]) -> StrikeState {
        StrikeState {
            active: self.enabled,
            aiming: true,
            parent_velocity: velocity,
            sustain_bounces: self.sustain_bounces,
            stop_speed: self.stop_speed,
            ..Default::default()
        }
    }

    fn packet(&self, names: &Names) -> HitPacket {
        let mut hit = HitPacket::from_props(names, &self.hit, None);
        hit.knock_back_direction_vector.get_or_insert(direction(0.));
        hit
    }

    fn sphere(&self, body: &ScriptedBody, scale: Real, use_2d: bool) -> WorldSphere {
        let plane = self.plane_radius.filter(|_| use_2d);
        WorldSphere {
            x: body.x,
            y: body.y,
            z: plane.is_none().then_some(0.),
            r: plane.unwrap_or(self.radius) * scale,
            ..Default::default()
        }
    }
}

#[cfg(feature = "package-parity")]
pub(super) fn project(d: &CharData, class: &str) -> Strike {
    use crate::{
        combat::spawned_hits::hit_box_types,
        fighter::common::latent_frames,
        math::to_int32,
        registry::props::{num, obj},
    };
    let def = &d.fighter.actors.as_ref().unwrap()[class];
    let enabled = flag(&def.p, "HitBoxOn?");
    let ticks = to_int32(latent_frames(0.033));
    let radius = |area: &str, field: &str| {
        let shape = obj(&def.components, area).unwrap();
        assert_eq!(hit_box_types(Some(shape)), hit_types());
        num(shape, field).unwrap()
    };
    Strike {
        radius: radius("ReflectDamageArea", "SphereRadius"),
        plane_radius: flag(&def.p, "Supports2DHitboxes").then(|| radius("ReflectDamageArea2D", "CapsuleRadius")),
        enabled,
        // FacingLeft defaults to false. Only a later Rotate changes it.
        initial_facing: Some(1),
        hit: obj(&def.p, "HitBoxDamage").unwrap().clone(),
        attack_type: u8::try_from(to_int32(num(&def.p, "ProjectileAttackType").unwrap())).unwrap(),
        clank: flag(&def.p, "CanProjectileClank"),
        sustain_bounces: to_int32(num(&def.p, "BounceMaxCount").unwrap_or(0.)),
        stop_speed: 900.,
        bounce_montage: Some("Tom_and_Jerry_Jerry_Fly_Bounce_Montage".into()),
        bounce_sound: Some("sfx_cha_tomandjerry_paddleball_nojerry_bounce".into()),
        land_sound: Some("sfx_cha_tomandjerry_paddleball_bounce".into()),
        falling: flag(&def.p, "AimDownProjectileMovement")
            .then_some(Falling { base_knock_back: 1250., knock_back_scaling: 14. }),
        direction_ticks: enabled.then_some(ticks),
        disable_ticks: (!enabled).then_some(ticks),
        elemental_proof: true,
    }
}

// The HitBox profile's responses in hit_box_types order.
fn hit_types() -> [Real; 4] {
    [OBJ_PAWN, OBJ_DAMAGE_DESTRUCTIBLE, OBJ_PROJECTILE_DESTRUCTIBLE, OBJ_ITEM_DESTRUCTIBLE].map(crate::real)
}

fn direction(vx: Real) -> DataVec {
    DataVec { x: Some(if -vx >= 0. { 1. } else { -1. }), y: Some(1.), z: None }
}

pub(crate) fn begin(w: &mut World, id: ActorId) {
    let Some(rule) = decisions::strike(w, ActorRef::Actor(id)) else { return };
    let Some(s) = entities::body(w, id) else { return };
    let state = rule.initial([s.vx, s.vy]);
    let hit = rule.packet(&w.names);
    let facing = rule.initial_facing.map(Real::from).unwrap_or(s.facing);
    if let Some(s) = entities::body_mut(w, id) {
        s.facing = facing;
        s.hit = hit;
        s.strike = Some(Box::new(state));
    }
}

pub(crate) fn active(w: &World, id: ActorId) -> bool {
    entities::live(w, ActorRef::Actor(id))
        && entities::body(w, id)
            .is_some_and(|s| !s.entity.ended && s.carrier.is_none() && s.strike.as_ref().is_some_and(|h| h.active))
}

pub(crate) fn can_clank(w: &World, id: ActorId) -> bool {
    active(w, id) && decisions::strike(w, ActorRef::Actor(id)).is_some_and(|c| c.clank)
}

pub(super) fn clear(h: &mut StrikeState) {
    h.active = false;
    h.hit_set.clear();
    h.once.clear();
    h.over.clear();
}

pub(crate) fn off(w: &mut World, id: ActorId) {
    let Some(h) = entities::body_mut(w, id).and_then(|s| s.strike.as_deref_mut()) else { return };
    clear(h);
    h.aiming = false;
    grant_proof(w, id);
}

fn grant_proof(w: &mut World, id: ActorId) {
    let me = ActorRef::Actor(id);
    if entities::live(w, me) && decisions::strike(w, me).is_some_and(|c| c.elemental_proof) {
        elem_spawn(w, me, BuffClass::BuffElementalIceproof, 0);
        elem_spawn(w, me, BuffClass::BuffElementalFireproof, 0);
    }
}

pub(crate) fn dealer_motion(s: &ScriptedBody) -> (Real, Real, Option<[Real; 2]>) {
    let velocity = s.strike.as_ref().map(|h| h.parent_velocity).filter(|v| *v != [0., 0.]);
    (s.vx, s.vy, Some(velocity.unwrap_or([s.vx, s.vy])))
}

fn receive_tick(s: &mut ScriptedBody, falling: Option<Falling>) {
    let Some(h) = &mut s.strike else { return };
    h.parent_velocity = [s.vx, s.vy];
    if h.aiming
        && !h.falling
        && s.vy < 0.
        && let Some(f) = falling
    {
        h.falling = true;
        s.hit.base_knock_back = Some(f.base_knock_back);
        s.hit.knock_back_scaling = Some(f.knock_back_scaling);
    }
}

pub(crate) fn before(w: &mut World, id: ActorId) {
    let Some(c) = decisions::strike(w, ActorRef::Actor(id)) else { return };
    let falling = c.falling;
    if let Some(s) = entities::body_mut(w, id) {
        receive_tick(s, falling);
    }
}

/// At most one limiting bounce and one closing contact per flight.
/// A slide can reach both in one frame at different positions.
#[derive(Default)]
pub(super) struct Impacts {
    bounce: Option<([Real; 2], bool)>,
    landing: Option<[Real; 2]>,
}

/// Run inside the sweep. The first unsustained contact closes the window
/// even on a wall. Later floor contacts no longer increment the gate count.
pub(super) fn rebound(s: &mut ScriptedBody, response_at: i32, impacts: &mut Impacts) {
    let Some(h) = &mut s.strike else { return };
    if s.bounces < h.sustain_bounces {
        if h.active {
            s.hit.knock_back_direction_vector = Some(direction(s.vx));
        }
    } else if s.bounces == h.sustain_bounces {
        let fast = size([0., s.vx, s.vy]) > h.stop_speed;
        impacts.bounce = Some(([s.x, s.y], fast));
        if !fast {
            h.aiming = false;
        }
    } else if s.bounces == h.sustain_bounces + 1 {
        clear(h);
        h.aiming = false;
        h.land_pending = true;
        impacts.landing = Some([s.x, s.y]);
        return;
    } else {
        // The movement rule can switch to its later friction and
        // bounciness after the attack has already closed.
        s.bounces = s.bounces.min(response_at.max(h.sustain_bounces + 1));
        return;
    }
    h.bounce_pending = true;
}

fn sound(w: &mut World, id: ActorId, [x, y]: [Real; 2], landing: bool) {
    let Some(c) = decisions::strike(w, ActorRef::Actor(id)) else { return };
    let cue = if landing { &c.land_sound } else { &c.bounce_sound };
    let Some(ev) = cue.as_deref().and_then(|s| w.names.get(s)) else { return };
    let Some(actor) = w.actors.actors.get(id) else { return };
    let Some(fighter) = entities::body_event_fighter(w, actor, w.names.str(ev)) else { return };
    let event = Event::Sound {
        fighter,
        ev,
        x: Some(x),
        y: Some(y),
        hit: None,
        pooled: false,
        key: Some(SoundKey { tag: name!("ak"), n: actor.seq }),
    };
    w.events.push(event);
}

impl Impacts {
    pub(super) fn flush(self, w: &mut World, id: ActorId) {
        let me = ActorRef::Actor(id);
        if let Some((at, fast)) = self.bounce {
            sound(w, id, at, false);
            if fast
                && montage_active(w, me).is_none()
                && let Some(m) = decisions::strike(w, me).and_then(|c| c.bounce_montage.as_deref())
                && let Some(name) = w.names.get(m)
            {
                montage_play(w, me, name, 1., 0., true);
            }
        }
        if let Some(at) = self.landing
            && entities::live(w, me)
        {
            grant_proof(w, id);
            sound(w, id, at, true);
        }
    }
}

/// The guest observes the final count once per movement pass, including
/// multiple contacts, before follower overlaps.
pub(crate) fn after(w: &mut World, id: ActorId) {
    let me = ActorRef::Actor(id);
    if !entities::live(w, me) {
        return;
    }
    let Some(s) = entities::body_mut(w, id) else { return };
    let Some(h) = &mut s.strike else { return };
    let bounced = std::mem::take(&mut h.bounce_pending);
    let landed = std::mem::take(&mut h.land_pending);
    if bounced || landed {
        decisions::emit(w, me, entities::BOUNCE, None);
    }
}

/// BeginPlay delays finish after the pickup pass. Sample the post-move
/// velocity for the direction, distinct from DealerActor.hitVelocity.
pub(crate) fn latent(w: &mut World, id: ActorId) {
    let me = ActorRef::Actor(id);
    if !entities::live(w, me) {
        return;
    }
    let Some(c) = decisions::strike(w, me) else { return };
    let (direction_ticks, disable_ticks) = (c.direction_ticks, c.disable_ticks);
    let Some(s) = entities::body_mut(w, id) else { return };
    if direction_ticks == Some(s.entity.age) {
        s.hit.knock_back_direction_vector = Some(direction(s.vx));
    }
    if disable_ticks == Some(s.entity.age) {
        // A timed close changes collision only. An airborne body can still
        // turn with its trajectory until the limiting bounce or a pickup.
        let Some(h) = &mut s.strike else { return };
        clear(h);
        grant_proof(w, id);
    }
}

pub(crate) fn hits(w: &mut World, id: ActorId) {
    if !active(w, id) {
        return;
    }
    let me = ActorRef::Actor(id);
    let Some(s) = entities::body(w, id) else { return };
    let Some(a) = w.actors.actors.get(id) else { return };
    let Some(rule) = decisions::strike(w, me) else { return };
    let sphere = rule.sphere(s, a.size_scale.unwrap_or(1.), data_of(w, s.entity.creator).def.use_2d);
    let (owner, attack_id) = (a.owner, s.attack_id);
    let team = w.fighter(owner).team.team;
    for vic in match_fighters(w) {
        if !active(w, id) {
            return;
        }
        let key = w.fighter(vic).id;
        let Some(s) = entities::body(w, id) else { return };
        let Some(h) = &s.strike else { return };
        if h.hit_set.contains(&key)
            || h.hit_set.len() >= LIMIT
            || !can_be_hit_by(w, team, Some(owner), vic)
            || !alive(w, vic)
            || no_hit_by_team(w, team, vic)
        {
            continue;
        }
        let los = s.hit.do_los_check == Some(true);
        let Some(vp) = victim_pose(w, vic) else { continue };
        let met = hurt_hit(w, vic, std::slice::from_ref(&sphere), &vp).is_some();
        give_vbuf(w, vp);
        if !met || projectile_blocks(w, &dealer(w, me), vic) {
            continue;
        }
        let (vx, vy) = (w.fighter(vic).body.x, w.fighter(vic).body.y);
        if los && los_blocked(w, sphere.x, sphere.y, vx, vy) {
            continue;
        }
        if invulnerable(w, vic) {
            let kb = entities::body(w, id).and_then(|s| s.hit.base_knock_back).unwrap_or(0.);
            let tick = w.flow.tick;
            attack_dodged(w, me, vic, attack_id, kb, tick, None, false);
            continue;
        }
        dodge_over(w, me, vic);
        let Some(s) = entities::body_mut(w, id) else { return };
        if s.hit.hit_each_actor_only_once == Some(true)
            && let Some(h) = &mut s.strike
        {
            h.hit_set.insert(key);
        }
        let hit = s.hit.clone();
        let at = V2 { x: s.x, y: s.y };
        let rows = class_rows(w, me);
        let d = dealer(w, me);
        if apply_projectile_hit(w, &d, vic, &hit, &rows, at, None, &[], charge_pct(w, me)) {
            actor_hit_enemy(w, &d, vic);
        }
    }
    if !active(w, id) {
        return;
    }
    let Some(s) = entities::body_mut(w, id) else { return };
    let Some(h) = &mut s.strike else { return };
    let packet = s.hit.clone();
    let shape = HitShape::Sphere { x: s.x, y: s.y, r: sphere.r };
    let (mut over, mut once) = (std::mem::take(&mut h.over), std::mem::take(&mut h.once));
    hit_box_actor_hits(w, me, &packet, &hit_types(), Some(shape), &mut over, &mut once);
    over.retain(|&o| !actor_dead(w, o));
    once.retain(|&o| !actor_dead(w, o));
    if !active(w, id) {
        return;
    }
    if over.len() > LIMIT || once.len() > LIMIT {
        k2_destroy_actor(w, me);
    } else if let Some(h) = entities::body_mut(w, id).and_then(|s| s.strike.as_deref_mut()) {
        h.over = over;
        h.once = once;
    }
}
