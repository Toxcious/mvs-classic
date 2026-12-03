// (the port's own) Rain and Thunder over a stage: two screen passes each.
//   Sky:  the grade (overcast or storm), the sky's clouds, mist low and far, wet up-facing surfaces (darker, glossy,
//         a blurred reflection, a few mirroring pools) with ripple rings where drops land, and (Thunder) the
//         lightning's side light and rim and a far bolt behind the scenery.
//   Rain: streaks on vertical sheets at many depths, each drawn only in front of the scene so it ends on what it
//         meets, a near one also on the stage's ground or platform over it on the picture (`Shelter`); splashes
//         thrown up from the impacts the rings start from; far rain haze. Neither rings nor splashes under cover.
// Params[0]: rain strength, rain density (a cell's chance of a drop), the time of day under it (0 none: the look
//            alone, 1 day, 2 sunset, 3 night: drawn first, its light taken by the cloud, the mist and the drops),
//            nearest sheet X (cm).
// Params[1]: mist top Z (cm), mist strength, wet strength, splash strength.
// Params[2]: darkness 0..1, how much the far scene gives way to the sky, mean slant (dy per dz), gust amount 0..1.
// Params[3]: lightning strength, the shape seeds of the two strikes below, the bolt's distance (cm along the view: it
//            shows only where the scene lies beyond it).
// Params[4]: indoors (1: no sky painted, no rain over the stage, no wet cover, no bolt; the lightning lights the far
//            surfaces and fills the room softly), back wall X (cm: indoor rain falls from there back), the scene's
//            distance (cm) beyond which indoor rain shows (the openings), indoor rain strength.
// Params[5], Params[6]: Thunder's two strikes (`weather::strikes`: the one flashing or last flashed, the next): seconds
//            since it flashed (under 0 not yet), strength (0 none), side 0..1 (left .. right), a bolt drawn (1).
// Params[7]: the frame's fade (each pass ends in a lerp from the scene's colour by it), the weather's seed 0..1, the
//            time of day's sun or moon on the screen (uv: Rain's cloud glows there).
// Every drop, ring and splash is hashed afresh per event: nothing sits on a grid or repeats on a cycle.

static const float3 OVERCAST = float3(0.17, 0.185, 0.205);
static const float3 STORMSKY = float3(0.030, 0.040, 0.055);
// Over a time of day: the cloud's and the mist's tint (sunset; night, Rain's and Thunder's), the drops' tint, and
// the glow of the sun or the moon behind Rain's cloud (day, sunset, night).
static const float3 DUSK_SKY = float3(1.35, 0.92, 0.78);
static const float3 NIGHT_SKY = float3(0.26, 0.31, 0.5);
static const float3 NIGHT_STORM = float3(0.55, 0.6, 0.85);
static const float3 DUSK_DROP = float3(1.12, 0.92, 0.78);
static const float3 NIGHT_DROP = float3(0.45, 0.52, 0.72);
static const float3 DAY_GLOW = float3(0.45, 0.43, 0.38);
static const float3 DUSK_GLOW = float3(0.7, 0.38, 0.17);
static const float3 NIGHT_GLOW = float3(0.06, 0.072, 0.096);

// The custom depth (the fighters, for their outline): the rain passes see through a fighter when looking for cover.
Texture2D<float> CustomDepthTex : register(t11);

// What the rain lands on: scenery nearer than the stage's plane (UE X, cm: just behind the platforms' front faces;
// the fighters stand at 0) is the stage's own ground, its platforms and what hangs over them. A drop on a sheet nearer
// than that plane, less `SHELTER_REACH` behind it, ends on what lies over it on the picture; further sheets fall on.
// The cover is looked for up the picture along the drops' slant, `SHELTER_STEPS` looks `SHELTER_STEP` pixels apart
// (at 1080 lines): its length must cross the gap between a platform and the floor, its step stay under a platform's
// thickness.
// Unverified: the plane read off depth-band pictures of Sky Arena (platform fronts at X -100..-200, the floor's front
// at +250) and Tree Fort (the decks' fronts 0..+300, the tree house from -400 back); the other stages taken alike.
static const float STAGE_PLANE = -250;
static const float SHELTER_REACH = 600;
static const int SHELTER_STEPS = 16;
static const float SHELTER_STEP = 16;
// The puddles: the noise level a pool starts at (higher: fewer, smaller), how much of the wet ground's colour shows
// under its water, its least mirror share and how much of the wet ground the pool's look takes (kept under 1 so a
// pool mirroring a dark storm does not read as a hole).
static const float POOL_LEVEL = 0.69;
static const float POOL_DARK = 0.6;
static const float POOL_MIRROR = 0.2;
static const float POOL_SHARE = 0.55;

