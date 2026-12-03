// (the port's own) The main menu's Festiversus picture come alive (`menuscene/holiday.rs`): one screen pass drawn over
// the background plane before the menu's translucency, so the fighter, the slants and the widgets stay in front. The
// picture is brightened round the village and kept dark where the menu's text lies; each window burns on its own,
// smoke climbs the painted plumes, the moon and the Reindog's heart glow softly, and snow falls the way the painted
// snow leans.
// Tex0: the picture. Params[0]: its left and top edges, its width and its height on the menu's 16:9 frame (pixels of
// 1920 x 1080). Params[1]: the depth past which a pixel is the background's (cm along the view).

#define SEED 0x51f15e5u

// The painted windows' places in the picture (uv) and their size beside the smallest ones'.
static const int WINDOWS = 26;
static const float3 WINDOW[WINDOWS] = {
    float3(0.6849, 0.4260, 1.0), float3(0.6911, 0.4363, 1.1), float3(0.6155, 0.4367, 0.9), float3(0.6411, 0.4370, 1.0),
    float3(0.6678, 0.4375, 1.0), float3(0.6268, 0.4376, 0.9), float3(0.6547, 0.4378, 1.0), float3(0.7191, 0.4631, 0.9),
    float3(0.7268, 0.4635, 1.0), float3(0.6928, 0.4652, 1.8), float3(0.6259, 0.4689, 1.0), float3(0.5921, 0.4693, 0.8),
    float3(0.6138, 0.4699, 1.0), float3(0.6681, 0.4810, 1.3), float3(0.6408, 0.4810, 1.2), float3(0.7453, 0.4943, 1.1),
    float3(0.7053, 0.4953, 1.1), float3(0.7288, 0.4953, 1.1), float3(0.6722, 0.5126, 1.0), float3(0.6888, 0.5129, 1.0),
    float3(0.6461, 0.5179, 1.2), float3(0.6362, 0.5180, 1.1), float3(0.6572, 0.5182, 1.1), float3(0.7619, 0.5214, 0.9),
    float3(0.7238, 0.5326, 0.8), float3(0.7405, 0.5328, 0.9),
};

// The painted plumes, bottom to top (uv).
static const int PLUME = 7;
static const float2 PLUMES[3][PLUME] = {
    { float2(0.6548, 0.4175), float2(0.6567, 0.3980), float2(0.6531, 0.3760), float2(0.6506, 0.3490),
      float2(0.6523, 0.3200), float2(0.6555, 0.2930), float2(0.6555, 0.2686) },
    { float2(0.7060, 0.4351), float2(0.7093, 0.4126), float2(0.7158, 0.3955), float2(0.7202, 0.3711),
      float2(0.7207, 0.3418), float2(0.7178, 0.3125), float2(0.7141, 0.2832) },
    { float2(0.7471, 0.4297), float2(0.7490, 0.4160), float2(0.7515, 0.4028), float2(0.7528, 0.3900),
      float2(0.7532, 0.3784), float2(0.7515, 0.3660), float2(0.7495, 0.3540) },
};

static const float3 MOON = float3(0.7505, 0.2600, 0.0880);
static const float2 HEART = float2(0.8600, 0.4945);

float Lum(float3 c) {
    return dot(c, float3(0.3, 0.59, 0.11));
}

// A hash of an integer cell and a salt, 0..1: good however long the menu stays up.
float HashI(int2 c, uint salt) {
    uint h = asuint(c.x) * 0x8da6b343u ^ asuint(c.y) * 0xd8163841u ^ salt * 0xcb1ab31fu;
    h ^= h >> 15;
    h *= 0x2c1b3c6du;
    h ^= h >> 12;
    h *= 0x297a2d39u;
    h ^= h >> 15;
    return float(h & 0xffffffu) / 16777216.0;
}

float N1(float t, float seed) {
    return Noise(float2(t, seed));
}

