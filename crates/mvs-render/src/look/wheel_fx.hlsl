// Chaos Wheel combat windows. Params[0..4] hold each pulse's origin in UE Y,Z (cm), age (s)
// and effect number from world/wheel_combat.rs. Params[4..8] follow the matching fighters.
// Tex0 is T_Shockwave00 and Tex1 is T_RingGraphic_01. Both use the red mask.

float2 project(float2 yz) {
    return ScreenUV(float3(0, yz) - CameraOrigin.xyz) * Screen.xy;
}

float2 rot(float2 p, float a) {
    float2 u = float2(cos(a), sin(a));
    return float2(dot(p, float2(u.x, -u.y)), dot(p, u.yx));
}

float fill(float d) {
    return saturate(0.5 - d / max(fwidth(d), 0.001));
}

float ring(float d, float r, float w) {
    return fill(abs(d - r) - w);
}

float spark(float2 p) {
    p = abs(p);
    return fill(p.x + p.y + 3.5 * min(p.x, p.y) - 1.);
}

float plusMark(float2 p) {
    p = abs(p);
    return fill(max(max(p.x, p.y) - 1, min(p.x, p.y) - 0.345));
}

static const float3 ink = float3(.009, .005, .033);
static const float3 mint = float3(.07, 1.65, .43);
static const float3 sun = float3(3.2, 1.34, .08);
static const float3 snow = float3(3.8, 3.8, 3.8);
static const float3 ember = float3(2.6, .18, .018);
static const float3 azure = float3(.015, .83, 2.3);
static const float3 lilac = float3(.85, .18, 2.0);

float3 gems(float3 c, float2 p, float age, float3 col, bool heal) {
    if (age < 0 || age > .65) return c;
    [unroll] for (int j = 0; j < 5; j++) {
        float a = j * 1.257 + 1.25;
        float t = saturate((age - .027 * j) / .5);
        float2 delta = float2(cos(a), sin(a)) * (61 + 68 * t) - float2(0, 65 * t * t);
        float2 v = rot(p - delta, .24 - .48 * t) / (max(.05, sin(t * 3.14159)) * (j % 2 == 0 ? 14. : 10.));
        float s = heal && j % 2 == 0 ? plusMark(v) : spark(v);
        c = lerp(c, col, s);
        c += exp2(-dot(v, v) * .9) * col * .36;
    }
    return c;
}

// The boundary reaches its full extent in 0.19s. Keep the centre clear.
float3 burst(float3 c, float2 v, float age, bool defend) {
    if (age < 0 || age > .47) return c;
    age = max(0., age - .047);
    float u = saturate(age / .145);
    float r = 1 - .78 * (1. - u) * (1. - u);
    float vanish = 1. - smoothstep(.15, .43, age);
    float2 q = v / r;
    float d = length(q);
    float a = atan2(q.y, q.x + .00001);
    float3 col = defend ? azure : ember;
    float3 hot = defend ? float3(1.3, 3.6, 4.0) : float3(4., 1.9, .13);
    float teeth = abs(frac(a * 3.18310 + .08) - .5) * 2;
    float wav = sin(a * 8. + age * 12.) * .012 + sin(a * 19. - age * 9.) * .008;
    float radial = d + wav * (defend ? .3 : 1.);
    float face = Tex0.SampleLevel(Clamp, .5 + rot(q, age * .45) * .44, 0).r;
    float inner = Tex1.SampleLevel(Clamp, .5 + rot(q, -age * 1.25) * .59, 0).r;
    float f = 1. - smoothstep(.07, .31, age);
    float edge = abs(radial - 1.);
    float cut = defend ? 1. : smoothstep(.05, .4, teeth);
    float streak = fill(abs(radial - .97) - .035 - .09 * pow(teeth, 6.)) * cut;
    c = lerp(c, ink, vanish * .82 * fill(edge - .041));
    c = lerp(c, col, vanish * (.78 * fill(edge - .026)));
    c = lerp(c, hot, vanish * fill(edge - .011) * (.4 + .6 * cut));
    c += col * vanish * (.12 * exp2(-edge * 19) + inner * .24 + face * face * .21);
    c += f * (col * (streak * .67 + face * .65) + hot * streak * .12);
    // Seeds for the flecks which fly away from the contact.
    float n = (a / 6.283185 + .5) * 32.;
    float k = Hash(float2(floor(n), 1));
    float off = length(v) - (.48 + .43 * k + age * (1.9 - .88 * k));
    float tip = abs(frac(n) - .5) * 8.2 + abs(off) / (.037 + k * .168);
    c = lerp(c, lerp(col, hot, .6), vanish * fill(tip - 1.) * step(.23, k));
    return c;
}

