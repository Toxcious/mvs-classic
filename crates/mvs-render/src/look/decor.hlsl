// (the port's own) Christmas decorations on the beta's stages (`decor.rs`): soft shadows under the presents and
// a recolour of some of them to red, garland with bows and string lights along the platforms' edges, the bulbs'
// light on the stone, and on the Court and Trophy's Edge a Christmas tree (its pines' green deepened, baubles, a
// skirt, bulbs and a star). The pieces under the weather are lit by the scene round them (SceneLight); the bulbs' glass and
// glow and their light (LightsGlow, LightsSpill) are drawn after it, so they shine at night. Approved in the
// Christmas map previews (2026-12-02). Each piece reads its own rows (Params[0..]).


static const float3 BULBS[7] = {
    float3(1.0, 0.08, 0.05), float3(0.1, 0.9, 0.2), float3(0.15, 0.35, 1.0), float3(1.0, 0.55, 0.08),
    float3(1.0, 0.85, 0.55), float3(1.0, 0.2, 0.6), float3(0.6, 0.2, 1.0)};

static const float3 PAL_WARM[3] = {float3(1.0, 0.78, 0.45), float3(1.0, 0.7, 0.35), float3(1.0, 0.85, 0.6)};

static const float3 BOWS[4] = {float3(0.9, 0.025, 0.045), float3(0.85, 0.6, 0.14), float3(0.85, 0.85, 0.82), float3(0.05, 0.3, 0.1)};

Texture2D BaseColorTex : register(t12);

// Anchor k of n across a width w: the ends fixed, the rest jittered.
float Anchor(float k, float n, float w, float seed) {
    float j = (k <= 0 || k >= n) ? 0 : (Hash(float2(k, seed)) - 0.5) * 0.3;
    return (k + j) * w / n;
}

float2 Rot(float2 p, float a) {
    float c = cos(a), s = sin(a);
    return float2(c * p.x - s * p.y, s * p.x + c * p.y);
}

float SegDist(float2 p, float2 a, float2 b) {
    float2 pa = p - a, ba = b - a;
    float h = saturate(dot(pa, ba) / dot(ba, ba));
    return length(pa - ba * h);
}

// A ribbon bow at `q` (its knot at 0), size B, colour c; tails toward `tail`.
bool Bow(float2 q, float B, float3 c, float2 tail, out float4 col) {
    col = 0;
    if (length(q / float2(1, 0.85)) < B * 0.2) {
        col = float4(c * 0.75, 1);
        return true;
    }
    for (int side = -1; side <= 1; side += 2) {
        float2 l = Rot(q - float2(side * B * 0.48, B * 0.16), -side * 0.38);
        float r = length(l / float2(B * 0.5, B * 0.3));
        if (r < 1) {
            float fold = r < 0.42 ? 0.45 : (0.7 + 0.45 * (1 - r));
            float lit = 0.8 + 0.35 * saturate(l.y / (B * 0.3));
            col = float4(c * fold * lit, 1);
            return true;
        }
    }
    for (int t = -1; t <= 1; t += 2) {
        float2 end = float2(tail.x * t, tail.y);
        float d = SegDist(q, 0, end);
        float along = saturate(dot(q, end) / dot(end, end));
        if (d < B * (0.1 + 0.04 * along) && along < 0.98) {
            col = float4(c * (0.62 + 0.2 * along), 1);
            return true;
        }
    }
    return false;
}

// A bulb's colour by palette: 0 many colours, 1 warm white, 2 red and green, 3 blue and white, 4 red and white,
// 5 gold.
float3 BulbColor(float h, float pal) {
    if (pal < 0.5) return BULBS[(int)floor(h * 6.999)];
    if (pal < 1.5) return PAL_WARM[(int)floor(h * 2.999)];
    if (pal < 2.5) return h < 0.5 ? BULBS[0] : BULBS[1];
    if (pal < 3.5) return h < 0.5 ? BULBS[2] : float3(0.85, 0.92, 1.0);
    if (pal < 4.5) return h < 0.5 ? BULBS[0] : float3(1.0, 0.95, 0.9);
    return float3(1.0, 0.72, 0.25);
}

