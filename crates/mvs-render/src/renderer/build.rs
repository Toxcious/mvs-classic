//! Lab Tools' solid blocks. Only visible cubes consume rows in the frame's primitive buffer.

use super::{Owner, Renderer};
use crate::Result;
use crate::view::{MAX_PRIMITIVES, mul};
use mvs_view::{ActorPose, Camera, MeshPose};

/// Clip planes in translated world space, including the near plane (reversed Z).
fn planes(camera: &Camera) -> [[f64; 4]; 5] {
    let clip = mul(&camera.translated_world_to_view, &camera.view_to_clip);
    [(0, 1.), (0, -1.), (1, 1.), (1, -1.), (2, -1.)]
        .map(|(axis, sign)| [0, 1, 2, 3].map(|i| clip[i][3] + sign * clip[i][axis]))
}

/// The axis-aligned cube's furthest corner must reach each plane. A long
/// ceiling can still cover the whole screen with both ends outside it.
fn visible(planes: &[[f64; 4]; 5], origin: [f64; 3], pose: &MeshPose) -> bool {
    if pose.shown.first() == Some(&false) {
        return false;
    }
    let m = &pose.to_world;
    let [x, y, z] = [0, 1, 2].map(|k| f64::from(m[k * 4 + 3]) - origin[k]);
    let [w, h, d] = [0, 5, 10].map(|i| f64::from(m[i]) * 50.);
    planes.iter().all(|&[a, b, c, t]| a * x + b * y + c * z + t + a.abs() * w + b.abs() * h + c.abs() * d >= -0.01)
}

impl Renderer {
    /// Add blocks last. Custom stages can have blast zones large enough to
    /// exhaust the primitive ID stream even with the offscreen pieces removed.
    pub(super) fn add_build(&mut self, camera: &Camera, blocks: &[MeshPose], props: &[ActorPose]) -> Result<()> {
        let planes = planes(camera);
        // Keep native prop meshes together and leave room for the gameplay
        // actors, especially on custom stages with very large blast zones.
        let mut slot = 0;
        for prop in props {
            let Some([x, y, w, h]) = prop.build_bounds else { continue };
            // Include the depth offsets of the ship and the trap, and allow
            // the animated mesh to extend beyond its selectable rectangle.
            let [x, y, z] = [0., f64::from(-x), f64::from(y)];
            let [x, y, z] = [x - camera.origin[0], y - camera.origin[1], z - camera.origin[2]];
            let (width, height) = (f64::from(w) * 0.5 + 100., f64::from(h) * 0.5 + 100.);
            if planes.iter().any(|&[a, b, c, t]| {
                a * x + b * y + c * z + t + a.abs() * 500. + b.abs() * width + c.abs() * height < 0.
            }) {
                continue;
            }
            if self.primitives.0.len() + prop.meshes.len() > MAX_PRIMITIVES as usize {
                crate::fx::warn_once("Lab Tools: no primitive slots left for more visible props".into());
                break;
            }
            let first = self.list.opaque.len();
            for mesh in &prop.meshes {
                self.add_pose(Owner::BuildProp(slot), mesh, None, 1, !mesh.no_decals, None)?;
                slot += 1;
            }
            self.in_front_from(first);
        }
        for pose in blocks.iter().filter(|p| visible(&planes, camera.origin, p)) {
            if self.primitives.0.len() >= MAX_PRIMITIVES as usize {
                crate::fx::warn_once("Lab Tools: no primitive slots left for more visible blocks".into());
                break;
            }
            self.add_pose(Owner::Build, pose, None, 1, !pose.no_decals, None)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_culling_keeps_crossing_blocks_and_skips_hidden_or_offscreen_blocks() {
        let camera = Camera {
            origin: [1000., 50., 400.],
            translated_world_to_view: crate::view::identity(),
            view_to_clip: [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 0., 1.], [0., 0., 10., 0.]],
        };
        let planes = planes(&camera);
        let mut pose =
            MeshPose { to_world: [1., 0., 0., 1000., 0., 1., 0., 50., 0., 0., 1., 600.], ..Default::default() };
        let on_screen = |p: &MeshPose| visible(&planes, camera.origin, p);
        assert!(on_screen(&pose));
        pose.to_world[7] = 1000.;
        assert!(!on_screen(&pose));
        pose.to_world[5] = 30.;
        assert!(on_screen(&pose));
        pose.shown.push(false);
        assert!(!on_screen(&pose));
        pose.shown.clear();
        pose.to_world[11] = 300.;
        assert!(!on_screen(&pose));
    }
}
