//! A scripted projectile can release one ordered group of children and
//! resolve one radial hit. The guest decides when to do either and when to end.
use crate::{
    Real, World,
    actors::{
        ProjectileId,
        classes::scripted_role,
        projectile::{ProjectileExt, class_p},
    },
    math::ue::{normal, rotate_angle_axis, size},
    registry::props::{arr, name_of, num},
    world::spawning::comp_spawn_projectile_from,
};
use mvs_data::{CharData, Props, Value};
use serde::{Deserialize, Serialize};

mod impact;
pub(crate) use impact::blast;
#[cfg(test)]
mod tests;

const CHILD: &str = "@spread_child";
const LAUNCHES: &str = "@spread_launches";
const BLASTS: &str = "@blasts";
const MAX_CHILDREN: usize = 8;
const MAX_BLASTS: usize = 8;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Spread {
    child: String,
    launches: Vec<Launch>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Launch {
    degrees: f64,
    rise: f64,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Blast {
    radius: f64,
    /// Horizontal along the shot's motion (left at zero), then up.
    direction: [f64; 2],
    hit: Props,
}

fn declared(d: &CharData, role: &str) -> bool {
    matches!(scripted_role(role), Some(("@shot", _))) && d.fighter.actors.as_ref().is_some_and(|a| a.contains_key(role))
}

pub(super) fn install(d: &mut CharData, role: &str, spread: Option<Spread>, blasts: Vec<Blast>) -> Result<(), String> {
    if !declared(d, role) {
        return Err(format!("decisions: expected a declared projectile role, got {role}"));
    }
    let mut fields = Props::new();
    if let Some(s) = spread {
        let path = format!("decisions.spread.{role}");
        if !declared(d, &s.child) {
            return Err(format!("{path}.child: undeclared projectile {}", s.child));
        }
        if !(1..=MAX_CHILDREN).contains(&s.launches.len()) {
            return Err(format!("{path}.launches: expected 1..{MAX_CHILDREN} children"));
        }
        let mut rows = Vec::new();
        for (i, launch) in s.launches.into_iter().enumerate() {
            if !(-360.0..=360.0).contains(&launch.degrees) || !(-65535.0..=65535.0).contains(&launch.rise) {
                return Err(format!("{path}.launches[{i}]: expected ±360 degrees and rise within ±65535"));
            }
            rows.push(Value::Obj(
                [("degrees".into(), Value::Num(launch.degrees)), ("rise".into(), Value::Num(launch.rise))].into(),
            ));
        }
        // Qualify against the creator now. A reflected shot's current owner
        // can declare the same local role with entirely different settings.
        fields.insert(CHILD.into(), Value::Str(format!("{}#{}", s.child, d.key)));
        fields.insert(LAUNCHES.into(), Value::Arr(rows));
    }
    if blasts.len() > MAX_BLASTS {
        return Err(format!("decisions.blasts.{role}: expected at most {MAX_BLASTS} variants"));
    }
    if !blasts.is_empty() {
        let mut rows = Vec::new();
        for (i, b) in blasts.into_iter().enumerate() {
            let path = format!("decisions.blasts.{role}[{i}]");
            if !(0.001..=65535.).contains(&b.radius) {
                return Err(format!("{path}.radius: expected 0.001..65535"));
            }
            if !b.direction.iter().all(|n| (-1.0..=1.0).contains(n))
                || b.direction.map(crate::math::narrow) == [0., 0.]
                || b.hit.contains_key("KnockBackDirectionVector")
            {
                return Err(format!("{path}.direction: supply a single nonzero direction with components in -1..1"));
            }
            super::objects::check_fields(&format!("{path}.hit"), "shot_hit", &b.hit)?;
            super::status::check_grants(d, &path, &b.hit)?;
            rows.push(Value::Obj(
                [
                    ("radius".into(), Value::Num(b.radius)),
                    ("forward".into(), Value::Num(b.direction[0])),
                    ("up".into(), Value::Num(b.direction[1])),
                    ("hit".into(), Value::Obj(b.hit)),
                ]
                .into(),
            ));
        }
        fields.insert(BLASTS.into(), Value::Arr(rows));
    }
    let actor = d.fighter.actors.as_mut().and_then(|a| a.get_mut(role)).expect("declared shot");
    actor.p.extend(fields);
    Ok(())
}

// The spawner mirrors the forward component by owner facing. Rotate the
// normalized launch before that mirror. Preserve the incoming speed.
fn launch(vx: Real, vy: Real, degrees: Real) -> ([Option<Real>; 3], Real) {
    let velocity = [0., -vx, vy];
    let [x, y, z] = normal(velocity, 1e-4);
    let mut direction = [x, y.abs(), z];
    if degrees != 0. {
        let axis = if degrees > 0. { 1. } else { -1. };
        direction = rotate_angle_axis(direction, degrees.abs(), [axis, 0., 0.]);
    }
    (direction.map(Some), size(velocity))
}

/// Mark the parent before the first spawn. Each child's BeginPlay, cap
/// eviction, overlaps and reflection finish before checking the next slot.
/// A child cannot release another group, even if its own role has a spread.
pub(crate) fn emit(w: &mut World, id: ProjectileId) -> bool {
    let Some(p) = w.actors.projectiles.get(id) else { return false };
    let ProjectileExt::ScriptedShot(s) = &p.ext else { return false };
    if w.scratch.reset_pass || s.child || s.spread || p.owner.is_none() {
        return false;
    }
    let props = class_p(w, p);
    let Some(child) = name_of(w, props, CHILD) else { return false };
    let mut launches = [(0., 0.); MAX_CHILDREN];
    let rows = arr(props, LAUNCHES);
    let count = rows.len();
    for (slot, row) in launches.iter_mut().zip(rows) {
        let row = row.as_obj().expect("checked launch");
        *slot = (num(row, "degrees").expect("launch angle"), num(row, "rise").expect("launch offset"));
    }
    let creator = s.entity.creator;
    let origin = s.origin.clone();
    let ProjectileExt::ScriptedShot(s) = &mut w.actors.projectiles.get_mut(id).expect("live shot").ext else {
        return false;
    };
    s.spread = true;
    for (degrees, rise) in launches.into_iter().take(count) {
        let Some(p) = w.actors.projectiles.get(id) else { break };
        let Some(owner) = p.owner else { break };
        if super::actions::at_limit_for(w, owner, creator, child) {
            break;
        }
        let (dir, speed) = launch(p.vx, p.vy, degrees);
        let (x, y, max) = (p.x, p.y + rise, p.max_speed);
        comp_spawn_projectile_from(w, owner, creator, child, x, y, dir, speed, max, None, |made| {
            if let ProjectileExt::ScriptedShot(s) = &mut made.ext {
                s.child = true;
                s.entity.creator = creator;
                s.origin.clone_from(&origin);
            }
        });
    }
    true
}

#[cfg(feature = "package-parity")]
pub(super) fn project(d: &CharData) -> (Spread, Vec<Blast>) {
    let p = &d.fighter.actors.as_ref().unwrap()["Dynamite_SpawnedActor_C"].p;
    let angle = p["DynamiteSplitAngle"].as_f64().unwrap();
    let spread = Spread {
        child: "@shot:8".into(),
        launches: vec![
            Launch { degrees: angle, rise: 10. },
            Launch { degrees: -angle, rise: 10. },
            Launch { degrees: 0., rise: 0. },
        ],
    };
    let variant = |radius, direction, damage, base, scaling| {
        let mut hit = p["ExplosionHit"].as_obj().unwrap().clone();
        hit.shift_remove("KnockBackDirectionVector");
        hit.insert("Damage".into(), Value::Num(damage));
        hit.insert("BaseKnockBack".into(), Value::Num(base));
        hit.insert("KnockBackScaling".into(), Value::Num(scaling));
        Blast { radius, direction, hit }
    };
    let blasts = vec![
        variant(200., [0., 1.], 4., 650., 5.),
        variant(300., [0.7, 0.3], 4., 650., 5.),
        variant(300., [0.7, 0.3], 7., 1350., 15.),
    ];
    (spread, blasts)
}
