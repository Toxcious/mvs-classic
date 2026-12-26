//! A separate allowance for short stationary shots carrying one owner marker.
//! The shot still runs the ordinary spawn, hit, destruction and lifetime code.
use crate::{
    World,
    actors::{Projectile, ProjectileExt},
    fighter::{
        FighterId,
        match_side::{Foreign, SpawnRequest},
    },
    names::Name,
    package::{LIVE_ACTORS, debug},
    world::Actors,
};
use mvs_data::{CharData, Props, Value};

const CONTACTS: usize = 64;

pub(super) fn enabled(p: &Props) -> bool {
    p.get("ContactProbe") == Some(&Value::Bool(true))
}

fn nested<'a>(p: &'a Props, key: &str) -> Option<&'a Props> {
    p.get(key).and_then(Value::as_obj)
}

fn number(p: &Props, key: &str) -> Option<f64> {
    p.get(key).and_then(Value::as_f64)
}

fn marker(p: &Props) -> Option<&str> {
    let [single] = nested(p, "On Hit Buffs")?.get("OnHitBuffs")?.as_arr()? else { return None };
    let row = single.as_obj()?;
    if row.get("ApplyBuffSelf?") != Some(&Value::Bool(true))
        || ["ApplyBuffHit?", "ApplyBuffAlly?", "ApplyBuffEnemy?", "RequireHitToApplyBuffToSelf"]
            .iter()
            .any(|&k| row.get(k) != Some(&Value::Bool(false)))
        || number(row, "StackCount") != Some(1.)
        || !number(row, "BuffDuration").is_some_and(|v| (0.001..=60.).contains(&v))
    {
        return None;
    }
    row.get("AppliedBuffs")?.as_str().filter(|s| super::status::markers::valid(s))
}

pub(super) fn check_marker(d: &CharData, name: &str, p: &Props) -> Result<(), String> {
    let key = marker(p).ok_or_else(|| format!("{name}.ContactProbe needs one self-only marker"))?;
    let status = d.fighter.buffs.as_ref().and_then(|b| b.get(key));
    if status.is_none_or(|b| ["@burst", "SpeedMod", "ChargeMod"].iter().any(|&k| b.contains_key(k))) {
        return Err(format!("{name}.ContactProbe requires a plain local marker, got {key}"));
    }
    Ok(())
}

// The ordinary schema has already checked field types, collision profiles,
// parent attachments, tags and component dimensions. Restrict its subsets here.
pub(super) fn validate(path: &str, p: &Props, cs: &Props) -> Result<(), String> {
    for (key, v) in p {
        let ok = match key.as_str() {
            "ContactProbe"
            | "MaxLifetime"
            | "NumberOfActorsAllowed"
            | "HitBoxDamage"
            | "On Hit Buffs"
            | "Die With Instigator"
            | "EndOnOwnerKnockback"
            | "HitBoxOn?" => true,
            "EnableProjectileMovement"
            | "CanBeReflected"
            | "Supports2DHitboxes"
            | "DestroyOnHitFighter"
            | "DestroyOnHitHeavyProjectile"
            | "DestroyOnCollideWithEnvironment"
            | "DestroyOnExitedArena?" => v.as_bool() == Some(false),
            "ProjectileAttackType" => v.as_f64() == Some(0.),
            _ => false,
        };
        if !ok {
            return Err(format!("{path}.settings.{key} incompatible with ContactProbe"));
        }
    }
    if !number(p, "MaxLifetime").is_some_and(|v| (0.001..=0.02).contains(&v))
        || !number(p, "NumberOfActorsAllowed").is_some_and(|v| (1.0..=16.).contains(&v))
        || p.get("HitBoxOn?") != Some(&Value::Bool(true))
        || p.get("EnableProjectileMovement") != Some(&Value::Bool(false))
        || p.get("CanBeReflected") != Some(&Value::Bool(false))
        || !nested(p, "HitBoxDamage").is_some_and(|h| {
            h.len() == 2 && number(h, "Damage") == Some(0.) && h.get("HitEachActorOnlyOnce") == Some(&Value::Bool(true))
        })
    {
        return Err(format!(
            "{path}.ContactProbe requires a stationary unreflectable zero-damage hit, lifetime <= 0.02 and limit <= 16"
        ));
    }
    let root = nested(cs, "Capsule");
    if cs.len() != 3
        || !root.is_some_and(|c| {
            ["CapsuleRadius", "CapsuleHalfHeight"].iter().all(|&k| number(c, k).is_some_and(|v| v <= 100.))
        })
        || root
            .and_then(|c| nested(c, "BodyInstance"))
            .and_then(|b| b.get("CollisionProfileName"))
            .and_then(Value::as_str)
            != Some("NoCollision")
        || !nested(cs, "HitBox").and_then(|h| number(h, "SphereRadius")).is_some_and(|v| v <= 100.)
        || !nested(cs, "ProjectileMovement").is_some_and(|m| {
            m.iter().all(|(k, v)| match k.as_str() {
                "bRotationFollowsVelocity" | "bShouldBounce" => v.as_bool() == Some(false),
                "ProjectileGravityScale" => v.as_f64() == Some(0.),
                _ => false,
            })
        })
    {
        return Err(format!(
            "{path}.ContactProbe needs a NoCollision capsule, stationary movement and one hit sphere up to 100"
        ));
    }
    Ok(())
}

