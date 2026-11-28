// (the port's own) A stage's frozen pond: a stage sea of style `ice` (`flood.rs`), made from the tropical water's
// look. One screen pass ray-casts the pond as a box: across its extent (UE Y), from its back face to its front face
// (UE X), from its surface (the ice's top, the sea's level) down its depth. Its top is a sheet of ice: frosted white
// in drifts and along its rim, clear and dark over the cold water elsewhere, cracked faintly, with a grazing sheen
// and glints. Its front and side faces show the sheet's cut edge over dark, hazed water, rimed at the corners. Where
// it meets the banks a frost line runs, and a little cold steam drifts over it.
// Params[0]: the surface Z (cm: the ice's top), the pond's back face X (cm), -1 (the game's water), its front face X.
// Params[1]: the ice broken: its share (0 whole .. 1 open across its width), the break's middle (UE Y, cm), its width
// (cm); then the pond's depth under its surface (cm).
// Params[2]: how far risen (0..1), the extent's lower and upper UE Y (cm), the seconds since the rise began.
// Params[3]: the rise's length (s), the tide's turn (0..1), 1 (a stage's sea), how far over the surface the faces are
// wet (cm); the ice reads none of them.
// Params[4..7]: the splashes where fighters cross the surface (UE Y, seconds since, strength, seed; none while the
// seconds are under 0).

// The custom depth (the fighters, for their outline): no frost line on them.
Texture2D<float> CustomDepthTex : register(t11);

static const float3 FROST = float3(0.86, 0.93, 1.0);
static const float3 ICE_EDGE = float3(0.55, 0.78, 0.92);
static const float3 ICE_CLEAR = float3(0.20, 0.42, 0.58);
static const float3 WATER_MID = float3(0.010, 0.060, 0.120);
static const float3 WATER_DEEP = float3(0.002, 0.012, 0.035);
static const float3 TINT = float3(0.30, 0.55, 0.80);
static const float3 STEAM = float3(0.80, 0.88, 0.95);
// The sheet's thickness at its cut edge (cm), the water's clarity (cm along the view), and how high the steam drifts
// over the ice (cm).
static const float ICE_THICK = 14;
static const float CLARITY = 320;
static const float STEAM_HIGH = 150;
// How high a splash reaches over the surface (cm).
static const float SPLASH_HIGH = 460;

// The pixel's view angle (radians) and how flat the view runs to the ice (|d.z|), set at the pass's start: every
// pattern is faded out before it gets finer than about two pixels where it is drawn.
static float PixAngle;
static float Flat;

// A pixel's footprint (cm) at view distance t: across the view, and along the view on the ice's top.
float2 FootAt(float t) {
    float a = t * PixAngle;
    return float2(a, a / max(Flat, 0.02));
}

// How much of a pattern of wavelengths lam (cm, across and along) survives a footprint fp: 1 down to 0 by 2 px.
float Keep(float2 lam, float2 fp) {
    return 1 - smoothstep(0.2, 0.5, max(fp.x / lam.x, fp.y / lam.y));
}

bool Game() {
    return Params[0].z < 0;
}

// How much of the pond is drawn: the game's fades it in over the rise's first part (a stage's sea is always risen).
float Appear() {
    return Game() ? smoothstep(0, 0.25, Params[2].x) : 1;
}

bool AnySplash() {
    bool on = false;
    for (int k = 0; k < 4; k++) {
        on = on || (Params[4 + k].y >= 0 && Params[4 + k].y <= 1.6);
    }
    return Game() && on;
}

// The stage's light, read from the picture as the tropical water reads it: the mean of the scene's colour at
// scattered points, each squashed first so a lamp or a fire counts no more than a bright wall.
static float3 EnvCol;
static float Light;
static const float LIGHT_FULL = 0.26;
static const float LIGHT_LEAST = 0.16;
static const float2 SENSE[16] = {
    float2(0.07, 0.06), float2(0.31, 0.09), float2(0.58, 0.04), float2(0.86, 0.11),
    float2(0.17, 0.23), float2(0.44, 0.19), float2(0.71, 0.27), float2(0.94, 0.21),
    float2(0.04, 0.38), float2(0.27, 0.42), float2(0.52, 0.35), float2(0.79, 0.44),
    float2(0.13, 0.61), float2(0.39, 0.66), float2(0.66, 0.58), float2(0.91, 0.69),
};

