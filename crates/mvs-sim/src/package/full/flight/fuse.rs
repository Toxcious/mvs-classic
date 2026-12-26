//! Per-shot loop, bounce and terminal cues. Keep the key stable across
//! reflection. Death feedback precedes damage and loop teardown follows it.
use super::REFLECTED;
use crate::{
    Real, World,
    actors::{
        Projectile, ProjectileId,
        projectile::{ProjectileExt, class_p},
    },
    events::{Event, SoundKey},
    name,
    package::full::equipment::cue_name,
    registry::props::{name_of, num_or},
};
use mvs_data::{CharData, Props, Value};
use serde::{Deserialize, Serialize};

const LOOP: &str = "@fuse_loop";
const BOUNCE: &str = "@fuse_bounce";
const IMPACT: &str = "@fuse_impact";
const FX: &str = "@fuse_fx";
const SCALE: &str = "@fuse_scale";
const REFLECT_SCALE: &str = "@fuse_reflect_scale";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Fuse {
    looping: Option<String>,
    bounce: Option<String>,
    impact: Option<String>,
    /// Template, initial scale and scale after reflection.
    explosion: Option<(String, Real, Real)>,
}

impl Fuse {
    pub(crate) fn bind(self, d: &mut CharData, role: u8) -> Result<(), String> {
        let Some(actor) = d.fighter.actors.as_mut().and_then(|a| a.get_mut(&format!("@shot:{role}"))) else {
            return Err(format!("decisions.fuse[{role}] needs a local shot"));
        };
        for field in ["HomingLoop", "FlightLoop"] {
            if self.looping.is_some() && actor.p.contains_key(field) {
                return Err(format!("decisions.fuse[{role}] conflicts with {field}"));
            }
        }
        let mut props = Props::new();
        for (field, cue) in [(LOOP, self.looping), (BOUNCE, self.bounce), (IMPACT, self.impact)] {
            if let Some(key) = cue {
                if !cue_name(&key) {
                    return Err(format!("decisions.fuse[{role}] invalid {field} cue"));
                }
                props.insert(field.into(), Value::Str(key));
            }
        }
        if let Some((template, initial, reflected)) = self.explosion {
            if !cue_name(&template) || ![initial, reflected].iter().all(|n| (0.0001..=1000.).contains(n)) {
                return Err(format!("decisions.fuse[{role}] invalid effect or scale"));
            }
            props.insert(FX.into(), Value::Str(template));
            props.insert(SCALE.into(), Value::Num(f64::from(initial)));
            props.insert(REFLECT_SCALE.into(), Value::Num(f64::from(reflected)));
        }
        if props.is_empty() {
            return Err(format!("decisions.fuse[{role}] needs at least one cue"));
        }
        actor.p.extend(props);
        Ok(())
    }

    #[cfg(feature = "package-parity")]
    pub(crate) fn project(props: &Props) -> Self {
        let visible = crate::registry::props::flag(props, "ShowDestroyEffects")
            || crate::registry::props::flag(props, "AlwaysShowVisibles");
        Self {
            looping: Some("sfx_shared_class_assassin_satchel_fuse_loop".into()),
            bounce: Some("sfx_cha_tomandjerry_dynamite_bounce".into()),
            impact: visible.then(|| "sfx_shared_item_dynamite_explode".into()),
            explosion: visible.then(|| ("PS_TomJerryDynamiteImpact".into(), 1., 0.5)),
        }
    }
}

fn key(p: &Projectile) -> SoundKey {
    SoundKey { tag: name!("proj"), n: p.seq }
}

pub(crate) fn begin(w: &mut World, id: ProjectileId) {
    let Some(p) = w.actors.projectiles.get(id) else { return };
    if let Some(ev) = name_of(w, class_p(w, p), LOOP) {
        w.events.push(Event::SoundStart { fighter: p.owner_id, ev, key: key(p) });
    }
}

pub(super) fn bounce(w: &mut World, id: ProjectileId) {
    let Some(p) = w.actors.projectiles.get(id) else { return };
    if let Some(ev) = name_of(w, class_p(w, p), BOUNCE) {
        w.events.push(Event::Sound {
            fighter: p.owner_id,
            ev,
            x: Some(p.x),
            y: Some(p.y),
            hit: None,
            pooled: false,
            key: Some(key(p)),
        });
    }
}

pub(crate) fn end(w: &mut World, id: ProjectileId) {
    let Some(p) = w.actors.projectiles.get(id) else { return };
    let ProjectileExt::ScriptedShot(s) = &p.ext else { return };
    let props = class_p(w, p);
    let sound = name_of(w, props, IMPACT);
    if let Some(vfx) = name_of(w, props, FX) {
        let field = if s.entity.words[REFLECTED] != 0 { REFLECT_SCALE } else { SCALE };
        let scale = num_or(props, field, 1.);
        w.events.push(Event::ProjectileDeath {
            cls: p.cls,
            fighter: p.owner_id,
            vfx: Some(vfx),
            x: p.x,
            y: p.y,
            ox: 0.,
            rot: [0.; 3],
            scale,
            tint: None,
            to: None,
        });
    }
    if let Some(ev) = sound {
        w.events.push(Event::Sound {
            fighter: p.owner_id,
            ev,
            x: Some(p.x),
            y: Some(p.y),
            hit: None,
            pooled: false,
            key: None,
        });
    }
}

pub(crate) fn stop(w: &mut World, id: ProjectileId) {
    let Some(p) = w.actors.projectiles.get(id) else { return };
    if class_p(w, p).contains_key(LOOP) {
        w.events.push(Event::SoundStop {
            fighter: p.owner_id,
            key: key(p),
            fade: Some(0.),
            ev: None,
            curve: None,
            cut: false,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::package::full::objects::Objects;
    use serde_json::json;

    #[test]
    fn fuse_cues_require_local_shots_and_valid_scales() {
        let mut d = crate::package::body("mod.test.fuse", Default::default());
        let source = json!({"bodies":{"@body:0":{"settings":{},"components":{}}}});
        serde_json::from_value::<Objects>(source).unwrap().install(&mut d).unwrap();
        let valid = json!({"looping":"pkg_spin","bounce":"pkg_tap","impact":"pkg_pop","explosion":["Flash",1,0.5]});
        let cfg = || serde_json::from_value::<Fuse>(valid.clone()).unwrap();
        assert!(cfg().bind(&mut d, 0).is_err());
        let actors = d.fighter.actors.as_mut().unwrap();
        let mut actor = actors.shift_remove("@body:0").unwrap();
        actor.p.clear();
        actors.insert("@shot:0".into(), actor);
        for bad in
            [json!({}), json!({"looping":"pkg_bad#name"}), json!({"bounce":" "}), json!({"explosion":["Fx",0,1]})]
        {
            assert!(serde_json::from_value::<Fuse>(bad).unwrap().bind(&mut d, 0).is_err());
        }
        cfg().bind(&mut d, 0).unwrap();
        let p = &d.fighter.actors.as_ref().unwrap()["@shot:0"].p;
        assert_eq!(p[LOOP].as_str(), Some("pkg_spin"));
        assert_eq!(p[REFLECT_SCALE].as_f64(), Some(0.5));
    }
}
