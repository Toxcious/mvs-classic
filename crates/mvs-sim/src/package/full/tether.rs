//! A cast shot can catch a declared body, drag it back, and recover the owner's
//! attachment. Its delayed return and pull run on the projectile clock.
use super::{decisions, entities, equipment, status};
use crate::{
    Real, World,
    actors::{
        ActorRef, Projectile, ProjectileExt, ProjectileId,
        projectile::{
            CollisionResponse, hitbox_active, set_gravity_scale, set_hitbox, set_instance_vars, set_platform_response,
            stop_simulating,
        },
        scripted::TetherState,
    },
    chars::CharState,
    combat::{
        HitPacket,
        hits::{actor_hit_enemy, apply_projectile_hit, dealer, projectile_blocks},
    },
    consts::DELTA_SECONDS,
    events::Event,
    fighter::{
        FighterId, actor_y,
        common::latent_frames,
        control::{attack_dodged, dodge_over},
        facing, in_hitstun, invulnerable,
        match_side::end_move_buff,
        moves::{Impulse, V2, force_move_to_point, is_falling},
        tick::jump_section_logic,
        traces::{
            OBJ_ITEM_DESTRUCTIBLE, OBJ_PAWN, OBJ_PHYSICS_BODY, OBJ_PROJECTILE_DESTRUCTIBLE, sphere_overlap_actors,
        },
    },
    math::{
        max, min, to_int32,
        ue::{SMALL_NUMBER, rot_from_x, safe_normal, size},
    },
    names::Name,
    world::{
        pawns::is_match_fighter,
        spawning::{destroy_projectile, k2_destroy_actor, owner_at_spawn},
        stage::ComponentMove,
    },
};
use mvs_data::{CharData, Props, Value};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Tether {
    health: Real,
    damage_delay: Real,
    gravity_delay: Real,
    gravity: Real,
    arena_delay: Real,
    launch_speed: Real,
    pull_seconds: Real,
    pull_exit_speed: Real,
    return_delay: Real,
    return_height: Real,
    return_range: [Real; 2],
    return_seconds: [Real; 2],
    grab_radius: Real,
    recover_attachment: bool,
    pub(super) bodies: Vec<u8>,
    section: String,
    impact: Impact,
}

// Copying the per-shot decision must not clone two property tables each tick.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(from = "Strike", into = "Strike")]
struct Impact(Arc<Strike>);

impl From<Strike> for Impact {
    fn from(hit: Strike) -> Self {
        Self(Arc::new(hit))
    }
}

