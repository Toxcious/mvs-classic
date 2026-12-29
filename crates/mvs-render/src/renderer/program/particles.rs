//! Continuous stage particles, sampled from the stage clock on every draw. Rewinding a replay,
//! selecting the stage in a menu and dropping frames all use the same positions and colours.
use super::Motion;
use crate::{
    Result,
    gpu::{
        BlendKey, BufDesc, BufKind, Buffer, DepthKey, Gpu, RasterKey, ShaderId, StateId, StateKey, StencilFace,
        StencilKey,
    },
    lighting::compile,
    renderer::Frame,
    shaders::EMITTERS,
};
use mvs_d3d::{Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP, Direct3D11::*};
use mvs_material::Frequency;
use mvs_stage::scene::particles::{Emitter, MAX_PARTICLES, Shape};
use mvs_view::Camera;

#[derive(Debug, PartialEq)]
struct Sprite {
    center_radius: [f32; 4],
    tint: [f32; 4],
    axis_shape: [f32; 4],
}

#[derive(Debug)]
pub(super) struct Batch {
    vs: ShaderId,
    ps: ShaderId,
    depth: StateId,
    blend: StateId,
    raster: StateId,
    constants: Buffer,
    sprites: Vec<Sprite>,
    rows: Vec<[u32; 4]>,
}

// PCG's 32-bit RXS-M-XS output permutation. Each birth starts a fresh sequence.
fn variation(state: &mut u32) -> f32 {
    *state = state.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    let x = ((*state >> ((*state >> 28) + 4)) ^ *state).wrapping_mul(277_803_737);
    ((x >> 22) ^ x) as f32 * (2. / 4_294_967_296.) - 1.
}

fn sample(camera: &Camera, e: &Emitter, origin: [f32; 3], index: u32, age: f32) -> Option<Sprite> {
    let mut random = index.wrapping_add(e.seed.wrapping_mul(0x9e37_79b9));
    let mut velocity = [0.; 3];
    let position = [0, 1, 2].map(|i| {
        let start = origin[i] + e.spread[i] * variation(&mut random);
        let speed = e.velocity[i] + e.jitter[i] * variation(&mut random);
        velocity[i] = speed + age * e.acceleration[i];
        let at = start + age * (speed + 0.5 * age * e.acceleration[i]);
        f64::from(at) - camera.origin[i]
    });
    let view = &camera.translated_world_to_view;
    let project = |p: [f64; 3], w: f64| {
        [0, 1, 2].map(|i| (p[0] * view[0][i] + p[1] * view[1][i] + p[2] * view[2][i] + w * view[3][i]) as f32)
    };
    let [x, y, z] = project(position, 1.);
    let t = age / e.lifetime;
    let radius = 0.5 * (e.size[0] + (e.size[1] - e.size[0]) * t);
    if z <= 0. || radius <= 0. {
        return None;
    }
    let [r, g, b, _] = e.color;
    let end = e.end_color.unwrap_or([r, g, b, 0.]);
    let mut tint = [0, 1, 2, 3].map(|i| e.color[i] + (end[i] - e.color[i]) * t);
    // Fade as the camera passes through a plume. Avoid covering the whole screen on close-ups.
    let fraction = radius * camera.view_to_clip[1][1].abs() as f32 / z;
    tint[3] *= (2. - 8. * fraction).clamp(0., 1.);
    if tint[3] <= 0. {
        return None;
    }
    let axis_shape = match e.shape {
        Shape::Glow => [0., 1., 0., 0.],
        Shape::Spark => {
            let (s, c) = (0.32 * variation(&mut random)).sin_cos();
            [s, c, 1., 0.]
        }
        Shape::Smoke => {
            let (s, c) = ((std::f32::consts::PI + 1.8 * t) * variation(&mut random)).sin_cos();
            [s, c, 2., 0.]
        }
        Shape::Streak => {
            let [vx, vy, vz] = project(velocity.map(f64::from), 0.);
            let (dx, dy) = (vx - x * vz / z, vy - y * vz / z);
            let len = (dx * dx + dy * dy).sqrt();
            if len > 0.001 { [dx / len, dy / len, 3., 0.] } else { [0., 1., 3., 0.] }
        }
    };
    Some(Sprite { center_radius: [x, y, z, radius], tint, axis_shape })
}

