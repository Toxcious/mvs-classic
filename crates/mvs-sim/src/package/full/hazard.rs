//! A placed body arms a trigger sphere, snaps once and briefly deals a hit.
//! Timers follow the latent actions in chars/tom_and_jerry/trap.rs. The
//! optional ground probe binds platform motion and destruction at spawn.

mod placement;
pub(crate) use placement::{carry_entry, place, register, spawned};

#[cfg(test)]
mod tests;

use super::{decisions, entities, objects, status};
use crate::{
    Real, World,
    actors::{
        ActorId, ActorRef,
        scripted::HazardState,
        world_actor::{actor_cls, actor_dead, actor_owner, spawned_dead},
    },
    combat::{
        HitPacket,
        boxes::WorldSphere,
        elem::charge_pct,
        hits::{HitShape, actor_hit_enemy, apply_projectile_hit, dealer, hit_box_actor_hits, projectile_blocks},
        phases::{alive, can_be_hit_by, los_blocked, no_hit_by_team},
        spawned_hits::{class_rows, comp},
    },
    events::{Event, SoundKey},
    fighter::{
        FighterId,
        common::{actor_class_def, latent_frames, owner_team},
        control::{attack_dodged, dodge_over},
        invulnerable,
        moves::V2,
        traces::{
            OBJ_DAMAGE_DESTRUCTIBLE, OBJ_ITEM, OBJ_PAWN, OBJ_PHYSICS_BODY, OBJ_PROJECTILE_DESTRUCTIBLE,
            OBJ_WORLD_DYNAMIC, TraceBody, body_info, sphere_overlap_actors,
        },
    },
    name,
    registry::props::all_fighters,
    world::{blast::blast_timer_exit, spawning::k2_destroy_actor},
};
use mvs_data::{CharData, Props, Value};
use serde::{Deserialize, Serialize};

const CONTACT: i32 = 15;
const SNAP: i32 = 16;
const DETONATE: i32 = 17;
const LIMIT: usize = 512;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct Hazard {
    trigger_radius: Real,
    hit_radius: Real,
    hurt_radius: Real,
    arm_delay: Real,
    trigger_delay: Real,
    timeout: Real,
    hit_duration: Real,
    destroy_delay: Real,
    hit: Props,
    bait: Option<Bait>,
    pub(super) ground: Option<placement::Ground>,
    sounds: Option<Sounds>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
struct Sounds {
    contact: Option<String>,
    timeout: Option<String>,
    bait: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug)]
#[serde(deny_unknown_fields)]
struct Bait {
    damage: Real,
    base_knock_back: Real,
    knock_back_scaling: Real,
}

fn frames(seconds: Real) -> i32 {
    crate::math::to_int32(latent_frames(seconds))
}

fn hit_types() -> [Real; 6] {
    [OBJ_WORLD_DYNAMIC, OBJ_PAWN, OBJ_PHYSICS_BODY, OBJ_DAMAGE_DESTRUCTIBLE, OBJ_PROJECTILE_DESTRUCTIBLE, OBJ_ITEM]
        .map(crate::real)
}

impl Hazard {
    pub(crate) fn validate(&self, d: &CharData) -> Result<(), String> {
        if let Some(ground) = self.ground {
            ground.validate()?;
        }
        if let Some(s) = &self.sounds {
            if s.bait.is_some() && self.bait.is_none() {
                return Err("hazard.sounds.bait requires bait".into());
            }
            if [s.contact.as_deref(), s.timeout.as_deref(), s.bait.as_deref()]
                .into_iter()
                .flatten()
                .any(|key| !super::equipment::cue_name(key))
            {
                return Err("hazard.sounds needs valid event names".into());
            }
        }
        if ![self.trigger_radius, self.hit_radius, self.hurt_radius].into_iter().all(|r| (0.01..=65535.).contains(&r)) {
            return Err("hazard requires trigger_radius, hit_radius and hurt_radius in 0.01..65535".into());
        }
        if !(0.0..=600.).contains(&self.arm_delay)
            || !(0.0..=60.).contains(&self.trigger_delay)
            || !(0.001..=600.).contains(&self.timeout)
            || frames(self.timeout) <= frames(self.arm_delay)
        {
            return Err("hazard needs arm_delay before timeout (at most 600s) and trigger_delay in 0..60s".into());
        }
        if !(0.001..=60.).contains(&self.hit_duration) || !(self.hit_duration..=60.).contains(&self.destroy_delay) {
            return Err("hazard needs positive hit_duration through destroy_delay, at most 60s".into());
        }
        objects::check_fields("hazard.hit", "shot_hit", &self.hit)?;
        if !self.hit.contains_key("Damage") || self.hit.get("HitOnlyOneFighter").and_then(Value::as_bool) == Some(true)
        {
            return Err("hazard.hit requires Damage and does not support HitOnlyOneFighter".into());
        }
        if let Some(b) = self.bait {
            if !status::supports_follow(d) {
                return Err("hazard.bait needs the follow status".into());
            }
            if ![b.damage, b.base_knock_back, b.knock_back_scaling].into_iter().all(|x| (0.0..=65535.).contains(&x)) {
                return Err("hazard.bait damage and knockback must be in 0..65535".into());
            }
        }
        Ok(())
    }

