//! (the port's own) How much sky a frame shows, for Sunny's and Sunset's looks: the share of 1024 spots over the
//! picture's top third that see the sky, counted once a frame by a compute pass into a 1x1 texture the looks read
//! (Tex0). The spots lie on a low-discrepancy (R2) set, no two in a row or a column, so scenery crossing them as the
//! camera moves turns them one at a time and the share changes in steps of about 0.004, too small to see.
//!
//! The same pass counts how much of the sun's disc is seen (the looks' `Seen`: 48 spots on a sunflower spiral round
//! it), the same for every pixel, into the texture's second texel.

use std::sync::Arc;

use mvs_d3d::Direct3D11::*;
use mvs_d3d::Dxgi::Common::DXGI_FORMAT_R32_FLOAT;

use crate::Result;
use crate::gpu::{BufDesc, BufKind, Buffer, Gpu, TexDesc, TexKind, TexViews, Texture, dx};
use crate::lighting::compile;
use crate::renderer::Frame;

/// The count's compute shader: one group of 256 threads, four spots each. A spot sees as much of the sky as the
/// look's `SkyAt` says: nothing in the G-buffer there, by the depth's ramp up to the stage's sky depth. A quarter of
/// the spots seeing the sky is a whole share. The first 48 threads also read one spot of the sun's each, summed in
/// order by the first.
pub(crate) const SOURCE: &str = r"
cbuffer Share : register(b0) {
    // Width and height of the scene targets; the device-Z-to-depth terms (the looks' TimeDepth.yz); the stage's sky
    // depth (cm) and the indoor flag (the looks' Params[3].xz).
    float4 Screen;
    float4 Depth;
    float4 Sky;
    // The sun's place (uv) and the spiral's radius (`weather_sun.hlsl` Seen's `r`).
    float4 Sun;
};
Texture2D SceneNormalTex : register(t0);
Texture2D<float> SceneDepthTex : register(t1);
RWTexture2D<float> Share : register(u0);
groupshared uint Seen;
groupshared float SunSpot[48];
static const uint SPOTS = 4;
// The look's SkyAt at uv.
float SkyAt(float2 uv) {
    int2 px = clamp(int2(uv * Screen.xy), int2(0, 0), int2(Screen.xy) - 1);
    float3 raw = SceneNormalTex.Load(int3(px, 0)).rgb;
    if (Sky.y >= 0.5 || dot(raw, raw) >= 1e-4) return 0;
    float z = SceneDepthTex.Load(int3(px, 0));
    float d = z <= 0 ? 1e9 : Depth.z / (z - Depth.y);
    return saturate((d - (Sky.x - 4000)) / 4000);
}
[numthreads(256, 1, 1)]
void Main(uint i : SV_GroupIndex) {
    if (i == 0) Seen = 0;
    GroupMemoryBarrierWithGroupSync();
    uint n = 0;
    if (Sky.y < 0.5) {
        [unroll] for (uint k = 0; k < SPOTS; k++) {
            float2 p = frac(float(i * SPOTS + k + 1) * float2(0.7548776662, 0.5698402910) + 0.5);
            int2 px = clamp(int2(p * float2(1, 0.3) * Screen.xy), int2(0, 0), int2(Screen.xy) - 1);
            float3 raw = SceneNormalTex.Load(int3(px, 0)).rgb;
            float z = SceneDepthTex.Load(int3(px, 0));
            float d = z <= 0 ? 1e9 : Depth.z / (z - Depth.y);
            // (the looks' ramp up to the sky depth, in 64ths: `weather_sun.hlsl` SkyAt, SKY_RAMP 4000 cm)
            n += dot(raw, raw) < 1e-4 ? uint(saturate((d - (Sky.x - 4000)) / 4000) * 64 + 0.5) : 0;
        }
    }
    InterlockedAdd(Seen, n);
    if (i < 48) {
        float f = (i + 0.5) / 48;
        float a = i * 2.39996;
        float w = 1.2 - f;
        float aspect = Screen.x / Screen.y;
        SunSpot[i] = SkyAt(Sun.xy + float2(cos(a), sin(a)) * sqrt(f) * Sun.z * 1.5 * float2(1 / aspect, 1)) * w;
    }
    GroupMemoryBarrierWithGroupSync();
    if (i == 0) {
        Share[uint2(0, 0)] = saturate(Seen / (256.0 * SPOTS * 0.25 * 64));
        float vis = 0, wsum = 0;
        for (uint k = 0; k < 48; k++) {
            vis += SunSpot[k];
            wsum += 1.2 - (k + 0.5) / 48;
        }
        Share[uint2(1, 0)] = smoothstep(0, 1, vis / wsum);
    }
}";

