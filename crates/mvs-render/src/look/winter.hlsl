// (the port's own) A stage's winter hazards (`winter.rs`, Frostfall Village's): the icicles on their eaves, falling and
// shattering; the sleigh crossing the sky in silhouette with its lantern and a trail of sparkles; its wrapped present
// falling and popping open; and the blizzard's pass (flakes of its own where the snow weather does not fall, and a
// gust streak or two). The beta has none of them.
//
// Every shape reads its own Params[0]:
//   Icicle:  its state (0 hanging, 1 shaking, 2 fallen: a stub at the eave, 3 the falling icicle alone), its growth
//            (0..1) or seconds shaking, a seed (0..1), its full length (cm).
//   IceBits: the seconds since it shattered, a seed.
//   Sleigh:  its way on the quad (+1 / -1), the seconds since it came in sight, how far behind the sleigh the quad's
//            middle is (cm on the fighters' plane), its place along its way (cm: the sparkles stay where they fell).
//   Present: the seconds since it dropped, a seed (its paper).
//   Pop:     the seconds since it opened, a seed.
// The blizzard's pass reads Params[0]: the flakes' drift offset (UE Y, cm), their slant (0..1), thickening (0..1),
// the way it blows (UE Y); Params[1]: its strength (0..1), the seconds since its tell began, 1 while it is the tell,
// how much of its own flakes it draws (0..1: none where the snow weather falls).

static const float3 ICE = float3(0.70, 0.88, 1.0);
static const float3 SIL = float3(0.025, 0.03, 0.055);
static const float3 MOON = float3(0.32, 0.38, 0.52);
static const float3 WARM = float3(1.0, 0.62, 0.26);
static const float3 PAPERS[4] = {
    float3(0.62, 0.05, 0.06), float3(0.05, 0.36, 0.14), float3(0.08, 0.16, 0.55), float3(0.75, 0.52, 0.10)};
static const float3 RIBBONS[4] = {
    float3(0.95, 0.80, 0.35), float3(0.85, 0.08, 0.08), float3(0.95, 0.95, 0.92), float3(0.70, 0.08, 0.10)};

// A shape's local point (cm, x right along +AxisU, y up along +AxisV) and its half sizes.
float2 Local(ShapeIn i, out float2 half) {
    half = float2(length(AxisU.xyz), length(AxisV.xyz));
    return float2((i.uv.x * 2 - 1) * half.x, (1 - 2 * i.uv.y) * half.y);
}

float SdSeg(float2 p, float2 a, float2 b, float r) {
    float2 pa = p - a, ba = b - a;
    float h = saturate(dot(pa, ba) / dot(ba, ba));
    return length(pa - ba * h) - r;
}

float SdBox(float2 p, float2 c, float2 h, float r) {
    float2 q = abs(p - c) - h + r;
    return length(max(q, 0)) + min(max(q.x, q.y), 0) - r;
}

float SdEllipse(float2 p, float2 c, float2 r) {
    return (length((p - c) / r) - 1) * min(r.x, r.y);
}

float2 Rot(float2 p, float a) {
    float s = sin(a), c = cos(a);
    return float2(p.x * c - p.y * s, p.x * s + p.y * c);
}

// ---------------------------------------------------------------------------------------------------------------
// Icicles.

// An icicle's distance (cm) at p: a tapering spike hanging from (x0, root), `len` long, `w` wide at its root, its
// sides rippled a little.
float Spike(float2 p, float x0, float root, float len, float w, float seed) {
    float t = (root - p.y) / max(len, 1);
    if (t < 0 || t > 1) {
        return max(abs(p.x - x0) - w, max(p.y - root, root - len - p.y));
    }
    float hw = w * pow(1 - t, 1.3) * (1 + 0.12 * sin(t * 19 + seed * 9)) + 0.3;
    return abs(p.x - x0) - hw;
}