// A window's brightness now, about 0.55..1.25: a slow swell and a quick candle waver, both its own.
float Burn(int k) {
    float a = HashI(int2(k, 1), SEED), b = HashI(int2(k, 2), SEED);
    float slow = N1(Time * (0.16 + 0.22 * a) + a * 70, 3.1 + b * 50);
    float quick = N1(Time * (1.6 + 2.2 * b) + b * 90, 9.7 + a * 50);
    return 0.55 + 0.45 * slow + 0.25 * quick * smoothstep(0.35, 0.8, slow);
}

// The light of the windows at `p`: how much their panes burn (x), their glow in the air (y) and the light on the snow
// and the walls about them (z).
float3 Windows(float2 p) {
    float core = 0, halo = 0, pool = 0;
    if (any(abs(p - float2(0.677, 0.482)) > float2(0.17, 0.14))) {
        return 0;
    }
    [loop] for (int k = 0; k < WINDOWS; k++) {
        float2 d = p - WINDOW[k].xy;
        float s = WINDOW[k].z, on = Burn(k);
        // (the light lies on the ground: its pool is below the window and wider than tall)
        float2 g = (d - float2(0, 0.007)) * float2(1, 1.7);
        float dd = dot(d, d);
        core += on * exp(-dd / (s * 1.2e-5));
        halo += on * s * exp(-dd / 6.0e-5);
        pool += on * s * exp(-dot(g, g) / 4.0e-4);
    }
    return float3(core, halo, pool);
}

