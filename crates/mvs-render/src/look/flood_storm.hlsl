// Flood B, the deep storm flood: dark blue-green water surges up from under the stage and settles over the main
// floor, choppy, foam on the crests; below it everything is tinted and hazed by its depth, lit by dim caustics and
// shafts from the surface, silt drifting; above it a storm darkens the sky, rain falls and lightning flashes.
// All screen passes: the water is a height field over the world, z < H(x, y), cut at the front by the plane x = Xf
// (the "glass" its waterline is seen across, edge-on from the side camera). Behind the stage its top mirrors the stage,
// fades into the scene at the horizon and thins out where it meets far scenery.
// Params[0]: settled level Z (cm), start Z (cm), rise seconds, wave scale.
// Params[1]: front plane X (cm), first lightning (s), second lightning (s), rain strength.
// The game's water (`flood.rs`) sets a rise time under 0: the level is then Params[0].x, Params[2] is how far risen
// (0..1), the seconds since the rise began, the stage's middle (UE Y, cm) and the storm's strength (0..1, its fade in
// and out), Params[3].x the rise's length (s); Params[4..7] are the splashes where fighters cross the surface (UE Y,
// seconds since, strength, seed; none while the seconds are under 0). After the first two, lightning strikes at
// hashed moments of the clock.

static const float PI = 3.14159265;
static const float3 DEEP = float3(0.001, 0.008, 0.016);
static const float3 MURK = float3(0.003, 0.030, 0.045);
static const float3 SHAFT = float3(0.10, 0.34, 0.32);
static const float3 FOAM = float3(0.85, 0.95, 0.95);
static const float3 STORM_SKY = float3(0.06, 0.085, 0.11);
// Absorption per cm of the water's optical length: red goes first, then green; blue-green stays.
static const float3 SIGMA = float3(1.0 / 240, 1.0 / 560, 1.0 / 700);

// Whether the game drives the water (else the preview's rise from Time).
bool Game() {
    return Params[0].z < 0;
}

// Seconds since the rise began, and the rise's length.
float Age() {
    return Game() ? Params[2].y : Time;
}

float RiseTime() {
    return max(Game() ? Params[3].x : Params[0].z, 0.01);
}

// The storm's strength: the game's fades it in and out with the water.
float StormOn() {
    return Game() ? Params[2].w : 1;
}

// The stage's middle (UE Y): where the rogue sets pass.
float Middle() {
    return Game() ? Params[2].z : 0;
}

// How much of the water is drawn: the game's fades it in over the rise's first part and out over the drain's last,
// so nothing of it (the far sea below the stage, its foam and spray) pops in or out at once.
float Appear() {
    return Game() ? smoothstep(0, 0.25, Params[2].x) : 1;
}

float LevelAt() {
    float x = saturate(Age() / RiseTime());
    float e = 1 - (1 - x) * (1 - x) * (1 - x);
    float base = Game() ? Params[0].x : lerp(Params[0].y, Params[0].x, e);
    // The surge overshoots a little as it arrives, then swells slowly (two swells of unrelated periods).
    float surge = sin(x * PI) * 38 * x * x;
    return base + surge + 5 * (0.6 * sin(Time * 0.8) + 0.4 * sin(Time * 0.53 + 1.7)) * x;
}

// Wilder while it surges, settling to the wave scale.
float AmpAt() {
    float settle = saturate((Age() - RiseTime()) / 2.0);
    return Params[0].w * lerp(1.7, 1.0, settle);
}

// A choppy wave: sharp crests, flat troughs (mean about 0).
float Crest(float ph) {
    float s = 0.5 + 0.5 * sin(ph);
    return pow(s, 2.6) - 0.27;
}

// A long swell: rounded crests, wide troughs (mean about 0).
float Swell(float ph) {
    float s = 0.5 + 0.5 * sin(ph);
    return pow(s, 1.7) - 0.36;
}

// How rough the sea is at `p` (0.25 calm .. 1.35 building): broad stretches that drift with the wind.
float Rough(float2 p) {
    float n = Fbm(p / 2600 + float2(0.05, -0.11) * Time, 2);
    return lerp(0.42, 1.35, smoothstep(0.30, 0.72, n));
}

// The level, the waves' scale, each rogue kind's set (its size and its middle along its way, cm) and the lightning: the
// same over the picture, set once a pass (Begin).
static float LevelNow;
static float AmpNow;
static float2 SetNow[2];
static float LightNow;
// Each rogue kind's slot (its size, delay, speed and bend): the pass Sea's own.
static float4 Slot[2];

float Level() {
    return LevelNow;
}

float Amp() {
    return AmpNow;
}

// A rogue set: a short train of big swells travelling through along `dir`, its middle at `at` (cm along dir).
float Rogue(float2 p, float2 dir, float at, float width, float len, float seed) {
    float x = dot(p, dir) - at;
    // The train's crests bend a little across it, so it is not a straight ridge.
    float bend = 260 * (Noise(float2(dot(p, float2(-dir.y, dir.x)) / 1400, seed)) - 0.5);
    float env = exp(-(x + bend) * (x + bend) / (width * width));
    return env * Swell((x + bend) * (2 * PI / len));
}

