// (the port's own) Christmas look: string lights swagged along a platform's front edge, a pine's ornaments and
// tiny lights, and the star on its top. A custom stage's layout places them (`stage_look.rs`, each shape with its
// own rows of Params over the look's); `tools/looks/christmas` pictures them.
//
// Params[0]: string lights: span length (cm), sag (cm), bulb radius (cm), seed.
// Params[1]: the tree's base (world x, y, z) and its height (cm).
// Params[2]: the canopy's radius at its bottom (cm), the canopy's bottom above the base (cm).

static const float3 BULBS[7] = {
    float3(1.0, 0.08, 0.05), float3(0.1, 0.9, 0.2), float3(0.15, 0.35, 1.0), float3(1.0, 0.55, 0.08),
    float3(1.0, 0.85, 0.55), float3(1.0, 0.2, 0.6), float3(0.6, 0.2, 1.0)};
static const float3 BAUBLES[6] = {
    float3(0.75, 0.04, 0.04), float3(0.95, 0.7, 0.15), float3(0.1, 0.25, 0.8), float3(0.75, 0.78, 0.85),
    float3(0.6, 0.08, 0.5), float3(0.9, 0.35, 0.05)};

float Seed() {
    return Params[0].w + frac(dot(Center.yz + CameraOrigin.yz, float2(0.0137, 0.0071)));
}

// Anchor k of n across a width w: the ends fixed, the rest jittered.
float Anchor(float k, float n, float w, float seed) {
    float j = (k <= 0 || k >= n) ? 0 : (Hash(float2(k, seed)) - 0.5) * 0.3;
    return (k + j) * w / n;
}

float4 StringLights(ShapeIn i) {
    float seed = Seed();
    float span = Params[0].x, sagBase = Params[0].y, R = Params[0].z;
    float w = length(AxisU.xyz) * 2;
    float s = i.uv.x * w;
    float z = i.world.z;
    float ztop = Center.z + CameraOrigin.z + AxisV.z;
    float n = max(1, round(w / span));
    float k = floor(s / w * n);
    float a0 = Anchor(k, n, w, seed), a1 = Anchor(k + 1, n, w, seed);
    if (s < a0) { k -= 1; a1 = a0; a0 = Anchor(k, n, w, seed); }
    else if (s >= a1) { k += 1; a0 = a1; a1 = Anchor(k + 1, n, w, seed); }
    float L = a1 - a0;
    float sag = sagBase * (0.75 + 0.5 * Hash(float2(k, seed + 3.1)));
    float t = (s - a0) / L;
    float zw = ztop - 3 - sag * 4 * t * (1 - t);
    float slope = sag * 4 * (1 - 2 * t) / L;
    float d = abs(z - zw) / sqrt(1 + slope * slope);

    float4 col = 0;
    // The bulbs of this span: halos first, then the wire, then the glass.
    float nb = max(2, round(L / (R * 6.5)));
    float bi = floor(t * nb);
    float4 glass = 0;
    float halo = 0;
    float3 haloCol = 0;
    for (int o = -1; o <= 1; o++) {
        float b = bi + o;
        if (b < 0 || b >= nb) continue;
        float tb = (b + 0.5 + (Hash(float2(b, k + seed * 7)) - 0.5) * 0.3) / nb;
        float yb = a0 + tb * L;
        float zwb = ztop - 3 - sag * 4 * tb * (1 - tb);
        float zb = zwb - R * 1.35;
        float h = Hash(float2(b * 3.7 + k * 17.1, seed + 11));
        float h2 = Hash(float2(b * 5.3 + k * 2.9, seed + 23));
        float3 c = BULBS[(int)floor(h * 6.999)];
        float tw = 0.7 + 0.3 * sin(Time * (1.2 + 2.5 * h2) + h * 40);
        if (h2 > 0.88) tw *= step(0.35, frac(Time * (0.4 + h2) + h));
        float2 q = float2(s - yb, z - zb) / float2(R * 0.72, R * 1.1);
        float r = length(q);
        // The socket above the glass.
        float2 sq = float2(s - yb, z - (zb + R * 1.05));
        if (abs(sq.x) < R * 0.38 && abs(sq.y) < R * 0.32) glass = float4(0.04, 0.16, 0.06, 1);
        if (r < 1 && glass.a == 0) {
            float hl = saturate(1 - length(q - float2(-0.3, 0.35)) * 3);
            glass = float4(c * (1.2 + 9 * tw * (1 - 0.5 * r * r)) + hl * 3 * tw, 1);
        }
        float g = exp(-max(r - 1, 0) * 1.6) * (r > 1);
        halo += g * 0.55 * tw;
        haloCol += c * g * tw;
    }
    if (halo > 0) col = float4(haloCol / max(halo, 1e-3) * 3, saturate(halo));
    if (d < 1.6) col = float4(0.02, 0.08, 0.03, 1);
    if (glass.a > 0) col = glass;
    return col;
}

