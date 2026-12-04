//! (the port's own) The looks' noise on the CPU, in f32 as the shaders have it: a value that changes once a frame,
//! not across the picture, is made here once rather than in every pixel.

/// The HashI the looks' files share (`weather_snow.hlsl`, `holiday_menu.hlsl`): a hash of an integer cell and a
/// salt, 0..1.
pub(crate) fn hash_i(c: [i32; 2], salt: u32) -> f32 {
    #[allow(clippy::cast_sign_loss)]
    let mut h = (c[0] as u32).wrapping_mul(0x8da6_b343)
        ^ (c[1] as u32).wrapping_mul(0xd816_3841)
        ^ salt.wrapping_mul(0xcb1a_b31f);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297a_2d39);
    h ^= h >> 15;
    #[allow(clippy::cast_precision_loss)]
    let v = (h & 0x00ff_ffff) as f32;
    v / 16_777_216.0
}

/// HLSL's frac.
fn frac(x: f32) -> f32 {
    x - x.floor()
}

/// `look/prelude.hlsl` Hash.
fn hash(p: [f32; 2]) -> f32 {
    let mut p = [frac(p[0] * 123.34), frac(p[1] * 456.21)];
    let d = p[0] * (p[0] + 45.32) + p[1] * (p[1] + 45.32);
    p = [p[0] + d, p[1] + d];
    frac(p[0] * p[1])
}

/// `look/prelude.hlsl` Noise.
pub(crate) fn noise(p: [f32; 2]) -> f32 {
    let i = [p[0].floor(), p[1].floor()];
    let f = [p[0] - i[0], p[1] - i[1]];
    let u = f.map(|f| f * f * (3.0 - 2.0 * f));
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let a = lerp(hash(i), hash([i[0] + 1.0, i[1]]), u[0]);
    let b = lerp(hash([i[0], i[1] + 1.0]), hash([i[0] + 1.0, i[1] + 1.0]), u[0]);
    lerp(a, b, u[1])
}
