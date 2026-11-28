//! The port's own UI icons, which the build's icon set has no picture for: white flat glyphs on transparent drawn in
//! code, the size and stroke weight of the build's `ui_icons_*` (128 x 128, strokes about 14 texels), served by name
//! wherever a store picture of that name would be.

/// An open eye: the custom lobby's room code is shown.
pub const EYE: &str = "port_icon_eye";
/// An eye struck through: the room code is masked.
pub const EYE_OFF: &str = "port_icon_eye_off";

/// The side of every icon, as the build's `ui_icons_*` (128 x 128 with eight mips).
pub const SIZE: u32 = 128;

// The eye, in texels of the 128 square: an almond of two arcs meeting in points, a stroke as heavy as the build's
// lock, and a round iris inside it.
const EYE_HALF_W: f32 = 54.0;
const EYE_HALF_H: f32 = 37.0;
const STROKE: f32 = 14.0;
const IRIS: f32 = 18.0;
// The slash, corner to corner, and the clear space cut around it.
const SLASH_HALF_LEN: f32 = 62.0;
const SLASH_HALF_W: f32 = 7.0;
const SLASH_GAP: f32 = 7.0;

/// The stage select's time and weather picks (the port's own, `mvs_ui::menu::weather::time_icon` and `sky_icon`):
/// line glyphs in a thinner stroke than the eyes, as they are shown small in the screen's top bar. The map's own
/// time or sky: a disc half filled.
pub const WEATHER_DEFAULT: &str = "port_icon_weather_default";
/// A cloud struck through: nothing falls.
pub const WEATHER_CLEAR: &str = "port_icon_weather_clear";
/// The sun (the time pick Day).
pub const WEATHER_SUNNY: &str = "port_icon_weather_sunny";
/// The sun half set on the horizon.
pub const WEATHER_SUNSET: &str = "port_icon_weather_sunset";
/// A crescent moon.
pub const WEATHER_NIGHT: &str = "port_icon_weather_night";
/// A cloud with rain under it.
pub const WEATHER_RAIN: &str = "port_icon_weather_rain";
/// A cloud with a bolt through it.
pub const WEATHER_THUNDER: &str = "port_icon_weather_thunder";
/// A snowflake.
pub const WEATHER_SNOW: &str = "port_icon_weather_snow";
/// A mirror ball on its cable, a sparkle beside it (the hidden time pick Rave).
pub const WEATHER_RAVE: &str = "port_icon_weather_rave";
/// Two crossing shuffle arrows.
pub const WEATHER_RANDOM: &str = "port_icon_weather_random";
/// Every weather icon.
pub const WEATHER: [&str; 10] = [
    WEATHER_DEFAULT,
    WEATHER_CLEAR,
    WEATHER_SUNNY,
    WEATHER_SUNSET,
    WEATHER_NIGHT,
    WEATHER_RAIN,
    WEATHER_THUNDER,
    WEATHER_SNOW,
    WEATHER_RAVE,
    WEATHER_RANDOM,
];
/// A vertical soft edge (the port's own): white, transparent at the top to opaque at the bottom on an eased curve,
/// stretched over the stage select's shades.
pub const RAMP_V: &str = "port_ramp_v";

// The weather glyphs are drawn on a 24 unit square scaled to the 128 square about its middle; their stroke in units.
const UNIT: f32 = 5.0;
const LINE: f32 = 1.7;
// The segments a curve is cut into.
const CURVE_STEPS: usize = 32;

/// Whether `name` is one of the port's own icons.
pub fn is_port_icon(name: &str) -> bool {
    name == EYE || name == EYE_OFF || name == RAMP_V || WEATHER.contains(&name)
}

