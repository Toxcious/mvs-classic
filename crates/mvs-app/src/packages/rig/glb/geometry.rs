//! Convert indexed GLB primitives to one MVM1 LOD. Shared accessors are
//! copied once even when many prop sections refer to the same vertex set.
use super::{
    input::{Data, Input},
    json_bin, library,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const MAX_VERTICES: usize = 256_000;
const MAX_INDICES: usize = 384_000 * 3;
pub(super) struct Mesh {
    pub bytes: Vec<u8>,
    pub sections: Vec<library::Mesh>,
    pub materials: Vec<Option<usize>>,
    pub vertices: usize,
    pub faces: usize,
}

#[derive(Default)]
struct Streams {
    positions: Vec<u8>,
    tangent: Vec<u8>,
    normal: Vec<u8>,
    uv: Vec<u8>,
    joints: [Vec<u8>; 2],
    weights: [Vec<u8>; 2],
    lo: [f32; 3],
    hi: [f32; 3],
}

fn octet(x: f32) -> Result<u8, String> {
    if x.abs() > 1.01 {
        return Err("invalid unit vector".into());
    }
    Ok((x * 127.).round() as i8 as u8)
}

impl Streams {
    fn add(&mut self, src: &Input<'_>, attr: &BTreeMap<String, usize>, eight: bool) -> Result<(usize, usize), String> {
        let base = self.positions.len() / 12;
        let pos = src.data(*attr.get("POSITION").ok_or("missing POSITION")?, "VEC3", MAX_VERTICES - base)?;
        let get = |key: &str, kind: &str| -> Result<Data<'_>, String> {
            let v = src.data(*attr.get(key).ok_or_else(|| format!("missing {key}"))?, kind, pos.count)?;
            if v.count != pos.count {
                return Err(format!("wrong vertex count in {key}"));
            }
            Ok(v)
        };
        let norm = get("NORMAL", "VEC3")?;
        let uv = attr.contains_key("TEXCOORD_0").then(|| get("TEXCOORD_0", "VEC2")).transpose()?;
        let tangent = attr.contains_key("TANGENT").then(|| get("TANGENT", "VEC4")).transpose()?;
        let mut skin = Vec::new();
        if !src.doc.skins.is_empty() {
            skin.push((get("JOINTS_0", "VEC4")?, get("WEIGHTS_0", "VEC4")?));
            if attr.contains_key("JOINTS_1") || attr.contains_key("WEIGHTS_1") {
                skin.push((get("JOINTS_1", "VEC4")?, get("WEIGHTS_1", "VEC4")?));
            }
        }
        let bones = src.doc.skins.first().map_or(0, |s| s.joints.len());
        for i in 0..pos.count {
            let p = pos.xyz(i, 100.)?;
            for (j, &x) in p.iter().enumerate() {
                if x.abs() > 1_000_000. {
                    return Err("mesh vertex out of range".into());
                }
                self.lo[j] = self.lo[j].min(x);
                self.hi[j] = self.hi[j].max(x);
                self.positions.extend(x.to_le_bytes());
            }
            let n = norm.xyz(i, 1.)?;
            let (t, w) = if let Some(v) = tangent {
                (v.xyz(i, 1.)?, v.float(i, 3)?)
            } else {
                let [x, y, z] = n;
                let [a, b, c] = if z.abs() < 0.9 { [-y, x, 0.] } else { [0., -z, y] };
                let k = (a * a + b * b + c * c).sqrt().max(0.0001);
                ([a / k, b / k, c / k], 1.)
            };
            for v in t {
                self.tangent.push(octet(v)?)
            }
            self.tangent.push(0);
            for v in n {
                self.normal.push(octet(v)?)
            }
            self.normal.push(octet(-w)?);
            for j in 0..2 {
                let v = if let Some(uv) = uv { uv.float(i, j)? } else { 0. };
                self.uv.extend(v.to_le_bytes());
            }
            if skin.is_empty() {
                continue;
            }
            let mut weights = [0.; 8];
            for group in 0..=usize::from(eight) {
                for k in 0..4 {
                    let joint = if let Some((j, v)) = skin.get(group) {
                        let weight = v.float(i, k)?;
                        if !(0.0..=1.0).contains(&weight) {
                            return Err("invalid skin weight".into());
                        }
                        weights[group * 4 + k] = weight;
                        j.unsigned(i, k)?
                    } else {
                        0
                    };
                    if joint as usize >= bones {
                        return Err("skin joint out of range".into());
                    }
                    self.joints[group].extend((joint as u16).to_le_bytes());
                }
            }
            // Round cumulative weights to keep the sum exactly one byte.
            let sum = weights.iter().sum::<f32>();
            if !(0.95..=1.05).contains(&sum) {
                return Err("skin weights do not sum to one".into());
            }
            let mut acc = 0.;
            let mut prev = 0;
            for (j, w) in weights.iter().take(if eight { 8 } else { 4 }).enumerate() {
                acc += w;
                let next = (acc / sum * 255.).round() as u8;
                self.weights[j / 4].push(next - prev);
                prev = next;
            }
        }
        Ok((base, pos.count))
    }
}

pub(super) fn convert(src: &Input<'_>, path: &str, skeleton: &Value) -> Result<Mesh, String> {
    encode(src, path, Some(skeleton))
}

