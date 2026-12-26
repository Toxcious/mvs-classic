// Host-owned unlit surfaces. Only their constants and images come from an emitter.
// View members follow view.rs. Scene depth is reversed Z.
cbuffer View : register(b0) {
    row_major float4x4 WorldToClip : packoffset(c4);
    float3 Up : packoffset(c61);
    float3 Right : packoffset(c62);
    float4 DepthTransform : packoffset(c65);
    float4 ViewSize : packoffset(c130);
    float Time : packoffset(c142.z);
};
cbuffer Surface : register(b1) {
    float4 A;
    float4 B;
    float4 C;
    float4 D;
    float4 Palette[5];
};
cbuffer Sprite : register(b2) {
    float4 LockRight : packoffset(c0);
    float4 LockDown : packoffset(c1);
    float4 Alignment : packoffset(c2);
    float4 Atlas : packoffset(c5);
    float4 Turn : packoffset(c8);
    float2 Pivot : packoffset(c9);
};
Texture2D Noise : register(t0);
Texture2D Cloud : register(t1);
Texture2D Mask : register(t2);
Texture2D Accent : register(t3);
Texture2D Detail : register(t4);
Texture2D Cutout : register(t5);
Texture2D Plume : register(t6);
Texture2D<float> SceneDepth : register(t7);
SamplerState Wrap : register(s0);

struct Fragment {
    float4 clip : SV_Position;
    float4 color : COLOR0;
    float4 params : TEXCOORD0;
    float2 uv : TEXCOORD1;
    float age : TEXCOORD2;
    float2 offset : TEXCOORD3;
    float3 frame : TEXCOORD4;
};

Fragment vertex(float3 p, float4 color, float4 params, float2 uv, float age) {
    Fragment f;
    f.clip = mul(float4(p,1), WorldToClip);
    f.color = color;
    f.params = params;
    f.uv = uv;
    f.age = saturate(age);
    f.offset = 0;
    f.frame = float3(uv,0);
    return f;
}

Fragment MeshVS(float3 p : ATTRIBUTE0, float2 uv : ATTRIBUTE4, float4 x : ATTRIBUTE8,
                float4 y : ATTRIBUTE9, float4 z : ATTRIBUTE10, float2 age : ATTRIBUTE12,
                float4 params : ATTRIBUTE13, float4 color : ATTRIBUTE14) {
    float4 pos = float4(p,1);
    return vertex(float3(dot(x,pos),dot(y,pos),dot(z,pos)), color, params, uv, age.y);
}

Fragment StripVS(float4 pos : ATTRIBUTE0, float4 uv : ATTRIBUTE3,
                 float4 color : ATTRIBUTE4, float4 params : ATTRIBUTE5) {
    return vertex(pos.xyz, color, params, uv.xy, pos.w);
}

Fragment SpriteVS(float4 pos : ATTRIBUTE0, float4 old : ATTRIBUTE1, float4 size : ATTRIBUTE2,
                  float4 color : ATTRIBUTE3, float2 corner : ATTRIBUTE4, float4 params : ATTRIBUTE5) {
    float2 d = size.xy * (corner + Pivot);
    float s,c;
    sincos(size.z * Turn.x + Turn.y, s, c);
    if (Alignment.y > 0) {
        float3 delta = pos.xyz - old.xyz;
        float2 motion = float2(dot(delta,Right), dot(delta,Up));
        if (dot(motion,motion) > 1e-8) {
            float2 dir = normalize(motion);
            s = dir.x;
            c = dir.y;
        }
    }
    float3 x = lerp(Right,LockRight.xyz,LockRight.w);
    float3 y = lerp(-Up,LockDown.xyz,LockDown.w);
    if (Alignment.z > 0) {
        float3 across = cross(LockRight.xyz,cross(Right,Up));
        if (dot(across,across) > 1e-8) {
            x = LockRight.xyz;
            y = normalize(across);
        }
    }
    float3 at = pos.xyz + (c*d.x - s*d.y)*x + (s*d.x + c*d.y)*y;
    float index = clamp(size.w,0,Atlas.x*Atlas.y-1);
    float next = min(floor(index)+1,Atlas.x*Atlas.y-1);
    float2 cells = float2(floor(index),next);
    float2 rows = floor(cells/Atlas.x);
    float2 columns = cells - rows*Atlas.x;
    float2 uv = (corner + float2(columns.x,rows.x))*Atlas.zw;
    Fragment f = vertex(at, color, params, uv, pos.w);
    f.offset = at.yz - pos.yz;
    f.frame = float3((corner + float2(columns.y,rows.y))*Atlas.zw,frac(index));
    return f;
}