// One kind of rogue set: a slot of `period` s each (the clock shifted by `shift`) holds one set or none, starting
// `start` cm before the middle and moving at `speed` cm/s. Each slot's set has its own size, delay, speed and bend
// (hashed by the slot and `seed`), so they never come round alike; the first slot's is the look's own. A set is
// thousands of cm off at its slot's ends, so a new slot changes nothing seen.
// The slot's (size, delay, speed, bend), and in ph the phase in it.
float4 RogueSlot(float period, float shift, float speed, float seed, out float ph) {
    float tt = Time + shift;
    float n = floor(tt / period);
    ph = tt - n * period;
    float amp = 1, delay = 0, v = speed, bend = 3.7;
    if (n > 0) {
        float2 id = float2(n, seed);
        amp = Hash(id) < 0.25 ? 0 : lerp(0.6, 1.3, Hash(id + 3.1));
        delay = 2 * Hash(id + 5.7);
        v = speed * lerp(1.1, 1.3, Hash(id + 8.3));
        bend = 3.7 + 11.3 * Hash(id + 9.9);
    }
    return float4(amp, delay, v, bend);
}

// The set of rogue kind kind (its slot worked out by BeginSea).
float RogueSet(float2 p, float2 dir, int kind, float width, float len) {
    // (none far from the middle, where a slot's end could be seen to drop a set)
    float near = saturate((10000 - length(p)) / 4000);
    return SetNow[kind].x * near * Rogue(p, dir, SetNow[kind].y, width, len, Slot[kind].w);
}

// The waves' height (cm) at world `p`, worked out, before Amp: three swells of incommensurate lengths and turns, their
// phases warped by slow noise, scaled by the sea's roughness; a little chop on top; rogue sets passing through.
float WavesAt(float2 p) {
    float t = Time;
    float r = Rough(p);
    float2 warp = (float2(Noise(p / 1700 + 1.3), Noise(p / 1700 + 8.1)) - 0.5) * 2.4;
    float h = 0;
    h += 15 * Swell(dot(p, float2(0.21, -0.978)) * (2 * PI / 1730) - t * 1.33 + warp.x);
    h += 10 * Swell(dot(p, float2(-0.47, -0.883)) * (2 * PI / 1170) - t * 1.71 + 2.1 + warp.y);
    h += 6 * Swell(dot(p, float2(0.73, -0.683)) * (2 * PI / 787) - t * 2.27 + 4.6 + warp.x * 0.7);
    h *= r;
    float chop = 3 * Crest(dot(p, float2(-0.86, 0.51)) * (2 * PI / 331) - t * 3.4 + warp.y * 2);
    chop += 2 * Crest(dot(p, float2(0.39, 0.92)) * (2 * PI / 219) - t * 4.3 + 1.9);
    h += chop * r * r + 7 * (Noise(p / 430 + float2(t * 0.30, -t * 0.22)) - 0.5);
    // Two kinds of set moving across the arena, one at most every 23 s and 31 s (one passes the camera about 4 s
    // in).
    float2 m = p - float2(0, Middle());
    h += 36 * RogueSet(m, float2(0.12, -0.993), 0, 1500, 1500);
    h += 26 * RogueSet(m, float2(-0.30, 0.954), 1, 1200, 1250);
    return h;
}

float LightningAt();

// The rogue sets, from the clock.
void BeginSea() {
    float ph;
    Slot[0] = RogueSlot(23.0, 13.0, 420, 1.3, ph);
    SetNow[0] = float2(Slot[0].x, (ph - Slot[0].y) * Slot[0].z - 5200);
    Slot[1] = RogueSlot(31.0, 4.0, 360, 7.9, ph);
    SetNow[1] = float2(Slot[1].x, (ph - Slot[1].y) * Slot[1].z - 6100);
}

// What is the same over the picture, once a frame (Tex1, two pixels): the rogue sets (their middles rounded to 8 cm,
// which the reach of the waves allows for), then the lightning.
float4 Shared(ScreenIn i) : SV_Target {
    BeginSea();
    return i.pos.x < 1 ? float4(SetNow[0], SetNow[1]) : float4(LightningAt(), 0, 0, 0);
}

// The pass's shared values.
void Begin() {
    LevelNow = LevelAt();
    AmpNow = AmpAt();
    float4 sets = Tex1.Load(int3(0, 0, 0));
    SetNow[0] = sets.xy;
    SetNow[1] = sets.zw;
    LightNow = Tex1.Load(int3(1, 0, 0)).x;
}

// The sea made once a frame as a picture (Tex0, the pass Sea), which every look-up of the waves reads: fine about the
// stage's front (8 cm a texel across, 16 in depth; the shortest wave is 219 cm), coarser the further out, the whole sea in it. SEA_REACH is how far
// out (cm) a texel has grown to four times that, SEA_BEFORE how far before the front plane it starts.
static const float SEA_REACH = 4000;
static const float SEA_BEFORE = 600;
// The step (cm) the waves' slopes are taken over.
static const float SEA_STEP = 12;

// World `p`'s place in the picture, and back.
float2 SeaUV(float2 p) {
    float y = p.y - Middle();
    float x = max(Params[1].x + SEA_BEFORE - p.x, 0);
    return float2(0.5 + 0.5 * y / (abs(y) + SEA_REACH), x / (x + SEA_REACH));
}

float2 SeaPlace(float2 uv) {
    float s = uv.x * 2 - 1;
    return float2(Params[1].x + SEA_BEFORE - SEA_REACH * uv.y / (1 - uv.y), Middle() + SEA_REACH * s / (1 - abs(s)));
}