    // Melee and spawned hits read channels off the actor's class template.
    pub(crate) fn bind(&self, d: &mut CharData, role: u8) -> Result<(), String> {
        let key = format!("@body:{role}");
        let Some(actor) = d.fighter.actors.as_mut().and_then(|a| a.get_mut(&key)) else {
            return Err(format!("hazard {key} needs a declared body"));
        };
        let sphere = |radius: Real, profile: &str| {
            let mut info: Props = [("CollisionProfileName".into(), Value::Str(profile.into()))].into();
            if profile == "Custom" {
                let overlap = Value::Obj(
                    [
                        ("Channel".into(), Value::Str("ProjectileDestructible".into())),
                        ("Response".into(), Value::Str("ECR_Overlap".into())),
                    ]
                    .into(),
                );
                info.insert(
                    "CollisionResponses".into(),
                    Value::Obj([("ResponseArray".into(), Value::Arr(vec![overlap]))].into()),
                );
            }
            Value::Obj(
                [("SphereRadius".into(), Value::Num(f64::from(radius))), ("BodyInstance".into(), Value::Obj(info))]
                    .into(),
            )
        };
        actor.p.insert("HitBoxDamage".into(), Value::Obj(self.hit.clone()));
        // Without a root template, the trace gather lets damage through the
        // capsule even when it misses the smaller destructible sphere.
        let profile = Value::Obj([("CollisionProfileName".into(), Value::Str("OverlapAllDynamic".into()))].into());
        actor.components.insert("Capsule".into(), Value::Obj([("BodyInstance".into(), profile)].into()));
        actor
            .components
            .insert("Comp_Actor_Destructible".into(), Value::Obj([("IsProjectile".into(), Value::Bool(true))].into()));
        actor.components.insert("ProjectileCollision".into(), sphere(self.hurt_radius, "ProjectileDestructible"));
        actor.components.insert("TriggerVolume".into(), sphere(self.trigger_radius, "Custom"));
        actor.components.insert("HitBox".into(), sphere(self.hit_radius, "Custom"));
        Ok(())
    }

    fn initial(&self) -> HazardState {
        HazardState {
            bait_visible: true,
            aura: true,
            hit_radius: self.hit_radius,
            hit_types: hit_types().to_vec(),
            arm_at: frames(self.arm_delay),
            timeout_at: frames(self.timeout),
            ..Default::default()
        }
    }
}

#[cfg(feature = "package-parity")]
pub(super) fn project(d: &CharData) -> Hazard {
    let def = &d.fighter.actors.as_ref().unwrap()["MouseTrap_SpawnedActor_C"];
    let num = |p: &Props, key: &str| crate::math::narrow(p[key].as_f64().unwrap());
    let component = |key: &str| def.components[key].as_obj().unwrap();
    assert_eq!(crate::combat::spawned_hits::hit_box_types(Some(component("HitBox"))), hit_types());
    Hazard {
        trigger_radius: num(component("TriggerVolume"), "SphereRadius"),
        hit_radius: num(component("HitBox"), "SphereRadius"),
        // A sphere component without a saved radius keeps its native default.
        hurt_radius: component("ProjectileCollision")
            .get("SphereRadius")
            .and_then(Value::as_f64)
            .map_or(32., crate::math::narrow),
        arm_delay: num(&def.p, "SetDelay"),
        trigger_delay: num(&def.p, "TriggerTime"),
        timeout: 12.,
        hit_duration: 0.15,
        destroy_delay: 0.4,
        hit: def.p["HitBoxDamage"].as_obj().unwrap().clone(),
        bait: Some(Bait { damage: 5., base_knock_back: 1200., knock_back_scaling: 15. }),
        ground: Some(placement::Ground::project()),
        sounds: Some(Sounds {
            contact: Some("sfx_cha_tomandjerry_trap_activate".into()),
            timeout: Some("sfx_cha_tomandjerry_trap_death".into()),
            bait: Some("sfx_cha_tomandjerry_trap_cheese".into()),
        }),
    }
}