fn collect(sprites: &mut Vec<Sprite>, emitters: &[Emitter], motion: &Motion, camera: &Camera, time: f32) {
    sprites.clear();
    for e in emitters {
        let Some(state) = motion.get(&e.object, e.phase) else { continue };
        let origin = state.offset(e.at);
        // Include births before time zero, so a first preview already has a full plume.
        let clock = f64::from(time) * f64::from(e.rate);
        let latest = clock.floor();
        for n in 0..e.capacity() {
            let age = ((clock - latest + n as f64) / f64::from(e.rate)) as f32;
            let index = (latest as i64 as u32).wrapping_sub(n as u32);
            if age < e.lifetime
                && let Some(s) = sample(camera, e, origin, index, age)
            {
                sprites.push(s);
            }
        }
    }
    sprites.sort_by(|a, b| b.center_radius[2].total_cmp(&a.center_radius[2]));
}

impl Batch {
    pub(super) fn build(gpu: &Gpu) -> Result<Self> {
        let vs = gpu.host_shader(Frequency::Vertex, &compile(EMITTERS, "MainVS", "vs_5_0")?)?;
        let ps = gpu.host_shader(Frequency::Pixel, &compile(EMITTERS, "MainPS", "ps_5_0")?)?;
        let mut blend = BlendKey::OPAQUE;
        blend.targets[0].color_dst = D3D11_BLEND_INV_SRC_ALPHA.0 as u8;
        blend.targets[0].write_mask =
            (D3D11_COLOR_WRITE_ENABLE_RED.0 | D3D11_COLOR_WRITE_ENABLE_GREEN.0 | D3D11_COLOR_WRITE_ENABLE_BLUE.0) as u8;
        // Test the opaque stage depth. Even an emitter in front stays under fighters.
        let keep = StencilFace {
            func: D3D11_COMPARISON_EQUAL.0 as u8,
            fail: D3D11_STENCIL_OP_KEEP.0 as u8,
            depth_fail: D3D11_STENCIL_OP_KEEP.0 as u8,
            pass: D3D11_STENCIL_OP_KEEP.0 as u8,
        };
        let stencil = StencilKey { front: keep, back: keep, read_mask: crate::draw::FIGHTER_BIT, write_mask: 0 };
        let rows = 4 + 3 * MAX_PARTICLES;
        let constants =
            gpu.buffer(&BufDesc { kind: BufKind::Constant, size: (rows * 16) as u32, dynamic: true }, None)?;
        Ok(Self {
            vs,
            ps,
            depth: gpu.state(StateKey::Depth(DepthKey {
                depth_write: false,
                depth_func: D3D11_COMPARISON_GREATER_EQUAL.0 as u8,
                stencil: Some(stencil),
            })),
            blend: gpu.state(StateKey::Blend(blend)),
            raster: gpu.state(StateKey::Raster(RasterKey {
                fill: D3D11_FILL_SOLID.0 as u8,
                cull: D3D11_CULL_NONE.0 as u8,
                front_ccw: false,
                depth_bias: 0,
                slope_scaled_depth_bias: 0,
            })),
            constants,
            sprites: Vec::with_capacity(MAX_PARTICLES),
            rows: Vec::with_capacity(rows),
        })
    }