static float T;
static float Thunder;
static float Flash;
static float3 FlashDir;
static float BoltAge;
static float BoltSide;
static float BoltX;
static float BoltSeed;
static float Slope;
static float Drift;
static float GustT;
static float Indoor;
static float AtDusk;
static float AtNight;
static float3 SkyTint;
static float3 DropTint;
static float3 Glow;

// ---- wind: drift D(T) (the lateral move per unit of fall speed) and its slope D'(T), smooth, never periodic ----
float WindF(float t) {
    return Noise(float2(t * 0.15, 5.3)) / 0.15;
}

void Wind() {
    float base = Params[2].z;
    float a = 0.10 * Params[2].w;
    Drift = base * T + a * WindF(T);
    float d = (WindF(T + 0.05) - WindF(T - 0.05)) / 0.1;
    Slope = base + a * d;
    // A gust in time: stronger wind, more rain.
    GustT = saturate(0.5 + 0.45 * d + 0.5 * (Noise(float2(T * 0.11, 2.7)) - 0.5)) * Params[2].w;
}

// ---- lightning ----
// A strike's flash `dt` seconds after it: a sharp peak, a second flicker, a slow tail.
float StrikeFlash(float dt) {
    return dt >= 0 ? (exp(-dt * 9) + 0.75 * exp(-abs(dt - 0.11) * 28) + 0.12 * exp(-dt * 2.2)) : 0;
}

// One strike of the schedule (`r` its row, `shape` its seed): its flash, sometimes a weaker re-flash after it; the
// strongest sets the side the light comes from and the bolt.
void StrikeOf(float4 r, float shape, inout float best) {
    if (r.y <= 0 || r.x < 0) {
        return;
    }
    float2 id = float2(shape * 97.3, 41.7);
    float f = r.y * StrikeFlash(r.x);
    float again = 0.3 + 1.2 * Hash(id + 8.9);
    f += step(Hash(id + 6.7), 0.4) * r.y * 0.7 * StrikeFlash(r.x - again);
    Flash += f;
    if (f > best) {
        best = f;
        float side = r.z < 0.5 ? -1 : 1;
        FlashDir = normalize(float3(0.25 + 0.4 * Hash(id + 3.7), side, 0.45 + 0.5 * Hash(id + 5.3)));
        BoltAge = r.w > 0.5 ? r.x : 99;
        BoltSeed = shape * 100;
        BoltSide = side;
        // the left or the right third of the sky
        BoltX = side < 0 ? 0.12 + 0.52 * r.z : 0.62 + 0.52 * (r.z - 0.5);
    }
}

void Lightning() {
    Flash = 0;
    FlashDir = normalize(float3(0.4, 1, 0.7));
    BoltAge = 99;
    BoltSide = 1;
    BoltX = 0.5;
    BoltSeed = 0;
    if (Thunder <= 0) {
        return;
    }
    float best = 0;
    StrikeOf(Params[5], Params[3].y, best);
    StrikeOf(Params[6], Params[3].z, best);
    Flash *= Params[3].x;
}

// The time of day under the rain (Params[0].z): its tints and glow; all 1 and none without one.
void TimeOfDay() {
    float tc = Params[0].z;
    AtDusk = step(1.5, tc) * step(tc, 2.5);
    AtNight = step(2.5, tc);
    SkyTint = lerp(lerp(1, DUSK_SKY, AtDusk), lerp(NIGHT_SKY, NIGHT_STORM, Thunder), AtNight);
    DropTint = lerp(lerp(1, DUSK_DROP, AtDusk), NIGHT_DROP, AtNight);
    Glow = step(0.5, tc) * (1 - Thunder) * lerp(lerp(DAY_GLOW, DUSK_GLOW, AtDusk), NIGHT_GLOW, AtNight);
}

void Begin(float thunder) {
    Indoor = saturate(Params[4].x);
    Thunder = thunder;
    TimeOfDay();
    // (the seed moves the rain's and the clouds' patterns: two matches do not share one)
    T = Time + Params[7].y * 500;
    Wind();
    Lightning();
}

// The pass's colour faded in from the scene's.
float4 Faded(float2 uv, float3 col) {
    return float4(lerp(SceneColor(uv), col, saturate(Params[7].x)), 1);
}