// The painted snow, which would stand still beside the falling one: each flake's place in the picture, half its width
// and half its length (uv), by their height, and the flakes that reach each of `BANDS` bands of the picture.
static const int FLAKES = 235;
static const float4 FLAKE[FLAKES] = {
    float4(0.9075, 0.2303, 0.00371, 0.00582), float4(0.6016, 0.2308, 0.00497, 0.00659),
    float4(0.5830, 0.2428, 0.00107, 0.00375), float4(0.5500, 0.2431, 0.00096, 0.00342),
    float4(0.4040, 0.2435, 0.00161, 0.00408), float4(0.4790, 0.2444, 0.00283, 0.00518),
    float4(0.2936, 0.2472, 0.00200, 0.00276), float4(0.3100, 0.2477, 0.00201, 0.00309),
    float4(0.4438, 0.2491, 0.00108, 0.00299), float4(0.5429, 0.2501, 0.00108, 0.00408),
    float4(0.4777, 0.2543, 0.00206, 0.00472), float4(0.5318, 0.2574, 0.00140, 0.00396),
    float4(0.3122, 0.2603, 0.00144, 0.00330), float4(0.2549, 0.2623, 0.00145, 0.00287),
    float4(0.3223, 0.2629, 0.00131, 0.00277), float4(0.4270, 0.2633, 0.00227, 0.00517),
    float4(0.6188, 0.2652, 0.00237, 0.00484), float4(0.3074, 0.2677, 0.00272, 0.00470),
    float4(0.2970, 0.2717, 0.00165, 0.00299), float4(0.8959, 0.2721, 0.00371, 0.00638),
    float4(0.6344, 0.2730, 0.00356, 0.00615), float4(0.4720, 0.2756, 0.00313, 0.00593),
    float4(0.8843, 0.2777, 0.00373, 0.00615), float4(0.6068, 0.2788, 0.00127, 0.00419),
    float4(0.5841, 0.2800, 0.00359, 0.00603), float4(0.2462, 0.2836, 0.00257, 0.00474),
    float4(0.3825, 0.2853, 0.00220, 0.00471), float4(0.2690, 0.2868, 0.00257, 0.00400),
    float4(0.6340, 0.2912, 0.00323, 0.00605), float4(0.5107, 0.2942, 0.00235, 0.00319),
    float4(0.5874, 0.2974, 0.00118, 0.00408), float4(0.4589, 0.2985, 0.00148, 0.00441),
    float4(0.4406, 0.2985, 0.00236, 0.00540), float4(0.5705, 0.2995, 0.00150, 0.00429),
    float4(0.6320, 0.2999, 0.00158, 0.00274), float4(0.5262, 0.3005, 0.00204, 0.00484),
    float4(0.4537, 0.3012, 0.00105, 0.00408), float4(0.4690, 0.3054, 0.00128, 0.00441),
    float4(0.4601, 0.3063, 0.00183, 0.00495), float4(0.4102, 0.3080, 0.00216, 0.00484),
    float4(0.8409, 0.3158, 0.00447, 0.00838), float4(0.3543, 0.3167, 0.00259, 0.00366),
    float4(0.6281, 0.3170, 0.00147, 0.00452), float4(0.2147, 0.3173, 0.00198, 0.00289),
    float4(0.3074, 0.3198, 0.00226, 0.00439), float4(0.8005, 0.3208, 0.00270, 0.00419),
    float4(0.6148, 0.3209, 0.00368, 0.00880), float4(0.4638, 0.3289, 0.00224, 0.00539),
    float4(0.4894, 0.3321, 0.00177, 0.00353), float4(0.6875, 0.3329, 0.00220, 0.00268),
    float4(0.5907, 0.3334, 0.00390, 0.00704), float4(0.5707, 0.3356, 0.00161, 0.00484),
    float4(0.8135, 0.3357, 0.00323, 0.00582), float4(0.8302, 0.3370, 0.00441, 0.00701),
    float4(0.7119, 0.3373, 0.00270, 0.00399), float4(0.8773, 0.3375, 0.00423, 0.00694),
    float4(0.8028, 0.3394, 0.00229, 0.00365), float4(0.4939, 0.3459, 0.00413, 0.00590),
    float4(0.8712, 0.3470, 0.00290, 0.00593), float4(0.5537, 0.3471, 0.00146, 0.00309),
    float4(0.8333, 0.3472, 0.00203, 0.00399), float4(0.5244, 0.3511, 0.00160, 0.00474),
    float4(0.8913, 0.3513, 0.00325, 0.00594), float4(0.8051, 0.3517, 0.00444, 0.00745),
    float4(0.4805, 0.3525, 0.00138, 0.00451), float4(0.6729, 0.3526, 0.00162, 0.00462),
    float4(0.7667, 0.3564, 0.00131, 0.00254), float4(0.7492, 0.3586, 0.00270, 0.00405),
    float4(0.5220, 0.3586, 0.00105, 0.00386), float4(0.2829, 0.3589, 0.00197, 0.00419),
    float4(0.5739, 0.3628, 0.00237, 0.00572), float4(0.9088, 0.3629, 0.00187, 0.00462),
    float4(0.5445, 0.3634, 0.00183, 0.00505), float4(0.7436, 0.3638, 0.00247, 0.00560),
    float4(0.2686, 0.3646, 0.00194, 0.00441), float4(0.7041, 0.3663, 0.00138, 0.00462),
    float4(0.5004, 0.3712, 0.00161, 0.00438), float4(0.6401, 0.3716, 0.00359, 0.00493),
    float4(0.5698, 0.3717, 0.00280, 0.00572), float4(0.7678, 0.3721, 0.00379, 0.00681),
    float4(0.3855, 0.3736, 0.00185, 0.00386), float4(0.3327, 0.3738, 0.00206, 0.00419),
    float4(0.9063, 0.3742, 0.00204, 0.00495), float4(0.8146, 0.3761, 0.00349, 0.00524),
    float4(0.2528, 0.3785, 0.00150, 0.00385), float4(0.7512, 0.3791, 0.00201, 0.00274),
    float4(0.6246, 0.3801, 0.00117, 0.00429), float4(0.4633, 0.3815, 0.00109, 0.00309),
    float4(0.8549, 0.3830, 0.00421, 0.00593), float4(0.5863, 0.3835, 0.00161, 0.00484),
    float4(0.6605, 0.3846, 0.00177, 0.00231), float4(0.5744, 0.3848, 0.00434, 0.00747),
    float4(0.7003, 0.3856, 0.00137, 0.00441), float4(0.2878, 0.3861, 0.00316, 0.00539),
    float4(0.6340, 0.3866, 0.00249, 0.00605), float4(0.9079, 0.3868, 0.00182, 0.00350),
    float4(0.2164, 0.3893, 0.00320, 0.00483), float4(0.7311, 0.3940, 0.00104, 0.00408),
    float4(0.6368, 0.3991, 0.00137, 0.00452), float4(0.3487, 0.4023, 0.00368, 0.00563),
    float4(0.4495, 0.4039, 0.00145, 0.00342), float4(0.5645, 0.4048, 0.00269, 0.00560),
    float4(0.4927, 0.4067, 0.00096, 0.00299), float4(0.5062, 0.4080, 0.00164, 0.00365),
    float4(0.4278, 0.4086, 0.00481, 0.00648), float4(0.5544, 0.4110, 0.00230, 0.00319),
    float4(0.7211, 0.4121, 0.00415, 0.00573), float4(0.2575, 0.4142, 0.00139, 0.00428),
    float4(0.2749, 0.4144, 0.00195, 0.00441), float4(0.5943, 0.4175, 0.00317, 0.00536),
    float4(0.5834, 0.4178, 0.00308, 0.00533), float4(0.8955, 0.4185, 0.00338, 0.00603),
    float4(0.2882, 0.4207, 0.00285, 0.00639), float4(0.5722, 0.4216, 0.00221, 0.00274),
    float4(0.8747, 0.4242, 0.00204, 0.00451), float4(0.7870, 0.4256, 0.00142, 0.00254),
    float4(0.7161, 0.4275, 0.00170, 0.00484), float4(0.4023, 0.4299, 0.00127, 0.00386),
    float4(0.1328, 0.4365, 0.00276, 0.00388), float4(0.3767, 0.4375, 0.00315, 0.00572),
    float4(0.5699, 0.4379, 0.00178, 0.00342), float4(0.8016, 0.4387, 0.00207, 0.00483),
    float4(0.5111, 0.4393, 0.00401, 0.00646), float4(0.5295, 0.4438, 0.00296, 0.00474),
    float4(0.4653, 0.4448, 0.00119, 0.00408), float4(0.9077, 0.4482, 0.00224, 0.00494),
    float4(0.6152, 0.4487, 0.00293, 0.00488), float4(0.6338, 0.4492, 0.00342, 0.00537),
    float4(0.4184, 0.4501, 0.00268, 0.00507), float4(0.3218, 0.4502, 0.00122, 0.00233),
    float4(0.2335, 0.4548, 0.00334, 0.00583), float4(0.8950, 0.4557, 0.00282, 0.00551),
    float4(0.8712, 0.4561, 0.00315, 0.00551), float4(0.6744, 0.4565, 0.00218, 0.00253),
    float4(0.5485, 0.4566, 0.00390, 0.00596), float4(0.2146, 0.4570, 0.00293, 0.00484),
    float4(0.2052, 0.4578, 0.00208, 0.00418), float4(0.3817, 0.4598, 0.00140, 0.00386),
    float4(0.5367, 0.4625, 0.00282, 0.00461), float4(0.7612, 0.4651, 0.00237, 0.00429),
    float4(0.7139, 0.4663, 0.00244, -0.00586), float4(0.2517, 0.4697, 0.00096, 0.00353),
    float4(0.2265, 0.4806, 0.00346, 0.00593), float4(0.3803, 0.4861, 0.00275, 0.00600),
    float4(0.2973, 0.4865, 0.00259, 0.00528), float4(0.1943, 0.4893, 0.00250, 0.00386),
    float4(0.2178, 0.4915, 0.00107, 0.00386), float4(0.2747, 0.4924, 0.00111, 0.00266),
    float4(0.3962, 0.4938, 0.00147, 0.00474), float4(0.3275, 0.4940, 0.00119, 0.00429),
    float4(0.2066, 0.4942, 0.00332, 0.00510), float4(0.6963, 0.4964, 0.00158, 0.00220),
    float4(0.3239, 0.4980, 0.00203, 0.00495), float4(0.6944, 0.5068, 0.00113, 0.00233),
    float4(0.1721, 0.5078, 0.00161, 0.00396), float4(0.6787, 0.5081, -0.00249, 0.00615),
    float4(0.3148, 0.5086, 0.00245, 0.00497), float4(0.3289, 0.5127, 0.00096, 0.00353),
    float4(0.9088, 0.5157, 0.00152, 0.00375), float4(0.5386, 0.5176, 0.00378, 0.00627),
    float4(0.3794, 0.5199, 0.00259, 0.00527), float4(0.4573, 0.5200, 0.00292, 0.00550),
    float4(0.2887, 0.5259, 0.00107, 0.00396), float4(0.3880, 0.5292, 0.00213, 0.00505),
    float4(0.8185, 0.5312, 0.00373, -0.00602), float4(0.6573, 0.5314, 0.00379, 0.00606),
    float4(0.3810, 0.5352, 0.00368, 0.00660), float4(0.7772, 0.5368, 0.00250, 0.00505),
    float4(0.5247, 0.5385, 0.00259, 0.00505), float4(0.6473, 0.5387, 0.00293, 0.00561),
    float4(0.7304, 0.5393, 0.00328, 0.00561), float4(0.5791, 0.5397, 0.00173, 0.00419),
    float4(0.2922, 0.5399, 0.00187, 0.00322), float4(0.3330, 0.5415, 0.00181, 0.00474),
    float4(0.8252, 0.5461, 0.00241, 0.00309), float4(0.4560, 0.5491, 0.00231, 0.00386),
    float4(0.4114, 0.5496, 0.00128, 0.00441), float4(0.4153, 0.5569, 0.00283, 0.00343),
    float4(0.8007, 0.5577, 0.00175, 0.00385), float4(0.6989, 0.5682, 0.00095, 0.00375),
    float4(0.5173, 0.5686, 0.00173, 0.00398), float4(0.6397, 0.5711, 0.00131, 0.00266),
    float4(0.4527, 0.5723, 0.00498, 0.01167), float4(0.7827, 0.5776, 0.00172, 0.00273),
    float4(0.5706, 0.5810, 0.00227, 0.00313), float4(0.8496, 0.5814, 0.00137, 0.00441),
    float4(0.9100, 0.5815, 0.00132, 0.00396), float4(0.9050, 0.5853, 0.00335, 0.00626),
    float4(0.5850, 0.5869, 0.00284, 0.00428), float4(0.6992, 0.5869, 0.00184, 0.00428),
    float4(0.8489, 0.5878, 0.00151, 0.00276), float4(0.2277, 0.5884, 0.00108, 0.00353),
    float4(0.8221, 0.5950, 0.00125, 0.00233), float4(0.3745, 0.5954, 0.00223, 0.00450),
    float4(0.8303, 0.5979, 0.00191, 0.00484), float4(0.7069, 0.5984, 0.00249, 0.00441),
    float4(0.2504, 0.5994, 0.00117, 0.00386), float4(0.4420, 0.5994, 0.00483, 0.00853),
    float4(0.7055, 0.6077, 0.00401, 0.00564), float4(0.7170, 0.6090, 0.00257, 0.00517),
    float4(0.8970, 0.6117, 0.00178, 0.00245), float4(0.8359, 0.6202, 0.00245, 0.00418),
    float4(0.5220, 0.6231, 0.00115, 0.00396), float4(0.8868, 0.6236, 0.00127, 0.00419),
    float4(0.1966, 0.6290, 0.00160, 0.00363), float4(0.7468, 0.6305, 0.00193, 0.00451),
    float4(0.8516, 0.6389, 0.00147, 0.00429), float4(0.7657, 0.6400, 0.00325, 0.00462),
    float4(0.6736, 0.6419, 0.00263, 0.00396), float4(0.4845, 0.6467, 0.00402, 0.00650),
    float4(0.8346, 0.6493, 0.00243, 0.00451), float4(0.8535, 0.6513, 0.00269, 0.00549),
    float4(0.5176, 0.6575, 0.00105, 0.00386), float4(0.8171, 0.6580, 0.00357, 0.00987),
    float4(0.4905, 0.6584, 0.00214, 0.00421), float4(0.2321, 0.6600, 0.00339, 0.00484),
    float4(0.6726, 0.6643, 0.00326, 0.00572), float4(0.5158, 0.6710, 0.00412, 0.00681),
    float4(0.2494, 0.6717, 0.00164, 0.00386), float4(0.6932, 0.6769, 0.00400, 0.00626),
    float4(0.2389, 0.6811, 0.00174, 0.00320), float4(0.4396, 0.6843, 0.00204, 0.00429),
    float4(0.2777, 0.6844, 0.00184, 0.00363), float4(0.7381, 0.6937, 0.00197, 0.00409),
    float4(0.6560, 0.6946, 0.00348, 0.00593), float4(0.6295, 0.6955, 0.00207, 0.00429),
    float4(0.2783, 0.7012, 0.00316, 0.00388), float4(0.8886, 0.7020, 0.00141, 0.00277),
    float4(0.4653, 0.7020, 0.00316, 0.00528), float4(0.6256, 0.7024, 0.00335, 0.00648),
    float4(0.5750, 0.7086, 0.00402, 0.00559), float4(0.3162, 0.7095, 0.00164, 0.00287),
    float4(0.6954, 0.7107, 0.00379, 0.00540), float4(0.5673, 0.7379, 0.00284, 0.00375),
    float4(0.5570, 0.7434, 0.00231, 0.00286),
};
static const int BANDS = 48;
static const float2 BAND_V = float2(0.23, 0.76);
static const int2 BAND[BANDS] = {
    int2(0, 6), int2(0, 12), int2(5, 21), int2(11, 25), int2(16, 29), int2(21, 37), int2(28, 47), int2(32, 47),
    int2(40, 56), int2(40, 64), int2(50, 70), int2(57, 80), int2(63, 92), int2(73, 97), int2(79, 102), int2(91, 109),
    int2(98, 115), int2(104, 123), int2(111, 128), int2(118, 137), int2(122, 141), int2(130, 143), int2(139, 146),
    int2(142, 153), int2(143, 160), int2(152, 162), int2(155, 168), int2(159, 174), int2(164, 178), int2(174, 183),
    int2(177, 184), int2(179, 192), int2(182, 198), int2(187, 200), int2(194, 204), int2(198, 206), int2(201, 210),
    int2(205, 214), int2(208, 218), int2(211, 220), int2(213, 223), int2(217, 230), int2(223, 233), int2(224, 233),
    int2(230, 233), int2(233, 235), int2(233, 235), int2(234, 235),
};