// An icicle's ice over the scene behind it: the scene bent and tinted through it, a bright streak down one side and
// its rim catching the light.
float4 IceShade(ShapeIn i, float d, float x, float hw, float aa, float shimmer) {
    float a = smoothstep(aa, -aa, d);
    if (a <= 0) {
        return 0;
    }
    float2 uv = i.pos.xy * Screen.zw;
    float u = x / max(hw, 0.5);
    float3 bg = SceneColor(uv + float2(u * 0.004, 0.002));
    // (a cool body that reads on the snow behind, its rim darker, a bright streak down one side)
    float3 col = bg * 0.3 + float3(0.3, 0.45, 0.62);
    col = lerp(col, float3(0.16, 0.26, 0.4), smoothstep(-aa * 4, 0, d) * 0.75);
    col += float3(0.9, 0.97, 1.0) * smoothstep(0.55, 0.1, abs(u + 0.45)) * (0.8 + shimmer);
    return float4(col, a * 0.96);
}

float4 Icicle(ShapeIn i) {
    float2 half;
    float2 p = Local(i, half);
    float state = Params[0].x, k = Params[0].y, seed = Params[0].z, L = Params[0].w;
    float aa = max(fwidth(p.x), 0.25);
    if (state > 2.5) {
        // The falling icicle alone: its root at the quad's top.
        float root = half.y - 6;
        float d = Spike(p, 0, root, L, 9, seed);
        return IceShade(i, d, p.x, 9 * saturate(1 - (root - p.y) / L), aa, 0);
    }
    float root = half.y - 4;
    // Its small neighbours along the eave, never falling.
    float4 col = 0;
    [unroll] for (int n = 0; n < 3; n++) {
        float h = Hash(float2(n * 3.1, seed * 47));
        float x0 = (n == 0 ? -16 : (n == 1 ? 13 : 21)) + (h - 0.5) * 5;
        float len = L * (0.18 + 0.32 * Hash(float2(n * 1.7 + 2, seed * 31)));
        float w = 3 + 2 * h;
        float d = Spike(p, x0, root + 1, len, w, seed + n);
        float4 c = IceShade(i, d, p.x - x0, w, aa, 0);
        col = c.a > col.a ? c : col;
    }
    // The icicle itself: grown to its length, shaking (its tip swinging, a shimmer down it), or its broken stub.
    float len = state < 0.5 ? L * max(k, 0.1) : (state < 1.5 ? L : L * 0.1);
    float2 q = p;
    float shimmer = 0;
    if (state > 0.5 && state < 1.5) {
        float t = saturate((root - p.y) / L);
        q.x -= sin(k * 46 + seed * 6) * (1.2 + 2.6 * saturate(k)) * t;
        shimmer = 0.6 * pow(saturate(sin(k * 21 - t * 6)), 4);
    }
    float d = Spike(q, 0, root, len, 9, seed);
    float4 c = IceShade(i, d, q.x, 9 * saturate(1 - (root - q.y) / len), aa, shimmer);
    return c.a >= col.a ? c : col;
}

// A shattered icicle: its bits flung out and falling past where it landed (local y -70), a puff of frost powder.
float4 IceBits(ShapeIn i) {
    float2 half;
    float2 p = Local(i, half);
    float age = Params[0].x, seed = Params[0].y;
    float aa = max(fwidth(p.x), 0.25);
    float2 o = float2(0, -64);
    float fade = saturate((0.5 - age) / 0.2);
    float best = 0, glint = 0;
    [loop] for (int j = 0; j < 14; j++) {
        float2 h = Hash2(float2(j * 1.37, seed * 53));
        float2 v = float2((h.x - 0.5) * 420, 120 + 300 * h.y);
        float2 at = o + v * age + float2(0, -980) * age * age * 0.5;
        // (a bit lies where it lands)
        at.y = max(at.y, -70 + 2 * h.x);
        float a = age * (8 + 10 * h.y) + h.x * 20;
        float2 q = Rot(p - at, a) / float2(6 + 6 * h.y, 3 + 3 * h.x);
        float k = saturate(1.6 - length(q)) ;
        if (k > best) {
            best = k;
            glint = saturate(sin(a) * 2 - 0.8);
        }
    }
    float r = length((p - o) / float2(1, 0.6));
    float puff = exp(-r / (14 + 150 * age)) * saturate(1 - age / 0.5) * 0.55;
    puff *= 0.7 + 0.3 * Noise(p / 9 + age * 3);
    float3 col = lerp(ICE * 0.95, ICE * 2.2, glint);
    float a = max(best * fade, puff);
    return float4(lerp(ICE * 0.9, col, best > puff ? 1 : 0), a);
}