// ---- impacts on up-facing surfaces: a layer of cells in world XY; each fires at hashed moments at a hashed place ----
// Returns the impact's centre (xy), its size and whether it is alive (w); its phase 0..1 in `ph`.
float4 Impact(float2 p, float cs, float seed, out float ph) {
    float2 cell = floor(p / cs + seed);
    float rate = lerp(0.35, 1.1, Hash(cell + seed * 3.1)) * lerp(1.0, 1.6, Thunder);
    float tt = T * rate + Hash(cell + 7.7 + seed);
    float key = floor(tt);
    ph = frac(tt);
    float2 id = cell * 1.31 + float2(key * 7.13, key * 0.173 + seed);
    float alive = step(Hash(id), lerp(0.45, 0.6, Thunder));
    float2 c = (cell - seed + 0.3 + 0.4 * Hash2(id + 3.3)) * cs;
    float size = lerp(0.6, 1.0, Hash(id + 5.9));
    return float4(c, size, alive);
}

// Rings (0..1) at p; grad is their slope (for the reflection's wobble).
float Ripples(float2 p, out float2 grad) {
    float ring = 0;
    grad = 0;
    [loop] for (int l = 0; l < 2; l++) {
        float cs = l == 0 ? 104 : 47;
        float ph;
        float4 c = Impact(p, cs, l * 0.37 + 0.11, ph);
        if (c.w > 0) {
            float2 dv = p - c.xy;
            float d = length(dv);
            float R = ph * cs * 0.27 * c.z;
            float w = 0.9 + 1.5 * ph;
            float r = saturate(1 - abs(d - R) / w) * (1 - ph) * (1 - ph);
            // a fainter second ring inside the first
            float R2 = R * 0.55;
            r += 0.5 * saturate(1 - abs(d - R2) / w) * (1 - ph) * (1 - ph) * step(0.15, ph);
            ring += r * c.z;
            grad += dv / max(d, 0.01) * r;
        }
    }
    return ring;
}

// ---- cover: what the rain does not fall through ----
// Whether the scene at pixel q is a fighter's (its custom depth is the scene's there).
bool FighterAt(float2 q) {
    float sz = SceneDepthTex.Load(int3(q, 0));
    float cz = CustomDepthTex.Load(int3(q, 0));
    return cz > 0 && cz >= sz * 0.9999;
}

// Whether the scene at pixel q is the stage's own scenery (nearer than its plane, no fighter); its place in W.
bool StageAt(float2 q, out float3 W) {
    float z = SceneDepthTex.Load(int3(q, 0));
    float4 w = mul(float4(q.x * Screen.z * 2 - 1, 1 - q.y * Screen.w * 2, max(z, 1e-7), 1), ClipToWorld);
    W = w.xyz / w.w + CameraOrigin.xyz;
    if (z <= 0 || W.x <= STAGE_PLANE) {
        return false;
    }
    float cz = CustomDepthTex.Load(int3(q, 0));
    return !(cz > 0 && cz >= z * 0.9999);
}

// The view's direction through uv (translated world), whatever the depth there.
float3 RayDir(float2 uv) {
    float4 w = mul(float4(uv.x * 2 - 1, 1 - uv.y * 2, 0.5, 1), ClipToWorld);
    return normalize(w.xyz / w.w);
}

// The top (UE Z, cm) of the cover over pixel px: the highest of the stage's scenery seen up the picture along the
// drops' slant (a platform over it, the floor over the void below); -1e9 none. 1e9 where px itself shows a side or
// an underside of the stage's scenery (the floor's front, a platform's edge): no drop passes in front of those.
float Shelter(float2 px) {
    float3 W;
    if (StageAt(px, W) && SceneNormal(px).z < 0.6) {
        return 1e9;
    }
    // the slant on the picture at the stage's plane: a drop came from -Slope across for each cm it fell
    float3 dn = RayDir(px * Screen.zw);
    float3 A = dn * ((STAGE_PLANE - CameraOrigin.x) / min(dn.x, -1e-4));
    float2 up = (ScreenUV(A + float3(0, -Slope * 100, 100)) - ScreenUV(A)) * Screen.xy;
    float2 stepPx = up / max(length(up), 1e-3) * SHELTER_STEP * Screen.y / 1080;
    float top = -1e9;
    [loop] for (int j = 1; j <= SHELTER_STEPS; j++) {
        float2 q = px + stepPx * j;
        if (q.y < 0 || q.x < 0 || q.x >= Screen.x) {
            break;
        }
        if (StageAt(q, W)) {
            top = max(top, W.z);
        }
    }
    return top;
}