// The picture at `p` without its painted snow, as a factor on the picture: inside a flake, what lies on its two sides,
// blended across it (for a negative width what lies past its two ends, for a negative length the left side alone,
// where its sides are other shapes). All of them lean the same way.
float3 Unsnow(float2 p) {
    int band = int(floor((p.y - BAND_V.x) / (BAND_V.y - BAND_V.x) * BANDS));
    if (band < 0 || band >= BANDS) {
        return 1;
    }
    // (as sharp as the menu draws it)
    float lod = max(log2(4096 * 1920 / (Params[0].z * min(Screen.x, Screen.y * 16 / 9))), 0);
    float2 down = float2(0.4695, 0.8829), across = float2(0.8829, -0.4695);
    float3 by = 1;
    [loop] for (int k = BAND[band].x; k < BAND[band].y; k++) {
        float2 d = p - FLAKE[k].xy;
        float2 h = abs(FLAKE[k].zw) * float2(1.25, 1.12) + 0.0006;
        float2 q = float2(dot(d, across), dot(d, down)) / h;
        float out_ = max(abs(q.x), abs(q.y));
        [branch] if (out_ < 1) {
            bool ends = FLAKE[k].z < 0;
            float at = ends ? q.y : q.x;
            float2 side = ends ? down * h.y : across * h.x;
            float3 a = Tex0.SampleLevel(Clamp, p - side * (at + 1.05), 1).rgb;
            float3 b = Tex0.SampleLevel(Clamp, p - side * (at - 1.05), 1).rgb;
            float3 c = Tex0.SampleLevel(Clamp, p, lod).rgb;
            float t = FLAKE[k].w < 0 ? 0 : saturate(0.5 + 0.5 * at);
            float3 f = min(c, lerp(a, b, t));
            by = min(by, lerp(1, (f + 0.001) / (c + 0.001), 1 - smoothstep(0.88, 1, out_)));
        }
    }
    return by;
}

