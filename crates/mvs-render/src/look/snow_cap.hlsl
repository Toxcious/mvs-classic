// (the port's own) Snow on a snowy map's scene (`stage_look.rs`, a layout's `snowy`): one screen pass that lays a
// white cap on the faces turned up, patchy, and lets it hang a little over their front edges, raggedly, so it reads
// from the match's low camera. None on a fighter (its custom depth is the scene's there), the sky, or what faces
// sideways or down away from a cap.

// The custom depth (the fighters, for their outline).
Texture2D<float> CustomDepthTex : register(t11);

static const float3 SNOW = float3(0.88, 0.93, 1.0);
// How far a cap hangs over a front edge at most (cm).
static const float LIP = 14;
// The points the scene's light is read at (as the floods' looks read it).
static const float2 SNOW_SENSE[8] = {
    float2(0.11, 0.08), float2(0.47, 0.13), float2(0.83, 0.07), float2(0.27, 0.36),
    float2(0.68, 0.31), float2(0.09, 0.62), float2(0.52, 0.57), float2(0.91, 0.66),
};

// The view's direction through uv (translated world), smooth across the picture whatever the depth there.
float3 RayDir(float2 uv) {
    float4 w = mul(float4(uv.x * 2 - 1, 1 - uv.y * 2, 0.5, 1), ClipToWorld);
    return normalize(w.xyz / w.w);
}

// Whether the scene at pixel px is a fighter's.
bool Fighter(int2 px) {
    float sz = SceneDepthTex.Load(int3(px, 0));
    float cz = CustomDepthTex.Load(int3(px, 0));
    return cz > 0 && cz >= sz * 0.9999;
}

// How far (0..1) a cap over pixel px's face hangs down to P: a face turned up a little above it on the picture, at
// most `lip` cm over P and about as deep as P.
float Lip(float2 px, float3 P, float lip, float pxCm) {
    float steps = lip / max(pxCm, 0.05);
    float got = 0;
    [unroll] for (int k = 1; k <= 3; k++) {
        float2 q = px - float2(0, min(steps * k / 3, 40));
        if (q.y < 0) {
            continue;
        }
        float3 nq = SceneNormal(q);
        if (nq.z < 0.6 || Fighter(int2(q))) {
            continue;
        }
        float2 uq = q * Screen.zw;
        float3 Q = SceneWorld(q, uq);
        float rise = Q.z - P.z;
        if (abs(Q.x - P.x) < 50 && rise > -1 && rise < lip + 4) {
            got = max(got, 1 - smoothstep(lip * 0.7, lip, rise));
        }
    }
    return got;
}

float4 Snow(ScreenIn i) : SV_Target {
    float pixAngle = max(length(ddx(RayDir(i.uv))), length(ddy(RayDir(i.uv))));
    float3 seen = SceneColor(i.uv);
    float3 n = SceneNormal(i.pos.xy);
    if (dot(n, n) == 0 || Fighter(int2(i.pos.xy))) {
        return float4(seen, 1);
    }
    float3 P = SceneWorld(i.pos.xy, i.uv);
    float dist = length(P - CameraOrigin.xyz);
    if (dist > 60000) {
        return float4(seen, 1);
    }
    float pxCm = dist * pixAngle;
    // The cap on a face turned up, patchy: bare in places, thin where the face starts to tilt.
    float patch = Fbm(P.yx / 140 + 5.3, 3);
    patch = lerp(0.6, patch, 1 - smoothstep(0.2, 0.5, pxCm / 140));
    float cover = smoothstep(0.5, 0.8, n.z) * smoothstep(0.22, 0.42, patch);
    // Its lip over a front edge, ragged along the edge.
    if (n.z < 0.5 && n.z > -0.4) {
        float lip = LIP * (0.35 + 0.65 * Noise(float2(P.y / 22 + P.x / 37, 2.7)));
        cover = max(cover, Lip(i.pos.xy, P, lip, pxCm) * smoothstep(0.22, 0.42, patch));
    }
    if (cover <= 0) {
        return float4(seen, 1);
    }
    // Lit by the stage's light (read from the picture) and a little by the face's own.
    float3 sum = 0;
    [unroll] for (int k = 0; k < 8; k++) {
        float3 c = max(SceneColor(SNOW_SENSE[k]), 0);
        sum += c / (1 + c);
    }
    float3 m = sum / 8;
    float3 env = m / max(1 - m, 0.05);
    float lum = dot(seen, float3(0.3, 0.59, 0.11));
    float envLum = dot(env, float3(0.3, 0.59, 0.11));
    float lit = clamp(envLum * 1.6 + lum * 1.2, 0.08, 4);
    float grain = lerp(0.5, Noise(P.yx / 4), 1 - smoothstep(0.2, 0.5, pxCm / 4));
    float3 col = SNOW * lit * (0.9 + 0.12 * grain) * lerp(0.85, 1, saturate(n.z));
    // Glints: sparse grains that twinkle.
    float2 g = floor(P.yx / 5);
    float h = Hash(g + 0.71);
    float tw = saturate(sin(Time * (1.5 + 2 * h) + h * 31) * 4 - 3);
    col += SNOW * lit * 1.5 * step(0.992, h) * tw * (1 - smoothstep(0.2, 0.5, pxCm / 10));
    return float4(lerp(seen, col, cover * 0.94), 1);
}