// ---------------------------------------------------------------------------------------------------------------
// The sleigh.

// The sleigh's silhouette (cm on the fighters' plane: x along its way from the sleigh, y up), `age` its clock: the
// sleigh on its runner with a sack in it and a lantern on a pole, three reindeer galloping ahead in its harness.
float SleighSdf(float2 p, float age) {
    float d = SdSeg(p, float2(-150, -72), float2(95, -72), 3.5);
    float curl = abs(length(p - float2(95, -42)) - 30) - 3.5;
    d = min(d, p.x > 95 ? curl : 1e4);
    d = min(d, abs(length(p - float2(88, -14)) - 7) - 2.5 + (p.x < 82 ? 1e4 : 0));
    d = min(d, SdSeg(p, float2(-110, -72), float2(-110, -42), 3));
    d = min(d, SdSeg(p, float2(48, -72), float2(48, -42), 3));
    d = min(d, SdBox(p, float2(-25, -22), float2(110, 24), 10));
    d = min(d, SdBox(p, float2(-120, 12), float2(22, 42), 14));
    d = min(d, SdSeg(p, float2(82, -26), float2(102, 12), 9));
    d = min(d, SdEllipse(p, float2(-60, 38), float2(44, 36)));
    d = min(d, SdEllipse(p, float2(-58, 78), float2(11, 8)));
    d = min(d, SdSeg(p, float2(100, 6), float2(116, 52), 2));
    float2 chest = float2(104, -8);
    [unroll] for (int k = 0; k < 3; k++) {
        float h = Hash(float2(k, 7.7));
        float ph = age * 9 + k * 1.9;
        float2 b = float2(220 + k * 168 + 18 * h, -40 + 7 * sin(ph) + 6 * h);
        d = min(d, SdSeg(p, chest, b + float2(30, 2), 1.3));
        chest = b + float2(38, 0);
        d = min(d, SdEllipse(p, b, float2(52, 19)));
        d = min(d, SdSeg(p, b + float2(36, 6), b + float2(58, 40), 8));
        d = min(d, SdEllipse(p, b + float2(71, 44), float2(17, 9)));
        d = min(d, SdSeg(p, b + float2(60, 50), b + float2(54, 59), 2.5));
        d = min(d, SdSeg(p, b + float2(64, 51), b + float2(52, 87), 2));
        d = min(d, SdSeg(p, b + float2(56, 71), b + float2(41, 80), 1.7));
        d = min(d, SdSeg(p, b + float2(54, 81), b + float2(66, 96), 1.7));
        d = min(d, SdSeg(p, b + float2(68, 52), b + float2(80, 82), 1.8));
        d = min(d, SdSeg(p, b + float2(-50, 8), b + float2(-62, 17), 3));
        // Legs: the front pair stretched forward, the back pair back, swinging as it gallops.
        [unroll] for (int l = 0; l < 4; l++) {
            bool front = l < 2;
            float s = sin(ph + (l % 2) * 0.5 + (front ? 0 : 2.2));
            float an = front ? 0.9 + 0.55 * s : -0.85 + 0.55 * s;
            float2 hip = b + float2(front ? 34 : -34, -10);
            float2 knee = hip + 24 * float2(sin(an), -cos(an));
            float bn = an + (front ? -0.9 : 0.7);
            float2 foot = knee + 21 * float2(sin(bn), -cos(bn));
            d = min(d, SdSeg(p, hip, knee, 4));
            d = min(d, SdSeg(p, knee, foot, 2.6));
        }
    }
    return d;
}