pub(super) fn prop(raw: &[u8], path: &str) -> Result<Mesh, String> {
    encode(&Input::prop(raw)?, path, None)
}

fn encode(src: &Input<'_>, path: &str, skeleton: Option<&Value>) -> Result<Mesh, String> {
    let primitives = &src.doc.meshes[0].primitives;
    let eight = primitives.iter().any(|p| p.attributes.contains_key("JOINTS_1"));
    let mut streams = Streams::default();
    let mut seen = BTreeMap::new();
    let mut names = BTreeSet::new();
    let mut sections = Vec::new();
    let mut meshes = Vec::new();
    let mut slots = Vec::new();
    let mut indices = Vec::new();
    let mut materials = Vec::new();
    for (slot, p) in primitives.iter().enumerate() {
        if p.mode.unwrap_or(4) != 4 {
            return Err("mesh sections must be triangles".into());
        }
        let (base, n) = if let Some(&v) = seen.get(&p.attributes) {
            v
        } else {
            let v = streams.add(src, &p.attributes, eight)?;
            seen.insert(&p.attributes, v);
            v
        };
        let first = indices.len() / 4;
        let ix = src.data(p.indices, "SCALAR", MAX_INDICES - first)?;
        if !ix.count.is_multiple_of(3) {
            return Err("partial triangle".into());
        }
        for i in 0..ix.count {
            let j = ix.unsigned(i, 0)? as usize;
            if j >= n {
                return Err("mesh index out of bounds".into());
            }
            indices.extend(((base + j) as u32).to_le_bytes());
        }
        let mat = p.material.map(|id| src.doc.materials.get(id).ok_or("bad material index")).transpose()?;
        let explicit = p.extras["name"].as_str();
        let fallback = mat.and_then(|m| m.name.as_deref()).filter(|k| !names.contains(*k));
        let name = explicit.or(fallback).map(str::to_owned).unwrap_or_else(|| format!("section{slot}"));
        if name.is_empty() || name.len() > 128 || !names.insert(name.clone()) {
            return Err(format!("invalid or repeated section {name}"));
        }
        meshes.push(library::Mesh { name: name.clone(), first: first / 3, count: ix.count / 3 });
        slots.push(json!({"name":name,"material":null}));
        materials.push(p.material);
        sections.push(json!({"slot":slot,"first":first,"count":ix.count,"disabled":false,"castShadow":true}));
    }
    let vertices = streams.positions.len() / 12;
    let faces = indices.len() / 12;
    let mut body = Vec::new();
    let mut stream = |bytes: &[u8], format: &str| {
        let offset = body.len();
        body.extend_from_slice(bytes);
        json!({"offset":offset,"length":bytes.len(),"format":format})
    };
    let mut layout = json!({
        "position":stream(&streams.positions,"f32x3"),
        "tangentX":stream(&streams.tangent,"snorm8x4"),
        "tangentZ":stream(&streams.normal,"snorm8x4"),
        "uv0":stream(&streams.uv,"f32x2"),
    });
    if skeleton.is_some() {
        layout["joints0"] = stream(&streams.joints[0], "u16x4");
        layout["weights0"] = stream(&streams.weights[0], "unorm8x4");
    }
    if eight {
        layout["joints1"] = stream(&streams.joints[1], "u16x4");
        layout["weights1"] = stream(&streams.weights[1], "unorm8x4");
    }
    let mut index = stream(&indices, "u32");
    index["count"] = Value::from(indices.len() / 4);
    let extent = [0, 1, 2].map(|i| (streams.hi[i] - streams.lo[i]) * 0.5);
    let origin = [0, 1, 2].map(|i| streams.lo[i] + extent[i]);
    let class = if skeleton.is_some() { "SkeletalMesh" } else { "StaticMesh" };
    let header = json!({
        "path":path,"class":class,"slots":slots,"skeleton":skeleton,
        "bounds":{"origin":origin,"extent":extent},
        "lods":[{"vertices":vertices,"streams":layout,"index":index,"sections":sections}]
    });
    Ok(Mesh { bytes: json_bin(b"MVM1", header, body), sections: meshes, materials, vertices, faces })
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Descriptor {
    sections: Vec<library::Mesh>,
    materials: Vec<Option<usize>>,
    vertices: usize,
    faces: usize,
}

pub(super) fn cached(
    src: &Input<'_>,
    path: &str,
    skeleton: &Value,
    cache: &mut super::cache::Cache,
) -> Result<Mesh, String> {
    let mut blob = Vec::new();
    let header = cache.block(1024 * 1024, || {
        let Mesh { sections, materials, vertices, faces, bytes } = convert(src, path, skeleton)?;
        blob = bytes;
        serde_json::to_vec(&Descriptor { sections, materials, vertices, faces }).map_err(|e| e.to_string())
    })?;
    let Descriptor { sections, materials, vertices, faces } =
        serde_json::from_slice(&header).map_err(|e| e.to_string())?;
    if vertices > MAX_VERTICES
        || faces > MAX_INDICES / 3
        || sections.len() != src.doc.meshes[0].primitives.len()
        || materials.len() != sections.len()
        || materials.iter().flatten().any(|&i| i >= src.doc.materials.len())
    {
        return Err("invalid cached mesh descriptor".into());
    }
    let bytes = cache.block(32 << 20, || Ok(blob))?;
    Ok(Mesh { sections, materials, vertices, faces, bytes })
}