// ---- puddles ----
// What a pool at Pt (translated world) mirrors along r: the first of the scene the ray passes behind, marched in
// growing steps (the fighters and the scenery standing on the ground, the backdrop), the sky where it finds none.
float3 PoolMirror(float3 Pt, float3 r, float3 skyc) {
    float3 ahead = RayDir(float2(0.5, 0.5));
    [loop] for (int j = 1; j <= 8; j++) {
        float3 X = Pt + r * (50.0 * j * j);
        float2 ruv = ScreenUV(X);
        if (any(ruv < 0.001) || any(ruv > 0.999)) {
            break;
        }
        if (SceneDepth(ruv * Screen.xy) < dot(X, ahead) - 20) {
            // (soft: a small cross of samples, the water's surface is never a clean mirror)
            float2 o = float2(6, 10) * Screen.zw;
            float3 c = SceneColor(ruv) * 2 + SceneColor(ruv + float2(o.x, 0)) + SceneColor(ruv - float2(o.x, 0));
            c += SceneColor(ruv + float2(0, o.y)) + SceneColor(ruv - float2(0, o.y));
            return c / 6;
        }
    }
    return skyc;
}

// ---- the sky pass ----
// The sky's colour at uv: overcast grey or rolling storm cloud, structure of the sky kept a little; its cloud's noise
// (0..1) in `cloud`.
float3 SkyColor(float2 uv, out float cloud) {
    float2 cu = float2(uv.x * 2.4 + T * lerp(0.010, 0.022, Thunder), uv.y * 4.5);
    cloud = Fbm(cu, 4);
    float3 skyc;
    if (Thunder > 0) {
        float c2 = Fbm(float2(uv.x * 5.5 - T * 0.035, uv.y * 7 + T * 0.01), 3);
        float billow = saturate(cloud * 1.3 + c2 * 0.6 - 0.5);
        skyc = STORMSKY * lerp(0.5, 1.9, billow) * lerp(1.0, 0.6, 1 - smoothstep(0.0, 0.6, uv.y)) * SkyTint;
        // the flash lights the clouds' undersides, brightest on its side
        float sideUV = BoltSide > 0 ? 1 - uv.x : uv.x;
        skyc += float3(0.45, 0.5, 0.68) * Flash * (0.3 + 0.7 * billow) * lerp(1.0, 0.35, sideUV);
    } else {
        skyc = OVERCAST * lerp(0.78, 1.12, cloud) * lerp(0.9, 1.05, uv.y) * SkyTint;
    }
    return skyc;
}

float SkyAmount(float dist) {
    return saturate((dist - 15000) / 5000);
}