fn state(w: &World, id: ActorId) -> Option<&HazardState> {
    entities::body(w, id)?.hazard.as_deref()
}

fn state_mut(w: &mut World, id: ActorId) -> Option<&mut HazardState> {
    entities::body_mut(w, id)?.hazard.as_deref_mut()
}

enum Cue {
    Contact,
    Timeout,
    Bait,
}

fn sound(w: &mut World, id: ActorId, cue: Cue) {
    let Some(s) = decisions::hazard(w, ActorRef::Actor(id)).and_then(|r| r.sounds.as_ref()) else { return };
    let key = match cue {
        Cue::Contact => &s.contact,
        Cue::Timeout => &s.timeout,
        Cue::Bait => &s.bait,
    };
    let Some(event) = key.as_deref() else { return };
    let Some(ev) = w.names.get(event) else { return };
    let Some(actor) = w.actors.actors.get(id) else { return };
    let Some(fighter) = entities::body_event_fighter(w, actor, event) else { return };
    let Some(body) = entities::body(w, id) else { return };
    let key = (!matches!(cue, Cue::Bait)).then_some(SoundKey { tag: name!("ak"), n: actor.seq });
    let event = Event::Sound { fighter, ev, x: Some(body.x), y: Some(body.y), hit: None, pooled: false, key };
    w.events.push(event);
}

// The shared body end hook has its own one-shot guard. Stop the object's
// posts even if it despawned before the first timed sound played.
pub(crate) fn end(w: &mut World, id: ActorId) {
    let Some(s) = decisions::hazard(w, ActorRef::Actor(id)).and_then(|r| r.sounds.as_ref()) else { return };
    // Both posts share the same ak key, which depends only on the actor sequence.
    let Some(event) = s.contact.as_deref().or(s.timeout.as_deref()) else { return };
    let Some(a) = w.actors.actors.get(id) else { return };
    let Some(fighter) = entities::body_event_fighter(w, a, event) else { return };
    let key = SoundKey { tag: name!("ak"), n: a.seq };
    w.events.push(Event::SoundStop { fighter, key, fade: Some(0.), ev: None, curve: None, cut: false });
}

// Damage may reach a body before its first step.
fn prepare(w: &mut World, id: ActorId) -> bool {
    if state(w, id).is_some() {
        return true;
    }
    let Some(rule) = decisions::hazard(w, ActorRef::Actor(id)) else { return false };
    let hit = HitPacket::from_props(&w.names, &rule.hit, None);
    let state = rule.initial();
    let Some(body) = entities::body_mut(w, id) else { return false };
    body.hazard = Some(Box::new(state));
    body.hit = hit;
    true
}

fn publish(w: &mut World, id: ActorId, kind: i32, target: Option<ActorRef>) {
    let a = ActorRef::Actor(id);
    if !entities::live(w, a) {
        return;
    }
    let Some(body) = entities::body_mut(w, id) else { return };
    let Some(h) = &body.hazard else { return };
    body.entity.words[6..=8].copy_from_slice(&[h.baited, h.gated, h.active].map(i32::from));
    decisions::emit(w, a, kind, target);
}

fn snap(w: &mut World, id: ActorId, target: Option<ActorRef>) {
    // Audio Trigger and the hit gate each have their own DoOnce. A timeout
    // or a broken platform closes only the latter.
    if target.is_some() && state_mut(w, id).is_some_and(|h| !std::mem::replace(&mut h.audio_once, true)) {
        sound(w, id, Cue::Contact);
    }
    let Some(rule) = decisions::hazard(w, ActorRef::Actor(id)) else { return };
    let delay = rule.trigger_delay;
    let Some(body) = entities::body_mut(w, id) else { return };
    let Some(h) = &mut body.hazard else { return };
    if schedule(h, body.entity.age, delay) {
        publish(w, id, SNAP, target);
    }
}

fn schedule(h: &mut HazardState, age: i32, delay: Real) -> bool {
    if h.gated {
        return false;
    }
    h.gated = true;
    h.sprung = true;
    h.bait_visible = false;
    h.detonate = Some(age.saturating_add(frames(delay)));
    true
}

