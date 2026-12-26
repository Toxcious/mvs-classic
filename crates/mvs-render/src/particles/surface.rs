//! Unlit particle surfaces use existing vertex streams, the user's palette
//! and one of the host's built-in passes. Mods supply only numbers and images.

use super::{
    Arc, Assets, Binds, Blend, Buffer, DepthKey, Error, Frequency, Gpu, Pass, Result, SURFACE, Src, StateKey, Texture,
    VertexFactory, blend_key, constant, f4,
};
use crate::lighting::compile;
use mvs_d3d::Direct3D11::D3D11_COMPARISON_GREATER_EQUAL;
use mvs_vfx::player::Surface;

pub(super) struct Instance {
    pub(super) params: Buffer,
    pub(super) images: Vec<Arc<Texture>>,
    surface: Surface,
    pub(super) dirty: bool,
}

fn uniforms(surface: Surface) -> (&'static str, [[f32; 4]; 4]) {
    let scroll = |[u, v]: [f32; 2], [du, dv]: [f32; 2]| [u, v, du, dv];
    let blank = [0.; 4];
    match surface {
        Surface::Rgba { extent, offset, .. } => {
            ("RgbaPS", [scroll(extent.unwrap_or([0.; 2]), offset), blank, blank, blank])
        }
        Surface::Contact { speed: [u, v], falloff, intensity, depth } => {
            ("ContactPS", [[u, v, falloff, intensity], [depth, 0., 0., 0.], blank, blank])
        }
        Surface::Arc { frequency, speed, distortion, falloff, scale, shift, intensity, fade, base, strength } => (
            "ArcPS",
            [[frequency, speed, distortion, falloff], scroll(scale, shift), [intensity, fade, base, strength], blank],
        ),
        Surface::Spike { scale, base, strength } => ("SpikePS", [[scale, base, strength, 0.], blank, blank, blank]),
        Surface::Sweep { scale: [u, v], falloff, strength, depth } => {
            ("SweepPS", [[u, v, falloff, strength], [depth.unwrap_or(0.), 0., 0., 0.], blank, blank])
        }
        Surface::DoubleSweep { scale: [u, v], distortion, strength } => {
            ("DoubleSweepPS", [[u, v, distortion, strength], blank, blank, blank])
        }
        Surface::Tiles { columns, rows } => {
            ("TilesPS", [[f32::from(columns), f32::from(rows), 0., 0.], blank, blank, blank])
        }
        Surface::Shadow { scale, shift: [u, v], speed, distortion, intensity, strength, depth } => {
            ("ShadowPS", [scroll(scale, speed), [u, v, distortion, intensity], [strength, depth, 0., 0.], blank])
        }
        Surface::Flame { scale, speed, scale2, speed2, distortion, base, strength, depth, gain, local } => (
            "FlamePS",
            [
                scroll(scale, speed),
                scroll(scale2, speed2),
                [distortion, base, strength, depth],
                [f32::from(local), gain, 0., 0.],
            ],
        ),
        Surface::Fog { scale, speed, speed2: [u, v], depth, base, falloff, strength, distortion } => {
            ("FogPS", [scroll(scale, speed), [u, v, depth, base], [falloff, strength, distortion, 0.], blank])
        }
        Surface::Burst { scale, speed, speed2: [u, v], depth } => {
            ("BurstPS", [scroll(scale, speed), [u, v, depth, 0.], blank, blank])
        }
        Surface::Wispy { depth, distortion } => ("WispyPS", [[depth, distortion, 0., 0.], blank, blank, blank]),
        Surface::EdgeStreak { scale: [u, v], falloff, strength, offset, base } => {
            ("StreakPS", [[u, v, falloff, strength], [offset, base, 0., 0.], blank, blank])
        }
        Surface::MaskTint { base, green } => ("TintPS", [[base, f32::from(green), 0., 0.], blank, blank, blank]),
        Surface::EdgeFade { scale: [u, v], falloff, strength } => {
            ("EdgePS", [[u, v, falloff, strength], blank, blank, blank])
        }
        Surface::ScrollDissolve { scale, speed, intensity, falloff, fade, depth } => {
            ("ScrollPS", [scroll(scale, speed), [intensity, falloff, fade, depth], blank, blank])
        }
        Surface::SmokeDissolve { scale, speed, falloff, strength, depth, base, tint, green } => {
            let [r, g, b] = tint.unwrap_or([1.; 3]);
            (
                "SmokePS",
                [
                    scroll(scale, speed),
                    [falloff, strength, depth, base],
                    [r, g, b, f32::from(tint.is_some())],
                    [f32::from(green), 0., 0., 0.],
                ],
            )
        }
        Surface::MaskedTrail {
            noise_scale,
            noise_speed,
            noise_power,
            cloud_scale,
            cloud_speed,
            fade,
            bias,
            tint: [r, g, b],
            strength,
        } => (
            "TrailPS",
            [
                scroll(noise_scale, noise_speed),
                scroll(cloud_scale, cloud_speed),
                [noise_power, fade, bias, 0.],
                [r, g, b, strength],
            ],
        ),
    }
}