/// The icon `name`'s mips, largest first, each `SIZE >> i` square of RGBA8 (white, the coverage in alpha); None for a
/// name that is not the port's.
pub fn mips(name: &str) -> Option<Vec<Vec<u8>>> {
    let top = match name {
        EYE => raster(eye),
        EYE_OFF => raster(eye_off),
        RAMP_V => ramp(),
        _ if WEATHER.contains(&name) => {
            let glyph = weather_glyph(name);
            raster(|p| glyph.distance(p))
        }
        _ => return None,
    };
    let mut out = vec![top];
    let mut side = SIZE as usize;
    while side > 1 {
        let next = down(out.last().expect("a mip"), side);
        side /= 2;
        out.push(next);
    }
    Some(out)
}

/// Mip 0: every texel's coverage from the glyph's signed distance (negative inside), anti-aliased over one texel.
fn raster(sdf: impl Fn((f32, f32)) -> f32) -> Vec<u8> {
    let n = SIZE as usize;
    let mut px = vec![0u8; n * n * 4];
    for y in 0..n {
        for x in 0..n {
            let d = sdf((x as f32 + 0.5, y as f32 + 0.5));
            let a = (0.5 - d).clamp(0.0, 1.0);
            let o = (y * n + x) * 4;
            px[o..o + 3].fill(255);
            px[o + 3] = (a * 255.0).round() as u8;
        }
    }
    px
}

/// The next mip: each 2 x 2 texels' alpha averaged (the colour is white throughout).
fn down(px: &[u8], side: usize) -> Vec<u8> {
    let h = side / 2;
    let mut out = vec![255u8; h * h * 4];
    for y in 0..h {
        for x in 0..h {
            let a = |dx: usize, dy: usize| px[((2 * y + dy) * side + 2 * x + dx) * 4 + 3] as u32;
            out[(y * h + x) * 4 + 3] = ((a(0, 0) + a(1, 0) + a(0, 1) + a(1, 1) + 2) / 4) as u8;
        }
    }
    out
}

fn eye(p: (f32, f32)) -> f32 {
    let c = SIZE as f32 / 2.0;
    let (x, y) = (p.0 - c, p.1 - c);
    // Each lid an arc through the corners (±EYE_HALF_W, 0) and its peak (0, ∓EYE_HALF_H): its circle's radius and
    // centre on the far side of the middle.
    let r = (EYE_HALF_W * EYE_HALF_W + EYE_HALF_H * EYE_HALF_H) / (2.0 * EYE_HALF_H);
    let k = r - EYE_HALF_H;
    let upper = x.hypot(y - k) - r;
    let lower = x.hypot(y + k) - r;
    let almond = upper.max(lower);
    let outline = almond.max(-(almond + STROKE));
    let iris = x.hypot(y) - IRIS;
    outline.min(iris)
}

fn eye_off(p: (f32, f32)) -> f32 {
    let c = SIZE as f32 / 2.0;
    let (x, y) = (p.0 - c, p.1 - c);
    // top left to bottom right, at 45 degrees: u along the slash, v across it
    let s = std::f32::consts::FRAC_1_SQRT_2;
    let (u, v) = ((x + y) * s, (y - x) * s);
    let slash = rect(u, v, SLASH_HALF_LEN, SLASH_HALF_W);
    let gap = rect(u, v, SLASH_HALF_LEN + SLASH_GAP, SLASH_HALF_W + SLASH_GAP);
    eye(p).max(-gap).min(slash)
}

/// The signed distance to a rectangle of half sides `hu`, `hv` about the origin.
fn rect(u: f32, v: f32, hu: f32, hv: f32) -> f32 {
    let (qu, qv) = (u.abs() - hu, v.abs() - hv);
    qu.max(0.0).hypot(qv.max(0.0)) + qu.max(qv).min(0.0)
}

/// The soft edge's mip 0: alpha on a smoothstep from 0 in the top row to 255 in the bottom one, dithered by under one
/// step (a hash of the texel added before the floor) so a stretched ramp shows no bands.
fn ramp() -> Vec<u8> {
    let n = SIZE as usize;
    let mut px = vec![255u8; n * n * 4];
    for y in 0..n {
        let t = y as f32 / (n - 1) as f32;
        let v = t * t * (3.0 - 2.0 * t) * 255.0;
        for x in 0..n {
            let a = (v + noise(x as u32, y as u32)).floor().clamp(0.0, 255.0);
            px[(y * n + x) * 4 + 3] = a as u8;
        }
    }
    px
}

