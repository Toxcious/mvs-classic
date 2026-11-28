// (the port's own) Rave, the hidden time of day: the stage as a club. One screen pass (`House`) takes the house
// lights down, paints a dark sky, rims the fighters in the palette's colours and adds the mirror ball's specks, the
// strobe and the haze's glow; then a shape per fixture adds its light: `Head` and `Wash` are light volumes over their
// cone's screen bounds (the G-buffer surface in the cone lit by its base colour, normal and gobo, and the beam in the
// haze), `Laser` a fan of rays in its plane behind the stage, `Ball` the mirror ball facing the camera.
// House Params[0]: the palette's first colour, the house's dark (0 the stage's own light .. 1 down); Params[1]: its
// second colour, the strobe's flash; Params[2]: the ball's middle (world cm) and radius; Params[3]: the ball's spin
// (radians), the specks' strength, the rows of the speck sphere, a ball hangs (1).
// Head and Wash Params[0]: the apex (world cm), the cone's cosine; Params[1]: the axis, the level; Params[2]: the
// colour, the gobo (0 open, 1 dots, 2 star, 3 breakup); Params[3]: the gobo's turn, the beam's share in the haze, a
// head (1) or a wash (0), the cone's tangent; Params[4].x: its reach (cm).
// Laser Params[0]: the source (world cm), the rays (at most 8); Params[1]: the floor (UE Z), the core's half width
// (cm), the reach, the level; Params[2]: the colour; Params[3..6]: each ray's way in the plane (across, up), two a row
// (over the common rows 5 and 6, which the laser does not read).
// Ball Params[0]: its middle and radius; Params[1]: its spin, its level, the quad's middle above the ball's and its
// half height (in radii); Params[2..3]: the palette; Params[4]: the camera's right (world).
// Every pass: Params[5]: the haze's density, the beat's pulse, the Low tier (1), a beam's steps; Params[6]: the
// frame's floor and top (UE Z), its middle and half width (UE Y); Params[7]: the fade, the seed, indoors (1), the
// stage's sky depth (cm).

Texture2D<float> CustomDepthTex : register(t11);
// GBufferC: the base colour (linear; black where unlit or translucent).
Texture2D BaseColorTex : register(t12);

#define FADE (Params[7].x)
#define SEED (Params[7].y)
#define INDOOR (Params[7].z > 0.5)
#define SKY_DEPTH (Params[7].w)
#define HAZE (Params[5].x)
#define PULSE (Params[5].y)
#define LOW (Params[5].z > 0.5)
#define STEPS (Params[5].w)
#define FLOOR_Z (Params[6].x)
#define TOP_Z (Params[6].y)

static const float PI = 3.14159265;
static const float3 LUM = float3(0.3, 0.59, 0.11);
// Henyey-Greenstein's asymmetry of the haze: a little forward scattering, so a beam toward the camera reads brighter.
static const float HAZE_G = 0.35;
// How far before the sky depth the sky starts to take over (cm): `weather_sun.hlsl`'s SKY_RAMP.
static const float SKY_RAMP = 4000;

bool FighterAt(float2 px) {
    float sz = SceneDepthTex.Load(int3(px, 0));
    float cz = CustomDepthTex.Load(int3(px, 0));
    return cz > 0 && cz >= sz * 0.9999;
}

float3 BaseColor(float2 px) {
    return BaseColorTex.Load(int3(px, 0)).rgb;
}

// The unit view ray (translated world) through uv.
float3 ViewRay(float2 uv) {
    float4 w = mul(float4(uv.x * 2 - 1, 1 - uv.y * 2, 0.5, 1), ClipToWorld);
    return normalize(w.xyz / w.w);
}

// The camera's right (world).
float3 CamRight() {
    return normalize(float3(WorldToClip[0][0], WorldToClip[1][0], WorldToClip[2][0]));
}

// Henyey-Greenstein's phase at the cosine `mu` between the light's way and the way to the eye, 1 at a right angle.
float Phase(float mu) {
    float g2 = HAZE_G * HAZE_G;
    return pow((1 + g2) / (1 + g2 - 2 * HAZE_G * mu), 1.5);
}

// The haze's density at the world point `w`: slow drifting billows.
float HazeAt(float3 w) {
    float2 p = float2(w.y + w.x * 0.7, w.z) / 420 + float2(Time * 0.05, Time * 0.021) + SEED * 37;
    float n = Fbm(p, 2);
    return 0.3 + 1.5 * n * n;
}

// ---- The house ----