float3 SkyPass(ScreenIn i) {
    float3 seen = SceneColor(i.uv);
    float3 col = seen;
    float3 C = CameraOrigin.xyz;
    float3 P = SceneWorld(i.pos.xy, i.uv);
    float3 d = P - C;
    float dist = length(d);
    float3 dn = d / max(dist, 1e-3);
    float3 n = SceneNormal(i.pos.xy);
    float far = SkyAmount(dist);
    float dark = Params[2].x;

    // Grade: a cool split tone (shade a blue teal, light kept near white; warm at sunset), a little of the colour
    // drained, dimmer by the darkness; at night, where the night's look already darkened and drained the scene, much
    // less. The fighters keep their colour and most of their light: they stand out of the grey, wet, a rim of the
    // sky's light on their edges.
    float lum = dot(col, float3(0.3, 0.59, 0.11));
    float hiL = smoothstep(0.02, 0.5, lum);
    float3 shade = lerp(float3(0.82, 0.95, 1.08), float3(1.02, 0.9, 0.9), AtDusk);
    float3 light = lerp(float3(0.98, 1.0, 1.02), float3(1.06, 0.98, 0.9), AtDusk);
    float3 cool = lerp(shade, light, hiL);
    float fighter = FighterAt(i.pos.xy) ? 1 : 0;
    float drain = lerp(0.12, 0.24, dark) * lerp(1, 0.6, AtNight) * lerp(1, 0.1, fighter);
    col = lerp(col * cool, lum * cool, drain);
    col *= lerp(1, lerp(0.9, 0.55, dark), lerp(1, 0.35, AtNight) * lerp(1, 0.4, fighter));
    if (fighter > 0 && dot(n, n) > 0.5) {
        float rimW = pow(1 - saturate(-dot(n, dn)), 3);
        float3 rimC = lerp(float3(0.5, 0.62, 0.8), float3(0.85, 0.62, 0.5), AtDusk) * lerp(1, 0.45, AtNight);
        col += rimC * rimW * lerp(0.5, 0.32, dark) * (1 + 2 * Flash);
    }

    // The sky (`SkyColor`), made only where the pixel uses it: the far scene, a wet floor's sheen, no scene.
    // (the scene's own light and shade kept under the tint: far stages read through it, painted clouds stay)
    float skyMix = saturate(far * Params[2].y) * lerp(1.0, 0.4, Indoor);
    float cloud = 0;
    float3 skyc = 0;
    bool sky = skyMix > 0 || dist >= 1e8;
    if (sky) {
        skyc = SkyColor(i.uv, cloud);
        col = lerp(col, skyc * lerp(0.55, 1.6, saturate(lum * 2.2)), skyMix);
    }
    // The time's sun or moon, a soft blur through Rain's cloud.
    if (any(Glow > 0)) {
        float2 gd = (i.uv - Params[7].zw) * float2(Screen.x * Screen.w, 1);
        float g2 = dot(gd, gd);
        col += Glow * (exp(-g2 * 70) + 0.35 * exp(-g2 * 9)) * skyMix * (1 - Indoor) * (0.8 + 0.2 * cloud);
    }

    if (dist < 1e8) {
        // Wet up-facing flat surfaces (not round tops: neighbours' normals must agree).
        float wetAmt = Params[1].z * (1 - Indoor);
        if (n.z > 0.72 && wetAmt > 0 && !FighterAt(i.pos.xy)) {
            float3 nl = SceneNormal(i.pos.xy + float2(-4, 0));
            float3 nr = SceneNormal(i.pos.xy + float2(4, 0));
            float3 nu = SceneNormal(i.pos.xy + float2(0, -4));
            float flat = saturate((min(min(nl.z, nr.z), nu.z) - 0.72) * 6) * saturate((dot(nl, nr) - 0.985) * 70);
            if (flat > 0) {
                if (!sky) {
                    skyc = SkyColor(i.uv, cloud);
                }
                // damp patches: some places glossier than others
                float puddle = smoothstep(0.38, 0.72, Fbm(P.xy * float2(0.011, 0.0035) + 3.1, 3));
                // Puddles: a few pools where the water stands, ragged (a warped noise, moved by the weather's seed),
                // longer across the stage than deep into it.
                float2 pp = P.xy * float2(0.0058, 0.0019) + Params[7].y * 41.3;
                float2 warp = float2(Noise(pp * 2.7 + 1.7), Noise(pp * 2.7 + 8.1)) - 0.5;
                float pool = smoothstep(POOL_LEVEL, POOL_LEVEL + 0.09, Fbm(pp + warp * 0.7, 3)) * flat;
                float wet = wetAmt * flat * lerp(0.55, 1.0, puddle);
                float2 g;
                float ring = Ripples(P.xy, g);
                // (none under a platform or anything else of the stage over the place)
                if (ring > 0.001 && Shelter(i.pos.xy) > P.z + 10) {
                    ring = 0;
                    g = 0;
                }
                ring *= lerp(0.7, 1.6, pool);
                float3 nw = normalize(float3(g * lerp(0.35, 0.6, pool), 1));
                float3 r = reflect(dn, nw);
                float3 Pt = P - C;
                float3 acc = 0;
                float wsum = 0;
                [loop] for (int j = 0; j < 3; j++) {
                    float t = j == 0 ? 45 : (j == 1 ? 130 : 280);
                    float2 ruv = ScreenUV(Pt + r * t);
                    if (all(ruv > 0.001) && all(ruv < 0.999)) {
                        float wj = 1.0 / (1 + j);
                        acc += SceneColor(ruv) * wj;
                        wsum += wj;
                    }
                }
                float3 refl = wsum > 0 ? acc / wsum : skyc;
                float graze = pow(1 - saturate(-dot(dn, nw)), 5);
                float fres = 0.05 + 0.4 * graze;
                float wl = dot(col, float3(0.3, 0.59, 0.11));
                float3 wetc = lerp(wl.xxx, col, 1.3) * lerp(0.52, 0.3, puddle);
                float streak = 0.6 + 0.8 * Noise(float2(P.y * 0.02, P.x * 0.004 + 1.7));
                float3 sheen = (refl * 0.55 + skyc * 0.9) * lerp(0.12, 0.85, puddle) * streak;
                wetc += sheen * fres;
                // a pool is mostly the mirror (more so the flatter it is seen) over the dark ground under the water:
                // its own colour, not a share of the lit ground's (a bright floor would stay bright)
                float mirror = POOL_MIRROR + (1 - POOL_MIRROR) * 0.6 * graze;
                float3 poolc = wetc * POOL_DARK * (1 - mirror);
                if (pool > 0.01) {
                    poolc += (PoolMirror(Pt, r, skyc) * 0.6 + skyc * 0.3) * mirror;
                }
                wetc = lerp(wetc, poolc, pool * POOL_SHARE);
                col = lerp(col, wetc, saturate(lerp(wet, wetAmt * 1.1, pool)));
                // rings brighten a touch (they catch the sky)
                float3 ringc = lerp(OVERCAST * 0.9, float3(0.25, 0.28, 0.33), Thunder) * DropTint * (1 + 1.5 * Flash);
                col += ringc * saturate(ring) * 0.45 * Params[1].w * flat;
            }
        }

        // Lightning indoors: the far surfaces beyond the room (seen through its openings) flash, the room gets a soft
        // cool fill from them.
        if (Flash > 0.002 && Indoor > 0) {
            float beyond = saturate((dist + C.x / min(dn.x, -1e-4) - 800) / 3000);
            col += seen * Flash * lerp(0.15, 0.7, beyond) + float3(0.08, 0.10, 0.14) * Flash * (0.15 + 0.5 * beyond);
        } else if (Flash > 0.002 && dot(n, n) > 0.5) {
            // Lightning: a side light with a rim on everything facing it.
            float lit = saturate(dot(n, FlashDir));
            float rim = pow(1 - saturate(-dot(n, dn)), 2.5) * lit;
            col += seen * Flash * (0.08 + 0.45 * lit);
            col += float3(0.55, 0.62, 0.85) * Flash * rim * 0.18;
        } else if (Flash > 0.002) {
            col *= 1 + 0.3 * Flash;
        }

        // Mist: low (below the mist top, thicker further down) and far (beyond the fighters).
        float back = -C.x / min(dn.x, -1e-4);
        float low = saturate((Params[1].x - P.z) / 1100);
        float drift = 0.55 + 0.75 * Noise(float2(P.y * 0.0012 + T * 0.05, P.z * 0.004 - T * 0.02));
        float farm = saturate((dist - back - 2500) / 16000);
        float mist = saturate(Params[1].y * (low * low * 0.8 * drift + farm * farm * 0.7 * drift));
        // near the fighters' plane the mist stays thin: they must read
        mist *= lerp(0.35, 1.0, saturate((dist - back + 300) / 2500) * 0.6 + low * 0.4);
        float3 mistc = lerp(OVERCAST * 0.95, STORMSKY * 2.2, Thunder) * SkyTint * (1 + lerp(0.5, 0.2, Indoor) * Flash);
        col = lerp(col, mistc, mist);
    } else {
        col = lerp(col, skyc, 0.9);
    }

    // The far bolt (Thunder, outdoors): a jagged line from the top down into the sky, its branch, a glow; for a few
    // frames. It stands far behind the stage, so whatever the scene draws nearer covers it.
    if (BoltAge < 0.4 && dist > Params[3].w && Indoor <= 0) {
        float yEnd = 0.16 + 0.2 * frac(BoltSeed * 0.71);
        float y = i.uv.y;
        if (y < yEnd + 0.01) {
            float aspect = Screen.x * Screen.w;
            float sx = BoltX;
            float xb = sx + 0.07 * (Fbm(float2(y * 5, BoltSeed), 3) - 0.5) + 0.012 * (Noise(float2(y * 60, BoltSeed + 3)) - 0.5);
            float dx = abs(i.uv.x - xb) * aspect;
            float yb = yEnd * (0.35 + 0.3 * frac(BoltSeed * 1.3));
            float bdir = frac(BoltSeed * 2.9) < 0.5 ? -1 : 1;
            float xbr = xb + bdir * max(y - yb, 0) * 0.45 + 0.01 * (Noise(float2(y * 70, BoltSeed + 9)) - 0.5);
            float dbr = y > yb && y < yb + (yEnd - yb) * 0.6 ? abs(i.uv.x - xbr) * aspect : 9;
            float flick = BoltAge < 0.07 ? 1 : (BoltAge < 0.14 ? 0.35 : (BoltAge < 0.22 ? 0.9 : saturate(1 - (BoltAge - 0.22) * 6)));
            float fadeEnd = smoothstep(yEnd + 0.01, yEnd - 0.04, y);
            float core = saturate(1 - dx / 0.0011) + 0.6 * saturate(1 - dbr / 0.0008);
            float glow = exp(-dx * 160) * 0.5 + exp(-dbr * 220) * 0.25;
            col += float3(0.75, 0.8, 1.0) * (core * 3.0 + glow * 1.5) * flick * fadeEnd * Params[3].x;
        }
    }
    return col;
}

