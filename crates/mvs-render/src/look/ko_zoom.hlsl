// The port's own KO Zoom. Params[0] holds impact Y, Z in cm, age in frames and launch angle in radians.
// Keep the contact anchored through the camera move. Only the streaks and forks move during hit pause.
Texture2D<uint2> SceneStencil : register(t13);

float Seed(float x) {
    return frac(sin(x * 13.172) * 27831.5);
}

float Jag(float x) {
    return lerp(Seed(floor(x)), Seed(floor(x) + 1), frac(x));
}

float4 Impact(ScreenIn i) : SV_Target {
    float frame = Params[0].z;
    float t = min(frame, 50) / 60;
    float reveal = smoothstep(50, 58, frame);
    float kick = smoothstep(49, 53, frame) * (1 - smoothstep(53, 61, frame));
    float2 dir = float2(cos(Params[0].w), -sin(Params[0].w));
    float3 scene = SceneColor(i.uv);
    float3 hit = float3(0, Params[0].xy) - CameraOrigin.xyz;
    float2 p = (i.uv - ScreenUV(hit)) * float2(Screen.x / Screen.y, 1);
    float r = length(p);
    float a = atan2(p.y, p.x + 1e-6);
    float3 red = float3(1, .009, .017), amber = float3(1, .24, .018);

    // Fans of light open out from the hit, leaving dark gaps between them.
    float wave = r - t * .52;
    float n = Jag(a * 6.366 + wave * .5) + .46 * Jag(a * 21.645 + wave) + .18 * Jag(a * 102);
    float s = saturate(n - .33);
    float3 bg = float3(.009, .001, .012) + red * pow(s, 3) * (.5 + 2 * exp(-r * 4));
    bg += amber * pow(s, 8) * .18;

    // Bright torn edges race out from the centre. Leave black gaps between the spokes.
    float rip = Jag(a * 54 + r * 2 - t * 9) * .17 + Jag(a * 178 - t * 6) * .08;
    float flare = .17 * exp(-abs(t - .12) * 13);
    float beam = saturate((s + rip + flare - .63 - r * .34) * 4);
    bg += float3(2.6, 1.24, .45) * beam + float3(1, .95, .79) * pow(beam, 5);

    // A black slash with incandescent edges, and finer forks which split as the burst grows.
    float2 v = float2(p.x * .953 - p.y * .303, p.y * .953 + p.x * .303);
    float b = v.y + (.19 * Jag(v.x * 6 + .14 * sin(18 * t)) + .06 * Jag(v.x * 28 + t * 7) - .12) * smoothstep(0, .27, r);
    float bolt = abs(b) / (.035 + .09 * Jag(v.x * 9));
    bg = lerp(bg, red * 2.7, saturate(2.4 - bolt));
    bg = lerp(bg, float3(.001, .0002, .004), 1 - smoothstep(.71, .81, bolt));
    bg += amber * exp(-abs(bolt - .96) * 15) * 3;
    float seed = floor(a * .955 + .13);
    float u = frac(a * .955 + .13) - .5 + .32 * (Jag(9 * r + seed * 17) - .5)
            + .1 * (Jag(32 * wave + seed * 11) - .5);
    float k = abs(u) * r;
    float fork = abs(u - (r - .29) * 1.22 - .054 * (Jag(36 * wave) - .5)) * r;
    k = min(k, fork + max(.29 - r, 0) + max(r - .53, 0));
    float pulse = .65 + .7 * Jag(seed * 21 + frame * .18);
    float offshoot = abs(u + .85 * (r - .46) + .11 * (Jag(wave * 31 + seed) - .5)) * r;
    k = min(k, offshoot + max(.42 - r, 0) + max(r - .71, 0));
    bg += pulse * (red * exp(-k * 96) * 1.9 + amber * exp(-k * 410) * 3);

    // Embers spread out along individual rays, leaving a short incandescent tail.
    float lane = a * 16;
    float id = floor(lane);
    float speed = Seed(id + 17);
    float head = .06 + .2 * Seed(id) + (t + .14) * (.28 + speed);
    float2 d = float2((r - head) * 38, (frac(lane) - .5) * r * 22);
    bg += float3(4, 1.6, .35) * exp(-dot(d,d)) * smoothstep(.16, .43, r);
    bg += amber * 1.7 * exp(-abs(d.y) * 3 - abs(d.x) * .55) * step(d.x, 0);
    float shards = Seed(floor(a * 48));
    bg += float3(2, 1.3, .54) * step(.89, shards) * step(.86, frac(a * 48)) * smoothstep(.15, .43, r);
    bg *= 1 - .58 * smoothstep(.39, 1.18, r);

    // Base pass coverage includes separate transformation meshes and weapons even with outlines off.
    uint mask = SceneStencil.Load(int3(i.pos.xy, 0)).g;
    float body = (mask & 2u) != 0 ? 1 : 0;
    float3 col = lerp(bg, scene * .96, body);
    float flash = exp(-r * 16) + exp(-r * (7 + 100 * abs(sin(a * 3 + 1.6))))
                + exp(-r * (6 + 180 * abs(sin(a * 5 - .2))));
    col += float3(4, 1.8, .52) * flash * (1 - .89 * body * smoothstep(.015, .095, r))
         * (1 - smoothstep(.18, .45, t));
    // Warm grazes on the fighters' silhouettes. The contact flash is local to the hit.
    float3 normal = SceneNormal(i.pos.xy);
    float rim = pow(saturate(1 - abs(normal.x)), 3) * step(.5, dot(normal, normal));
    col += body * rim * float3(.56, .22, .08) * (.72 + .28 * pulse);
    float pop = 1 - smoothstep(0, 6, frame);
    col += float3(3.2, 2.65, 1.95) * pop * exp(-r * 4.5) * (1 - .66 * body);
    col = lerp(col, scene, reveal);

    // Streaks parallel to the throw give way to the game's own smoke trail.
    float along = dot(p, dir);
    float across = dot(p, float2(-dir.y, dir.x));
    float band = floor(across * 93);
    float dash = frac(along * 1.25 - frame * .092 + Seed(band));
    float streak = smoothstep(.68, 1, dash) * step(.63, Seed(band + 63))
                 * (1 - smoothstep(.035, .28, abs(frac(across * 93) - .5)));
    col += kick * float3(2.4, 1.85, 1.18) * (.58 * exp(-r * 8) + streak * smoothstep(.16, .5, r) * (1 - body));
    return float4(col, 1);
}
