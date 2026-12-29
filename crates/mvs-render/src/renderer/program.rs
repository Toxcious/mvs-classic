//! Fixed stage shaders and their bounded per-scene data. Slots match SceneProgram in scene.hlsl.
mod particles;

use super::surfaces::Motion;
use crate::{
    Assets, Result,
    gpu::{BufDesc, BufKind, Buffer, Gpu},
    look::{Look, Placed},
    renderer::Frame,
};
use mvs_stage::scene::{Effects, Operation, Scene, ShapeKind};

const WINDOWS: usize = 17;
const OCCLUSION: usize = WINDOWS + 96;
const WATER: usize = OCCLUSION + 192;
const PROGRAM: usize = WATER + 16;
const VALUES: usize = PROGRAM + 24;
const ROWS: usize = VALUES + 24;

#[derive(Debug)]
pub(super) struct Program {
    layers: Option<Layers>,
    particles: Option<particles::Batch>,
}

impl Program {
    pub(super) fn build(
        gpu: &Gpu,
        assets: &Assets,
        scene: &Scene,
        files: &mvs_stage::package::Files,
    ) -> Result<Option<Self>> {
        let layers = Layers::build(gpu, assets, scene, files)?;
        let particles = if scene.particles.is_empty() { None } else { Some(particles::Batch::build(gpu)?) };
        Ok((layers.is_some() || particles.is_some()).then_some(Self { layers, particles }))
    }

    pub(super) fn draw(
        &mut self,
        fr: &Frame,
        scene: &Scene,
        motion: &Motion,
        time: f32,
        show_emitters: bool,
    ) -> Result<()> {
        if let Some(layers) = &mut self.layers {
            layers.draw(fr, scene, motion, time)?;
        }
        if show_emitters && let Some(particles) = &mut self.particles {
            particles.draw(fr, &scene.particles, motion, time);
        }
        Ok(())
    }
}

#[derive(Debug)]
struct Layers {
    look: Look,
    placed: Vec<Placed>,
    constants: Buffer,
    rows: Box<[[u32; 4]; ROWS]>,
}

fn rows(e: &Effects) -> Box<[[u32; 4]; ROWS]> {
    let mut r = Box::new([[0; 4]; ROWS]);
    r[0] = [e.sky.is_some(), e.stone, e.valley, e.lanterns.is_some()].map(u32::from);
    r[1] = [e.windows.len() as u32, e.falls.len() as u32, e.graph.len() as u32, u32::from(e.mist)];
    r[2] = [e.strength, e.sky.as_ref().map_or(0., |s| s.depth), u32::from(e.fireflies) as f32, 0.].map(f32::to_bits);
    if let Some(s) = &e.sky {
        for (i, [x, y, z]) in [s.tint, s.moon, s.horizon, s.zenith, s.twilight].into_iter().enumerate() {
            r[3 + i] = [x, y, z, 0.].map(f32::to_bits);
        }
    } else {
        r[4][2] = 1f32.to_bits();
    }
    let xyz = |[x, y, z]: [f32; 3]| [x, y, z, 0.].map(f32::to_bits);
    for (first, bounds) in [(8, e.deck), (10, e.occlusion_bounds), (13, e.facade)] {
        if let Some([lo, hi]) = bounds {
            r[first] = xyz(lo);
            r[first + 1] = xyz(hi);
        }
    }
    if e.facade.is_none() {
        r[13] = xyz([-1_000_000.; 3]);
        r[14] = xyz([1_000_000.; 3]);
    }
    r[12] = xyz(e.occlusion_grid.unwrap_or_default());
    r[15] = e.door.unwrap_or_default().map(f32::to_bits);
    r[16] = e.lanterns.unwrap_or_default().map(f32::to_bits);
    for (i, w) in e.windows.iter().enumerate() {
        r[WINDOWS + 3 * i] = w.center.map(f32::to_bits);
        r[WINDOWS + 3 * i + 1] = w.grid.map(f32::to_bits);
        r[WINDOWS + 3 * i + 2][0] = w.power.to_bits();
    }
    r[OCCLUSION..OCCLUSION + e.occlusion.len()].copy_from_slice(&e.occlusion);
    for (i, f) in e.falls.iter().enumerate() {
        let [x, y, z] = f.at;
        r[WATER + 2 * i] = [x, y, z, f.width].map(f32::to_bits);
        r[WATER + 2 * i + 1] = [f.height, f.seed, 0., 0.].map(f32::to_bits);
    }
    for (i, n) in e.graph.iter().enumerate() {
        r[PROGRAM + i][0] = match n.op {
            Operation::Object | Operation::Signal => Operation::Constant as u32,
            other => other as u32,
        };
        for (k, &arg) in n.inputs.iter().enumerate() {
            r[PROGRAM + i][k + 1] = arg.into();
        }
        r[VALUES + i] = n.value.map(f32::to_bits);
    }
    r
}

