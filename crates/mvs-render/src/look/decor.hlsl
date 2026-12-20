// Christmas decorations placed in world space by decor.rs. Solid pieces take the scene light before fog.
// Lamps shine over the weather.

// A single string pattern across the stages, including the wreath lamps.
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
float4 LightsBase(ShapeIn i, float reach, out float3 spill, out float kind) {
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
    // Reject empty rows before evaluating three lamps. The sockets, halo and spill have
    // different reaches. All bulb anchors lie between the top and the sag of this swag.
    float hang = tied ? gth * 0.45 : 0;
    float below = ztop - drop - hang - z;
    [branch] if (below < -reach * R || below > sg + reach * R) return 0;
    float L = a1 - a0;
    float t = (s - a0) / L;
    float d = abs(z - zw) / sqrt(1 + slope * slope);
    // The bulbs' run: the swag less a bow's reach at each end (tied), else the whole swag.
    float clr = tied ? min(gth * gbs * 3.3 + R * 0.5, L * 0.3) : 0;
    float Lin = L - 2 * clr;
    float nb = max(1, round(Lin / (R * spacing)));
    float bi = floor((s - a0 - clr) / Lin * nb);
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
    float4 c = LightsBase(i, 1, spill, kind);
    if (kind != 1) return 0;
    float ppc = PxPerCm(i);
    float3 L = SceneLight(i.pos.xy, max(Params[0].z * ppc * 1.5, 3)) * LitGain();
    return float4(c.rgb * L, c.a);
}

// The bulbs' glass and their glow round them (over the weather: they shine whatever the time).
float4 LightsGlow(ShapeIn i) {
    float3 spill;
    float kind;
    float4 c = LightsBase(i, 7, spill, kind);
    if (kind == 2) return c;
    if (kind == 1) return 0;
    return float4(c.rgb, c.a * 0.3);
}

// The bulbs' light on the surfaces right behind them (drawn with blend "add", over the weather).
float4 LightsSpill(ShapeIn i) {
    float3 spill;
    float kind;
    LightsBase(i, 11, spill, kind);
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
    if (style == 2) {
        if (Bow(p - float2(0, 0.2), 0.83, velvet, float2(0.49, -0.95), bow))
            return float4(bow.rgb * clamp(SceneLight(i.pos.xy, 8), 0.38, 1.32), bow.a);
        return 0;
    }
    float3 lit = clamp(SceneLight(i.pos.xy, 8), 0.38, 1.32);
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

// Coverage of a stripe over a pixel. Integrate both edges together so a distant stripe
// narrower than a pixel fades instead of snapping from full brightness to nothing.
float Stripe(float distance, float halfWidth, float pixel) {
    return saturate((halfWidth - distance) / pixel + 0.5) - saturate((-halfWidth - distance) / pixel + 0.5);
}

// The box's surface in its own axes. Row 0 is its foot and yaw, row 1 its half extents, height and paper.
float4 RecolorBox(ShapeIn i) {
    float3 p = SceneWorld(i.pos.xy, i.pos.xy * Screen.zw) - Params[0].xyz;
    float2 xy = Rot(p.xy, -radians(Params[0].w));
    float3 dim = Params[1].xyz;
    // Take derivatives before rejecting the background. At depth discontinuities the other
    // pixel can be on another prop or the sky, so bound the footprint by the box projection.
    float unit = rcp(max(PxPerCm(i) * dim.z, 1));
    float3 pixel = clamp(fwidth(float3(xy, p.z) / dim.z), unit * 0.85, unit * 3);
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
    float across = abs(uv.x) > abs(uv.y) ? pixel.y : pixel.x;
    float2 footprint = float2(across, pixel.z) * 3.5;
    float motif;
    if (k == 1) {
        float x = Stripe(cell.x, 0.065, footprint.x);
        float y = Stripe(cell.y, 0.065, footprint.y);
        motif = x + y - x * y;
    } else {
        motif = saturate((0.21 - cell.x - cell.y) / (footprint.x + footprint.y) + 0.5);
    }
    // Fade to the average ink coverage when a repeat is only a few pixels wide.
    motif = lerp(motif, k == 1 ? 0.2431 : 0.0882, smoothstep(0.18, 0.5, max(footprint.x, footprint.y)));
    paper = lerp(paper, gold, motif * 0.14);
    float2 side = abs(xy) / dim.z;
    float d = min(side.x, side.y);
    float band = Stripe(d, 0.068, side.x < side.y ? pixel.x : pixel.y);
    float belt = abs(h - 0.56);
    band = max(band, Stripe(belt, 0.068, pixel.z));
    d = min(d, belt);
    float3 col = lerp(paper, silk * (0.72 + 0.55 * smoothstep(0.01, 0.08, d)), band);
    col *= 1 - 0.56 * Stripe(abs(h - 0.77), 0.022, pixel.z);
    col = lerp(col, silk, Stripe(abs(h - 0.81), 0.016, pixel.z));
    float3 base = BaseColorTex.Load(int3(i.pos.xy, 0)).rgb;
    float3 sc = SceneColorTex.Load(int3(i.pos.xy, 0)).rgb;
    float3 weights = float3(0.3, 0.59, 0.11);
    float light = dot(sc, weights) / max(dot(base, weights), 0.035);
    return float4(col * clamp(light, 0.36, 1.28), 1);
}
