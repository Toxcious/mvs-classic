// Stage particles, one view-space billboard per instance. Smoke uses premultiplied alpha.
// The other shapes contribute light without attenuating the scene behind them.
struct Particle {
    float4 CenterRadius;
    float4 Tint;
    float4 AxisShape;
};

cbuffer Batch : register(b0) {
    row_major float4x4 Projection;
    Particle Sprites[1024];
};

struct Vertex {
    float4 Pos : SV_Position;
    float2 UV : TEXCOORD0;
    nointerpolation float4 Tint : COLOR0;
    nointerpolation float Shape : TEXCOORD1;
};

Vertex MainVS(uint corner : SV_VertexID, uint id : SV_InstanceID) {
    Particle p = Sprites[id];
    Vertex v;
    v.UV = float2(corner & 1, corner >> 1) * 2 - 1;
    v.Tint = p.Tint;
    v.Shape = p.AxisShape.z;
    float2 up = p.AxisShape.xy;
    float2 side = float2(up.y, -up.x);
    float width = v.Shape == 3 ? 0.19 : 1;
    float3 pos = p.CenterRadius.xyz;
    pos.xy += p.CenterRadius.w * (side * (v.UV.x * width) + up * v.UV.y);
    v.Pos = mul(float4(pos, 1), Projection);
    return v;
}

float4 MainPS(Vertex v) : SV_Target {
    float2 p = v.UV;
    float r2 = dot(p, p);
    float weight = saturate(1 - r2);
    float opacity = 0;
    if (v.Shape == 0) {
        weight *= exp2(-4 * r2);
    } else if (v.Shape == 1) {
        // Four soft rays around a small hot core.
        float2 ray = abs(p);
        weight *= saturate(exp2(-22 * r2) + 0.65 * exp2(-13 * min(ray.x, ray.y)));
    } else if (v.Shape == 2) {
        // Offset billows rotating together as the plume rises.
        float2 a = p + float2(0.33, 0.17);
        float2 b = p - float2(0.29, 0.26);
        float billows = saturate(1 - 2.8 * dot(a, a)) + saturate(1 - 3.6 * dot(b, b));
        weight *= saturate(0.72 * weight + 0.46 * billows);
        opacity = weight * v.Tint.a;
    } else {
        // The narrow end trails behind the particle.
        weight *= exp2(-5 * p.x * p.x) * (0.6 + 0.4 * p.y);
    }
    return float4(v.Tint.rgb * (weight * v.Tint.a), opacity);
}
