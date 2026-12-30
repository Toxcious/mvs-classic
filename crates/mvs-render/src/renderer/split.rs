//! A spectator's split screen. Both views use the same poses, tick, particle player and scene targets.
//! Each view fills a little over half the width. The diagonal cut happens after FXAA, in the upscale pass.

use std::time::Instant;

use mvs_view::{Camera, FrameInput};

use super::{FrameTimes, Renderer, Texture};
use crate::Result;

/// One side of a spectator's split screen. The HUD uses the same cut and screen offset as the post pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Left,
    Right,
}

impl Panel {
    const WIDTH: f64 = 0.55;

    /// X of the dividing line at a given Y, in pixels.
    pub fn edge([w, h]: [f64; 2], y: f64) -> f64 {
        w * (Self::WIDTH + (1.0 - 2.0 * Self::WIDTH) * y / h.max(1.0))
    }

    /// A point projected with the original full-screen lens moves this many pixels sideways.
    pub fn offset(self, width: f64) -> f64 {
        let shift = (1.0 - Self::WIDTH) * width * 0.5;
        match self {
            Self::Left => -shift,
            Self::Right => shift,
        }
    }

    /// Top left, top right, bottom left and bottom right of the part drawn for this view.
    pub fn corners(self, size: [f64; 2]) -> [[f64; 2]; 4] {
        let [w, h] = size;
        let top = Self::edge(size, 0.0);
        let bottom = Self::edge(size, h);
        match self {
            Self::Left => [[0.0, 0.0], [top, 0.0], [0.0, h], [bottom, h]],
            Self::Right => [[top, 0.0], [w, 0.0], [bottom, h], [w, h]],
        }
    }

    /// Unit frame positions and matching UVs on the narrower source. Trim the sliver beyond the cut
    /// without stretching the image to the trapezoid.
    pub(crate) fn vertices(self) -> [([f32; 2], [f32; 2]); 4] {
        let left = match self {
            Self::Left => 0.0,
            Self::Right => 1.0 - Self::WIDTH,
        };
        self.corners([1.0, 1.0]).map(|[x, y]| ([x as f32, y as f32], [((x - left) / Self::WIDTH) as f32, y as f32]))
    }

    fn lens(camera: &Camera) -> Camera {
        let mut lens = camera.clone();
        for row in &mut lens.view_to_clip {
            row[0] /= Self::WIDTH;
        }
        lens
    }
}

impl Renderer {
    /// Draw both cameras over one match, leaving the full back buffer for a single HUD. The two
    /// cameras have full-screen projections, as for `draw`. Each view keeps its vertical field of view.
    pub fn draw_split(
        &mut self,
        f: &FrameInput,
        right: &Camera,
        mut vfx: Option<&mut mvs_vfx::Player>,
        out: &Texture,
    ) -> Result<FrameTimes> {
        let start = Instant::now();
        let [width, height] = self.output;
        self.fit_view([(f64::from(width) * Panel::WIDTH).ceil() as u32, height])?;
        let left = FrameInput { camera: &Panel::lens(f.camera), ..*f };
        let right = FrameInput { camera: &Panel::lens(right), ..*f };
        self.draw_stage(&left, vfx.as_deref_mut(), Some(out), start, Some(Panel::Left), false)?;
        let times = self.draw_stage(&right, vfx.as_deref_mut(), Some(out), start, Some(Panel::Right), false)?;
        // The next particle tick and any new emitters share the poser's primary eye and lens.
        if self.passes.particles
            && let Some(player) = vfx
        {
            super::particle_view(player, f.camera);
        }
        Ok(times)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cut_meets_and_keeps_screen_scale_on_both_sides() {
        let [left, right] = [Panel::Left, Panel::Right].map(Panel::vertices);
        assert_eq!(left[1].0, right[0].0);
        assert_eq!(left[3].0, right[2].0);
        for side in [Panel::Left, Panel::Right] {
            for ([x, y], [u, v]) in side.vertices() {
                assert_eq!(y, v);
                assert!((0.0..=1.0).contains(&u));
                let expected = 0.5 + side.offset(1.0) + (f64::from(u) - 0.5) * Panel::WIDTH;
                assert!((f64::from(x) - expected).abs() < 1e-6);
            }
        }
    }
}