/// A value in [0, 1) hashed from a texel.
fn noise(x: u32, y: u32) -> f32 {
    let mut h = x.wrapping_mul(0x8da6_b343) ^ y.wrapping_mul(0xd816_3841);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    (h >> 8) as f32 / (1u32 << 24) as f32
}

/// A weather glyph: stroked polylines and a filled region, in units of the 24 square (y down, as the prototype's SVG).
struct Glyph {
    lines: Vec<Vec<(f32, f32)>>,
    fill: Option<fn((f32, f32)) -> f32>,
}

impl Glyph {
    fn new() -> Self {
        Glyph { lines: Vec::new(), fill: None }
    }

    fn line(mut self, pts: &[(f32, f32)]) -> Self {
        self.lines.push(pts.to_vec());
        self
    }

    fn path(mut self, path: Path) -> Self {
        self.lines.push(path.0);
        self
    }

    /// A circle's outline.
    fn circle(self, c: (f32, f32), r: f32) -> Self {
        let steps = CURVE_STEPS * 2;
        let pts: Vec<(f32, f32)> = (0..=steps)
            .map(|i| {
                let a = i as f32 / steps as f32 * std::f32::consts::TAU;
                (c.0 + r * a.cos(), c.1 + r * a.sin())
            })
            .collect();
        self.line(&pts)
    }

    /// The signed distance at `p` in texels of the 128 square.
    fn distance(&self, p: (f32, f32)) -> f32 {
        let c = SIZE as f32 / 2.0;
        let u = ((p.0 - c) / UNIT + 12.0, (p.1 - c) / UNIT + 12.0);
        let mut d = f32::MAX;
        for l in &self.lines {
            for w in l.windows(2) {
                d = d.min(segment(u, w[0], w[1]));
            }
        }
        let mut d = d - LINE / 2.0;
        if let Some(f) = self.fill {
            d = d.min(f(u));
        }
        d * UNIT
    }
}

/// A polyline built as an SVG path is, from absolute points.
struct Path(Vec<(f32, f32)>);

impl Path {
    fn at(p: (f32, f32)) -> Self {
        Path(vec![p])
    }

    fn last(&self) -> (f32, f32) {
        *self.0.last().expect("a start")
    }

    fn to(mut self, p: (f32, f32)) -> Self {
        self.0.push(p);
        self
    }

    fn close(self) -> Self {
        let first = self.0[0];
        self.to(first)
    }

    /// An SVG arc of equal radii to `p1`, `large` and `sweep` its flags; a radius short of the chord grows to it.
    fn arc(mut self, r: f32, large: bool, sweep: bool, p1: (f32, f32)) -> Self {
        let p0 = self.last();
        let (dx, dy) = (p1.0 - p0.0, p1.1 - p0.1);
        let len = dx.hypot(dy);
        let half = len / 2.0;
        let r = r.max(half);
        let h = (r * r - half * half).max(0.0).sqrt();
        let side = if large != sweep { 1.0 } else { -1.0 };
        let (nx, ny) = (-dy / len, dx / len);
        let c = ((p0.0 + p1.0) / 2.0 + side * h * nx, (p0.1 + p1.1) / 2.0 + side * h * ny);
        let a0 = (p0.1 - c.1).atan2(p0.0 - c.0);
        let mut a1 = (p1.1 - c.1).atan2(p1.0 - c.0);
        let tau = std::f32::consts::TAU;
        if sweep && a1 < a0 {
            a1 += tau;
        }
        if !sweep && a1 > a0 {
            a1 -= tau;
        }
        for i in 1..=CURVE_STEPS {
            let a = a0 + (a1 - a0) * i as f32 / CURVE_STEPS as f32;
            self.0.push((c.0 + r * a.cos(), c.1 + r * a.sin()));
        }
        self
    }

