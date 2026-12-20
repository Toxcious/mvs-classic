// Christmas decorations placed in world space by decor.rs. Solid pieces take the scene light before fog.
// Lamps and the tree topper shine over the weather.

// A single string pattern across the stages, including the tree and wreath lamps.
float3 BulbColor(float index) {
    float k = frac(floor(index) * 0.25);
    if (k < 0.25) return float3(1, 0.063, 0.036);
    if (k < 0.5) return float3(0.085, 0.72, 0.18);
    if (k < 0.75) return float3(1, 0.57, 0.14);
    return float3(0.115, 0.31, 0.88);
}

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

// Folded satin with a gold selvedge and a round brass clasp. Mirror the two loops about the knot.
bool Bow(float2 q, float B, float3 c, float2 tail, out float4 col) {
    float2 p = float2(abs(q.x), q.y) / B;
    float3 gold = float3(1, 0.53, 0.09);
    col = 0;
    float r = length(p);
    if (r < 0.235) {
        float shine = saturate(1 - length(q / B - float2(-0.07, 0.08)) * 7);
        col = float4(gold * (0.55 + 1.6 * saturate(1 - r * 4) + 0.8 * step(0.18, r)) + shine * 2, 1);
        return true;
    }
    float2 loopPos = Rot(p, -0.29);
    float x = loopPos.x;
    float width = 0.12 + 0.36 * saturate(x * 1.25);
    float y = loopPos.y / width;
    float edge = max(abs(y), length(float2(max(0, x - 0.76) / 0.34, y)));
    if (x > 0 && edge < 1) {
        float crease = smoothstep(-0.45, 0.16, y) * (1 - smoothstep(0.16, 0.65, y));
        float sheen = saturate(1 - abs(x - 0.74 + y * 0.09) * 4);
        float3 silk = c * (0.52 + 0.45 * x + 0.34 * y + sheen * 0.55 - 0.44 * crease);
        col = float4(lerp(silk, gold * (0.98 + y * 0.55), smoothstep(0.8, 0.95, edge)), 1);
        return true;
    }
    float t = q.y / tail.y;
    float u = (p.x - tail.x / B * t * (1.45 - 0.45 * t)) / (0.13 + 0.13 * saturate(t));
    if (t > 0 && t < 0.8 + 0.18 * abs(u) && abs(u) < 1) {
        float fold = 0.64 + 0.28 * sin(t * 9 + u) + 0.23 * u;
        col = float4(lerp(c, gold, smoothstep(0.65, 0.9, abs(u))) * fold, 1);
        return true;
    }
    return false;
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

// Lights: row 0 span, sag, bulb radius, seed; row 1 bulb spacing (radii), reserved, twinkle 0..1, glow 0..1; row 4
// the garland the string is wound into (x 1, y its thickness, z its bow size, w its sag; x 0 for a string alone): the
// string then follows the garland's swags, its sockets come out of the garland's underside, its wire is hidden in it,
// and its bulbs hang in the open middle of each swag, clear of the bows at the anchors.
float4 LightsBase(ShapeIn i, out float3 spill, out float kind) {
    spill = 0;
    kind = 0;
    float span = Params[0].x, sagBase = Params[0].y, R = Params[0].z, seed = Params[0].w;
    float spacing = max(Params[1].x, 3), twk = Params[1].z, glowAmt = Params[1].w;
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
        float3 c = BulbColor(b + k + floor(seed * 10));
        float tw = 1 - 0.5 * twk * (0.5 + 0.5 * sin(Time * (0.8 + 1.6 * h2) + h * 40));
        float2 q = Rot(float2(s - yb, z - zwb), (h2 - 0.5) * (tied ? 0.3 : 0.5));
        // Ribbed brass cap and a pear-shaped glass globe. The spill follows the bulb's tilt.
        q /= R * 0.91;
        float2 p = (q + float2(0, 1.53)) / float2(1, 1.08);
        float r2 = dot(p, p);
        spill += c * tw * exp(-r2 * 0.13);
        if (abs(q.x) < 0.46 && q.y < 0 && q.y > -0.61) {
            float ridge = 0.45 + 0.55 * smoothstep(0.24, 0.46, -q.y);
            glass = float4(float3(0.94, 0.51, 0.12) * ridge * (1 - abs(q.x + 0.11)), 1);
            kind = 1;
            continue;
        }
        float weight = exp(-r2 * 0.51) * (0.32 + glowAmt) * tw;
        halo += weight;
        haloCol += c * weight;
        p.x *= 1.04 + 0.19 * p.y;
        float radius = length(p);
        if (radius < 1) {
            float core = exp(-radius * radius * 3);
            float glint = saturate(1 - length(p - float2(-0.36, 0.4)) * 3.2);
            float rim = smoothstep(0.74, 1, radius);
            float3 lit = c * (0.78 + 1.24 * core - 0.53 * rim) * tw;
            glass = float4(lit + float3(1, 0.94, 0.78) * (0.35 * core * core + 0.74 * glint), 1);
            kind = 2;
        }
    }
    if (halo > 0) col = float4(haloCol / halo * 1.14, saturate(halo));
    if (!tied && d < max(1.2, R * 0.1)) { col = float4(0.02, 0.07, 0.03, 1); kind = 1; }
    if (glass.a > 0) col = glass;
    if (glass.a > 0 && kind == 0) kind = 1;
    return col;
}

