//! Local transforms for a masked pose. The parent of each bone has already
//! been posed when skel_pose::write_shapes walks the bones in this order.

use super::{LIMIT, valid_name};
use mvs_data::{
    boxes::{BoxAnim, BoxIndex, SkelClip, SkelIndex},
    fighter::Map,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Skeleton {
    bones: Vec<Bone>,
    attachments: Vec<Attachment>,
    #[serde(default)]
    masks: Map<Vec<u16>>,
    clips: Vec<Track>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Bone {
    name: String,
    parent: Option<u16>,
    rest: [f64; 10],
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Attachment {
    bone: Option<u16>,
    location: [f64; 3],
    rotation: [f64; 4],
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Track {
    name: String,
    channels: Vec<u8>,
}

// Each clip starts with one full transform per bone. Each frame then
// stores only the varying components, in the same bone and channel order.
const T: u32 = 1;
const R: u32 = 2;
const S: u32 = 4;
const ALL: u32 = T | R | S;

fn width(bits: u32) -> u32 {
    3 * (bits & (T | S)).count_ones() + 4 * (bits & R).count_ones()
}

impl Skeleton {
    pub(super) fn compile(self, index: &BoxIndex, offset: u32, budget: u32) -> Result<(SkelIndex, u32), String> {
        let n = self.bones.len();
        if !(1..=256).contains(&n) || self.attachments.len() != index.shapes.len() {
            return Err("geometry.skel needs 1..256 bones and one attachment per shape".into());
        }
        let mut names = BTreeSet::new();
        let mut bones = Vec::new();
        let mut parents = Vec::new();
        let mut rest = Vec::new();
        for (i, bone) in self.bones.into_iter().enumerate() {
            if !valid_name(&bone.name) || !names.insert(bone.name.to_lowercase()) {
                return Err(format!("geometry.skel.bones[{i}] invalid or duplicate name"));
            }
            if bone.parent.map_or(i != 0, |p| usize::from(p) >= i) {
                return Err(format!(
                    "geometry.skel.bones[{i}] only the root omits parent, all parents must precede their children"
                ));
            }
            bones.push(bone.name);
            parents.push(bone.parent.map_or(-1, i32::from));
            rest.extend(bone.rest);
        }
        let com = match index.com.as_ref().and_then(Option::as_ref) {
            Some(c) => bones
                .iter()
                .position(|name| name == &c.bone)
                .and_then(|i| i32::try_from(i).ok())
                .ok_or("geometry.center is missing from geometry.skel.bones")?,
            None => -1,
        };
        let mut shape_bone = Vec::new();
        let mut shape_loc = Vec::new();
        let mut shape_rot = Vec::new();
        for (i, (a, shape)) in self.attachments.into_iter().zip(&index.shapes).enumerate() {
            if a.bone.is_some_and(|b| usize::from(b) >= n)
                || a.bone.map(|b| &bones[usize::from(b)]) != shape.bone.as_ref()
                || !bounded(&a.location)
                || !rotation(&a.rotation)
            {
                return Err(format!("geometry.skel.attachments[{i}] needs the shape's bone and a valid transform"));
            }
            shape_bone.push(a.bone.map_or(-1, i32::from));
            shape_loc.extend(a.location);
            shape_rot.extend(a.rotation);
        }
        if self.masks.len() > 64 {
            return Err("geometry.skel accepts up to 64 masks".into());
        }
        names.clear();
        let mut masks = Map::new();
        for (name, list) in self.masks {
            let mut used = BTreeSet::new();
            if !valid_name(&name)
                || !names.insert(name.to_lowercase())
                || !(1..=n).contains(&list.len())
                || list.iter().any(|&b| usize::from(b) >= n || !used.insert(b))
            {
                return Err(format!("geometry.skel.masks[{name}] needs a unique name and distinct bone indices"));
            }
            masks.insert(name, list.into_iter().map(i32::from).collect());
        }
        if !(1..=index.anims.len()).contains(&self.clips.len()) {
            return Err("geometry.skel needs clips drawn from geometry.clips".into());
        }
        let mut clips = Map::new();
        let mut words = 0u32;
        let base = u32::try_from(n).expect("bounded bones") * 10;
        for track in self.clips {
            let name = track.name;
            let Some(anim) = index.anims.get(&name) else {
                return Err(format!("geometry.skel unknown geometry clip {name}"));
            };
            if clips.contains_key(&name)
                || track.channels.len() != n
                || track.channels.iter().any(|&x| u32::from(x) > ALL)
            {
                return Err(format!(
                    "geometry.skel.clips[{name}] needs a unique clip and a 0..7 channel mask per bone"
                ));
            }
            let v: Vec<_> = track.channels.into_iter().map(u32::from).collect();
            let row = v.iter().copied().map(width).sum::<u32>();
            let o = words;
            words = row
                .checked_mul(anim.num_frames)
                .and_then(|size| size.checked_add(base + o))
                .filter(|&end| end <= budget)
                .ok_or(LIMIT)?;
            clips.insert(name, SkelClip { o, v, a: None });
        }
        let sk = SkelIndex {
            offset,
            bones,
            parents,
            rest,
            shape_bone,
            shape_loc,
            shape_rot,
            com,
            masks,
            clips,
            blend: Map::new(),
        };
        Ok((sk, words))
    }

    #[cfg(any(test, feature = "package-parity"))]
    pub(super) fn project(sk: &SkelIndex) -> Self {
        assert!(sk.blend.is_empty());
        let as_bone = |i| (i != -1).then(|| u16::try_from(i).unwrap());
        let bones = sk
            .bones
            .iter()
            .enumerate()
            .map(|(i, name)| Bone {
                name: name.clone(),
                parent: as_bone(sk.parents[i]),
                rest: sk.rest[i * 10..][..10].try_into().unwrap(),
            })
            .collect();
        let attachments = sk
            .shape_bone
            .iter()
            .enumerate()
            .map(|(i, &bone)| Attachment {
                bone: as_bone(bone),
                location: sk.shape_loc[i * 3..][..3].try_into().unwrap(),
                rotation: sk.shape_rot[i * 4..][..4].try_into().unwrap(),
            })
            .collect();
        let masks = sk
            .masks
            .iter()
            .map(|(name, list)| (name.clone(), list.iter().map(|&b| u16::try_from(b).unwrap()).collect()))
            .collect();
        let mut ordered: Vec<_> = sk.clips.iter().collect();
        ordered.sort_by_key(|(_, c)| c.o);
        let clips = ordered
            .into_iter()
            .map(|(name, c)| {
                assert!(c.a.is_none(), "additive skeleton clip {name}");
                Track { name: name.clone(), channels: c.v.iter().map(|&x| u8::try_from(x).unwrap()).collect() }
            })
            .collect();
        Self { bones, attachments, masks, clips }
    }
}

fn bounded<F: Copy + Into<f64>>(v: &[F]) -> bool {
    v.iter().all(|&x| (-64.0..=64.).contains(&x.into()))
}

fn rotation<F: Copy + Into<f64>>(q: &[F]) -> bool {
    let norm = q
        .iter()
        .map(|&x| {
            let x: f64 = x.into();
            x * x
        })
        .sum::<f64>();
    (0.999..=1.001).contains(&norm)
}

fn transform<F: Copy + Into<f64>>(mut values: &[F], bits: u32, largest: &mut f64) -> bool {
    if bits & T != 0 {
        if !bounded(&values[..3]) {
            return false;
        }
        values = &values[3..];
    }
    if bits & R != 0 {
        if !rotation(&values[..4]) {
            return false;
        }
        values = &values[4..];
    }
    if bits & S != 0 {
        if !bounded(values) {
            return false;
        }
        for &x in values {
            let magnitude = x.into().abs();
            if magnitude > *largest {
                *largest = magnitude;
            }
        }
    }
    true
}

/// The compiler has checked all spans against the exact file length. Visit
/// only animated channels on each frame, even for long, nearly static clips.
pub(super) fn validate_samples(sk: &SkelIndex, anims: &Map<BoxAnim>, data: &[f32]) -> Result<(), String> {
    let mut scales = vec![1.; sk.bones.len()];
    for (i, row) in sk.rest.as_chunks::<10>().0.iter().enumerate() {
        if !transform(row, ALL, &mut scales[i]) {
            return Err(format!("geometry.skel.bones[{i}] invalid rest transform"));
        }
    }
    for (name, c) in &sk.clips {
        let start = (sk.offset + c.o) as usize;
        let mut pos = start + sk.rest.len();
        for (i, row) in data[start..pos].as_chunks::<10>().0.iter().enumerate() {
            if !transform(row, ALL, &mut scales[i]) {
                return Err(format!("geometry.skel.clips[{name}] invalid base transform at bone {i}"));
            }
        }
        let moving: Vec<_> = c.v.iter().copied().enumerate().filter(|&(_, bits)| bits != 0).collect();
        if moving.is_empty() {
            continue;
        }
        for frame in 0..anims[name].num_frames {
            for &(i, bits) in &moving {
                let end = pos + width(bits) as usize;
                if !transform(&data[pos..end], bits, &mut scales[i]) {
                    return Err(format!("geometry.skel.clips[{name}] invalid transform at frame {frame}, bone {i}"));
                }
                pos = end;
            }
        }
    }
    // A masked pose can take each bone from a different clip. Bound even
    // that combination before forward kinematics multiplies parent scales.
    for (i, &parent) in sk.parents.iter().enumerate() {
        if let Ok(p) = usize::try_from(parent) {
            let parent_scale = scales[p];
            scales[i] *= parent_scale;
            if scales[i] > 1024. {
                return Err(format!("geometry.skel scale chain exceeds 1024 at bone {i}"));
            }
        }
    }
    Ok(())
}