// The swag of a line piece: which span s lies in, its anchors and its centre line's z and slope at s.
void Swag(float ztop, float s, float w, float span, float sagBase, float seed, float drop, out float k, out float a0, out float a1,
          out float zc, out float slope, out float n, out float sag) {
    n = max(1, round(w / span));
    k = floor(s / w * n);
    a0 = Anchor(k, n, w, seed);
    a1 = Anchor(k + 1, n, w, seed);
    if (s < a0) { k -= 1; a1 = a0; a0 = Anchor(k, n, w, seed); }
    else if (s >= a1) { k += 1; a0 = a1; a1 = Anchor(k + 1, n, w, seed); }
    float L = a1 - a0;
    sag = sagBase * (0.8 + 0.4 * Hash(float2(k, seed + 3.1)));
    float t = (s - a0) / L;
    zc = ztop - drop - sag * 4 * t * (1 - t);
    slope = sag * 4 * (1 - 2 * t) / L;
}

// Lights: row 0 span, sag, bulb radius, seed; row 1 bulb spacing (radii), palette, twinkle 0..1, glow 0..1; row 4
// the garland the string is wound into (x 1, y its thickness, z its bow size, w its sag; x 0 for a string alone): the
// string then follows the garland's swags, its sockets come out of the garland's underside, its wire is hidden in it,
// and its bulbs hang in the open middle of each swag, clear of the bows at the anchors.
float4 LightsBase(ShapeIn i, out float3 spill, out float kind) {
    spill = 0;
    kind = 0;
    float span = Params[0].x, sagBase = Params[0].y, R = Params[0].z, seed = Params[0].w;
    float spacing = max(Params[1].x, 3), pal = Params[1].y, twk = Params[1].z, glowAmt = Params[1].w;
    float w = length(AxisU.xyz) * 2;
    float s = i.uv.x * w;
    float z = i.world.z;
    float ztop = Center.z + CameraOrigin.z + AxisV.z + AxisU.z * (i.uv.x * 2 - 1) - Params[2].z;
    bool tied = Params[4].x > 0.5;
    float gth = Params[4].y, gbs = Params[4].z > 0 ? Params[4].z : 1;
    // (tied: the garland's centre line, its top 4 cm under the string's)
    float drop = tied ? 4 + gth : 3;
    float k, a0, a1, zw, slope, n, sg;
    Swag(ztop, s, w, span, tied ? Params[4].w : sagBase, seed, drop, k, a0, a1, zw, slope, n, sg);
    float L = a1 - a0;
    float t = (s - a0) / L;
    float d = abs(z - zw) / sqrt(1 + slope * slope);
    // The bulbs' run: the swag less a bow's reach at each end (tied), else the whole swag.
    float clr = tied ? min(gth * gbs * 3.3 + R * 0.5, L * 0.3) : 0;
    float Lin = L - 2 * clr;
    float nb = max(1, round(Lin / (R * spacing)));
    float bi = floor((s - a0 - clr) / Lin * nb);
    float hang = tied ? gth * 0.45 : 0;
    float4 col = 0, glass = 0;
    float halo = 0;
    float3 haloCol = 0;
    for (int o = -1; o <= 1; o++) {
        float b = bi + o;
        if (b < 0 || b >= nb) continue;
        float tb = (clr + (b + 0.5 + (Hash(float2(b, k + seed * 7)) - 0.5) * (tied ? 0.2 : 0.35)) / nb * Lin) / L;
        float yb = a0 + tb * L;
        float zwb = ztop - drop - sg * 4 * tb * (1 - tb) - hang;
        float h = Hash(float2(b * 3.7 + k * 17.1, seed + 11));
        float h2 = Hash(float2(b * 5.3 + k * 2.9, seed + 23));
        float3 c = BulbColor(h, pal);
        float tw = 1 - twk * (0.5 + 0.5 * sin(Time * (0.8 + 1.6 * h2) + h * 40));
        float2 q = Rot(float2(s - yb, z - zwb), (h2 - 0.5) * (tied ? 0.3 : 0.5));
        float sock = R * 0.55;
        float2 bq = float2(s - yb, z - (zwb - sock - R * 0.95));
        spill += c * tw * exp(-dot(bq, bq) / (R * R * 10));
        if (abs(q.x) < R * 0.36 && q.y < 0 && q.y > -sock) {
            glass = float4(float3(0.03, 0.12, 0.05) * (0.7 + 0.3 * step(0.5, frac(q.y / (R * 0.18)))), 1);
            kind = 1;
            continue;
        }
        float Lb = R * 2.1;
        float tv = (-sock - q.y) / Lb;
        if (tv >= 0 && tv <= 1) {
            float hw = R * (0.36 + 0.52 * sqrt(sin(3.14159 * pow(tv, 0.8)))) * (1 - 0.3 * tv * tv);
            if (tv > 0.85) hw *= sqrt(saturate((1 - tv) / 0.15));
            float ex = q.x / max(hw, 1e-3);
            if (abs(ex) < 1 && glass.a == 0) {
                float core = exp(-pow((tv - 0.45) / 0.3, 2) - ex * ex * 1.6);
                float rim = smoothstep(0.65, 1, abs(ex));
                float3 g = c * (0.45 + 2.4 * tw * core) * (1 - 0.55 * rim);
                float hl = exp(-(pow((ex + 0.4) / 0.18, 2) + pow((tv - 0.32) / 0.12, 2)));
                glass = float4(g + hl * 1.4, 1);
                kind = 2;
            }
        }
        float2 cq = (q - float2(0, -sock - Lb * 0.45)) / float2(R * 0.9, Lb * 0.6);
        float r = length(cq);
        float gl = exp(-max(r - 1, 0) * (5.5 - 3.5 * glowAmt)) * (r > 1);
        halo += gl * (0.1 + 0.35 * glowAmt) * tw;
        haloCol += c * gl * tw;
    }
    if (halo > 0) col = float4(haloCol / max(halo, 1e-3) * 1.2, saturate(halo));
    if (!tied && d < max(1.2, R * 0.1)) { col = float4(0.02, 0.07, 0.03, 1); kind = 1; }
    if (glass.a > 0) col = glass;
    if (glass.a > 0 && kind == 0) kind = 1;
    return col;
}