// A second activation leaves both pending delays at their original times.
fn activate(h: &mut HazardState, age: i32, duration: Real, destroy: Real) -> bool {
    if h.active {
        return false;
    }
    h.active = true;
    h.aura = false;
    h.off.get_or_insert_with(|| age.saturating_add(frames(duration)));
    h.destroy.get_or_insert_with(|| age.saturating_add(frames(destroy)));
    true
}

fn detonate(w: &mut World, id: ActorId) {
    let Some(rule) = decisions::hazard(w, ActorRef::Actor(id)) else { return };
    let (duration, destroy) = (rule.hit_duration, rule.destroy_delay);
    if let Some(body) = entities::body_mut(w, id)
        && let Some(h) = &mut body.hazard
        && activate(h, body.entity.age, duration, destroy)
    {
        publish(w, id, DETONATE, None);
    }
}

pub(crate) fn damaged(w: &mut World, id: ActorId) -> bool {
    if !entities::live(w, ActorRef::Actor(id)) || !prepare(w, id) {
        return false;
    }
    if let Some(h) = state_mut(w, id) {
        h.sprung = true;
    }
    detonate(w, id);
    true
}

fn accepts(w: &World, me: ActorRef, other: ActorRef) -> bool {
    if me == other || !entities::live(w, other) {
        return false;
    }
    if let ActorRef::Fighter(f) = other {
        return w.fighter(f).life.dead == 0.;
    }
    if let ActorRef::Item(it) = other
        && w.actors.items.get(it).is_none_or(|i| i.no_collision == Some(true))
    {
        return false;
    }
    let (Some(cls), Some(owner)) = (actor_cls(w, other), actor_owner(w, other)) else { return false };
    spawned_dead(w, other) == Some(false)
        && actor_class_def(w, owner, cls)
            .and_then(|d| d.ifaces.as_deref())
            .is_some_and(|s| s.split_ascii_whitespace().any(|i| i == "BPI_SpawnedActor_C"))
}

fn bait(w: &mut World, id: ActorId, owner: FighterId, ally: FighterId) {
    let Some(b) = decisions::hazard(w, ActorRef::Actor(id)).and_then(|r| r.bait) else { return };
    // A reflected child cannot stack the new owner's ally grant, even in a mirror.
    if entities::body(w, id).is_none_or(|b| b.entity.creator != owner) || !status::has_follow(w, owner, ally) {
        return;
    }
    let Some(body) = entities::body_mut(w, id) else { return };
    let Some(h) = &mut body.hazard else { return };
    if h.baited {
        return;
    }
    h.baited = true;
    h.bait_visible = true;
    sound(w, id, Cue::Bait);
    status::add_follow_stack(w, owner, ally);
    let Some(body) = entities::body_mut(w, id) else { return };
    body.hit.damage = Some(b.damage);
    body.hit.base_knock_back = Some(b.base_knock_back);
    body.hit.knock_back_scaling = Some(b.knock_back_scaling);
}

fn entered(w: &mut World, id: ActorId, other: ActorRef) {
    let Some(owner) = actor_owner(w, ActorRef::Actor(id)) else { return };
    let team = match other {
        ActorRef::Fighter(f) => w.fighter(f).team.team,
        _ => owner_team(w, other),
    };
    let enemy = team != w.fighter(owner).team.team;
    let mut trigger = enemy;
    if let ActorRef::Fighter(f) = other {
        if !enemy {
            bait(w, id, owner, f);
        } else if invulnerable(w, f) {
            trigger = false;
            if let Some(h) = state_mut(w, id)
                && h.invulnerable.len() < LIMIT
                && !h.invulnerable.contains(&other)
            {
                h.invulnerable.push(other);
            }
        }
    }
    publish(w, id, CONTACT, Some(other));
    if trigger && entities::live(w, ActorRef::Actor(id)) {
        snap(w, id, Some(other));
    }
}

fn scale(w: &World, id: ActorId) -> Real {
    w.actors.actors.get(id).and_then(|a| a.size_scale).unwrap_or(1.)
}

pub(crate) fn destructible(w: &World, id: ActorId) -> Option<&Props> {
    comp(w, ActorRef::Actor(id), "Comp_Actor_Destructible")
}