// ---- the rain pass ----
// Pixels per cm along the view at view distance s (vertical).
float PixelsPerCm(float3 dn, float s) {
    float2 a = ScreenUV(dn * s);
    float2 b = ScreenUV(dn * s - float3(0, 0, 10));
    return abs(b.y - a.y) * Screen.y / 10;
}

// Splashes: find the up-facing surface just below this pixel (two looks down), then draw the drops an impact of the
// same cells the rings use throws up, on the vertical plane through its centre: short soft streaks along their flight,
// faint, never a hard dot.
float Crowns(float2 px, float3 C, float3 dn, float dist) {
    float back = -C.x / min(dn.x, -1e-4);
    float ppc = PixelsPerCm(dn, min(dist, back));
    float best = 0;
    [loop] for (int j = 0; j < 2; j++) {
        float2 q = px + float2(0, (j == 0 ? 9 : 24) * ppc);
        if (q.y >= Screen.y) {
            break;
        }
        float3 n2 = SceneNormal(q);
        if (n2.z < 0.75) {
            continue;
        }
        float3 P2 = SceneWorld(q, q * Screen.zw);
        if (length(P2 - C) > dist + 40) {
            continue;
        }
        float ph;
        float4 c = Impact(P2.xy, 74, 0.11, ph);
        if (c.w <= 0 || ph > 0.22 || Hash(c.xy * 0.71 + 2.9) > lerp(0.3, 0.45, Thunder)) {
            break;
        }
        float s = (c.x - C.x) / min(dn.x, -1e-4);
        if (s <= 0 || s > dist + 4) {
            break;
        }
        float3 Q = C + dn * s;
        float h = Q.z - P2.z;
        float dy = Q.y - c.y;
        float pc = ph / 0.22;
        float size = c.z * lerp(1.0, 1.35, Thunder);
        // (a drop's width: at least about a pixel wide, soft)
        float wide = max(1.2 / max(ppc, 1e-3), 0.8) * lerp(0.9, 1.1, size);
        float crown = 0;
        [loop] for (int m = 0; m < 4; m++) {
            float jr = Hash(c.xy * 0.13 + m * 1.7);
            float vx = (m - 1.5) * (10 + 10 * jr) * size;
            float vz = (24 + 24 * Hash(c.xy * 0.29 + m * 3.1)) * size;
            float2 at = float2(vx * pc, vz * pc - 55 * size * pc * pc);
            // the flight's direction now: the drop is drawn as a short streak along it
            float2 vel = float2(vx, vz - 110 * size * pc);
            float2 dir = vel / max(length(vel), 1e-3);
            float2 rel = float2(dy, h) - at;
            float along = dot(rel, dir);
            float across = abs(rel.x * dir.y - rel.y * dir.x);
            float len = 2 + 5 * size;
            float on = saturate(1 - across / wide) * saturate(1 - abs(along + len * 0.5) / (len * 0.5));
            crown += on * (1 - pc) * lerp(0.6, 1.0, jr);
        }
        // the low sheet of the splash at the start
        float sheet = saturate(1 - abs(dy) / (3 + 14 * pc * size)) * saturate(1 - h / max(4 * size * (1 - pc), 1)) * step(-1, h) * (1 - pc);
        best = max(best, crown + sheet * 0.5);
        // (no drop lands under a platform or anything else of the stage over the place)
        if (best > 0.001 && Shelter(q) > P2.z + 10) {
            best = 0;
        }
        break;
    }
    return best;
}