// x the waves' height (cm, before Amp), y and z how much it grows over SEA_STEP in x and y, w how rough the sea is.
float4 Sea(ScreenIn i) : SV_Target {
    BeginSea();
    float2 p = SeaPlace(i.uv);
    float h = WavesAt(p);
    return float4(h, WavesAt(p + float2(SEA_STEP, 0)) - h, WavesAt(p + float2(0, SEA_STEP)) - h, Rough(p));
}

float4 SeaAt(float2 p) {
    return Tex0.SampleLevel(Clamp, SeaUV(p), 0);
}

// The light shafts' bands under the water, once a frame as a strip (Tex2): BANDS noise cells about the stage's middle.
static const float BANDS = 128;
static const float BAND_WIDE = 230;

float BandMiddle() {
    return floor(Middle() / BAND_WIDE);
}

float4 Bands(ScreenIn i) : SV_Target {
    float band = Noise(float2((i.uv.x - 0.5) * BANDS + BandMiddle(), Time * 0.15));
    return pow(saturate(band * 1.25 - 0.15), 4);
}

// The waves' height (cm) at world `p`, before Amp.
float Waves(float2 p) {
    return SeaAt(p).x;
}

// The most the waves reach over the level, before Amp (the swells, chop, noise and rogue sets at their most), for
// rays that cannot meet them.
static const float WAVE_TOP = 90;

// The most a rogue kind's set lifts the waves anywhere from a to b (UE x, y), before its swell: its envelope at the
// nearest of them to its middle line (its crests bend 130 cm at most either way).
float RogueMost(float2 a, float2 b, float2 dir, int kind, float width) {
    float at = SetNow[kind].y;
    float2 mid = float2(0, Middle());
    float xa = dot(a - mid, dir) - at;
    float xb = dot(b - mid, dir) - at;
    float x = max((xa > 0) == (xb > 0) ? min(abs(xa), abs(xb)) : 0, 138) - 138;
    return SetNow[kind].x * exp(-x * x / (width * width));
}

// How far over the level the waves reach anywhere from a to b, before Amp (the swells, chop and noise at their most and
// the rogue sets as near as they come), a centimetre wide of the most.
float WaveReach(float2 a, float2 b) {
    float r = 36 * RogueMost(a, b, float2(0.12, -0.993), 0, 1500)
        + 26 * RogueMost(a, b, float2(-0.30, 0.954), 1, 1200);
    return 26.8 + 6.65 + 3.5 + 0.64 * r + 1;
}

float Height(float2 p) {
    return Level() + Amp() * Waves(p);
}

float3 SurfaceNormal(float2 p) {
    float2 h = SeaAt(p).yz;
    return normalize(float3(-h * Amp() * 1.6, SEA_STEP));
}

// Foam: patchy, streaked white where the crest rises over `on` (0..1).
float Foam(float2 q, float on) {
    float n = Fbm(q, 3);
    return saturate(on * 1.6 - 0.25) * smoothstep(0.35, 0.65, n + on * 0.35);
}

// Above water: the storm. The sky darkens toward the top, everything cools and dims, lightning flashes.
// One strike `dt` s ago: a double flicker, then a fade.
float Strike(float dt) {
    return dt >= 0 ? (exp(-dt * 7) + 0.7 * exp(-abs(dt - 0.12) * 30)) : 0;
}

// The first two strikes at their set seconds of the rise; after them, one strike or none in each 6 s of the clock at
// a hashed moment and strength, now and then a second close behind it, so strikes never fall into a rhythm.
float Lightning() {
    return LightNow;
}

float LightningAt() {
    float age = Age();
    float f = Strike(age - Params[1].y) + Strike(age - Params[1].z);
    float slot = floor(Time / 6.0);
    [loop] for (int k = -1; k <= 0; k++) {
        float2 id = float2(slot + k, 41.7);
        if (Hash(id) < 0.7) {
            float at = (slot + k + 0.05 + 0.9 * Hash(id + 2.3)) * 6.0;
            // (none before the set two have passed: the strike's moment on the rise's clock)
            float on = step(Params[1].z + 1.5, age - (Time - at)) * lerp(0.45, 1.0, Hash(id + 4.1));
            f += on * Strike(Time - at);
            if (Hash(id + 6.7) < 0.35) {
                f += on * 0.8 * Strike(Time - at - 0.35 - 1.3 * Hash(id + 8.9));
            }
        }
    }
    return f * StormOn();
}

float4 Storm(ScreenIn i) : SV_Target {
    Begin();
    float3 seen = SceneColor(i.uv);
    if (StormOn() <= 0) {
        return float4(seen, 1);
    }
    float3 col = seen;
    float3 P = SceneWorld(i.pos.xy, i.uv);
    float far = saturate((length(P - CameraOrigin.xyz) - 18000) / 10000);
    // Overall: cooler, dimmer, a little desaturated.
    float lum = dot(col, float3(0.3, 0.59, 0.11));
    col = lerp(col, lum * float3(0.75, 0.9, 1.1), 0.35) * 0.72;
    // The sky: toward a heavy storm grey-blue, darkest at the top of the picture.
    float top = 1 - smoothstep(0.0, 0.55, i.uv.y);
    float sky = max(far, 0.45 * top);
    col = lerp(col, STORM_SKY * (0.6 + 0.8 * lum) * lerp(1.0, 0.55, top), saturate(sky * 0.85));
    // Rolling clouds in the sky.
    [branch] if (far > 0) {
        float cloud = Fbm(float2(i.uv.x * 3 + Time * 0.05, i.uv.y * 5), 4);
        col *= lerp(1.0, 0.65 + 0.6 * cloud, far);
    }
    float flash = Lightning();
    col = col * (1 + 1.1 * flash) + float3(0.5, 0.6, 0.75) * flash * (0.15 + 0.6 * far);
    return float4(lerp(seen, col, StormOn()), 1);
}

