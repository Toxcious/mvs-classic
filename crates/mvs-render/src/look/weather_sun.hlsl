// (the port's own) Sunny, Sunset and Night, the weathers of the sun and the moon: one screen pass each (`Sunny`,
// `Sunset`, `Night`) grading the scene, painting the sky where it shows and adding the air's light and specks.
// Sunny / Sunset Params[0]: the sun's place on the screen (uv; the camera never turns, so a fixed place is a fixed
// way), its size, its strength. Sunny Params[1]: time offset (s), cloud shadow, mote amount, heat shimmer;
// Params[2]: shafts, flare, warm grade, saturation. Sunset Params[1]: time offset (s), embers, haze, shafts;
// Params[2]: grade, side light, sky gradient, saturation. Both Params[3]: the stage's sky depth (cm; 1e9 none), the
// beams where no sky shows (0..1), the indoor flag, the indoor light's place across the top (uv x).
// Night Params[0]: the moon's place, size, strength; Params[1]: time offset (s), fireflies, stars, shooting-star
// chance per 7 s; Params[2]: the world's brightness kept, the fighters' plane's, rim, the plane's half-width (cm,
// UE X); Params[3]: sky depth, the far world's darkening, the indoor flag, the lit floor's height (cm, UE Z).
// Sunny / Sunset Params[4]: a day sky over a night stage's sky (0..1), the lift of its world (1 none), the indoor
// light's height above the picture's top (uv y, negative), how much of a painted backdrop in the sky (a
// stage's own figures, such as the faces over m009) the sky keeps (0..1); Night's Params[4].w the same.
// Params[7]: the frame's fade (0 the scene alone .. 1 whole), the seed (0..1).

#define T (Time + Params[1].x)
// Indoors: no sky anywhere (no disc, moon, stars or sky grade on walls and ceilings); the light and mood change.
#define INDOOR (Params[3].z > 0.5)
#define FADE (Params[7].x)
#define SEED (Params[7].y)

static const float3 SUNNY_COL = float3(1.0, 0.82, 0.55);
static const float3 SUNSET_COL = float3(1.0, 0.55, 0.25);
static const float3 SHADOW_TINT = float3(0.62, 0.46, 0.9);
static const float3 LIGHT_TINT = float3(1.55, 0.88, 0.5);
static const float3 MOON_COL = float3(0.75, 0.85, 1.0);
static const float3 LUM = float3(0.3, 0.59, 0.11);

float Aspect() {
    return Screen.x / Screen.y;
}

// Sky: nothing in the G-buffer and past the stage's sky depth (Params[3].x: a painted backdrop is unlit and far too,
// so each stage says where its sky starts; 1e9 = none). The raw texture is read: SceneNormal makes an unwritten
// texel (-1, -1, -1), not 0.
float SkyAt(float2 uv) {
    int2 px = clamp(int2(uv * Screen.xy), int2(0, 0), int2(Screen.xy) - 1);
    float3 raw = SceneNormalTex.Load(int3(px, 0)).rgb;
    return (!INDOOR && dot(raw, raw) < 1e-4 && SceneDepth(px) > Params[3].x) ? 1 : 0;
}

// The unit view ray (translated world) through uv.
float3 ViewRay(float2 uv) {
    float4 w = mul(float4(uv.x * 2 - 1, 1 - uv.y * 2, 0.5, 1), ClipToWorld);
    return normalize(w.xyz / w.w);
}

// Where the light comes from on the screen: the sun outdoors; indoors a source above the picture's top (Params[3].w
// across, Params[4].z up, both by the seed), as through a high opening, so its beams show no starburst middle.
float2 LightUV() {
    return INDOOR ? float2(Params[3].w, Params[4].z) : Params[0].xy;
}

// How much sky the picture shows (0 indoors): a few hashed spots over its top third.
float SkyShare() {
    float s = 0;
    [loop] for (int k = 0; k < 10; k++) {
        float2 p = float2(Hash(float2(k, 3.1)), Hash(float2(k, 7.7)) * 0.3);
        s += SkyAt(p);
    }
    return saturate(s / 2.5);
}

static const float TAU = 6.2831853;

// The beams' strength over the angle around the light, without the sky mask (set by `Shafts`).
static float Beams;

// Four values in 0..1 out of one hash, each its own (the hash's lower digits pulled apart): cheaper than four hashes
// where a pixel needs many per slot.
float4 Hash4(float2 p) {
    return frac(Hash(p) * float4(1, 97.31, 3917.7, 271.13) + float4(0, 0.31, 0.57, 0.83));
}

// A slow swell in 0..1 at the clock `t` (its own rate already in it) with its own phases `ph`: two waves whose rates do
// not divide, so it never comes back the same.
float Breathe(float t, float2 ph) {
    return 0.5 + 0.3 * sin(t + ph.x * TAU) + 0.2 * sin(t * 1.618 + ph.y * TAU);
}

