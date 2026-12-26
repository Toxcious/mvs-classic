//! Parent-first rest poses and MVA3 Float96 keys. One mesh and all its
//! costumes bind by the same joint order, independently of node indices.
mod bind;
mod keys;
use super::{
    input::{Animation, Data, Input},
    json_bin,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub(super) const TOO_LARGE: &str = "converted clips exceed the animation budget";

pub(super) struct Skeleton {
    pub value: Value,
    pub bones: Vec<String>,
    nodes: BTreeMap<usize, usize>,
    rest: Vec<keys::Rest>,
}

fn rotation([x, y, z, w]: [f32; 4]) -> Result<[f32; 4], String> {
    let n = x * x + y * y + z * z + w * w;
    if !(0.95..=1.05).contains(&n) {
        return Err("invalid joint rotation".into());
    }
    let k = w.signum() / n.sqrt();
    Ok([-x * k, -z * k, -y * k, w * k])
}
fn xyz([x, y, z]: [f32; 3], k: f32) -> [f32; 3] {
    [k * x, k * z, k * y]
}

impl Skeleton {
    pub fn from(src: &Input<'_>, path: &str) -> Result<Self, String> {
        let skin = &src.doc.skins[0];
        let count = skin.joints.len();
        let nodes: BTreeMap<_, _> = skin.joints.iter().copied().enumerate().map(|(i, j)| (j, i)).collect();
        if nodes.len() != count {
            return Err("repeated joint".into());
        }
        let parents = bind::parents(src, &nodes)?;
        let mut unique = BTreeSet::new();
        let mut bones = Vec::new();
        let mut rest = Vec::new();
        let mut pose = Vec::new();
        for &id in &skin.joints {
            let node = src.doc.nodes.get(id).ok_or("missing joint node")?;
            let name =
                node.name.as_ref().filter(|n| !n.is_empty() && n.len() <= 128).ok_or("missing or long joint name")?;
            if !unique.insert(name.to_ascii_lowercase()) || node.matrix.is_some() {
                return Err(format!("expected a unique TRS node for {name}"));
            }
            bones.push(name.clone());
            let t = xyz(node.translation.unwrap_or_default(), 100.);
            let q = rotation(node.rotation.unwrap_or([0., 0., 0., 1.]))?;
            let s = xyz(node.scale.unwrap_or([1.; 3]), 1.);
            if t.iter().any(|x| x.abs() > 1e6) || s.iter().any(|x| !(0.000001..=1000.).contains(&x.abs())) {
                return Err("invalid rest translation or scale".into());
            }
            pose.extend(t);
            pose.extend(q);
            pose.extend(s);
            rest.push(keys::Rest { q, t, s });
        }
        bind::check(src, &parents, &pose, &bones)?;
        Ok(Self { value: json!({"path":path,"bones":bones,"parents":parents,"pose":pose}), bones, nodes, rest })
    }

    pub fn clip(&self, src: &Input<'_>, anim: &Animation, budget: &mut usize) -> Result<(usize, Vec<u8>), String> {
        self.clip_as(src, anim, &anim.name, false, budget)
    }

    pub fn clip_as(
        &self,
        src: &Input<'_>,
        anim: &Animation,
        path: &str,
        additive: bool,
        budget: &mut usize,
    ) -> Result<(usize, Vec<u8>), String> {
        if anim.name.is_empty() || anim.name.len() > 128 || anim.channels.len() > self.bones.len() * 3 {
            return Err("invalid clip name or channel count".into());
        }
        if additive && anim.channels.is_empty() {
            return Err("additive clip needs at least one joint channel".into());
        }
        let mut duration = 0f32;
        let mut frames = 1;
        let mut by_bone: BTreeMap<usize, [Option<Data<'_>>; 3]> = BTreeMap::new();
        let mut known = BTreeMap::new();
        for c in &anim.channels {
            let i = *self.nodes.get(&c.target.node).ok_or("channel target is not a joint")?;
            let k = match c.target.path.as_str() {
                "rotation" => 0,
                "translation" => 1,
                "scale" => 2,
                _ => return Err("expected a TRS channel".into()),
            };
            let s = anim.samplers.get(c.sampler).ok_or("unknown animation sampler")?;
            if s.interpolation.as_deref().is_some_and(|x| x != "LINEAR") {
                return Err("bake animations with LINEAR sampling".into());
            }
            let at = src.data(s.input, "SCALAR", 3601)?;
            let val = src.data(s.output, if k == 0 { "VEC4" } else { "VEC3" }, 3601)?;
            if at.count != val.count {
                return Err("key count differs from times".into());
            }
            if at.count > 1 && !known.contains_key(&s.input) {
                let last = at.float(at.count - 1, 0)?;
                if !(0.00001..=60.0).contains(&last)
                    || (frames > 1 && (at.count != frames || (duration - last).abs() > 1e-4))
                {
                    return Err("all animated channels must share the same bounded time grid".into());
                }
                frames = at.count;
                duration = last;
                for j in 0..frames {
                    if (at.float(j, 0)? - duration * j as f32 / (frames - 1) as f32).abs() > 1e-4 {
                        return Err("sample keys on a uniform grid starting at zero".into());
                    }
                }
                known.insert(s.input, ());
            }
            if by_bone.entry(i).or_default()[k].replace(val).is_some() {
                return Err("repeated bone channel".into());
            }
        }
        let mut tracks = Vec::new();
        let mut data = Vec::new();
        for (bone, fields) in by_bone {
            tracks.extend((bone as i32).to_le_bytes());
            for (k, v) in fields.into_iter().enumerate() {
                if k == 2 && v.is_none() {
                    tracks.extend((-2i32).to_le_bytes());
                    continue;
                }
                let count = v.map_or(1, |v| v.count);
                *budget = budget.checked_sub(4 + 12 * count).ok_or(TOO_LARGE)?;
                tracks.extend((data.len() as i32).to_le_bytes());
                data.extend((0x10000000u32 + count as u32).to_le_bytes());
                for j in 0..count {
                    for x in self.rest[bone].key(k, v, j, additive)? {
                        data.extend(x.to_le_bytes());
                    }
                }
            }
        }
        let mut h = json!({"version":2,"path":path,"skeleton":self.value["path"],"frames":frames,"length":duration,
            "rateScale":1,"interpolation":0,"rootMotion":false,"forceRootLock":false,"rootLock":0,"normalizedRootMotionScale":false,
            "tracks":{"offset":0,"length":tracks.len()},"curves":[],"data":{"offset":tracks.len(),"length":data.len()}});
        if additive {
            h["additive"] = json!({"type":mvs_view::anim::ADDITIVE_LOCAL});
        }
        tracks.extend(data);
        let ticks = (duration * 60.).round() as usize + 1;
        Ok((ticks, json_bin(b"MVA3", h, tracks)))
    }
}