// Whether a splash is live (the game's: Params[4..7]).
bool AnySplash() {
    bool on = false;
    for (int k = 0; k < 4; k++) {
        on = on || (Params[4 + k].y >= 0 && Params[4 + k].y <= 1.6);
    }
    return Game() && on;
}

// What the surface mirrors at a point over the scene's point P (under the water, the surface at `level`): the scene at
// P's mirror image over the surface, looked up on the picture (exact for a wall standing in the water, near enough
// for the rest), bent by the waves' normal n; where that image is off the picture or hidden behind something nearer
// (a fighter, a platform before the water), `other`. `got` is how much of it is the picture's.
float3 Mirror(float3 C, float3 P, float level, float3 n, float3 other, out float got) {
    float3 Q = float3(P.x, P.y, 2 * level - P.z);
    float2 uv = ScreenUV(Q - C) + n.xy * float2(0.02, -0.03);
    float dQ = length(Q - C);
    float2 inside = saturate(min(uv, 1 - uv) / 0.04);
    got = inside.x * inside.y;
    float3 col = other;
    if (got > 0) {
        float dS = length(SceneWorld(saturate(uv) * Screen.xy, saturate(uv)) - C);
        got *= smoothstep(0.75, 0.9, dS / dQ);
        col = SceneColor(uv);
    }
    return lerp(other, col, got);
}

// The scene just over the horizon in the view's column (the sky, the far sea, the haze where the far surface meets
// it), and in w how far back that is: 1 when it is past `t` (the water's point), 0 when it stands before it.
float3 Horizon(float3 d, float t, out float w) {
    float3 h = normalize(float3(d.xy, 0)) * 1e6;
    float2 uv = ScreenUV(h) - float2(0, 3 * Screen.w);
    w = 0;
    if (any(uv < 0) || any(uv > 1)) {
        return 0;
    }
    w = step(t, length(SceneWorld(uv * Screen.xy, uv) - CameraOrigin.xyz));
    return SceneColor(uv);
}

// The far scene along the horizon, the same over the whole picture: the mean of the scene just over the horizon at
// eight headings across the view, of those far off (the sky, far hills; not a pillar standing before them), and in w
// how sure that is (0 when none was).
float3 HorizonMean(out float w) {
    float4 c = mul(float4(0, 0, 0.5, 1), ClipToWorld);
    float3 f = normalize(float3(c.xy / c.w, 0));
    float3 side = float3(-f.y, f.x, 0);
    float3 sum = 0;
    w = 0;
    [unroll] for (int k = 0; k < 8; k++) {
        float a = (k - 3.5) * 0.11;
        float2 uv = ScreenUV((f * cos(a) + side * sin(a)) * 1e6) - float2(0, 3 * Screen.w);
        if (all(uv > 0) && all(uv < 1)) {
            float on = step(15000, length(SceneWorld(uv * Screen.xy, uv) - CameraOrigin.xyz));
            sum += SceneColor(uv) * on;
            w += on;
        }
    }
    float3 m = sum / max(w, 1);
    w = saturate(w / 3);
    return m;
}

// The water, seen along the ray from the camera to the scene's point.
float Ripples(float2 p, float thick);
float Splashes(float3 C, float3 dn, float dist);
float SplashFoam(float2 p, float fp);

// The march's even steps through the waves' slab and the halvings after the first under the surface.
static const int MARCH = 24;
static const int HALVE = 5;

