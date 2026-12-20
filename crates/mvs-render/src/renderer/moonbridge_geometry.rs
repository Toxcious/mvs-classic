//! The port's procedural Moonbridge masonry and terrain, packed by tools/looks/moonbridge/pack.py.
//! Only the material paths refer to the player's import. Preserve the author's vertex order and f32 values.
use crate::cmesh::{CMeshGeometry, ComponentMeshes, OwnGeometry};
use crate::{Error, Result};

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Batch {
    material: String,
    positions: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    indices: Vec<u32>,
    tangent_x: Vec<[f32; 3]>,
    tangent_z: Vec<[f32; 4]>,
}

fn invalid(why: impl ToString) -> Error {
    Error::Format { what: "Moonbridge geometry".to_owned(), why: why.to_string() }
}

pub(super) fn read() -> Result<ComponentMeshes> {
    let bytes = zstd::bulk::decompress(include_bytes!("moonbridge.json.zst"), 4 * 1024 * 1024).map_err(invalid)?;
    let batches: Vec<Batch> = serde_json::from_slice(&bytes).map_err(invalid)?;
    let mut meshes = ComponentMeshes::default();
    for Batch { material, positions, uvs, indices, tangent_x, tangent_z } in batches {
        let n = positions.len();
        if n == 0
            || uvs.len() != n
            || tangent_x.len() != n
            || tangent_z.len() != n
            || indices.is_empty()
            || !indices.len().is_multiple_of(3)
            || indices.iter().any(|&i| i as usize >= n)
        {
            return Err(invalid(format!("invalid streams for {material}")));
        }
        let g = OwnGeometry { positions, uvs, indices, tangent_x, tangent_z, colors: Vec::new() };
        meshes.add_material(&material, &[], CMeshGeometry::Own(g));
    }
    Ok(meshes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_eight_batches_have_complete_streams_and_distinct_imported_materials() {
        let meshes = read().expect("the packed geometry");
        let mut materials = Vec::new();
        let mut vertices = 0;
        let mut triangles = 0;
        for (_, m) in meshes.iter() {
            assert!(m.material.starts_with("/Game/"));
            assert!(!materials.contains(&m.material));
            materials.push(m.material.clone());
            let CMeshGeometry::Own(g) = &m.geometry else { panic!("expected procedural geometry") };
            vertices += g.positions.len();
            triangles += g.indices.len() / 3;
        }
        assert_eq!((materials.len(), vertices, triangles), (8, 38452, 17830));
    }
}
