// (the port's own) Blackout, the look of `tools/looks/blackout`: the picture pitch black but for a soft-edged pool of
// light on each fighter in play, the scene a touch warm inside it.
// Params[0]: the dark's light left (0..1), the pools' edge softness, flicker, how far the rule is in (0..1).
// Params[1..4]: the pools' places in the fighters' plane (UE X 0), two a row: (Y, Z, Y, Z) cm.
// Params[5..6]: their radii (cm), four a row; 0: no pool.

// Pool `k`'s light at `uv` (0 outside, 1 inside): a circle on the screen of the radius its world radius projects to.
float Pool(float2 uv, int k, float aspect) {
    float r = Params[5 + k / 4][k % 4];
    if (r <= 0) return 0;
    float4 row = Params[1 + k / 2];
    float2 yz = (k % 2 == 0) ? row.xy : row.zw;
    float3 at = float3(0, yz) - CameraOrigin.xyz;
    float2 c = ScreenUV(at);
    float2 e = ScreenUV(at + float3(0, r, 0));
    float R = max(length((e - c) * float2(aspect, 1)), 1e-4);
    float d = length((uv - c) * float2(aspect, 1)) / R;
    float soft = Params[0].y;
    return 1 - smoothstep(1 - soft, 1 + soft, d);
}

float4 Blackout(ScreenIn i) : SV_Target {
    float3 col = SceneColor(i.uv);
    float aspect = Screen.x / Screen.y;
    float lit = 0;
    [unroll] for (int k = 0; k < 8; k++) lit = max(lit, Pool(i.uv, k, aspect));
    float flick = 1 - Params[0].z * (0.5 + 0.5 * sin(Time * 37) * sin(Time * 11.3));
    lit *= flick;
    float lum = dot(col, float3(0.3, 0.59, 0.11));
    // The dark: a cold cast of the scene, at Params[0].x of its light (0: pitch black).
    float3 dark = lerp(float3(lum, lum, lum), col, 0.35) * float3(0.55, 0.7, 1.0) * Params[0].x;
    // The pool: the scene as it is, a touch warm.
    float3 pool = col * lerp(float3(1, 1, 1), float3(1.12, 1.04, 0.9), 0.6);
    float3 o = lerp(dark, pool, lit * lit * (3 - 2 * lit));
    return float4(lerp(col, o, Params[0].w), 1);
}