// The mirror ball's specks on the surface at P (normal n, base colour albedo): each of the speck sphere's cells holds
// a speck or none, its place, size and brightness hashed of the seed, the sphere turning with the ball.
float3 Specks(float3 P, float3 n, float3 albedo, bool fighter) {
    float3 d = P - Params[2].xyz;
    float dist = length(d);
    float3 dir = d / max(dist, 1);
    float s, c;
    sincos(-Params[3].x, s, c);
    float3 m = float3(c * dir.x - s * dir.y, s * dir.x + c * dir.y, dir.z);
    float rows = Params[3].z;
    float lat = asin(clamp(m.z, -1, 1));
    float lon = atan2(m.y, m.x);
    float fr = (lat / PI + 0.5) * rows;
    float3 sum = 0;
    [unroll] for (int dr = -1; dr <= 1; dr++) {
        float row = floor(fr) + dr;
        if (row < 0 || row >= rows) {
            continue;
        }
        float latc = ((row + 0.5) / rows - 0.5) * PI;
        float cols = max(3, floor(rows * 2 * cos(latc)));
        float fc = (lon / (2 * PI) + 0.5) * cols;
        [unroll] for (int dc = -1; dc <= 1; dc++) {
            float ci = floor(fc) + dc;
            float2 cell = float2(row, ci - cols * floor(ci / cols));
            if (Hash(cell + SEED * 17.3) > 0.6) {
                continue;
            }
            float2 j = Hash2(cell * 1.31 + 5.7) - 0.5;
            float la = latc + j.x * 0.7 * PI / rows;
            float lo = ((ci + 0.5 + j.y * 0.7) / cols - 0.5) * 2 * PI;
            float3 cd = float3(cos(la) * cos(lo), cos(la) * sin(lo), sin(la));
            float size = lerp(0.008, 0.02, Hash(cell + 2.9));
            float sp = smoothstep(size, size * 0.45, length(m - cd)) * lerp(0.45, 1.0, Hash(cell + 8.1));
            float3 tint = Hash(cell + 4.4) < 0.22 ? lerp(Params[0].rgb, Params[1].rgb, Hash(cell + 6.6)) * 1.4 : 1;
            sum += sp * tint;
        }
    }
    float facing = dot(n, n) > 0 ? saturate(dot(n, -dir) * 0.85 + 0.15) : 0.5;
    float fall = 1 / (1 + (dist / 1900) * (dist / 1900));
    return sum * (albedo * 5.5 + 0.05) * facing * fall * (fighter ? 1.25 : 1);
}

float4 House(ScreenIn i) : SV_Target {
    float2 uv = i.uv;
    float2 px = i.pos.xy;
    float3 seen = SceneColor(uv);
    float d = SceneDepth(px);
    float3 raw = SceneNormalTex.Load(int3(px, 0)).rgb;
    // (how much of the sky the pixel is: a ramp up to the sky depth, as `weather_sun.hlsl`'s SkyAt, so far unlit
    // scenery near that depth does not flip between the two looks as the camera moves)
    float sky = !INDOOR && dot(raw, raw) < 1e-4 ? saturate((d - (SKY_DEPTH - SKY_RAMP)) / SKY_RAMP) : 0;
    float lum = dot(seen, LUM);
    float3 A = Params[0].rgb;
    float3 B = Params[1].rgb;
    float strobe = Params[1].w;
    float3 ray = ViewRay(uv);
    float3 col = seen;
    float3 skyCol = seen;
    if (sky > 0) {
        // A violet black, darker overhead; the sky's own shapes kept faintly.
        float h = saturate((ray.z + 0.05) / 0.4);
        skyCol = lerp(float3(0.028, 0.008, 0.05), float3(0.004, 0.002, 0.012), h) + seen * float3(0.025, 0.02, 0.04);
    }
    if (sky < 1) {
        float3 P = SceneWorld(px, uv);
        float3 n = SceneNormal(px);
        bool fighter = FighterAt(px);
        // The house down: the fighters keep the most, the stage about them less, the far scenery least.
        float plane = 1 - smoothstep(400, 2000, abs(P.x));
        float far = saturate((d - 9000) / 14000);
        float k = fighter ? 0.5 : lerp(lerp(0.05, 0.12, plane), 0.04, far);
        // (what is already dark is darkened less, so a dim stage keeps its shapes)
        k = lerp(max(k, 0.35), k, smoothstep(0.02, 0.25, lum));
        col = lerp(lum.xxx, seen, 0.75) * float3(0.78, 0.76, 1.0) * k;
        // Lamps, screens and effects keep their light: what has no base colour (unlit and translucent) and shines, or
        // what is far brighter than daylight makes a lit surface.
        float3 albedo = BaseColor(px);
        float unlit = 1 - smoothstep(0.004, 0.02, dot(albedo, LUM));
        float lamp = max(unlit * smoothstep(1.2, 3.0, lum), smoothstep(5, 10, lum));
        col = lerp(col, seen * 0.8, lamp);
        // The fighters rimmed in the palette's colours: the left side in its first, the right in its second.
        if (fighter && dot(n, n) > 0) {
            float3 V = -normalize(P - CameraOrigin.xyz);
            float rim = pow(1 - saturate(dot(n, V)), 3);
            float3 rc = lerp(A, B, smoothstep(-0.4, 0.4, dot(n, CamRight())));
            col += rc * rim * (0.3 + albedo) * (1.3 + 0.9 * PULSE);
        }
        if (Params[3].w > 0.5 && Params[3].y > 0) {
            col += Specks(P, n, albedo, fighter) * Params[3].y;
        }
        // The strobe lights the room white.
        col += strobe * (albedo * 2.4 + seen * 0.3);
    }
    col = lerp(col, skyCol, sky);
    // The haze: a faint glow of the palette everywhere, more up high, breathing with the beat.
    float hz = Fbm(uv * float2(2.6, 1.7) + float2(Time * 0.03, -Time * 0.017) + SEED * 7, 3);
    col += lerp(A, B, hz) * hz * (0.01 + 0.018 * PULSE) * HAZE * (0.5 + 0.5 * (1 - uv.y));
    col += strobe * 0.07;
    col = lerp(seen, col, Params[0].w);
    return float4(lerp(seen, col, FADE), 1);
}