// The particle Team parameter is an index in tenths, independent of the
// user's palette. The unassigned index keeps the authored color.
float3 team(float value) {
    int index = (int)round(saturate(value) * 10);
    if (index == 5) return 1;
    if (index == 9 || index == 6) return Palette[0].rgb;
    if (index == 10) return Palette[1].rgb;
    if (index == 7 || index == 1) return Palette[3].rgb;
    if (index == 4) return Palette[4].rgb;
    return Palette[2].rgb;
}

// Smooth threshold on a normalized noise field, including black texels.
float threshold(float field, float amount) {
    float t = saturate(1 - (1 - amount) / max(field, 1e-5));
    return t*t*(3 - 2*t);
}

float softDepth(Fragment f,float distance) {
    float z = SceneDepth.Load(int3(f.clip.xy,0));
    float behind = rcp(max(1e-8,z * DepthTransform.z - DepthTransform.w));
    return saturate((behind - rcp(f.clip.w)) / distance);
}

// Prevent HDR overflow from combinations of legal color curves and high
// gains, particularly the edge falloff exponent on bright masks.
float4 layer(float3 rgb, float alpha) {
    return float4(clamp(rgb,0,60000), saturate(alpha));
}

float4 ScrollPS(Fragment f) : SV_Target {
    float2 uv = f.uv * A.xy + Time * A.zw;
    float noise = Noise.Sample(Wrap,uv).r;
    float height = saturate(1 - f.uv.y);
    float light = B.x * pow(height,B.y) * noise;
    float reveal = threshold(noise,pow(height,B.z) - f.params.x);
    float soft = softDepth(f,B.w);
    return layer(light * team(f.params.w) * f.color.rgb, reveal * soft);
}

float4 TrailPS(Fragment f) : SV_Target {
    float u = saturate(f.uv.x);
    float root = sqrt(u);
    float2 noiseUV = float2(u*root, f.uv.y) * A.xy + Time * A.zw;
    float2 cloudUV = float2(root, f.uv.y) * B.xy + Time * B.zw;
    float field = pow(saturate(Noise.Sample(Wrap,noiseUV).r), C.x);
    float weight = threshold(field, saturate(pow(saturate(1 - f.age),C.y) + C.z));
    float mask = Mask.Sample(Wrap,float2(f.uv.y,1-u)).r * Cloud.Sample(Wrap,cloudUV).r;
    float3 rgb = lerp(f.color.rgb * D.rgb, team(f.params.w)*D.w, weight*weight);
    return layer(rgb, saturate(weight * mask * f.color.a));
}

// The first cell supplies the back and the shared silhouette. Parameter X
// selects a front cell in row-major order, wrapping once per unit.
float4 TilesPS(Fragment f, bool front : SV_IsFrontFace) : SV_Target {
    float index = min(floor(frac(f.params.x)*A.x*A.y), A.x*A.y-1);
    float row = floor(index/A.x);
    float2 tile = float2(index-row*A.x, row);
    float4 back = Noise.Sample(Wrap, f.uv/A.xy);
    float3 face = Noise.Sample(Wrap, (f.uv+tile)/A.xy).rgb;
    return layer((front ? face : back.rgb)*f.color.rgb, back.a*f.color.a);
}

float4 TintPS(Fragment f) : SV_Target {
    float2 texel = lerp(Noise.Sample(Wrap,f.uv).rg,Noise.Sample(Wrap,f.frame.xy).rg,f.frame.z);
    float mask = lerp(texel.r,texel.g,A.y);
    float3 rgb = lerp(A.xxx, f.color.rgb, mask) * team(f.params.w);
    return layer(rgb, saturate(mask * f.color.a));
}

float4 SweepPS(Fragment f) : SV_Target {
    float mask = Noise.Sample(Wrap, saturate(f.uv + float2(f.params.x,0))).r;
    float field = Cloud.Sample(Wrap,f.uv*A.xy).g;
    float reveal = smoothstep(0,1,2*f.params.y-field);
    float tail = saturate(1-f.uv.x);
    float3 rgb = team(f.params.w)*lerp(0.2.xxx,f.color.rgb,mask+2*pow(tail,4));
    float alpha = mask*reveal*f.color.a*pow(tail,A.z)*A.w;
    return layer(rgb, alpha*(B.x>0 ? softDepth(f,B.x) : 1));
}

float4 DoubleSweepPS(Fragment f) : SV_Target {
    float2 uv = f.uv + f.params.x;
    float strand = Noise.Sample(Wrap, saturate((uv-float2(.2,0))*A.xy)).r;
    float warp = Cloud.Sample(Wrap,f.uv).g;
    float band = Mask.Sample(Wrap,saturate((uv+warp*A.z)*float2(.5,1))).g;
    float tail = saturate(1-f.uv.x);
    float light = (strand+band)*tail*tail*3;
    float edge = tail*f.uv.x;
    return layer(team(f.params.w)*f.color.rgb*light*light,band*edge*edge*f.color.a*A.w);
}