float3 shellFX(float3 c, float2 v, float age) {
    if (age < 0. || age > .75) return c;
    float f = 1. - smoothstep(.59, .75, age);
    float d = length(v);
    float a = atan2(v.y, v.x + .00001);
    float r = 1. + .037 * cos(8. * age);
    float gate = .53 + .47 * sin(a * 4. + age * 15.);
    float lit = pow(saturate(d), 6.) * .11;
    c = lerp(c, c * .71 + azure * lit, fill(d - r) * f);
    c += azure * ring(d, r, .014) * f * (.36 + gate);
    c += float3(.88, 1.3, 1.6) * ring(d, r - .06, .011) * gate * gate * f;
    return c;
}

float3 ribbon(float3 c, float2 px, float2 from, float2 to, float age) {
    if (age < 0 || age > .7) return c;
    [unroll] for (int k = 0; k < 3; k++) {
        float t = (age - .05 * k) / .38;
        float h = saturate(t);
        float2 peak = (from + to) * .5 + float2(-65. + 65. * k, -195. - 37. * (k % 2));
        float w = sin(h * 3.14159);
        [unroll] for (int j = 0; j < 12; j++) {
            float u = saturate(t - float(j) * .016);
            float2 at = lerp(lerp(from, peak, u), lerp(peak, to, u), u);
            float2 delta = (px - at) / (1. - float(j) * .071);
            float d = length(delta);
            float alpha = (1. - smoothstep(.85, 1.16, t)) * (1. - float(j) * .06);
            if (j == 0) {
                c = lerp(c, ink, fill(d - 12.) * w);
                c = lerp(c, mint, fill(d - 10.) * w);
                c = lerp(c, ink, plusMark(rot(delta, -.14) / 6.) * w);
                c += mint * .44 * exp2(-d * d / 200.) * w;
            } else {
                c += mint * alpha * fill(d - 4.1) * .34 * saturate(u * 25.);
            }
        }
    }
    return c;
}

float3 pulse(float3 c, float2 px, float4 data, float2 target) {
    float age = data.z;
    float mode = data.w;
    float2 body = project(target);
    float2 origin = project(data.xy);
    float units = max(1., length(project(data.xy + float2(350., 0.)) - origin));
    float2 pix = px * 720. / Screen.y;
    // Leave room for the arcing health tokens and for flecks beyond the blast radius.
    float margin = max(1.86 * units, 245. * Screen.y / 720.);
    [branch] if (any(px < min(body, origin) - margin) || any(px > max(body, origin) + margin)) return c;
    if (mode == 1.) {
        c = gems(c, (px - body) * 720. / Screen.y, age, mint, true);
        float t = saturate(age / .37);
        float2 p = rot((px - origin) / units, t * 1.4);
        float a = atan2(p.y, p.x + .00001);
        float end = frac(a * .31830988);
        float r = .25 + .4 * t;
        float w = .053 * end;
        float head = abs(length(p) - r);
        float d = max(head - w, (.24 - end) * .26);
        float2 v = abs(p);
        float tip = max(abs(v.x - r) + .68 * v.y - .095, max(v.y - .115, p.x * p.y));
        float alpha = 1. - smoothstep(.13, .36, age);
        c = lerp(c, float3(2.6, .045, .36), fill(min(d, tip)) * alpha);
        c += snow * fill(d + .019) * alpha * .56;
    }
    if (mode == 2. || mode == 3.) {
        bool defense = mode == 3.;
        c = burst(c, (px - origin) / units, age, defense);
        if (defense) c = shellFX(c, (px - body) / (units * .446), age);
    }
    if (mode == 4.) {
        c = ribbon(c, pix, origin * 720. / Screen.y, body * 720. / Screen.y, age);
        c = gems(c, (px - body) * 720. / Screen.y, age - .31, mint, true);
        if (age < .21) c += lilac * ring(length((px - origin) / units), .16 + age * 1.3, .018) * (1. - age / .21);
    }
    if (mode == 5.) {
        if (age>=0 && age < .48) {
            float2 p = (px - origin) / units;
            float d = length(p);
            float a = atan2(p.y, p.x + .0001) / 6.283185;
            float f = saturate(age / .22);
            float z = frac(a * 7. + .06);
            float cut = abs(z - .5);
            float fade = 1. - smoothstep(.095, .41, age);
            float ray = fill(cut - .31 + .317 * d) * fill(d - .59 - .5 * f) * smoothstep(.19, .41, d - .56 * f);
            c = lerp(c, ember, ray * fade);
            c += sun * ray * fade * fill(cut - .17 + .165 * d) * 1.3;
            c += sun * ring(d, .38 + .67 * f, .018) * fade * .9;
            c = gems(c, p * 206., age, sun, false);
        }
    }
    return c;
}

float4 Combat(ScreenIn i) : SV_Target {
    float3 c = SceneColor(i.uv);
    [loop] for (int k = 0; k < 4; ++k) {
        if (Params[k].w == 0.) break;
        c = pulse(c, i.pos.xy, Params[k], Params[k + 4].xy);
    }
    return float4(c, 1.);
}
