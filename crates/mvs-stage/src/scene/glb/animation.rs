//! Stage node hierarchy and joint palettes. A GLB shares one evaluated pose across its
//! primitives. Playback seeks from absolute stage time, including during replay and rollback.
use super::{IDENTITY, Input, clip, compose, input};
use crate::scene::{positive, valid};
use std::sync::{Arc, Mutex};

type Matrix = [f32; 12];

#[derive(Debug, Clone, Copy)]
pub struct SkinVertex {
    pub joints: [u8; 4],
    pub weights: [f32; 4],
}

impl SkinVertex {
    pub(super) fn read(
        joints: Option<input::Data<'_>>,
        weights: Option<input::Data<'_>>,
    ) -> Result<Arc<[Self]>, String> {
        let (joints, weights) = match (joints, weights) {
            (None, None) => return Ok(Arc::default()),
            (Some(j), Some(w)) if !j.normalized && matches!(j.component, 5121 | 5123) => (j, w),
            _ => return Err("export unsigned byte or short JOINTS_0 and matching WEIGHTS_0".into()),
        };
        let mut vertices = Vec::with_capacity(joints.count);
        for i in 0..joints.count {
            let mut v = Self { joints: [0; 4], weights: [0.; 4] };
            for k in 0..4 {
                v.joints[k] = u8::try_from(joints.unsigned(i, k)?).map_err(|_| "joint index exceeds 255")?;
                v.weights[k] = weights.float(i, k)?;
            }
            let sum = v.weights.into_iter().sum::<f32>();
            if (sum - 1.).abs() > 0.01 || v.weights.iter().any(|&w| !(0.0..=1.0).contains(&w)) {
                return Err("skin weights must be nonnegative and total one per vertex".into());
            }
            v.weights = v.weights.map(|w| w / sum);
            vertices.push(v);
        }
        Ok(vertices.into())
    }
}

// Mirrored transforms reverse winding and flip the normal basis used by the
// lighting pass. Bake reflections into the mesh before exporting.
fn valid_matrix(m: Matrix) -> bool {
    let [a, b, c, _, d, e, f, _, g, h, i, _] = m;
    valid(m) && a * (e * i - f * h) + b * (f * g - d * i) + c * (d * h - e * g) > 0.
}

/// glTF columns, Y up, metres to renderer rows, Z up, centimetres.
/// Swap Y and Z on both sides, since the mesh vertices use the same basis.
fn affine(m: [f32; 16]) -> Result<Matrix, String> {
    let out = [m[0], m[8], m[4], m[12] * 100., m[2], m[10], m[6], m[14] * 100., m[1], m[9], m[5], m[13] * 100.];
    if [m[3], m[7], m[11], m[15]] != [0., 0., 0., 1.] || !valid_matrix(out) {
        return Err("expected a bounded affine glTF transform with positive scale".into());
    }
    Ok(out)
}

#[derive(Debug, Clone, Copy)]
struct Transform {
    t: [f32; 3],
    q: [f32; 4],
    scale: [f32; 3],
}

impl Transform {
    fn matrix(self) -> Matrix {
        let [x, y, z, w] = self.q;
        let [tx, ty, tz] = self.t.map(|v| v * 100.);
        let [a, b, c] = self.scale;
        [
            a * (1. - 2. * (y * y + z * z)),
            c * 2. * (x * z + y * w),
            b * 2. * (x * y - z * w),
            tx,
            a * 2. * (x * z - y * w),
            c * (1. - 2. * (x * x + y * y)),
            b * 2. * (y * z + x * w),
            tz,
            a * 2. * (x * y + z * w),
            c * 2. * (y * z - x * w),
            b * (1. - 2. * (x * x + z * z)),
            ty,
        ]
    }
}

#[derive(Debug)]
struct Node {
    parent: Option<usize>,
    rest: Matrix,
    world: Matrix,
    transform: Transform,
    channels: clip::Channels,
    animated: bool,
}

impl Node {
    fn read(node: &input::Node, parent: Option<usize>, channels: clip::Channels) -> Result<Self, String> {
        let transform = Transform {
            t: node.translation.unwrap_or_default(),
            q: node.rotation.unwrap_or([0., 0., 0., 1.]),
            scale: node.scale.unwrap_or([1.; 3]),
        };
        if !clip::unit(transform.q) || !transform.scale.into_iter().all(positive) {
            return Err("invalid prop scale or quaternion".into());
        }
        let rest = if let Some(matrix) = &node.matrix {
            if node.translation.is_some() || node.rotation.is_some() || node.scale.is_some() {
                return Err("a node must use either a matrix or separate transforms".into());
            }
            affine(serde::Deserialize::deserialize(matrix).map_err(|_| "invalid glTF node matrix")?)?
        } else {
            transform.matrix()
        };
        let animated = channels.translation.is_some() || channels.rotation.is_some() || channels.scale.is_some();
        Ok(Self { parent, rest, world: rest, transform, channels, animated })
    }