// Wide velvet loops with a turned-under edge, forked tails and a polished bell at the knot.
float4 GarlandBow(float2 q, float3 dye) {
    float x = abs(q.x);
    float2 bell = q / 0.275;
    float r2 = dot(bell, bell);
    if (r2 < 1) {
        float shine = saturate(1 - length(bell - float2(-0.3, 0.42)) * 2.2);
        float3 brass = lerp(float3(0.42, 0.12, 0.016), float3(1.6, 0.94, 0.19),
                            saturate(0.78 + bell.y * 0.65 - r2 * 0.58));
        if (abs(bell.y + 0.27 - bell.x * bell.x * 0.22) < 0.085 && x < 0.21) brass *= 0.26;
        return float4(brass + shine * 1.8, 1);
    }
    float u = x / 1.21;
    float v = (q.y - 0.29 * u) / (0.135 + 0.87 * u - 0.23 * u * u);
    float edge = v * v + pow(saturate(u), 5);
    if (u < 1 && edge < 1) {
        float crease = abs(v + 0.13 - u * 0.25);
        float fold = smoothstep(0.02, 0.36, crease) + 0.55 * u;
        float light = (0.35 + 0.73 * fold) * (0.76 + 0.42 * v);
        if (v < -0.22 && u > 0.59 && edge < 0.76) light *= 0.46;
        return float4(dye * light + float3(0.26, 0.09, 0.042) * smoothstep(0.67, 1, edge), 1);
    }
    float t = -q.y;
    float tail = (x - 0.47 * t - 0.07 * sin(t * 4)) / (0.18 + 0.1 * saturate(t));
    if (t > 0 && abs(tail) < 1 && t < 1.36 + abs(tail) * 0.32 - tail * 0.12)
        return float4(dye * (0.54 + 0.28 * cos(t * 6 + tail)) * smoothstep(0, 0.63, t), 1);
    return 0;
}

