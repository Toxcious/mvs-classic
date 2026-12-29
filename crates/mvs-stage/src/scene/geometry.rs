//! Indexed surfaces and reusable placements. Decode each asset once, count its expanded
//! draw cost at every placement, then upload one copy per renderer.
use super::{Files, Scene, glb::Animation, local, material::Surface, positive, valid};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

const TILE: &str = "/Game/Panda_Main/Maps/M011/Materials/M011_StoneTile_A_01_M.M011_StoneTile_A_01_M";
pub(super) const VERTICES: usize = 512_000;
pub(super) const INDICES: usize = 1_536_000;
pub(super) const BATCHES: usize = 512;

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Batch {
    #[serde(skip)]
    pub(super) missing_uv: bool,
    #[serde(skip)]
    pub(super) missing_tangent: bool,
    #[serde(skip)]
    pub pbr: Option<Arc<Surface>>,
    pub material: String,
    #[serde(deserialize_with = "super::glb::input::bounded::<_,_,VERTICES>")]
    pub positions: Vec<[f32; 3]>,
    #[serde(deserialize_with = "super::glb::input::bounded::<_,_,VERTICES>")]
    pub uvs: Vec<[f32; 2]>,
    #[serde(deserialize_with = "super::glb::input::bounded::<_,_,INDICES>")]
    pub indices: Vec<u32>,
    #[serde(deserialize_with = "super::glb::input::bounded::<_,_,VERTICES>")]
    pub tangent_x: Vec<[f32; 3]>,
    #[serde(deserialize_with = "super::glb::input::bounded::<_,_,VERTICES>")]
    pub tangent_z: Vec<[f32; 4]>,
}

pub struct Draw {
    pub pbr: Option<Arc<Surface>>,
    pub animation: Option<Animation>,
    pub node: usize,
    pub geometry: Arc<Batch>,
    pub material: String,
    pub local: [f32; 12],
}

pub(super) const IDENTITY: [f32; 12] = [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0.];
pub(super) type Parts = Vec<(Arc<Batch>, [f32; 12], Option<Animation>)>;
pub(super) type Variants<'a> = BTreeMap<Option<&'a str>, Parts>;

impl Batch {
    fn check(&self) -> Result<(), String> {
        let n = self.positions.len();
        let unit = |[x, y, z]: [f32; 3]| (0.99..=1.01).contains(&(x * x + y * y + z * z));
        if self.material.len() > 512
            || !(1..=VERTICES).contains(&n)
            || self.uvs.len() != n
            || self.tangent_x.len() != n
            || self.tangent_z.len() != n
            || !(3..=INDICES).contains(&self.indices.len())
            || !self.indices.len().is_multiple_of(3)
            || self.indices.iter().any(|&i| i as usize >= n)
            || self.positions.iter().any(|&v| !valid(v))
            || self.uvs.iter().any(|&v| !valid(v))
            || self.tangent_x.iter().any(|&v| !unit(v))
            || self.tangent_z.iter().any(|&[x, y, z, w]| !unit([x, y, z]) || w.abs() != 1.)
        {
            return Err(format!("invalid triangle streams for {}", self.material));
        }
        Ok(())
    }

    fn cuboid(h: [f32; 3]) -> Self {
        let mut b = Self::default();
        for k in 0..3 {
            for sign in [-1., 1.] {
                let base = b.positions.len() as u32;
                for [u, v] in [[0., 0.], [1., 0.], [1., 1.], [0., 1.]] {
                    let mut p = [0.; 3];
                    let (i, j) = ((k + 1) % 3, (k + 2) % 3);
                    p[k] = h[k] * sign;
                    p[i] = h[i] * (2. * u - 1.) * sign;
                    p[j] = h[j] * (1. - 2. * v);
                    let mut x = [0.; 3];
                    let mut z = [0., 0., 0., -1.];
                    x[i] = sign;
                    z[k] = sign;
                    b.positions.push(p);
                    b.tangent_x.push(x);
                    b.tangent_z.push(z);
                    b.uvs.push([u, v]);
                }
                b.indices.extend([0, 1, 2, 0, 2, 3].map(|i| i + base));
            }
        }
        b
    }
}