// How thick the moving smoke is at `p`: wisps climbing each painted plume, wider, fainter and swaying more higher up.
float Smoke(float2 p) {
    if (any(abs(p - float2(0.704, 0.35)) > float2(0.075, 0.1))) {
        return 0;
    }
    float all = 0;
    [loop] for (int k = 0; k < 3; k++) {
        float best = 1, at = 0, side = 0;
        [loop] for (int j = 0; j + 1 < PLUME; j++) {
            float2 a = PLUMES[k][j], e = PLUMES[k][j + 1] - a;
            float f = saturate(dot(p - a, e) / dot(e, e));
            float2 d = p - a - e * f;
            float l = length(d);
            if (l < best) {
                best = l;
                at = (j + f) / (PLUME - 1);
                side = d.x;
            }
        }
        float sway = (N1(Time * 0.13 + k * 7.3, at * 2.5 - Time * 0.1 + k) - 0.5) * 0.009 * at;
        float wide = lerp(0.0016, 0.0062, at);
        float x = (side - sway) / wide;
        float wisp = Fbm(float2(x * 0.7 + k * 13.1, at * 7 - Time * (0.2 + 0.05 * k)), 3);
        float ends = smoothstep(0.0, 0.06, at) * (1 - smoothstep(0.55, 1.0, at));
        all += exp(-x * x) * smoothstep(0.3, 0.75, wisp) * ends * (k == 2 ? 0.5 : 1);
    }
    return all;
}