// Garland: row 0 span, sag, thickness, seed; row 1 bows (0 none, 1 ends, 2 some, 3 every anchor), berries 0..1,
// cones 0..1, frost 0..1; row 2 bow colour (0 red, 1 gold, 2 white, 3 green), bow size, 0, 0.
float4 GarlandBase(ShapeIn i, out float shadow) {
    float span = Params[0].x, sagBase = Params[0].y, th = Params[0].z, seed = Params[0].w;
    float bows = Params[1].x, berries = Params[1].y, cones = Params[1].z, frost = Params[1].w;
    float3 bowc = BOWS[(int)clamp(Params[2].x, 0, 3)] * float3(0.68, 0.88, 0.76);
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
    shadow = (s >= 0 && s <= w) ? 1 - smoothstep(0.85, 1.96, abs(dn / th + 0.52)) : 0;
    for (int e = 0; e <= 1; e++) {
        float ka = k + e;
        float ax = e == 0 ? a0 : a1;
        float hb = Hash(float2(ka, seed + 5.3));
        bool end = ka <= 0 || ka >= n;
        // (4: every anchor but the last end, for a line that the next one carries on: its joint has one bow)
        bool on = bows > 3.5 ? ka < n : (bows > 2.5 || (bows > 0.5 && end) || (bows > 1.5 && hb < 0.35));
        if (!on) continue;
        float B = th * bowSize * (1.99 + 0.28 * Hash(float2(ka, seed + 6.1)));
        if (ka <= 0 && bows < 3.5) ax += B * 0.45;
        if (ka >= n) ax -= B * 0.45;
        float2 offset = float2(s - ax, z - (ztop - th)) / B;
        if (length(offset) > 2) continue;
        float4 bow = GarlandBow(Rot(offset, (hb - 0.5) * 0.32), bowc);
        if (bow.a > 0) return bow;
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
    // Staggered fans of fir tips. The back rank breaks the outline, the shorter
    // sprays in front catch the light along their upper folds.
    float y = dn / th;
    if (abs(y) > 1.84) return 0;
    float x = s / th;
    float3 pine = float3(0.006, 0.065, 0.043);
    float cover = 1 - smoothstep(0.88, 1.09, abs(y));
    float row = abs(y - 0.14);
    for (int j = 0; j < 3; j++) {
        float lane = x / 1.22 - row * 0.93 + j * 0.41 + seed + step(0.14, y) * 0.36;
        float h = Hash(float2(floor(lane), seed + j * 13 + step(0.14, y)));
        float leaf = abs(frac(lane) - 0.5) * 2;
        float tip = 1.31 + h * 0.34 - j * 0.44 - 0.51 * leaf * leaf;
        float mask = smoothstep(-0.1, 0.1, tip - row);
        float light = saturate(0.43 + 0.27 * y + 0.18 * h + 0.1 * j - 0.29 * leaf);
        float3 spray = lerp(float3(0.005, 0.041, 0.03), float3(0.063, 0.226, 0.097), light * light);
        float snow = (1 - smoothstep(0, 0.12, tip - row)) * saturate(y) * frost;
        pine = lerp(pine, spray + snow * float3(0.29, 0.38, 0.45), mask);
        cover = max(cover, mask);
    }
    // A narrow strand of gold-edged ribbon winds behind the lower boughs.
    float band = abs(frac((x + 0.54 * y + 0.34 * y * y * y) / 7.9 + seed) - 0.5) * 7.9;
    float roll = saturate(1 - y * y * 0.67);
    float3 silk = lerp(bowc, float3(1, 0.59, 0.12), smoothstep(0.13, 0.32, band));
    pine = lerp(pine, silk * (0.18 + 0.59 * roll), (1 - smoothstep(0.26, 0.43, band)) * saturate(roll * 1.7));
    return float4(pine, cover);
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

// Keep the stage's colour cast on cloth and foliage, even under a strong coloured light.
// Limit bright reflections picked up from windows and sky around the edge of a prop.
float3 TrimLight(float3 light) {
    float3 key = clamp(light, 0.13, 1.26);
    float ambient = dot(key, float3(0.3, 0.59, 0.11));
    return lerp(key, ambient, 0.18) * 0.81 + 0.045;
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
    return float4(spill * base * sp * 0.9 * Near(i, Params[0].z * 4), 1);
}

float4 Garland(ShapeIn i) {
    float sh;
    float4 c = GarlandBase(i, sh);
    float th = Params[0].z;
    // (the scene's light read only where the garland draws: most of the shape is its shadow or nothing)
    float3 L = 0;
    if (c.a > 0) L = SceneLight(i.pos.xy, max(th * PxPerCm(i) * 1.3, 3)) * LitGain();
    L = TrimLight(L);
    if (c.a >= 1) return float4(c.rgb * L, 1);
    // Project the curved body onto nearby surfaces only.
    float near = Near(i, th * 3);
    float dark = (Params[3].y > 0 ? Params[3].y : 0.45) * sh * near;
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

// A wreath hung on a wall. The placed square is the front of its bounding box. Trace the sight line
// through the evergreen ring and the glass ornaments in local coordinates, in units of its half width.
float4 PineWreath(ShapeIn i, float2 p, float3 velvet) {
    float3 u = normalize(AxisU.xyz), v = normalize(AxisV.xyz);
    float3 front = normalize(cross(v, u));
    float3 ray = normalize(i.world - CameraOrigin.xyz);
    float3 dir = float3(dot(ray, u), dot(ray, v), dot(ray, front));
    float3 o = float3(p, 0.36);
    float unit = length(AxisU.xyz);
    float limit = (SceneDepth(i.pos.xy) - i.depth) * length(i.world - CameraOrigin.xyz) / (i.depth * unit);
    float3 key = TrimLight(SceneLight(i.pos.xy, max(unit * PxPerCm(i) * 0.18, 3)));
    velvet *= float3(0.49, 0.75, 0.61);
    float4 ribbon;
    if (Bow(Rot(p - float2(-0.06, -0.5), 0.08), 0.36, velvet, float2(0.22, -0.48), ribbon))
        return float4(ribbon.rgb * key * 0.68, 1);

    // Vary the ends of the sprays around the ring. Their round cross section catches the light from above.
    float t = 0;
    float3 col = 0;
    float alpha = 0;
    [loop]
    for (int j = 0; j < 12 && t < min(limit, 0.82); j++) {
        float3 q = o + dir * t;
        float r = length(q.xy);
        float2 radial = q.xy / max(r, 0.001);
        float3 n = q - float3(radial * 0.614, 0);
        float d = length(n);
        float needles = Noise(q.xy * 34 + q.z * 6);
        float tip = Noise(radial * 13 + r * 3);
        float gap = d - (0.165 + 0.11 * tip + 0.071 * needles);
        if (gap < 0.005) {
            n /= max(d, 0.001);
            float light = saturate(dot(n, float3(-0.4, 0.65, 0.63)));
            col = lerp(float3(0.011, 0.042, 0.024), float3(0.061, 0.193, 0.077), light * needles + 0.25 * tip);
            float wrap = cos(atan2(q.y, q.x) * 9 + (r - 0.61) * 5 + q.z * 3);
            if (wrap > 0.94) col = velvet * (0.35 + light * 0.6);
            col *= key;
            alpha = 1;
            break;
        }
        t += max(0.009, gap * 0.81);
    }
    // The nearest ornament and lamp in each angular sector. The lights sit among the needles.
    float sector = atan2(p.y, p.x) * 1.909859;
    for (int k = 0; k < 2; k++) {
        float b = floor(sector + 0.5 - k * 0.5) + k * 0.5;
        float a = b * 0.523599;
        float2 axis = float2(cos(a), sin(a));
        float3 center = float3(axis * (0.614 + 0.085 * sin(a * 5)), 0.248);
        float3 offset = o - center;
        float along = -dot(offset, dir);
        float3 closest = offset + dir * along;
        float radius = k == 0 ? 0.069 : 0.036;
        float disc = radius * radius - dot(closest, closest);
        float hit = along - sqrt(max(disc, 0));
        if (disc >= 0 && hit < min(t, limit)) {
            float3 normal = (offset + dir * hit) / radius;
            float shine = pow(saturate(dot(normal, float3(-0.38, 0.45, 0.808))), 16);
            float3 glass = frac(b * 0.5) == 0 ? velvet : float3(0.68, 0.38, 0.085);
            col = k == 0 ? glass * key * (0.57 + 0.43 * normal.y) + 0.64 * key * shine : 0.95 * BulbColor(b) + 0.06;
            t = hit;
            alpha = 1;
        }
        if (k == 1 && alpha > 0) col += BulbColor(b) * exp(-dot(closest, closest) * 154) * 0.17;
    }
    if (alpha == 0) {
        float shadow = abs(length(p + float2(0, 0.08)) - 0.614);
        alpha = (1 - smoothstep(0.13, 0.39, shadow)) * Near(i, unit * 0.9) * 0.55;
    }
    return float4(col, alpha);
}

// Row 0 selects a wreath, pennant, parcel bow, festoon or 3D wreath, then its colour,
// number of spans and seed. All distances below are fractions of the placed half axes.
float4 HolidayTrim(ShapeIn i) {
    float2 p = (i.uv - 0.5) * float2(2, -2);
    float style = Params[0].x;
    float3 velvet = BOWS[(int)Params[0].y];
    float3 gold = float3(1, 0.57, 0.13);
    float4 bow;
    if (style == 4) return PineWreath(i, p, velvet);
    if (style == 3) {
        float s = i.uv.x * Params[0].z;
        float t = frac(s);
        float y = 0.84 - 4.5 * t * (1 - t);
        float2 q = float2((frac(s * 13) - 0.5) / 13, p.y - y);
        float b = t - q.x;
        q.y = p.y - (0.84 - 4.5 * b * (1 - b)) + 0.18;
        q.x *= length(AxisU.xyz) * 2 / (Params[0].z * length(AxisV.xyz));
        float r = length(q);
        float tw = 0.9 + 0.1 * sin(Time * 1.7 + floor(s * 13) * 7);
        float3 lamp = BulbColor(s * 13);
        if (r < 0.093) return float4((lamp * 1.05 + 0.095) * tw, 1);
        if (abs(p.y - y) < 0.045 || (abs(q.x) < 0.035 && q.y > 0 && q.y < 0.19))
            return float4(0.018, 0.058, 0.043, 0.88);
        return float4(lamp * 2, 0.16 * exp(-r * 5.8) * tw);
    }
    float3 lit = clamp(SceneLight(i.pos.xy, 8), 0.38, 1.32);
    if (style == 2) {
        if (Bow(p - float2(0, 0.2), 0.83, velvet, float2(0.49, -0.95), bow))
            return float4(bow.rgb * lit, bow.a);
        return 0;
    }
    if (style == 1) {
        float d = p.y + 0.98 - 0.36 * abs(p.x);
        if (d < 0) return 0;
        float fold = 0.74 + 0.16 * sin(8 * p.x) + 0.1 * cos(13 * p.x);
        float3 cloth = velvet * fold;
        if (abs(d - 0.09) < 0.032 || abs(abs(p.x) - 0.89) < 0.045 || p.y > 0.92) cloth = gold;
        float2 q = float2(p.x, (p.y + 0.19) * length(AxisV.xyz) / length(AxisU.xyz));
        float a = atan2(q.y, q.x);
        float sector = (frac(a * 0.95493 + 0.5) - 0.5) * 1.0472;
        float2 flake = length(q) * float2(cos(sector), abs(sin(sector)));
        if ((flake.y < 0.047 && flake.x < 0.65) ||
            (abs(flake.y - flake.x + 0.29) < 0.059 && flake.x < 0.49)) cloth = gold;
        return float4(cloth * lit, 1);
    }
    if (Bow(p - float2(0, -0.48), 0.42, velvet, float2(0.24, -0.5), bow))
        return float4(bow.rgb * lit, 1);
    float angle = atan2(p.y, p.x);
    float radius = length(p);
    float a = angle * 3.81972;
    float2 bead = float2((frac(a + 0.5) - 0.5) * 0.19, radius - 0.65 - 0.083 * cos(round(a) * 2.2));
    float r = length(bead);
    if (r < 0.05) return float4(BulbColor(round(a)) * 3.2 + 0.35, 1);
    float leaf = Noise(p * 23 + Params[0].w);
    float edge = abs(radius - 0.65) + 0.04 * sin(a * 6 + radius * 9) - 0.11 * leaf;
    if (edge > 0.19) return 0;
    float3 pine = lerp(float3(0.005, 0.061, 0.04), float3(0.04, 0.36, 0.14), leaf);
    if (cos(angle * 10 + radius * 7) > 0.82) pine = velvet * (0.57 + 0.5 * leaf);
    return float4(pine * lit + BulbColor(round(a)) * 0.7 * exp(-r * 14), 1);
}

// The box's surface in its own axes. Row 0 is its foot and yaw, row 1 its half extents, height and paper.
float4 RecolorBox(ShapeIn i) {
    float3 p = SceneWorld(i.pos.xy, i.pos.xy * Screen.zw) - Params[0].xyz;
    float2 xy = Rot(p.xy, -radians(Params[0].w));
    float3 dim = Params[1].xyz;
    if (any(abs(xy) > dim.yx) || p.z < -2 || p.z > dim.z) return 0;
    float2 uv = xy / dim.yx;
    float h = p.z / dim.z;
    float face = abs(uv.x) > abs(uv.y) ? xy.y : xy.x;
    float2 st = float2(face, p.z) / dim.z;
    float k = Params[1].w;
    float3 paper = k < 1 ? float3(0.58, 0.012, 0.03) : k < 2 ? float3(0.008, 0.145, 0.095)
                 : k < 3 ? float3(0.85, 0.68, 0.43) : float3(0.026, 0.08, 0.23);
    float3 gold = float3(1, 0.58, 0.12);
    float3 silk = k == 2 ? float3(0.7, 0.018, 0.035) : gold;
    float2 cell = abs(frac(st * 3.5 + 0.5) - 0.5);
    float motif = k == 1 ? step(min(cell.x, cell.y), 0.065)
                         : step(cell.x + cell.y, 0.21);
    paper = lerp(paper, gold, motif * 0.14);
    float d = min(abs(xy.x), abs(xy.y)) / dim.z;
    if (h < 0.84) d = min(d, abs(h - 0.56));
    float3 col = d < 0.068 ? silk * (0.72 + 0.55 * smoothstep(0.01, 0.08, d)) : paper;
    if (abs(h - 0.77) < 0.022) col *= 0.44;
    if (abs(h - 0.81) < 0.016) col = silk;
    float3 base = BaseColorTex.Load(int3(i.pos.xy, 0)).rgb;
    float3 sc = SceneColorTex.Load(int3(i.pos.xy, 0)).rgb;
    float3 weights = float3(0.3, 0.59, 0.11);
    float light = dot(sc, weights) / max(dot(base, weights), 0.035);
    return float4(col * clamp(light, 0.36, 1.28), 1);
}

// Darken only mint foliage inside the crown, preserving the stage's shading and highlights.
float4 TreeTint(ShapeIn i) {
    float3 p = SceneWorld(i.pos.xy, i.pos.xy * Screen.zw) - Params[0].xyz;
    float h = p.z / Params[0].w;
    if (h < 0.07 || h > 1.04 || length(p.xy) > Params[1].x * (1.2 - 0.87 * h)) return 0;
    float3 base = BaseColorTex.Load(int3(i.pos.xy, 0)).rgb;
    if (base.g < base.r + 0.02 || base.b > base.g * 1.35) return 0;
    float3 pine = SceneColorTex.Load(int3(i.pos.xy, 0)).rgb * Params[1].yzw;
    float luma = dot(pine, float3(0.3, 0.59, 0.11));
    return float4(lerp(pine, luma, 0.24) * float3(0.96, 0.77, 0.64), 1);
}

// Six overlapping skirts of branches. The rounded front of each tier bends the ribbon and the snow line.
// Row 0 gives the foot and height. Row 1 gives the radius.
float4 Fir(ShapeIn i) {
    float3 p = i.world - Params[0].xyz;
    float h = p.z / Params[0].w;
    float x = -p.y / Params[1].x;
    float3 light = clamp(SceneLight(i.pos.xy, 12), 0.42, 1.28);
    float3 key = lerp(light, float3(0.8, 0.86, 0.92), 0.46);
    for (int k = 0; k < 6; k++) {
        float top = 1 - k * 0.123;
        float t = (top - h) / (0.255 + k * 0.01);
        if (t < 0 || t > 1.1) continue;
        float radius = 0.24 + 0.15 * k;
        float u = x / radius;
        float edge = sqrt(saturate(1 - u * u));
        float tuft = cos(u * (9 + k * 3) + k * 7);
        float hem = 0.88 + 0.115 * edge + 0.045 * tuft + 0.018 * sin(u * 53);
        float w = t * (0.57 + 0.5 * t) + 0.023 * sin(t * 43 + k);
        if (abs(u) > w || t > hem) continue;
        float nx = u / max(w, 0.01);
        float nz = sqrt(saturate(1 - nx * nx));
        float diffuse = saturate(0.2 + 0.57 * nz - 0.31 * nx + 0.09 * tuft);
        float needles = Noise(float2(u * 48 - t * nx * 9, t * 13));
        float3 pine = lerp(float3(0.003, 0.045, 0.052), float3(0.022, 0.31, 0.19), diffuse);
        pine *= (0.73 + needles * 0.45) * (k == 0 ? 1 : smoothstep(0.4, 0.95, t) + 0.23);
        float snow = smoothstep(0.01, 0.055, t - hem + 0.115 + 0.04 * needles);
        float3 ice = lerp(float3(0.27, 0.52, 0.67), float3(0.79, 0.89, 0.94), diffuse);
        float3 col = lerp(pine, ice * (1 - 0.45 * smoothstep(hem - 0.07, hem, t)), snow);
        float band = abs(t - 0.71 - 0.09 * nx * (k % 2 == 0 ? 1 : -1) - 0.045 * nz);
        if (band < 0.044) {
            col = band > 0.029 ? float3(1, 0.53, 0.07) : float3(0.52, 0.006, 0.019);
            col *= 0.6 + diffuse;
        }
        return float4(col * key, 1);
    }
    if (abs(x) < 0.079 && h >= 0.057 && h < 0.26) return float4(float3(0.095, 0.037, 0.017) * key, 1);
    return 0;
}

static const float3 TREE_BAUBLES[6] = {
    float3(0.92, 0.015, 0.02), float3(1, 0.54, 0.07), float3(0.7, 0.02, 0.03),
    float3(0.8, 0.8, 0.84), float3(0.65, 0.38, 0.08), float3(0.04, 0.1, 0.48)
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
    L = TrimLight(L);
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
    float3 col = TREE_BAUBLES[k] * 0.73;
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

// One bulb on the tree, added to the scene: radius Params[0].x (cm), lamp index Params[0].y,
// seed Params[0].w; the shape's half size is the glow's reach.
float4 TreeBulb(ShapeIn i) {
    float R = Params[0].x;
    float2 q = float2((i.uv.x * 2 - 1) * length(AxisU.xyz), (1 - i.uv.y * 2) * length(AxisV.xyz)) / R;
    float d = length(q);
    float3 col = BulbColor(Params[0].y);
    float tw = 0.7 + 0.3 * sin(Time * (1.2 + 2.5 * Params[0].w) + Params[0].w * 40);
    float core = saturate(1.36 - d * 1.17);
    float glow = exp(-d * 1.14) * 0.34;
    // In a bright scene (day) the glow round the bulb and its white heart are smaller; at night they are full.
    float3 bg = SceneColorTex.Load(int3(i.pos.xy, 0)).rgb;
    float day = saturate(dot(bg, float3(0.3, 0.59, 0.11)) * 1.5);
    float3 c = col * (core * lerp(2.05, 1.65, day) + glow * lerp(0.95, 0.54, day)) * tw + core * core * lerp(0.52, 0.29, day);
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
// the camera at the skirt's front. With a mesh trunk (zero stand radius), follow the camera ray to its foot.
float4 TreeBase(ShapeIn i) {
    float3 foot = Params[0].xyz;
    float R = Params[0].w, hc = Params[1].x, tw = Params[1].y, pr = Params[1].z, ph = Params[1].w, seed = Params[2].x;
    float3 U = normalize(AxisU.xyz), V = normalize(AxisV.xyz);
    float3 F = normalize(cross(V, U));
    float3 dir = pr == 0 ? normalize(i.world - CameraOrigin.xyz) : -F;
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
    float depthStep = pr == 0 ? i.depth / length(i.world - CameraOrigin.xyz) : 1;
    if (SceneDepth(i.pos.xy) < i.depth + t * depthStep - 6) return 0;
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
        c = float3(0.37, 0.315, 0.24) * f * L * (0.45 + 0.6 * diff);
    } else {
        // Velvet: darker facing the light, a sheen at grazing angles.
        float ndv = saturate(dot(n, F));
        float3 col = float3(0.23, 0.024, 0.027);
        c = col * L * (0.35 + 0.65 * diff) + col * L * pow(1 - ndv, 3) * 0.35;
    }
    return float4(c, 1);
}

float4 Star(ShapeIn i) {
    float2 p = (i.uv - 0.5) * 2;
    p.y = -p.y;
    float a = atan2(p.x, p.y);
    float r = length(p);
    float sector = abs(frac(a * 0.795775 + 0.5) - 0.5) * 1.256637;
    float edge = 0.149 / cos(1.256637 - sector);
    float3 gold = float3(1, 0.61, 0.135);
    float pulse = 0.85 + 0.15 * sin(Time * 2.1);
    if (r < edge) {
        float face = 1 - r / edge;
        // Each point's two faces, a ridge down its middle.
        float ridge = sin(a * 5) > 0 ? 1.0 : 0.72;
        return float4(gold * (1.05 + 1.65 * face * pulse) * ridge + face * face * 0.44, 1);
    }
    float glow = exp(-(r - edge) * 10);
    return float4(gold * 1.35 * pulse, glow * 0.39);
}