    fn local(&self, time: f32) -> Matrix {
        let mut trs = self.transform;
        let c = &self.channels;
        if c.translation.is_none() && c.rotation.is_none() && c.scale.is_none() {
            return self.rest;
        }
        if let Some(track) = &c.translation {
            trs.t = track.xyz(time);
        }
        if let Some(track) = &c.rotation {
            trs.q = track.sample(time);
        }
        if let Some(track) = &c.scale {
            let scale = track.xyz(time);
            // Hermite tangents can push a valid scale through zero between keys.
            if scale.into_iter().all(positive) {
                trs.scale = scale;
            }
        }
        trs.matrix()
    }
}

#[derive(Debug)]
struct Joint {
    node: usize,
    inverse_bind: Matrix,
}

#[derive(Debug)]
pub(super) struct Skins(Arc<[Vec<Joint>]>);

impl Skins {
    pub(super) fn read(src: &Input<'_>, bytes: &mut usize) -> Result<Self, String> {
        let doc = &src.doc;
        let count = doc.nodes.len();
        let mut skins = Vec::with_capacity(doc.skins.len());
        for skin in &doc.skins {
            let n = skin.joints.len();
            if !(1..=256).contains(&n) {
                return Err("use 1..256 joints per glTF skin".into());
            }
            *bytes = bytes.checked_sub(n * size_of::<Joint>()).ok_or("scene GLB animation data exceeds 64 MiB")?;
            let matrices = skin.inverse_bind_matrices.map(|id| src.data(id, "MAT4", n)).transpose()?;
            if matrices.is_some_and(|m| m.count != n || m.component != 5126) {
                return Err("expected one float inverse bind matrix per joint".into());
            }
            let mut seen = vec![false; count];
            let mut joints = Vec::with_capacity(n);
            for (i, &node) in skin.joints.iter().enumerate() {
                if node >= count || seen[node] {
                    return Err("missing or duplicate skin joint".into());
                }
                seen[node] = true;
                let inverse_bind = if let Some(data) = matrices {
                    let mut m = [0.; 16];
                    for (k, v) in m.iter_mut().enumerate() {
                        *v = data.float(i, k)?;
                    }
                    affine(m)?
                } else {
                    IDENTITY
                };
                joints.push(Joint { node, inverse_bind });
            }
            skins.push(joints);
        }
        Ok(Self(skins.into()))
    }
}

#[derive(Debug)]
struct Pose {
    time: Option<f32>,
    world: Vec<Matrix>,
}

#[derive(Debug)]
pub(super) struct Rig {
    nodes: Vec<Node>,
    order: Vec<usize>,
    skins: Arc<[Vec<Joint>]>,
    duration: f32,
    pose: Mutex<Pose>,
}