// A ring of soft beams around a light, `n` slots over the turn: each slot holds a beam or none, at its own angle in
// the slot, of its own width and strength, coming and going at its own slow rate, so no two neighbours match and no
// spacing repeats. `q`: the pixel's angle in slots (0..n), `salt`: the ring's own hashes.
float BeamRing(float q, float n, float salt) {
    float i0 = floor(q);
    float sum = 0;
    [unroll] for (int k = -1; k <= 1; k++) {
        float i = i0 + k;
        float2 h = float2(fmod(i + n, n), salt);
        float4 a = Hash4(h);
        float4 b = Hash4(h + 7.7);
        float at = i + 0.5 + (a.x - 0.5) * 0.8;
        float w = 0.1 + 0.45 * a.y;
        float life = Breathe(T * (0.08 + 0.2 * a.z), b.xy);
        float s = smoothstep(0.3, 0.8, life) * (0.25 + 0.75 * a.w) * step(0.22, b.z);
        float x = (q - at) / w;
        sum += exp(-x * x) * s;
    }
    return sum;
}

// God rays: a march from the pixel toward the light's place through the sky mask, so the shafts are what the
// scenery leaves of the light. `march`: the reach (screen heights), steps and decay; `beam`: the base and gain of the
// beam ring's play on them, and the falloff with distance; `ring`: the beam ring's slots and the dust's drift.
float Shafts(float2 uv, float2 light, float2 px, float3 march, float3 beam, float2 ring) {
    float2 delta = light - uv;
    float len = length(delta * float2(Aspect(), 1));
    float2 stp = delta * min(1, march.x / max(len, 1e-3)) / march.y;
    float2 p = uv + stp * Hash(px);
    float sum = 0, wsum = 1e-3, w = 1;
    int steps = !INDOOR && Params[3].x < 1e8 ? (int)march.y : 0;
    [loop] for (int k = 0; k < steps; k++) {
        sum += SkyAt(p) * w;
        wsum += w;
        w *= march.z;
        p += stp;
    }
    float s = sum / wsum;
    s = s * s * (3 - 2 * s);
    // (the beams' play: the ring, and dust drifting along them that thins and thickens each beam over its length)
    float q = (atan2(delta.y, delta.x * Aspect()) / TAU + 0.5) * ring.x;
    float dust = Noise(float2(len * 11 - T * ring.y, q * 0.73 + SEED * 41.3));
    float b = beam.x + beam.y * BeamRing(q, ring.x, 5.17 + SEED * 61.7) * (0.55 + 0.9 * dust);
    // (a soft fall with distance: a long tail, not an edge)
    float fall = exp(-len * beam.z) / (1 + len * len * beam.z);
    Beams = b * fall * smoothstep(0.06, 0.4, len);
    // (none over the light's own disc, where every beam meets)
    return s * b * fall * smoothstep(0.02, 0.12, len);
}

// How much of the light's disc is seen (0..1): its middle and two rings of spots around it, `r` and half that across.
float Seen(float2 light, float r) {
    float vis = SkyAt(light);
    [loop] for (int k = 0; k < 8; k++) {
        float a = k * 0.7854 + 0.3;
        vis += SkyAt(light + float2(cos(a), sin(a)) * r * ((k & 1) ? 0.5 : 1) * float2(1 / Aspect(), 1));
    }
    return vis / 9;
}

// A sun on the sky `sky` (`sd` the pixel's distance from its middle, aspect-corrected): a disc of radius `r` whose
// `core` grades to a coloured `rim` at a soft, darkened limb, then a halo of the rim's colour and wide veils of `col`,
// each warmer and deeper than the one inside it. `look`: the core's brightness over the rim's, the veils' strength.
// The disc stands in for the sky behind it rather than adding to it, its rim kept near 2 and saturated, the core a
// few times that: in the tonemapper's slope, not its shoulder, so the limb's grade and the warm rim still read after
// the curve.
float3 SunDisc(float3 sky, float sd, float r, float3 core, float3 rim, float3 col, float2 look) {
    float x = sd / r;
    float mu = sqrt(saturate(1 - x * x));
    float3 deep = col * col;
    float3 face = lerp(rim, core, pow(mu, 0.8)) * (1 + look.x * pow(mu, 1.3));
    float inside = smoothstep(1.0, 0.9, x);
    float3 c = lerp(sky, face, inside);
    // (the halo hugs the limb, well under it, so the disc keeps its edge; the veils start at the limb and run wide
    // and low rather than piling up against it)
    float o = max(x - 1, 0);
    float beyond = max(sd - r, 0);
    float3 v = rim * 0.3 * exp(-o * 2.0);
    v += col * 0.4 * exp(-beyond * 9) * look.y;
    v += lerp(col, deep, 0.5) * 0.38 * exp(-beyond * 2.8) * look.y;
    v += deep * 0.2 / (1 + beyond * beyond * 7) * look.y;
    c += v * (1 - inside);
    return c;
}