    /// A cubic Bezier to `p3`.
    fn cubic(mut self, p1: (f32, f32), p2: (f32, f32), p3: (f32, f32)) -> Self {
        let p0 = self.last();
        for i in 1..=CURVE_STEPS {
            let t = i as f32 / CURVE_STEPS as f32;
            let s = 1.0 - t;
            let (a, b, c, d) = (s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t);
            self.0.push((a * p0.0 + b * p1.0 + c * p2.0 + d * p3.0, a * p0.1 + b * p1.1 + c * p2.1 + d * p3.1));
        }
        self
    }
}

/// The distance from `p` to the segment `a`-`b`.
fn segment(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (ax, ay) = (p.0 - a.0, p.1 - a.1);
    let (bx, by) = (b.0 - a.0, b.1 - a.1);
    let l = bx * bx + by * by;
    let t = if l > 0.0 { ((ax * bx + ay * by) / l).clamp(0.0, 1.0) } else { 0.0 };
    (ax - bx * t).hypot(ay - by * t)
}

/// A cloud's outline as the prototype draws it: three bumps over a flat base at `base`, which `closed` draws.
fn cloud(base: f32, closed: bool) -> Path {
    let p = Path::at((7.2, base))
        .arc(4.2, false, true, (7.7, base - 8.4))
        .arc(5.4, false, true, (18.0, base - 6.8))
        .arc(3.4, false, true, (17.4, base));
    if closed { p.close() } else { p }
}