float4 EdgePS(Fragment f) : SV_Target {
    float2 uv = (f.uv + float2(f.params.x,0)) * A.xy + float2(0,f.params.y);
    float mask = Noise.Sample(Wrap,clamp(uv,0.01,0.99)).r;
    float u = saturate(f.uv.x);
    float opacity = pow(saturate(u*(1-u)),A.z) * A.w * mask * f.color.r;
    return layer(mask.xxx,saturate(opacity));
}

float4 SmokePS(Fragment f) : SV_Target {
    float2 uv = f.uv + float2(0,f.params.y);
    float2 channels = lerp(Noise.Sample(Wrap,uv).rg,Noise.Sample(Wrap,f.frame.xy + float2(0,f.params.y)).rg,f.frame.z);
    float mask = lerp(channels.r,channels.g,D.x);
    float field = lerp(Cloud.Sample(Wrap,f.uv*A.xy+Time*A.zw).g,
                       Cloud.Sample(Wrap,f.frame.xy*A.xy+Time*A.zw).g, f.frame.z);
    float opacity = threshold(mask*field, saturate(pow(saturate(mask),B.x)*B.y) - f.params.x);
    float3 palette = team(f.params.w);
    float3 base = lerp(palette,C.rgb,C.w)*B.w;
    float3 highlight = lerp(palette,1.0.xxx,C.w)*f.color.rgb;
    float3 rgb = lerp(base,highlight,mask*saturate(2*field-0.5));
    float soft = softDepth(f,B.z);
    return layer(rgb,opacity*f.color.a*soft);
}

float4 StreakPS(Fragment f) : SV_Target {
    float2 uv = (f.uv + float2(f.params.x,0)) * A.xy + float2(0,f.params.y);
    float2 accent = float2(f.uv.x + f.params.x + B.x, f.uv.y * A.y - 0.1);
    float mask = Noise.Sample(Wrap,clamp(uv,0.01,0.99)).r;
    float gleam = sqrt(saturate(Cloud.Sample(Wrap,clamp(accent,0.01,0.99)).g));
    float u = saturate(f.uv.x);
    float ramp = u*(1-u);
    float edge = pow(saturate(1-u),6) * (pow(2*saturate(mask),A.z) + gleam);
    float3 rgb = team(f.params.w) * lerp(B.yyy,f.color.rgb,edge);
    return layer(rgb,saturate((gleam+mask) * f.color.r * ramp*ramp * A.w));
}

// Turbulence scrolls in the sprite's vertical plane, independent of atlas UVs.
float4 FogPS(Fragment f) : SV_Target {
    float2 local = f.offset * A.xy;
    float gust = Noise.Sample(Wrap,local + A.zw*Time).r;
    float density = min(0.4,Cloud.Sample(Wrap,local + B.xy*Time).g);
    float weight = 5 * (gust*density) * (gust*density);
    float3 rgb = lerp(team(f.params.w)*B.w,f.color.rgb,weight);
    float mask = Mask.Sample(Wrap,f.uv + gust*C.z).r;
    float cutout = Accent.Sample(Wrap,(f.uv-0.5)/clamp(f.params.y,0.01,10)+0.5).g;
    float alpha = pow(saturate(mask),C.x)*C.y*cutout*Detail.Sample(Wrap,f.uv).g;
    return layer(rgb,saturate(alpha*f.color.a*softDepth(f,B.z)));
}

float4 BurstPS(Fragment f) : SV_Target {
    float2 p = (f.uv-0.5)*4;
    float angle = atan2(p.y,abs(p.x)<1e-6 ? 1e-6 : p.x) / 6.2831853;
    float wave = Noise.Sample(Wrap,float2(frac(angle)*3,length(p)*0.5-Time*0.5)).r;
    float pulse = Cloud.Sample(Wrap,f.uv+0.1*wave).g;
    float mask = Mask.Sample(Wrap,f.uv).g;
    float2 local = f.offset*A.xy;
    float gust = Noise.Sample(Wrap,local + A.zw*Time).r;
    float density = min(0.4,Accent.Sample(Wrap,local + B.xy*Time).g);
    float weight = 5 * (gust*density) * (gust*density);
    float3 rgb = lerp(team(f.params.w)*f.color.rgb*(1-pulse*mask*mask),weight.xxx,f.params.y);
    float cutout = Cutout.Sample(Wrap,(f.uv-0.5)/max(0.001,f.params.x)+0.5).r;
    float ring = (1-5*cutout)*pulse*Detail.Sample(Wrap,f.uv).g*10*softDepth(f,B.z);
    float plume = pow(saturate(Plume.Sample(Wrap,f.uv+0.1*gust).r),1.2);
    return layer(rgb,saturate(lerp(ring,plume,f.params.y)*f.color.a));
}