// Garland: row 0 span, sag, thickness, seed; row 1 bows (0 none, 1 ends, 2 some, 3 every anchor), berries 0..1,
// cones 0..1, frost 0..1; row 2 bow colour (0 red, 1 gold, 2 white, 3 green), bow size, 0, 0.
float4 GarlandBase(ShapeIn i) {
    float span = Params[0].x, sagBase = Params[0].y, th = Params[0].z, seed = Params[0].w;
    float bows = Params[1].x, berries = Params[1].y, cones = Params[1].z, frost = Params[1].w;
    float3 bowc = BOWS[(int)clamp(Params[2].x, 0, 3)];
    float bowSize = Params[2].y > 0 ? Params[2].y : 1;
    float mg = Params[2].w;
    float w = length(AxisU.xyz) * 2 - 2 * mg;
    float s = i.uv.x * (w + 2 * mg) - mg;
    float z = i.world.z;
    float ztop = Center.z + CameraOrigin.z + AxisV.z + AxisU.z * (i.uv.x * 2 - 1) - Params[2].z;
    float k, a0, a1, zc, slope, n, sg;
    Swag(ztop, s, w, span, sagBase, seed, th, k, a0, a1, zc, slope, n, sg);
    float L = a1 - a0;
    float dn = (z - zc) / sqrt(1 + slope * slope);
    float4 col;
    for (int e = 0; e <= 1; e++) {
        float ka = k + e;
        float ax = e == 0 ? a0 : a1;
        float hb = Hash(float2(ka, seed + 5.3));
        bool end = ka <= 0 || ka >= n;
        // (4: every anchor but the last end, for a line that the next one carries on: its joint has one bow)
        bool on = bows > 3.5 ? ka < n : (bows > 2.5 || (bows > 0.5 && end) || (bows > 1.5 && hb < 0.35));
        if (!on) continue;
        float B = th * bowSize * (2.1 + 0.9 * Hash(float2(ka, seed + 6.1)));
        if (ka <= 0 && bows < 3.5) ax += B * 0.45;
        if (ka >= n) ax -= B * 0.45;
        // (a bow reaches 2.04 B from its knot at most, its tails' tips)
        if (length(float2(s - ax, z - (ztop - th))) > B * 2.1) continue;
        float ht = Hash(float2(ka, seed + 8.7));
        float tilt = (ht < 0.33 ? -0.3 : (ht < 0.66 ? 0 : 0.3)) + (Hash(float2(ka, seed + 9.9)) - 0.5) * 0.16;
        float2 q = Rot(float2(s - ax, z - (ztop - th)), tilt);
        if (Bow(q, B, bowc, float2(B * (0.35 + 0.25 * hb), -B * (1.2 + 0.6 * hb)), col)) return col;
    }
    if (s < 0 || s > w) return 0;
    float cs = 26;
    float cc = floor(s / cs);
    for (int o = -1; o <= 1; o++) {
        float cell = cc + o;
        float h = Hash(float2(cell, seed + 61.0));
        // (a cell with neither a cone nor berries draws nothing)
        if (h >= cones * 0.5 + berries) continue;
        float x = (cell + 0.5) * cs;
        // (a cone reaches 0.7 th across from its cell's middle, a berry 0.79 th)
        if (abs(s - x) > th * 0.8) continue;
        float k2, b0, b1, zr, sl, n2, sg2;
        Swag(ztop, x, w, span, sagBase, seed, th, k2, b0, b1, zr, sl, n2, sg2);
        if (h < cones * 0.5) {
            float2 q = Rot(float2(s - x, z - (zr - th * 0.9)), (h - 0.08) * 4);
            float r = length(q / float2(th * 0.42, th * 0.7));
            if (r < 1) {
                float scale = step(0.5, frac(q.y / (th * 0.22) + step(0, q.x) * 0.5));
                return float4(float3(0.2, 0.09, 0.03) * (0.55 + 0.6 * scale) * (1.1 - 0.5 * r), 1);
            }
        } else if (h < cones * 0.5 + berries) {
            for (int b = 0; b < 3; b++) {
                float2 off = (Hash2(float2(cell * 3 + b, seed + 9)) - 0.5) * th * 1.1;
                float2 q = float2(s - x, z - zr) - off - float2(0, th * 0.3);
                float r = length(q) / (th * 0.24);
                if (r < 1) {
                    float hl = saturate(1 - length(q / (th * 0.24) - float2(-0.35, 0.4)) * 2.5);
                    return float4(float3(0.9, 0.03, 0.04) * (0.5 + 0.6 * (1 - r)) + hl * 0.9, 1);
                }
            }
        }
    }
    // (past the needles' widest reach, th * 1.27, nothing to draw)
    if (abs(dn) >= th * 1.28) return 0;
    float f = Fbm(float2(s / 6, dn / 6) + seed * 13, 3);
    float rr = th * (0.72 + 0.55 * f);
    if (abs(dn) < rr) {
        float needle = Noise(float2((s + dn * 0.9) / 1.4, dn / 6)) * Noise(float2((s - dn * 0.7) / 1.7, dn / 5 + 7));
        float sh = saturate(0.5 + 0.5 * dn / th);
        float3 g = lerp(float3(0.01, 0.06, 0.02), float3(0.06, 0.3, 0.09), sh * (0.45 + 1.1 * needle));
        g += float3(0.5, 0.55, 0.6) * step(1 - 0.12 * frost, Noise(float2(s / 3.1, dn / 2.3))) * sh * 0.5 * (frost > 0);
        return float4(g, saturate((rr - abs(dn)) / 2.5));
    }
    return 0;
}