float3 RainPass(ScreenIn i) {
    float3 col = SceneColor(i.uv);
    float3 C = CameraOrigin.xyz;
    float3 P = SceneWorld(i.pos.xy, i.uv);
    float3 d = P - C;
    float dist = length(d);
    float3 dn = d / max(dist, 1e-3);
    float3 tint = lerp(float3(0.62, 0.67, 0.73), float3(0.5, 0.57, 0.66), Thunder) * DropTint * (1 + 0.8 * Flash);
    // Indoors the rain shows only through the openings (the scene far beyond them), by its own strength.
    float amount = Params[0].x * (Indoor > 0 ? Params[4].w * step(Params[4].z, dist) : 1);
    if (amount > 0) {
        float rain = 0;
        // (the cover over this pixel, looked for the first time a near drop needs it)
        float cover = 0;
        bool covered = false;
        int sheets = Thunder > 0 ? 13 : 11;
        float slope0 = Params[2].z;
        [loop] for (int k = 0; k < sheets; k++) {
            float x = lerp(Params[0].w, Params[4].y, Indoor) - (k == 0 ? 0 : k * lerp(330, 520, Indoor) + 140 * Hash(float2(k, 1.7)));
            float s = (x - C.x) / dn.x;
            if (dn.x >= 0 || s <= 0 || s >= dist) {
                continue;
            }
            float3 Q = C + dn * s;
            float px = s * 0.00055;
            float speed = lerp(1500, 1900, Thunder) + 250 * Hash(float2(k, 4.2));
            float cw = lerp(34, 58, Thunder) + 3 * k;
            float ch = lerp(440, 320, Thunder);
            float v = Q.z + T * speed + 911 * k;
            float u = Q.y - Drift * speed + slope0 * v + 37 * k;
            float2 cell = float2(floor(u / cw), floor(v / ch));
            float pick = Hash(cell + 0.37 * k);
            // (no drop past the densest the band can make: its noise skipped)
            if (pick >= Params[0].y * (Thunder > 0 ? 1.3 : 1.0)) {
                continue;
            }
            // the density: steady for Rain; for Thunder gusts in time and bands sweeping across
            float band = Noise(float2(T * 0.21 - Q.y * 0.00035, 9.1 + k * 0.01));
            float thr = Params[0].y * lerp(1.0, lerp(0.55, 1.3, saturate(GustT * 0.6 + band * 0.7)), Thunder);
            if (pick < thr) {
                float u0 = (cell.x + 0.32 + 0.36 * Hash(cell + 5.1)) * cw;
                float v0 = (cell.y + 0.8 * Hash(cell + 9.3)) * ch;
                float len = lerp(70, 110, Thunder) + lerp(70, 90, Thunder) * Hash(cell + 2.2);
                float dv = v - v0;
                float across = abs(u - u0 + (Slope - slope0) * dv) / max(px * 1.2, 0.8);
                float streak = saturate(1 - across) * smoothstep(0, len * 0.25, dv) * smoothstep(len, len * 0.4, dv);
                // A near drop ends on what lies over it: the floor's edge, a platform.
                if (streak > 0 && x > STAGE_PLANE - SHELTER_REACH) {
                    if (!covered) {
                        cover = Shelter(i.pos.xy);
                        covered = true;
                    }
                    streak *= saturate((Q.z - cover) / 6);
                }
                float fade = saturate((thr - pick) / 0.03);
                rain += streak * fade * lerp(1.0, 0.55, k / (float)sheets);
            }
        }
        col += tint * rain * lerp(0.4, 0.5, Thunder) * amount;
    }

    // Far rain haze: faint fine streaks in the distance (outdoors).
    float far = SkyAmount(dist) * (1 - Indoor);
    if (far > 0) {
        float2 hp = float2(i.pos.x * 0.45 + i.pos.y * Slope * 0.45, i.pos.y * 0.01 - T * 9);
        float hz = saturate((Noise(hp) - 0.62) * 3) * Noise(float2(i.pos.x * 0.01, T * 0.3));
        col += tint * hz * far * 0.10 * Params[0].x;
    }

    if (Indoor <= 0 && Params[1].w > 0) {
        float crown = Crowns(i.pos.xy, C, dn, dist);
        float3 drop = lerp(float3(0.62, 0.66, 0.7), float3(0.42, 0.47, 0.53), Thunder) * DropTint * (1 + 1.2 * Flash);
        col += drop * saturate(crown) * 0.3 * Params[1].w;
    }
    return col;
}

float4 RainSky(ScreenIn i) : SV_Target {
    Begin(0);
    return Faded(i.uv, SkyPass(i));
}

float4 RainFall(ScreenIn i) : SV_Target {
    Begin(0);
    return Faded(i.uv, RainPass(i));
}

float4 ThunderSky(ScreenIn i) : SV_Target {
    Begin(1);
    return Faded(i.uv, SkyPass(i));
}

float4 ThunderRain(ScreenIn i) : SV_Target {
    Begin(1);
    return Faded(i.uv, RainPass(i));
}
