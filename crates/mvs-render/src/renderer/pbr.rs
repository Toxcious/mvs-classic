//! Creator-owned stage meshes. The host supplies a fixed base-pass shader so the stage can
//! provide material factors, images and joint transforms without a cooked material or code.
use super::Frame;
use crate::{
    Result,
    gpu::{BlendKey, BufDesc, BufKind, Buffer, Gpu, SamplerKey, ShaderId, StateId, StateKey},
    lighting,
};
use mvs_d3d::{Direct3D::D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST, Direct3D11::*, Dxgi::Common::DXGI_FORMAT_R32_UINT};
use mvs_material::Frequency;
use mvs_stage::scene::{
    Batch, Draw,
    glb::{Animation, SkinVertex, compose},
};
use std::{collections::BTreeMap, sync::Arc};

pub(crate) const SOURCE: &str = include_str!("pbr.hlsl");
const CHANNELS: u8 = 1;
const MAPS: usize = 6;
const ROWS: usize = 12;
const JOINTS: usize = 256;

#[derive(Debug)]
struct Geometry {
    vertices: Buffer,
    skin: Option<Buffer>,
    indices: Buffer,
    count: u32,
}

impl Geometry {
    fn upload(gpu: &Gpu, g: &Batch, skin: &[SkinVertex]) -> Result<Self> {
        let immutable =
            |data: &[u8], kind| gpu.buffer(&BufDesc { kind, size: data.len() as u32, dynamic: false }, Some(data));
        // One 48-byte Vertex per position, one optional 20-byte Influences record.
        let mut bytes = Vec::with_capacity(g.positions.len() * 48);
        for (i, p) in g.positions.iter().enumerate() {
            bytes.extend(
                p.iter().chain(&g.tangent_x[i]).chain(&g.tangent_z[i]).chain(&g.uvs[i]).flat_map(|x| x.to_le_bytes()),
            );
        }
        let vertices = immutable(&bytes, BufKind::Structured { stride: 48 })?;
        let influences = if skin.is_empty() {
            None
        } else {
            bytes.clear();
            for v in skin {
                bytes.extend(v.weights.iter().flat_map(|x| x.to_le_bytes()));
                bytes.extend_from_slice(&v.joints);
            }
            Some(immutable(&bytes, BufKind::Structured { stride: 20 })?)
        };
        bytes.clear();
        bytes.extend(g.indices.iter().flat_map(|i| i.to_le_bytes()));
        let indices = immutable(&bytes, BufKind::Index32)?;
        Ok(Self { vertices, skin: influences, indices, count: g.indices.len() as u32 })
    }
}

#[derive(Debug)]
struct Instance {
    node: usize,
    local: [f32; 12],
    animation: Option<Animation>,
    geometry: Arc<Geometry>,
    parameters: [[u32; 4]; 5],
    textures: [Option<ID3D11ShaderResourceView>; MAPS],
    raster: StateId,
}

#[derive(Debug)]
pub(super) struct Pass {
    instances: Vec<Instance>,
    vs: ShaderId,
    ps: ShaderId,
    depth: StateId,
    blend: StateId,
    sampler: StateId,
    constants: Buffer,
    joints: Option<Buffer>,
}

impl Pass {
    pub(super) fn upload(gpu: &Gpu, draws: &[Draw]) -> Result<Option<Self>> {
        let mut instances = Vec::new();
        let mut meshes = BTreeMap::new();
        let mut images = BTreeMap::new();
        for draw in draws {
            let Some(surface) = &draw.pbr else { continue };
            let skin = draw.animation.as_ref().map_or(&[][..], Animation::vertices);
            // All decoded draws live through upload. Meshes can share geometry but differ in their weights.
            let key = (Arc::as_ptr(&draw.geometry), skin.as_ptr());
            if let std::collections::btree_map::Entry::Vacant(e) = meshes.entry(key) {
                e.insert(Arc::new(Geometry::upload(gpu, &draw.geometry, skin)?));
            }
            let mut textures = [const { None }; MAPS];
            let mut maps = 0;
            for (slot, (data, srgb)) in [
                (&surface.base_color_map, true),
                (&surface.normal_map, false),
                (&surface.emission_map, true),
                (&surface.metallic_map, false),
                (&surface.roughness_map, false),
                (&surface.metallic_roughness_map, false),
            ]
            .into_iter()
            .enumerate()
            {
                let Some(bytes) = data else { continue };
                // A single PNG can supply both colour and linear data with different mip chains.
                let key = (bytes.as_ptr(), srgb);
                if let std::collections::btree_map::Entry::Vacant(e) = images.entry(key) {
                    e.insert(crate::assets::png_texture_as(gpu, bytes, &draw.material, srgb)?.srv);
                }
                textures[slot] = images[&key].clone();
                maps |= 1 << slot;
            }
            let [r, g, b] = surface.emission;
            let [u, v] = surface.uv_scale;
            let parameters = [
                surface.base_color.map(f32::to_bits),
                [r, g, b, surface.alpha_cutoff.unwrap_or(-1.)].map(f32::to_bits),
                [surface.metallic, surface.roughness, surface.normal_scale, 0.].map(f32::to_bits),
                [u, v, 0., 0.].map(f32::to_bits),
                [maps, u32::from(surface.unlit), u32::from(!skin.is_empty()), 0],
            ];
            instances.push(Instance {
                node: draw.node,
                local: draw.local,
                animation: draw.animation.clone(),
                geometry: meshes[&key].clone(),
                parameters,
                textures,
                raster: gpu.state(StateKey::Raster(crate::material::raster_key(surface.double_sided, false))),
            });
        }
        if instances.is_empty() {
            return Ok(None);
        }
        let constants = |rows: usize| {
            gpu.buffer(&BufDesc { kind: BufKind::Constant, size: (rows * 16) as u32, dynamic: true }, None)
        };
        let joints = instances.iter().any(|i| i.geometry.skin.is_some()).then(|| constants(JOINTS * 3)).transpose()?;
        Ok(Some(Self {
            instances,
            vs: gpu.host_shader(Frequency::Vertex, &lighting::compile(SOURCE, "MainVS", "vs_5_0")?)?,
            ps: gpu.host_shader(Frequency::Pixel, &lighting::compile(SOURCE, "MainPS", "ps_5_0")?)?,
            // Animated foreground props and passing lifts must leave fighters visible.
            depth: gpu.state(StateKey::Depth(crate::material::under_fighters_depth())),
            blend: gpu.state(StateKey::Blend(BlendKey::OPAQUE)),
            sampler: gpu
                .state(StateKey::Sampler(SamplerKey::of(D3D11_FILTER_MIN_MAG_MIP_LINEAR, D3D11_TEXTURE_ADDRESS_WRAP))),
            constants: constants(ROWS)?,
            joints,
        }))
    }