void SenseScene() {
    float3 sum = 0;
    [unroll] for (int k = 0; k < 16; k++) {
        float3 c = max(SceneColor(SENSE[k]), 0);
        sum += c / (1 + c);
    }
    float3 m = sum / 16;
    EnvCol = m / max(1 - m, 0.05);
    float lum = dot(EnvCol, float3(0.3, 0.59, 0.11));
    Light = max(LIGHT_LEAST, pow(saturate(lum / LIGHT_FULL), 0.75));
}

// The ray from C along d through the box lo..hi: where it enters (x) and leaves (y), entry past exit when it misses;
// `axis` the entry face's axis (0 a face of X, 1 of Y, 2 of Z).
float2 BoxHit(float3 C, float3 d, float3 lo, float3 hi, out int axis) {
    float3 dd = abs(d) < 1e-6 ? (d >= 0 ? 1e-6 : -1e-6) : d;
    float3 a = (lo - C) / dd;
    float3 b = (hi - C) / dd;
    float3 n = min(a, b);
    float3 f = max(a, b);
    float tn = max(max(n.x, n.y), n.z);
    float tf = min(min(f.x, f.y), f.z);
    axis = n.x >= tn ? 0 : (n.y >= tn ? 1 : 2);
    return float2(tn, tf);
}

// How open the ice is at UE Y y (and UE X x): the break of Params[1], its edge jagged; 0 where the sheet is whole.
float Open(float y, float x) {
    float share = Params[1].x;
    if (share <= 0) {
        return 0;
    }
    float hw = Params[1].z * 0.5 * share;
    float jag = (Noise(float2(x / 45, y / 70)) - 0.5) * 60 * share;
    return smoothstep(4, -4, abs(y - Params[1].y) - hw - jag);
}

// The faint cracks in the sheet at world (x, y): long ones from a coarse cell net, finer ones in places (0..1).
float Cracks(float2 p, float2 fp) {
    float2 c = Cells(p / 130, 0);
    float big = (1 - smoothstep(0, 0.035, c.y - c.x)) * Keep(float2(70, 70), fp);
    float2 c2 = Cells(p / 42 + 3.7, 0);
    float fine = (1 - smoothstep(0, 0.05, c2.y - c2.x)) * smoothstep(0.5, 0.7, Noise(p / 160 + 1.3));
    fine *= Keep(float2(30, 30), fp);
    return saturate(big * 0.8 + fine * 0.5);
}

// The cold water seen through the pond's face: the scene bent a little and tinted, hazed into the deep's blue by the
// path in water (tIn to tEnd) and the depth under the surface where it ends.
float3 Body(float3 C, float3 d, float tIn, float tEnd, float2 uv, float level, float deep) {
    float3 E = C + d * tIn;
    float3 X = C + d * tEnd;
    float2 wob = (float2(Noise(E.yz / 45 + Time * 0.25), Noise(E.yz / 45 - Time * 0.22 + 5.1)) - 0.5) * 0.004;
    float3 scene = SceneColor(uv + wob) * TINT;
    float k = saturate((level - X.z) / max(deep, 1));
    float3 water = lerp(WATER_MID, WATER_DEEP, k) * Light;
    float haze = 1 - exp(-(tEnd - tIn) / CLARITY);
    float3 col = lerp(scene, water, saturate(haze * 0.9 + 0.1));
    // Dim cold light slanting down from the sheet.
    float sx = (X.y + (level - X.z) * 0.3) / 230 + Time * 0.03;
    float sh = Noise(float2(sx, Time * 0.08)) * Noise(float2(sx * 2.1 + 3.1, Time * 0.13));
    col += ICE_EDGE * Light * 0.05 * smoothstep(0.3, 0.6, sh) * exp(-(level - X.z) / 300);
    return col;
}

