// (the port's own) The Snow weather (`weather/snow.rs`): the approved look of the stage select's weather pick, two
// screen passes over the scene that never change the match.
//   Cold:   the snow cover first (Settle: lying on up-facing surfaces, not under cover, trodden thinner on the
//           fighters' floor and never on a fighter, ice glints in it), then the cold grade: cooler, a little
//           desaturated, blue shadows, a pale overcast sky with a soft sun, mist low down and the distance fading
//           into white.
//   Flakes: snowflakes falling on sheets across the view at many depths, each on its own swaying path, gusts
//           sweeping through; hidden by what stands in front and under cover; a faint frost in the screen's corners.
// Params[0]: how far the cover has built up (0..1), cover amount (0..1), outdoor (1: sky, cover; 0 under a roof: no
//            cover, no sky, flakes only past the back wall).
// Params[1]: flake density (0..1), wind strength, fall speed scale, near flakes' opacity.
// Params[2]: grade amount (0..1), fog start (cm from the camera), fog length (cm), mist top Z (cm).
// Params[3]: sun's screen place (uv), sun strength, frost vignette strength.
// Params[4]: where the sky (what wrote no G-buffer) starts (cm from the camera), its blend length (cm), indoors the
//            depth the flakes start at (cm from the camera: past the back wall, seen through its openings), and how
//            much of the sky turns to the pale overcast (0..1; a painted backdrop keeps more of its own).
// Params[5]: the night's lift (0..1: on a dark stage the snow in shade stays paler than the ground it lies on), and
//            where a stage paints its own sky over its far scenery (UE X, cm: all past it is sky; 0 none).
// Params[6]: (the port's own) a stage's blizzard (`winter.rs`): the flakes' drift offset across (UE Y, cm), their
//            slant (0..1: streaked along their path), how much thicker they fall (0..1), the way it blows (UE Y,
//            +1 / -1); all 0 without one.
// Params[7]: the frame's fade (0 not drawn .. 1 whole) and the weather's seed (0..1): the gusts, the drifts, the
//            flakes' and glints' places come from it, so no two matches snow alike; the time of day under the snow
//            (0 none: the look alone, 1 day, 2 sunset, 3 night: drawn first; its sun or moon is Params[3]'s): the
//            sky, the fog, the lit snow and the flakes take its light.

static const float3 SNOW_LIT = float3(1.00, 1.00, 1.03);
static const float3 SNOW_SHADE = float3(0.36, 0.46, 0.66);
static const float3 FOG = float3(0.78, 0.84, 0.92);
static const float3 SKY = float3(0.82, 0.87, 0.94);
// Over a sunset and a night: the sky's and the fog's tint, the lit snow's and the flakes', the sun's or the moon's
// glow colour (the day's is the look's own).
static const float3 DUSK_SKY = float3(1.0, 0.76, 0.66);
static const float3 NIGHT_SKY = float3(0.16, 0.2, 0.3);
static const float3 DUSK_LIT = float3(1.0, 0.86, 0.76);
static const float3 NIGHT_LIT = float3(0.62, 0.72, 0.95);
static const float3 DAY_GLOW = float3(1.0, 0.97, 0.9);
static const float3 DUSK_GLOW = float3(1.0, 0.6, 0.3);
static const float3 NIGHT_GLOW = float3(0.6, 0.7, 0.9);
// At night the lit snow's least brightness (a factor on the day's) and the flakes' brightness.
static const float NIGHT_FLOOR = 0.35;
static const float NIGHT_FLAKES = 0.45;

// The time of day under the snow (Params[7].z): 0 or 1 each.
float AtDusk() {
    return step(1.5, Params[7].z) * step(Params[7].z, 2.5);
}

float AtNight() {
    return step(2.5, Params[7].z);
}

// The tint of the sky and the fog, and of the lit snow and the flakes, by the time of day (1 without one).
float3 SkyTint() {
    return lerp(lerp(1, DUSK_SKY, AtDusk()), NIGHT_SKY, AtNight());
}

