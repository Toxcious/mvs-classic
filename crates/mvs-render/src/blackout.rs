//! (the port's own) Blackout's picture: the look of `look/blackout.hlsl`, a pass over the whole scene drawn last of the
//! looks (`Renderer::draw_items`), so what is drawn before it (the decorations' bulbs, the weather, particles, the
//! other rules' looks) is dark too outside the pools, and the post chain's bloom has no light out there to spread.
//! The pools are `mvs_view::blackout`'s.

use std::path::Path;

use mvs_view::blackout::{Blackout as BlackoutAt, POOLS};

use crate::Result;
use crate::gpu::Gpu;
use crate::look::{Look, LookFile};

const SHADER: &str = include_str!("look/blackout.hlsl");
/// The look's shader file: its name and text.
const SHADER_FILE: (&str, &str) = ("blackout.hlsl", SHADER);

/// The dark's light left (0: pitch black), the pools' edge softness (a share of the radius each side of it) and
/// flicker (none): Params[0]'s first three.
const DARK: f32 = 0.0;
const SOFT: f32 = 0.35;
const FLICKER: f32 = 0.0;

/// The look's file as `Blackout::load` compiles it: Params[0] the dark, [1..4] the pools' places, [5..6] their radii.
pub(crate) fn look_file() -> LookFile {
    LookFile {
        params: vec![[DARK, SOFT, FLICKER, 0.0], [0.0; 4], [0.0; 4], [0.0; 4], [0.0; 4], [0.0; 4], [0.0; 4]],
        screen: vec!["Blackout".to_owned()],
        ..LookFile::default()
    }
}

/// The HLSL `Blackout::load` compiles (`shaders.rs` lists it for Linux).
pub(crate) fn look_source() -> String {
    crate::look::source(&look_file(), Some(SHADER_FILE))
}

/// Blackout's compiled look.
#[derive(Debug)]
pub struct Blackout {
    pub(crate) look: Look,
}

impl Blackout {
    pub fn load(gpu: &Gpu, assets: &crate::assets::Assets) -> Result<Blackout> {
        Ok(Blackout { look: Look::build(gpu, assets, look_file(), Some(SHADER_FILE), Path::new("blackout"))? })
    }

    /// Its parameters set to `at`: the fade, then each pool's place and radius (a row left 0: no pool).
    pub(crate) fn place(&mut self, at: &BlackoutAt) {
        let p = &mut self.look.file.params;
        p[0][3] = at.fade;
        for row in &mut p[1..7] {
            *row = [0.0; 4];
        }
        for (k, pool) in at.pools.iter().take(POOLS).enumerate() {
            p[1 + k / 2][(k % 2) * 2] = pool.y;
            p[1 + k / 2][(k % 2) * 2 + 1] = pool.z;
            p[5 + k / 4][k % 4] = pool.radius;
        }
    }
}