/// The weather glyphs, after the approved prototype's 24 unit line icons.
fn weather_glyph(name: &str) -> Glyph {
    let g = Glyph::new();
    match name {
        // the stage as it is: a disc half filled
        WEATHER_DEFAULT => {
            let mut g = g.circle((12.0, 12.0), 7.5).line(&[(12.0, 4.5), (12.0, 19.5)]);
            g.fill = Some(|u| ((u.0 - 12.0).hypot(u.1 - 12.0) - 7.5).max(12.0 - u.0));
            g
        }
        WEATHER_SUNNY => g
            .circle((12.0, 12.0), 4.2)
            .line(&[(12.0, 2.6), (12.0, 5.2)])
            .line(&[(12.0, 18.8), (12.0, 21.4)])
            .line(&[(2.6, 12.0), (5.2, 12.0)])
            .line(&[(18.8, 12.0), (21.4, 12.0)])
            .line(&[(5.4, 5.4), (7.2, 7.2)])
            .line(&[(16.8, 16.8), (18.6, 18.6)])
            .line(&[(5.4, 18.6), (7.2, 16.8)])
            .line(&[(16.8, 7.2), (18.6, 5.4)]),
        WEATHER_SUNSET => g
            .path(Path::at((6.5, 16.0)).arc(5.5, false, true, (17.5, 16.0)))
            .line(&[(2.6, 16.0), (21.4, 16.0)])
            .line(&[(6.0, 19.6), (18.0, 19.6)])
            .line(&[(12.0, 4.2), (12.0, 7.4)])
            .line(&[(4.9, 8.9), (6.9, 10.9)])
            .line(&[(19.1, 8.9), (17.1, 10.9)]),
        WEATHER_NIGHT => {
            g.path(Path::at((19.2, 14.4)).arc(8.0, false, true, (9.6, 4.8)).arc(8.0, true, false, (19.2, 14.4)))
        }
        // a closed cloud with a stroke from corner to corner through it, as the eye's slash
        WEATHER_CLEAR => g.path(cloud(15.6, true)).line(&[(4.6, 19.4), (19.4, 4.6)]),
        WEATHER_RAIN => g
            .path(cloud(14.6, true))
            .line(&[(8.6, 17.6), (7.6, 20.4)])
            .line(&[(12.4, 17.6), (11.4, 20.4)])
            .line(&[(16.2, 17.6), (15.2, 20.4)]),
        WEATHER_THUNDER => g.path(cloud(14.2, false)).line(&[(12.8, 11.6), (10.0, 16.2), (13.4, 16.2), (11.4, 20.8)]),
        WEATHER_SNOW => g
            .line(&[(12.0, 2.8), (12.0, 21.2)])
            .line(&[(4.0, 7.4), (20.0, 16.6)])
            .line(&[(20.0, 7.4), (4.0, 16.6)])
            .line(&[(9.6, 4.6), (12.0, 7.0), (14.4, 4.6)])
            .line(&[(9.6, 19.4), (12.0, 17.0), (14.4, 19.4)]),
        // a mirror ball: its rows and one meridian, the cable, a sparkle
        WEATHER_RAVE => {
            let steps = CURVE_STEPS * 2;
            let meridian: Vec<(f32, f32)> = (0..=steps)
                .map(|i| {
                    let a = i as f32 / steps as f32 * std::f32::consts::TAU;
                    (12.0 + 3.0 * a.sin(), 13.6 + 6.4 * a.cos())
                })
                .collect();
            g.circle((12.0, 13.6), 6.4)
                .line(&meridian)
                .line(&[(5.6, 13.6), (18.4, 13.6)])
                .line(&[(6.6, 10.2), (17.4, 10.2)])
                .line(&[(6.6, 17.0), (17.4, 17.0)])
                .line(&[(12.0, 2.8), (12.0, 7.2)])
                .path(
                    Path::at((19.4, 2.8))
                        .to((19.9, 4.6))
                        .to((21.4, 5.1))
                        .to((19.9, 5.6))
                        .to((19.4, 7.4))
                        .to((18.9, 5.6))
                        .to((17.4, 5.1))
                        .to((18.9, 4.6))
                        .close(),
                )
        }
        // random: two shuffle arrows crossing
        _ => g
            .path(Path::at((3.0, 7.4)).to((6.4, 7.4)).cubic((10.8, 7.4), (12.6, 16.6), (17.0, 16.6)).to((21.0, 16.6)))
            .path(Path::at((3.0, 16.6)).to((6.4, 16.6)).cubic((8.0, 16.6), (9.2, 15.4), (10.2, 13.8)))
            .path(Path::at((21.0, 7.4)).to((17.0, 7.4)).cubic((15.6, 7.4), (14.4, 8.4), (13.4, 9.8)))
            .line(&[(18.4, 4.8), (21.0, 7.4), (18.4, 10.0)])
            .line(&[(18.4, 14.0), (21.0, 16.6), (18.4, 19.2)]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Both icons are 128 square with a full mip chain down to one texel, white, and drawn: about the coverage of
    /// the build's lock (5536 texels of alpha in its 128 square), transparent at the border.
    #[test]
    fn the_eyes_are_drawn_at_the_build_icons_size() {
        for name in [EYE, EYE_OFF] {
            let m = mips(name).unwrap();
            assert_eq!(m.len(), 8, "{name}");
            for (i, px) in m.iter().enumerate() {
                let side = (SIZE >> i) as usize;
                assert_eq!(px.len(), side * side * 4, "{name} mip {i}");
            }
            let px = &m[0];
            assert!(px.chunks(4).all(|t| t[..3] == [255, 255, 255]), "{name}: white");
            let cover: f64 = px.chunks(4).map(|t| t[3] as f64 / 255.0).sum();
            assert!((3000.0..7000.0).contains(&cover), "{name}: coverage {cover}");
            let n = SIZE as usize;
            let border = (0..n).flat_map(|i| [i, (n - 1) * n + i, i * n, i * n + n - 1]);
            assert!(border.into_iter().all(|t| px[t * 4 + 3] == 0), "{name}: a clear border");
            // anti-aliased: partial coverage along the edges
            assert!(px.chunks(4).any(|t| t[3] > 0 && t[3] < 255), "{name}: soft edges");
        }
        assert!(mips("ui_icons_locked").is_none());
        assert!(is_port_icon(EYE) && is_port_icon(EYE_OFF) && !is_port_icon("ui_icons_locked"));
    }

    /// Every weather icon and the ramp are the port's, 128 square with a full mip chain.
    #[test]
    fn the_weather_icons_and_the_ramp_have_full_mips() {
        for name in WEATHER.iter().copied().chain([RAMP_V]) {
            assert!(is_port_icon(name), "{name}");
            let m = mips(name).unwrap();
            assert_eq!(m.len(), 8, "{name}");
            for (i, px) in m.iter().enumerate() {
                let side = (SIZE >> i) as usize;
                assert_eq!(px.len(), side * side * 4, "{name} mip {i}");
            }
        }
    }

    /// Each weather icon is drawn (neither empty nor full), white, soft edged and clear of a margin of 8 texels.
    #[test]
    fn the_weather_icons_are_drawn_inside_their_margin() {
        let n = SIZE as usize;
        for name in WEATHER {
            let px = &mips(name).unwrap()[0];
            assert!(px.chunks(4).all(|t| t[..3] == [255, 255, 255]), "{name}: white");
            let cover: f64 = px.chunks(4).map(|t| t[3] as f64 / 255.0).sum();
            assert!((800.0..8000.0).contains(&cover), "{name}: coverage {cover}");
            assert!(px.chunks(4).any(|t| t[3] > 0 && t[3] < 255), "{name}: soft edges");
            for y in 0..n {
                for x in 0..n {
                    if x.min(y).min(n - 1 - x).min(n - 1 - y) < 8 {
                        assert_eq!(px[(y * n + x) * 4 + 3], 0, "{name}: texel {x}, {y} in the margin");
                    }
                }
            }
        }
    }

    /// The ramp runs from 0 in its top row to 255 in its bottom one, each row's mean rising.
    #[test]
    fn the_ramp_rises_from_clear_to_opaque() {
        let n = SIZE as usize;
        let px = &mips(RAMP_V).unwrap()[0];
        let row = |y: usize| (0..n).map(|x| px[(y * n + x) * 4 + 3] as u32).collect::<Vec<_>>();
        assert!(row(0).iter().all(|&a| a == 0));
        assert!(row(n - 1).iter().all(|&a| a == 255));
        let sums: Vec<u32> = (0..n).map(|y| row(y).iter().sum()).collect();
        assert!(sums.windows(2).all(|w| w[0] <= w[1]), "{sums:?}");
    }

    /// `MVS_ICON_SHEET=<file.png>` writes a contact sheet of the weather icons and the ramp on the stage select's
    /// dark blue: at 128, their 32 mip drawn 4x, and the 32 mip 1:1. Nothing without it.
    #[test]
    fn icon_sheet() {
        let Ok(out) = std::env::var("MVS_ICON_SHEET") else { return };
        let names: Vec<&str> = WEATHER.iter().copied().chain([RAMP_V]).collect();
        let pad = 16usize;
        let cell = 128 + pad;
        let (w, h) = (pad + cell * names.len(), pad + cell * 2 + 32 + pad);
        let bg = [6u8, 8, 24];
        let mut img: Vec<u8> = (0..w * h).flat_map(|_| bg).collect();
        let mut put = |x: usize, y: usize, a: u8| {
            let o = (y * w + x) * 3;
            for (c, b) in img[o..o + 3].iter_mut().zip(bg) {
                *c = (b as u32 + (255 - b as u32) * a as u32 / 255) as u8;
            }
        };
        for (i, name) in names.iter().enumerate() {
            let m = mips(name).unwrap();
            let x0 = pad + i * cell;
            for y in 0..128 {
                for x in 0..128 {
                    put(x0 + x, pad + y, m[0][(y * 128 + x) * 4 + 3]);
                    put(x0 + x, pad + cell + y, m[2][((y / 4) * 32 + x / 4) * 4 + 3]);
                }
            }
            for y in 0..32 {
                for x in 0..32 {
                    put(x0 + x, pad + cell * 2 + y, m[2][(y * 32 + x) * 4 + 3]);
                }
            }
        }
        let file = std::fs::File::create(out).unwrap();
        let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
        enc.set_color(png::ColorType::Rgb);
        enc.write_header().unwrap().write_image_data(&img).unwrap();
    }
}