float3 LitTint() {
    return lerp(lerp(1, DUSK_LIT, AtDusk()), NIGHT_LIT, AtNight());
}

float Fade() {
    return saturate(Params[7].x);
}

float Seed() {
    return Params[7].y;
}

// The seed as an integer salt for `HashI`.
uint Salt() {
    return uint(Seed() * 16777216.0);
}

float Lum(float3 c) {
    return dot(c, float3(0.3, 0.59, 0.11));
}

// A hash of an integer cell and a salt, 0..1: good at any size of the cell's numbers (the clock runs for an hour on
// the stage select screen, the cells' numbers with it).
float HashI(int2 c, uint salt) {
    uint h = asuint(c.x) * 0x8da6b343u ^ asuint(c.y) * 0xd8163841u ^ salt * 0xcb1ab31fu;
    h ^= h >> 15;
    h *= 0x2c1b3c6du;
    h ^= h >> 12;
    h *= 0x297a2d39u;
    h ^= h >> 15;
    return float(h & 0xffffffu) / 16777216.0;
}

// Smooth 1D noise of time (0..1).
float N1(float t, float seed) {
    return Noise(float2(t, seed));
}

// The wind's drift (cm along UE Y) by time t for a sheet seed: a steady breeze plus gusts, slow noise whose slope is
// the gust's speed, so flakes speed up, slow and turn back now and then; a gust reaches the sheets at hashed delays.
float Drift(float t, float seed) {
    float w = Params[1].y;
    float s = Seed() * 61.0;
    t += seed * 0.9;
    float g = 520 * N1(t * 0.11, 3.1 + s) + 210 * N1(t * 0.27, 8.7 + s) + 40 * N1(t * 0.7, 1.3 + s);
    return w * (-38 * t + g * 1.25);
}

// Whether the vertical line above world point Q (cm) runs into geometry: a few points up it, each seen hidden by a
// surface close in front of it (within `near` cm along the view), that is the line passes through something solid.
// The fighters' lane is no cover (a fighter is no roof).
float Covered(float3 Q, float near) {
    float3 C = CameraOrigin.xyz;
    float cover = 0;
    [loop] for (int k = 0; k < 4; k++) {
        float dz = 90 * exp2(k * 1.45);
        float3 R = Q + float3(0, 0, dz);
        float2 uv = ScreenUV(R - C);
        if (any(uv < 0) || any(uv > 1)) {
            continue;
        }
        float2 px = uv * Screen.xy;
        float3 W = SceneWorld(px, uv);
        float dR = length(R - C);
        float dW = length(W - C);
        float hid = step(dW, dR - 15) * step(dR - dW, near) * step(100, abs(W.x)) * step(Q.z + dz * 0.4, W.z);
        cover = max(cover, hid);
    }
    return cover;
}

// The raw G-buffer normal (0 where nothing wrote it: the prelude's SceneNormal gives a unit vector there).
float3 RawNormal(float2 px) {
    float3 g = SceneNormalTex.Load(int3(px, 0)).rgb;
    return length(g) < 0.05 ? 0 : normalize(g * 2 - 1);
}

// Whether the screen point `q` lies on a floor at about the height of `P`.
float FloorAt(float2 q, float3 P) {
    float3 W = SceneWorld(q, q * Screen.zw);
    return step(abs(W.z - P.z), 35) * step(0.6, RawNormal(q).z);
}

// Whether the pixel at `px` (world `P`) lies on a broad floor: on each side on the screen, a near or a farther
// neighbour faces up at about the same height (so a seam between a deck's boards, which one of them may land in,
// does not break it). A fighter's head or shoulders are not (rounded, what lies beside them lower or upright), so
// the fighters' lane keeps its snow on the floor and none on a fighter.
float Floor(float2 px, float3 P) {
    float s = Screen.y / 1080;
    float l = max(FloorAt(px - float2(14, 0) * s, P), FloorAt(px - float2(30, 0) * s, P));
    float r = max(FloorAt(px + float2(14, 0) * s, P), FloorAt(px + float2(30, 0) * s, P));
    return l * r;
}

