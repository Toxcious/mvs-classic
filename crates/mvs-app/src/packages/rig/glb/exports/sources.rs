//! Source files for independently authored meshes and clips. All offsets,
//! asset paths and renderer metadata are generated here, after validation.
mod clip;
mod mesh;

use super::super::json_bin;
use super::{Cosmetics, LibraryAssets, MeshInfo};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
enum Source {
    Skeleton(Rig),
    Mesh(mesh::Mesh),
    Clip(clip::Clip),
    Texture {
        width: u16,
        height: u16,
        format: u8,
        srgb: bool,
        #[serde(default = "one")]
        levels: u8,
    },
}

fn one() -> u8 {
    1
}

type Files = BTreeMap<String, Arc<Vec<u8>>>;

pub(super) fn compile(files: Files, names: &Cosmetics, out: &mut LibraryAssets) -> Result<(), String> {
    let mut budget = (512usize << 20).checked_sub(out.byte_size()?).ok_or("library exceeds 512 MiB")?;
    let mut pending = Vec::new();
    let mut counts = BTreeMap::new();
    for (local, file) in files {
        let path = names.generated_path(&local).map_err(|why| why.to_string())?;
        let (source, body) = parse(&file).map_err(|why| format!("library.sources.{local}: {why}"))?;
        if let Source::Skeleton(rig) = source {
            if !body.is_empty() || counts.len() >= 128 {
                return Err(format!("{local}: expected at most 128 skeletons with no payload"));
            }
            counts.insert(local.clone(), rig.bones.len());
            let value = rig.encode(&path).map_err(|why| format!("{local}: {why}"))?;
            charge(&mut budget, serde_json::to_vec(&value).map_err(|e| e.to_string())?.len())?;
            out.skeletons.insert(local, Arc::new(value));
            continue;
        }
        // Decode the remaining descriptors only when their skeletons are available.
        pending.push((local, path, file));
    }
    for (local, path, file) in pending {
        let (source, body) = parse(&file)?;
        let result = match source {
            Source::Mesh(m) if out.props.len() < 512 => m.encode(&path, body).map(|b| (&mut out.props, b)),
            Source::Clip(c) if out.clips.len() < 512 => {
                let n = *counts.get(c.skeleton.as_str()).ok_or_else(|| format!("{local}: unknown source skeleton"))?;
                let skeleton = names.generated_path(&c.skeleton).map_err(|e| e.to_string())?;
                c.encode(&path, &skeleton, n, body).map(|b| (&mut out.clips, b))
            }
            Source::Texture { width, height, format, srgb, levels } if out.textures.len() < 1024 => {
                Cosmetics::texture_2d(format, srgb, width, height, levels, body)
                    .map(|b| (&mut out.textures, b))
                    .ok_or_else(|| "invalid 2D pixel layout".to_owned())
            }
            _ => Err("library exceeds 512 meshes, 512 clips or 1024 textures".into()),
        };
        let (map, bytes) = result.map_err(|why| format!("library.sources.{local}: {why}"))?;
        charge(&mut budget, bytes.len())?;
        map.insert(local, Arc::new(bytes));
    }
    Ok(())
}

fn charge(left: &mut usize, size: usize) -> Result<(), String> {
    *left = left.checked_sub(size).ok_or("library exceeds 512 MiB")?;
    Ok(())
}

fn parse(file: &[u8]) -> Result<(Source, &[u8]), String> {
    let mut data = file.strip_prefix(b"FAS1").ok_or("expected FAS1 source")?;
    let n = u32::from_le_bytes(take(&mut data, 4)?.try_into().unwrap()) as usize;
    if n > 1 << 20 {
        return Err("source descriptor exceeds 1 MiB".into());
    }
    let source = serde_json::from_slice(take(&mut data, n)?).map_err(|e| e.to_string())?;
    Ok((source, data))
}

fn take<'a>(data: &mut &'a [u8], len: usize) -> Result<&'a [u8], String> {
    data.split_off(..len).ok_or_else(|| "truncated source".into())
}

fn name(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 128 && !s.chars().any(char::is_control)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rig {
    bones: Vec<String>,
    parents: Vec<i32>,
    pose: Vec<f32>,
}

impl Rig {
    fn encode(self, path: &str) -> Result<Value, String> {
        let n = self.bones.len();
        if !(1..=1024).contains(&n) || self.parents.len() != n || self.pose.len() != 10 * n {
            return Err("invalid bone or transform count".into());
        }
        let mut seen = BTreeSet::new();
        let mut scales = Vec::with_capacity(n);
        for (i, s) in self.bones.iter().enumerate() {
            let p = self.parents[i];
            if !name(s) || !seen.insert(s) || (i == 0 && p != -1) || (i > 0 && (p < 0 || p as usize >= i)) {
                return Err("expected unique, parent-first bones with a single root".into());
            }
            let t = &self.pose[i * 10..i * 10 + 10];
            let norm = t[3..7].iter().map(|x| x * x).sum::<f32>();
            let parent: [f32; 3] = if p < 0 { [1.; 3] } else { scales[p as usize] };
            let scale = std::array::from_fn::<_, 3, _>(|j| parent[j] * t[7 + j]);
            if !(0.95..=1.05).contains(&norm)
                || t[..3].iter().any(|x| x.abs() > 1e6)
                || t[7..].iter().any(|x| !(1e-6..=1000.).contains(&x.abs()))
                || scale.iter().any(|x| !(1e-6..=1e6).contains(&x.abs()))
            {
                return Err(format!("invalid reference transform for {s}"));
            }
            scales.push(scale);
        }
        Ok(json!({"path":path,"bones":self.bones,"parents":self.parents,"pose":self.pose}))
    }
}

#[cfg(test)]
mod tests;