impl Layers {
    fn build(gpu: &Gpu, assets: &Assets, scene: &Scene, files: &mvs_stage::package::Files) -> Result<Option<Self>> {
        if scene.shapes.is_empty() && !scene.effects.enabled() {
            return Ok(None);
        }
        let mut look = Look::build(
            gpu,
            assets,
            crate::shaders::scene_file(),
            Some(crate::shaders::SCENE),
            std::path::Path::new("stage scene"),
        )?;
        look.under_fighters = true;
        if let Some(path) = &scene.effects.image {
            look.set_texture(0, std::sync::Arc::new(crate::assets::png_texture(gpu, &files[path], path)?));
        }
        let constants =
            gpu.buffer(&BufDesc { kind: BufKind::Constant, size: (ROWS * 16) as u32, dynamic: true }, None)?;
        let placed = scene
            .shapes
            .iter()
            .map(|s| Placed { shape: 0, center: s.center, u: s.u, v: s.v, params: vec![s.color] })
            .collect();
        Ok(Some(Self { look, placed, constants, rows: rows(&scene.effects) }))
    }

    fn draw(&mut self, fr: &Frame, scene: &Scene, motion: &Motion, time: f32) -> Result<()> {
        let mut count = 0;
        for s in &scene.shapes {
            let Some(state) = motion.get(&s.object, s.phase) else { continue };
            let [x, y, z] = s.center;
            let [dy, dz, ..] = state.vector();
            let place = &mut self.placed[count];
            place.shape = match s.kind {
                ShapeKind::Glow => 0,
                ShapeKind::Glass => 1,
            };
            place.center = [x, y + f64::from(dy), z + f64::from(dz)];
            place.u = s.u;
            place.v = s.v;
            place.params[0] = s.color;
            count += 1;
        }
        for (i, n) in scene.effects.graph.iter().enumerate() {
            let v = match n.op {
                Operation::Object => motion.get(&n.object, None).map_or([0.; 4], |s| s.vector()),
                Operation::Signal => [if n.signal.is_some_and(|id| motion.signals.contains(&id)) { 1. } else { 0. }; 4],
                _ => continue,
            };
            self.rows[VALUES + i] = v.map(f32::to_bits);
        }
        self.look.time = time;
        self.rows[2][3] = (motion.phase as f32).to_bits();
        fr.gpu.write_rows(&self.constants, &self.rows[..]);
        // SAFETY: this program's constant buffer belongs to this renderer's device. The
        // engine look uses b0, the private scene data uses b1 only for this draw.
        unsafe { fr.gpu.ctx.PSSetConstantBuffers(1, Some(&[Some(self.constants.buf.clone())])) };
        let result = self.look.draw_shapes_then_screens(fr, &self.placed[..count], scene.effects.enabled());
        // SAFETY: release the scene's binding even when drawing the look failed.
        unsafe { fr.gpu.ctx.PSSetConstantBuffers(1, Some(&[None])) };
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_scene_supplies_lighting_masks_and_independent_effect_inputs() {
        let e = &mvs_stage::package::included().scene.as_ref().unwrap().effects;
        let r = rows(e);
        assert_eq!(r[1], [22, 0, 0, 1]);
        assert_eq!(r[OCCLUSION], e.occlusion[0]);
        assert_eq!(r[4][2], e.sky.as_ref().unwrap().moon[2].to_bits());
        let mut custom: Scene = serde_json::from_str(
            r#"{"version":1,"effects":{"graph":[{"op":"sine","inputs":[2]},{"op":"multiply","inputs":[0,8]}]}}"#,
        )
        .unwrap();
        custom.check_and_index(&Default::default()).unwrap();
        let data = rows(&custom.effects);
        assert_eq!(data[PROGRAM + 1], [2, 0, 8, 0]);
        assert_eq!(data[0], [0; 4]);
    }
}