// The sheet's top seen from above at E, over `under` (the water seen through it): frost drifts and a frosted rim,
// clear dark ice between, the faint cracks, a grazing sheen and glints; open water where the ice is broken.
float3 IceTop(float3 under, float3 E, float3 d, float2 fp, float3 lo, float3 hi) {
    float drift = Fbm(E.yx / float2(170, 110) + 2.3, 3);
    drift = lerp(0.5, drift, Keep(float2(170, 110), fp));
    float frost = smoothstep(0.42, 0.72, drift);
    // (the rim: how near the pond's edges, jagged)
    float edge = min(min(E.y - lo.y, hi.y - E.y), min(hi.x - E.x, E.x - lo.x));
    float rim = 1 - smoothstep(0, 90 + 80 * Noise(float2(E.y / 60, E.x / 60)), edge);
    frost = max(frost * 0.7, rim);
    float fine = lerp(0.5, Noise(E.yx / 9), Keep(float2(9, 9), fp));
    float3 clear = under * 0.6 + ICE_CLEAR * 0.12 * Light;
    float3 white = FROST * Light * (0.8 + 0.2 * fine);
    float3 col = lerp(clear, white, frost * 0.92);
    float crack = Cracks(E.xy, fp);
    // (a crack is a pale line in the clear ice and a faint grey one in the frost)
    col = lerp(col, lerp(FROST * Light * 0.7, white * 0.72, frost), crack * 0.45);
    float fres = 0.02 + 0.98 * pow(1 - saturate(-d.z), 5);
    col = lerp(col, EnvCol * 0.85 + FROST * 0.08, fres * 0.45 * (1 - frost * 0.6));
    // Glints on the frost: sparse cells that twinkle.
    float2 g = floor(E.yx / 7);
    float h = Hash(g + 0.37);
    float tw = saturate(sin(Time * (2 + 3 * h) + h * 40) * 4 - 3);
    col += FROST * 1.6 * step(0.985, h) * tw * frost * Keep(float2(14, 14), fp);
    // Open water where the ice broke: dark and still under a skin of slush, the broken sheet's white edge round it.
    float open = Open(E.y, E.x);
    if (open > 0) {
        float slush = smoothstep(0.55, 0.8, Fbm(E.yx / 25 + Time * 0.02, 2)) * Keep(float2(25, 25), fp);
        float3 water = under * 0.35 + WATER_MID * Light * 0.6 + EnvCol * fres * 0.4;
        water = lerp(water, white * 0.6, slush * 0.4);
        float lip = open * (1 - open) * 4;
        col = lerp(col, water, open);
        col = lerp(col, white * 1.1, lip * 0.8);
    }
    return col;
}

// The pond's front or side face at E (`axis` 0 the front, 1 a side), over `body`: the sheet's cut edge on top, pale and
// streaked with frozen bubbles; under it the water, rimed where the face meets the next one and fringed with frost
// under the sheet.
float3 IceFace(float3 body, float3 E, int axis, float level, float3 lo, float3 hi, float2 fp) {
    float along = axis == 0 ? E.y : E.x;
    float below = level - E.z;
    float open = axis == 0 ? Open(E.y, E.x) : 0;
    float bottom = ICE_THICK * (1 - open) + 4 * (Noise(float2(along / 30, 1.7)) - 0.5);
    if (below < bottom) {
        float s = lerp(0.5, Noise(float2(along / 8, below / 3)), Keep(float2(8, 3), fp.xx));
        float3 ice = lerp(ICE_EDGE, FROST, 0.35 + 0.45 * s) * Light;
        float2 b = float2(along, below);
        float2 cell = floor(b / float2(9, 5));
        float2 o = b - (cell + 0.2 + 0.6 * Hash2(cell + 4.1)) * float2(9, 5);
        ice += FROST * Light * 0.5 * step(Hash(cell + 9.3), 0.3) * smoothstep(1.6, 0.6, length(o));
        ice += FROST * Light * 0.35 * smoothstep(3, 0, below);
        return lerp(body, ice, 0.85);
    }
    float corner = axis == 0 ? min(E.y - lo.y, hi.y - E.y) : min(hi.x - E.x, E.x - lo.x);
    float rime = 1 - smoothstep(0, 26 + 30 * Noise(float2(E.z / 22, along / 50)), corner);
    rime *= lerp(0.6, 1, Noise(float2(E.z / 6, along / 6)));
    float fringe = smoothstep(bottom + 10 + 26 * Noise(float2(along / 14, 3.3)), bottom, below) * (1 - open);
    return lerp(body, FROST * Light * 0.85, saturate(rime * 0.75 + fringe * 0.4));
}