// A lens's glare about a bright light: a ring of `n` slots of thin streaks, each slot a streak or none at its own
// angle, its own length (up to `reach`, screen heights), width (about `width`) and strength, each breathing at its own
// slow rate. `dist`, `a01`: the pixel's distance from the light (aspect-corrected) and its angle in turns (0..1);
// `salt` the ring's own hashes.
float Streaks(float dist, float a01, float n, float reach, float width, float salt) {
    float q = a01 * n;
    float i0 = floor(q);
    float sum = 0;
    [unroll] for (int k = -1; k <= 1; k++) {
        float i = i0 + k;
        float2 h = float2(fmod(i + n, n), salt);
        float4 a = Hash4(h);
        float4 b = Hash4(h + 5.3);
        float at = i + 0.5 + (a.x - 0.5) * 0.92;
        float breathe = Breathe(T * (0.25 + 0.9 * b.x), b.yz);
        float len = reach * (0.1 + 0.9 * a.y * a.y) * (0.75 + 0.45 * breathe);
        // (thin far out, a little thicker toward the light)
        float w = width * (0.4 + 1.4 * a.z) * (1 + 1.5 * exp(-dist / (len * 0.25)));
        float perp = abs(q - at) / n * TAU * dist;
        float s = a.w * a.w * (0.35 + 0.65 * breathe) * step(0.18, b.w);
        sum += s * exp(-perp * perp / (w * w)) * exp(-dist / len) * len / (dist + len);
    }
    return sum;
}

// The glare of a sun `r` across at `d` from it: a fine ring of many short streaks and a sparse one of long ones,
// each laid out by the seed, faded in past the disc (inside it the bloom holds).
float Glare(float2 d, float r, float4 fine, float4 bold) {
    float dist = length(d);
    float a01 = atan2(d.y, d.x) / TAU + 0.5;
    // (each ring is left out where its longest streaks have faded: most of the picture)
    float g = 0;
    if (dist < fine.y * 2.2) {
        g += fine.w * Streaks(dist, a01, fine.x, fine.y, fine.z, 3.1 + SEED * 71.3) *
            smoothstep(fine.y * 2.2, fine.y * 1.4, dist);
    }
    if (dist < bold.y * 2.2) {
        g += bold.w * Streaks(dist, a01, bold.x, bold.y, bold.z, 9.7 + SEED * 53.9) *
            smoothstep(bold.y * 2.2, bold.y * 1.4, dist);
    }
    return g * smoothstep(r, r * 2, dist);
}

// The specks of the air (motes, embers, fireflies) sit in world layers between the camera and the scenery (UE X
// `layers` away, `cells` cm apart), each its own place, size, lifetime and wobble, hidden behind what stands in front
// of its layer; each lives a hashed while and returns elsewhere.

// Sunny's pollen and dust motes: drifting on the breeze, brighter toward the sun and in a shaft.
float3 Motes(float3 ray, float sceneD, float shaft, float3 sun) {
    float3 col = 0;
    float layers[3] = { 2600, 5200, 11500 };
    float cells[3] = { 260, 210, 330 };
    [loop] for (int l = 0; l < 3; l++) {
        float D = layers[l];
        if (sceneD < D || ray.x > -0.05) {
            continue;
        }
        float t = D / -ray.x;
        float2 q = float2(ray.y * t + CameraOrigin.y, ray.z * t + CameraOrigin.z);
        q += float2(-28 - 6 * l, 7) * T + float2(sin(T * 0.21 + l), cos(T * 0.17 + l * 2.0)) * 40;
        q /= cells[l];
        q += l * 17.3 + SEED * 91.7;
        float2 cell = floor(q);
        float2 f = frac(q);
        float life = 4 + 6 * Hash(cell + 0.7);
        float age = T + Hash(cell + 9.1) * life;
        float slot = floor(age / life);
        float ph = frac(age / life);
        float2 id = cell + slot * 31.7;
        if (Hash(id + 2.2) > Params[1].z) {
            continue;
        }
        float2 at = 0.22 + 0.56 * Hash2(id);
        at += 0.1 * float2(sin(T * (0.6 + Hash(id + 5.0)) + Hash(id) * 6.3), cos(T * (0.5 + Hash(id + 6.0)) + Hash(id + 1) * 6.3));
        float r = (2.5 + 5.5 * pow(Hash(id + 3.3), 2)) / cells[l];
        float dd = length(f - at) / r;
        float m = (exp(-dd * dd * 3) + 0.18 * exp(-dd * 0.9)) * smoothstep(0, 0.2, ph) * smoothstep(1, 0.75, ph);
        float scatter = 0.25 + 2.2 * pow(saturate(dot(ray, sun)), 6) + 1.6 * shaft;
        col += float3(1.0, 0.7, 0.32) * m * scatter * (0.55 + 0.6 * Hash(id + 8.8));
    }
    return col;
}