// Whether the scene at the screen point of `world` (a point on this shape) is the tree's foliage.
bool OnTree(float3 world, out float rad) {
    float2 uv = ScreenUV(world - CameraOrigin.xyz);
    float3 w = SceneWorld(uv * Screen.xy, uv);
    float3 T = Params[1].xyz;
    float H = Params[1].w, RB = Params[2].x, c0 = Params[2].y;
    float zz = w.z - T.z;
    rad = RB * saturate(1 - (zz - c0) / (H - c0));
    if (zz < c0 + 30 || zz > H - 90) return false;
    if (length(w.xy - T.xy) > rad + 80) return false;
    return abs(world.y - T.y) < rad * 0.9;
}

float4 TreeDecor(ShapeIn i) {
    float seed = Seed();
    float2 p = i.world.yz;
    float rad;
    // Baubles.
    float cs = 64;
    float2 c = floor(p / cs);
    for (int dy = -1; dy <= 1; dy++) {
        for (int dx = -1; dx <= 1; dx++) {
            float2 cell = c + float2(dx, dy);
            if (Hash(cell + seed + 7.7) > 0.55) continue;
            float2 ctr = (cell + 0.2 + 0.6 * Hash2(cell + seed)) * cs;
            float br = 12 + 7 * Hash(cell + 3.3);
            float2 q = p - ctr;
            bool cap = abs(q.x) < br * 0.28 && q.y > br * 0.82 && q.y < br * 1.12;
            float r = length(q) / br;
            if (r > 1 && !cap) continue;
            if (!OnTree(float3(i.world.x, ctr.x, ctr.y), rad)) continue;
            if (cap) return float4(0.55, 0.5, 0.35, 1);
            float3 base = BAUBLES[(int)floor(Hash(cell + 9.1) * 5.999)];
            float3 nrm = float3(q / br, sqrt(saturate(1 - r * r)));
            float3 L = normalize(float3(-0.45, 0.6, 0.65));
            float diff = saturate(dot(nrm, L));
            float spec = pow(saturate(dot(nrm, normalize(L + float3(0, 0, 1)))), 48);
            return float4(base * (0.18 + 0.95 * diff) + spec * 2.5, 1);
        }
    }
    // Tiny lights.
    float ls = 34;
    float2 lc = floor(p / ls);
    for (int ly = -1; ly <= 1; ly++) {
        for (int lx = -1; lx <= 1; lx++) {
            float2 cell = lc + float2(lx, ly);
            float h = Hash(cell + seed + 41.3);
            if (h > 0.42) continue;
            float2 ctr = (cell + 0.15 + 0.7 * Hash2(cell + seed + 5)) * ls;
            float r = length(p - ctr) / 6.5;
            if (r > 2.4) continue;
            if (!OnTree(float3(i.world.x, ctr.x, ctr.y), rad)) continue;
            float h2 = Hash(cell + 77.7);
            float3 col = h2 < 0.55 ? float3(1, 0.8, 0.45) : BULBS[(int)floor(Hash(cell + 3.9) * 6.999)];
            float tw = 0.55 + 0.45 * sin(Time * (1.5 + 3 * h2) + h * 50);
            if (r < 1) return float4(col * (2 + 10 * tw), 1);
            return float4(col * 3, 0.5 * tw * exp(-(r - 1) * 2.2));
        }
    }
    return 0;
}

float4 Star(ShapeIn i) {
    float2 p = (i.uv - 0.5) * 2;
    p.y = -p.y;
    float a = atan2(p.x, p.y);
    float r = length(p);
    float edge = lerp(0.2, 0.5, pow(abs(cos(2.5 * a)), 2.2));
    float3 gold = float3(1, 0.72, 0.22);
    float pulse = 0.85 + 0.15 * sin(Time * 2.1);
    if (r < edge) {
        float face = 1 - r / edge;
        // Each point's two faces, a ridge down its middle.
        float ridge = sin(a * 5) > 0 ? 1.0 : 0.72;
        return float4(gold * (2.5 + 5 * face * pulse) * ridge + face * face * 2, 1);
    }
    float rays = pow(abs(cos(4 * a + Time * 0.35)), 60) * exp(-r * 2.5) * 1.2;
    float glow = exp(-(r - edge) * 7) * 0.9 + rays;
    return float4(gold * 4 * pulse, saturate(glow) * 0.85);
}