// ---- The spots: moving heads and washes ----

#define S_APEX (Params[0].xyz)
#define S_COS (Params[0].w)
#define S_AXIS (Params[1].xyz)
#define S_LEVEL (Params[1].w)
#define S_COLOR (Params[2].rgb)
#define S_GOBO (Params[2].w)
#define S_TURN (Params[3].x)
#define S_HAZE (Params[3].y)
#define S_HEAD (Params[3].z > 0.5)
#define S_TAN (Params[3].w)
#define S_REACH (Params[4].x)

// A gobo's pattern at q (the cone's plane, its edge at 1): 1 lets the light through.
float Gobo(float2 q, float kind) {
    if (kind < 0.5) {
        return 1;
    }
    float r = length(q);
    float a = atan2(q.y, q.x);
    if (kind < 1.5) {
        // A ring of seven dots about a middle one.
        float cell = frac(a / (2 * PI) * 7 + 0.5) - 0.5;
        float ring = smoothstep(0.18, 0.1, length(float2(r - 0.62, cell * 2 * PI / 7 * 0.62)));
        return max(ring, smoothstep(0.2, 0.11, r));
    }
    if (kind < 2.5) {
        // A star of five petals.
        float petal = pow(abs(cos(a * 2.5)), 3);
        return smoothstep(0.045, -0.045, r - (0.22 + 0.78 * petal)) * smoothstep(0.05, 0.11, r);
    }
    // A broken leaf pattern.
    return smoothstep(0.44, 0.58, Fbm(q * 2.4 + SEED * 71, 2));
}

// The cone's frame: two sides turned by the gobo's turn.
void ConeFrame(out float3 e1, out float3 e2) {
    float3 up = abs(S_AXIS.z) > 0.95 ? float3(0, 1, 0) : float3(0, 0, 1);
    float3 a = normalize(cross(S_AXIS, up));
    float3 b = cross(S_AXIS, a);
    float s, c;
    sincos(S_TURN, s, c);
    e1 = a * c + b * s;
    e2 = b * c - a * s;
}

// The light's share at q from the apex: its edge (a head's hard, a wash's soft), the gobo and its end; 0 outside. `h`
// is the distance along the axis.
float ConeAt(float3 q, float3 e1, float3 e2, out float h, out float r) {
    r = 1;
    h = dot(q, S_AXIS);
    if (h <= 1) {
        return 0;
    }
    float2 g = float2(dot(q, e1), dot(q, e2)) / (h * S_TAN);
    r = length(g);
    if (r >= 1) {
        return 0;
    }
    float edge = S_HEAD ? smoothstep(1.0, 0.8, r) * (0.6 + 0.4 * (1 - r * r)) : pow(1 - r * r, 2);
    return edge * Gobo(g, S_GOBO) * smoothstep(S_REACH, S_REACH * 0.6, h);
}