float4 Sleigh(ShapeIn i) {
    float2 half;
    float2 q = Local(i, half);
    float dir = Params[0].x, age = Params[0].y, mid = Params[0].z, path = Params[0].w;
    // (the quad is drawn further back, larger by k: its half length on the fighters' plane is 880 cm; its middle
    // `mid` behind the sleigh)
    float k = half.x / 880;
    float2 p = float2(q.x * dir / k - mid, q.y / k);
    float aa = max(fwidth(p.x), 0.4);
    float show = saturate(age / 0.6);
    float d = SleighSdf(p, age);
    float body = smoothstep(aa, -aa, d);
    // Moonlight along its top edges.
    float up = SleighSdf(p + float2(0, 3.5), age);
    float rim = body * smoothstep(-aa, aa, up);
    float3 col = SIL + MOON * rim * 0.9;
    // The lantern: warm, flickering, its halo round it; the lead reindeer's red nose.
    float fl = 0.85 + 0.15 * sin(age * 23) * sin(age * 7.3);
    float2 lp = p - float2(119, 48);
    float lamp = smoothstep(7 + aa, 7 - aa, length(lp / float2(0.8, 1)));
    float halo = exp(-length(lp) / 26) * 0.8 * fl;
    float2 nose = p - float2(220 + 2 * 168 + 18 * Hash(float2(2, 7.7)) + 88, -40 + 7 * sin(age * 9 + 2 * 1.9) + 6 * Hash(float2(2, 7.7)) + 42);
    float red = exp(-length(nose) / 6) * (0.8 + 0.2 * sin(age * 5));
    // The sparkles trailing behind, where the sleigh passed: each fading and falling as it is left further behind.
    float spark = 0;
    float3 sparkCol = 0;
    if (p.x < -120) {
        float s = p.x + path;
        float c0 = floor(s / 16);
        [unroll] for (int n = -1; n <= 1; n++) {
            float c = c0 + n;
            float h = Hash(float2(c, 3.3));
            if (h > 0.55) {
                continue;
            }
            float behind = path - (c + 0.5) * 16 + 120;
            if (behind < 0) {
                continue;
            }
            float2 at = float2((c + 0.5) * 16 - path, -60 + (Hash(float2(c, 9.1)) - 0.5) * 70 - behind * 0.06);
            float r = length(p - at);
            float tw = 0.6 + 0.4 * sin(age * (6 + 8 * h) + h * 40);
            float life = exp(-behind / 420);
            float star = exp(-r / 2.2) + exp(-abs((p - at).x) / 1.2) * exp(-abs((p - at).y) / 7) * 0.5
                + exp(-abs((p - at).y) / 1.2) * exp(-abs((p - at).x) / 7) * 0.5;
            float v = saturate(star) * tw * life;
            if (v > spark) {
                spark = v;
                sparkCol = lerp(float3(1.0, 0.85, 0.5), float3(0.85, 0.92, 1.0), Hash(float2(c, 5.5)));
            }
        }
    }
    float glow = max(max(halo, red), spark);
    float3 glowCol = (halo >= red && halo >= spark) ? WARM * 4 * fl : (red >= spark ? float3(4, 0.3, 0.2) : sparkCol * 5);
    float3 outCol = lerp(glowCol, col, body);
    outCol = lerp(outCol, WARM * 7 * fl, lamp);
    float a = max(max(body, lamp), saturate(glow));
    return float4(outCol, a * show);
}

// ---------------------------------------------------------------------------------------------------------------
// The present.