pub(super) fn site(at: &str, cls: &str, p: &Props) -> Result<(), String> {
    let scale = nested(p, "Transforms").and_then(|t| nested(t, "Scale3D")).and_then(|s| number(s, "X")).unwrap_or(1.);
    if cls != "AnimNotify_Spawner_C"
        || scale > 8.
        || !p.iter().all(|(k, v)| match k.as_str() {
            "ActorClass" | "Transforms" => true,
            "Socket" => v.as_str() == Some("None"),
            "AttachToActor" => v.as_bool() == Some(false),
            "InitialSpeed" | "MaxSpeed" => v.as_f64() == Some(0.),
            _ => false,
        })
    {
        return Err(format!("{at}: ContactProbe requires a direct, unattached spawner at zero speed and scale <= 8"));
    }
    Ok(())
}

pub(super) fn is_probe(a: &Projectile) -> bool {
    matches!(&a.ext, ProjectileExt::ScriptedShot(s) if s.contact_probe)
}

pub(super) fn live(actors: &Actors, f: FighterId) -> usize {
    actors.projectiles.iter().filter(|(_, p)| !p.dead && p.owner == Some(f) && is_probe(p)).count()
}

pub(super) fn class(w: &World, f: FighterId, cls: Name) -> bool {
    let key = w.names.str(cls);
    key.starts_with("@shot:")
        && w.char_data(f).fighter.actors.as_ref().and_then(|a| a.get(key)).is_some_and(|a| enabled(&a.p))
}

pub(super) fn at_limit(w: &World, f: FighterId, cls: Name) -> bool {
    if super::super::script::disabled(w, f) {
        return true;
    }
    if live(&w.actors, f) < CONTACTS {
        return false;
    }
    debug::note(w, f, || debug::Event::Dropped { actor: w.names.str(cls).to_owned(), limit: CONTACTS });
    true
}

fn full(probe: bool, queued: impl Iterator<Item = bool>) -> bool {
    let limit = if probe { CONTACTS } else { LIVE_ACTORS };
    queued.filter(|&q| q == probe).nth(limit - 1).is_some()
}

/// Limit pending requests separately from live actors. Serving can skip,
/// destroy or replace actors and can itself enqueue requests in this pass.
pub(crate) fn refuse_request(w: &World, f: FighterId, r: &SpawnRequest) -> bool {
    let pending = &w.fighter(f).requests.spawn_requests;
    let direct = r.foreign == Foreign::None
        && r.n.montage != Name::NONE
        && r.copy.is_none()
        && r.aim.is_none()
        && r.props.is_none()
        && r.instigator.is_none()
        && r.origin.is_none();
    if (pending.len() < LIVE_ACTORS && direct) || !super::active(w.char_data(f)) {
        return false;
    }
    let probe = class(w, f, r.cls);
    if probe && !direct {
        return true;
    }
    let limit = if probe { CONTACTS } else { LIVE_ACTORS };
    if pending.len() < limit || !full(probe, pending.iter().map(|q| class(w, f, q.cls))) {
        return false;
    }
    debug::note(w, f, || debug::Event::Dropped { actor: w.names.str(r.cls).to_owned(), limit });
    true
}

#[cfg(test)]
mod tests;