impl From<Impact> for Strike {
    fn from(hit: Impact) -> Self {
        Arc::unwrap_or_clone(hit.0)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Strike {
    radius: Real,
    range: [Real; 2],
    scaling: [Real; 2],
    far_at: Real,
    close_damage: Real,
    close_knockback_loss: Real,
    close_audio: Option<String>,
    bounce_audio: Option<(String, Real)>,
    end_audio: Option<String>,
    shock_fx: Option<(String, Real)>,
    end_fx: Option<(String, Real)>,
    hit: Props,
    pull_hit: Props,
}

impl Tether {
    // Keep references on the shot class for presentation dependency checks.
    pub(super) fn bind(&self, d: &mut CharData, role: u8) -> Result<(), String> {
        let key = format!("@shot:{role}");
        let Some(actor) = d.fighter.actors.as_mut().and_then(|a| a.get_mut(&key)) else {
            return Err(format!("tether {key} needs a declared shot"));
        };
        let hit = self.impact.0.as_ref();
        for (key, name) in [
            ("@tether_close_audio", hit.close_audio.as_ref()),
            ("@tether_impact_audio", hit.bounce_audio.as_ref().map(|(s, _)| s)),
            ("@tether_end_audio", hit.end_audio.as_ref()),
            ("@tether_shock_fx", hit.shock_fx.as_ref().map(|(s, _)| s)),
            ("@tether_end_fx", hit.end_fx.as_ref().map(|(s, _)| s)),
        ] {
            if let Some(name) = name {
                actor.p.insert(key.into(), Value::Str(name.clone()));
            }
        }
        Ok(())
    }

    pub(crate) fn validate(&self, d: &CharData) -> Result<(), String> {
        let hit = self.impact.0.as_ref();
        let range = |[lo, hi]: [Real; 2]| (0.0..=65535.).contains(&lo) && (lo + 0.01..=65535.).contains(&hi);
        if !range(self.return_range) || !range(hit.range) {
            return Err("tether distance ranges must be increasing within 0..65535".into());
        }
        let [start, finish] = self.return_seconds;
        if [
            self.return_delay,
            self.damage_delay,
            self.gravity_delay,
            self.arena_delay,
            self.pull_seconds,
            start,
            finish,
        ]
        .into_iter()
        .any(|t| !(0.001..=60.).contains(&t))
            || finish < start
            || self.duration(0.) <= 0.
        {
            return Err("tether needs bounded positive delays and a positive return even at zero distance".into());
        }
        if [self.health, self.grab_radius, hit.radius].into_iter().any(|v| !(0.01..=65535.).contains(&v))
            || !(-1000.0..=1000.).contains(&self.gravity)
            || !(-65535.0..=65535.).contains(&self.return_height)
            || !(-65535.0..=65535.).contains(&self.pull_exit_speed)
            || [self.launch_speed, hit.close_knockback_loss, hit.scaling[0], hit.scaling[1]]
                .into_iter()
                .any(|v| !(0.0..=65535.).contains(&v))
            || !(0.0..=1.).contains(&hit.close_damage)
            || !(0.0..=1.).contains(&hit.far_at)
        {
            return Err("tether movement, health or impact settings out of range".into());
        }
        if self.section.is_empty()
            || !d.fighter.montages.values().any(|m| m.sections.iter().any(|s| s.name == self.section))
        {
            return Err(format!("tether requires a declared section {}", self.section));
        }
        if (self.recover_attachment || !self.bodies.is_empty()) && !equipment::installed(d) {
            return Err("tether recovery requires an attachment".into());
        }
        for (i, &id) in self.bodies.iter().enumerate() {
            if id >= 32
                || self.bodies[..i].contains(&id)
                || !d.fighter.actors.as_ref().is_some_and(|table| table.contains_key(&format!("@body:{id}")))
            {
                return Err(format!("tether requires unique declared body slots, got {id}"));
            }
        }
        if hit.close_audio.as_deref().is_some_and(|s| !equipment::cue_name(s))
            || hit.end_audio.as_deref().is_some_and(|s| !equipment::cue_name(s))
            || hit
                .bounce_audio
                .as_ref()
                .is_some_and(|(s, speed)| !equipment::cue_name(s) || !(0.0..=65535.).contains(speed))
            || [&hit.shock_fx, &hit.end_fx]
                .into_iter()
                .flatten()
                .any(|(s, scale)| !equipment::cue_name(s) || !(0.01..=64.).contains(scale))
        {
            return Err("tether cues need valid names, bounce speed in 0..65535 and effect scale in 0.01..64".into());
        }
        for (key, p) in [("tether.hit", &hit.hit), ("tether.pull_hit", &hit.pull_hit)] {
            super::objects::check_fields(key, "shot_hit", p)?;
            if !p.contains_key("Damage") || !p.contains_key("BaseKnockBack") {
                return Err(format!("{key} needs Damage and BaseKnockBack"));
            }
        }
        Ok(())
    }

    // The travel time extrapolates outside the authored range. Damage clamps instead.
    fn duration(&self, distance: Real) -> Real {
        let [near, far] = self.return_range;
        let [start, end] = self.return_seconds;
        start + ((distance - near) / (far - near)) * (end - start)
    }
}

const MONTAGE_ENDS: usize = 14;

pub(crate) fn ends(w: &World, f: FighterId) -> i32 {
    let CharState::Package(v) = &w.fighter(f).cs else { return 0 };
    v[MONTAGE_ENDS]
}

pub(crate) fn montage_ended(w: &mut World, f: FighterId, _m: Name) {
    if w.char_data(f)
        .fighter
        .pawn
        .get("@decisions")
        .and_then(Value::as_obj)
        .and_then(|p| p.get("tether"))
        .and_then(Value::as_obj)
        .is_some_and(|p| !p.is_empty())
        && let CharState::Package(v) = &mut w.fighter_mut(f).cs
    {
        v[MONTAGE_ENDS] = v[MONTAGE_ENDS].wrapping_add(1);
    }
}

fn shot(w: &World, id: ProjectileId) -> &Projectile {
    w.actors.projectiles.get(id).expect("live tether")
}

fn shot_mut(w: &mut World, id: ProjectileId) -> &mut Projectile {
    w.actors.projectiles.get_mut(id).expect("live tether")
}

fn state(w: &World, id: ProjectileId) -> Option<&TetherState> {
    let ProjectileExt::ScriptedShot(s) = &w.actors.projectiles.get(id)?.ext else { return None };
    s.tether.as_deref()
}

fn state_mut(w: &mut World, id: ProjectileId) -> &mut TetherState {
    let ProjectileExt::ScriptedShot(s) = &mut shot_mut(w, id).ext else { unreachable!("scripted shot") };
    s.tether.as_deref_mut().expect("begun tether")
}

fn owned(w: &World, a: ActorRef) -> Option<(ProjectileId, FighterId)> {
    let ActorRef::Projectile(id) = a else { return None };
    let p = w.actors.projectiles.get(id)?;
    let f = entities::state(w, a)?.creator;
    (!p.dead && p.owner == Some(f) && w.fighters.contains(f)).then_some((id, f))
}

pub(crate) fn begin(w: &mut World, a: ActorRef) {
    let Some((id, f)) = owned(w, a) else { return };
    let Some(t) = decisions::tether(w, a) else { return };
    let at = owner_at_spawn(w, f);
    let age = crate::real(shot(w, id).age);
    let refresh = t.recover_attachment && equipment::attached(w, f);
    if refresh {
        equipment::set_attached(w, f, false);
    }
    let s = TetherState {
        refresh,
        hp: t.health,
        pull: status::pull(w, f),
        kb_at: at.knocked_back_count,
        stun_was: at.buff_stunned,
        stun_age: at.buff_stun_age,
        montage_at: at.tether_ends,
        gravity_at: age + latent_frames(t.gravity_delay),
        arena_at: age + latent_frames(t.arena_delay),
        return_at: -1.,
        destroy_at: -1.,
        ..Default::default()
    };
    let p = shot_mut(w, id);
    set_platform_response(p, CollisionResponse::Overlap);
    if let ProjectileExt::ScriptedShot(ext) = &mut p.ext {
        ext.tether = Some(Box::new(s));
    }
}

pub(crate) fn bounce(w: &mut World, a: ActorRef) {
    let Some((id, f)) = owned(w, a) else { return };
    let Some(s) = state(w, id) else { return };
    if s.pull
        && !s.bounced
        && w.fighter(f).life.dead <= 0.
        && let Some(t) = decisions::tether(w, a)
    {
        let p = shot(w, id);
        let (x, y) = (p.x, p.y);
        end_move_buff(w, f);
        let mid = force_move_to_point(w, f, x, y, t.pull_seconds, 1., 0., t.pull_exit_speed, 0., false);
        let ally = &mut w.fighter_mut(f).team.ally;
        ally.move_id = to_int32(mid);
        ally.buff = max(latent_frames(t.pull_seconds) - 1., 1.);
    }
    state_mut(w, id).bounced = true;
    if hitbox_active(shot(w, id)) {
        set_hitbox(shot_mut(w, id), false);
    }
}

// The impact velocity is supplied by the movement callback before rebound.
pub(crate) fn bounce_audio(w: &mut World, id: ProjectileId, ivx: Real, ivy: Real) {
    if state(w, id).is_some()
        && let Some(t) = decisions::tether(w, ActorRef::Projectile(id))
        && let Some((name, speed)) = &t.impact.0.bounce_audio
        && size([0., ivx, ivy]) >= *speed
    {
        super::pilot::sound(w, id, name);
    }
}

fn emit_effect(w: &mut World, id: ProjectileId, effect: Option<&(String, Real)>) {
    let Some((name, scale)) = effect else { return };
    let Some(p) = w.actors.projectiles.get(id) else { return };
    let Some(f) = p.owner.and_then(|f| w.fighters.get(f)) else { return };
    let Some(vfx) = w.names.get(name) else { return };
    w.events.push(Event::ProjectileDeath {
        cls: p.cls,
        fighter: f.id,
        vfx: Some(vfx),
        x: p.x,
        y: p.y,
        ox: 0.,
        rot: [0.; 3],
        scale: *scale,
        tint: None,
        to: None,
    });
}

// Damage schedules a delayed destruction with no second impact.
// Ordinary destruction fires during the callback, ahead of EndPlay.
pub(crate) fn destroyed(w: &mut World, id: ProjectileId) {
    if w.scratch.reset_pass || state(w, id).is_none_or(|s| s.destroy_at >= 0.) {
        return;
    }
    let Some(t) = decisions::tether(w, ActorRef::Projectile(id)) else { return };
    let hit = t.impact.0.as_ref();
    emit_effect(w, id, hit.end_fx.as_ref());
    if let Some(audio) = &hit.end_audio {
        super::pilot::sound(w, id, audio);
    }
}

pub(crate) fn hit_enemy(w: &mut World, a: ActorRef) {
    let Some((id, f)) = owned(w, a) else { return };
    if state(w, id).is_some_and(|s| !s.bounced && !s.reel_closed)
        && hitbox_active(shot(w, id))
        && let Some(t) = decisions::tether(w, a)
        && let Some(section) = w.names.get(&t.section)
    {
        state_mut(w, id).reel_closed = true;
        jump_section_logic(w, f, section);
    }
}

impl Strike {
    fn scale(&self, packet: &mut HitPacket, distance: Real) -> bool {
        let [near, far] = self.range;
        let d = min(max((distance - near) / (far - near), 0.), 1.);
        let damage = packet.damage.unwrap_or(0.);
        let kb = packet.base_knock_back.unwrap_or(0.);
        let low = self.close_damage * damage;
        let low_kb = kb - self.close_knockback_loss;
        packet.damage = Some(low + d * (damage - low));
        packet.base_knock_back = Some(low_kb + d * (kb - low_kb));
        let distant = d >= self.far_at;
        packet.knock_back_scaling = Some(self.scaling[usize::from(distant)]);
        distant
    }

    fn apply(&self, w: &mut World, id: ProjectileId, f: FighterId) {
        if in_hitstun(w, f) {
            return;
        }
        let pull = state(w, id).is_some_and(|s| s.pull);
        let base = HitPacket::from_props(&w.names, if pull { &self.pull_hit } else { &self.hit }, None);
        let me = ActorRef::Projectile(id);
        let types = [OBJ_PHYSICS_BODY, OBJ_PAWN, OBJ_PROJECTILE_DESTRUCTIBLE, OBJ_ITEM_DESTRUCTIBLE].map(crate::real);
        let p = shot(w, id);
        let (x, y) = (p.x, p.y);
        for target in sphere_overlap_actors(w, x, y, self.radius, &types, &[Some(me)], -1.) {
            let ActorRef::Fighter(vic) = target else { continue };
            if owned(w, me).is_none() {
                break;
            }
            if !is_match_fighter(w, vic)
                || w.fighter(vic).team.team == w.fighter(f).team.team
                || w.fighter(vic).life.dead > 0.
                || crate::combat::phases::no_hit_by(w, f, vic)
            {
                continue;
            }
            let p = shot(w, id);
            let distance = size([0., p.x - w.fighter(f).body.x, p.y - actor_y(w, f)]);
            let mut packet = base.clone();
            if !self.scale(&mut packet, distance)
                && let Some(sound) = self.close_audio.as_ref().and_then(|s| w.names.get(s))
            {
                packet.on_hit_audio = Some(sound);
            }
            let dl = dealer(w, me);
            if projectile_blocks(w, &dl, vic) {
                continue;
            }
            if invulnerable(w, vic) {
                let (tick, aid) = (w.flow.tick, shot(w, id).attack_id);
                attack_dodged(w, me, vic, aid, packet.base_knock_back.unwrap_or(0.), tick, None, false);
                continue;
            }
            dodge_over(w, me, vic);
            let at = V2 { x: w.fighter(vic).body.x, y: actor_y(w, vic) };
            let pct = crate::combat::elem::charge_pct(w, me);
            if apply_projectile_hit(w, &dl, vic, &packet, &[], at, None, &[], pct) {
                actor_hit_enemy(w, &dl, vic);
                hit_enemy(w, me);
            }
        }
    }
}

fn overlaps(delta: [Real; 2], grab: Real, radius: Real, half_height: Real) -> bool {
    let dy = max(delta[1].abs() - max(half_height - radius, 0.), 0.);
    let reach = radius + grab;
    delta[0] * delta[0] + dy * dy <= reach * reach
}

// Check the declared pawn capsules in arena order. A slot in a different
// package, or an identical slot owned by the other player, cannot be caught.
fn catch(w: &mut World, id: ProjectileId, f: FighterId, t: &Tether, radius: Real) {
    if t.bodies.is_empty() || state(w, id).is_none_or(|s| s.cargo.is_some()) {
        return;
    }
    let p = shot(w, id);
    let (x, y) = (p.x, p.y);
    let found = w.actors.actors.iter().find_map(|(j, actor)| {
        if actor.dead || actor.owner != f {
            return None;
        }
        let b = entities::body(w, j)?;
        if b.tethered || b.entity.creator != f || !t.bodies.contains(&b.entity.role) {
            return None;
        }
        let motion = decisions::body_motion(w, ActorRef::Actor(j))?;
        let scale = actor.size_scale.unwrap_or(1.);
        overlaps([x - b.x, y - b.y], radius, motion.radius * scale, motion.half_height * scale).then_some(j)
    });
    if let Some(j) = found {
        let a = ActorRef::Actor(j);
        // Catch changes movement only. The carrier keeps its grant.
        if let Some(b) = entities::body_mut(w, j) {
            b.tethered = true;
            b.x = x;
            b.y = y;
            state_mut(w, id).cargo = Some(a);
        }
    }
}

pub(crate) fn activate(w: &mut World, a: ActorRef) {
    let Some((id, f)) = owned(w, a) else { return };
    let Some(s) = state(w, id) else { return };
    let Some(entity) = entities::state(w, a) else { return };
    if !entity.conditions[0] {
        if entity.conditions[1] {
            destroy_projectile(w, id, false);
        }
        return;
    }
    if s.activated {
        return;
    }
    let Some(t) = decisions::tether(w, a) else { return };
    state_mut(w, id).activated = true;
    if is_falling(w, f) {
        let p = shot(w, id);
        let [_, ux, uy] = safe_normal([0., p.x - w.fighter(f).body.x, p.y - actor_y(w, f)], SMALL_NUMBER);
        if w.fighter(f).life.dead <= 0. {
            w.fighter_mut(f).moves.impulse =
                Some(Impulse { vx: ux * t.launch_speed, vy: uy * t.launch_speed, xy: true, z: true, kind: 0, d: None });
        }
    } else if in_hitstun(w, f) {
        destroy_projectile(w, id, false);
        return;
    }
    emit_effect(w, id, t.impact.0.shock_fx.as_ref());
    t.impact.0.apply(w, id, f);
    if owned(w, a).is_none() {
        return;
    }
    let p = shot_mut(w, id);
    set_hitbox(p, false);
    // Deactivation stops the component while preserving its last velocity.
    let (vx, vy) = (p.vx, p.vy);
    stop_simulating(p);
    (p.vx, p.vy) = (vx, vy);
    let at = crate::real(p.age) + latent_frames(t.return_delay);
    state_mut(w, id).return_at = at;
    catch(w, id, f, &t, t.impact.0.radius);
}

pub(crate) fn damage(w: &mut World, a: ActorRef) -> bool {
    let Some((id, _)) = owned(w, a) else { return false };
    let Some(s) = state(w, id) else { return false };
    let Some(t) = decisions::tether(w, a) else { return false };
    let Some(entity) = entities::state(w, a) else { return false };
    let hp = s.hp - entity.damage;
    state_mut(w, id).hp = hp;
    if hp <= 0. {
        let p = shot_mut(w, id);
        set_gravity_scale(p, 0.);
        p.vx = 0.;
        p.vy = 0.;
        let at = crate::real(p.age) + latent_frames(t.damage_delay);
        state_mut(w, id).destroy_at = at;
    }
    true
}

fn interrupted(w: &mut World, id: ProjectileId, f: FighterId) -> bool {
    let owner = w.fighter(f);
    let kb = owner.attackers.knocked_back_count;
    let stunned = owner.buffs.buff_stunned;
    let age = owner.buffs.buff_stun_age;
    let count = ends(w, f);
    let s = state_mut(w, id);
    let fresh = stunned && (!s.stun_was || age <= s.stun_age);
    s.stun_was = stunned;
    s.stun_age = age;
    kb != s.kb_at || fresh || s.montage_at != count
}

fn start_return(w: &mut World, id: ProjectileId, f: FighterId, t: &Tether) {
    let tx = w.fighter(f).body.x;
    let ty = actor_y(w, f) + t.return_height;
    let p = shot(w, id);
    let (x, y) = (p.x, p.y);
    let seconds = t.duration(size([0., tx - x, ty - y]));
    let s = state_mut(w, id);
    s.mv = ComponentMove::call(s.mv, x, y, tx, ty, false, false, seconds, 0);
    let p = shot_mut(w, id);
    p.returning = true;
    p.pitch = rot_from_x([0., -(x - tx), y - ty])[0];
    p.rot_x = if x > tx { 1. } else { -1. };
}

pub(crate) fn tick(w: &mut World, a: ActorRef) {
    let ActorRef::Projectile(id) = a else { return };
    if state(w, id).is_none() {
        return;
    }
    let Some((_, f)) = owned(w, a) else {
        // A foreign owner never acquires the creator's movement or attachment controls.
        if entities::live(w, a) {
            destroy_projectile(w, id, false);
        }
        return;
    };
    if interrupted(w, id, f) {
        destroy_projectile(w, id, false);
        return;
    }
    let Some(t) = decisions::tether(w, a) else { return };
    let s = state(w, id).expect("begun tether");
    let (gravity_at, arena_at, return_at, destroy_at) = (s.gravity_at, s.arena_at, s.return_at, s.destroy_at);
    let p = shot(w, id);
    let age = crate::real(p.age);
    if let Some(mut mv) = s.mv {
        let done = mv.update(DELTA_SECONDS);
        state_mut(w, id).mv = Some(mv);
        let p = shot_mut(w, id);
        p.x = mv.x;
        p.y = mv.y;
        if done {
            destroy_projectile(w, id, false);
            return;
        }
    } else if s.bounced && size([0., p.vx, p.vy]) < 1. {
        let side = if facing(w, f) < 0. { -1. } else { 1. };
        let p = shot_mut(w, id);
        p.pitch = 0.;
        p.rot_x = side;
    }
    if age == gravity_at {
        set_gravity_scale(shot_mut(w, id), t.gravity);
    }
    if age == arena_at {
        set_instance_vars(w, id, vec![("DestroyOnExitedArena?".into(), Value::Bool(true))]);
    }
    if age == return_at {
        start_return(w, id, f, &t);
    }
    if age == destroy_at {
        destroy_projectile(w, id, false);
        return;
    }
    if return_at >= 0. {
        catch(w, id, f, &t, t.grab_radius);
    }
    if let Some(body @ ActorRef::Actor(j)) = state(w, id).and_then(|s| s.cargo)
        && entities::live(w, body)
    {
        let p = shot(w, id);
        let (x, y) = (p.x, p.y);
        if let Some(b) = entities::body_mut(w, j)
            && b.entity.creator == f
            && b.tethered
        {
            b.x = x;
            b.y = y;
        }
    }
}

pub(crate) fn end(w: &mut World, a: ActorRef) {
    let ActorRef::Projectile(id) = a else { return };
    let Some(f) = entities::state(w, a).map(|s| s.creator) else { return };
    let Some(s) = state(w, id) else { return };
    let (refresh, cargo) = (s.refresh, s.cargo);
    if refresh && w.fighters.contains(f) {
        equipment::set_attached(w, f, true);
    }
    if let Some(body @ ActorRef::Actor(j)) = cargo {
        if entities::live(w, body) {
            let has_owner = w.fighters.contains(f);
            if let Some(b) = entities::body_mut(w, j)
                && b.entity.creator == f
                && b.tethered
            {
                b.tethered = false;
                if has_owner {
                    // EndPlay returns the attachment. Only a physical
                    // pickup by the creator removes the carrier's grant.
                    b.follow_return = true;
                    k2_destroy_actor(w, body);
                }
            }
        } else if w.fighters.contains(f) {
            equipment::set_attached(w, f, true);
        }
    }
}

#[cfg(feature = "package-parity")]
pub(super) fn project(d: &CharData) -> Tether {
    use crate::registry::props::{flag_or, num_or, obj};
    let p = &d.fighter.actors.as_ref().unwrap()["FishingLure_C"].p;
    Tether {
        health: num_or(p, "HP", 1.),
        damage_delay: 0.25,
        gravity_delay: 0.2,
        gravity: 8.,
        arena_delay: 1.,
        launch_speed: 1800.,
        pull_seconds: 0.4,
        pull_exit_speed: 100.,
        return_delay: 0.075,
        return_height: 200.,
        return_range: [300., 2500.],
        return_seconds: [0.05, 0.3],
        grab_radius: 80.,
        recover_attachment: flag_or(p, "RefreshJerry", true),
        bodies: vec![10, 11],
        section: "Reel".into(),
        impact: Strike {
            radius: 250.,
            range: [400., 2200.],
            scaling: [14., 18.5],
            far_at: 0.75,
            close_damage: num_or(p, "RangeDamageDecay", 0.),
            close_knockback_loss: num_or(p, "RangeBaseKnockDecay", 0.),
            close_audio: Some("sfx_cha_tomandjerry_fishing_hit".into()),
            bounce_audio: Some(("sfx_cha_tomandjerry_fishing_impact".into(), 1500.)),
            shock_fx: Some(("PS_TomJerryNAUAIR_Shockwave".into(), 1.)),
            end_audio: flag_or(p, "ShowImpactVFX", true).then(|| "sfx_cha_tomandjerry_fishing_end".into()),
            end_fx: flag_or(p, "ShowImpactVFX", true).then(|| ("PS_LureDestroyed".into(), 1.3)),
            hit: obj(p, "SweetSpotHitDamage").unwrap().clone(),
            pull_hit: obj(p, "BaitHitDamage").unwrap().clone(),
        }
        .into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> (CharData, Tether) {
        let mut d = crate::package::body("mod.test.cord", Default::default());
        d.fighter.montages.insert(
            "Cast".into(),
            serde_json::from_str(
                r#"{
            "name":"Cast","length":1,"blendIn":0,"blendOut":0.1,"autoBlendOut":true,
            "blendOutTriggerTime":-1,"rateScale":1,"sections":[{"name":"Back","t":0,"next":"None"}],
            "slots":[],"notifies":[]
        }"#,
            )
            .unwrap(),
        );
        let t = serde_json::from_str(
            r#"{
            "health":2,"damage_delay":0.2,"gravity_delay":0.1,"gravity":3,"arena_delay":2,
            "launch_speed":500,"pull_seconds":0.3,"pull_exit_speed":50,"return_delay":0.1,
            "return_height":80,"return_range":[100,500],"return_seconds":[0.25,0.5],
            "grab_radius":16,"recover_attachment":false,"bodies":[],"section":"Back",
            "impact":{"radius":100,"range":[100,300],"scaling":[5,7],"far_at":0.75,
               "close_damage":0.5,"close_knockback_loss":3,
               "hit":{"Damage":8,"BaseKnockBack":10},"pull_hit":{"Damage":4,"BaseKnockBack":9}}
        }"#,
        )
        .unwrap();
        (d, t)
    }

    #[test]
    fn rejects_missing_bindings_invalid_hits_and_zero_duration_return() {
        let (d, mut t) = sample();
        t.validate(&d).unwrap();
        let original = serde_json::to_value(&t).unwrap();
        for (path, bad) in [
            ("/section", serde_json::json!("Unknown")),
            ("/bodies", serde_json::json!([4])),
            ("/impact/pull_hit/Damage", serde_json::json!(-1)),
            ("/impact/range", serde_json::json!([100, 100])),
            ("/impact/bounce_audio", serde_json::json!(["bounce", -1])),
            ("/impact/end_audio", serde_json::json!("pkg_")),
            ("/impact/shock_fx", serde_json::json!(["#unknown", 1.])),
            ("/impact/end_fx", serde_json::json!(["poof", 0.])),
            ("/return_seconds", serde_json::json!([0.125, 0.625])),
        ] {
            let mut changed = original.clone();
            *changed.pointer_mut(path).unwrap() = bad;
            let config: Tether = serde_json::from_value(changed).unwrap();
            assert!(config.validate(&d).is_err(), "{path}");
        }
        t.gravity = Real::INFINITY;
        assert!(t.validate(&d).is_err());
        let mut changed = original;
        changed["impact"]["extra"] = serde_json::json!(true);
        assert!(serde_json::from_value::<Tether>(changed).is_err());
    }

    #[test]
    fn return_time_extrapolates_while_impact_damage_clamps() {
        let (_, t) = sample();
        assert_eq!(t.duration(0.), 0.1875);
        assert_eq!(t.duration(900.), 0.75);
        for (range, damage, kb, scaling) in
            [(0., 4., 7., 5.), (200., 6., 8.5, 5.), (250., 7., 9.25, 7.), (900., 8., 10., 7.)]
        {
            let mut p = HitPacket { damage: Some(8.), base_knock_back: Some(10.), ..Default::default() };
            assert_eq!(t.impact.0.scale(&mut p, range), scaling == 7.);
            assert_eq!(p.damage, Some(damage));
            assert_eq!(p.base_knock_back, Some(kb));
            assert_eq!(p.knock_back_scaling, Some(scaling));
        }
    }

    #[test]
    fn grab_checks_the_body_capsule_including_its_round_caps() {
        assert!(overlaps([3., 9.], 2., 3., 8.));
        assert!(!overlaps([4., 9.], 2., 3., 8.));
        assert!(overlaps([5., 0.], 2., 3., 8.));
        assert!(!overlaps([5.1, 0.], 2., 3., 8.));
    }
}
