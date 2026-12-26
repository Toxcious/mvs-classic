//! A package's view settings. The match supplies the pose decisions. This binds
//! each skin's own clips, bones and static props once, with the regular view.
use crate::{
    Error, Result,
    anim::{Clips, HeadScaleNode, HeadScaleStep, Rig},
    pose::{MeshMap, Rec},
    skins::FighterDraws,
    view::{CharView, PropAttach},
};
use mvs_sim::{World, fighter::FighterId};
use serde::{Deserialize, Serialize};

mod parts;
pub use crate::actors::package::Actors;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Presentation {
    head: Vec<Head>,
    props: Vec<Prop>,
    part_curves: Vec<parts::PartCurve>,
    carried_part: Option<parts::CarriedPart>,
    hold: Option<Hold>,
    charge_glow: bool,
    pub actors: Actors,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Head {
    bone: String,
    factor: f64,
    #[serde(default)]
    gated: bool,
    #[serde(default)]
    moves: [f64; 3],
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Hold {
    clip: String,
    bone: String,
    blend: f64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Prop {
    tag: String,
    draw: String,
    bone: String,
    right: Attachment,
    left: Option<Mirror>,
    scale: [f64; 3],
    #[serde(default)]
    absolute_scale: bool,
}

/// Locations in cm. Rotations use the same component order as PropAttach.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
struct Attachment {
    socket_location: [f64; 3],
    socket_rotation: [f64; 3],
    location: [f64; 3],
    rotation: [f64; 3],
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Mirror {
    attachment: Attachment,
    flip: [f64; 3],
}

fn valid_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control)
}

fn bounded(v: [f64; 3]) -> bool {
    v.iter().all(|x| (-65535.0..=65535.0).contains(x))
}

impl Attachment {
    fn valid(&self) -> bool {
        [self.socket_location, self.socket_rotation, self.location, self.rotation].into_iter().all(bounded)
    }
}

impl Prop {
    fn attach(&self) -> PropAttach<'_> {
        let a = &self.right;
        PropAttach {
            bone: &self.bone,
            socket_loc: a.socket_location,
            socket_rot: Some(a.socket_rotation),
            loc: a.location,
            rot: a.rotation,
            scale: self.scale,
            abs_scale: self.absolute_scale,
            left: self.left.as_ref().map(|m| {
                let a = &m.attachment;
                (a.socket_location, a.socket_rotation, a.location, a.rotation, m.flip)
            }),
        }
    }
}

fn invalid(why: String) -> Error {
    Error::Format { what: "presentation.view".into(), why }
}

impl Presentation {
    pub(crate) fn prop_tags(&self) -> impl Iterator<Item = (&str, &str)> {
        self.props.iter().map(|p| (p.tag.as_str(), p.draw.as_str()))
    }
    pub fn from_json(bytes: &[u8]) -> std::result::Result<Self, String> {
        if bytes.len() > 1 << 20 {
            return Err("view exceeds 1 MiB".into());
        }
        let value: Self = serde_json::from_slice(bytes).map_err(|e| format!("view: {e}"))?;
        value.validate()?;
        Ok(value)
    }

    pub fn actors(&self) -> &Actors {
        &self.actors
    }

    pub fn validate(&self) -> std::result::Result<(), String> {
        if self.head.len() > 16 || self.props.len() > 32 {
            return Err("view expects up to 16 head nodes and 32 props".into());
        }
        for (i, h) in self.head.iter().enumerate() {
            if !valid_name(&h.bone) || !(0.001..=64.).contains(&h.factor) || !bounded(h.moves) {
                return Err(format!("view.head[{i}] invalid bone, factor or moves"));
            }
            if self.head[..i].iter().any(|other| other.bone == h.bone) {
                return Err(format!("view.head[{i}] repeats bone {}", h.bone));
            }
        }
        if let Some(h) = &self.hold
            && (!valid_name(&h.bone) || !valid_name(&h.clip) || !(0.0..=60.0).contains(&h.blend))
        {
            return Err("view.hold expects a bone, a clip and a blend of 0..60 seconds".into());
        }
        for (i, p) in self.props.iter().enumerate() {
            if !valid_name(&p.tag)
                || p.tag != p.tag.to_ascii_lowercase()
                || self.props[..i].iter().any(|other| other.tag == p.tag)
            {
                return Err(format!("view.props[{i}].tag must be nonempty, lower-case and unique"));
            }
            if !valid_name(&p.draw) || !valid_name(&p.bone) {
                return Err(format!("view.props[{i}] invalid draw or bone"));
            }
            if !p.right.valid() || !p.scale.iter().all(|s| (0.0001..=1024.).contains(&s.abs())) {
                return Err(format!("view.props[{i}] invalid right attachment or scale"));
            }
            if let Some(m) = &p.left
                && (!m.attachment.valid() || !m.flip.iter().all(|x| x.abs() == 1.))
            {
                return Err(format!("view.props[{i}].left invalid attachment or flip"));
            }
        }
        self.check_parts()?;
        self.actors.validate()
    }

    pub(crate) fn check_tags(&self, d: &mvs_data::CharData) -> Result<()> {
        self.actors.check_links(d).map_err(invalid)?;
        for prop in &self.props {
            if !d.def.sub_meshes.contains(&prop.tag) {
                return Err(invalid(format!("{} unknown equipment tag {}", d.key, prop.tag)));
            }
        }
        Ok(())
    }

    pub(crate) fn rage_comp(&self) -> bool {
        self.charge_glow
    }

    fn head_step(&self, rig: &Rig) -> Result<Option<HeadScaleStep>> {
        let mut nodes = Vec::new();
        for h in &self.head {
            if rig.index(&h.bone).is_none() {
                return Err(invalid(format!("head bone {} missing from mesh", h.bone)));
            }
            nodes.push(HeadScaleNode {
                node: "head",
                bone: h.bone.as_str(),
                factor: h.factor,
                gated: h.gated,
                moves: h.moves,
                scale: true,
            });
        }
        Ok(HeadScaleStep::new(&rig.names, &nodes))
    }

    pub(crate) fn bind(&self, r: &mut Rec, clips: &mut Clips, draws: &FighterDraws, meshes: &MeshMap) -> Result<()> {
        self.validate().map_err(invalid)?;
        r.view.head_step = self.head_step(&r.view.rig)?;
        if let Some(h) = &self.hold {
            if r.view.rig.index(&h.bone).is_none() {
                return Err(invalid(format!("hold bone {} missing from mesh", h.bone)));
            }
            let clip = clips
                .get(&h.clip)
                .filter(|&i| !clips.clips[i].additive && !r.view.rig.tracked(i).is_empty())
                .ok_or_else(|| invalid(format!("hold needs a non-additive clip {} on this mesh", h.clip)))?;
            r.view.set_layer(clips, clip, &h.bone, h.blend);
        }
        for p in &self.props {
            if r.view.rig.index(&p.bone).is_none() {
                return Err(invalid(format!("prop {} missing bone {}", p.tag, p.bone)));
            }
            let drawn = draws
                .skin_actor(&r.skin.name, &p.draw, None)
                .ok_or_else(|| invalid(format!("prop {} unknown actor draw {}", p.tag, p.draw)))?;
            if meshes.get(&drawn.0).is_none_or(|m| m.skeleton.is_some()) {
                return Err(invalid(format!("prop {} needs a loaded static mesh {}", p.tag, drawn.0)));
            }
            r.add_prop(&p.tag, meshes, Some(drawn), &p.attach());
        }
        self.bind_parts(r)?;
        r.bind_prop_materials(draws);
        Ok(())
    }

    pub(crate) fn place(&self, w: &World, f: FighterId, view: &mut CharView) {
        for p in &self.props {
            let on = w.names.get(&p.tag).is_some_and(|t| mvs_sim::fighter::has_equipped(w, f, t));
            view.set_prop(&p.tag, on);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anim::Pose;
    use serde_json::json;

    #[test]
    fn authored_head_nodes_bind_by_name_and_use_the_view_axes() {
        let p = Presentation::from_json(br#"{"head":[{"bone":"crown","factor":0.75,"moves":[100,200,300]}]}"#).unwrap();
        let rig = Rig::bind(&Clips::default(), vec!["root".into(), "crown".into()]);
        let mut pose = Pose::new(2);
        pose.s.fill(1.);
        pose.r[7] = 1.;
        p.head_step(&rig).unwrap().unwrap().apply(&mut pose, 2.);
        assert_eq!(pose.s, [1., 1., 1., 1.5, 1.5, 1.5]);
        assert_eq!(pose.t, [0., 0., 0., 1., 3., 2.]);
        let other = Rig::bind(&Clips::default(), vec!["root".into()]);
        assert!(p.head_step(&other).unwrap_err().to_string().contains("crown"));
    }

    #[test]
    fn socket_sides_are_independent_and_checked() {
        let prop = json!({
            "tag":"glove", "bone":"arm", "draw":"tool", "scale":[1,2,1],
            "right":{"location":[1,2,3]},
            "left":{"attachment":{"socket_location":[4,5,6]}, "flip":[-1,1,-1]}
        });
        let read = |v| Presentation::from_json(&serde_json::to_vec(&v).unwrap());
        let p = read(json!({"props":[prop]})).unwrap();
        let at = p.props[0].attach();
        assert_eq!(at.loc, [1., 2., 3.]);
        assert_eq!(at.left.unwrap().0, [4., 5., 6.]);
        assert!(read(json!({"props":[prop, prop]})).unwrap_err().contains("tag"));
        let mut bad = prop;
        bad["left"]["flip"][0] = json!(0);
        assert!(read(json!({"props":[bad]})).unwrap_err().contains("flip"));
    }

    #[test]
    fn unsupported_view_rules_and_invalid_blends_fail_at_load() {
        assert!(Presentation::from_json(br#"{"native":"a"}"#).is_err());
        assert!(Presentation::from_json(br#"{"hold":{"clip":"x","bone":"b","blend":-1}}"#).is_err());
        assert!(Presentation::from_json(br#"{"props":[{"class":"anything"}]}"#).is_err());
        assert!(Presentation::from_json(br#"{"head":[{"bone":"h","factor":1e300}]}"#).is_err());
    }
}