// The light falling on the scene round pixel px: its colour over its base colour, averaged over rings of radius r and
// 2r (pixels). 1 where nothing lit is near.
float3 SceneLight(float2 px, float r) {
    float3 acc = 0;
    float n = 0;
    for (int k = 0; k < 16; k++) {
        float a = k * 0.785 + (k >= 8 ? 0.39 : 0);
        float2 p = px + float2(cos(a), sin(a)) * r * (k >= 8 ? 2 : 1);
        float3 b = BaseColorTex.Load(int3(p, 0)).rgb;
        float3 c = SceneColorTex.Load(int3(p, 0)).rgb;
        if (dot(b, float3(0.3, 0.59, 0.11)) > 0.04) {
            acc += c / max(b, 0.06);
            n += 1;
        }
    }
    return n > 0 ? clamp(acc / n, 0, 6) : 1;
}

// The pixels per cm at the shape's depth (from its own width on screen).
float PxPerCm(ShapeIn i) {
    float2 a = ScreenUV(Center.xyz - AxisU.xyz), b = ScreenUV(Center.xyz + AxisU.xyz);
    return length((b - a) * Screen.xy) / max(length(AxisU.xyz) * 2, 1);
}

// Row 3 of a lit piece: x light gain (default 1), y spill strength (lights) or shadow darkness (garland).
float LitGain() { return Params[3].x > 0 ? Params[3].x : 1; }

// How near the scene behind the pixel is to the piece (1 within reach cm, fading out by twice that).
float Near(ShapeIn i, float reach) {
    return saturate(2 - (SceneDepth(i.pos.xy) - i.depth) / reach);
}

// The string's sockets and wire, lit by the scene (under the weather).
float4 Lights(ShapeIn i) {
    float3 spill;
    float kind;
    float4 c = LightsBase(i, spill, kind);
    if (kind != 1) return 0;
    float ppc = PxPerCm(i);
    float3 L = SceneLight(i.pos.xy, max(Params[0].z * ppc * 1.5, 3)) * LitGain();
    return float4(c.rgb * L, c.a);
}

// The bulbs' glass and their glow round them (over the weather: they shine whatever the time).
float4 LightsGlow(ShapeIn i) {
    float3 spill;
    float kind;
    float4 c = LightsBase(i, spill, kind);
    if (kind == 2) return c;
    if (kind == 1) return 0;
    return float4(c.rgb, c.a * 0.3);
}