// Charge the source and immutable geometry once per asset. The animation
// budget includes each distinct clip used by placements of that asset.
struct Budget {
    indexed: usize,
    glb: usize,
    rigs: usize,
}

fn read<'a>(
    path: &str,
    bytes: &[u8],
    clips: BTreeSet<Option<&'a str>>,
    budget: &mut Budget,
) -> Result<Variants<'a>, String> {
    if path.ends_with(".glb") {
        budget.glb = budget.glb.checked_sub(bytes.len()).ok_or("GLB files exceed 2 GiB")?;
        return super::glb::read(bytes, clips, &mut budget.rigs);
    }
    if clips.iter().any(Option::is_some) {
        return Err("select animation clips only on GLB meshes".into());
    }
    let left = &mut budget.indexed;
    const LIMIT: usize = 16 << 20;
    let decoded;
    let body = if path.ends_with(".json.zst") {
        decoded = zstd::bulk::decompress(bytes, LIMIT.min(*left)).map_err(|e| e.to_string())?;
        &decoded[..]
    } else if path.ends_with(".json") && bytes.len() <= LIMIT {
        bytes
    } else {
        return Err("use a GLB or indexed .json or .json.zst surface up to 16 MiB decoded".into());
    };
    *left = left.checked_sub(body.len()).ok_or("indexed surfaces exceed 64 MiB after decompression")?;
    #[derive(Deserialize)]
    struct Batches(#[serde(deserialize_with = "super::glb::input::bounded::<_,_,BATCHES>")] Vec<Batch>);
    let Batches(batches) = serde_json::from_slice(body).map_err(|e| e.to_string())?;
    if !(1..=BATCHES).contains(&batches.len()) {
        return Err("expected 1..512 batches".into());
    }
    let entries = batches.into_iter().map(|b| (Arc::new(b), IDENTITY, None)).collect();
    Ok(BTreeMap::from([(None, entries)]))
}

