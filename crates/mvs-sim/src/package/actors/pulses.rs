//! Time is the projectile's step count. The first pulse runs at spawn.
//! Each stage projects from the last successful ground height.
use super::{Power, flag, num};
use crate::{
    Real, World,
    actors::{ActorRef, ProjectileId, wave},
    combat::{OnHitBuffRow, boxes::WorldSphere},
    world::spawned_platform::BlockKind,
};
use mvs_data::{CharData, Props, Value};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Sphere {
    offset: [i16; 2],
    radius: u16,
    hit: Power,
    pull: Option<Pull>,
    #[serde(default)]
    contact: Vec<super::super::contact::Contact>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pull {
    target: [i16; 2],
    strength: u16,
    duration_ms: u16,
    pause_ms: u16,
}

fn number(p: &mut Props, k: &str, n: impl Into<f64>) {
    p.insert(k.into(), Value::Num(n.into()));
}

fn shape([x, y, r]: [i16; 3]) -> Result<Props, String> {
    if x.unsigned_abs() > 1600 || y.unsigned_abs() > 600 || !(1..=400).contains(&r) {
        return Err("offset outside 1600 forward or 600 up, or radius outside 1..400".into());
    }
    let mut p = Props::new();
    number(&mut p, "x", x);
    number(&mut p, "y", y);
    number(&mut p, "r", r);
    Ok(p)
}

impl Sphere {
    fn compile(&self, d: &mut CharData, name: &str) -> Result<Value, String> {
        let [x, y] = self.offset;
        let mut p = shape([x, y, i16::try_from(self.radius).map_err(|_| "radius exceeds 400")?])?;
        let hit = self.hit.actor_packet(name)?;
        if let Some(q) = &self.pull {
            if q.duration_ms == 0
                || q.duration_ms > 1000
                || q.pause_ms > 500
                || q.strength > 100
                || q.target.iter().any(|v| v.unsigned_abs() > 1800)
            {
                return Err(
                    "pull requires duration_ms 1..1000, pause_ms up to 500, strength up to 100 and target within 1800"
                        .into(),
                );
            }
            let mut packet = hit.clone();
            number(&mut packet, "HitPauseTime", f64::from(q.pause_ms) / 1000.);
            packet.insert("IgnoreKBI".into(), Value::Bool(true));
            packet.insert("AccountForVelocityWithVacuumKnockback".into(), Value::Bool(true));
            for (key, sign) in [("left", 1.), ("right", -1.)] {
                let mut vi = Props::new();
                number(&mut vi, "VacuumDuration", f64::from(q.duration_ms) / 1000.);
                number(&mut vi, "VacuumStrengthAlpha", f64::from(q.strength) / 100.);
                number(&mut vi, "VacuumPause", 0.);
                vi.insert("UseVacuumKnockBack".into(), Value::Bool(true));
                vi.insert("AccountForAttackerVelocity".into(), Value::Bool(true));
                vi.insert("ForceSmallHitEffects".into(), Value::Bool(true));
                let mut dest = Props::new();
                number(&mut dest, "X", sign * f64::from(q.target[0]));
                number(&mut dest, "Y", q.target[1]);
                vi.insert("VacuumSocketOffset".into(), Value::Obj(dest));
                packet.insert("VacuumInfo".into(), Value::Obj(vi));
                p.insert(key.into(), Value::Obj(packet.clone()));
            }
        }
        p.insert("hit".into(), Value::Obj(hit));
        super::super::contact::compile(d, &self.contact, false, &mut p)?;
        Ok(Value::Obj(p))
    }
}

pub(super) fn install(
    d: &mut CharData,
    p: &mut Props,
    name: &str,
    frames: u16,
    interval: u16,
    stages: &[Vec<Sphere>],
    fallback: Option<[i16; 3]>,
) -> Result<(), String> {
    if !(1..=120).contains(&interval)
        || !(1..=8).contains(&stages.len())
        || (stages.len() - 1) * usize::from(interval) >= usize::from(frames)
    {
        return Err("motion.stages expects 1..8 stages, interval 1..120 and last contact before expiry".into());
    }
    let mut pulses = Vec::new();
    for (i, stage) in stages.iter().enumerate() {
        if !(1..=4).contains(&stage.len()) {
            return Err(format!("motion.stages[{i}] needs 1..4 spheres"));
        }
        let mut group = Vec::new();
        for (j, s) in stage.iter().enumerate() {
            group.push(s.compile(d, name).map_err(|why| format!("motion.stages[{i}][{j}].{why}"))?);
        }
        pulses.push(Value::Arr(group));
    }
    if let Some(o) = fallback {
        p.insert("fallback".into(), Value::Obj(shape(o).map_err(|e| format!("motion.fallback.{e}"))?));
    }
    p.insert("pulses".into(), Value::Arr(pulses));
    Ok(())
}

fn first(v: &Value) -> &Props {
    v.as_arr().expect("group")[0].as_obj().expect("sphere")
}

pub(super) fn fire(w: &mut World, id: ProjectileId, i: usize) {
    let p = w.actors.projectiles.get(id).expect("live");
    let f = p.owner.expect("owner");
    let data = w.data.clone();
    let vars =
        &data.chars[w.names.str(w.fighter(f).ch)].fighter.actors.as_ref().expect("compiled")[w.names.str(p.cls)].p;
    let stages = vars["pulses"].as_arr().expect("stages");
    let (x, y, face, attack) = (p.x, p.y, p.facing, p.attack_id);
    let previous = if i == 0 { y } else { num(crate::actors::projectile::class_p(w, p), "ground_height") };
    let g = w.stage.ground;
    let boxes = w.blocker_shapes(BlockKind::Trace);
    let down = |x: Real, y: Real| wave::trace(&g, boxes.view(), x, y + 100., y - 120.).filter(|t| !t.initial);
    let height =
        if i == 0 { wave::trace(&g, boxes.view(), x, y + 5., y - 400.).map_or(y, |t| t.loc) } else { previous };
    let ground = down(x + face * num(first(&stages[i]), "x"), height);
    let next = stages.get(i + 1).map(first);
    let fallback = vars.get("fallback").and_then(Value::as_obj);
    let mut ended = false;
    for (j, s) in stages[i].as_arr().expect("stage").iter().enumerate() {
        let s = s.as_obj().expect("shape");
        let sx = x + face * num(s, "x");
        let (sphere, pull) = if let Some(h) = down(sx, height) {
            let next_ok = next.is_some_and(|n| down(x + face * num(n, "x"), h.impact).is_some());
            (
                WorldSphere { x: sx, y: h.impact + num(s, "y"), r: num(s, "r"), ..Default::default() },
                next_ok && s.contains_key("left"),
            )
        } else if i == 0
            && j == 0
            && let Some(dd) = fallback
        {
            (
                WorldSphere { x: x + face * num(dd, "x"), y: y + num(dd, "y"), r: num(dd, "r"), ..Default::default() },
                false,
            )
        } else {
            continue;
        };
        let key = if !pull {
            "hit"
        } else if face < 0. {
            "left"
        } else {
            "right"
        };
        let hit = s[key].as_obj().expect("packet");
        let rows = if pull { Vec::new() } else { OnHitBuffRow::rows_into(&w.names, s.get("OnHitBuffs"), Vec::new()) };
        if wave::strike(w, ActorRef::Projectile(id), f, attack, sphere, hit, &rows) && flag(vars, "DestroyOnHitFighter")
        {
            ended = true;
            break;
        }
        if w.actors.projectiles.get(id).is_none_or(|p| p.dead) {
            return;
        }
    }
    // Vacuum targets use the original dealer position, even on a different floor.
    if let Some(h) = ground
        && !ended
    {
        crate::actors::projectile::set_instance_vars(
            w,
            id,
            vec![("ground_height".into(), Value::Num(f64::from(h.impact)))],
        );
    } else {
        crate::world::spawning::destroy_projectile(w, id, false);
    }
}
