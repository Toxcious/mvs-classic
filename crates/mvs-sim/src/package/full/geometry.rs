//! Sampled hit, hurt and attachment tracks. The clip and shape lists define the
//! layout of the little-endian binary32 file. Only the compiler computes offsets.

use mvs_data::{
    CharData, F32s,
    boxes::{BoxAnim, BoxCom, BoxIndex, BoxKind, BoxShape, SocketAxes},
    fighter::Map,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub(crate) mod planar;
#[cfg(test)]
mod pose_tests;
mod skel;

const MAX_WORDS: u32 = 112 << 18;
pub(super) const MAX_BYTES: usize = MAX_WORDS as usize * size_of::<f32>();
const LIMIT: &str = "geometry samples exceed 112 MiB";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Geometry {
    mesh_scale: f64,
    mesh_z: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    planar_melee: bool,
    center: Option<String>,
    shapes: Vec<Shape>,
    clips: Vec<Clip>,
    #[serde(skip_serializing_if = "Option::is_none")]
    skel: Option<skel::Skeleton>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Clip {
    name: String,
    frames: u32,
    length: f64,
    rate: f64,
    root_motion: bool,
    step: Option<bool>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Shape {
    name: String,
    kind: BoxKind,
    bone: Option<String>,
    center: Option<bool>,
    #[serde(default)]
    tags: Vec<String>,
    order: Option<i32>,
    #[serde(default)]
    planar: bool,
    #[serde(default)]
    capsule: bool,
    absolute_scale: Option<bool>,
    #[serde(default)]
    radius: f64,
    #[serde(default)]
    half_height: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    extent: Option<[f64; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    absolute_rotation: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    overlaps: Option<Vec<String>>,
    on_capsule: Option<bool>,
    virtual_bone: Option<String>,
    rotation: Option<[f64; 3]>,
    scale: Option<[f64; 3]>,
    #[serde(default)]
    track_axes: bool,
}

fn valid_name(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 256 && !s.chars().any(char::is_control)
}

impl Shape {
    fn compile(self, axes: &mut Vec<String>, has_center: bool) -> Result<BoxShape, String> {
        if !valid_name(&self.name) || self.bone.as_deref().is_some_and(|s| !valid_name(s)) {
            return Err("invalid name or bone".into());
        }
        // Disguise's clones add 2048. Each victim shape has 4096 places
        // for its attacking shapes, the original set before the clones.
        if self.order.is_some_and(|i| !(0..2048).contains(&i)) {
            return Err("order must be in 0..2047".into());
        }
        if self.center == Some(true) && (!has_center || self.on_capsule == Some(true)) {
            return Err("center requires a center track and cannot be combined with on_capsule".into());
        }
        if let Some(extent) = self.extent {
            if self.kind != BoxKind::Hit
                || self.capsule
                || self.planar
                || self.radius != 0.
                || self.half_height != 0.
                || extent.iter().any(|v| !(0.0001..=65535.).contains(v))
            {
                return Err(
                    "extent needs three positive half lengths on a 3D hit box without a radius or height".into()
                );
            }
        } else if self.absolute_rotation.is_some() {
            return Err("absolute_rotation requires extent".into());
        }
        if let Some(list) = &self.overlaps {
            let mut seen = BTreeSet::new();
            if self.kind != BoxKind::Hit
                || !(1..=5).contains(&list.len())
                || list.iter().any(|channel| {
                    !matches!(
                        channel.as_str(),
                        "Pawn" | "DamageDestructible" | "ProjectileDestructible" | "ItemDestructible" | "HurtBox"
                    ) || !seen.insert(channel)
                })
            {
                return Err("overlaps needs distinct HitBox channels on a hit shape".into());
            }
        }
        let mut axis = None;
        if self.kind == BoxKind::Socket {
            let Some(name) = self.name.strip_prefix("socket:").filter(|s| valid_name(s)) else {
                return Err("socket name must start with socket: and include an attachment name".into());
            };
            if self.capsule
                || self.planar
                || self.radius != 0.
                || self.half_height != 0.
                || self.order.is_some()
                || !self.tags.is_empty()
                || self.absolute_scale.is_some()
                || self.on_capsule.is_some()
            {
                return Err("socket cannot have contact settings".into());
            }
            if self.virtual_bone.as_deref().is_some_and(|s| !valid_name(s)) {
                return Err("invalid virtual_bone".into());
            }
            if self.rotation.is_some_and(|a| a.iter().any(|v| !(-65535.0..=65535.).contains(v))) {
                return Err("invalid rotation".into());
            }
            if self.scale.is_some_and(|a| a.iter().any(|v| !(0.0..=65535.).contains(v))) {
                return Err("invalid scale".into());
            }
            if self.track_axes {
                axis = Some(u32::try_from(axes.len()).expect("bounded sockets"));
                axes.push(name.to_owned());
            }
        } else {
            if self.name.to_lowercase().starts_with("socket:")
                || self.virtual_bone.is_some()
                || self.rotation.is_some()
                || self.scale.is_some()
                || self.track_axes
            {
                return Err("socket settings require a socket".into());
            }
            if self.extent.is_none() && !(0.0001..=65535.).contains(&self.radius) {
                return Err("invalid radius".into());
            }
            let min = if self.capsule { self.radius } else { 0. };
            if !(min..=65535.).contains(&self.half_height) {
                return Err("invalid half_height".into());
            }
            let mut tags = BTreeSet::new();
            if self.tags.len() > 64 || self.tags.iter().any(|s| !valid_name(s) || !tags.insert(s.to_lowercase())) {
                return Err("invalid, duplicate or excessive tags".into());
            }
        }
        Ok(BoxShape {
            name: self.name,
            kind: self.kind,
            bone: self.bone,
            tags: self.tags,
            order: self.order,
            is_2d: self.planar,
            capsule: self.capsule,
            abs_scale: self.absolute_scale,
            radius: self.radius,
            half_height: self.half_height,
            vbone: self.virtual_bone,
            on_capsule: self.on_capsule,
            is_box: self.extent.map(|_| true),
            extent: self.extent.map(Vec::from),
            abs_rot: self.absolute_rotation,
            missing: None,
            overlaps: self.overlaps,
            unscaled: None,
            rot: self.rotation.map(Vec::from),
            scale: self.scale.map(Vec::from),
            com: self.center,
            axes: axis,
            axes_const: None,
        })
    }
}

impl Geometry {
    pub(super) fn install(self, d: &mut CharData, samples: &[u8]) -> Result<(), String> {
        if !(0.0001..=65535.).contains(&self.mesh_scale) || !(-65535.0..=65535.).contains(&self.mesh_z) {
            return Err("geometry requires a positive mesh_scale and finite mesh_z in range".into());
        }
        if self.center.as_deref().is_some_and(|s| !valid_name(s)) {
            return Err("geometry.center needs a bone name".into());
        }
        if !(1..=1025).contains(&self.shapes.len()) || !(1..=4096).contains(&self.clips.len()) {
            return Err("geometry needs 1..1025 shapes and 1..4096 clips".into());
        }
        // BoxSampler reads two root coordinates, then each shape in declaration
        // order. A sphere or capsule ends in a radius scale. A box is a
        // center and three signed half-axis vectors.
        let mut stride = 2u32;
        let mut names = BTreeSet::new();
        let mut axes = Vec::new();
        let mut shapes = Vec::new();
        let mut scales = Vec::new();
        let mut bases = Vec::new();
        for (i, s) in self.shapes.into_iter().enumerate() {
            if !names.insert(s.name.to_lowercase()) {
                return Err(format!("geometry.shapes[{i}].name is duplicated"));
            }
            let shape = s.compile(&mut axes, self.center.is_some()).map_err(|e| format!("geometry.shapes[{i}] {e}"))?;
            if shape.kind == BoxKind::Socket {
                stride += 2;
            } else if shape.is_box == Some(true) {
                bases.push((stride + 3) as usize);
                stride += 12;
            } else {
                stride += if shape.capsule { 7 } else { 4 };
                scales.push((stride - 1) as usize);
            }
            shapes.push(shape);
        }
        let com = self.center.map(|bone| Some(BoxCom { bone, offset: stride }));
        if com.is_some() {
            stride += 2;
        }
        let axes_stride = u32::try_from(axes.len()).expect("bounded sockets") * 9;
        let frame_limit = MAX_WORDS / (stride + axes_stride);
        let mut frames = 0;
        let mut anims = Map::new();
        names.clear();
        for (i, c) in self.clips.into_iter().enumerate() {
            if !valid_name(&c.name) || !names.insert(c.name.to_lowercase()) {
                return Err(format!("geometry.clips[{i}].name invalid or duplicated"));
            }
            if c.frames == 0 || !(0.0001..=65535.).contains(&c.length) || !(0.0001..=65535.).contains(&c.rate) {
                return Err(format!("geometry clip {} needs positive frames, length and rate in range", c.name));
            }
            if c.frames > frame_limit - frames {
                return Err(LIMIT.into());
            }
            anims.insert(
                c.name,
                BoxAnim {
                    num_frames: c.frames,
                    length: c.length,
                    rate_scale: c.rate,
                    root_motion: c.root_motion,
                    offset: frames * stride,
                    step: c.step,
                },
            );
            frames += c.frames;
        }
        let mut index = BoxIndex {
            mesh_scale: self.mesh_scale,
            mesh_z: self.mesh_z,
            stride,
            com,
            shapes,
            anims,
            skel: None,
            socket_axes: None,
            actors: None,
            bone_boxes: None,
        };
        // Local bone tracks follow all shape frames. The last block holds
        // the socket bases, three scaled 3D vectors per socket per frame.
        let prefix = frames * stride;
        let axes_words = frames * axes_stride;
        let mut axes_offset = prefix;
        if let Some(skel) = self.skel {
            let (block, words) = skel.compile(&index, prefix, MAX_WORDS - prefix - axes_words)?;
            index.skel = Some(block);
            axes_offset += words;
        }
        if !axes.is_empty() {
            index.socket_axes = Some(SocketAxes { offset: axes_offset, stride: axes_stride, names: axes });
        }
        let words = (axes_offset + axes_words) as usize;
        if samples.len() != words * size_of::<f32>() {
            return Err(format!("geometry needs {} bytes, got {}", words * size_of::<f32>(), samples.len()));
        }
        let mut data = Vec::with_capacity(words);
        for (i, bytes) in samples.as_chunks::<4>().0.iter().enumerate() {
            let v = f32::from_le_bytes(*bytes);
            if !(-65535.0..=65535.).contains(&v) {
                return Err(format!("geometry.samples[{i}] is nonfinite or out of range"));
            }
            data.push(v);
        }
        for (i, row) in data[..prefix as usize].chunks_exact(stride as usize).enumerate() {
            for &column in &scales {
                if row[column] < 0. {
                    return Err(format!("geometry frame {i}, column {column} has a negative radius scale"));
                }
            }
            for &column in &bases {
                let axes = row[column..][..9].try_into().expect("a box has three half-axis vectors");
                if axes != [0.; 9] && crate::combat::boxes::box_basis_quality(axes) < 0.999_999 {
                    return Err(format!(
                        "geometry frame {i}, column {column} needs perpendicular box axes or all zeros"
                    ));
                }
            }
        }
        if let Some(block) = &index.skel {
            skel::validate_samples(block, &index.anims, &data)?;
        }
        d.boxes = index;
        d.box_data = F32s(data);
        if self.planar_melee {
            d.fighter.pawn.insert(planar::KEY.into(), mvs_data::Value::Bool(true));
        }
        Ok(())
    }

    #[cfg(any(test, feature = "package-parity"))]
    pub fn project(d: &CharData) -> Self {
        let b = &d.boxes;
        assert!(b.actors.is_none() && b.bone_boxes.is_none());
        let mut ordered: Vec<_> = b.anims.iter().collect();
        ordered.sort_by_key(|(_, a)| a.offset);
        let mut offset = 0;
        let clips = ordered
            .into_iter()
            .map(|(name, a)| {
                assert_eq!(a.offset, offset, "non-contiguous clip {name}");
                offset += b.stride * a.num_frames;
                Clip {
                    name: name.clone(),
                    frames: a.num_frames,
                    length: a.length,
                    rate: a.rate_scale,
                    root_motion: a.root_motion,
                    step: a.step,
                }
            })
            .collect();
        let mut axis = 0;
        let shapes = b
            .shapes
            .iter()
            .map(|s| {
                assert!(
                    s.is_box == s.extent.as_ref().map(|_| true)
                        && s.missing.is_none()
                        && s.unscaled.is_none()
                        && s.axes_const.is_none(),
                    "unsupported shape {}",
                    s.name
                );
                if let Some(i) = s.axes {
                    assert_eq!(i, axis, "axis order of {}", s.name);
                    axis += 1;
                }
                Shape {
                    name: s.name.clone(),
                    kind: s.kind,
                    bone: s.bone.clone(),
                    center: s.com,
                    tags: s.tags.clone(),
                    order: s.order,
                    planar: s.is_2d,
                    capsule: s.capsule,
                    absolute_scale: s.abs_scale,
                    radius: s.radius,
                    half_height: s.half_height,
                    extent: s.extent.as_ref().map(|v| v.as_slice().try_into().unwrap()),
                    absolute_rotation: s.abs_rot,
                    overlaps: s.overlaps.clone(),
                    on_capsule: s.on_capsule,
                    virtual_bone: s.vbone.clone(),
                    rotation: s.rot.as_ref().map(|v| v.as_slice().try_into().unwrap()),
                    scale: s.scale.as_ref().map(|v| v.as_slice().try_into().unwrap()),
                    track_axes: s.axes.is_some(),
                }
            })
            .collect();
        Self {
            mesh_scale: b.mesh_scale,
            mesh_z: b.mesh_z,
            planar_melee: d.fighter.pawn.contains_key(planar::KEY),
            center: b.com.as_ref().and_then(Option::as_ref).map(|c| c.bone.clone()),
            shapes,
            clips,
            skel: b.skel.as_ref().map(skel::Skeleton::project),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::boxes::{BoxSampler, BoxTables};
    use serde_json::json;

    fn example() -> Geometry {
        serde_json::from_value(json!({
            "mesh_scale": 1.0, "mesh_z": -90.0, "center": "Hip",
            "shapes": [
                {"kind":"hurt","name":"Body","radius":12,"capsule":true,"half_height":20,"center":true},
                {"kind":"hit","name":"Tip","radius":5,"tags":["jab"]},
                {"kind":"socket","name":"socket:Grip","track_axes":true}
            ],
            "clips":[
                {"name":"Stand","frames":1,"length":1,"rate":1,"root_motion":false},
                {"name":"Step","frames":2,"length":1,"rate":2,"root_motion":true,"step":true}
            ]
        }))
        .unwrap()
    }

    #[test]
    fn separate_axis_block_uses_the_same_frame_numbers() {
        let mut d = crate::package::body("mod.test.geometry", Default::default());
        let mut data: Vec<f32> = (0_u16..78).map(f32::from).collect();
        data[0] = -0.;
        let bytes: Vec<_> = data.iter().flat_map(|x| x.to_le_bytes()).collect();
        example().install(&mut d, &bytes).unwrap();
        let projected = Geometry::project(&d);
        projected.install(&mut d, &bytes).unwrap();
        let t = BoxTables::of(&d.boxes, &d.box_data);
        let sampler = BoxSampler::new(&d.boxes, &mut Default::default()).unwrap();
        assert_eq!(sampler.offsets, [2, 9, 13]);
        assert_eq!(sampler.com, Some(15));
        assert_eq!(t.stride, 17);
        assert_eq!(t.data[0].to_bits(), (-0.0_f32).to_bits());
        let mut row = [0.; 17];
        assert!(BoxSampler::sample(&t, "Step", 0.75, &mut row));
        assert_eq!(row, data[17..34]);
        assert_eq!(BoxSampler::axes_into(&t, 2, "Step", 1.).unwrap(), data[69..]);
    }

    #[test]
    fn planar_melee_is_explicit_and_survives_projection() {
        let mut d = crate::package::body("mod.test.planar", Default::default());
        let bytes = [0; 78 * 4];
        example().install(&mut d, &bytes).unwrap();
        assert!(!Geometry::project(&d).planar_melee);
        let mut g = example();
        g.planar_melee = true;
        g.install(&mut d, &bytes).unwrap();
        assert!(Geometry::project(&d).planar_melee);
    }

    #[test]
    fn both_shape_and_socket_tracks_count_towards_the_limit_before_allocation() {
        let mut d = crate::package::body("mod.test.limit", Default::default());
        let mut g = example();
        // The example takes 17 shape words and nine socket words per frame.
        // Clip zero already contributes one frame.
        g.clips[1].frames = MAX_WORDS / 26 - 1;
        assert!(g.install(&mut d, &[]).unwrap_err().starts_with("geometry needs "));
        let mut g = example();
        g.clips[1].frames = MAX_WORDS / 26;
        assert_eq!(g.install(&mut d, &[]).unwrap_err(), LIMIT);
        assert_eq!(d.boxes.stride, 9);
    }

    #[test]
    fn invalid_layouts_and_samples_do_not_replace_the_body() {
        let mut d = crate::package::body("mod.test.geometry", Default::default());
        let bytes = [0; 78 * 4];
        let mut v = serde_json::to_value(example()).unwrap();
        v["clips"][0]["offset"] = json!(2);
        assert!(serde_json::from_value::<Geometry>(v).is_err());
        let mut huge = example();
        huge.clips[1].frames = u32::MAX;
        assert_eq!(huge.install(&mut d, &bytes).unwrap_err(), LIMIT);
        let mut duplicate = example();
        duplicate.shapes[1].name = "body".into();
        assert!(duplicate.install(&mut d, &bytes).is_err());
        let mut invalid = example();
        invalid.shapes[0].track_axes = true;
        assert!(invalid.install(&mut d, &bytes).is_err());
        assert!(example().install(&mut d, &bytes[..bytes.len() - 1]).is_err());
        for (i, v) in [(0, f32::NAN), (8, -1.), (17 + 12, -0.5), (77, f32::INFINITY)] {
            let mut bad = bytes;
            bad[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
            assert!(example().install(&mut d, &bad).is_err());
        }
        assert_eq!(d.boxes.stride, 9);
    }
}
