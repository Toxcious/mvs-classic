//! A single weighted launch at destruction. Keep the shared random draw
//! and the normal projectile and pickup constructors. Only the package
//! compiler supplies the qualified destination and the launch parameters.

use crate::{
    World,
    actors::{
        ProjectileExt, ProjectileId,
        classes::{scripted_class, scripted_role},
        projectile,
    },
    fighter::FighterId,
    names::Name,
    world::{items, spawn_spot::num, spawning},
};
use mvs_data::{
    CharData, Props, Value,
    fighter::{ActorDef, Map},
};
use serde::{Deserialize, Serialize};

pub(super) const DEPTH: u8 = 4;

#[cfg(test)]
mod tests;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct EndSpawn {
    role: String,
    chance: f64,
    #[serde(default)]
    first_step: bool,
    #[serde(default)]
    direction: [f64; 2],
    #[serde(default)]
    offset: [f64; 2],
    #[serde(default)]
    speed: f64,
    #[serde(default)]
    max_speed: f64,
    #[serde(default)]
    inherit_scale: bool,
    item_scale: Option<f64>,
}

pub(super) fn install(d: &CharData, actors: &mut Map<ActorDef>, rows: Map<EndSpawn>) -> Result<(), String> {
    for (name, row) in &rows {
        let path = format!("objects.bodies.{name}.end_spawn");
        let mut next = name;
        let mut depth = 0;
        while let Some(link) = rows.get(next) {
            depth += 1;
            if depth > DEPTH {
                return Err(format!("{path}: cyclic or longer than {DEPTH} launches"));
            }
            next = &link.role;
        }
        if !(0.0..=1.0).contains(&row.chance) {
            return Err(format!("{path}.chance: expected a probability"));
        }
        let item = row.role.starts_with("@item:");
        let class = if item {
            if row.direction != [0.; 2] || row.offset != [0.; 2] || row.speed != 0. || row.max_speed != 0. {
                return Err(format!("{path}: a pickup uses its fixed launch impulse"));
            }
            if row.item_scale.is_some_and(|s| row.inherit_scale || !(0.0001..=1000.).contains(&s)) {
                return Err(format!("{path}.item_scale: expected 0.0001..1000 without inherit_scale"));
            }
            super::items::resolve(d, &row.role).map_err(|why| format!("{path}.role: {why}"))?
        } else {
            if !matches!(scripted_role(&row.role), Some(("@shot", _))) || !actors.contains_key(&row.role) {
                return Err(format!("{path}.role: expected a declared local shot or pickup"));
            }
            if super::probes::enabled(&actors[&row.role].p) {
                return Err(format!("{path}.role: cannot launch a ContactProbe"));
            }
            if row.item_scale.is_some() || row.inherit_scale {
                return Err(format!("{path}: only pickups accept a scale"));
            }
            if !row.direction.iter().all(|v| (-1.0..=1.0).contains(v))
                || !row.offset.iter().all(|v| (-65535.0..=65535.0).contains(v))
                || ![row.speed, row.max_speed].iter().all(|v| (0.0..=65535.0).contains(v))
            {
                return Err(format!("{path}: invalid direction, offset or launch speed"));
            }
            format!("{}#{}", row.role, d.key)
        };
        if row.first_step {
            let actor = &actors[name];
            let profile = actor.components["Capsule"]
                .as_obj()
                .and_then(|c| c.get("BodyInstance"))
                .and_then(Value::as_obj)
                .and_then(|b| b.get("CollisionProfileName"))
                .and_then(Value::as_str);
            if item
                || profile != Some("NoCollision")
                || ["HitBoxOn?", "CanBeReflected", "TakesDamage", "EndOnOwnerKnockback"]
                    .iter()
                    .any(|&key| actor.p.get(key) == Some(&Value::Bool(true)))
            {
                return Err(format!("{path}.first_step requires a non-contact timer launching a local shot"));
            }
        }
        let p = &mut actors.get_mut(name).expect("declared source shot").p;
        if row.first_step {
            p.insert("@first_step".into(), Value::Bool(true));
        }
        p.insert("SpawnActorAtDeath".into(), Value::Bool(true));
        p.insert("ActorClassSpawnedAtDeath".into(), Value::Str(class));
        p.insert("SpawnAtDeathChance".into(), Value::Num(row.chance));
        if item {
            p.insert("SpawnDeathActorWithThisActorsTransform".into(), Value::Bool(row.inherit_scale));
            if let Some(scale) = row.item_scale {
                let v = ["X", "Y", "Z"].map(|k| (k.into(), Value::Num(scale)));
                let t = [("Scale3D".into(), Value::Obj(v.into()))];
                p.insert("SpawnedActorAtDeathTransform".into(), Value::Obj(t.into()));
            }
        } else {
            for (key, value) in [
                ("@end_x", row.offset[0]),
                ("@end_y", row.offset[1]),
                ("@end_dx", row.direction[0]),
                ("@end_dy", row.direction[1]),
                ("@end_speed", row.speed),
                ("@end_max", row.max_speed),
            ] {
                p.insert(key.into(), Value::Num(value));
            }
        }
    }
    Ok(())
}

