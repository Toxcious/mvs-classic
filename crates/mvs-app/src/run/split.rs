//! The match's HUD anchors in the same view as each fighter, including both halves of a spectator split.

use mvs_ui::hud::{Anchor, split::Views};
use mvs_view::{Camera, HudPoint};

pub(super) struct Lens<'a> {
    views: Views<'a>,
    size: [u32; 2],
}

impl<'a> Lens<'a> {
    pub(super) fn new(main: &'a Camera, right: Option<&Camera>, size: [u32; 2]) -> Self {
        Self { views: Views::new(main, right, size), size }
    }

    pub(super) fn anchor(&self, slot: usize, p: &HudPoint, z: f64) -> Option<Anchor> {
        let camera = self.views.for_player(slot, [p.d, -p.x, p.y + p.mesh_z])?;
        Some(super::anchor(camera, self.size, p, z))
    }

    #[cfg(feature = "custom-fighters")]
    pub(super) fn panels(&self) -> impl Iterator<Item = (&Camera, Option<mvs_render::renderer::Panel>)> {
        self.views.panels()
    }
}