float4 Flood(ScreenIn i) : SV_Target {
    Begin();
    float3 C = CameraOrigin.xyz;
    float3 P = SceneWorld(i.pos.xy, i.uv);
    float3 d = P - C;
    float dist = min(length(d), 200000);
    float3 dn = d / max(length(d), 1e-3);
    P = C + dn * dist;
    float3 seen = SceneColor(i.uv);
    float3 scene = seen;

    float level = Level();
    float amp = Amp();
    // A ray that stays over the highest wave and its spray (150 cm) meets no water.
    if (min(C.z, P.z) > level + WAVE_TOP * amp + 150) {
        return float4(seen, 1);
    }
    float hmax = level + 75 * amp;
    float hmin = level - 30 * amp;
    float xf = Params[1].x;

    // Where the ray enters the water: across the front plane (below its wavy top), or down through the surface.
    float enter = -1;
    bool front = false;
    float sFront = (C.x > xf && dn.x < 0) ? (xf - C.x) / dn.x : 0;
    float rim = 1e9;
    if (sFront > 0 && sFront < dist) {
        float3 Q = C + dn * sFront;
        float hq = Height(Q.xy);
        if (Q.z < hq) {
            enter = sFront;
            front = true;
            rim = hq - Q.z;
        }
    }
    float3 n = float3(0, 0, 1);
    if (!front && dn.z < 0) {
        float s0 = max(sFront, (C.z - hmax) / -dn.z);
        float s1 = min(dist, (C.z - hmin) / -dn.z);
        // (the slab's top brought down to the most the waves reach on this stretch of the ray)
        if (s0 < s1) {
            float top = min(level + amp * WaveReach((C + dn * s0).xy, (C + dn * s1).xy), hmax);
            s0 = max(s0, (C.z - top) / -dn.z);
        }
        if (s0 < s1) {
            // March down the slab in even steps to the first under the surface, then halve the step between it and
            // the one before a few times and land between the two by their heights over the surface. One height
            // look-up a step: the steps and the halvings are one loop.
            float stride = (s1 - s0) / MARCH;
            float lo = s0, hi = s0, flo = 1, fhi = 0;
            bool hit = false;
            int halved = 0;
            [loop] for (int k = 0; k <= MARCH + HALVE; k++) {
                float s = hit ? (lo + hi) * 0.5 : s0 + stride * k;
                float3 R = C + dn * s;
                float f = R.z - Height(R.xy);
                if (!hit) {
                    if (f < 0) {
                        hit = true;
                        hi = s;
                        fhi = f;
                    } else if (k == MARCH) {
                        break;
                    } else {
                        lo = s;
                        flo = f;
                    }
                } else {
                    if (f < 0) {
                        hi = s;
                        fhi = f;
                    } else {
                        lo = s;
                        flo = f;
                    }
                    if (++halved == HALVE) {
                        break;
                    }
                }
            }
            if (hit) {
                enter = lerp(lo, hi, saturate(flo / max(flo - fhi, 1e-4)));
            }
        }
        // A point under the surface the march stepped over (the ray grazing a trough).
        if (enter < 0 && P.z < Height(P.xy) && dist < 100000) {
            enter = dist;
        }
    }
    if (enter < 0) {
        // Spray over the waterline where a big crest breaks: specks flung up and falling back, on the front plane.
        if (sFront > 0 && sFront < dist) {
            float3 Q = C + dn * sFront;
            float hw = Waves(Q.xy);
            float up = Q.z - (level + amp * hw);
            float brk = smoothstep(17, 27, hw) * (0.5 + 0.5 * Noise(float2(Q.y / 500, Time * 0.7)));
            float tall = 40 + 110 * brk;
            if (up > 0 && up < tall && brk > 0.01) {
                float3 spray = 0;
                [loop] for (int k = 0; k < 2; k++) {
                    float size = 22 + 12 * k;
                    float2 q = float2(Q.y - Time * 140, up + Time * (60 - 140 * frac(Time * 0.6 + k * 0.5))) / size + 5.1 * k;
                    float2 cell = floor(q);
                    float pick = Hash(cell + 1.7 * k);
                    float2 at = 0.2 + 0.6 * Hash2(cell);
                    float rr = length((frac(q) - at) * size);
                    spray += saturate(1 - rr / (3 + 4 * pick)) * step(0.45, pick);
                }
                float fade = brk * saturate(1 - up / tall);
                scene = lerp(scene, FOAM * (0.6 + 0.5 * Lightning()), saturate(spray.x * fade * 1.2));
                // A soft mist over the break.
                scene = lerp(scene, FOAM * 0.45, 0.30 * brk * saturate(1 - up / (tall * 0.7)));
            }
        }
        return float4(lerp(seen, scene, Appear()), 1);
    }

    float3 E = C + dn * enter;
    float hp = Height(P.xy);
    float below = max(hp - P.z, 0);
    float path = max(dist - enter, 0);
    bool surface = !front && path > 0.5;

    // Refraction: the scene below wobbles by the waves (the surface's slope, or a current behind the front plane).
    float2 wob;
    if (surface) {
        n = SurfaceNormal(E.xy);
        float calm = saturate((enter - 3500) / 9000);
        n = normalize(lerp(n, float3(0, 0, 1), calm * 0.7));
        wob = n.xy * float2(0.020, 0.030);
    } else {
        float2 q = float2(P.y / 140 + Time * 0.6, P.z / 110 - Time * 0.9);
        wob = (float2(Noise(q), Noise(q + 5.3)) - 0.5) * 0.010;
    }
    wob *= saturate(path / 300 + below / 120);
    float2 ruv = i.uv + wob * float2(Screen.y * Screen.z, 1);
    float3 under = SceneColor(ruv);
    // Graded under the water: less colour, dimmer with depth (the light is taken from above).
    float ul = dot(under, float3(0.3, 0.59, 0.11));
    under = lerp(under, ul * float3(0.55, 1.0, 1.05), 0.35) * lerp(0.52, 0.36, saturate(below / 900));

    // Caustics on what faces up under the water: a dim moving net.
    float3 N = SceneNormal(i.pos.xy);
    if (N.z > 0.25 && below > 0) {
        float2 cq = P.xy / 150 + (float2(Noise(P.xy / 300 + Time * 0.2), Noise(P.xy / 300 - Time * 0.2)) - 0.5) * 1.6;
        float2 c = Cells(cq, Time * 1.7);
        float caus = smoothstep(0.22, 0.02, c.y - c.x);
        under *= 1 + caus * 1.6 * N.z * exp(-below / 700) * saturate(below / 25);
    }

    // The optical length: mostly the depth below the surface (the side view reads water by its depth), some of the path.
    float opt = below * 1.1 + path * 0.22;
    // (never quite opaque: a fighter knocked deep stays a dim shape, not only its outline)
    float3 trans = max(exp(-opt * SIGMA), float3(0.10, 0.24, 0.28) * exp(-below / 2500));
    float3 murk = lerp(MURK, DEEP, saturate(below / 1500));
    float3 col = under * trans + murk * (1 - trans);

    // Shafts of light down from the surface: slanted bands, strongest near the top, swaying.
    float3 shafts = 0;
    float span = min(path, 2500);
    [loop] for (int k = 0; k < 6; k++) {
        float3 R = E + dn * (span * (k + 0.5) / 6);
        float dz = max(level - R.z, 0);
        float at = (R.y + R.z * 0.45) / BAND_WIDE + 0.4 * sin(Time * 0.35) - BandMiddle();
        float band = Tex2.SampleLevel(Clamp, float2(at / BANDS + 0.5, 0.5), 0).x;
        shafts += band * exp(-dz / 420) * saturate(dz / 25);
    }
    col += SHAFT * shafts / 6 * saturate(span / 400 + below / 200) * 0.9;

    // Silt drifting in the water: specks on three sheets across the view.
    float3 silt = 0;
    [loop] for (int k = 0; k < 3; k++) {
        float x = xf - 120 - k * 520;
        float s = (x - C.x) / dn.x;
        if (s > enter && s < dist) {
            float3 Q = C + dn * s;
            float size = 80 + 35 * k;
            float2 q = float2(Q.y + Time * (14 + 6 * k), Q.z - Time * 7 + 9 * sin(Time * 0.7 + k)) / size + 7.3 * k;
            float2 cell = floor(q);
            float pick = Hash(cell + 3.1);
            float2 at = 0.2 + 0.6 * Hash2(cell);
            float r = length((frac(q) - at) * size);
            float dot1 = saturate(1 - r / (3.5 + 3 * pick)) * step(0.82, pick);
            // (its depth looked up only for a speck there)
            if (dot1 > 0) {
                silt += dot1 * saturate((Height(Q.xy) - Q.z) / 30) * exp(-(s - enter) / 1800);
            }
        }
    }
    col += float3(0.35, 0.55, 0.52) * silt * 0.3;

    // The top: the surface seen from above (gloss, sky, foam), and the rim of the front plane's waterline.
    float wv = Waves(E.xy);
    float crest = saturate((wv - 15) / 14) * (1 - saturate((enter - 3000) / 7000) * 0.5);
    // How far behind the stage the surface is seen, and where it meets far scenery, the shallow margin it thins out
    // over instead of cutting the scenery off.
    float farS = smoothstep(1500, 9000, xf - E.x);
    float shore = surface ? lerp(1, smoothstep(0, max(40, dist * 0.0066), below), smoothstep(2000, 6000, xf - P.x)) : 1;
    if (surface) {
        float3 r = reflect(dn, n);
        // The water's body: dark teal, its faces toward the storm light a lighter green, the rest deep (toon-banded
        // a little, as the game's light is).
        float3 toLight = normalize(float3(-1, 0.25, 0.32));
        float lit = saturate(dot(n, normalize(float3(-0.6, 0.3, 0.75))) * 1.4 - 0.55);
        lit = floor(lit * 3 + 0.5) / 3;
        float3 body = lerp(float3(0.004, 0.030, 0.040), float3(0.020, 0.115, 0.115), lit);
        col = lerp(col, body, 0.75);
        // The sky and the stage mirrored, more of them far off, where the view grazes the water.
        float got;
        float3 mir = Mirror(C, P, level, n, STORM_SKY * 0.9, got);
        float3 sky = lerp(STORM_SKY * 0.9, mir * 0.6, lerp(0.25, 0.75, farS));
        float fres = lerp(0.08, lerp(0.35, 0.6, farS), pow(1 - saturate(dot(n, -dn) * 4), 2));
        col = lerp(col, sky, fres);
        float spec = pow(saturate(dot(r, toLight)), 120);
        float near = 1 - saturate((enter - 2500) / 6000);
        col += float3(0.7, 0.85, 0.9) * spec * (0.5 * near + 1.0 * Lightning());
        // Foam as wind streaks: long thin lines along the wind (sim -y), thickest on the big crests, thin in the
        // troughs behind them, absent where the sea is calm.
        float2 wq = float2(E.y / 900 + Time * 0.12, E.x / 38);
        float streak = smoothstep(0.58, 0.78, Fbm(wq + float2(0, Noise(E.xy / 1200) * 3), 3));
        float rough = smoothstep(0.7, 1.2, SeaAt(E.xy).w);
        float f = max(crest * smoothstep(0.35, 0.6, Fbm(E.xy / float2(160, 45) + Time * 0.2, 3)), streak * rough * 0.45);
        col = lerp(col, FOAM * (0.55 + 0.5 * Lightning()), f * 0.9);
        // Rain rings on the surface (thicker far off, where they are packed into a fine shimmer).
        float rip = Ripples(E.xy, 2.0 + enter * 0.0006) * Params[1].w * StormOn();
        col = lerp(col, FOAM * 0.6, saturate(rip * 0.5));
        if (AnySplash()) {
            col = lerp(col, FOAM * (0.75 + 0.5 * Lightning()), SplashFoam(E.xy, enter * 0.0011) * 0.85);
        }
        // Far off the rain hazes the sea into the far scene, and the last degree or so before the horizon goes over to
        // the scene just above it.
        if (enter > 6000) {
            float hm;
            float3 far = HorizonMean(hm);
            col = lerp(col, far, hm * 0.75 * smoothstep(6000, 30000, enter));
        }
        float hw;
        float3 hz = Horizon(dn, enter, hw);
        col = lerp(col, hz, hw * farS * (1 - smoothstep(0.003, 0.04, -dn.z)));
    }
    // The waterline: where the water meets a thing (the scene's point just under the surface), a foamy lip.
    // (none on far scenery: there the surface thins out over its shallow margin)
    float lip = surface ? saturate(1 - below / 30) * saturate(1 - path / 500) * (1 - smoothstep(4000, 12000, xf - P.x)) : 0;
    // The front plane's wavy top: a bright edge, frothy on its crests.
    float edge = front ? saturate(1 - rim / 12) : 0;
    // Whitecaps hang down from the crests of the line, broken into clots.
    float capOn = saturate((Waves(E.xy) - 17) / 12);
    float froth = front ? Foam(float2(E.y / 40 + Time * 0.5, rim / 25 + Time * 0.3), capOn) * saturate(1 - rim / (25 + 60 * capOn)) : 0;
    float white = max(max(lip * 0.8, edge * 0.85), froth);
    col = lerp(col, FOAM * (0.6 + 0.5 * Lightning()), white);
    // A cool sheen just under the line, where light comes through the surface.
    float glow = front ? exp(-rim / 40) : exp(-below / 40) * saturate(1 - path / 900);
    col += float3(0.03, 0.12, 0.12) * glow;
    // The lightning lights the water too.
    col += murk * 4 * Lightning() * exp(-below / 600);
    return float4(lerp(seen, col, Appear() * shore), 1);
}

