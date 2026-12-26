//! Resolve hit tracks before gameplay hashing. Read only the default skin's
//! joint channels, never the chosen costume or renderer precision transforms.
use super::{
    clips::Skeleton,
    input::{Animation, Data, Input},
    read,
};
use mvs_sim::math::ue;
use sha2::{Digest, Sha256};
use std::path::Path;
use toml::{Table, Value};

struct Joint<'a> {
    translation: [f32; 3],
    rotation: [f32; 4],
    scale: [f32; 3],
    fields: [Option<Data<'a>>; 3],
}

impl Joint<'_> {
    fn apply(&self, frame: usize, point: [f32; 3]) -> Result<[f32; 3], String> {
        let row = |v: Data<'_>| frame.min(v.count - 1);
        let sample = |i: usize, default: [f32; 3]| -> Result<[f32; 3], String> {
            let Some(v) = self.fields[i] else { return Ok(default) };
            let n = row(v);
            Ok([v.float(n, 0)?, v.float(n, 1)?, v.float(n, 2)?])
        };
        let t = sample(0, self.translation)?;
        let q = if let Some(v) = self.fields[1] {
            let i = row(v);
            [v.float(i, 0)?, v.float(i, 1)?, v.float(i, 2)?, v.float(i, 3)?]
        } else {
            self.rotation
        };
        let s = sample(2, self.scale)?;
        let norm = q.iter().map(|x| x * x).sum::<f32>();
        if !(0.95..=1.05).contains(&norm) {
            return Err("invalid animation quaternion".into());
        }
        let k = ue::inv_sqrt(norm);
        let v = ue::quat_rotate_vector(q.map(|x| x * k), [0, 1, 2].map(|i| point[i] * s[i]));
        Ok([0, 1, 2].map(|i| t[i] + v[i]))
    }
}

fn path(
    src: &Input<'_>,
    sk: &Skeleton,
    anim: &Animation,
    name: &str,
    frames: usize,
    half: f32,
    remaining: &mut usize,
) -> Result<Value, String> {
    let mut bone = sk.bones.iter().position(|v| v == name).ok_or_else(|| format!("unknown track_bone {name}"))?;
    let mut chain = Vec::new();
    let mut by_node = std::collections::BTreeMap::new();
    loop {
        *remaining = remaining.checked_sub(frames).ok_or("too many bone path samples")?;
        let id = src.doc.skins[0].joints[bone];
        by_node.insert(id, chain.len());
        let node = &src.doc.nodes[id];
        chain.push(Joint {
            translation: node.translation.unwrap_or_default(),
            rotation: node.rotation.unwrap_or([0., 0., 0., 1.]),
            scale: node.scale.unwrap_or([1.; 3]),
            fields: [None; 3],
        });
        let parent = sk.value["parents"][bone].as_i64().ok_or("invalid parent")?;
        if parent < 0 {
            break;
        }
        bone = parent as usize;
    }
    for c in &anim.channels {
        let Some(&j) = by_node.get(&c.target.node) else { continue };
        let k = match c.target.path.as_str() {
            "translation" => 0,
            "rotation" => 1,
            "scale" => 2,
            _ => return Err("expected TRS channel".into()),
        };
        let s = anim.samplers.get(c.sampler).ok_or("missing sampler")?;
        let times = src.data(s.input, "SCALAR", 3601)?;
        let values = src.data(s.output, if k == 1 { "VEC4" } else { "VEC3" }, 3601)?;
        if values.count != times.count
            || s.interpolation.as_deref().is_some_and(|s| s != "LINEAR")
            || chain[j].fields[k].replace(values).is_some()
        {
            return Err("bad track_bone channel".into());
        }
        for i in 0..times.count {
            if (times.float(i, 0)? * 60. - i as f32).abs() > 0.001 {
                return Err("track_bone needs a 60 Hz clip".into());
            }
        }
    }
    let yaw = src.doc.extras["yaw_deg"].as_f64().unwrap_or_default() as f32;
    let (sin, cos) = ue::sin_cos(ue::deg_to_rad(yaw));
    let mut out = Vec::new();
    for frame in 0..frames {
        let [x, y, z] = chain.iter().try_fold([0.; 3], |p, j| j.apply(frame, p))?;
        let xy = [100. * (sin * x - cos * z), 100. * y - half];
        if xy.iter().any(|a| !(-32767.0..=32767.0).contains(a)) {
            return Err("bone path outside i16 range".into());
        }
        out.push(Value::Array(xy.map(|v| Value::Integer(i64::from(ue::round_to_int(v)))).to_vec()));
    }
    Ok(Value::Array(out))
}

pub(in crate::packages) fn bake_paths(file: &Path, source: String, half: f64) -> Result<String, String> {
    if !source.contains("track_bone") {
        return Ok(source);
    }
    let mut doc = source.parse::<Table>().map_err(|e| e.to_string())?;
    let mut most = super::super::GLB_BYTES;
    let bytes = read(file, "glb", &mut Sha256::new(), &mut most)?;
    let src = Input::parse(&bytes)?;
    let sk = Skeleton::from(&src, "")?;
    let mut remaining = 1_000_000;
    let mut samples = 65_536;
    for m in doc.get_mut("moves").and_then(Value::as_array_mut).into_iter().flatten() {
        let name = m.get("name").and_then(Value::as_str).unwrap_or_default().to_owned();
        let frames = m.get("frames").and_then(Value::as_integer).unwrap_or_default();
        let mut resolve = |hit: &mut Table| -> Result<(), String> {
            let Some(key) = hit.remove("track_bone") else { return Ok(()) };
            let bone = key.as_str().ok_or("track_bone needs a name")?;
            if !(1..=3601).contains(&frames) || hit.contains_key("track") || hit.contains_key("sphere_tracks") {
                return Err(format!("{name}: bad frames or conflicting hit tracks"));
            }
            samples -= frames;
            if samples < 0 {
                return Err("too many baked hit samples".into());
            }
            let clip =
                src.doc.animations.iter().find(|a| a.name == name).ok_or_else(|| format!("{name}: missing clip"))?;
            let points = path(&src, &sk, clip, bone, frames as usize, half as f32, &mut remaining)?;
            hit.insert("track".into(), points);
            Ok(())
        };
        for hit in m.get_mut("hits").and_then(Value::as_array_mut).into_iter().flatten().filter_map(Value::as_table_mut)
        {
            resolve(hit)?;
            if let Some(sweet) = hit.get_mut("sweet").and_then(Value::as_table_mut) {
                resolve(sweet)?;
            }
        }
    }
    let output = toml::to_string(&doc).map_err(|e| e.to_string())?;
    if output.len() > 1 << 20 {
        return Err("baked hit tracks exceed move budget".into());
    }
    Ok(output)
}