// The bulbs' light on the surfaces right behind them (drawn with blend "add", over the weather).
float4 LightsSpill(ShapeIn i) {
    float3 spill;
    float kind;
    LightsBase(i, spill, kind);
    float3 base = BaseColorTex.Load(int3(i.pos.xy, 0)).rgb;
    float sp = Params[3].y > 0 ? Params[3].y : 1.2;
    return float4(spill * base * sp * 2.5 * Near(i, Params[0].z * 4), 1);
}

float4 Garland(ShapeIn i) {
    float4 c = GarlandBase(i);
    float th = Params[0].z;
    // (the scene's light read only where the garland draws: most of the shape is its shadow or nothing)
    float3 L = 0;
    if (c.a > 0) L = SceneLight(i.pos.xy, max(th * PxPerCm(i) * 1.3, 3)) * LitGain();
    if (c.a > 0.5) return float4(c.rgb * L, c.a);
    // A soft shadow on the wall below and behind it: the garland seen a few cm higher, at four offsets; none where
    // the wall is too far behind to take it.
    float near = Near(i, th * 3);
    float sh = 0;
    if (near > 0) {
        for (int k = 1; k <= 4; k++) {
            ShapeIn j = i;
            j.world.z += th * 0.25 * k;
            j.uv.x += (k - 2.5) * 1.5 / max(length(AxisU.xyz) * 2, 1);
            sh += GarlandBase(j).a;
        }
    }
    float dark = (Params[3].y > 0 ? Params[3].y : 0.45) * sh / 4 * near;
    float4 shade = float4(0.02, 0.02, 0.04, dark);
    if (c.a <= 0) return shade;
    return float4(lerp(shade.rgb, c.rgb * L, c.a), saturate(c.a + dark * (1 - c.a)));
}

// A soft contact shadow on the floor: a flat shape lying on it (u across, v in depth); row 0.x its darkness.
float4 Blob(ShapeIn i) {
    float2 q = (i.uv - 0.5) * 2;
    float r = dot(q, q);
    return float4(0.06, 0.05, 0.1, (Params[0].x > 0 ? Params[0].x : 0.5) * pow(saturate(1 - r), 1.6));
}

// A box's soft footprint shadow (u its width, v its depth, both past the box by a margin); row 0: darkness,
// softness (the part of the half size that fades).
float4 BoxShadow(ShapeIn i) {
    float2 q = abs((i.uv - 0.5) * 2);
    float soft = Params[0].y;
    float2 d = max(q - (1 - soft), 0) / soft;
    float k = saturate(1 - length(d));
    return float4(0.02, 0.02, 0.05, Params[0].x * k * k * (3 - 2 * k));
}

float3 ToHsv(float3 c) {
    float4 K = float4(0, -1.0 / 3, 2.0 / 3, -1);
    float4 p = c.g < c.b ? float4(c.bg, K.wz) : float4(c.gb, K.xy);
    float4 q = c.r < p.x ? float4(p.xyw, c.r) : float4(c.r, p.yzx);
    float d = q.x - min(q.w, q.y);
    return float3(abs(q.z + (q.w - q.y) / (6 * d + 1e-6)), d / (q.x + 1e-6), q.x);
}

float3 ToRgb(float3 c) {
    float3 p = abs(frac(c.xxx + float3(1, 2.0 / 3, 1.0 / 3)) * 6 - 3);
    return c.z * lerp(1, saturate(p - 1), c.y);
}

// The red wrap from the green one's base colour: the green paper turns Christmas red, the red ribbon and orange
// flowers gold; white and grey stay.
float3 RedWrap(float3 b) {
    float3 h = ToHsv(b);
    float green = saturate((0.16 - abs(h.x - 0.4)) / 0.05) * saturate(h.y * 4);
    float warm = saturate((0.1 - min(abs(h.x - 0.03), abs(h.x - 1.03))) / 0.04) * saturate(h.y * 3);
    float3 red = ToRgb(float3(0.997, saturate(h.y * 1.1), saturate(h.z * 1.4)));
    float3 gold = ToRgb(float3(0.115, h.y * 0.85, saturate(h.z * 1.2 + 0.05)));
    return lerp(lerp(b, gold, warm), red, green);
}