// Falling snow at screen point `uv`: layers `from`..`to` of 9, far to near. Each lies on lanes along the fall, every
// lane with its own speed, so no layer moves as one sheet.
float Snow(float2 uv, int from, int to) {
    float2 s = (uv - 0.5) * float2(Screen.x * Screen.w, 1);
    float px = Screen.w;
    float sum = 0;
    [loop] for (int k = from; k < to; k++) {
        float fk = k / 8.0;
        // (the painted snow leans 28 degrees; each layer a little off it)
        float lean = 0.48 + 0.14 * (HashI(int2(k, 11), SEED) - 0.5);
        float2 down = float2(sin(lean), cos(lean));
        float gust = (N1(Time * 0.07 + k * 0.31, 5.3) - 0.5) * lerp(0.05, 0.30, fk);
        float cell = lerp(0.028, 0.30, fk * fk) * (0.9 + 0.2 * HashI(int2(k, 12), SEED));
        float2 q = float2(dot(s, float2(down.y, -down.x)) - gust, dot(s, down)) / cell + 37.7 * k;
        int lane = int(floor(q.x));
        float speed = lerp(0.030, 0.15, fk) * (0.75 + 0.5 * HashI(int2(lane, k), SEED + 1u));
        q.y -= Time * speed / cell + 19.0 * HashI(int2(lane, k), SEED + 2u);
        int2 ci = int2(lane, int(floor(q.y)));
        uint salt = SEED + 101u * uint(k);
        if (HashI(ci, salt) > lerp(0.55, 0.30, fk)) {
            continue;
        }
        float3 h = float3(HashI(ci, salt + 3u), HashI(ci, salt + 5u), HashI(ci, salt + 7u));
        float2 c = 0.5 + (h.xy - 0.5) * 0.44;
        c.x += 0.10 * sin(Time * (0.5 + 0.8 * h.z) + h.x * 40);
        float2 d = (frac(q) - c) * cell;
        float r = lerp(0.0011, 0.0100, fk * fk * fk) * (0.65 + 0.8 * h.z * h.z);
        r = max(r, px * 0.8);
        // (a little drawn out along the fall, as the painted ones are)
        d.y /= 1.25 + 0.5 * h.y;
        float e = dot(d, d) / (r * r);
        float soft = exp(-e * lerp(1.6, 0.9, fk));
        sum += soft * (0.35 + 0.65 * h.y) * lerp(0.75, 0.30, smoothstep(0.35, 1.0, fk));
    }
    return sum;
}