// Sunset's embers of light: warm specks rising slowly, swaying and twinkling at their own rates.
float3 Embers(float3 ray, float sceneD) {
    float3 col = 0;
    float layers[3] = { 3000, 6200, 10500 };
    float cells[3] = { 300, 240, 320 };
    [loop] for (int l = 0; l < 3; l++) {
        float D = layers[l];
        if (sceneD < D || ray.x > -0.05) {
            continue;
        }
        float t = D / -ray.x;
        float2 q = float2(ray.y * t + CameraOrigin.y, ray.z * t + CameraOrigin.z);
        q += float2(-9 - 4 * l, -16 - 5 * l) * T + float2(sin(T * 0.13 + l * 1.7), 0) * 60;
        q /= cells[l];
        q += l * 23.9 + SEED * 83.3;
        float2 cell = floor(q);
        float2 f = frac(q);
        float life = 5 + 7 * Hash(cell + 0.3);
        float age = T + Hash(cell + 4.7) * life;
        float slot = floor(age / life);
        float ph = frac(age / life);
        float2 id = cell + slot * 41.3;
        if (Hash(id + 1.9) > Params[1].y) {
            continue;
        }
        float2 at = 0.2 + 0.6 * Hash2(id);
        at += 0.12 * float2(sin(T * (0.4 + 0.8 * Hash(id + 5.5)) + Hash(id) * 6.3), cos(T * (0.3 + 0.6 * Hash(id + 6.6)) + Hash(id + 2) * 6.3));
        float r = (2.2 + 3.5 * Hash(id + 3.1)) / cells[l];
        float dd = length(f - at) / r;
        float glow = exp(-dd * dd * 3) + 0.25 * exp(-dd * 0.8);
        float tw = 0.35 + 0.9 * Noise(float2(T * (0.8 + 1.6 * Hash(id + 7.1)), Hash(id + 9.9) * 50));
        float life01 = smoothstep(0, 0.15, ph) * smoothstep(1, 0.7, ph);
        float3 c = lerp(float3(1.0, 0.45, 0.12), float3(1.0, 0.8, 0.4), Hash(id + 8.2));
        col += c * glow * tw * life01 * 1.4;
    }
    return col;
}

// Night's fireflies: yellow-green sparks near the floor's height (Params[3].w, UE Z), wandering and blinking at their
// own rates (slow noise, never in step).
float3 Fireflies(float3 ray, float sceneD) {
    float3 col = 0;
    float layers[3] = { 3400, 6600, 9800 };
    float cells[3] = { 330, 260, 300 };
    [loop] for (int l = 0; l < 3; l++) {
        float D = layers[l];
        if (sceneD < D - 150 || ray.x > -0.05) {
            continue;
        }
        float t = D / -ray.x;
        float2 w = float2(ray.y * t + CameraOrigin.y, ray.z * t + CameraOrigin.z);
        float h = w.y - Params[3].w;
        float band = smoothstep(-700, -250, h) * smoothstep(900, 350, h);
        if (band <= 0) {
            continue;
        }
        float2 q = w + float2(6 + 3 * l, 3) * T;
        q /= cells[l];
        q += l * 29.3 + SEED * 77.9;
        float2 cell = floor(q);
        float2 f = frac(q);
        float life = 6 + 8 * Hash(cell + 0.9);
        float age = T + Hash(cell + 5.9) * life;
        float slot = floor(age / life);
        float ph = frac(age / life);
        float2 id = cell + slot * 53.7;
        if (Hash(id + 1.3) > Params[1].y) {
            continue;
        }
        float2 at = 0.25 + 0.5 * Hash2(id);
        float sp = 0.5 + Hash(id + 4.0);
        at += 0.16 * float2(Noise(float2(T * 0.35 * sp, Hash(id) * 40)) - 0.5, Noise(float2(T * 0.3 * sp + 7, Hash(id + 1) * 40)) - 0.5) * 2;
        float r = (3.0 + 3.0 * Hash(id + 3.1)) / cells[l];
        float dd = length(f - at) / r;
        float glow = exp(-dd * dd * 2.5) + 0.22 * exp(-dd * 0.75);
        float blink = smoothstep(0.45, 0.75, Noise(float2(T * (0.5 + 1.2 * Hash(id + 7.3)), Hash(id + 9.1) * 60)));
        float life01 = smoothstep(0, 0.1, ph) * smoothstep(1, 0.85, ph);
        col += float3(0.75, 1.0, 0.35) * glow * blink * life01 * band * 2.0;
    }
    return col;
}

// Sunny: a ghost of the lens's iris, radius r (aspect-corrected units): a six-bladed shape turned by `turn`, a faint
// fill that brightens toward its edge and a thin rim whose colours part a little (red outermost), as a coated lens's.
float3 Ghost(float2 d, float r, float turn) {
    if (dot(d, d) > r * r * 1.3) {
        return 0;
    }
    float seg = TAU / 6;
    float a = atan2(d.y, d.x) - turn + TAU * 4;
    float blade = cos(seg * 0.5) / cos(fmod(a, seg) - seg * 0.5);
    float3 x = length(d) / (r * lerp(1, blade, 0.75)) / float3(1.04, 1.0, 0.965);
    float3 fill = smoothstep(1.0, 0.82, x) * (0.3 + 0.7 * x * x);
    float3 rim = exp(-(x - 0.97) * (x - 0.97) * 900);
    return fill * 0.55 + rim * 0.45;
}

// Sunny's lens flare: a few faint iris ghosts along the line through the middle, each of its own place, size, tint
// and turn by the seed, and a thin soft streak across the sun.
float3 Flare(float2 uv, float2 sunUV, float vis) {
    float2 a = float2(Aspect(), 1);
    float2 toC = float2(0.5, 0.5) - sunUV;
    float3 f = 0;
    [loop] for (int k = 0; k < 6; k++) {
        float2 h = float2(k, 17.9 + SEED * 37.7);
        float along = 0.3 + k * 0.32 + (Hash(h) - 0.5) * 0.3;
        float r = 0.008 + 0.075 * pow(Hash(h + 1.1), 1.8);
        float3 tint = lerp(float3(1.0, 0.75, 0.45), float3(0.5, 0.75, 1.0), Hash(h + 2.3));
        tint = lerp(tint, float3(0.65, 1.0, 0.75), step(0.75, Hash(h + 3.9)) * 0.7);
        // (small ghosts are brighter, wide ones a faint veil)
        float gain = (0.055 + 0.075 * Hash(h + 4.7)) * saturate(0.025 / r + 0.25);
        f += tint * Ghost((uv - (sunUV + toC * along)) * a, r, Hash(h + 5.3) * TAU) * gain;
    }
    float2 d = (uv - sunUV) * a;
    f += float3(1.0, 0.9, 0.78) * exp(-abs(d.y) * 520) * exp(-abs(d.x) * 5.5) * 0.4;
    return f * vis;
}