impl Rig {
    pub(super) fn read(
        src: &Input<'_>,
        animation: Option<usize>,
        skins: &Skins,
        bytes: &mut usize,
    ) -> Result<Arc<Self>, String> {
        let doc = &src.doc;
        let count = doc.nodes.len();
        *bytes = bytes
            .checked_sub(count * (size_of::<Node>() + size_of::<usize>() + size_of::<Matrix>()))
            .ok_or("scene GLB animation data exceeds 64 MiB")?;
        let mut parents = vec![None; count];
        for (i, node) in doc.nodes.iter().enumerate() {
            if node.skin.is_some() && node.mesh.is_none() {
                return Err("a skin must be on a mesh node".into());
            }
            for &j in &node.children {
                if parents.get_mut(j).ok_or("missing child node")?.replace(i).is_some() {
                    return Err("node has two parents".into());
                }
            }
        }
        let (channels, duration) = clip::read(src, animation, bytes)?;
        let mut nodes: Vec<_> = doc
            .nodes
            .iter()
            .zip(parents)
            .zip(channels)
            .map(|((node, parent), tracks)| Node::read(node, parent, tracks))
            .collect::<Result<_, _>>()?;
        // Schedule parents first, even when a child is earlier in the file.
        let mut order = Vec::with_capacity(count);
        for (id, node) in nodes.iter().enumerate() {
            let mut parent = node.parent;
            let mut depth = 0;
            while let Some(p) = parent {
                depth += 1;
                if depth >= 64 {
                    return Err("cyclic or deep glTF node hierarchy".into());
                }
                parent = nodes[p].parent;
            }
            order.push((depth, id));
        }
        order.sort_unstable();
        let mut animated = Vec::new();
        for (_, id) in order {
            if let Some(p) = nodes[id].parent {
                nodes[id].world = compose(nodes[p].world, nodes[id].rest);
                let inherits = nodes[p].animated;
                nodes[id].animated |= inherits;
            }
            if !valid_matrix(nodes[id].world) {
                return Err("out-of-range glTF transform".into());
            }
            if nodes[id].animated {
                animated.push(id);
            }
        }
        for joint in skins.0.iter().flatten() {
            if !valid_matrix(compose(nodes[joint.node].world, joint.inverse_bind)) {
                return Err("out-of-range glTF joint transform".into());
            }
        }
        let pose = Mutex::new(Pose { time: None, world: nodes.iter().map(|n| n.world).collect() });
        Ok(Arc::new(Self { nodes, order: animated, skins: skins.0.clone(), duration, pose }))
    }

    pub(super) fn bind(
        self: &Arc<Self>,
        node: usize,
        skin: Option<usize>,
        vertices: &Arc<[SkinVertex]>,
    ) -> Result<(Matrix, Option<Animation>), String> {
        let local = if let Some(id) = skin {
            let joints = self.skins.get(id).ok_or("missing glTF skin")?;
            if vertices.is_empty() || vertices.iter().any(|v| v.joints.iter().any(|&j| j as usize >= joints.len())) {
                return Err("skin requires JOINTS_0 and WEIGHTS_0 with valid joint indices".into());
            }
            // glTF skinning uses joint world matrices. The mesh node contributes
            // no extra transform, even if it's a child of the skeleton root.
            IDENTITY
        } else {
            if !vertices.is_empty() {
                return Err("skin attributes on a mesh node without a skin".into());
            }
            let n = &self.nodes[node];
            if !n.animated {
                return Ok((n.world, None));
            }
            n.world
        };
        Ok((local, Some(Animation { rig: self.clone(), node, skin, vertices: vertices.clone() })))
    }

    fn update(&self, pose: &mut Pose, seconds: f32) {
        let t = if self.duration > 0. && seconds.is_finite() { seconds.rem_euclid(self.duration) } else { 0. };
        if pose.time == Some(t) {
            return;
        }
        for &id in &self.order {
            let node = &self.nodes[id];
            let local = node.local(t);
            let world = node.parent.map_or(local, |p| compose(pose.world[p], local));
            // Spline overshoot and compounded scales can exceed the stage bounds.
            pose.world[id] = if valid_matrix(world) { world } else { node.world };
        }
        pose.time = Some(t);
    }
}

#[derive(Debug, Clone)]
pub struct Animation {
    rig: Arc<Rig>,
    node: usize,
    skin: Option<usize>,
    vertices: Arc<[SkinVertex]>,
}

impl Animation {
    pub fn is_skinned(&self) -> bool {
        self.skin.is_some()
    }

    /// A shared palette is valid at the same time and under the same placement.
    pub fn same_skin(&self, other: &Self) -> bool {
        self.skin.is_some() && self.skin == other.skin && Arc::ptr_eq(&self.rig, &other.rig)
    }

    pub fn vertices(&self) -> &[SkinVertex] {
        &self.vertices
    }

    /// Replaces the draw's local matrix. A rigid primitive returns its animated node,
    /// while a skinned one writes a model-space palette for its four vertex influences.
    pub fn sample(&self, seconds: f32, joints: &mut Vec<Matrix>) -> Matrix {
        joints.clear();
        let rig = &self.rig;
        let mut pose = rig.pose.lock().unwrap_or_else(|e| e.into_inner());
        rig.update(&mut pose, seconds);
        let Some(id) = self.skin else {
            return pose.world[self.node];
        };
        joints.extend(rig.skins[id].iter().map(|joint| {
            let world = compose(pose.world[joint.node], joint.inverse_bind);
            if valid_matrix(world) { world } else { compose(rig.nodes[joint.node].world, joint.inverse_bind) }
        }));
        IDENTITY
    }
}