float4 WispyPS(Fragment f) : SV_Target {
    float mask = Noise.Sample(Wrap,f.uv).g;
    float field = Cloud.Sample(Wrap,lerp(f.uv,mask.xx,f.params.x)+A.y*f.params.z).r;
    float weight = smoothstep(0,1,field-f.params.y);
    float alpha = f.color.a * weight * Mask.Sample(Wrap,f.uv).r;
    return layer(f.color.rgb*weight,saturate(alpha*softDepth(f,A.x)));
}

float4 ShadowPS(Fragment f) : SV_Target {
    float field = Noise.Sample(Wrap, f.uv + Time*A.zw).r;
    float mask = Cloud.Sample(Wrap,f.uv*A.xy + B.xy + field*B.z).r;
    float3 rgb = team(f.params.w)*f.color.rgb*mask*B.w;
    float alpha = field*field*mask*f.color.a*C.x*softDepth(f,C.y);
    return layer(rgb, alpha);
}

float4 FlamePS(Fragment f) : SV_Target {
    float2 uv = lerp(f.offset, f.uv, D.x);
    float field = Noise.Sample(Wrap,uv*A.xy+Time*A.zw).g;
    float density = Cloud.Sample(Wrap,uv*B.xy+Time*B.zw + (1-field)*C.x).g;
    float shape = Mask.Sample(Wrap,f.uv).g;
    float weight = threshold(field,shape-f.params.x);
    float intensity = pow(saturate(D.y*density*weight),1.1);
    float3 rgb = team(f.params.w)*lerp(C.yyy,f.color.rgb,intensity);
    float opacity = weight*pow(saturate(density),0.9)*C.z*softDepth(f,C.w)*f.color.a;
    return layer(rgb, opacity);
}

Fragment OverlayVS(float4 pos : ATTRIBUTE0, float4 size : ATTRIBUTE2, float4 color : ATTRIBUTE3,
                   float2 corner : ATTRIBUTE4, float4 params : ATTRIBUTE5) {
    float index = floor(clamp(size.w,0,Atlas.x*Atlas.y-1));
    float row = floor(index/Atlas.x);
    float2 uv = (corner + float2(index-row*Atlas.x,row))*Atlas.zw;
    Fragment f = vertex(pos.xyz,color,params,uv,pos.w);
    float scale = min(ViewSize.x,ViewSize.y)/1080;
    float2 pixels = (f.clip.xy/max(f.clip.w,1e-6)*float2(0.5,-0.5)+0.5)*ViewSize.xy;
    float2 draw = round(pixels + scale*A.zw) + (corner-0.5)*scale*A.xy;
    f.clip.xy = (draw*ViewSize.zw-0.5)*float2(2,-2)*f.clip.w;
    return f;
}

float4 RgbaPS(Fragment f) : SV_Target {
    float4 rgba = lerp(Noise.Sample(Wrap,f.uv), Noise.Sample(Wrap,f.frame.xy), f.frame.z) * f.color;
    return layer(rgba.rgb,rgba.a);
}

float4 ContactPS(Fragment f) : SV_Target {
    float light = Noise.Sample(Wrap, f.uv + A.xy * Time).g;
    float coverage = Cloud.Sample(Wrap,f.uv).r * Mask.Sample(Wrap,f.uv).g;
    float rim = pow(saturate(coverage),A.z)*2;
    float3 tint = team(f.params.w)*f.color.rgb*light*saturate(rim);
    return layer(lerp(tint,A.www,saturate(rim-1)), coverage * f.color.a * (1-softDepth(f,B.x)));
}

float4 ArcPS(Fragment f) : SV_Target {
    float noise = Noise.Sample(Wrap,float2(f.uv.x*A.x+Time*A.y,f.uv.y)).r;
    float2 uv = float2(f.uv.y,f.uv.x+f.params.x)*B.xy + B.zw;
    float mask = Cloud.Sample(Wrap,uv + noise*A.z).r;
    float tail = saturate(1-f.uv.x);
    float amount = pow(saturate(mask),A.w)*C.x*pow(tail,C.y);
    float3 rgb = team(f.params.w)*lerp(C.zzz,f.color.rgb,amount);
    return layer(rgb, mask*mask*f.color.a*f.uv.x*tail*C.w);
}

float4 SpikePS(Fragment f) : SV_Target {
    float field = Noise.Sample(Wrap,f.uv).g;
    float weight = saturate(2*field-0.5)*(1-f.uv.y*A.x);
    float3 rgb = team(f.params.w)*lerp(A.yyy,f.color.rgb,weight);
    return layer(rgb,field*(1-f.uv.y)*A.z*f.color.a);
}