// Rain in the world: drops fall on vertical sheets at many depths across the view, each sheet drawn only where it
// is in front of the scene and above the water, so a streak ends where it meets the surface (or a thing) and none
// fall under the water. Where a drop lands on the water a small crown of droplets jumps up. Every drop's and splash's
// place and timing is hashed afresh per fall, so nothing repeats on a grid or a cycle.
float4 Rain(ScreenIn i) : SV_Target {
    Begin();
    float3 col = SceneColor(i.uv);
    float3 C = CameraOrigin.xyz;
    float3 P = SceneWorld(i.pos.xy, i.uv);
    float3 d = P - C;
    float dist = length(d);
    float3 dn = d / max(dist, 1e-3);
    float level = Level();
    float amp = Amp();
    float rain = 0;
    float splash = 0;
    // (no rain while the storm is off)
    int sheets = StormOn() > 0 ? 12 : 0;
    [loop] for (int k = 0; k < sheets; k++) {
        // Sheets from near the camera to behind the stage, their spacing jittered.
        // (none in front of the front plane: there the camera looks down past a sheet onto the water body)
        float x = Params[1].x - (k == 0 ? 0 : k * 330 + 140 * Hash(float2(k, 1.7)));
        float s = (x - C.x) / dn.x;
        if (dn.x >= 0 || s <= 0 || s >= dist) {
            continue;
        }
        float3 Q = C + dn * s;
        // (the waves looked up only near the water: a drop over their top is over them by 45 cm at least)
        float above = Q.z > level + WAVE_TOP * amp + 45 ? 100 : Q.z - (level + amp * Waves(Q.xy));
        if (above < -4) {
            continue;
        }
        // A streak is about a pixel wide whatever its distance.
        float px = s * 0.00055;
        // The drops: cells in (slanted y, z rising with the fall), one drop or none per cell, its place random.
        float speed = 1500 + 200 * Hash(float2(k, 4.2));
        float cw = 34 + 3 * k;
        float ch = 420;
        float u = Q.y + Q.z * 0.24 + 37 * k;
        float v = Q.z + Time * speed + 911 * k;
        float2 cell = float2(floor(u / cw), floor(v / ch));
        float pick = Hash(cell + 0.37 * k);
        // (a cell holds a drop by chance)
        if (pick <= 0.27) {
            float u0 = (cell.x + 0.15 + 0.7 * Hash(cell + 5.1)) * cw;
            float v0 = (cell.y + 0.8 * Hash(cell + 9.3)) * ch;
            float len = 70 + 70 * Hash(cell + 2.2);
            float across = saturate(1 - abs(u - u0) / max(px * 1.2, 0.8));
            float along = v - v0;
            float streak = across * smoothstep(0, len * 0.25, along) * smoothstep(len, len * 0.4, along);
            // (the streak's bottom fades in the last few cm above the water: it ends on the surface)
            rain += streak * saturate(above / 6) * lerp(1.0, 0.55, k / 11.0);
        }

        // Splashes where drops land: cells along the sheet's waterline; each cell fires at random moments, at a
        // random place, the near sheets sparse, the far ones dense.
        if (above < 45) {
            float sw = lerp(260, 60, k / 11.0);
            float c = floor((Q.y + 53 * k) / sw);
            float rate = 1.4 + 1.6 * Hash(float2(c, k + 0.5));
            float tt = Time * rate + Hash(float2(c, k + 7.7));
            float key = floor(tt);
            float ph = frac(tt);
            float2 id = float2(c * 1.31 + key * 7.13, k + key * 0.173);
            if (Hash(id) < 0.7) {
                float y0 = (c + 0.1 + 0.8 * Hash(id + 3.3)) * sw - 53 * k;
                float dy = Q.y - y0;
                float size = lerp(1.0, 0.65, k / 11.0);
                float dotr = max(px * 1.1, 1.6) * size;
                float crown = 0;
                [loop] for (int j = 0; j < 4; j++) {
                    float jr = Hash(id + j * 1.7);
                    float vx = (j - 1.5) * (14 + 14 * jr) * size;
                    float vz = (34 + 30 * jr) * size;
                    float2 at = float2(vx * ph, vz * ph - 85 * size * ph * ph);
                    float r = length(float2(dy, above) - at);
                    crown += saturate(1 - r / dotr);
                }
                // A white flick on the surface where it hit, spreading and fading.
                float flick = saturate(1 - abs(dy) / (4 + 24 * ph * size)) * saturate(1 - above / max(px * 1.5, 2));
                splash += (crown * (1 - ph * 0.7) + flick * (1 - ph) * 0.6) * step(-1, above);
            }
        }
    }
    float3 tint = float3(0.55, 0.62, 0.70) * (1 + 2 * Lightning());
    col += tint * rain * 0.45 * Params[1].w * StormOn();
    col = lerp(col, FOAM * 0.7 * (1 + Lightning()), saturate(splash * 0.75 * Params[1].w * StormOn()));
    // Splashes where fighters cross the surface.
    if (AnySplash()) {
        col = lerp(col, FOAM * (0.75 + 0.5 * Lightning()), Splashes(C, dn, dist) * Appear());
    }
    return float4(col, 1);
}