pub(crate) fn hurt_box(w: &World, id: ActorId) -> Option<WorldSphere> {
    let a = ActorRef::Actor(id);
    if !entities::live(w, a) || state(w, id).is_some_and(|h| h.no_collision) {
        return None;
    }
    let h = decisions::hazard(w, a)?;
    let b = entities::body(w, id)?;
    Some(WorldSphere { x: b.x, y: b.y, r: h.hurt_radius * scale(w, id), ..WorldSphere::default() })
}

pub(crate) fn bodies(w: &World, id: ActorId, out: &mut Vec<TraceBody>) {
    let a = ActorRef::Actor(id);
    if !entities::live(w, a) || state(w, id).is_some_and(|h| h.no_collision) {
        return;
    }
    let Some(rule) = decisions::hazard(w, a) else { return };
    let Some(b) = entities::body(w, id) else { return };
    let k = scale(w, id);
    let mut add = |component, info: Option<crate::fighter::traces::BodyInfo>, radius: Real, half_height: Real| {
        let Some(info) = info.filter(|i| i.on && i.kind >= 0) else { return };
        let l = (half_height - radius) * k;
        out.push(TraceBody {
            ax: b.x,
            ay: b.y - l,
            bx: b.x,
            by: b.y + l,
            hx: 0.,
            hy: 0.,
            r: radius * k,
            z: Real::NAN,
            object_type: info.kind,
            profile: info.profile,
            component,
            actor: Some(a),
            platform: -1,
            blocks: info.blocks,
            poly: None,
            floor: None,
        });
    };
    // Spawned actor root capsule defaults, then the query spheres at its centre.
    add(name!("Capsule"), body_info(comp(w, a, "Capsule"), None), 22., 44.);
    let mut sphere = |key: &str, name, r| add(name, body_info(comp(w, a, key), None), r, r);
    sphere("ProjectileCollision", name!("ProjectileCollision"), rule.hurt_radius);
    if let Some(h) = &b.hazard {
        if b.entity.age >= h.arm_at {
            sphere("TriggerVolume", name!("TriggerVolume"), rule.trigger_radius);
        }
        if h.active {
            sphere("HitBox", name!("HitBox"), rule.hit_radius);
        }
    }
}

// An actor may despawn after this overlap but before the frame is recorded.
// Keep its spawn sequence here. Items use a separate counter.
fn contact_key(w: &World, a: ActorRef) -> i32 {
    match a {
        ActorRef::Fighter(f) => w.fighter(f).id,
        ActorRef::Item(it) => -1 - w.actors.items.get(it).map_or(0, |i| i.seq),
        _ => 1000 + crate::actors::ground_wave::actor_key(w, a).map_or(0, |(_, n)| n),
    }
}

// Like the native trap the sphere sees the end positions of this frame.
fn overlaps(w: &mut World, id: ActorId) {
    let me = ActorRef::Actor(id);
    let Some(body) = entities::body(w, id) else { return };
    let Some(rule) = decisions::hazard(w, me) else { return };
    let (x, y, r) = (body.x, body.y, rule.trigger_radius * scale(w, id));
    let types = [OBJ_WORLD_DYNAMIC, OBJ_PAWN, OBJ_PHYSICS_BODY, OBJ_PROJECTILE_DESTRUCTIBLE, OBJ_ITEM].map(crate::real);
    let mut found = sphere_overlap_actors(w, x, y, r, &types, &[Some(me)], crate::real(OBJ_WORLD_DYNAMIC));
    found.retain(|&o| accepts(w, me, o));
    found.truncate(LIMIT);
    let keys: Vec<_> = found.iter().map(|&a| contact_key(w, a)).collect();
    let Some(h) = state_mut(w, id) else { return };
    // End overlaps precede begins. Keep the begin order of actors still
    // inside even if the gather encountered their shapes in a new order.
    h.invulnerable.retain(|a| found.contains(a));
    h.inside.retain(|k| keys.contains(k));
    for (other, key) in found.into_iter().zip(keys) {
        if !entities::live(w, me) {
            return;
        }
        if entities::live(w, other)
            && let Some(h) = state_mut(w, id)
            && !h.inside.contains(&key)
        {
            h.inside.push(key);
            entered(w, id, other);
        }
    }
}

fn due(at: &mut Option<i32>, age: i32) -> bool {
    at.take_if(|t| *t <= age).is_some()
}

