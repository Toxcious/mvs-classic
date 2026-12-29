//! Lab Tools' solid blocks, drawn with the tutorial wall mesh and the Training Room floor grid.

use crate::frame::{ActorPose, MaterialRef, MeshPose, WarmMesh};
use mvs_sim::sandbox::build::{Block, Kind};

mod models;
pub(super) use models::Models;

/// Rotate a UE Y/Z offset clockwise about the centre of a Lab piece.
/// Right is -Y, up is +Z. Mesh columns are f32, particle attachments f64.
pub fn build_turn<T: std::ops::Neg<Output = T>>(turns: u8, y: T, z: T) -> [T; 2] {
    match turns % 4 {
        0 => [y, z],
        1 => [-z, y],
        2 => [-y, -z],
        _ => [z, -y],
    }
}

const CUBE: &str = "/Game/Geometry/Meshes/1M_Cube.1M_Cube";
const GRID: &str = "/Game/Panda_Main/Maps/Test_Gym/Materials/DEV_Grid_02_MI.DEV_Grid_02_MI";

pub(super) fn warm() -> WarmMesh {
    WarmMesh { mesh: Some(CUBE.into()), materials: vec![Some(GRID.into())], ..Default::default() }
}

fn cube() -> MeshPose {
    MeshPose {
        mesh: CUBE.into(),
        materials: vec![MaterialRef { path: GRID.into(), ..Default::default() }],
        ..Default::default()
    }
}

impl ActorPose {
    /// A batch of Lab blocks shares one grid material and has no gameplay actor.
    pub fn is_build_batch(&self) -> bool {
        self.actor.is_none()
            && self.second.is_none()
            && self
                .meshes
                .first()
                .is_some_and(|m| &*m.mesh == CUBE && m.materials.first().is_some_and(|r| &*r.path == GRID))
    }
}

/// Keep all the blocks on one stage actor at the first pose slot so the
/// renderer can submit the visible cubes together.
pub(super) fn present(blocks: &[Block], hidden: Option<usize>, actors: &mut Vec<ActorPose>) {
    let cubes = blocks.iter().filter(|b| b.kind == Kind::Block).count();
    if cubes == 0 {
        actors.clear();
        return;
    }
    if actors.first().is_some_and(ActorPose::is_build_batch) {
        actors.truncate(1);
    } else {
        actors.clear();
        actors.push(ActorPose::default());
    }
    let meshes = &mut actors[0].meshes;
    meshes.resize_with(cubes, cube);
    let solids = blocks.iter().enumerate().filter(|(_, b)| b.kind == Kind::Block);
    for (m, (i, b)) in meshes.iter_mut().zip(solids) {
        // Hide the cube's one section without shifting the other material slots.
        m.shown.clear();
        if hidden == Some(i) {
            m.shown.push(false);
        }
        // 1M_Cube is centred with a half extent of 50 cm. Use the short
        // tutorial wall's depth, with its front face at the editor's UE X=0.
        // DEV_Grid_02_MI tiles in world space, independently of this scale.
        m.to_world = [1.5, 0., 0., -75., 0., b.w / 100., 0., -b.x, 0., 0., b.h / 100., b.y];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_only_hides_its_source_while_reusing_the_batch() {
        let wall = Block { kind: Kind::Block, turns: 0, x: 300., y: 200., w: 100., h: 400. };
        let mut actors = Vec::new();
        let blocks = vec![wall; 2048];
        for hidden in [Some(0), Some(1025), Some(2047), Some(usize::MAX), None] {
            present(&blocks, hidden, &mut actors);
            assert!(actors[0].is_build_batch());
            let meshes = &actors[0].meshes;
            assert_eq!(meshes.len(), blocks.len());
            for (i, m) in meshes.iter().enumerate() {
                assert_eq!(m.shown.first().copied().unwrap_or(true), hidden != Some(i));
            }
        }
    }

    #[test]
    fn paused_edits_update_the_front_face_and_release_removed_blocks() {
        let wall = Block { kind: Kind::Block, turns: 0, x: 300., y: 200., w: 100., h: 400. };
        let roof = Block { kind: Kind::Block, turns: 0, x: 0., y: 450., w: 700., h: 100. };
        let mut actors = vec![ActorPose::default()];
        present(&[wall, roof], None, &mut actors);
        let mesh = &actors[0].meshes[0];
        let m = mesh.to_world;
        assert_eq!(m[3] + m[0] * 50., 0.);
        assert_eq!([-m[7] - m[5] * 50., m[11] + m[10] * 50.], [250., 400.]);
        assert_eq!(mesh.materials[0].path.as_ref(), GRID);
        actors.push(ActorPose::default());
        present(&[roof], None, &mut actors);
        assert_eq!(actors.len(), 1);
        assert_eq!(actors[0].meshes.len(), 1);
        let m = actors[0].meshes[0].to_world;
        assert_eq!([-m[7] + m[5] * 50., m[11] - m[10] * 50.], [350., 400.]);
        present(&[], None, &mut actors);
        assert!(actors.is_empty());
    }
}