// The splashes' white (0..1) on the ray from C along dn to the scene at dist: each a crown of drops thrown up from
// the fighters' plane (UE X 0) and falling back, and a mound of white water bursting up and collapsing, on the waves
// there (the foam on the top is SplashFoam's). Drops are hashed afresh per splash (its seed), so no two look alike.
float Splashes(float3 C, float3 dn, float dist) {
    float s = -C.x / min(dn.x, -1e-5);
    if (!Game() || s <= 0 || s > dist + 60) {
        return 0;
    }
    float3 Q = C + dn * s;
    float px = s * 0.00055;
    // (from the waves there, so the white sits on them)
    float up = Q.z - Height(Q.xy);
    float white = 0;
    [loop] for (int k = 0; k < 4; k++) {
        float4 sp = Params[4 + k];
        float age = sp.y;
        float dy = Q.y - sp.x;
        if (age < 0 || age > 1.6 || abs(dy) > 520 || up < -30 || up > 460) {
            continue;
        }
        float str = sp.z;
        // The mound: up then down in about 0.6 s, its top broken by noise.
        float wid = 28 + 40 * str + 160 * age;
        float hgt = (40 + 120 * str) * sin(saturate(age / 0.65) * PI) * saturate(1 - dy * dy / (wid * wid));
        hgt *= 0.7 + 0.5 * Noise(float2(dy / 14 + sp.w * 31, age * 6));
        // (none where it is only a few cm high: its sides and its end are no line along the surface)
        float mound = smoothstep(max(px, 2), -max(px, 2), up - hgt) * smoothstep(-12, 0, up)
            * smoothstep(4, 14, hgt);
        // Frothy, not solid: clots of white over a thinner body, torn more toward its top.
        float froth = Fbm(float2(dy / 22 + sp.w * 13, (up - age * 90) / 22), 3);
        mound *= lerp(0.35, 1, smoothstep(0.35 + 0.25 * saturate(up / max(hgt, 1)), 0.7, froth));
        // The crown's drops.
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

// Rings where drops land on the surface seen from above (the Flood pass's), random in place and time.
float Ripples(float2 p, float thick) {
    float sum = 0;
    for (int l = 0; l < 2; l++) {
        float size = l == 0 ? 150 : 97;
        float2 q = p / size + l * 0.5;
        float2 c = floor(q);
        float rate = 0.9 + 1.2 * Hash(c + l * 3.1);
        float tt = Time * rate + Hash(c + 7.7 + l);
        float key = floor(tt);
        float ph = frac(tt);
        float2 id = c + float2(key * 7.13, key * 3.71 + l);
        if (Hash(id) < 0.55) {
            float2 at = (c + 0.25 + 0.5 * Hash2(id + 1.3)) * size - l * 0.5 * size;
            float rad = 4 + 30 * ph;
            float dd = length(p - at);
            sum += saturate(1 - abs(dd - rad) / thick) * (1 - ph) * (1 - ph);
        }
    }
    return sum;
}

// A splash's foam on the top seen from above at world (x, y) (UE): a broken ring spreading from where the fighter
// crossed, and white water inside it early on. fp: a pixel's size there (cm).
float SplashFoam(float2 p, float fp) {
    float foam = 0;
    [loop] for (int k = 0; k < 4; k++) {
        float4 sp = Params[4 + k];
        float age = sp.y;
        if (!Game() || age < 0 || age > 1.6) {
            continue;
        }
        float2 o = p - float2(0, sp.x);
        float r = length(o);
        float rad = (25 + 30 * sp.z) + 230 * sqrt(age);
        if (r > rad + 60) {
            continue;
        }
        float thick = max(6 + 10 * age, fp);
        float a = atan2(o.y, o.x);
        float torn = step(0.42, Noise(float2(a * 4 + sp.w * 23, age * 2)));
        float edge = saturate(1 - abs(r - rad) / thick) * torn;
        float inner = smoothstep(rad, rad * 0.4, r) * saturate(1 - age * 1.6)
            * smoothstep(0.4, 0.7, Fbm(o / 18 + sp.w * 7, 2));
        foam = max(foam, max(edge, inner) * saturate((1.6 - age) / 0.6) * lerp(0.6, 1, sp.z));
    }
    return saturate(foam);
}