// Sunny's heat shimmer: how much the background just above a near floor top wobbles.
float ShimmerAt(float2 px, float d) {
    float w = 0;
    [loop] for (int k = 1; k <= 4; k++) {
        float2 b = px + float2(0, k * k * 6);
        float3 raw = SceneNormalTex.Load(int3(clamp(b, 0, Screen.xy - 1), 0)).rgb;
        float3 n = raw * 2 - 1;
        float db = SceneDepth(b);
        if (dot(raw, raw) > 1e-4 && n.z > 0.75 && db < 12000 && d > db + 600) {
            w = max(w, 1 - (k - 1) * 0.22);
        }
    }
    return w;
}

// Night: stars in two scattered layers over the ray's angles (fixed to the sky, not the screen), each its own place,
// size, colour and twinkle rate.
float3 Stars(float3 ray) {
    float2 a = float2(atan2(ray.y, -ray.x), asin(clamp(ray.z, -1, 1)));
    float3 col = 0;
    float cell[2] = { 0.011, 0.0052 };
    float dens[2] = { 0.3, 0.16 };
    [loop] for (int l = 0; l < 2; l++) {
        float2 q = a / cell[l] + l * 37.1 + SEED * 413.7;
        float2 c = floor(q);
        float2 f = frac(q);
        float h = Hash(c + 0.5);
        if (h > dens[l] * Params[1].z) {
            continue;
        }
        float2 at = 0.15 + 0.7 * Hash2(c + 3.3);
        float big = pow(Hash(c + 6.1), 3);
        float px = 0.0003 / cell[l];
        float r = px * (0.7 + 1.6 * big) * (l == 0 ? 1.3 : 0.9);
        float dd = length(f - at) / r;
        float s = exp(-dd * dd * 1.5);
        float tw = 0.35 + 0.85 * Noise(float2(T * (1.2 + 4 * Hash(c + 8.8)), Hash(c + 2.2) * 80));
        float3 tint = lerp(float3(0.7, 0.8, 1.0), float3(1.0, 0.9, 0.7), Hash(c + 4.4));
        col += tint * s * tw * (0.5 + 3.5 * big) * (l == 0 ? 1.0 : 0.6);
    }
    return col;
}

// Night: a shooting star now and then, one chance per 7 s slot at a hashed moment, place, slant and length.
float3 Meteor(float2 uv) {
    float slot = floor(T / 7);
    float3 col = 0;
    [loop] for (int k = -1; k <= 0; k++) {
        float2 id = float2(slot + k, 12.9 + SEED * 57.1);
        if (Hash(id) > Params[1].w) {
            continue;
        }
        float start = (slot + k) * 7 + Hash(id + 1.1) * 5.5;
        float dur = 0.55 + 0.5 * Hash(id + 2.2);
        float age = (T - start) / dur;
        if (age < 0 || age > 1.3) {
            continue;
        }
        float side = Hash(id + 3.3) < 0.5 ? -1 : 1;
        float2 p0 = float2(0.15 + 0.7 * Hash(id + 4.4), 0.02 + 0.16 * Hash(id + 5.5));
        float ang = 0.35 + 0.35 * Hash(id + 6.6);
        float2 dir = normalize(float2(side * cos(ang), sin(ang) * Aspect()));
        float travel = 0.18 + 0.15 * Hash(id + 7.7);
        float2 head = p0 + dir * travel * saturate(age);
        float2 a = float2(Aspect(), 1);
        float2 rel = (uv - head) * a;
        float2 dn = normalize(dir * a);
        float along = -dot(rel, dn);
        float across = abs(rel.x * dn.y - rel.y * dn.x);
        float tail = 0.09 * saturate(age * 3);
        float line_ = smoothstep(0.0025, 0, across) * step(-0.002, along) * saturate(1 - along / tail);
        float fade = smoothstep(0, 0.1, age) * smoothstep(1.3, 0.8, age);
        col += float3(0.85, 0.92, 1.0) * line_ * fade * 2.2;
    }
    return col;
}

// A stage that is already night under Sunny or Sunset (Params[4]): its sky turns a day blue by height (x), its
// world is lifted toward the day (y: its darks raised, its lights kept).
float3 Daylit(float3 c, float isSky, float3 ray) {
    float l = dot(c, LUM);
    if (isSky > 0) {
        float h = saturate((ray.z + 0.04) / 0.35);
        float3 day = lerp(float3(0.75, 0.86, 1.0), float3(0.22, 0.45, 0.95), h);
        return lerp(c, day * (0.85 + 0.3 * saturate(l / 0.3)), Params[4].x);
    }
    return c * lerp(Params[4].y, 1, smoothstep(0.0, 0.9, l));
}