// The span of the view ray rd (from the camera, translated) inside the cone's forward nappe of apex A; empty when
// y < x.
float2 ConeSpan(float3 A, float3 rd) {
    float3 D = S_AXIS;
    float c2 = S_COS * S_COS;
    float dv = dot(rd, D);
    float cv = -dot(A, D);
    float a = dv * dv - c2;
    float b = 2 * (dv * cv + dot(rd, A) * c2);
    float c = cv * cv - dot(A, A) * c2;
    float disc = b * b - 4 * a * c;
    if (disc < 0 || abs(a) < 1e-6) {
        return float2(0, -1);
    }
    float sq = sqrt(disc);
    float t0 = (-b - sq) / (2 * a);
    float t1 = (-b + sq) / (2 * a);
    float lo = min(t0, t1);
    float hi = max(t0, t1);
    float2 seg;
    if (a < 0) {
        seg = float2(lo, hi);
    } else if (dot(rd * (hi + 1) - A, D) > 0) {
        seg = float2(hi, 1e6);
    } else {
        seg = float2(-1e6, lo);
    }
    // (no farther than the reach along the axis)
    float ad = dot(A, D);
    if (dv > 1e-4) {
        seg.y = min(seg.y, (S_REACH + ad) / dv);
    } else if (dv < -1e-4) {
        seg.x = max(seg.x, (S_REACH + ad) / dv);
    }
    seg.x = max(seg.x, 0);
    float3 mid = rd * (0.5 * (seg.x + min(seg.y, 1e5))) - A;
    return dot(mid, D) > 0 ? seg : float2(0, -1);
}

float3 Spot(ShapeIn i) {
    float2 px = i.pos.xy;
    float2 uv = px * Screen.zw;
    float3 rd = normalize(i.world - CameraOrigin.xyz);
    float3 A = S_APEX - CameraOrigin.xyz;
    bool surf = SceneDepth(px) < 1e8;
    float3 P = surf ? SceneWorld(px, uv) - CameraOrigin.xyz : rd * 1e5;
    float3 e1, e2;
    ConeFrame(e1, e2);
    float3 col = 0;
    // The light on the surface in the cone: its base colour lit by the beam through the gobo, by N.L and a soft fall
    // with distance. Unlit and translucent parts read black and take none. A wash keys the fighters and only grazes
    // the stage.
    if (surf) {
        float3 q = P - A;
        float h, r;
        float k = ConeAt(q, e1, e2, h, r);
        if (k > 0) {
            float3 n = SceneNormal(px);
            float dist = length(q);
            float ndl = dot(n, n) > 0 ? saturate(dot(n, -q / dist)) : 0.5;
            float fall = 1 / (1 + (dist / 1500) * (dist / 1500));
            float who = S_HEAD ? 3.0 : (FighterAt(px) ? 2.2 : 0.3);
            col += S_COLOR * BaseColor(px) * (ndl * 0.85 + 0.15) * k * fall * who;
        }
    }
    // The beam in the haze: the view ray's span inside the cone, up to the scene, sampled at jittered steps (one at
    // its middle on the Low tier), each lit by the cone, the haze and the phase.
    float2 seg = ConeSpan(A, rd);
    seg.y = min(seg.y, length(P));
    bool beamed = seg.y > seg.x && S_HAZE > 0;
    // (nothing lit and no beam on this pixel: no blend)
    if (!beamed && all(col == 0)) {
        discard;
    }
    if (beamed) {
        // (a wash's faint glow takes one sample: its cone fills much of the picture)
        float n = LOW || !S_HEAD ? 1 : STEPS;
        float dt = (seg.y - seg.x) / n;
        // (interleaved gradient noise: a fine even pattern that holds still, where a fresh hash a frame would crawl)
        float jit = n < 1.5 ? 0.5 : frac(52.9829189 * frac(dot(px, float2(0.06711056, 0.00583715))));
        float sum = 0;
        [loop] for (float s = 0; s < n; s++) {
            float t = seg.x + (s + jit) * dt;
            float3 q = rd * t - A;
            float h, r;
            float k = ConeAt(q, e1, e2, h, r) * (1 - r * r);
            if (k > 0) {
                float haze = LOW ? 0.75 : HazeAt(rd * t + CameraOrigin.xyz);
                sum += k * haze * Phase(dot(normalize(q), -rd)) / (1 + h / 600);
            }
        }
        // (rolled off so a beam crossing much haze keeps its colour and does not burn to white)
        float3 beam = S_COLOR * sum * dt * 0.024 * S_HAZE * HAZE * S_LEVEL;
        col += beam / (1 + dot(beam, LUM) * 0.6) / max(S_LEVEL, 1e-3);
    }
    return col * S_LEVEL * FADE;
}