// Cold steam over the pond: two sheets of wisps rising off the ice (one near its front, one near its back), thin
// over the sheet and thicker over open water; `col` under them.
float3 Steam(float3 col, float3 C, float3 d, float tP, float level, float3 lo, float3 hi) {
    float xs[2] = { hi.x - 40, lo.x + 160 };
    [unroll] for (int k = 0; k < 2; k++) {
        float s = (xs[k] - C.x) / min(d.x, -1e-5);
        if (s <= 0 || s >= tP) {
            continue;
        }
        float3 Q = C + d * s;
        float h = Q.z - level;
        if (h < -2 || h > STEAM_HIGH || Q.y < lo.y || Q.y > hi.y) {
            continue;
        }
        float ends = smoothstep(lo.y, lo.y + 180, Q.y) * smoothstep(hi.y, hi.y - 180, Q.y);
        float2 p = float2(Q.y / 85 + Time * (0.05 + 0.03 * k) + k * 7.7, (h - Time * 16) / 40);
        float wisp = Fbm(p, 3) * lerp(0.5, 1, Keep(float2(85, 40), FootAt(s).xx));
        float a = smoothstep(0.5, 0.85, wisp) * pow(saturate(1 - h / STEAM_HIGH), 1.5) * smoothstep(-2, 10, h);
        float open = Open(Q.y, Q.x);
        col = lerp(col, STEAM * max(Light, 0.3), a * ends * (0.16 + 0.4 * open) * (k == 0 ? 1 : 0.7));
    }
    return col;
}

float Splashes(float3 C, float3 d, float tP, float level, float px);

float4 Ice(ScreenIn i) : SV_Target {
    float level = Params[0].x;
    float3 C = CameraOrigin.xyz;
    float3 P = SceneWorld(i.pos.xy, i.uv);
    float3 ray = P - C;
    float tP = min(length(ray), 300000);
    float3 d = normalize(ray);
    PixAngle = max(length(ddx(d)), length(ddy(d)));
    Flat = abs(d.z);
    P = C + d * tP;
    float3 seen = SceneColor(i.uv);
    float3 lo = float3(Params[0].y, Params[2].y, level - Params[1].w);
    float3 hi = float3(Params[0].w, Params[2].z, level);
    // A ray that passes the pond with its steam and frost line (or its splashes), or meets the scene first, draws
    // nothing.
    int axis;
    float over = STEAM_HIGH + (AnySplash() ? SPLASH_HIGH : 0);
    float2 reach = BoxHit(C, d, lo - float3(60, 60, 0), hi + float3(60, 60, over), axis);
    if (reach.x > reach.y || reach.y < 0 || reach.x > tP + 1) {
        return float4(seen, 1);
    }
    SenseScene();
    float3 col = seen;
    float2 hit = BoxHit(C, d, lo, hi, axis);
    float t0 = max(hit.x, 0);
    if (hit.x <= hit.y && hit.y > 0 && t0 < tP) {
        float tEnd = min(hit.y, tP);
        float3 E = C + d * t0;
        float2 fp = FootAt(t0);
        float3 body = Body(C, d, t0, tEnd, i.uv, level, Params[1].w);
        if (axis == 2) {
            col = d.z < 0 ? IceTop(body, E, d, fp, lo, hi) : body;
        } else {
            col = IceFace(body, E, axis, level, lo, hi, fp);
        }
    }
    // The frost line where the banks meet the sheet: a ragged white rim on the faces just over it (none on a
    // fighter, whose custom depth is the scene's there).
    float3 n = SceneNormal(i.pos.xy);
    float above = P.z - level;
    bool inside = P.y > lo.y - 60 && P.y < hi.y + 60 && P.x > lo.x - 60 && P.x < hi.x + 60;
    if (inside && above > -2 && above < 40 && dot(n, n) > 0) {
        float sz = SceneDepthTex.Load(int3(i.pos.xy, 0));
        float cz = CustomDepthTex.Load(int3(i.pos.xy, 0));
        float fighter = cz > 0 && cz >= sz * 0.9999 ? 1 : 0;
        float top = 8 + 16 * Noise(float2(P.y / 30, P.x / 30 + P.z / 40));
        float fp = FootAt(tP).x;
        float frostLine = smoothstep(top + max(fp, 1), top - 3, above);
        frostLine *= lerp(0.6, 1, Noise(float2(P.y / 5, P.z / 5)));
        float open = Open(P.y, P.x);
        col = lerp(col, FROST * Light, frostLine * 0.8 * (1 - fighter) * (1 - open));
    }
    col = Steam(col, C, d, tP, level, lo, hi);
    if (AnySplash()) {
        col = lerp(col, FROST * Light, Splashes(C, d, tP, level, FootAt(max(-C.x / min(d.x, -1e-5), 1)).x));
    }
    return float4(lerp(seen, col, Appear()), 1);
}

