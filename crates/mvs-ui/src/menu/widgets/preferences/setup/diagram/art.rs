//! Controller silhouettes in local Slate units. Mirror each grip across the centre line.
//! A one pixel coverage ramp keeps edges smooth at the current menu scale.
use crate::bundle::Rgba;
use crate::controllers::Model;
use crate::element::MeshVertex;
use std::f64::consts::TAU;

pub(super) type Point = [f64; 2];
pub(super) const INK: u32 = 0x0b1021;
pub(super) const DARK: u32 = 0x1b213a;
pub(super) const RIM: u32 = 0x596494;
pub(super) const MINT: u32 = 0x75e3dd;
pub(super) const YELLOW: u32 = 0xffc526;
pub(super) const LIGHT: u32 = 0xf0f6ff;

pub(super) fn rgb(c: u32) -> Rgba {
    let channel = |shift: u32| (((c >> shift) & 255) as f64 / 255.).powf(2.2);
    [channel(16), channel(8), channel(0), 1.]
}

pub(super) struct Art {
    pub matrix: [f64; 6],
    pub quads: Vec<[MeshVertex; 4]>,
}

impl Art {
    pub fn vertex(&self, [x, y]: Point, color: Rgba) -> MeshVertex {
        let m = self.matrix;
        MeshVertex { pos: [m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]], color, ..Default::default() }
    }

    pub fn plate(&mut self, [x, y]: Point, [w, h]: Point, r: f64, top: u32, bottom: u32) {
        if w <= 4. && h <= 4. {
            let color = rgb(top);
            let dot = [[-0.5, -0.5], [0.5, -0.5], [-0.5, 0.5], [0.5, 0.5]]
                .map(|[dx, dy]| self.vertex([x + w * dx, y + h * dy], color));
            self.quads.push(dot);
            return;
        }
        let half = 0.56 / self.matrix[0].hypot(self.matrix[1]).max(0.1);
        let a = rgb(top);
        let b = rgb(bottom);
        let tint = |v: f64| std::array::from_fn(|i| a[i] + (b[i] - a[i]) * v);
        let center = self.vertex([x, y], tint(0.5));
        let steps = if r >= 14. {
            8
        } else if r < 5. {
            2
        } else {
            4
        };
        let at = |i: usize, art: &Self| {
            let corner = i / (steps + 1);
            let angle = (corner * steps + i % (steps + 1)) as f64 * TAU / (4 * steps) as f64;
            let (s, c) = angle.sin_cos();
            let x0 = x + if matches!(corner, 0 | 3) { w / 2. - r } else { r - w / 2. };
            let y0 = y + if corner < 2 { h / 2. - r } else { r - h / 2. };
            let color = tint(((y0 + r * s - y) / h + 0.5).clamp(0., 1.));
            let mut fade = color;
            fade[3] = 0.;
            [
                art.vertex([x0 + (r - half) * c, y0 + (r - half) * s], color),
                art.vertex([x0 + (r + half) * c, y0 + (r + half) * s], fade),
            ]
        };
        let mut prev = at(0, self);
        for i in 1..=4 * (steps + 1) {
            let next = at(i % (4 * (steps + 1)), self);
            self.quads.push([center, center, prev[0], next[0]]);
            self.quads.push([prev[0], next[0], prev[1], next[1]]);
            prev = next;
        }
    }

    pub fn disc(&mut self, p: Point, r: f64, a: u32, b: u32) {
        self.plate(p, [2. * r; 2], r, a, b);
    }

    pub fn line(&mut self, [x, y]: Point, [u, v]: Point, width: f64, col: u32) {
        let d = (u - x).hypot(v - y).max(0.01);
        let normal = [(v - y) / d, (x - u) / d];
        let half = 0.55 / self.matrix[0].hypot(self.matrix[1]).max(0.1);
        let color = rgb(col);
        let mut prev: Option<[MeshVertex; 2]> = None;
        for (off, alpha) in
            [(-width / 2. - half, 0.), (-width / 2. + half, 1.), (width / 2. - half, 1.), (width / 2. + half, 0.)]
        {
            let mut tint = color;
            tint[3] = alpha;
            let pair = [[x, y], [u, v]].map(|[a, b]| self.vertex([a + off * normal[0], b + off * normal[1]], tint));
            if let Some([a, b]) = prev {
                self.quads.push([a, b, pair[0], pair[1]]);
            }
            prev = Some(pair);
        }
    }

    // Cross sections [height, inner edge, outer edge]. The last bands turn under the handles.
    pub fn shell(&mut self, model: Model) {
        use Model::*;
        let profile: &[[f64; 3]] = match model {
            Ps5 => &[
                [39., 0., 129.],
                [41., 0., 157.],
                [46., 0., 175.],
                [59., 0., 192.],
                [78., 0., 201.],
                [112., 0., 211.],
                [154., 0., 221.],
                [185., 0., 226.],
                [201., 0., 227.],
                [205., 95., 227.],
                [214., 127., 227.],
                [238., 149., 224.],
                [253., 168., 217.],
                [260., 184., 207.],
                [261., 194., 198.],
            ],
            Ps4 => &[
                [42., 0., 134.],
                [45., 0., 159.],
                [52., 0., 174.],
                [68., 0., 190.],
                [89., 0., 198.],
                [154., 0., 214.],
                [177., 0., 219.],
                [179., 79., 220.],
                [190., 118., 222.],
                [230., 137., 223.],
                [248., 149., 216.],
                [258., 165., 203.],
                [261., 180., 189.],
            ],
            Xbox360 => &[
                [43., 0., 134.],
                [46., 0., 152.],
                [52., 0., 171.],
                [72., 0., 188.],
                [103., 0., 198.],
                [143., 0., 201.],
                [192., 0., 216.],
                [198., 73., 217.],
                [210., 117., 219.],
                [242., 142., 212.],
                [254., 157., 201.],
                [259., 174., 188.],
            ],
            Xbox => &[
                [37., 0., 147.],
                [40., 0., 164.],
                [54., 0., 181.],
                [81., 0., 193.],
                [145., 0., 213.],
                [185., 0., 222.],
                [196., 0., 223.],
                [198., 105., 223.],
                [205., 123., 223.],
                [246., 159., 217.],
                [256., 174., 206.],
                [259., 183., 196.],
            ],
            Generic => &[
                [49., 0., 139.],
                [52., 0., 157.],
                [65., 0., 181.],
                [86., 0., 194.],
                [116., 0., 202.],
                [155., 0., 203.],
                [184., 0., 194.],
                [188., 102., 192.],
                [208., 123., 179.],
                [219., 143., 163.],
            ],
            _ => &[
                [39., 0., 125.],
                [42., 0., 150.],
                [49., 0., 167.],
                [64., 0., 183.],
                [88., 0., 193.],
                [146., 0., 212.],
                [180., 0., 219.],
                [193., 0., 221.],
                [194., 110., 221.],
                [199., 123., 221.],
                [240., 148., 217.],
                [253., 162., 207.],
                [259., 176., 193.],
            ],
        };
        let (top, base, grip, edge) = match model {
            Ps5 => (0x373f61, 0x14182b, 0xe5edfa, 0xffffff),
            Ps4 => (0x424c70, 0x20243c, 0x333b59, 0x737fa5),
            Xbox360 => (0xe5ecf5, 0xa6b2cd, 0xbecde0, 0xf5ffff),
            Xbox => (0x323d53, 0x121a2b, 0x293248, 0x606f8b),
            Generic => (0x485888, 0x222944, 0x343e68, 0x788bcc),
            _ => (0x333967, 0x1b203e, 0x41497d, 0x777fc1),
        };
        for s in [-1., 1.] {
            let mut prev = None;
            for &[y, inner, outer] in profile {
                let seam = match model {
                    Ps5 => (63. + 0.40 * (y - 40.)).max(inner),
                    _ => (outer - ((y - 102.) * 0.91).clamp(0., 92.)).max(inner),
                }
                .min(outer);
                let mut fade = rgb(edge);
                fade[3] = 0.;
                let t = ((y - 39.) / 210.).clamp(0., 1.);
                let mix = |a, b, v: f64| {
                    let (a, b) = (rgb(a), rgb(b));
                    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * v)
                };
                let face = mix(top, base, t);
                let bevel = mix(edge, grip, t);
                let handle = mix(grip, base, t * 0.33);
                let inside = if inner == 0. { face } else { handle };
                let rim = if y < 50. { edge } else { grip };
                let row = [
                    (inner, inside),
                    (seam, face),
                    (seam, handle),
                    ((outer - 5.).max(seam), handle),
                    (outer - 1., bevel),
                    (outer, rgb(rim)),
                    (outer + 1.4, fade),
                ]
                .map(|(x, c)| self.vertex([350. + s * x, y], c));
                if let Some(last) = prev {
                    let last: [MeshVertex; 7] = last;
                    for k in 0..6 {
                        self.quads.push([last[k], last[k + 1], row[k], row[k + 1]]);
                    }
                }
                prev = Some(row);
            }
        }
    }
}