// ---------------------------------------------------------------------------------------------------------------
// Settle: the snow cover.

float3 Settle(ScreenIn i, float3 col) {
    float3 n = RawNormal(i.pos.xy);
    if (n.z < 0.35 || Params[0].y <= 0 || Params[0].z <= 0) {
        return col;
    }
    float3 P = SceneWorld(i.pos.xy, i.uv);
    float dist = length(P - CameraOrigin.xyz);
    if (dist > 40000) {
        return col;
    }
    float s = Seed() * 13.0;
    // The fighters' lane (they stand in X 0): only its floor takes snow, trodden thinner and patchy, and never a
    // fighter.
    float lane = 1 - smoothstep(75, 135, abs(P.x) + 12 * Noise(P.xy / 150 + s));
    float trod = 1;
    if (lane > 0) {
        float fl = Floor(i.pos.xy, P);
        float steps = smoothstep(0.3, 0.75, Noise(P.xy / float2(90, 60) + 5.3 + s));
        trod = lerp(1, fl * lerp(0.75, 1.0, steps), lane);
        if (trod <= 0) {
            return col;
        }
    }
    // Uneven: drifts thicker in broad patches, thinner in between, broken finely at the edge.
    float2 w = P.xy;
    float broad = Fbm(w / 520 + 3.7 + s, 4);
    float fine = Noise(w / 38 + 9.1 + s);
    float thick = broad * 0.8 + fine * 0.2;
    // Up-facing: full on flat tops, less on slopes.
    float up = smoothstep(0.45, 0.9, n.z);
    // Thin at edges: a neighbour a few pixels off that is no up-facing surface.
    float edge = 1;
    [unroll] for (int k = 0; k < 4; k++) {
        float2 o = float2(k < 2 ? (k * 2 - 1) * 4 : 0, k >= 2 ? (k * 2 - 5) * 3 : 0);
        float3 m = RawNormal(i.pos.xy + o);
        edge = min(edge, smoothstep(0.2, 0.7, m.z));
    }
    // The cover spreads with the build-up: the thick patches whiten first.
    float level = lerp(1.1, 0.4, saturate(Params[0].x) * Params[0].y);
    float depth = thick * (0.6 + 0.4 * up) + 0.2 * up - level;
    // A dusting where it is thin (the stone shows through), a full white where it is deep.
    float cover = smoothstep(-0.05, 0.05, depth) * lerp(0.45, 1.0, smoothstep(0.0, 0.2, depth));
    cover *= up * trod * lerp(0.55, 1.0, edge);
    if (cover <= 0.001) {
        return col;
    }
    cover *= 1 - Covered(P + n * 4, 420);
    // Lit by the scene's own light: in the sun nearly white, in shade blue.
    float lum = Lum(col);
    float lit = smoothstep(0.03, 0.4, lum);
    float3 snow = lerp(SNOW_SHADE * (0.05 + lum * (2.0 + 2.5 * Params[5].x)),
        SNOW_LIT * LitTint() * max(lum * 1.45, 0.45 * lerp(1, NIGHT_FLOOR, AtNight())), lit);
    // Soft depth: slightly darker in the troughs of the drifts, a hint of blue where it is thin.
    snow *= lerp(float3(0.93, 0.95, 0.99), 1, smoothstep(0.0, 0.3, depth)) * (0.93 + 0.07 * fine);
    col = lerp(col, snow, saturate(cover));
    // Ice glints: points fixed in the snow (world cells, long along the view to fight foreshortening), each a pixel
    // or two wide on the screen whatever its distance, twinkling slowly at its own random moments; none where the
    // cells shrink on the screen (far off or seen flat), else they would crowd into a speckle.
    float2 cs = float2(55, 14);
    float2 cell = floor(w / cs);
    int2 ci = int2(cell);
    uint salt = Salt();
    float h = HashI(ci, salt + 41u);
    if (h > 0.86 && cover > 0.4) {
        float2 at = (cell + 0.15 + 0.7 * float2(HashI(ci, salt + 7u), HashI(ci, salt + 8u))) * cs;
        float3 G = float3(at, P.z);
        float2 gp = ScreenUV(G - CameraOrigin.xyz) * Screen.xy;
        float r = length(gp - i.pos.xy);
        float2 gx = ScreenUV(G + float3(cs.x, 0, 0) - CameraOrigin.xyz) * Screen.xy;
        float2 gy = ScreenUV(G + float3(0, cs.y, 0) - CameraOrigin.xyz) * Screen.xy;
        float spread = smoothstep(5, 12, min(length(gx - gp), length(gy - gp)) * 1080 / Screen.y);
        float tw = N1(Time * (0.35 + 0.6 * HashI(ci, salt + 3u)) + h * 50, 5.5 + h * 9);
        tw = pow(saturate((tw - 0.42) / 0.4), 2);
        float glint = (exp(-r * r / 1.1) + 0.25 * exp(-r * r / 9)) * tw * spread;
        col += float3(2.4, 2.6, 3.0) * glint * cover * (0.5 + lum);
    }
    return col;
}

