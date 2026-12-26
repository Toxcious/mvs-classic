//! MVM1 builds its inverse bind matrices from joint rest poses. Check that the
//! source has the same bind and no outer node transform the conversion would lose.

use super::{BTreeMap, Input};
use crate::packages::rig::glb::input::Node;
use mvs_view::math::{self, IDENTITY};

#[cfg(test)]
mod tests;

fn identity(n: &Node) -> bool {
    let [x, y, z, w] = n.rotation.unwrap_or([0., 0., 0., 1.]);
    n.translation.unwrap_or_default() == [0.; 3]
        && n.scale.unwrap_or([1.; 3]) == [1.; 3]
        && [x, y, z, w.abs()] == [0., 0., 0., 1.]
        && n.matrix.as_ref().is_none_or(|m| {
            m.as_array().is_some_and(|a| a.len() == 16 && a.iter().zip(IDENTITY).all(|(v, x)| v.as_f64() == Some(x)))
        })
}

pub(super) fn parents(src: &Input<'_>, joints: &BTreeMap<usize, usize>) -> Result<Vec<i32>, String> {
    let nodes = &src.doc.nodes;
    let mut parent = vec![None; nodes.len()];
    let mut mesh = None;
    for (i, node) in nodes.iter().enumerate() {
        for &child in &node.children {
            let p = parent.get_mut(child).ok_or("missing child node")?;
            if p.replace(i).is_some() {
                return Err(format!("node {child} has more than one parent"));
            }
        }
        if node.mesh.is_some()
            && (mesh.replace(i).is_some() || node.mesh != Some(0) || node.skin != Some(0) || !identity(node))
        {
            return Err("bake mesh node transforms and assign skin 0 to a single mesh".into());
        }
    }
    let order = &src.doc.skins[0].joints;
    for mut id in [mesh.ok_or("missing mesh node")?, order[0]] {
        let mut left = nodes.len();
        while let Some(&p) = parent.get(id).ok_or("missing joint node")?.as_ref() {
            left = left.checked_sub(1).ok_or("cycle in GLB node hierarchy")?;
            if joints.contains_key(&p) || !identity(&nodes[p]) {
                return Err(format!("bake mesh and armature parent transforms (node {p})"));
            }
            id = p;
        }
    }
    let mut parents = vec![-1; order.len()];
    for (i, &id) in order.iter().enumerate().skip(1) {
        let p = parent
            .get(id)
            .ok_or("missing joint node")?
            .and_then(|p| joints.get(&p).copied())
            .ok_or_else(|| format!("joint node {id} needs a direct joint parent"))?;
        if p >= i {
            return Err("skin.joints must be ordered parent before child".into());
        }
        parents[i] = p as i32;
    }
    Ok(parents)
}

pub(super) fn check(src: &Input<'_>, parents: &[i32], pose: &[f32], names: &[String]) -> Result<(), String> {
    let bind = src.doc.skins[0].inverse_bind_matrices.map(|id| src.data(id, "MAT4", parents.len())).transpose()?;
    if bind.is_some_and(|m| m.count != parents.len()) {
        return Err("wrong inverse bind matrix count".into());
    }
    let mut world = Vec::with_capacity(parents.len());
    for (i, &parent) in parents.iter().enumerate() {
        // Same coordinates and parent order as MeshInfo::read.
        let a = |k: usize| f64::from(pose[i * 10 + k]);
        let local = math::compose([a(0), a(1), a(2)], [a(3), a(4), a(5), a(6)], [a(7), a(8), a(9)]);
        let rest = if parent < 0 { local } else { math::mul(&world[parent as usize], &local) };
        world.push(rest);
        // glTF defaults to identity when inverseBindMatrices is absent.
        let mut inv = IDENTITY;
        if let Some(data) = bind {
            for (k, x) in inv.iter_mut().enumerate() {
                *x = f64::from(data.float(i, k)?);
            }
        }
        let product = math::mul(&rest, &math::to_ue(&inv));
        // Allow float32 round-off up to 0.1 mm of translation.
        if [inv[3], inv[7], inv[11], inv[15]] != [0., 0., 0., 1.]
            || product
                .iter()
                .enumerate()
                .any(|(k, x)| !x.is_finite() || (x - IDENTITY[k]).abs() > if k >= 12 { 0.01 } else { 0.0001 })
        {
            return Err(format!("inverse bind matrix for {} differs from its rest pose", names[i]));
        }
    }
    Ok(())
}