    pub(super) fn draw(&mut self, fr: &Frame, emitters: &[Emitter], motion: &Motion, time: f32) {
        let camera = fr.input.camera;
        collect(&mut self.sprites, emitters, motion, camera, time);
        if self.sprites.is_empty() {
            return;
        }
        let gpu = fr.gpu;
        self.rows.clear();
        self.rows.extend(camera.view_to_clip.map(|row| row.map(|v| (v as f32).to_bits())));
        for sprite in &self.sprites {
            self.rows.extend([sprite.center_radius, sprite.tint, sprite.axis_shape].map(|r| r.map(f32::to_bits)));
        }
        gpu.write_rows(&self.constants, &self.rows);
        let [w, h] = fr.targets.size;
        gpu.viewport([0, 0, w, h]);
        gpu.set_geometry_shader(None);
        gpu.set_states(self.blend, self.raster, self.depth, 0);
        gpu.set_shaders(self.vs, Some(self.ps));
        // SAFETY: the target, depth and buffer belong to the frame's device. The validated
        // live count bounds every instance's three rows. The strip takes no vertex buffer.
        unsafe {
            let ctx = &gpu.ctx;
            ctx.OMSetRenderTargets(
                Some(std::slice::from_ref(&fr.targets.scene_color.rtv)),
                fr.targets.depth.dsv.as_ref(),
            );
            ctx.IASetInputLayout(None);
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            ctx.VSSetConstantBuffers(0, Some(&[Some(self.constants.buf.clone())]));
            ctx.DrawInstanced(4, self.sprites.len() as u32, 0, 0);
            ctx.VSSetConstantBuffers(0, Some(&[None]));
            ctx.OMSetRenderTargets(None, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mvs_view::camera::{look_at, perspective};

    fn camera() -> Camera {
        let origin = [1000., 0., 0.];
        Camera {
            origin,
            translated_world_to_view: look_at(origin, [0.; 3]),
            view_to_clip: perspective(45., 16. / 9., 0.1, 200.),
        }
    }

    #[test]
    fn streaks_follow_velocity_and_interpolate_over_their_lifetime() {
        let emitter: Emitter = serde_json::from_str(
            r#"{"shape":"streak","at":[0,0,0],"rate":1,"lifetime":1,"size":[8,4],"color":[1,2,2,1],
                "endColor":[0,1,2,0],"velocity":[0,0,20],"acceleration":[0,0,-8]}"#,
        )
        .unwrap();
        let sprite = sample(&camera(), &emitter, emitter.at, 0, 0.5).unwrap();
        assert_eq!(sprite.center_radius, [0., 9., 1000., 3.]);
        assert_eq!(sprite.tint, [0.5, 1.5, 2., 0.5]);
        assert_eq!(sprite.axis_shape, [0., 1., 3., 0.]);
        assert!(sample(&camera(), &emitter, [1500., 0., 0.], 0, 0.).is_none());
    }

    #[test]
    fn seeking_restores_the_preview_including_births_before_zero() {
        let mut emitters: [Emitter; 1] = serde_json::from_str(
            r#"[{"shape":"smoke","at":[0,0,0],"rate":2.5,"lifetime":1,"size":[4,50],"color":[1,2,3,1],
                "spread":[32,80,40],"jitter":[5,8,2],"phase":0,"seed":92}]"#,
        )
        .unwrap();
        let mut motion = Motion::default();
        let camera = camera();
        let mut first = Vec::new();
        collect(&mut first, &emitters, &motion, &camera, 0.);
        assert_eq!(first.len(), 3);
        assert!(first.windows(2).all(|p| p[0].center_radius[2] >= p[1].center_radius[2]));
        let mut later = Vec::new();
        collect(&mut later, &emitters, &motion, &camera, 10.3);
        assert_eq!(later.len(), 2);
        motion.phase = 1;
        collect(&mut later, &emitters, &motion, &camera, 0.);
        assert!(later.is_empty());
        motion.phase = 0;
        collect(&mut later, &emitters, &motion, &camera, 0.);
        assert_eq!(first, later);
        emitters[0].seed += 1;
        collect(&mut later, &emitters, &motion, &camera, 0.);
        assert_ne!(first, later);
        emitters[0].object = Some("missing".into());
        collect(&mut later, &emitters, &motion, &camera, 0.);
        assert!(later.is_empty());
    }
}
