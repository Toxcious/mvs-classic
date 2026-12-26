//! Package-local actor classes compiled into ActorDef. Every live instance
//! uses the projectile arena, contact queues, damage handlers and stock cleanup.
use super::moves::Power;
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

pub(crate) const SPAWN: &str = "@package.spawn";
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Spawn {
    pub at: u16,
    offset: [i16; 2],
    #[serde(default)]
    socket: Socket,
    frames: u16,
    #[serde(default)]
    delay: u16,
    radius: u16,
    hit: Power,
    motion: Motion,
    #[serde(default)]
    end: Ends,
    #[serde(default)]
    clank: bool,
    #[serde(default)]
    pub(super) heal_ally: u8,
    #[serde(default)]
    spend_rage: bool,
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
    Shot { velocity: [i16; 2], gravity: u16 },
    Wave { interval: u16, stride: i16 },
    Burst,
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
    pub(super) fn install(&self, d: &mut CharData, key: &str, name: &str) -> Result<(), String> {
        if !(1..=600).contains(&self.frames) || self.delay >= self.frames {
            return Err("frames expected 1..600 and delay < frames".into());
        }
        if !(1..=180).contains(&self.radius) {
            return Err("radius expected 1..180".into());
        }
        if self.offset.iter().any(|n| n.unsigned_abs() > 600) {
            return Err("offset outside -600..600".into());
        }
        if self.heal_ally > 50 {
            return Err("heal_ally exceeds 50".into());
        }
        let mut p = self.hit.packet(name)?;
        p.insert("HitOnlyOneFighter".into(), Value::Bool(self.end.hit));
        let mut vars = Props::new();
        vars.insert("HitBoxDamage".into(), Value::Obj(p));
        for (k, v) in [
            ("Die With Instigator", self.end.stock_loss),
            ("DestroyOnHitFighter", self.end.hit),
            ("CanProjectileClank", self.clank),
            ("TakesDamage", self.clank),
            ("DestroyOnExitedArena?", true),
            ("ground", self.end.ground),
            ("wall", self.end.wall),
            ("interrupt", self.end.interruption),
            ("spend", self.spend_rage),
        ] {
            vars.insert(k.into(), Value::Bool(v));
        }
        let (velocity, gravity, interval, stride) = match self.motion {
            Motion::Shot { velocity, gravity } => {
                if velocity.iter().any(|n| n.unsigned_abs() > 6000) || gravity > 500 {
                    return Err("motion requires velocity within 6000 and gravity 0..500 percent".into());
                }
                (velocity, gravity, 0, 0)
            }
            Motion::Wave { interval, stride } => {
                if !(1..=120).contains(&interval) || stride.unsigned_abs() > 400 || self.end.ground || self.end.wall {
                    return Err(
                        "motion.wave expects interval 1..120, stride within 400 and no flight collision flags".into()
                    );
                }
                ([0, 0], 0, interval, stride)
            }
            Motion::Burst => {
                if self.end.ground || self.end.wall {
                    return Err("motion.burst has no flight collision".into());
                }
                ([0, 0], 0, 0, 0)
            }
        };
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
            ("vx", f64::from(velocity[0])),
            ("vy", f64::from(velocity[1])),
            ("gravity", f64::from(gravity) / 100.),
            ("interval", f64::from(interval)),
            ("stride", f64::from(stride)),
        ] {
            vars.insert(k.into(), Value::Num(n));
        }
        let destructible = Value::Obj([("IsProjectile".into(), Value::Bool(true))].into());
        let def = ActorDef {
            p: vars,
            components: [("Comp_Actor_Destructible".into(), destructible)].into(),
            supers: None,
            ifaces: None,
        };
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
    // Eight live actors per owner bounds fast cancels and long-lived shots.
    if w.actors.projectiles.iter().filter(|(_, a)| a.owner == Some(f) && !a.dead).count() >= 8 {
        return;
    }
    let data = w.data.clone();
    let owner = w.fighter(f);
    let p = &data.chars[w.names.str(owner.ch)].fighter.actors.as_ref().expect("classes")[w.names.str(cls)].p;
    let face = owner.body.facing_dir;
    let mut shot = Projectile::new(cls, ProjectileClass::Authored, Some(f), owner.id, owner.decay.attack_count);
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
            let Some((_, ally)) = best else { return };
            x = w.fighter(ally).body.x;
            y = fighter::actor_y(w, ally);
        }
        _ => {}
    }
    shot.facing = face;
    shot.scale = 1.;
    shot.x = x + face * num(p, "offset_x");
    shot.y = y + num(p, "offset_y");
    shot.prev_x = shot.x;
    shot.prev_y = shot.y;
    shot.vx = face * num(p, "vx");
    shot.vy = num(p, "vy");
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
    if flag(p, "CanProjectileClank") {
        shot.hurt_radius = shot.hit_radius;
        shot.health = 1.;
    }
    shot.hit = crate::combat::HitPacket::from_props(&w.names, p["HitBoxDamage"].as_obj().expect("compiled hit"), None);
    shot.destroy_on_enemy_hit = flag(p, "DestroyOnHitFighter");
    if flag(p, "interrupt") {
        let Some(m) = &owner.montages.montage else { return };
        let mut vars = p.clone();
        vars.insert("source".into(), Value::Num(f64::from(m.montage.uid)));
        shot.own_p = Some(std::sync::Arc::new(vars));
    }
    if flag(p, "spend") {
        crate::combat::defense::end_rage(w, f);
    }
    let id = w.actors.projectiles.insert(shot);
    spawning::add_projectile(w, id, None);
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
    if age >= num(vars, "frames") || interrupted {
        w.actors.projectiles.get_mut(id).expect("live").dead = true;
        return Some(StepEnd::Life);
    }
    let elapsed = age - num(vars, "delay");
    let interval = num(vars, "interval");
    let pulse = interval != 0.;
    let active = elapsed >= 0. && (!pulse || elapsed % interval == 0.);
    let stride = num(vars, "stride");
    let p = w.actors.projectiles.get_mut(id).expect("live");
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
    if !floor && !wall {
        return false;
    }
    let p = w.actors.projectiles.get_mut(id).expect("live");
    let (x, y) = (p.x, p.y);
    if projectile_move::move_comp(p, ground, ps, dx, dy, true)
        && ((floor && p.hit_ny > 0.5) || (wall && p.hit_nx.abs() > 0.5))
    {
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
