//! Smooth the custom Sandbox shapes in screen pixels. Mesh colours interpolate
//! across the edge, so these still work with the stage's anti-aliasing off.

use super::{Canvas, MeshVertex, Rgba, alpha, col};

// Half the width of the coverage ramp, in physical pixels.
const HALF: f64 = 0.62;

fn shift(mut v: MeshVertex, [dx, dy]: [f64; 2], amount: f64, opacity: f64) -> MeshVertex {
    v.pos[0] += dx * amount;
    v.pos[1] += dy * amount;
    v.color[3] *= opacity;
    v
}

fn unit(x: f64, y: f64) -> [f64; 2] {
    let len = x.hypot(y).max(f64::EPSILON);
    [x / len, y / len]
}

/// Join consecutive cross sections into bands with shared boundaries. Drawing
/// each segment separately with a soft end cap would leave seams at the joins.
fn bands<const N: usize>(steps: usize, section: impl Fn(usize) -> [MeshVertex; N]) -> Vec<[MeshVertex; 4]> {
    let mut quads = Vec::with_capacity(steps * (N - 1));
    let mut prev = section(0);
    for i in 1..=steps {
        let next = section(i);
        for j in 1..N {
            quads.push([prev[j - 1], next[j - 1], prev[j], next[j]]);
        }
        prev = next;
    }
    quads
}

impl Canvas<'_> {
    /// Offset the edges of a convex quad along their normals, meeting at the
    /// corners. The lightning bolt also uses triangles with one repeated point.
    pub fn smooth_quad(&mut self, [a, b, c, d]: [MeshVertex; 4]) {
        let v = [a, b, d, c];
        let normal = |a: MeshVertex, b: MeshVertex| unit(b.pos[1] - a.pos[1], a.pos[0] - b.pos[0]);
        let mut inner = v;
        let mut outer = v;
        for i in 0..4 {
            let p = v[i];
            let across = v[(i + 2) % 4];
            let prev = v[(i + 3) % 4];
            let next = v[(i + 1) % 4];
            let [ax, ay] = normal(if prev.pos == p.pos { across } else { prev }, p);
            let [bx, by] = normal(p, if next.pos == p.pos { across } else { next });
            let side = (ax * by - ay * bx).signum();
            let miter = side * HALF / (1. + ax * bx + ay * by).max(0.25);
            let n = [ax + bx, ay + by];
            inner[i] = shift(p, n, -miter, 1.);
            outer[i] = shift(p, n, miter, 0.);
        }
        let mut quads = Vec::with_capacity(5);
        quads.push([inner[0], inner[1], inner[3], inner[2]]);
        for i in 0..4 {
            let j = (i + 1) % 4;
            if v[i].pos != v[j].pos {
                quads.push([inner[i], inner[j], outer[i], outer[j]]);
            }
        }
        self.mesh(quads);
    }

    pub fn quad(&mut self, pts: [[f64; 2]; 4], color: Rgba) {
        self.smooth_quad(pts.map(|[x, y]| self.vertex(x, y, color)));
    }

    pub fn marker(&mut self, x: f64, y: f64, radius: f64, color: u32) {
        let tint = col(color);
        let fill = alpha(tint, 0.28);
        let center = self.vertex(x, y, fill);
        let scale = self.frame.scale;
        let steps = 4 * (2. * (radius * scale).sqrt()).ceil().clamp(12., 40.) as usize;
        let ramp = (2. * HALF).min(1.45 * scale);
        let quads = bands(steps, |i| {
            let (s, c) = (std::f64::consts::TAU * i as f64 / steps as f64).sin_cos();
            // The normal of a flat ellipse differs sharply from its radius at
            // the ends. Grow each ramp outwards so the tips never fold over.
            let rim = |rx: f64, ry: f64| {
                let v = self.vertex(x + rx * c, y + ry * s, tint);
                (v, unit(ry * c, rx * s))
            };
            let (a, na) = rim(radius - 3.7, 5.);
            let (b, nb) = rim(radius, 7.5);
            [center, MeshVertex { color: fill, ..a }, shift(a, na, ramp, 1.), b, shift(b, nb, ramp, 0.)]
        });
        self.mesh(quads);
    }

    pub(super) fn disc(&mut self, x: f64, y: f64, radius: f64, color: u32) {
        let center = self.vertex(x, y, col(color));
        let steps = 4 * (2. * (radius * self.frame.scale).sqrt()).ceil().clamp(8., 32.) as usize;
        let quads = bands(steps, |i| {
            let (s, c) = (std::f64::consts::TAU * i as f64 / steps as f64).sin_cos();
            let v = self.vertex(x + radius * c, y + radius * s, center.color);
            [center, shift(v, [c, s], -HALF, 1.), shift(v, [c, s], HALF, 0.)]
        });
        self.mesh(quads);
    }

    pub fn spiral(&mut self, x: f64, y: f64, radius: f64) {
        let quads = bands(80, |i| {
            let t = i as f64 / 80.;
            let (s, c) = (std::f64::consts::TAU * 1.78 * t).sin_cos();
            let r = 2. + t * radius;
            let v = self.vertex(x + r * c, y + r * s, [1.; 4]);
            let half = (1.5 * self.frame.scale).max(HALF);
            [
                shift(v, [c, s], -half - HALF, 0.),
                shift(v, [c, s], -half + HALF, 1.),
                shift(v, [c, s], half - HALF, 1.),
                shift(v, [c, s], half + HALF, 0.),
            ]
        });
        self.mesh(quads);
    }
}