pub(super) fn site(at: &str, p: &Props, body: &Props, shot: bool, attached: bool) -> Result<(), String> {
    if let Some(life) = p.get("LifetimeSeconds")
        && (!shot || !life.as_f64().is_some_and(|v| (0.001..=60.).contains(&v)))
    {
        return Err(format!("{at}.LifetimeSeconds requires a local shot and 0.001..60 seconds"));
    }
    if let Some(chance) = p.get("EndSpawnChance")
        && (!shot
            || !body.contains_key("ActorClassSpawnedAtDeath")
            || !chance.as_f64().is_some_and(|v| (0.0..=1.).contains(&v)))
    {
        return Err(format!("{at}.EndSpawnChance requires a local shot with end_spawn and a probability"));
    }
    if body.contains_key("@first_step") && (attached || p.contains_key("LifetimeSeconds")) {
        return Err(format!("{at}: first_step requires an independent shot without LifetimeSeconds"));
    }
    if attached && shot && body.get("GrowRadius") == Some(&Value::Bool(true)) {
        return Err(format!("{at}.AttachToActor: GrowRadius requires an independent shot"));
    }
    if attached && shot && body.contains_key("HitDelay") {
        return Err(format!("{at}.AttachToActor: HitDelay requires an independent shot"));
    }
    if attached && shot && body.contains_key("@start_speed") {
        return Err(format!("{at}.AttachToActor: start speed requires an independent shot"));
    }
    if attached && shot && body.contains_key("@launch_reverse") {
        return Err(format!("{at}.AttachToActor: ReverseAfterPause requires an independent shot"));
    }
    if attached && shot && body.contains_key("LocalMinDistance") {
        return Err(format!("{at}.AttachToActor: homing requires an independent shot"));
    }
    Ok(())
}

pub(super) fn has_marker(p: &Props) -> bool {
    p.get("On Hit Buffs").and_then(Value::as_obj).and_then(|b| b.get("OnHitBuffs")).and_then(Value::as_arr).is_some_and(
        |rows| {
            rows.iter().any(|r| {
                r.as_obj()
                    .and_then(|o| o.get("AppliedBuffs"))
                    .and_then(Value::as_str)
                    .is_some_and(super::status::markers::valid)
            })
        },
    )
}

/// A reflected source can create an ordinary child under its new owner.
/// Owner-local counters may only be credited to the creating fighter.
pub(crate) fn allowed(w: &World, owner: FighterId, creator: FighterId, cls: Name, props: &Props) -> bool {
    let Some(("@shot", _, key)) = scripted_class(w.names.str(cls)) else { return true };
    !super::probes::enabled(props)
        && w.fighters.contains(creator)
        && w.char_data(creator).key == key
        && (owner == creator || !has_marker(props))
}

pub(crate) fn spawn(w: &mut World, id: ProjectileId, cls: Name, late: bool) {
    let Some(p) = w.actors.projectiles.get(id) else { return };
    let (Some(owner), ProjectileExt::ScriptedShot(s)) = (p.owner, &p.ext) else { return };
    let creator = s.entity.creator;
    if !w.fighters.contains(owner)
        || !w.fighters.contains(creator)
        || super::actions::at_limit_for(w, owner, creator, p.cls)
    {
        return;
    }
    // A runtime instance override may change the probability. Bind the
    // destination only to the declaration checked for this source.
    let Some(def) = w.char_data(creator).fighter.actors.as_ref().and_then(|a| a.get(w.names.str(p.cls))) else {
        return;
    };
    let props = &def.p;
    let target = w.names.str(cls);
    if props.get("ActorClassSpawnedAtDeath").and_then(Value::as_str) != Some(target) {
        return;
    }
    if target.starts_with("@actor.item.") {
        if owner == creator {
            super::decisions::end_spawn(w, creator, |w| {
                let item = items::spawn_item_at_death(w, id, cls, late);
                spawning::item_spawned(w, item, owner);
            });
        }
        return;
    }
    let field = |key| num(props, key).unwrap_or(0.);
    let x = p.x + field("@end_x");
    let y = p.y + field("@end_y");
    let dir = [Some(0.), Some(field("@end_dx")), Some(field("@end_dy"))];
    let (speed, max) = (field("@end_speed"), field("@end_max"));
    let origin = crate::package::script::attribution::origin(&p.ext).cloned();
    let init = |made: &mut projectile::Projectile| {
        if let ProjectileExt::ScriptedShot(child) = &mut made.ext {
            child.entity.creator = creator;
            child.child = true;
            child.origin = origin;
        }
    };
    super::decisions::end_spawn(w, creator, |w| {
        spawning::comp_spawn_projectile_from(w, owner, creator, cls, x, y, dir, speed, max, None, init);
    });
}
