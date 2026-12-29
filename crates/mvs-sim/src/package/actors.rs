//! Package-local actor classes compiled into ActorDef. Every live instance
//! uses the projectile arena, contact queues, damage handlers and stock cleanup.
use super::moves::{Power, aim, numbers};
mod curve;
mod pulses;
use crate::{
    Real, World,
    actors::{
        ProjectileClass, ProjectileId,
        projectile::{self, CollisionResponse, Projectile, StepEnd},
        projectile_move,
    },
    fighter::{self, FighterId},
    names::Name,
    world::{spawning, stage_query::Shapes},
};
use mvs_data::{CharData, Props, Value, fighter::ActorDef};
use serde::Deserialize;

pub(super) fn stamp(props: &mut Props, action: i32, index: usize) {
    props.insert("@action".into(), Value::Num(f64::from(action)));
    props.insert("@index".into(), Value::Num(f64::from(u32::try_from(index).expect("bounded records"))));
}

pub(super) fn origin(props: &Props) -> Option<(i32, i32)> {
    // Both values are small integer indices written only by stamp.
    #[allow(clippy::cast_possible_truncation)]
    Some((props.get("@action")?.as_f64()? as i32, props.get("@index")?.as_f64()? as i32))
}

pub(crate) const SPAWN: &str = "@package.spawn";
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Spawn {
    pub at: numbers::Mark,
    model: Option<String>,
    health: Option<u16>,
    homing: Option<u16>,
    rehit: Option<u16>,
    #[serde(default)]
    ride: bool,
    #[serde(default)]
    passive: bool,
    #[serde(default)]
    settle: bool,
    next: Option<Box<Spawn>>,
    trigger: Option<String>,
    offset: [i16; 2],
    #[serde(default)]
    socket: Socket,
    pose_socket: Option<String>,
    frames: u16,
    #[serde(default)]
    delay: u16,
    radius: u16,
    hit: Power,
    owner_pause: Option<u16>,
    #[serde(default)]
    mirror: bool,
    #[serde(default)]
    contact: Vec<super::contact::Contact>,
    motion: Motion,
    #[serde(default)]
    end: Ends,
    #[serde(default)]
    clank: bool,
    #[serde(default)]
    reflectable: bool,
    #[serde(default)]
    pub(super) heal_ally: u8,
    #[serde(default)]
    spend_rage: bool,
    when: Option<String>,
    on_spawn: Option<Vec<super::effects::Action>>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Socket {
    #[default]
    Root,
    Feet,
    Hand,
    Ally,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Motion {
    Pulses {
        interval: u16,
        stages: Vec<Vec<pulses::Sphere>>,
        fallback: Option<[i16; 3]>,
    },
    Shot {
        #[serde(deserialize_with = "numbers::pair")]
        velocity: [f64; 2],
        aim: Option<aim::Aim>,
        gravity: u16,
        #[serde(default)]
        arm_on_move: bool,
        #[serde(default)]
        gravity_delay_ms: u16,
        #[serde(default)]
        max_speed: u16,
        #[serde(default)]
        size_percent: Option<u16>,
        #[serde(default)]
        capsule: Option<[u16; 2]>,
        curve: Option<Vec<curve::Key>>,
    },
    Wave {
        interval: u16,
        stride: i16,
    },
    Item {
        speed_percent: u16,
        gravity: u16,
        bounce: u16,
    },
    Burst,
    Attached {
        activate: u16,
        detach: u16,
        size_percent: Option<u16>,
    },
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Ends {
    hit: bool,
    ground: bool,
    wall: bool,
    interruption: bool,
    stock_loss: bool,
}

impl Spawn {
    pub(super) fn item(&self) -> bool {
        matches!(self.motion, Motion::Item { .. })
    }

    pub(super) fn helper(&self, d: &mut CharData, key: &str) -> Result<(), String> {
        if self.at.position() != 0.
            || self.when.is_some()
            || self.on_spawn.is_some()
            || self.spend_rage
            || self.end.interruption
            || self.heal_ally != 0
            || self.pose_socket.is_some()
            || matches!(self.socket, Socket::Ally)
            || !matches!(self.motion, Motion::Shot { gravity: 0, aim: None, curve: None, .. })
        {
            return Err("helper needs an unconditional shot at zero with no gravity, aim, curve, attachment, interruption, healing or spawn effects".into());
        }
        self.install(d, key, key, None)
    }

    pub(super) fn attachment(&self) -> Option<(u16, u16)> {
        if let Motion::Attached { activate, detach, .. } = self.motion { Some((activate, detach)) } else { None }
    }

    pub(super) fn install(
        &self,
        d: &mut CharData,
        key: &str,
        name: &str,
        origin: Option<(i32, usize)>,
    ) -> Result<(), String> {
        if self.delay >= self.frames {
            return Err(format!("delay {} must precede expiry at {} frames", self.delay, self.frames));
        }
        if self.radius == 0 {
            return Err("radius must be positive".into());
        }
        let mut p = self.hit.actor_packet(name).map_err(|why| format!("hit.{why}"))?;
        if self.mirror {
            p.insert("KnockBackMirror".into(), Value::Bool(true));
        }
        p.insert("HitOnlyOneFighter".into(), Value::Bool(self.end.hit));
        let mut vars = Props::new();
        if let Some(ticks) = self.owner_pause {
            vars.insert("@owner_pause".into(), Value::Num(f64::from(ticks) / 60.));
            vars.insert("ApplyHitPauseToOwner".into(), Value::Bool(true));
        }
        if let Some(next) = &self.next {
            if self.item()
                || self.reflectable
                || key.matches(".next").count() >= 8
                || next.at.position() != 0.
                || next.item()
                || next.end.interruption
                || next.attachment().is_some()
                || next.pose_socket.is_some()
                || next.heal_ally != 0
            {
                return Err(
                    "next needs a free actor at 0, up to 8 replacements, without item, reflection or attachment".into(),
                );
            }
            let child = format!("{key}.next");
            next.install(d, &child, name, origin).map_err(|why| format!("next.{why}"))?;
            vars.insert("@next".into(), Value::Str(child));
        }
        if let Some(t) = &self.trigger {
            let guard = format!("@guard.{t}");
            if self.reflectable || !d.fighter.pawn.contains_key(&guard) {
                return Err(format!("trigger expected owner guard, got {t}"));
            }
            vars.insert("@trigger".into(), Value::Str(guard));
        }
        if self.homing.is_some() && !matches!(self.motion, Motion::Shot { aim: None, curve: None, .. }) {
            return Err("homing requires a free shot without aim or curve".into());
        }
        for (k, v) in [("@health", self.health), ("@homing", self.homing), ("@rehit", self.rehit)] {
            if let Some(v) = v {
                if v == 0 || self.item() {
                    return Err(format!("{k} requires a positive value on a projectile"));
                }
                vars.insert(k.into(), Value::Num(f64::from(v)));
            }
        }
        if self.ride {
            vars.insert("@ride".into(), Value::Bool(true));
        }
        if let Some(model) = &self.model {
            if !super::guards::identifier(model) {
                return Err("model invalid".into());
            }
            vars.insert("@model".into(), Value::Str(model.clone()));
            vars.insert("@package".into(), Value::Str(d.key.clone()));
        }
        if let Some((action, index)) = origin {
            stamp(&mut vars, action, index);
            vars.insert("@montage".into(), Value::Str(name.into()));
        }
        if let Some(name) = &self.when {
            let guard = format!("@guard.{name}");
            if !d.fighter.pawn.contains_key(&guard) {
                return Err(format!("when unknown guard {name}"));
            }
            vars.insert("when".into(), Value::Str(guard));
        }
        if let Some(actions) = &self.on_spawn {
            vars.insert("on_spawn".into(), super::effects::state_list(d, actions).map_err(|e| format!("on_spawn{e}"))?);
        }
        super::contact::compile(d, &self.contact, true, &mut vars)?;
        if self.heal_ally != 0 && vars.contains_key("periodic") {
            return Err("contact cannot combine periodic and instant healing".into());
        }
        if self.reflectable {
            if !matches!(self.motion, Motion::Shot { .. } | Motion::Item { .. }) || self.end.interruption {
                return Err("reflectable needs an item or free shot without cast interruption".into());
            }
            vars.insert("CanBeReflected".into(), Value::Bool(true));
        }
        vars.insert("HitBoxDamage".into(), Value::Obj(p));
        for (k, v) in [
            ("Die With Instigator", self.end.stock_loss),
            ("DestroyOnHitFighter", self.end.hit),
            ("CanProjectileClank", self.clank),
            ("TakesDamage", self.clank || self.health.is_some()),
            ("DestroyOnExitedArena?", true),
            ("ground", self.end.ground),
            ("passive", self.passive),
            ("settle", self.settle),
            ("wall", self.end.wall),
            ("interrupt", self.end.interruption),
            ("spend", self.spend_rage),
        ] {
            vars.insert(k.into(), Value::Bool(v));
        }
        let (velocity, gravity, interval, stride) = match self.motion {
            Motion::Pulses { interval, ref stages, fallback } => {
                if self.end.ground || self.end.wall || self.clank || self.heal_ally > 0 || !self.contact.is_empty() {
                    return Err(
                        "motion.pulses requires ground contacts without flight, clank, outer contact or healing".into(),
                    );
                }
                pulses::install(d, &mut vars, name, self.frames - self.delay, interval, stages, fallback)?;
                ([0., 0.], 0, interval, 0)
            }
            Motion::Shot {
                velocity,
                gravity,
                arm_on_move,
                gravity_delay_ms,
                max_speed,
                size_percent,
                capsule,
                ref aim,
                ref curve,
            } => {
                if velocity.iter().any(|v| v.abs() > 1_000_000.) {
                    return Err(format!("motion.velocity {velocity:?} exceeds finite movement range"));
                }
                if let Some(aim) = aim {
                    aim.install(&mut vars).map_err(|why| format!("motion.{why}"))?;
                }
                let size = size_percent.unwrap_or(100);
                if size == 0 {
                    return Err("motion.size_percent must be positive".into());
                }
                if let Some(keys) = curve {
                    if gravity != 0 || aim::live(&vars) {
                        return Err("motion.curve needs zero gravity and no live aim".into());
                    }
                    curve::install(&mut vars, keys, size, self.frames)?;
                }
                // Creation overlaps normally run inside the source notify. An
                // opted-in shot arms in prepare, after every fighter's mesh
                // tick, with its original cast and no additional timer.
                vars.insert("@spawn_hitbox".into(), Value::Bool(self.delay == 0 && !arm_on_move));
                let [r, h] = capsule.unwrap_or([self.radius; 2]);
                if r == 0 || h < r {
                    return Err("motion.capsule needs 1 <= radius <= half height".into());
                }
                for (key, n) in [
                    ("size", f64::from(size) / 100.),
                    ("cap_r", f64::from(r)),
                    ("cap_h", f64::from(h)),
                    ("MaxSpeed", f64::from(max_speed)),
                    ("DurationToGravity", f64::from(gravity_delay_ms) / 1000.),
                    ("Projectile Gravity Scale", f64::from(gravity) / 100.),
                ] {
                    vars.insert(key.into(), Value::Num(n));
                }
                (velocity, gravity, 0, 0)
            }
            Motion::Wave { interval, stride } => {
                if interval == 0 || self.end.ground {
                    return Err("motion.wave expects positive interval and follows ground, end.ground conflicts".into());
                }
                ([0., 0.], 0, interval, stride)
            }
            Motion::Attached { activate, detach, size_percent } => {
                let size = size_percent.unwrap_or(100);
                if size == 0 {
                    return Err("motion.size_percent must be positive".into());
                }
                vars.insert("size".into(), Value::Num(f64::from(size) / 100.));
                if !matches!(self.socket, Socket::Root) || self.delay != 0 || self.end.ground || self.end.wall {
                    return Err(
                        "motion.attached requires root or pose_socket, zero delay and no flight collision".into()
                    );
                }
                if numbers::Mark::Frame(activate).at(u16::MAX) <= self.at.at(u16::MAX)
                    || detach <= activate
                    || numbers::Mark::Frame(detach).at(u16::MAX) - self.at.at(u16::MAX)
                        > f64::from(self.frames) / 60. + 1e-12
                {
                    return Err("motion.activate must follow at and precede detach within frames".into());
                }
                vars.insert("attached".into(), Value::Bool(true));
                vars.insert("ApplyHitPauseToOwner".into(), Value::Bool(true));
                vars.insert("UpdateAttackID".into(), Value::Bool(true));
                vars.insert("DestroyOnBlocked".into(), Value::Bool(true));
                ([0., 0.], 0, 0, 0)
            }
            Motion::Item { speed_percent, gravity, bounce } => {
                if !(1..=400).contains(&speed_percent)
                    || self.frames <= 1
                    || self.offset != [0, 0]
                    || !matches!(self.socket, Socket::Root)
                    || self.pose_socket.is_some()
                    || self.delay != 0
                    || self.heal_ally != 0
                    || !self.contact.is_empty()
                    || self.spend_rage
                    || self.end.hit
                    || self.end.ground
                    || self.end.wall
                    || self.end.interruption
                {
                    return Err(
                        "motion.item requires speed_percent 1..400, at least two frames and no projectile options"
                            .into(),
                    );
                }
                let life = f64::from(self.frames) / 60.;
                for (k, v) in [
                    ("ItemIdleLife", life),
                    ("ItemFadeTime", f64::from(self.frames.min(360)) / 120.),
                    ("ThrowSpeedModifier", f64::from(speed_percent) / 100.),
                    ("Durability", 1.),
                    ("ItemHealth", 1.),
                    ("OnHitBounce", f64::from(bounce)),
                    ("IdlePickUpRadius", 250.),
                    ("ThrownPickUpRadius", 130.),
                ] {
                    vars.insert(k.into(), Value::Num(v));
                }
                for k in ["CanBePickedUp", "CanBePickedUpByOwner", "FragileAfterSpent"] {
                    vars.insert(k.into(), Value::Bool(true));
                }
                vars.insert("CanUseItem".into(), Value::Bool(false));
                ([0., 0.], gravity, 0, 0)
            }
            Motion::Burst => {
                if self.end.ground || self.end.wall {
                    return Err("motion.burst has no flight collision".into());
                }
                ([0., 0.], 0, 0, 0)
            }
        };
        if let Some(socket) = &self.pose_socket {
            if !matches!(self.socket, Socket::Root)
                || !super::guards::identifier(socket)
                || !d.boxes.shapes.iter().any(|s| s.name == format!("socket:{socket}") && s.missing != Some(true))
            {
                return Err(format!(
                    "pose_socket {socket} requires an existing sampled socket and no procedural override"
                ));
            }
            let translation = Value::Obj(
                [
                    ("Y".into(), Value::Num(f64::from(self.offset[0]))),
                    ("Z".into(), Value::Num(f64::from(self.offset[1]))),
                ]
                .into(),
            );
            vars.insert("Socket".into(), Value::Str(socket.clone()));
            vars.insert("Transforms".into(), Value::Obj([("Translation".into(), translation)].into()));
        }
        let socket = match self.socket {
            Socket::Root => "root",
            Socket::Feet => "feet",
            Socket::Hand => "hand",
            Socket::Ally => "ally",
        };
        vars.insert("socket".into(), Value::Str(socket.into()));
        for (k, n) in [
            ("offset_x", f64::from(self.offset[0])),
            ("offset_y", f64::from(self.offset[1])),
            ("frames", f64::from(self.frames)),
            ("delay", f64::from(self.delay)),
            ("radius", f64::from(self.radius)),
            ("heal", f64::from(self.heal_ally)),
            ("vx", velocity[0]),
            ("vy", velocity[1]),
            ("gravity", f64::from(gravity) / 100.),
            ("interval", f64::from(interval)),
            ("stride", f64::from(stride)),
        ] {
            vars.insert(k.into(), Value::Num(n));
        }
        let destructible = Value::Obj([("IsProjectile".into(), Value::Bool(true))].into());
        let mut components: Props = [("Comp_Actor_Destructible".into(), destructible)].into();
        if self.item() {
            components.insert(
                "ProjectileMovement".into(),
                Value::Obj([("ProjectileGravityScale".into(), vars["gravity"].clone())].into()),
            );
            for (key, radius) in [("ThrowHitBox", f64::from(self.radius)), ("PickupArea", 250.)] {
                components.insert(key.into(), Value::Obj([("SphereRadius".into(), Value::Num(radius))].into()));
            }
        }
        let def = ActorDef { p: vars, components, supers: None, ifaces: None };
        d.fighter.actors.get_or_insert_with(Default::default).insert(key.into(), def);
        Ok(())
    }
}

fn num(p: &Props, k: &str) -> Real {
    crate::math::narrow(p[k].as_f64().expect("compiled number"))
}
fn flag(p: &Props, k: &str) -> bool {
    matches!(p[k], Value::Bool(true))
}

pub(crate) fn spawn(w: &mut World, f: FighterId, cls: Name) {
    launch(w, f, cls, None, None);
}

pub(super) fn launch(
    w: &mut World,
    f: FighterId,
    cls: Name,
    helper: Option<([f32; 2], projectile::Origin)>,
    from: Option<[Real; 3]>,
) -> Option<ProjectileId> {
    let data = w.data.clone();
    let owner = w.fighter(f);
    let p = &data.chars[w.names.str(owner.ch)].fighter.actors.as_ref().expect("classes")[w.names.str(cls)].p;
    if let Some(key) = p.get("when").and_then(Value::as_str)
        && !fighter::anim::branches::cond(w, f, w.names.get(key).expect("bound guard"))
    {
        return None;
    }
    // With two simultaneous owners, 64 live shots cost about 0.23 ms per
    // step in live_actor_cost, 128 about 0.75 ms before rollback replays.
    if w.actors.projectiles.iter().filter(|(_, a)| a.owner == Some(f) && !a.dead).count()
        + super::script::helpers::reserved(w, f)
        // A helper already owns one of these reservations.
        >= super::LIVE_ACTORS + usize::from(helper.is_some())
    {
        super::debug::note(w, f, || super::debug::Event::Dropped {
            actor: w.names.str(cls).to_owned(),
            limit: super::LIVE_ACTORS,
        });
        return None;
    }
    if w.names.str(cls).starts_with("@actor.item.") {
        // Bound abandoned pickups even when the owner repeatedly equips new ones.
        if w.actors
            .items
            .iter()
            .filter(|(_, it)| !it.dead && it.spawner == Some(f) && it.class == crate::actors::ItemClass::Authored)
            .count()
            < super::LIVE_ACTORS
            && crate::world::items::spawn_and_equip_item(w, f, cls).is_some()
            && let Some(rows) = p.get("on_spawn")
        {
            super::effects::apply_from(w, f, rows, "on_spawn");
        }
        return None;
    }
    if w.sandbox.is_some() && !crate::sandbox::shots::reserve_shot(w) {
        return None;
    }
    let owner = w.fighter(f);
    let face = from.map_or(owner.body.facing_dir, |v| v[2]);
    let mut shot = Projectile::new(cls, ProjectileClass::Authored, Some(f), owner.id, owner.decay.attack_count);
    if let Some((action, index)) = origin(p) {
        let cast = owner
            .montages
            .montage
            .as_ref()
            .filter(|m| Some(w.names.str(m.montage.name)) == p["@montage"].as_str())
            .map_or(-1, |m| m.montage.uid.cast_signed());
        shot.ext = crate::actors::ProjectileExt::Authored(projectile::Origin {
            creator: owner.id,
            action,
            index,
            cast,
            generation: -1,
        });
    }
    let (mut x, mut y) = (owner.body.x, fighter::actor_y(w, f));
    match p["socket"].as_str().expect("compiled socket") {
        "feet" => y -= fighter::capsule_half(w, f),
        "hand" => {
            x += face * fighter::cap_radius(w, f);
            y += fighter::capsule_half(w, f) * 0.25;
        }
        "ally" => {
            let mut best = None;
            for &other in &w.players {
                let v = w.fighter(other);
                if other == f || v.life.dead != 0. || v.team.team != owner.team.team {
                    continue;
                }
                let (dx, dy) = (v.body.x - x, fighter::actor_y(w, other) - y);
                let dist = dx * dx + dy * dy;
                if best.is_none_or(|(d, _)| dist < d) {
                    best = Some((dist, other));
                }
            }
            let (_, ally) = best?;
            x = w.fighter(ally).body.x;
            y = fighter::actor_y(w, ally);
        }
        _ => {}
    }
    if let Some(place) = from {
        x = place[0];
        y = place[1];
    }
    // Keep the creator's class defaults when ownership changes.
    if matches!(p.get("CanBeReflected"), Some(Value::Bool(true))) {
        shot.own_p = Some(std::sync::Arc::new(p.clone()));
    }
    shot.facing = face;
    shot.scale = 1.;
    shot.x = x + face * num(p, "offset_x");
    shot.y = y + num(p, "offset_y");
    shot.prev_x = shot.x;
    shot.prev_y = shot.y;
    let [vx, vy] = aim::sample(w, f, p, [num(p, "vx"), num(p, "vy")]);
    shot.vx = face * vx;
    shot.vy = vy;
    shot.grav_tick = -1;
    shot.grav_scale = num(p, "gravity");
    shot.cap_collides = true;
    shot.cap_written = true;
    shot.plat_response = CollisionResponse::Block;
    shot.bounce = -1.;
    shot.hit_radius = num(p, "radius");
    shot.base_hit = shot.hit_radius;
    shot.cap_r = shot.hit_radius;
    shot.cap_h = shot.hit_radius;
    if flag(p, "TakesDamage") {
        shot.hurt_radius = shot.hit_radius;
        shot.health = if p.contains_key("@health") { num(p, "@health") } else { 1. };
    }
    shot.hit = crate::combat::HitPacket::from_props(&w.names, p["HitBoxDamage"].as_obj().expect("compiled hit"), None);
    shot.destroy_on_enemy_hit = flag(p, "DestroyOnHitFighter");
    if flag(p, "interrupt") {
        let m = owner.montages.montage.as_ref()?;
        let mut vars = p.clone();
        vars.insert("source".into(), Value::Num(f64::from(m.montage.uid)));
        shot.own_p = Some(std::sync::Arc::new(vars));
    }
    if p.contains_key("MaxSpeed") {
        let speed = crate::math::ue::size2d([shot.vx, shot.vy]);
        let launch = fighter::moves::projectile_speed_buffed(w, f, speed);
        if speed > 0. && speed != launch {
            shot.vx = shot.vx / speed * launch;
            shot.vy = shot.vy / speed * launch;
        }
        let max = num(p, "MaxSpeed");
        if max > 0. {
            shot.max_speed = crate::math::max(launch, fighter::moves::projectile_speed_buffed(w, f, max));
        }
        shot.init_speed = Some(launch);
        let delay = num(p, "DurationToGravity");
        if delay > 0. {
            shot.grav_tick = crate::math::to_int32(fighter::common::latent_frames(delay));
            shot.grav_scale = 0.;
        }
        shot.cap_r = num(p, "cap_r");
        shot.cap_h = num(p, "cap_h");
        projectile::set_hitbox(&mut shot, flag(p, "@spawn_hitbox"));
        shot.spawn_scale = Some(1.);
        projectile::set_actor_scale(&mut shot, num(p, "size"));
    }
    if p.contains_key("attached") {
        shot.spawn_scale = Some(num(p, "size"));
        projectile::set_actor_scale(&mut shot, num(p, "size"));
    }
    if p.contains_key("Socket") {
        let place = crate::world::spawn_spot::spawn_place(w, f, p);
        shot.x = place.x;
        shot.y = place.y;
        shot.prev_x = place.x;
        shot.prev_y = place.y;
    }
    if flag(p, "spend") {
        crate::combat::defense::end_rage(w, f);
    }
    let slot = helper.as_ref().map(|(_, origin)| usize::try_from(origin.index).expect("helper index"));
    if let Some((velocity, origin)) = helper {
        shot.ext = crate::actors::ProjectileExt::Authored(origin);
        // add_projectile checks overlap synchronously. Helpers get their
        // first armed state in prepare, after this tick's control orders.
        [shot.vx, shot.vy] = velocity;
        projectile::set_hitbox(&mut shot, false);
    }
    if flag(p, "passive") {
        projectile::set_hitbox(&mut shot, false);
    }
    let ride = p.contains_key("@ride");
    if ride {
        shot.solids = Some(vec![projectile::ProjectileBox {
            template: cls,
            on: true,
            ex: shot.base_hit,
            ey: 8.,
            oz: shot.base_hit - 8.,
            ..Default::default()
        }]);
    }
    let id = w.actors.projectiles.insert(shot);
    if let Some(i) = slot {
        super::script::helpers::attach(w, f, i, id);
    }
    if ride {
        crate::world::spawned_platform::projectile_box_follow(w, id, 0);
    }
    if p.contains_key("attached") {
        let rel = (num(p, "offset_x"), num(p, "offset_y"));
        if let Some(socket) = p.get("Socket").and_then(Value::as_str) {
            projectile::attach_to_socket(w, id, f, socket, rel.0, rel.1);
        } else {
            let shot = w.actors.projectiles.get_mut(id).expect("spawned");
            shot.attached = true;
            shot.rel = rel;
        }
    }
    super::debug::note(w, f, || super::debug::Event::Spawn { actor: w.names.str(cls).to_owned() });
    if let Some(rows) = p.get("on_spawn") {
        super::effects::apply_from(w, f, rows, "on_spawn");
    }
    spawning::add_projectile(w, id, None);
    if p.contains_key("pulses") && num(p, "delay") == 0. && w.actors.projectiles.get(id).is_some_and(|p| !p.dead) {
        pulses::fire(w, id, 0);
    }
    Some(id)
}

/// All normal endings (including clanks and floor impacts) meet in the arena's end pass.
pub(crate) fn replace(w: &mut World, id: ProjectileId) {
    let Some(p) = w.actors.projectiles.get(id) else { return };
    if p.class != ProjectileClass::Authored || w.scratch.closed {
        return;
    }
    super::script::helpers::ended(w, id, false);
    let p = w.actors.projectiles.get(id).expect("end pass");
    let Some(owner) = p.owner else { return };
    // Emit before removal so even a projectile destroyed on its spawn tick can play its end cues.
    w.events.push(crate::events::Event::AuthoredEnd {
        fighter: w.fighter(owner).id,
        cls: p.cls,
        hit: !p.hit_set.is_empty(),
    });
    let vars = projectile::class_p(w, p);
    let Some(key) = vars.get("@next").and_then(Value::as_str) else { return };
    if w.fighter(owner).life.dead > 0.
        || !w.char_data(owner).fighter.actors.as_ref().is_some_and(|a| a.contains_key(key))
    {
        return;
    }
    let Some(cls) = w.names.get(key) else { return };
    launch(w, owner, cls, None, Some([p.x, p.y, p.facing]));
}

pub(crate) fn landed(w: &mut World, f: FighterId) {
    use crate::fighter::anim;
    let Some(m) = &w.fighter(f).montages.montage else { return };
    if anim::montage_data(w, f, m.montage.name)
        .is_some_and(|d| d.notifies.iter().any(|n| n.p.contains_key("StopOnSolidLanding")))
    {
        anim::stop_montage(w, f, None, None);
    }
}

/// The cast `montage` played to its end (a stopped one never gets here): its actors no longer end with it.
pub(crate) fn cast_finished(w: &mut World, f: FighterId, montage: Name) {
    let Some(uid) = w.fighter(f).montages.limbo.iter().rev().find(|m| m.montage.name == montage).map(|m| m.montage.uid)
    else {
        return;
    };
    let mut i = 0;
    while let Some(id) = w.actors.projectiles.nth(i) {
        i += 1;
        let p = w.actors.projectiles.get(id).expect("live");
        if p.owner == Some(f)
            && p.class == ProjectileClass::Authored
            && projectile::class_p(w, p).get("source").and_then(Value::as_f64) == Some(f64::from(uid))
        {
            projectile::set_instance_vars(w, id, vec![("interrupt".into(), Value::Bool(false))]);
        }
    }
}

pub(crate) fn heal(w: &mut World, id: ProjectileId, vic: FighterId) {
    let p = w.actors.projectiles.get(id).expect("live");
    let amount = num(projectile::class_p(w, p), "heal");
    crate::combat::buffs::apply_healing(w, vic, amount);
}

use mvs_collision::Ground;

/// Search the live surfaces again at each pulse. Drop the wave at a ledge.
fn floor(x: Real, y: Real, ground: &Ground, ps: Shapes) -> Option<Real> {
    let (top, bottom) = (y + 100., y - 400.);
    let mut best = None;
    let mut consider = |h| {
        if h <= top && h >= bottom && best.is_none_or(|old| h > old) {
            best = Some(h);
        }
    };
    for g in std::iter::once(ground).chain(ps.boxes) {
        if f64::from(x) >= g.left && f64::from(x) <= g.right {
            consider(crate::math::narrow(g.top));
        }
    }
    for q in ps.polys {
        if let Some((_, h, false)) = q.down(x, top, bottom, 0.5) {
            consider(h);
        }
    }
    best
}

pub(crate) fn prepare(w: &mut World, id: ProjectileId, ground: &Ground, ps: Shapes) -> Option<StepEnd> {
    let p = w.actors.projectiles.get(id).expect("live");
    let vars = projectile::class_p(w, p);
    let age = crate::real(p.age);
    let interrupted = flag(vars, "interrupt")
        && !p
            .owner
            .and_then(|f| w.fighter(f).montages.montage.as_ref())
            .is_some_and(|m| Some(f64::from(m.montage.uid)) == vars["source"].as_f64());
    let triggered = vars.get("@trigger").and_then(Value::as_str).and_then(|k| w.names.get(k)).is_some_and(|k| {
        p.owner.is_some_and(|f|matches!(w.names.conditions.get(&(w.fighter(f).ch,k)),Some(crate::registry::entries::Condition::Shared(pred)) if pred.test(w,f)))
    });
    let expired = age >= num(vars, "frames");
    if expired || interrupted || triggered {
        w.actors.projectiles.get_mut(id).expect("live").dead = true;
        super::script::helpers::ended(w, id, expired);
        return Some(StepEnd::Life);
    }
    if p.attached {
        return None;
    }
    if let Some(stages) = vars.get("pulses").and_then(Value::as_arr) {
        let interval = crate::math::to_int32(num(vars, "interval"));
        // Stage zero without delay was already fired on spawn.
        let step = p.age + 1 - crate::math::to_int32(num(vars, "delay"));
        if step % interval == 0
            && let Ok(i) = usize::try_from(step / interval)
            && i < stages.len()
        {
            pulses::fire(w, id, i);
        }
        return None;
    }
    let elapsed = age - num(vars, "delay");
    let interval = num(vars, "interval");
    let pulse = interval != 0.;
    let active = !flag(vars, "passive")
        && elapsed >= 0.
        && (!pulse || elapsed % interval == 0.)
        && super::script::helpers::armed(w, p.owner, id);
    let rearm = vars
        .get("@rehit")
        .and_then(Value::as_f64)
        .is_some_and(|period| elapsed > 0. && f64::from(elapsed) % period == 0.);
    let steering = if vars.contains_key("@homing") {
        p.owner.and_then(|owner| {
            let mut nearest = None;
            for &v in &w.players {
                let target = w.fighter(v);
                if target.life.dead > 0. || target.team.team == w.fighter(owner).team.team {
                    continue;
                }
                let (x, y) = (target.body.x - p.x, fighter::actor_y(w, v) - p.y);
                let dist = crate::math::ue::size2d([x, y]);
                if dist > 0. && nearest.is_none_or(|(d, _, _)| dist < d) {
                    nearest = Some((dist, x, y));
                }
            }
            let (d, x, y) = nearest?;
            let dv = num(vars, "@homing") * crate::consts::DELTA_SECONDS;
            Some((p.vx + x / d * dv, p.vy + y / d * dv))
        })
    } else if aim::live(vars) {
        p.owner.map(|f| {
            let v = aim::sample(w, f, vars, [p.vx, p.vy]);
            (v[0] * w.fighter(f).body.facing_dir, v[1])
        })
    } else {
        None
    };
    let change = curve::sample(vars, age);
    let stride = num(vars, "stride");
    if active && pulse && elapsed != 0. && flag(vars, "wall") && contact(w, id, ground, ps, p.facing * stride, 0.) {
        return Some(StepEnd::Env);
    }
    let p = w.actors.projectiles.get_mut(id).expect("live");
    if let Some((speed, size)) = change {
        // Scale the live vector so a reflection keeps its new direction.
        projectile::scale_speed(p, speed, true);
        projectile::set_actor_scale(p, size);
    }
    if let Some((vx, vy)) = steering {
        p.vx = vx;
        p.vy = vy;
    }
    if rearm {
        projectile::set_hitbox(p, false);
    }
    if active && pulse {
        projectile::set_hitbox(p, false);
        if elapsed != 0. {
            p.x += p.facing * stride;
        }
        let Some(y) = floor(p.x, if elapsed == 0. { p.y } else { p.y - p.hit_radius }, ground, ps) else {
            p.dead = true;
            return Some(StepEnd::Env);
        };
        p.y = y + p.hit_radius;
    }
    projectile::set_hitbox(p, active);
    None
}

/// Use the parent's swept capsule and contact normal. Ignore surfaces
/// the move passes through and let the normal movement finish the step.
pub(crate) fn contact(w: &mut World, id: ProjectileId, ground: &Ground, ps: Shapes, dx: Real, dy: Real) -> bool {
    let p = w.actors.projectiles.get(id).expect("live");
    if p.no_collision || !p.cap_collides {
        return false;
    }
    let vars = projectile::class_p(w, p);
    let (floor, wall) = (flag(vars, "ground"), flag(vars, "wall"));
    let settle = flag(vars, "settle");
    if !floor && !wall && !settle {
        return false;
    }
    let p = w.actors.projectiles.get_mut(id).expect("live");
    let (x, y) = (p.x, p.y);
    if projectile_move::move_comp(p, ground, ps, dx, dy, true) {
        if settle && p.hit_ny > 0.5 && !floor {
            p.vx = 0.;
            p.vy = 0.;
            p.grav_scale = 0.;
            return true;
        }
        if !(floor && p.hit_ny > 0.5 || wall && p.hit_nx.abs() > 0.5) {
            p.x = x;
            p.y = y;
            return false;
        }
        p.dead = true;
        return true;
    }
    p.x = x;
    p.y = y;
    false
}

/// Native reset also checks this flag at respawn. An explicit stock end
/// removes only the authored actors already at the ring-out.
pub(super) fn stock_loss(w: &mut World, f: FighterId) {
    let mut i = 0;
    while let Some(id) = w.actors.projectiles.nth(i) {
        i += 1;
        let p = w.actors.projectiles.get(id).expect("live");
        if !p.dead
            && p.owner == Some(f)
            && p.class == ProjectileClass::Authored
            && flag(projectile::class_p(w, p), "Die With Instigator")
        {
            spawning::destroy_projectile(w, id, false);
        }
    }
}

#[cfg(test)]
mod reference;

/// Overlap has a separate history, even when Friendly Fire also permits a damage hit.
pub(crate) fn periodic(w: &mut World, pr: ProjectileId, vic: FighterId) {
    use crate::{
        combat::{
            boxes::WorldSphere,
            buffs::{buff_mut, spawn_buff},
            hit::hurt_hit,
        },
        fighter::anim::sample_boxes,
    };
    let Some(p) = w.actors.projectiles.get(pr) else { return };
    let Some(owner) = p.owner else { return };
    let hit_collision = p.hit_on && !p.dead && !p.no_collision;
    let sphere =
        WorldSphere { x: p.x, y: p.y, z: p.sphere_3d.then_some(0.0), r: p.hit_radius, ..WorldSphere::default() };
    let vf = w.fighter(vic);
    if !hit_collision
        || vic == owner
        || vf.team.team != w.fighter(owner).team.team
        || vf.life.dead != 0.0
        || crate::fighter::no_hit(w, vic)
        || p.healed_allies.contains(&vf.id)
    {
        return;
    }
    let vid = vf.id;
    let mut vp = Vec::new();
    if !sample_boxes(w, vic, &mut vp) {
        return;
    }
    if hurt_hit(w, vic, &[sphere], &vp).is_none() {
        return;
    }
    if let Some(p) = w.actors.projectiles.get_mut(pr) {
        p.healed_allies.insert(vid);
    }

    let p = w.actors.projectiles.get(pr).expect("live");
    let row = projectile::class_p(w, p)["periodic"].as_obj().expect("compiled row");
    let cls = w.names.get(row["AppliedBuffs"].as_str().expect("class")).expect("bound");
    let amount = num(row, "amount");
    let stacks = crate::math::to_int32(num(row, "StackCount"));
    if let Some(b) = spawn_buff(w, vic, cls, num(row, "BuffDuration"), Some(stacks), Some(owner), true, None)
        && let Some(e) = buff_mut(w, b)
    {
        e.heal_amt = Some(amount);
    }
}