// A wrapped box seen from a little above and to the side: its paper (a colour and stripes of the seed), a ribbon
// round it and a bow on its top, swaying as it falls. Its bottom at local y -52.5.
float4 Present(ShapeIn i) {
    float2 half;
    float2 p = Local(i, half);
    float age = Params[0].x, seed = Params[0].y;
    float aa = max(fwidth(p.x), 0.3);
    int pick = (int)floor(seed * 3.999);
    float3 paper = PAPERS[pick];
    float3 ribbon = RIBBONS[pick];
    p = Rot(p - float2(0, -52.5), 0.12 * sin(age * 4.5) * exp(-age * 0.5)) + float2(0, -52.5);
    float b0 = -52.5, b1 = -4.5;
    float skew = 0.66;
    float a = 0;
    float3 col = 0;
    // Front face, top face, side face.
    float front = smoothstep(aa, -aa, SdBox(p, float2(0, (b0 + b1) / 2), float2(28, (b1 - b0) / 2), 1.5));
    float ty = p.y - b1;
    float tx = p.x - ty * skew;
    float top = (ty > 0 && ty < 12) ? smoothstep(aa, -aa, abs(tx) - 28) * smoothstep(-aa, aa, 12 - ty) : 0;
    float sx = p.x - 28;
    float sy = p.y - sx * 1.5;
    float side = (sx > 0 && sx < 8) ? smoothstep(aa, -aa, max(b0 - sy, sy - b1)) : 0;
    float stripes = step(0.5, frac((p.x + p.y) / 14 + seed * 3));
    float3 sheet = lerp(paper, paper * 1.45 + 0.05, stripes * 0.5);
    if (front > 0) {
        float band = smoothstep(5 + aa, 5 - aa, abs(p.x - 3)) + smoothstep(4 + aa, 4 - aa, abs(p.y + 30));
        col = lerp(sheet, ribbon, saturate(band)) * 0.75;
        a = front;
    }
    if (top > a) {
        float band = smoothstep(5 + aa, 5 - aa, abs(tx - 3)) + smoothstep(4 + aa, 4 - aa, abs(ty - 6));
        col = lerp(sheet, ribbon, saturate(band)) * 0.95;
        a = top;
    }
    if (side > a) {
        float band = smoothstep(4 + aa, 4 - aa, abs(sy + 30));
        col = lerp(sheet, ribbon, band) * 0.45;
        a = side;
    }
    // The bow: two loops and a knot on the top, two tails.
    float2 kn = float2(7, b1 + 8);
    float loops = min(abs(SdEllipse(p, kn + float2(-11, 6), float2(11, 7))) - 2.6,
        abs(SdEllipse(p, kn + float2(13, 6), float2(11, 7))) - 2.6);
    float bow = min(min(loops, length(p - kn) - 4.5),
        min(SdSeg(p, kn, kn + float2(-9, -9), 2.2), SdSeg(p, kn, kn + float2(10, -9), 2.2)));
    float bw = smoothstep(aa, -aa, bow);
    if (bw > 0) {
        float tw = pow(saturate(sin(age * 3 + seed * 20)), 30);
        col = lerp(col, ribbon * (0.95 + 2 * tw * smoothstep(3, 0, length(p - kn - float2(-3, 3)))), bw);
        a = max(a, bw);
    }
    return float4(col, a);
}

// A present opening into its item: a flash ring, a burst of confetti of its papers and ribbons, star sparkles.
float4 Pop(ShapeIn i) {
    float2 half;
    float2 p = Local(i, half);
    float age = Params[0].x, seed = Params[0].y;
    float fade = saturate((0.8 - age) / 0.35);
    float r = length(p);
    float ringR = 20 + 260 * sqrt(age);
    float ring = exp(-abs(r - ringR) / (3 + 10 * age)) * saturate(1 - age / 0.45);
    float flash = exp(-r / 40) * exp(-age * 10) * 1.5;
    float best = 0;
    float3 bit = 0;
    [loop] for (int j = 0; j < 18; j++) {
        float2 h = Hash2(float2(j * 2.13, seed * 41));
        float ang = h.x * 6.2832;
        float sp = 260 + 320 * h.y;
        float t = age;
        float2 at = float2(cos(ang), sin(ang) * 0.8 + 0.6) * sp * (1 - exp(-t * 3)) / 3 + float2(0, -200) * t * t;
        float a = t * (10 + 12 * h.y) + h.x * 30;
        float2 q = Rot(p - at, a) / float2(5.5, 2.6);
        float k = saturate(1.4 - max(abs(q.x), abs(q.y)));
        if (k > best) {
            best = k;
            int c = (int)floor(Hash(float2(j, 3.7)) * 3.999);
            bit = (j % 2 == 0 ? PAPERS[c] * 1.6 : RIBBONS[c]) * (0.8 + 0.6 * saturate(sin(a)));
        }
    }
    float stars = 0;
    [loop] for (int s = 0; s < 8; s++) {
        float2 h = Hash2(float2(s * 3.3, seed * 17 + 1));
        float2 at = (h - 0.5) * float2(260, 200) * saturate(age * 3) + float2(0, 40 * age);
        float2 o = abs(p - at);
        float st = exp(-o.x / 1.5) * exp(-o.y / 10) + exp(-o.y / 1.5) * exp(-o.x / 10) + exp(-length(o) / 3);
        stars = max(stars, st * saturate(sin((age + h.x) * 12)) * 0.9);
    }
    float glow = saturate(max(max(ring, flash), stars)) * fade;
    float3 col = lerp(float3(1.0, 0.92, 0.7) * 4, bit, best > glow ? 1 : 0);
    return float4(col, max(best * fade, glow));
}