// The pass's end: the weather's colour over the scene's by the frame's fade.
float4 Faded(float3 seen, float3 col) {
    return float4(lerp(seen, col, FADE), 1);
}

float4 Sunny(ScreenIn i) : SV_Target {
    float2 uv = i.uv;
    float2 px = i.pos.xy;
    float d = SceneDepth(px);
    float3 ray = ViewRay(uv);
    float2 sunUV = Params[0].xy;
    float2 light = LightUV();
    float3 sun = ViewRay(light);
    float share = SkyShare();
    float isSky = SkyAt(uv);
    float3 seen = SceneColor(uv);

    // Heat shimmer over the floor (a refracted look-up).
    float shim = Params[1].w > 0 ? ShimmerAt(px, d) * Params[1].w : 0;
    float2 suv = uv;
    if (shim > 0) {
        float2 nq = float2(uv.x * 70, uv.y * 140 + T * 2.2);
        suv += (float2(Noise(nq), Noise(nq + 19.3)) - 0.5) * 0.0045 * shim;
    }
    float3 col = Daylit(SceneColor(suv), isSky, ray);
    float lum = dot(col, LUM);

    // Warm grade, split tone (highlights golden, shadows keep their hue, a touch teal), saturation lifted.
    float hi = smoothstep(0.05, 0.6, lum);
    float3 tone = lerp(float3(0.96, 1.02, 1.06), float3(1.3, 1.06, 0.76), hi);
    col = lerp(col, col * tone * 1.08, Params[2].z);
    // (strong greens, foliage and grass, are not pushed further: they would turn a neon green)
    float green = saturate((col.g - max(col.r, col.b)) / max(col.g, 1e-3) * 1.6);
    col = max(lum + (col - lum) * lerp(Params[2].w, 1.0, green * 0.85), 0);

    float2 dv = (uv - sunUV) * float2(Aspect(), 1);
    float sd = length(dv);
    if (isSky > 0) {
        // A warmer, deeper sky; the sun, its halo and its veils of light.
        col = lerp(col, col * float3(1.05, 0.98, 0.9), 0.5);
        float3 disc = SunDisc(col, sd, Params[0].z, float3(1.0, 0.96, 0.88), float3(1.0, 0.55, 0.15) * 2.2, SUNNY_COL,
            float2(4.5, 1.35));
        col = lerp(col, disc, Params[0].w);
    } else {
        float3 n = SceneNormal(px);
        float3 P = SceneWorld(px, uv);
        // Cloud shadows: a drifting cover thrown along the sun's way onto everything, softer on the fighters' plane.
        float2 g = P.xy - P.z * sun.xy / max(sun.z, 0.2);
        float cover = Fbm(g / 1900 + float2(0.05, -0.015) * T + SEED * 37.3, 3);
        float shade = smoothstep(0.44, 0.6, cover) * Params[1].y * share;
        float plane = 1 - smoothstep(200, 600, abs(P.x));
        shade *= lerp(1, 0.55, plane);
        col *= 1 - shade;
        // Sun on what faces it, warmest on tops.
        float up = smoothstep(0.45, 0.95, n.z);
        float face = saturate(dot(n, sun));
        col += col * float3(1.0, 0.75, 0.4) * (0.32 * up + 0.4 * face) * (1 - shade * 1.3) * (0.4 + 0.6 * share);
        // Sun haze in the far air.
        float far = saturate((d - 9000) / 20000);
        col = lerp(col, col * float3(1.12, 0.98, 0.8) + float3(0.05, 0.03, 0.0), far * 0.6 * share);
    }

    // Light shafts in the air, by how much air lies in front of the scene; where no sky shows (a cave, a hall), soft
    // beams from the light's side as if through openings.
    float air = pow(saturate((d - 1500) / 20000), 0.7);
    float sh = Shafts(uv, light, px, float3(0.55, 24, 0.95), float3(0.65, 1.0, 2.0), float2(41, 0.05)) * share;
    sh += Beams * (INDOOR ? 0.75 : 0.35) * (1 - share) * Params[3].y;
    col += SUNNY_COL * sh * (0.3 + 0.7 * air) * Params[2].x;

    // The lens's part, by how much of the sun is seen: a veil of glare over everything near it, the streaks and the
    // flare.
    if (all(sunUV > -0.1) && all(sunUV < 1.1)) {
        float vis = Seen(sunUV, Params[0].z * 0.6) * Params[2].y;
        float r = Params[0].z;
        if (vis > 0) {
            col += SUNNY_COL * vis * (0.5 * exp(-sd * 10) + 0.08 * exp(-sd * 3)) * smoothstep(r * 0.9, r * 1.3, sd);
            col += lerp(SUNNY_COL, float3(1.0, 0.96, 0.88), 0.6) * vis *
                Glare(dv, r, float4(150, 0.2, 0.001, 1.4), float4(37, 0.45, 0.0015, 1.3));
            col += Flare(uv, sunUV, vis);
        }
    }

    col += Motes(ray, d, sh, sun) * 0.9;
    return Faded(seen, col);
}