// The splashes' white (0..1) on the ray from C along d to the scene at tP, as the tropical water's (its crown of drops
// and its mound of white water on the fighters' plane, UE X 0), on the still surface where the ice is open.
// px: a pixel's size (cm) on the plane.
float Splashes(float3 C, float3 d, float tP, float level, float px) {
    float s = -C.x / min(d.x, -1e-5);
    if (!Game() || s <= 0 || s > tP + 60) {
        return 0;
    }
    float3 Q = C + d * s;
    float up = Q.z - level;
    float white = 0;
    [loop] for (int k = 0; k < 4; k++) {
        float4 sp = Params[4 + k];
        float age = sp.y;
        float dy = Q.y - sp.x;
        if (age < 0 || age > 1.6 || abs(dy) > 520 || up < -30 || up > SPLASH_HIGH) {
            continue;
        }
        float str = sp.z;
        float wid = 28 + 40 * str + 160 * age;
        float hgt = (40 + 120 * str) * sin(saturate(age / 0.65) * 3.14159) * saturate(1 - dy * dy / (wid * wid));
        hgt *= 0.7 + 0.5 * Noise(float2(dy / 14 + sp.w * 31, age * 6));
        float mound = smoothstep(max(px, 2), -max(px, 2), up - hgt) * smoothstep(-12, 0, up)
            * smoothstep(4, 14, hgt);
        float froth = Fbm(float2(dy / 22 + sp.w * 13, (up - age * 90) / 22), 3);
        mound *= lerp(0.35, 1, smoothstep(0.35 + 0.25 * saturate(up / max(hgt, 1)), 0.7, froth));
        float drops = 0;
        [loop] for (int j = 0; j < 14; j++) {
            float2 id = float2(j * 1.37 + k * 9.1, sp.w * 57.3);
            float2 h = Hash2(id);
            float vy = (h.x - 0.5) * 2 * (110 + 260 * str);
            float vz = (240 + 420 * h.y) * (0.55 + 0.55 * str) * (1 - 0.6 * abs(h.x - 0.5));
            float t = age * (0.85 + 0.3 * Hash(id + 3.3)) - 0.05 * Hash(id + 4.4);
            float2 at = float2(vy * t, vz * t - 490 * t * t);
            if (t <= 0 || at.y < -2) {
                continue;
            }
            float r = (2.5 + 4 * Hash(id + 5.1)) * (1 - 0.35 * age);
            float rr = max(r, px * 0.9);
            float dd = length(float2(dy, up) - at);
            drops = max(drops, saturate(1.5 - dd / rr) * min(r / rr, 1));
        }
        float fade = saturate((1.6 - age) / 0.5);
        white = max(white, max(mound * 0.9, drops) * fade);
    }
    return white;
}