// Recolours one present box on screen: where the scene behind the shape lies inside the box (row 0 its foot point and
// yaw in degrees, row 1 its half width (its Y), half depth (its X) and height, cm), the box's base colour has red and
// green swapped (green paper to red, red ribbon to green) and is lit again by the light the scene gave it.
float4 RecolorBox(ShapeIn i) {
    float2 uv = i.pos.xy * Screen.zw;
    float3 p = SceneWorld(i.pos.xy, uv) - Params[0].xyz;
    float a = radians(Params[0].w);
    float lx = p.x * cos(a) + p.y * sin(a), ly = -p.x * sin(a) + p.y * cos(a);
    if (abs(ly) > Params[1].x || abs(lx) > Params[1].y || p.z < -2 || p.z > Params[1].z) return 0;
    float3 base = BaseColorTex.Load(int3(i.pos.xy, 0)).rgb;
    float3 sc = SceneColorTex.Load(int3(i.pos.xy, 0)).rgb;
    float3 w = float3(0.3, 0.59, 0.11);
    float lum = dot(sc, w) / max(dot(base, w), 0.02);
    // The light's tint: the scene over the base colour where the base is bright enough to say.
    float3 tint = sc / max(base, 0.05);
    tint = dot(tint, w) > 0 ? tint / max(dot(tint, w), 1e-3) : 1;
    tint = lerp(1, tint, saturate(min(base.r, min(base.g, base.b)) * 6));
    float3 nb = RedWrap(base);
    return float4(nb * lum * tint, 1);
}

// The canopy's mint to a deeper pine green, lit as the scene lit it. Row 0 the tree's foot (x, y, z) and height, row 1
// its radius at the foot, the green's darkness (0..1).
float4 TreeTint(ShapeIn i) {
    float2 uv = i.pos.xy * Screen.zw;
    float3 p = SceneWorld(i.pos.xy, uv) - Params[0].xyz;
    float h = Params[0].w, rad = Params[1].x;
    // (not the foot's bottom 6%, under the lowest branches: what grows on the ground round it)
    if (p.z < h * 0.06 || p.z > h) return 0;
    float rr = rad * (1.2 - p.z / h) + rad * 0.4;
    if (length(p.xy) > rr) return 0;
    float3 base = BaseColorTex.Load(int3(i.pos.xy, 0)).rgb;
    float3 sc = SceneColorTex.Load(int3(i.pos.xy, 0)).rgb;
    if (base.g < base.r + 0.02) return 0;
    float3 hsv = ToHsv(base);
    // The pine's own mint only, not the green of what stands behind it.
    if (hsv.x < 0.38 || hsv.x > 0.58) return 0;
    float3 w = float3(0.3, 0.59, 0.11);
    float lum = dot(sc, w) / max(dot(base, w), 0.02);
    float3 tint = sc / max(base, 0.05);
    tint = dot(tint, w) > 0 ? tint / max(dot(tint, w), 1e-3) : 1;
    tint = lerp(1, tint, 0.5);
    float3 nb = ToRgb(float3(0.375 + (hsv.x - 0.45) * 0.2, saturate(hsv.y * 0.85 + 0.3), hsv.z * (1 - Params[1].y)));
    return float4(nb * lum * tint, 1);
}

static const float3 TREE_BAUBLES[6] = {
    float3(0.7, 0.02, 0.03), float3(0.9, 0.58, 0.14), float3(0.7, 0.02, 0.03),
    float3(0.8, 0.8, 0.84), float3(0.9, 0.58, 0.14), float3(0.04, 0.1, 0.48)
};

