//! Stage glTF uses the fighter reader's axes, winding, embedded data and tangent handedness.
//! Each mesh node contributes an instance, optionally driven by the selected animation clip.
mod animation;
mod clip;
pub mod input;
use super::geometry::{BATCHES, Batch, IDENTITY, INDICES, Parts, VERTICES, Variants};
pub use animation::{Animation, SkinVertex};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
type Input<'a> = input::Input<'a, serde::de::IgnoredAny>;

/// Compose column-vector affine transforms, translation in the fourth column.
pub fn compose(a: [f32; 12], b: [f32; 12]) -> [f32; 12] {
    std::array::from_fn(|i| {
        let r = i - i % 4;
        let k = i % 4;
        a[r] * b[k] + a[r + 1] * b[k + 4] + a[r + 2] * b[k + 8] + if k == 3 { a[r + 3] } else { 0. }
    })
}

#[derive(Clone)]
struct Primitive {
    geometry: Arc<Batch>,
    skin: Arc<[SkinVertex]>,
}

fn batch(
    src: &Input<'_>,
    p: &input::Primitive,
    vertices: usize,
    indices: usize,
    materials: &[Arc<super::material::Surface>],
) -> Result<Primitive, String> {
    if p.mode.unwrap_or(4) != 4
        || p.targets.is_some()
        || p.attributes
            .keys()
            .any(|k| !matches!(k.as_str(), "POSITION" | "NORMAL" | "TANGENT" | "TEXCOORD_0" | "JOINTS_0" | "WEIGHTS_0"))
    {
        return Err(
            "use indexed triangles with positions, normals, optional tangents, UV0 and at most four skin weights"
                .into(),
        );
    }
    let pos = src.data(*p.attributes.get("POSITION").ok_or("missing POSITION")?, "VEC3", vertices)?;
    let get = |key: &str, kind: &str| -> Result<Option<input::Data<'_>>, String> {
        let Some(&id) = p.attributes.get(key) else { return Ok(None) };
        let d = src.data(id, kind, pos.count)?;
        if d.count != pos.count {
            return Err(format!("wrong vertex count for {key}"));
        }
        Ok(Some(d))
    };
    let normal = get("NORMAL", "VEC3")?.ok_or("export the mesh with normals")?;
    let uv = get("TEXCOORD_0", "VEC2")?;
    let tangent = get("TANGENT", "VEC4")?;
    let skin = SkinVertex::read(get("JOINTS_0", "VEC4")?, get("WEIGHTS_0", "VEC4")?)?;
    let mut b = Batch { missing_uv: uv.is_none(), missing_tangent: tangent.is_none(), ..Batch::default() };
    if let Some(id) = p.material {
        let m = src.doc.materials.get(id).ok_or("missing material slot")?;
        if m.name.as_ref().is_some_and(|name| name.len() > 512) {
            return Err("glTF material name exceeds 512 bytes".into());
        }
        b.material = m.name.clone().unwrap_or_default();
        let surface = materials.get(id).ok_or("missing glTF surface")?;
        if surface.textured() && uv.is_none() {
            return Err("export TEXCOORD_0 for textured glTF materials".into());
        }
        if surface.normal_map.is_some() && tangent.is_none() {
            return Err("export tangents for glTF normal maps".into());
        }
        b.pbr = Some(surface.clone());
    }
    for i in 0..pos.count {
        b.positions.push(pos.xyz(i, 100.)?);
        let [x, y, z] = normal.xyz(i, 1.)?;
        let (t, w) = if let Some(t) = tangent {
            (t.xyz(i, 1.)?, t.float(i, 3)?)
        } else {
            let [a, b, c] = if z.abs() < 0.9 { [-y, x, 0.] } else { [0., -z, y] };
            let d = (a * a + b * b + c * c).sqrt().max(0.0001);
            ([a / d, b / d, c / d], 1.)
        };
        b.tangent_x.push(t);
        b.tangent_z.push([x, y, z, -w]);
        b.uvs.push(if let Some(uv) = uv { [uv.float(i, 0)?, uv.float(i, 1)?] } else { [0.; 2] });
    }
    let ix = src.data(p.indices, "SCALAR", indices)?;
    if ix.normalized {
        return Err("indices must be unnormalized unsigned integers".into());
    }
    for i in 0..ix.count {
        b.indices.push(ix.unsigned(i, 0)?);
    }
    Ok(Primitive { geometry: Arc::new(b), skin })
}

pub(super) fn read<'a>(
    bytes: &[u8],
    clips: BTreeSet<Option<&'a str>>,
    left: &mut usize,
) -> Result<Variants<'a>, String> {
    let (src, active) = Input::embedded_stage(bytes, 4)?;
    let doc = &src.doc;
    if !(1..=512).contains(&doc.nodes.len())
        || doc.meshes.len() > 256
        || doc.skins.len() > 64
        || doc.animations.len() > 256
    {
        return Err("use 1..512 nodes, at most 256 meshes, 64 skins and 256 animation clips".into());
    }
    // A named selector and the implicit first clip may be the very same animation.
    let mut requested = BTreeMap::new();
    for name in clips {
        requested.entry(clip::select(&src, name)?).or_insert_with(Vec::new).push(name);
    }
    let skins = animation::Skins::read(&src, left)?;
    let materials = super::material::glb(&src)?;
    let mut loaded = BTreeMap::new();
    let mut instances = Vec::new();
    let (mut vertices, mut indices) = (VERTICES, INDICES);
    for (id, n) in doc.nodes.iter().enumerate() {
        if !active[id] {
            continue;
        }
        let Some(index) = n.mesh else { continue };
        let m = doc.meshes.get(index).ok_or("missing mesh")?;
        for (k, prim) in m.primitives.iter().enumerate() {
            if instances.len() >= BATCHES {
                return Err("too many glTF parts".into());
            }
            let b = match loaded.entry((index, k)) {
                std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
                std::collections::btree_map::Entry::Vacant(e) => {
                    let part = batch(&src, prim, vertices, indices, &materials)?;
                    *left = left
                        .checked_sub(std::mem::size_of_val(part.skin.as_ref()))
                        .ok_or("scene GLB animation data exceeds 64 MiB")?;
                    e.insert(part)
                }
            };
            vertices = vertices.checked_sub(b.geometry.positions.len()).ok_or("too many vertices")?;
            indices = indices.checked_sub(b.geometry.indices.len()).ok_or("too many indices")?;
            instances.push((id, b.clone()));
        }
    }
    if instances.is_empty() {
        return Err("no mesh nodes in the selected glTF scene".into());
    }
    let count = requested.len();
    if instances.len() * count > BATCHES
        || (VERTICES - vertices) * count > VERTICES
        || (INDICES - indices) * count > INDICES
    {
        return Err("expanded GLB placements exceed the scene geometry limits".into());
    }
    let mut variants = Variants::new();
    for (index, names) in requested {
        let rig = animation::Rig::read(&src, index, &skins, left)?;
        let mut parts = Parts::with_capacity(instances.len());
        for (id, part) in &instances {
            let (matrix, anim) = rig.bind(*id, doc.nodes[*id].skin, &part.skin)?;
            parts.push((part.geometry.clone(), matrix, anim));
        }
        for &alias in &names[1..] {
            variants.insert(alias, parts.clone());
        }
        variants.insert(names[0], parts);
    }
    Ok(variants)
}

#[cfg(test)]
mod tests;