float4 Head(ShapeIn i) : SV_Target {
    return float4(Spot(i), 1);
}

float4 Wash(ShapeIn i) : SV_Target {
    return float4(Spot(i), 1);
}

// ---- Lasers ----

float4 Laser(ShapeIn i) : SV_Target {
    float3 o = Params[0].xyz;
    int n = (int)Params[0].w;
    float core = Params[1].y;
    float reach = Params[1].z;
    float2 w = float2(i.world.y - o.y, i.world.z - o.z);
    float lit = 0;
    float hot = 0;
    [loop] for (int k = 0; k < min(n, 8); k++) {
        float4 two = Params[3 + k / 2];
        float2 dir = (k & 1) ? two.zw : two.xy;
        float along = dot(w, dir);
        if (along <= 0) {
            continue;
        }
        float perp = abs(w.x * dir.y - w.y * dir.x);
        float wd = core + along * 0.0015;
        float glow = exp(-perp * perp / (wd * wd));
        // (the haze's drift only near the ray: far out its mean)
        float haze = perp > 20 * wd ? 1 : 0.5 + Noise(float2(along / 230 - Time * 0.7, k * 3.1 + SEED * 11));
        float end = smoothstep(reach, reach * 0.5, along) * smoothstep(0, 40, along);
        lit += (glow + 0.2 * exp(-perp / (wd * 6))) * haze * end;
        hot += glow * glow * end;
    }
    // (none below the floor's line)
    float floorCut = smoothstep(Params[1].x - 60, Params[1].x + 30, i.world.z);
    float3 col = Params[2].rgb * lit * 1.7 + 0.5 * hot;
    return float4(col * Params[1].w * floorCut * FADE, 1);
}

// ---- The mirror ball ----

float4 Ball(ShapeIn i) : SV_Target {
    // (the quad's uv in the ball's units: x across, y up, the ball's middle at 0)
    float2 q = float2(i.uv.x * 2 - 1, 1 - i.uv.y * 2);
    float x = q.x * 1.2;
    float y = q.y * Params[1].w + Params[1].z;
    float r2 = x * x + y * y;
    if (r2 > 1) {
        // its cable
        if (y > 0.9 && abs(x) < 0.04) {
            return float4(0.01, 0.01, 0.012, FADE);
        }
        discard;
    }
    float3 right = Params[4].xyz;
    float3 toCam = normalize(CameraOrigin.xyz - Params[0].xyz);
    float3 up = normalize(cross(right, toCam));
    float z = sqrt(1 - r2);
    float3 n = x * right + y * up + z * toCam;
    // Its facets, in the ball's turning frame.
    float s, c;
    sincos(-Params[1].x, s, c);
    float3 m = float3(c * n.x - s * n.y, s * n.x + c * n.y, n.z);
    float rows = 16;
    float fr = (asin(clamp(m.z, -1, 1)) / PI + 0.5) * rows;
    float row = floor(fr);
    float latc = ((row + 0.5) / rows - 0.5) * PI;
    float cols = max(4, floor(rows * 2 * cos(latc)));
    float fc = (atan2(m.y, m.x) / (2 * PI) + 0.5) * cols;
    float2 cell = float2(row, floor(fc));
    float2 f = float2(frac(fr), frac(fc));
    float grout = smoothstep(0.0, 0.1, f.x) * smoothstep(1.0, 0.9, f.x) * smoothstep(0.0, 0.1, f.y) *
        smoothstep(1.0, 0.9, f.y);
    float h = Hash(cell + SEED * 13.1);
    float h2 = Hash(cell * 1.7 + 3.3);
    float level = Params[1].y;
    // A facet glints as its reflection crosses a light; the ball's turn sweeps them over.
    float glint = pow(saturate(sin(h * 40 + Params[1].x * (2 + 3 * h2) * 3)), 60);
    float3 env = lerp(Params[2].rgb, Params[3].rgb, h2) * (0.06 + 0.1 * saturate(n.z + 0.3));
    float3 col = float3(0.05, 0.05, 0.06) * (0.5 + 0.5 * z) + env + float3(1, 0.97, 0.94) * glint * 9 * level;
    // the pin spot's light on its upper side
    col += 0.6 * level * pow(saturate(dot(n, normalize(float3(0.4, 0.1, 1)))), 3) * (0.4 + 0.6 * h);
    col *= 0.15 + 0.85 * grout;
    float a = smoothstep(1, 0.94, r2);
    return float4(col, a * FADE);
}