// One bauble: a glossy ball of radius Params[0].x (cm), its colour index Params[0].y, pattern Params[0].z, seed
// Params[0].w, with a ribbed gold cap and its loop on top. The shape faces the camera at the ball's front (its centre
// + toward x radius); +u is the picture's right, +v up.
float4 TreeBauble(ShapeIn i) {
    float R = Params[0].x;
    float3 U = normalize(AxisU.xyz), V = normalize(AxisV.xyz);
    float3 F = normalize(cross(V, U));
    float2 q = float2((i.uv.x * 2 - 1) * length(AxisU.xyz), (1 - i.uv.y * 2) * length(AxisV.xyz)) / R;
    float r2 = dot(q, q);
    bool cap = abs(q.x) < 0.2 && q.y > 0.9 && q.y < 1.1;
    float ring = abs(length(q - float2(0, 1.17)) - 0.065);
    bool loop = ring < 0.022 && q.y > 1.1;
    if (r2 > 1 && !cap && !loop) return 0;
    float z = (cap || loop) ? 0.3 : sqrt(saturate(1 - r2));
    float sd = SceneDepth(i.pos.xy);
    if (sd < i.depth + (1 - z) * R - 4) return 0;
    float ppc = PxPerCm(i);
    float3 L = min(SceneLight(i.pos.xy, max(R * ppc * 1.8, 4)), 2.2) * 0.62;
    float3 brass = float3(0.75, 0.55, 0.25);
    if (loop) return float4(brass * 0.45 * L, 1);
    if (cap) {
        // Its ribs, its round across the front, a darker lip at the ball.
        float rib = 0.8 + 0.2 * sin(q.x * 70);
        float round = 0.55 + 0.45 * sqrt(saturate(1 - (q.x / 0.2) * (q.x / 0.2)));
        float lip = q.y < 0.94 ? 0.6 : 1;
        return float4(brass * 0.75 * rib * round * lip * L, 1);
    }
    float3 n = normalize(q.x * U + q.y * V + z * F);
    float3 Ld = normalize(F * 0.8 + V * 0.55 - U * 0.3);
    float diff = saturate(dot(n, Ld));
    int k = (int)Params[0].y;
    float3 col = TREE_BAUBLES[k];
    bool metal = k == 1 || k == 3 || k == 4;
    float pat = Params[0].z, seed = Params[0].w;
    // A band or dots in the other gold or white.
    float3 trim = col.r > 0.8 && col.b < 0.2 ? float3(0.7, 0.02, 0.03) : float3(0.9, 0.58, 0.14);
    bool band = pat > 0.5 && pat < 1.5 && abs(q.y + 0.08 * q.x) < 0.13;
    if (band) col = trim;
    if (pat > 1.5 && pat < 2.5) {
        float2 g = frac(q * 2.6 + seed) - 0.5;
        if (length(g) < 0.17) col = float3(0.92, 0.9, 0.84);
    }
    float3 c = col * L * (metal ? 0.18 + 0.55 * diff : 0.26 + 0.85 * diff);
    // The ball's mirror: the scene beside it, squashed, at the rim more than the middle; metal mirrors all over.
    float fr = metal ? 0.3 + 0.5 * pow(1 - z, 2) : 0.06 + 0.45 * pow(1 - z, 3);
    float2 ruv = i.pos.xy * Screen.zw + float2(q.x, -q.y) * R * ppc * 3.5 * Screen.zw;
    // (its light more than its hue, so a gold ball on the green stays gold)
    float3 mir = SceneColor(ruv);
    c += lerp(dot(mir, float3(0.3, 0.59, 0.11)), mir, 0.25) * fr * col;
    // A window's soft highlight up on the lit side, a sharp glint in it, and a faint warm one low on the other side
    // (the tree's bulbs).
    float2 hq = Rot(q - float2(-0.34, 0.42), 0.6) / float2(0.24, 0.13);
    c += exp(-dot(hq, hq) * 1.6) * 1.1 * L;
    c += pow(saturate(dot(n, normalize(Ld + F))), 90) * 3.0 * L;
    float2 wq = (q - float2(0.42, -0.5)) / 0.22;
    c += exp(-dot(wq, wq) * 2) * float3(1, 0.7, 0.35) * 0.35 * L;
    // A darker rim, so the ball reads round on the green.
    c *= lerp(1, 0.55, smoothstep(0.82, 1, sqrt(r2)));
    return float4(c, 1);
}

// One bulb on the tree, added to the scene: core radius Params[0].x (cm), colour hash Params[0].y, palette Params[0].z,
// seed Params[0].w; the shape's half size is the glow's reach.
float4 TreeBulb(ShapeIn i) {
    float R = Params[0].x;
    float2 q = float2((i.uv.x * 2 - 1) * length(AxisU.xyz), (1 - i.uv.y * 2) * length(AxisV.xyz)) / R;
    float d = length(q);
    float3 col = BulbColor(Params[0].y, Params[0].z);
    float tw = 0.7 + 0.3 * sin(Time * (1.2 + 2.5 * Params[0].w) + Params[0].w * 40);
    float core = saturate(1.6 - d * 1.2);
    float glow = exp(-d * 0.9) * 0.55;
    // In a bright scene (day) the glow round the bulb and its white heart are smaller; at night they are full.
    float3 bg = SceneColorTex.Load(int3(i.pos.xy, 0)).rgb;
    float day = saturate(dot(bg, float3(0.3, 0.59, 0.11)) * 1.5);
    float3 c = col * (core * lerp(12, 7, day) + glow * lerp(3.2, 0.9, day)) * tw + core * core * lerp(4, 1.2, day);
    return float4(c, 1);
}