// ---------------------------------------------------------------------------------------------------------------
// The blizzard.

float4 Blizzard(ScreenIn i) : SV_Target {
    float3 scene = SceneColor(i.uv);
    float3 C = CameraOrigin.xyz;
    float3 P = SceneWorld(i.pos.xy, i.uv);
    float3 dv = P - C;
    float dist = length(dv);
    float3 dn = dv / max(dist, 1e-3);
    float str = saturate(Params[1].x);
    float own = Params[1].w;
    float t = Time;
    float dir = Params[0].w;
    float slant = Params[0].y;
    float3 col = scene;
    if (dn.x >= 0 || str <= 0) {
        return float4(scene, 1);
    }
    // Its own flakes, driven and streaked, where the snow weather does not fall.
    float snow = 0;
    [loop] for (int k = 0; k < (own > 0 ? 6 : 0); k++) {
        float fk = k / 5.0;
        float x = C.x - 1700 - 2600 * fk * fk - 180 * Hash(float2(k, 1.3));
        float s = (x - C.x) / dn.x;
        if (s <= 0 || s >= dist) {
            continue;
        }
        float3 Q = C + dn * s;
        float px = s * 0.00055;
        float cw = lerp(190, 120, fk);
        float fall = 95 + 40 * Hash(float2(k, 4.1));
        float u = Q.y - Params[0].x * (1.15 - 0.4 * fk) + 113 * k;
        float v = Q.z + t * fall + 271 * k;
        float2 cell = floor(float2(u, v) / cw);
        if (Hash(cell + k * 13.7) > (0.25 + 0.45 * Params[0].z) * lerp(1.0, 0.6, fk)) {
            continue;
        }
        float2 h = Hash2(cell + k * 5.1 + 0.3);
        float2 c0 = (cell + 0.5 + (h - 0.5) * 0.5) * cw;
        float2 dq = float2(u, v) - c0;
        float2 along = normalize(float2(dir * max(slant, 0.05) * 1.8, -1));
        dq = float2(dot(dq, along) / (1 + 2.2 * slant), dot(dq, float2(-along.y, along.x)));
        float r = max(lerp(3.0, 6.0, h.x), px * 1.6);
        float a = exp(-dot(dq, dq) / (r * r) * 2.5) * lerp(1.0, 0.6, fk);
        snow = max(snow, a);
    }
    col = lerp(col, float3(0.93, 0.96, 1.0), saturate(snow) * own * str * 0.9);
    // A gust streak or two: long thin wisps of driven snow sweeping across with it, faint through its tell.
    float streak = 0;
    [loop] for (int j = 0; j < 2; j++) {
        float x = C.x - 2300 - 2800 * j;
        float s = (x - C.x) / dn.x;
        if (s <= 0 || s >= dist) {
            continue;
        }
        float3 Q = C + dn * s;
        float px = s * 0.00055;
        float row = floor(Q.z / 150);
        float h = Hash(float2(row, j * 7.3 + 0.5));
        if (h > 0.32) {
            continue;
        }
        float h2 = Hash(float2(row, j * 3.1 + 2.5));
        float speed = 2400 * (0.8 + 0.4 * h2);
        float len = 500 + 700 * Hash(float2(row, j + 9.9));
        float cy = h2 * 6000 + t * dir * speed;
        float dy = frac((Q.y - cy) / 6000 + 0.5) * 6000 - 3000;
        float zc = (row + 0.5) * 150 + 35 * sin(Q.y / 320 + t * 1.7 + h * 6);
        float th = (1.2 + 2.0 * h2) + px;
        float along = saturate(1 - abs(dy) / (len * 0.5));
        float a = along * along * smoothstep(th, 0, abs(Q.z - zc)) * lerp(0.6, 1, Noise(float2(Q.y / 40, row)));
        streak = max(streak, a);
    }
    float tell = Params[1].z > 0.5 ? 0.45 : 1;
    col = lerp(col, float3(0.9, 0.95, 1.0), saturate(streak) * 0.4 * str * tell);
    return float4(col, 1);
}