/// The count's shader, its parameters and the 1x1 texture it writes.
#[derive(Debug)]
pub(crate) struct SkyShare {
    shader: ID3D11ComputeShader,
    params: Buffer,
    /// R32F, 2x1: the share (0..1) and how much of the sun is seen (0..1); the looks bind it as Tex0.
    pub texture: Arc<Texture>,
}

impl SkyShare {
    pub fn new(gpu: &Gpu) -> Result<SkyShare> {
        let code = compile(SOURCE, "Main", "cs_5_0")?;
        let mut s = None;
        // SAFETY: DXBC compiled above by d3dcompiler, created on this device.
        unsafe {
            gpu.dev.CreateComputeShader(&code, None, Some(&mut s)).map_err(dx("CreateComputeShader sky share"))?;
        }
        let texture = gpu.texture(
            &TexDesc {
                kind: TexKind::D2,
                size: [2, 1, 1],
                mips: 1,
                format: DXGI_FORMAT_R32_FLOAT,
                views: TexViews { srv: true, uav: true, ..Default::default() },
            },
            &[],
        )?;
        Ok(SkyShare {
            shader: s.expect("CreateComputeShader"),
            params: gpu.buffer(&BufDesc { kind: BufKind::Constant, size: 64, dynamic: true }, None)?,
            texture: Arc::new(texture),
        })
    }

    /// Counts the frame's share of sky for a stage whose sky starts at `sky` cm (`indoor`: none), and how much of
    /// the sun at `sun` (uv, the spiral's radius) is seen.
    pub fn count(&self, fr: &Frame, sky: f32, indoor: bool, sun: [f32; 3]) {
        let gpu = fr.gpu;
        let t = fr.targets;
        let [w, h] = t.size.map(|v| v as f32);
        let p = &fr.input.camera.view_to_clip;
        let rows = [
            [w, h, 0.0, 0.0],
            [0.0, p[2][2] as f32, p[3][2] as f32, 0.0],
            [sky, f32::from(indoor), 0.0, 0.0],
            [sun[0], sun[1], sun[2], 0.0],
        ];
        gpu.write_rows(&self.params, &rows.map(|r| r.map(f32::to_bits)));
        let none_srv: [Option<ID3D11ShaderResourceView>; 2] = [None, None];
        let none_uav: [Option<ID3D11UnorderedAccessView>; 1] = [None];
        let ctx = &gpu.ctx;
        // SAFETY: the shader, views and buffer are this device's; the targets are unbound from the output first (the
        // depth is read), and the UAV and the views are unbound after.
        unsafe {
            ctx.OMSetRenderTargets(None, None);
            ctx.CSSetShader(&self.shader, None);
            ctx.CSSetConstantBuffers(0, Some(&[Some(self.params.buf.clone())]));
            ctx.CSSetShaderResources(0, Some(&[t.gbuffer[0].srv.clone(), t.depth.srv.clone()]));
            ctx.CSSetUnorderedAccessViews(0, 1, Some([self.texture.uav.clone()].as_ptr()), None);
            ctx.Dispatch(1, 1, 1);
            ctx.CSSetUnorderedAccessViews(0, 1, Some(none_uav.as_ptr()), None);
            ctx.CSSetShaderResources(0, Some(&none_srv));
            ctx.CSSetShader(None, None);
        }
    }
}