// The skirt's height (cm) over the floor at a point (x, y) from the trunk: a red cloth draped from the stand to its
// rim in soft folds, a fur trim round the rim. kind: 1 cloth, 2 trim.
float SkirtH(float2 p, float R, float hc, float tw, float seed, out float kind) {
    float r = length(p);
    float a = atan2(p.y, p.x);
    float wob = 1 + 0.05 * sin(a * 7 + seed * 6) + 0.03 * sin(a * 13 + seed * 2);
    float Rw = R * wob;
    kind = 0;
    if (r > Rw) return -1;
    float t = r / Rw;
    float fold = 0.5 + 0.5 * sin(a * 11 + seed * 9 + t * 2.5);
    float h = hc * pow(1 - t, 1.4) + 5 + fold * 7 * t;
    kind = 1;
    if (r > Rw - tw) {
        float u = (r - (Rw - tw)) / tw;
        float fur = sqrt(saturate(1 - (2 * u - 1) * (2 * u - 1)));
        h = max(h, tw * 0.55 * fur + 2 + 2 * Noise(float2(a * 60, r * 0.2)));
        kind = 2;
    }
    return h;
}

// The tree's skirt and stand, ray-marched against the scene. Row 0 the tree's foot (x, y, z) and the skirt's radius;
// row 1 the skirt's height at the stand, the trim's width, the stand's radius and height; row 2 x seed. The shape faces
// the camera at the skirt's front.
float4 TreeBase(ShapeIn i) {
    float3 foot = Params[0].xyz;
    float R = Params[0].w, hc = Params[1].x, tw = Params[1].y, pr = Params[1].z, ph = Params[1].w, seed = Params[2].x;
    float3 U = normalize(AxisU.xyz), V = normalize(AxisV.xyz);
    float3 F = normalize(cross(V, U));
    float3 dir = -F;
    float3 o = i.world;
    float len = R * 2.4, dt = len / 96;
    float t = 0;
    float kind = 0;
    bool hit = false;
    float3 p;
    for (int k = 0; k < 96; k++) {
        p = o + dir * t - foot;
        float rr = length(p.xy);
        if (rr < pr * (1 - 0.12 * saturate(p.z / ph)) && p.z < ph && p.z > -2) { kind = 3; hit = true; break; }
        float kk;
        float h = SkirtH(p.xy, R, hc, tw, seed, kk);
        if (h > 0 && p.z < h) { kind = kk; hit = true; break; }
        if (p.z < -2) break;
        t += dt;
    }
    if (!hit) return 0;
    if (SceneDepth(i.pos.xy) < i.depth + t - 6) return 0;
    float3 n;
    if (kind > 2.5) {
        n = normalize(float3(p.xy, 0.1 * length(p.xy)));
    } else {
        float e = 6, k1;
        float hx = SkirtH(p.xy + float2(e, 0), R, hc, tw, seed, k1) - SkirtH(p.xy - float2(e, 0), R, hc, tw, seed, k1);
        float hy = SkirtH(p.xy + float2(0, e), R, hc, tw, seed, k1) - SkirtH(p.xy - float2(0, e), R, hc, tw, seed, k1);
        n = normalize(float3(-hx / (2 * e), -hy / (2 * e), 1));
        // The rim's front face, where the march met the side of the cloth.
        if (abs(hx) > 30 || abs(hy) > 30) n = normalize(float3(p.xy, 20));
    }
    float3 Ld = normalize(F * 0.7 + float3(0, 0, 0.8) + U * 0.2);
    float diff = saturate(dot(n, Ld));
    float3 L = min(SceneLight(i.pos.xy, 14), 2.2) * 0.62;
    float3 c;
    if (kind > 2.5) {
        float z = p.z / ph;
        bool band = abs(z - 0.62) < 0.08 || abs(z - 0.9) < 0.06;
        float3 col = band ? float3(0.75, 0.52, 0.16) : float3(0.3, 0.05, 0.04);
        float sp = pow(saturate(dot(n, normalize(Ld + F))), band ? 30 : 12);
        c = col * L * (0.35 + 0.85 * diff) + sp * (band ? 1.6 : 0.5) * L;
    } else if (kind > 1.5) {
        float f = 0.8 + 0.2 * Noise(p.xy * 0.4);
        c = float3(0.6, 0.56, 0.5) * f * L * (0.45 + 0.6 * diff);
    } else {
        // Velvet: darker facing the light, a sheen at grazing angles.
        float ndv = saturate(dot(n, F));
        float3 col = float3(0.34, 0.035, 0.04);
        c = col * L * (0.35 + 0.65 * diff) + col * L * pow(1 - ndv, 3) * 0.35;
    }
    return float4(c, 1);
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