// ---------------------------------------------------------------------------------------------------------------
// Cold: the cover, the grade, the sky, mist and distance.

float4 Cold(ScreenIn i) : SV_Target {
    float3 scene = SceneColor(i.uv);
    // (the snow cover first: one full-screen pass fewer)
    float3 col = Settle(i, scene);
    float a = Params[2].x;
    float3 C = CameraOrigin.xyz;
    float3 P = SceneWorld(i.pos.xy, i.uv);
    float bare = length(SceneNormalTex.Load(int3(i.pos.xy, 0)).rgb) < 0.05 ? 1 : 0;
    // A stage that paints its own sky over its far scenery: all of it sky, a picture on that plane, whether open sky
    // or hidden scenery stands behind it (the fog and the mist the same depth across it, no band where one ends).
    float painted = Params[5].y;
    if (painted < 0 && (bare > 0 || P.x < painted)) {
        float3 ray = normalize(P - C);
        P = C + ray * ((painted - C.x) / min(ray.x, -1e-4));
        bare = 1;
    }
    float dist = length(P - C);
    float lum = Lum(col);
    // Cooler and a little drained; shadows lean blue, highlights stay near white. The backdrop (past where the sky
    // starts, a painted sky or hills whether or not they wrote the G-buffer) keeps more of its own colours: half the
    // cooling.
    float back = saturate((dist - Params[4].x) / max(Params[4].y, 1)) * Params[0].z;
    float cool = 1 - 0.5 * back;
    float3 g = lerp(col, lum * float3(0.88, 0.95, 1.06), 0.2 * cool);
    g += float3(-0.004, 0.004, 0.018) * (1 - smoothstep(0.0, 0.25, lum)) * cool;
    g *= lerp(1, float3(0.97, 0.99, 1.03), cool);
    float outdoor = Params[0].z;
    // The sky (far): a bright soft overcast, lighter at the horizon, a pale sun glowing through it. (The sky writes
    // no G-buffer; the stages' backdrops stand only 150 to 300 m off, as near as their far walls.)
    float far = bare * back;
    float2 sp = Params[3].xy;
    float2 ds = (i.uv - sp) * float2(Screen.x / Screen.y, 1);
    float sun = exp(-dot(ds, ds) * 90) * 0.9 + exp(-dot(ds, ds) * 9) * 0.25;
    float cloud = far > 0 ? Fbm(float2(i.uv.x * 2.2 + Time * 0.006 + Seed() * 7.0, i.uv.y * 4.5), 4) : 0;
    float3 glow = lerp(lerp(DAY_GLOW, DUSK_GLOW, AtDusk()), NIGHT_GLOW, AtNight());
    float3 sky = SKY * SkyTint() * (0.92 + 0.18 * cloud) * lerp(0.9, 1.08, i.uv.y) + glow * sun * Params[3].z;
    // (the backdrop's shapes kept: hills and clouds painted on it show through in their own light and shade, only
    // paled, never flattened to white)
    g = lerp(g, sky * saturate(0.15 + lum * 1.4), far * Params[4].w);
    // Distance fades into white.
    float fog = 1 - exp(-max(dist - Params[2].y, 0) / max(Params[2].z, 1));
    // Low mist: thicker the lower the point, drifting with the wind, kept off the near plane.
    float top = Params[2].w;
    float2 mw = float2(P.y - Drift(Time, 0.0) * 0.6, P.x * 0.5);
    float mist = P.z < top ? saturate((top - P.z) / 1100) * smoothstep(0.25, 0.85, Fbm(mw / 700 + Seed() * 37.0, 3)) : 0;
    // (none on the backdrop: its painted hills would vanish into it)
    mist *= smoothstep(1500, 6000, dist) * (1 - back);
    float f = saturate(max(fog * (1 - far * 0.6), mist * 0.5));
    g = lerp(g, FOG * SkyTint() * (0.8 + 0.4 * saturate(lum * 1.5)), f * lerp(0.6, 1, outdoor));
    return float4(lerp(scene, lerp(col, g, a), Fade()), 1);
}

