//! One untextured training dummy for the Lab and its portrait slots.
use crate::canvas::{Canvas, Hex};
use crate::element::{DrawEffects, Element, MeshEl, MeshVertex, PaintGeometry};
use std::sync::Arc;

const INK: Hex = [17, 22, 55];
const WHITE: Hex = [235, 251, 255];

/// The colour a package's stand-ins are told apart by.
fn accent(key: &str) -> Hex {
    let palette = [[53, 232, 212], [255, 157, 48], [240, 90, 137], [154, 129, 255], [158, 230, 75]];
    palette[key.bytes().fold(0usize, |x, b| (x * 31 + usize::from(b)) % palette.len())]
}

fn model(
    key: &str,
    face: f64,
    stride: f64,
    hit: bool,
    transform: impl Fn(f64, f64) -> [f64; 2],
    alpha: f64,
) -> Element {
    let accent = if hit { WHITE } else { accent(key) };
    let mut quads = Vec::new();
    let mut oval = |x: f64, y: f64, w: f64, h: f64, color: Hex| {
        let point = |u: f64, v: f64| MeshVertex {
            pos: transform(face * (x + u * w), y + v * h),
            color: Canvas::color(color, 1.0),
            ..Default::default()
        };
        let edge = |i: i32| {
            let (s, c) = (f64::from(i) * std::f64::consts::TAU / 24.).sin_cos();
            point(c, s)
        };
        for i in 0..12 {
            quads.push([point(0., 0.), edge(2 * i), edge(2 * i + 2), edge(2 * i + 1)])
        }
    };
    for side in [-1., 1.] {
        let foot = side * (17. + stride);
        oval(foot, 76., 15., 14., INK);
        oval(foot, 74., 11., 9., accent);
    }
    oval(0., 14., 33., 49., INK);
    oval(0., 14., 27., 42., accent);
    oval(6., 12., 13., 13., INK);
    oval(6., 12., 6., 6., WHITE);
    for side in [-1., 1.] {
        oval(side * 34., 19. + side * stride, 10., 17., INK);
        oval(side * 34., 18. + side * stride, 6., 11., WHITE);
    }
    oval(0., -50., 40., 40., INK);
    oval(0., -50., 35., 35., accent);
    oval(5., -49., 32., 23., INK);
    for eye in [-6., 20.] {
        oval(eye, -50., 5., if hit { 2. } else { 10. }, WHITE)
    }
    Element::Mesh(MeshEl { texture: None, tint: [1., 1., 1., alpha], quads: Arc::new(quads) })
}

pub(crate) fn portrait(g: &PaintGeometry, key: &str, alpha: f64) -> Element {
    let [w, h] = g.size;
    let tile = w < h * 0.85;
    let r = (w / 100.).min(h / if tile { 245. } else { 190. });
    let [a, b, c, d, x, y] = g.transform;
    let mut image = model(
        key,
        1.,
        0.,
        false,
        |u, v| {
            let (u, v) = (w * 0.5 + u * r, h * (if tile { 0.42 } else { 0.5 }) + v * r);
            [a * u + c * v + x, b * u + d * v + y]
        },
        alpha,
    );
    if tile && let Element::Mesh(mesh) = &mut image {
        let pt = |u: f64, v: f64, col| MeshVertex {
            pos: [a * u + c * v + x, b * u + d * v + y],
            color: Canvas::color(col, 1.),
            ..Default::default()
        };
        let light = [73, 97, 145];
        Arc::make_mut(&mut mesh.quads)
            .insert(0, [pt(w * 0.12, 0., light), pt(w, 0., light), pt(0., h, INK), pt(w * 0.88, h, INK)]);
    }
    image
}

/// A package's shot or wave until it has art of its own: a ball of its hit size, clear inside so that a large one hides
/// no fighter.
pub fn shot(c: &mut Canvas<'_>, key: &str, center: [f64; 2], radius: f64) {
    const N: i32 = 24;
    let radius = radius.max(3.);
    let accent = accent(key);
    let mut quads = Vec::new();
    let mut ring = |inner: f64, outer: f64, color: Hex, alpha: f64| {
        let point = |i: i32, r: f64| {
            let (s, c) = (f64::from(i) * std::f64::consts::TAU / f64::from(N)).sin_cos();
            MeshVertex {
                pos: [center[0] + c * r * radius, center[1] + s * r * radius],
                color: Canvas::color(color, alpha),
                ..Default::default()
            }
        };
        for i in 0..N {
            quads.push([point(i, inner), point(i + 1, inner), point(i, outer), point(i + 1, outer)]);
        }
    };
    ring(0., 0.72, accent, 0.45);
    ring(0.72, 0.9, accent, 1.);
    ring(0.9, 1., INK, 1.);
    ring(0., 0.25, WHITE, 1.);
    let element = Element::Mesh(MeshEl { texture: None, tint: [1.; 4], quads: Arc::new(quads) });
    c.list.push(c.layer, None, DrawEffects::NONE, element);
}

pub fn draw(c: &mut Canvas<'_>, key: &str, center: [f64; 2], scale: [f64; 2], face: f64, stride: f64, hit: bool) {
    let element = model(key, face, stride, hit, |u, v| [center[0] + u * scale[0], center[1] + v * scale[1]], 1.);
    c.list.push(c.layer, None, DrawEffects::NONE, element);
}