pub(crate) fn tick(w: &mut World, a: ActorRef) {
    let ActorRef::Actor(id) = a else { return };
    if !entities::live(w, a) || !prepare(w, id) {
        return;
    }
    placement::ride(w, id);
    let Some(body) = entities::body(w, id) else { return };
    let age = body.entity.age;
    let Some(h) = &body.hazard else { return };
    let armed = age >= h.arm_at;
    let expired = age == h.timeout_at;
    // ReceiveTick runs before the delays and the next overlap list.
    if !h.gated {
        let target = h
            .invulnerable
            .iter()
            .copied()
            .find(|&a| matches!(a, ActorRef::Fighter(f) if w.fighters.contains(f) && !invulnerable(w, f)));
        if let Some(target) = target {
            snap(w, id, Some(target));
            if let Some(h) = state_mut(w, id) {
                h.invulnerable.clear();
            }
        }
    }
    if expired && entities::live(w, a) {
        snap(w, id, None);
        sound(w, id, Cue::Timeout);
    }
    if !entities::live(w, a) {
        return;
    }
    if state_mut(w, id).is_some_and(|h| due(&mut h.detonate, age)) {
        detonate(w, id);
    }
    let Some(body) = entities::body_mut(w, id) else { return };
    let Some(h) = &mut body.hazard else { return };
    if due(&mut h.off, age) {
        h.active = false;
        h.hit_set.clear();
        h.over.clear();
        h.once.clear();
        body.entity.words[8] = 0;
    }
    let collision = !h.no_collision;
    if due(&mut h.destroy, age)
        || blast_timer_exit(
            body.destroy_on_exit,
            &mut h.blast_at,
            &body.blast_bounds,
            crate::real(age - 1),
            body.x,
            body.y,
        )
    {
        k2_destroy_actor(w, a);
    } else if armed && collision && entities::live(w, a) {
        overlaps(w, id);
    }
}

pub(crate) fn hits(w: &mut World, id: ActorId) {
    let me = ActorRef::Actor(id);
    let Some(body) = entities::body(w, id) else { return };
    let Some(h) = body.hazard.as_ref().filter(|h| h.active && !h.no_collision) else { return };
    let Some(owner) = actor_owner(w, me) else { return };
    let (x, y, r) = (body.x, body.y, h.hit_radius * scale(w, id));
    let (packet, attack_id) = (body.hit.clone(), body.attack_id);
    let team = w.fighter(owner).team.team;
    for vic in all_fighters(w) {
        if !entities::live(w, me) {
            return;
        }
        let key = w.fighter(vic).id;
        if !can_be_hit_by(w, team, Some(owner), vic)
            || !alive(w, vic)
            || no_hit_by_team(w, team, vic)
            || state(w, id).is_none_or(|s| s.hit_set.contains(&key) || s.hit_set.len() >= LIMIT)
            || !crate::chars::harley::actors::touches(w, owner, vic, x, y, r, true)
        {
            continue;
        }
        let (vx, vy) = (w.fighter(vic).body.x, w.fighter(vic).body.y);
        if (packet.do_los_check == Some(true) && los_blocked(w, x, y, vx, vy))
            || projectile_blocks(w, &dealer(w, me), vic)
        {
            continue;
        }
        if invulnerable(w, vic) {
            let tick = w.flow.tick;
            attack_dodged(w, me, vic, attack_id, packet.base_knock_back.unwrap_or(0.), tick, None, false);
            continue;
        }
        dodge_over(w, me, vic);
        if packet.hit_each_actor_only_once == Some(true)
            && let Some(h) = state_mut(w, id)
        {
            h.hit_set.insert(key);
        }
        let rows = class_rows(w, me);
        let d = dealer(w, me);
        // The shared damage path emits HitAnything to the package body.
        if apply_projectile_hit(w, &d, vic, &packet, &rows, V2 { x, y }, None, &[], charge_pct(w, me)) {
            actor_hit_enemy(w, &d, vic);
        }
    }
    if !entities::live(w, me) {
        return;
    }
    let Some(h) = state_mut(w, id) else { return };
    let types = h.hit_types.clone();
    let (mut over, mut once) = (std::mem::take(&mut h.over), std::mem::take(&mut h.once));
    hit_box_actor_hits(w, me, &packet, &types, Some(HitShape::Sphere { x, y, r }), &mut over, &mut once);
    over.retain(|&o| !actor_dead(w, o));
    once.retain(|&o| !actor_dead(w, o));
    if over.len() > LIMIT || once.len() > LIMIT {
        // Never forget a live victim and hit it twice if the scene overflows.
        if entities::live(w, me) {
            k2_destroy_actor(w, me);
        }
    } else if let Some(h) = state_mut(w, id) {
        h.over = over;
        h.once = once;
    }
}