float4 HolidayMenu(ScreenIn i) : SV_Target {
    float3 scene = SceneColor(i.uv);
    if (SceneDepth(i.pos.xy) < Params[1].x) {
        return float4(scene, 1);
    }
    float2 frame = (i.uv - 0.5) * Screen.xy / min(Screen.x / 1920, Screen.y / 1080) + float2(960, 540);
    float2 p = (frame - Params[0].xy) / Params[0].zw;
    // What the painter lit, smoothly: the dark rim, whose noise must not show, stays as it is, and so does the side
    // the menu's text lies on.
    float lit = Lum(Tex0.SampleLevel(Clamp, p, 6).rgb);
    float lift = smoothstep(0.012, 0.11, lit) * lerp(0.25, 1.0, smoothstep(0.28, 0.58, p.x));
    float3 col = scene * Unsnow(p) * (1 + 0.85 * lift);
    // (a touch more colour in the lifted part)
    col = max(lerp(Lum(col), col, 1 + 0.12 * lift), 0);

    // The moon breathes: a wide halo round it, a little light on its face.
    float2 m = p - MOON.xy;
    float md = length(m) - MOON.z;
    float breath = 0.85 + 0.3 * N1(Time * 0.11, 2.7);
    col += float3(0.30, 0.36, 0.62) * 0.11 * breath * exp(-max(md, 0) * 24) * (md > 0 ? 1 : 0.5);

    col += float3(0.52, 0.62, 0.85) * 0.10 * Smoke(p);
    float3 win = Windows(p);
    // (a pane is yellow in the picture, the walls and the snow round it are blue)
    float pane = smoothstep(0.02, 0.20, min(scene.r, scene.g) - scene.b);
    col *= 1 + float3(1.25, 0.42, -0.22) * saturate(win.z * 0.34);
    col += float3(1.0, 0.50, 0.10) * win.x * (0.10 + 0.95 * pane);
    col += float3(1.0, 0.43, 0.09) * win.y * 0.13;

    // The heart over the Reindog: two soft beats, then a rest.
    float beat = frac(Time / 2.7);
    float pulse = exp(-pow((beat - 0.12) * 14, 2)) + 0.6 * exp(-pow((beat - 0.30) * 14, 2));
    float2 hd = p - HEART;
    col += float3(1.0, 0.32, 0.45) * (0.05 + 0.13 * pulse) * exp(-dot(hd, hd) / 1.6e-4);

    // The snow takes the light of the part of the picture it falls in front of.
    float flakes = saturate(Snow(i.uv, 0, 9));
    float glow = saturate(0.35 + lit * 3.2);
    col = lerp(col, float3(0.62, 0.72, 0.92) * glow, flakes * 0.8);

    // Dither: the dark sky is stored in few steps, which the lift would show as bands.
    float n = HashI(int2(i.pos.xy), SEED + uint(Time * 60)) + HashI(int2(i.pos.xy), SEED + 77u + uint(Time * 60)) - 1;
    col += n * (0.0012 + 0.006 * Lum(col));
    return float4(max(col, 0), 1);
}