impl Scene {
    pub fn draws(&self, files: &Files) -> Result<Vec<Draw>, String> {
        let mut cache = BTreeMap::new();
        let mut budget = Budget { indexed: 64 << 20, glb: crate::package::MAX_BYTES, rigs: 64 << 20 };
        let mut surfaces = BTreeMap::new();
        for (name, surface) in &self.pbr {
            surfaces.insert(name.as_str(), surface.resolve(files)?);
        }
        let mut out = Vec::new();
        let (mut vertices, mut indices) = (0, 0);
        let mut parent_scales = BTreeMap::new();
        for (i, node) in self.nodes.iter().enumerate() {
            // The strongest stretch can rotate onto any axis of the next node.
            let [lo, hi] = node.parent.as_ref().and_then(|id| parent_scales.get(id)).copied().unwrap_or([1f32; 2]);
            let scale =
                [lo * node.scale.into_iter().fold(f32::MAX, f32::min), hi * node.scale.into_iter().fold(0., f32::max)];
            if !scale.into_iter().all(positive) {
                return Err(format!("node {}: cumulative scale out of range", node.id));
            }
            parent_scales.insert(node.id.clone(), scale);
            let block;
            let parts = if let Some(path) = &node.mesh {
                let key = path.as_str();
                if let std::collections::btree_map::Entry::Vacant(slot) = cache.entry(key) {
                    let b = files.get(path).ok_or_else(|| format!("missing scene mesh {path}"))?;
                    // Resolve all requested clips together so the decoded GLB metadata
                    // can drop immediately. Each clip keeps the same mesh and image Arcs.
                    let clips = self
                        .nodes
                        .iter()
                        .filter(|n| n.mesh.as_deref() == Some(key))
                        .map(|n| n.animation.as_deref())
                        .collect();
                    let entries = read(path, b, clips, &mut budget).map_err(|e| format!("{path}: {e}"))?;
                    slot.insert(entries);
                }
                &cache[&key][&node.animation.as_deref()]
            } else {
                block =
                    vec![(Arc::new(Batch::cuboid(node.half.ok_or("missing mesh or half extents")?)), IDENTITY, None)];
                &block
            };
            for (geometry, local_matrix, animation) in parts {
                vertices += geometry.positions.len();
                indices += geometry.indices.len();
                if vertices > VERTICES || indices > INDICES || out.len() >= BATCHES {
                    return Err("expanded scene exceeds 512 batches, 512000 vertices or 1536000 indices".into());
                }
                geometry.check()?;
                let key = node.material.as_deref().unwrap_or(&geometry.material);
                let skinned = animation.as_ref().is_some_and(Animation::is_skinned);
                let mut pbr = surfaces.get(key).cloned();
                // Explicit overrides and matching scene slots take priority over imported factors.
                if node.material.is_none() && pbr.is_none() && !local(key) && !self.materials.contains_key(key) {
                    pbr = geometry.pbr.clone();
                    if (skinned || self.blank) && pbr.is_none() && key.is_empty() {
                        pbr = Some(Arc::new(Surface::default()));
                    }
                }
                if let Some(surface) = &pbr {
                    if geometry.missing_uv && surface.textured() {
                        return Err(format!("node {}: export TEXCOORD_0 for textured materials", node.id));
                    }
                    if geometry.missing_tangent && surface.normal_map.is_some() {
                        return Err(format!("node {}: export tangents for normal maps", node.id));
                    }
                }
                if skinned && pbr.is_none() {
                    return Err(format!("node {}: skinned meshes require a PBR material", node.id));
                }
                let key = if key.is_empty() && pbr.is_none() { TILE } else { key };
                if pbr.is_none() && !self.materials.contains_key(key) && !local(key) {
                    return Err(format!("node {}: unknown material {key}", node.id));
                }
                out.push(Draw {
                    pbr,
                    animation: animation.clone(),
                    node: i,
                    material: key.into(),
                    geometry: geometry.clone(),
                    local: *local_matrix,
                });
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn copied_geometry_keeps_every_indexed_batch_and_authored_order() {
        let mut scene: Scene = serde_json::from_str(include_str!("../../layouts/moonbridge/scene.json")).unwrap();
        let files = Files::from([(
            "geometry.json".into(),
            Arc::from(
                zstd::bulk::decompress(include_bytes!("../../layouts/moonbridge/geometry.json.zst"), 16 << 20).unwrap(),
            ),
        )]);
        scene.check_and_index(&files).unwrap();
        assert_eq!(scene.used_materials.len(), 8);
        let draws = scene.draws(&files).unwrap();
        let n = draws.iter().map(|d| d.geometry.positions.len()).sum::<usize>();
        let tris = draws.iter().map(|d| d.geometry.indices.len() / 3).sum::<usize>();
        assert_eq!((draws.len(), n, tris), (8, 38452, 17830));
        assert_eq!(draws.iter().map(|d| &d.material).collect::<std::collections::BTreeSet<_>>().len(), 8);
        let mut second = scene.nodes[0].clone();
        second.id = "second".into();
        scene.nodes.push(second);
        let instanced = scene.draws(&files).unwrap();
        assert!(Arc::ptr_eq(&instanced[0].geometry, &instanced[8].geometry));
    }

    #[test]
    fn rejects_invalid_triangles_before_upload() {
        let mut g = Batch::cuboid([5., 10., 15.]);
        g.check().unwrap();
        let normal = g.tangent_z[0];
        g.tangent_z[0] = [0., 0., 0., -1.];
        assert!(g.check().is_err());
        g.tangent_z[0] = normal;
        g.indices[0] = g.positions.len() as u32;
        assert!(g.check().is_err());
    }
}