// ---------------------------------------------------------------------------------------------------------------
// Flakes.

static const int SHEETS = 14;

// Sheet k's constants, made once a frame (`weather/snow.rs` sheet_rows, Tex0): its place behind the camera (cm along
// UE X), its cell's width, its fall speed and its offset; then its drift (cm along UE Y).
float4 Sheet(int k) {
    return Tex0.Load(int3(k * 2, 0, 0));
}

float SheetDrift(int k) {
    return Tex0.Load(int3(k * 2 + 1, 0, 0)).x;
}

float4 Flakes(ScreenIn i) : SV_Target {
    float3 scene = SceneColor(i.uv);
    float3 col = scene;
    float3 C = CameraOrigin.xyz;
    float3 P = SceneWorld(i.pos.xy, i.uv);
    float3 d = P - C;
    float dist = length(d);
    float3 dn = d / max(dist, 1e-3);
    float t = Time;
    // (a stage's blizzard thickens the fall)
    float dens = Params[1].x * (1 + 0.9 * Params[6].z);
    uint salt = Salt();
    // Under a roof the flakes fall only outside, past the back wall.
    float from = Params[0].z > 0 ? 0 : Params[4].z;
    float snow = 0;
    float3 tint = 0;
    int sheets = (dens > 0 && dn.x < 0) ? SHEETS : 0;
    [loop] for (int k = 0; k < sheets; k++) {
        float fk = k / float(SHEETS - 1);
        uint ks = salt + uint(k) * 7919u;
        // Sheets from near the camera to far behind the stage, spaced wider with distance, jittered.
        float4 sheet = Sheet(k);
        float x = C.x + sheet.x;
        float s = sheet.x / dn.x;
        if (s <= from || s >= dist) {
            continue;
        }
        float3 Q = C + dn * s;
        // A pixel's size here (cm), and the flake's size: real size, never under about a pixel and a half; the near
        // ones out of focus, wider and softer.
        float px = s * 0.00055;
        float defocus = saturate((3400 - s) / 1500);
        // (cells wide enough to hold a near flake's soft disc as it sways: never cut off at a cell's edge)
        float cw = sheet.y;
        float fall = sheet.z;
        float off = sheet.w;
        float drift = SheetDrift(k);
        // (a blizzard's push: further on the nearer sheets)
        float bz = Params[6].x * (1.15 - 0.4 * fk);
        float u = Q.y - drift - bz + off;
        float v = Q.z + t * fall + 311.0 * k;
        float2 q = float2(u, v) / cw;
        float2 cell = floor(q);
        int2 ci = int2(cell);
        if (HashI(ci, ks) > dens * lerp(0.62, 0.36, fk)) {
            continue;
        }
        float3 h = float3(HashI(ci, ks + 1u), HashI(ci, ks + 2u), HashI(ci, ks + 3u));
        // Its own sway: two slow wobbles of hashed rate and phase, and a slow bob.
        float sway = 0.11 * sin(t * (0.6 + 0.9 * h.x) + h.y * 40) + 0.06 * sin(t * (1.3 + 1.4 * h.z) + h.x * 30);
        float bob = 0.07 * sin(t * (0.4 + 0.7 * h.y) + h.z * 50);
        float2 c0 = cell + 0.5 + (float2(h.x, h.y) - 0.5) * 0.36 + float2(sway, bob);
        float size = lerp(3.0, 7.5, h.z * h.z) * lerp(1.0, 1.6, defocus);
        // (a near one at most about 24 pixels across its middle: never a wash over a fighter)
        float r = min(max(size, px * 1.7) * (1 + defocus * 1.3), px * 18);
        float2 dq = (q - c0) * cw;
        float slant = Params[6].y;
        if (slant > 0) {
            // (in a blizzard each flake is streaked along its slanting path)
            float2 along = normalize(float2(Params[6].w * slant * 1.8, -1));
            dq = float2(dot(dq, along) / (1 + 2.2 * slant), dot(dq, float2(-along.y, along.x)));
        }
        float e = length(dq) / r;
        if (e >= 1.5) {
            continue;
        }
        // Soft disc; the near out-of-focus ones are a flatter bokeh with a faint rim.
        float sharp = lerp(3.0, 1.6, defocus);
        float a = exp(-e * e * sharp);
        a = lerp(a, saturate(1.15 - e) * (0.75 + 0.25 * smoothstep(0.55, 0.95, e)), defocus * 0.8);
        a *= lerp(1.0, Params[1].w, defocus) * lerp(1.0, 0.62, fk);
        // None under cover (tested at the flake's middle).
        float3 F = float3(x, c0.x * cw + drift + bz - off, c0.y * cw - t * fall - 311.0 * k);
        a *= 1 - Covered(F, 380);
        snow = max(snow, a);
        tint = lerp(float3(0.95, 0.97, 1.0), float3(0.86, 0.9, 0.98), fk);
    }
    // Lit a little by what is behind: the flakes read white against the stage, soft grey-white against the sky.
    float bl = Lum(col);
    float3 flake = tint * lerp(1.05, 0.92, saturate(bl)) * (0.5 + 0.5 * saturate(bl * 3)) * LitTint() *
        lerp(1, NIGHT_FLAKES, AtNight());
    col = lerp(col, flake, saturate(snow));

    // Frost in the corners: a faint feathery rime, thicker into the very corner, broken by noise.
    float fr = Params[3].w;
    if (fr > 0) {
        float2 cq = abs(i.uv - 0.5) * 2;
        float2 a2 = i.uv * float2(Screen.x / Screen.y, 1);
        // Only the very corners, their reach wavering.
        float reach = 0.62 + 0.2 * Fbm(a2 * 2.3 + 2.3 + Seed() * 3.0, 3);
        float corner = saturate((cq.x * cq.y - reach) / (1 - reach));
        if (corner > 0) {
            // Frosted glass: the corner a little blurred and whitened, a fine crystal grain in it, thicker into the
            // corner; the grain is fixed on the screen, so it never crawls.
            float3 blur = 0;
            [unroll] for (int j = 0; j < 6; j++) {
                float an = j * 1.0472 + 0.4;
                blur += SceneColor(i.uv + float2(cos(an), sin(an)) * Screen.zw * 5 * corner);
            }
            blur /= 6;
            float grain = Noise(a2 * 420) * 0.6 + Noise(a2 * 140 + 3.3) * 0.4;
            float c2 = smoothstep(0, 1, corner);
            float3 frost = lerp(blur, float3(0.85, 0.91, 1.0) * max(Lum(blur) * 1.25, 0.1), 0.3 + 0.35 * grain);
            col = lerp(col, frost, c2 * fr);
        }
    }
    return float4(lerp(scene, col, Fade()), 1);
}