float4 Sunset(ScreenIn i) : SV_Target {
    float2 uv = i.uv;
    float2 px = i.pos.xy;
    float d = SceneDepth(px);
    float3 ray = ViewRay(uv);
    float2 sunUV = Params[0].xy;
    float2 light = LightUV();
    float3 sun = ViewRay(light);
    float share = SkyShare();
    float isSky = SkyAt(uv);

    float3 seen = SceneColor(uv);
    float3 col = Daylit(seen, isSky, ray);
    float lum = dot(col, LUM);
    float sd = length((uv - sunUV) * float2(Aspect(), 1));

    if (isSky > 0) {
        // A gradient by the ray's height over the horizon (so a sky that fills the picture still runs from glow to
        // dusk) and nearness to the sun, the stage's sky kept as detail; the glow and the disc, low and large.
        float detail = saturate(lum / 0.8);
        float h = saturate((ray.z + 0.04) / 0.22);
        float3 top = float3(0.1, 0.06, 0.26);
        float3 mid = float3(0.62, 0.17, 0.36);
        float3 low = float3(1.1, 0.34, 0.1);
        float3 grad = lerp(low, mid, smoothstep(0.0, 0.45, h));
        grad = lerp(grad, top, smoothstep(0.4, 1.0, h));
        grad = lerp(grad, low * 1.15, exp(-sd * 4.0) * 0.8);
        col = lerp(col, grad * (0.75 + 0.4 * detail), Params[2].z);
        // (a painted backdrop's figures stay, lit by the low sun)
        col = lerp(col, seen * float3(1.05, 0.62, 0.6), Params[4].w);
        // (a big low sun: a golden core, a deep orange limb, wide red veils)
        float3 disc = SunDisc(col, sd, Params[0].z, float3(1.0, 0.75, 0.4), float3(1.0, 0.32, 0.07) * 2.0, SUNSET_COL,
            float2(2.2, 1.1));
        col = lerp(col, disc, Params[0].w);
    } else {
        float3 n = SceneNormal(px);
        float3 P = SceneWorld(px, uv);
        // Strong greens behind the fighters (foliage, grass) go a deep olive in the low light, so no leaf stays a
        // midday green; on the fighters' plane they turn less, so a fighter keeps its colours.
        float green = saturate((col.g - max(col.r, col.b)) / max(col.g, 1e-3) * 1.6) * lerp(0.7, 1, smoothstep(120, 450, abs(P.x)));
        col = lerp(col, float3(col.g * 0.62, col.g * 0.6, col.b * 0.45), green * Params[2].x * 0.9);
        lum = dot(col, LUM);
        // Split tone: shadows purple, highlights orange, a little darker overall.
        float hi = smoothstep(0.03, 0.55, lum);
        float3 tone = lerp(SHADOW_TINT, LIGHT_TINT, hi);
        col = lerp(col, col * tone * 0.88, Params[2].x);
        // Long warm light from the sun's side on what faces it.
        float face = saturate(dot(n, sun) * 1.4 + 0.1);
        float up = smoothstep(0.5, 0.95, n.z) * 0.35;
        col += seen * (1 - green * 0.6) * float3(1.1, 0.48, 0.16) * (face + up) * Params[2].y * (0.45 + 0.55 * share);
        // Pink-orange haze in the far air, more toward the sun.
        float far = saturate((d - 9000) / 16000);
        float3 haze = lerp(float3(0.65, 0.32, 0.45), float3(1.1, 0.55, 0.3), exp(-sd * 2));
        col = lerp(col, haze * (0.5 + 0.6 * lum), far * Params[1].z * share);
    }
    float l2 = dot(col, LUM);
    col = max(l2 + (col - l2) * Params[2].w, 0);

    float air = pow(saturate((d - 1500) / 20000), 0.7);
    float sh = Shafts(uv, light, px, float3(0.7, 26, 0.955), float3(0.6, 1.1, 1.4), float2(29, 0.035)) * share;
    sh += Beams * (INDOOR ? 0.75 : 0.35) * (1 - share) * Params[3].y;
    col += SUNSET_COL * sh * (0.3 + 0.7 * air) * Params[1].w;

    // The lens's part, by how much of the sun is seen: a warm veil, a softer glare of fewer streaks and a wide
    // low streak across the sun.
    if (all(sunUV > -0.1) && all(sunUV < 1.1)) {
        float2 dv = (uv - sunUV) * float2(Aspect(), 1);
        float vis = Seen(sunUV, Params[0].z * 0.6);
        // (the same for every pixel: a hidden sun, indoors always, skips it all)
        if (vis > 0) {
            col += SUNSET_COL * vis * (0.45 * exp(-sd * 7) + 0.08 * exp(-sd * 2.2)) *
                smoothstep(Params[0].z * 0.9, Params[0].z * 1.3, sd);
            col += lerp(SUNSET_COL, float3(1.0, 0.8, 0.55), 0.5) * vis *
                Glare(dv, Params[0].z, float4(110, 0.2, 0.0012, 0.9), float4(27, 0.4, 0.0018, 0.5));
            col += SUNSET_COL * exp(-abs(dv.y) * 260) * exp(-abs(dv.x) * 2.5) * 0.7 * vis;
        }
    }

    col += Embers(ray, d);
    return Faded(seen, col);
}