    /// The six opaque targets and depth are already bound. Return the lighting pass mask
    /// even if there are no other opaque meshes (e.g. a blank stage's selection picture).
    pub(super) fn draw(
        &self,
        frame: &Frame,
        time: f32,
        transforms: &[Option<[f32; 12]>],
        joints: &mut Vec<[f32; 12]>,
    ) -> u8 {
        let gpu = frame.gpu;
        let ctx = &gpu.ctx;
        let camera = frame.input.camera;
        let mut rows = [[0; 4]; ROWS];
        for (out, row) in rows.iter_mut().zip(lighting::translated_world_to_clip(camera)) {
            *out = row.map(|x| (x as f32).to_bits());
        }
        gpu.set_shaders(self.vs, Some(self.ps));
        // SAFETY: all buffers and the sampler belong to this device. The vertex shader
        // fetches structured vertices by SV_VertexID and needs no input layout.
        unsafe {
            ctx.IASetInputLayout(None);
            ctx.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            let buffers = [Some(self.constants.buf.clone()), self.joints.as_ref().map(|b| b.buf.clone())];
            ctx.VSSetConstantBuffers(0, Some(&buffers));
            ctx.PSSetConstantBuffers(0, Some(&buffers[..1]));
            ctx.PSSetSamplers(0, Some(&[Some(gpu.sampler(self.sampler))]));
        }
        let stencil = lighting::channel_stencil(CHANNELS) | crate::decal::RECEIVES_DECALS_BIT;
        let mut masks = 0;
        let mut previous_skin: Option<(usize, &Animation)> = None;
        for i in &self.instances {
            let Some(parent) = transforms[i.node] else { continue };
            let g = &i.geometry;
            let skin = i.animation.as_ref().filter(|a| a.is_skinned());
            // A skinned clip returns identity and puts its pose in the palette. Adjacent
            // material sections of that skin at this placement share the translated pose.
            let reuse = previous_skin.zip(skin).is_some_and(|((node, a), b)| node == i.node && a.same_skin(b));
            if !reuse {
                let local = i.animation.as_ref().map_or(i.local, |a| a.sample(time, joints));
                let mut world = compose(parent, local);
                for (k, origin) in camera.origin.into_iter().enumerate() {
                    world[4 * k + 3] -= origin as f32;
                }
                if !world.iter().all(|v| v.is_finite()) {
                    continue;
                }
                if skin.is_some() {
                    if !(1..=JOINTS).contains(&joints.len()) {
                        continue;
                    }
                    for j in &mut *joints {
                        *j = compose(world, *j);
                    }
                    // SAFETY: an affine transform consists of exactly three adjacent float4 rows.
                    let bytes = unsafe {
                        std::slice::from_raw_parts(joints.as_ptr().cast(), std::mem::size_of_val(&joints[..]))
                    };
                    gpu.write(self.joints.as_ref().expect("skin buffer"), bytes);
                }
                for (out, row) in rows[4..7].iter_mut().zip(world.as_chunks::<4>().0) {
                    *out = row.map(f32::to_bits);
                }
            }
            rows[7..].copy_from_slice(&i.parameters);
            gpu.write_rows(&self.constants, &rows);
            gpu.set_states(self.blend, i.raster, self.depth, u32::from(stencil));
            // SAFETY: the loader validates indices, influences and equal vertex stream lengths.
            // Draw the complete immutable index buffer with the resources uploaded for this instance.
            unsafe {
                ctx.IASetIndexBuffer(&g.indices.buf, DXGI_FORMAT_R32_UINT, 0);
                ctx.VSSetShaderResources(
                    0,
                    Some(&[g.vertices.srv.clone(), g.skin.as_ref().and_then(|b| b.srv.clone())]),
                );
                ctx.PSSetShaderResources(0, Some(&i.textures));
                ctx.DrawIndexed(g.count, 0, 0);
            }
            previous_skin = skin.map(|a| (i.node, a));
            masks = 1 << CHANNELS;
        }
        // SAFETY: release the mesh and texture bindings before other passes reuse their slots.
        unsafe {
            ctx.VSSetShaderResources(0, Some(&[None, None]));
            ctx.PSSetShaderResources(0, Some(&[const { None }; MAPS]));
        }
        masks
    }
}
