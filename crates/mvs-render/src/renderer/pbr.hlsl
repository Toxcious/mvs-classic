// Creator meshes in the opaque base pass. Only the data is supplied by the stage.
// The host's lighting, decals, fog and transparency use the resulting G-buffer and depth.
cbuffer Draw : register(b0)
{
    row_major float4x4 ToClip;    // Translated world -> clip, row vectors.
    row_major float3x4 ToWorld;   // Mesh -> translated world, column vectors.
    float4 Base;
    float4 EmissionCutoff;
    float4 Factors;              // Metallic, roughness, normal scale, unused.
    float4 Tiling;
    uint4 Flags;                 // Texture flags, unlit, skinned, unused.
};

cbuffer Skin : register(b1)
{
    row_major float3x4 Joints[256];
};

struct Vertex
{
    float3 Position;
    float3 Tangent;
    float4 Normal; // w is the sign of the bitangent.
    float2 UV;
};

struct Influences
{
    float4 Weights;
    uint Indices;
};

StructuredBuffer<Vertex> Vertices : register(t0);
StructuredBuffer<Influences> Weights : register(t1);

struct Varyings
{
    float4 Position : SV_Position;
    float4 Normal : TEXCOORD0;
    float3 Tangent : TEXCOORD1;
    float2 UV : TEXCOORD2;
};

float3 unit(float3 v, float3 fallback)
{
    float d = dot(v, v);
    return d > 1e-14 ? v * rsqrt(d) : fallback;
}

Varyings MainVS(uint id : SV_VertexID)
{
    Vertex v = Vertices[id];
    float3x4 world = ToWorld;
    if (Flags.z != 0)
    {
        Influences skin = Weights[id];
        uint j = skin.Indices;
        world = Joints[j & 255] * skin.Weights.x
              + Joints[(j >> 8) & 255] * skin.Weights.y
              + Joints[(j >> 16) & 255] * skin.Weights.z
              + Joints[j >> 24] * skin.Weights.w;
    }

    // Normalise the inverse transpose's result so nonuniformly scaled objects
    // retain their normal map directions. The loader requires positive scales.
    float3x3 basis = (float3x3)world;
    float3x3 cofactor = float3x3(cross(basis[1], basis[2]), cross(basis[2], basis[0]), cross(basis[0], basis[1]));
    Varyings o;
    o.Position = mul(float4(mul(world, float4(v.Position, 1)), 1), ToClip);
    o.Normal = float4(unit(mul(cofactor, v.Normal.xyz), v.Normal.xyz), v.Normal.w);
    o.Tangent = unit(mul(basis, v.Tangent), v.Tangent);
    o.UV = v.UV * Tiling.xy;
    return o;
}

Texture2D BaseMap : register(t0);
Texture2D NormalMap : register(t1);
Texture2D EmissionMap : register(t2);
Texture2D MetallicMap : register(t3);
Texture2D RoughnessMap : register(t4);
Texture2D MetallicRoughnessMap : register(t5);
SamplerState Wrap : register(s0);

struct Targets
{
    float4 Scene : SV_Target0;
    float4 A : SV_Target1;
    float4 B : SV_Target2;
    float4 C : SV_Target3;
    float4 D : SV_Target4;
    float4 E : SV_Target5;
};

Targets MainPS(Varyings i, bool front : SV_IsFrontFace)
{
    uint maps = Flags.x;
    float4 base = Base;
    if (maps & 1)
        base *= BaseMap.Sample(Wrap, i.UV);
    clip(base.a - EmissionCutoff.w);

    float3 n = unit(i.Normal.xyz, float3(0, 0, 1));
    if (maps & 2)
    {
        float3 t = unit(i.Tangent - dot(i.Tangent, n) * n, 0);
        float3 b = cross(n, t) * i.Normal.w;
        float3 perturb = NormalMap.Sample(Wrap, i.UV).xyz * 2 - 1;
        n = unit(n * perturb.z + (t * perturb.x + b * perturb.y) * Factors.z, n);
    }
    if (!front)
        n = -n;

    float3 emission = EmissionCutoff.xyz;
    if (maps & 4)
        emission *= EmissionMap.Sample(Wrap, i.UV).rgb;
    float2 mr = Factors.xy;
    if (maps & 8)
        mr.x *= MetallicMap.Sample(Wrap, i.UV).r;
    if (maps & 16)
        mr.y *= RoughnessMap.Sample(Wrap, i.UV).r;
    if (maps & 32)
        mr *= MetallicRoughnessMap.Sample(Wrap, i.UV).bg;

    // Creator props have no baked lightmaps. Give them soft ambient diffuse,
    // with the stage's specular sky and direct lights added by deferred.hlsl.
    bool unlit = Flags.y != 0;
    float ambient = lerp(0.20, 0.40, n.z * 0.5 + 0.5);
    float3 indirect = base.rgb * (unlit ? 1 : (1 - mr.x) * ambient);
    Targets o;
    o.Scene = float4(emission + indirect, 0);
    o.A = float4(n * 0.5 + 0.5, 0);
    // 4.26 uses shading-model IDs 0..11 (mvs-import kinds/material). StagePS reserves
    // 15 for lit creator surfaces. Decals leave this byte untouched.
    o.B = float4(mr.x, 0.5, mr.y, unlit ? 0 : (15.0 / 255.0));
    o.C = float4(base.rgb, (log2(ambient + 1.0 / 256.0) + 8) / 16);
    o.D = 0;
    o.E = 1; // No baked shadows.
    return o;
}