impl Instance {
    pub(super) fn new(gpu: &Gpu, assets: &Assets, surface: Surface, keys: &str) -> Result<Self> {
        let images = keys.split(',').map(|key| assets.texture(key)).collect::<Result<Vec<_>>>()?;
        // Creation may run on a loader thread. Only the draw thread writes the buffer.
        Ok(Self { params: constant(gpu, 9)?, images, surface, dirty: true })
    }

    pub(super) fn refresh(&mut self, gpu: &Gpu, assets: &Assets) {
        if !self.dirty {
            return;
        }
        let mut rows = [[1f32.to_bits(); 4]; 9];
        rows[..4].copy_from_slice(&uniforms(self.surface).1.map(f4));
        if let Some(colors) = assets.collection(mvs_view::skins::CENTRAL_PALETTE) {
            for (dst, src) in rows[4..].iter_mut().zip(colors) {
                *dst = src;
            }
        }
        gpu.write_rows(&self.params, &rows);
        self.dirty = false;
    }

    pub(super) fn two_sided(&self) -> bool {
        !matches!(self.surface, Surface::ScrollDissolve { .. } | Surface::SmokeDissolve { .. })
    }

    pub(super) fn pass(&self, gpu: &Gpu, vf: VertexFactory) -> Result<Pass> {
        let vertex = match vf {
            VertexFactory::Sprite if matches!(self.surface, Surface::Rgba { extent: Some(_), .. }) => "OverlayVS",
            VertexFactory::Sprite => "SpriteVS",
            VertexFactory::MeshParticle => "MeshVS",
            VertexFactory::BeamTrail => "StripVS",
            _ => {
                return Err(Error::Format {
                    what: "particle surface".into(),
                    why: "not a particle vertex factory".into(),
                });
            }
        };
        let pixel = uniforms(self.surface).0;
        let view = Src::View(u16::MAX);
        let mut vs_binds = Binds { cbs: vec![(0, view)], ..Default::default() };
        if vf == VertexFactory::Sprite {
            if vertex == "OverlayVS" {
                vs_binds.cbs.push((1, Src::Surface(0)));
            }
            vs_binds.cbs.push((2, Src::Factory));
        }
        let mut srvs: Vec<_> = (0..self.images.len() as u16).map(|i| (u32::from(i), Src::Surface(i))).collect();
        if matches!(
            self.surface,
            Surface::ScrollDissolve { .. }
                | Surface::Sweep { .. }
                | Surface::SmokeDissolve { .. }
                | Surface::Fog { .. }
                | Surface::Burst { .. }
                | Surface::Wispy { .. }
                | Surface::Shadow { .. }
                | Surface::Flame { .. }
                | Surface::Contact { .. }
        ) {
            srvs.push((7, Src::DistortionPass(super::DP_SCENE_DEPTH)));
        }
        Ok(Pass {
            vs: gpu.host_shader(Frequency::Vertex, &compile(SURFACE, vertex, "vs_5_0")?)?,
            ps: Some(gpu.host_shader(Frequency::Pixel, &compile(SURFACE, pixel, "ps_5_0")?)?),
            vs_binds,
            ps_binds: Binds { cbs: vec![(0, view), (1, Src::Surface(0))], srvs, samplers: vec![(0, Src::Surface(0))] },
            blend: gpu.state(StateKey::Blend(blend_key(Blend::Translucent))),
            depth: gpu.state(StateKey::Depth(DepthKey {
                depth_write: false,
                depth_func: if matches!(self.surface, Surface::Rgba { overlay: true, .. }) {
                    mvs_d3d::Direct3D11::D3D11_COMPARISON_ALWAYS.0 as u8
                } else {
                    D3D11_COMPARISON_GREATER_EQUAL.0 as u8
                },
                stencil: None,
            })),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn smoke_uses_independent_scroll_and_soft_depth() {
        let (entry, rows) = uniforms(Surface::SmokeDissolve {
            green: true,
            tint: Some([0.75, 0.125, 0.5]),
            scale: [2., 1.],
            speed: [0., -3.],
            falloff: 1.,
            strength: 5.,
            depth: 64.,
            base: 0.25,
        });
        assert_eq!(entry, "SmokePS");
        assert_eq!(rows[0], [2., 1., 0., -3.]);
        assert_eq!(rows[1], [1., 5., 64., 0.25]);
        assert_eq!(rows[2], [0.75, 0.125, 0.5, 1.]);
        assert_eq!(rows[3][0], 1.);
    }
}