float4 Night(ScreenIn i) : SV_Target {
    float2 uv = i.uv;
    float2 px = i.pos.xy;
    float d = SceneDepth(px);
    float3 ray = ViewRay(uv);
    float2 moonUV = Params[0].xy;
    float3 moon = ViewRay(moonUV);
    float isSky = SkyAt(uv);

    float3 seen = SceneColor(uv);
    float lum = dot(seen, LUM);
    float md = length((uv - moonUV) * float2(Aspect(), 1));
    float3 col;

    if (isSky > 0) {
        // A deep blue gradient by height over the horizon, the stage's clouds faintly moonlit, stars, now and then a
        // shooting star, the moon with faint maria and a soft halo.
        float h = saturate((ray.z + 0.04) / 0.3);
        float3 sky = lerp(float3(0.035, 0.055, 0.12), float3(0.006, 0.011, 0.035), smoothstep(0, 1, h));
        col = sky + float3(0.5, 0.6, 0.8) * saturate(lum - 0.45) * 0.12;
        // (a painted backdrop's figures stay, moonlit; the stars show less over them)
        col = lerp(col, seen * float3(0.3, 0.38, 0.62), Params[4].w);
        col += Stars(ray) * (1 - smoothstep(0.2, 0.05, md)) * (1 - 0.7 * Params[4].w);
        col += Meteor(uv);
        float r = Params[0].z;
        float disc = smoothstep(r, r * 0.9, md);
        float2 mq = (uv - moonUV) * float2(Aspect(), 1) / r;
        float maria = Fbm(mq * 2.2 + 3.7, 3);
        col = lerp(col, MOON_COL * 2.6 * (0.78 + 0.3 * maria), disc * Params[0].w);
        col += MOON_COL * (0.22 * exp(-md * 14) + 0.06 * exp(-md * 3.5)) * Params[0].w;
    } else {
        float3 n = SceneNormal(px);
        float3 P = SceneWorld(px, uv);
        // The fighters' plane keeps more of its brightness than the world behind. Its edge runs soft over a long
        // way in depth, so no line shows where it crosses a slanted wall.
        float plane = (1 - smoothstep(Params[2].w * 0.5, Params[2].w * 6, abs(P.x))) * (1 - smoothstep(12000, 15000, d));
        plane *= plane;
        // (indoors: a dim cool room, not a black one)
        float wb = INDOOR ? max(Params[2].x, 0.6) : Params[2].x;
        float nb = INDOOR ? max(Params[2].y, 0.82) : Params[2].y;
        // (what is already dark is darkened less, so a stage that is already night or dim stays readable)
        wb = lerp(max(wb, 0.75), wb, smoothstep(0.04, 0.45, lum));
        float3 world = lerp(lum.xxx, seen, INDOOR ? 0.65 : 0.5) * float3(0.55, 0.68, 1.0) * wb;
        // (moonlight has little range: the world's highlights roll off, so a bright trim far behind, such as Sky
        // Arena's pyramid edges, stays a faint line)
        float wl = dot(world, LUM);
        world *= INDOOR ? 1 : 1 / (1 + 4 * max(wl - 0.08, 0));
        float up = smoothstep(0.5, 0.95, n.z);
        // (a bright top, a platform's or the floor's, is kept a little dimmer, so it does not glow in the dark)
        float3 near = lerp(lum.xxx, seen, 0.8) * float3(0.74, 0.84, 1.04) * nb * lerp(1, 0.66, up * smoothstep(0.25, 0.8, lum));
        col = lerp(world, near, plane);
        // Lights in the scene (fires, lamps, screens) keep theirs; indoors the room's own lamps, candles and screens,
        // dimmer than outdoor glints, stay bright (a coloured light or a very bright one: a lit pale floor is not a lamp).
        // (outdoors a pale bright trim is sunlight, not a lamp: only a coloured or a very bright one keeps its own)
        float sat = 1 - min(seen.r, min(seen.g, seen.b)) / max(max(seen.r, max(seen.g, seen.b)), 1e-3);
        float lamp = smoothstep(1.6, 3.2, lum) * max(smoothstep(0.2, 0.45, sat), smoothstep(5, 9, lum));
        float lit = smoothstep(0.55, 1.6, lum) * max(smoothstep(0.5, 0.75, sat), smoothstep(2.5, 5, lum));
        col = INDOOR ? lerp(col, seen * 0.95, lit) : lerp(col, seen * 0.6, lamp);
        // A cool rim on what faces the moon and on tops.
        float face = saturate(dot(n, moon));
        col += lerp(lum.xxx, seen, 0.6) * MOON_COL * (0.55 * face + 0.1 * up) * Params[2].z * lerp(INDOOR ? 0.6 : 0.35, 1.0, plane);
        // Night air toward the horizon in the far scenery.
        float far = saturate((d - 10000) / 15000);
        col = lerp(col, float3(0.025, 0.04, 0.09), far * Params[3].y);
        // The moon's glow over the scenery near it.
        col += MOON_COL * 0.03 * exp(-md * 5) * Params[0].w;
    }

    col += Fireflies(ray, d) * (INDOOR ? 0.3 : 0.8);
    return Faded(seen, col);
}
