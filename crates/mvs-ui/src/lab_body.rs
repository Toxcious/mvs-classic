//! One untextured training dummy for the Lab and its portrait slots.
use crate::canvas::{Canvas, Hex};
use crate::element::{DrawEffects, Element, LabAtlas, MeshEl, MeshVertex, PaintGeometry};
use crate::slate::Mid;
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
    let mut quads = Vec::new();
    ovals(key, stride, hit, |x, y, w, h, color| {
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
    });
    Element::Mesh(MeshEl { tint: [1., 1., 1., alpha], quads: Arc::new(quads), ..Default::default() })
}

fn ovals(key: &str, stride: f64, hit: bool, mut oval: impl FnMut(f64, f64, f64, f64, Hex)) {
    let accent = if hit { WHITE } else { accent(key) };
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
}

/// Ghosts leaves the local player's outline. The dummy has no stencil, so trace its ink contours.
pub fn outline(c: &mut Canvas<'_>, key: &str, center: [f64; 2], scale: [f64; 2], face: f64, stride: f64) {
    let tint = Canvas::color(accent(key), 1.);
    ovals(key, stride, false, |x, y, w, h, color| {
        if color == INK {
            let edge = |i: i32| {
                let (s, u) = (f64::from(i) * std::f64::consts::TAU / 24.).sin_cos();
                [center[0] + face * (x + u * w) * scale[0], center[1] + (y + s * h) * scale[1]]
            };
            c.line((0..=24).map(edge).collect(), tint);
        }
    });
}

/// Only the grid sets QuadColor. Keep its live hover colour and draw the background
/// and picture through the same soft corner mask as the other tiles. The package
/// already frames its square image, so clear the template fighter's crop.
pub(crate) fn roster_material(template: &str, brush: &Mid, atlas: &Arc<LabAtlas>) -> Option<Mid> {
    let (_, color) = brush.vectors.iter().find(|(name, _)| name == "QuadColor")?;
    let mut m = Mid::of(template);
    m.set_vector("QuadColor", *color);
    m.set_scalar("Zoom", 1.);
    m.set_scalar("XOffset", 0.);
    m.set_scalar("YOffset", 0.);
    m.lab_portrait = Some(atlas.clone());
    Some(m)
}

/// Keep the angled backing for the default robot and pictures without a tile material.
pub(crate) fn tile_backing(g: &PaintGeometry, alpha: f64) -> Option<Element> {
    let [w, h] = g.size;
    if w >= h * 0.85 {
        return None;
    }
    let [a, b, c, d, x, y] = g.transform;
    let pt = |u: f64, v: f64, col| MeshVertex {
        pos: [a * u + c * v + x, b * u + d * v + y],
        color: Canvas::color(col, 1.),
        ..Default::default()
    };
    let light = [73, 97, 145];
    let quad = [pt(w * 0.12, 0., light), pt(w, 0., light), pt(0., h, INK), pt(w * 0.88, h, INK)];
    Some(Element::Mesh(MeshEl { tint: [1., 1., 1., alpha], quads: Arc::new(vec![quad]), ..Default::default() }))
}

pub(crate) fn portrait(
    g: &PaintGeometry,
    key: &str,
    alpha: f64,
    portrait: Option<&Arc<crate::element::LabAtlas>>,
    icon: bool,
) -> Element {
    let [w, h] = g.size;
    if let Some(atlas) = portrait {
        let [a, b, c, d, x, y] = g.transform;
        // A roster tile is taller than the source. Fill it to the bottom
        // edge, trimming equal amounts on either side of the centre.
        // Square costume icons and wide cards keep the whole picture.
        let tile = w < h * 0.85;
        let side = if tile { h } else { w.min(h) };
        let quad = [[0., 0.], [1., 0.], [0., 1.], [1., 1.]].map(|[qx, qy]| {
            let v = (h - side) * 0.5 + qy * side;
            let (u, s) = if tile {
                let px = if icon { w * qx } else { w * (0.12 * (1. - qy) + 0.88 * qx) };
                (px, 0.5 + (px - w * 0.5) / h)
            } else {
                ((w - side) * 0.5 + qx * side, qx)
            };
            MeshVertex { pos: [a * u + c * v + x, b * u + d * v + y], uv: [s, qy], color: [1.; 4] }
        });
        return Element::Mesh(MeshEl {
            lab_atlas: Some(atlas.clone()),
            tint: [1., 1., 1., alpha],
            quads: Arc::new(vec![quad]),
            ..Default::default()
        });
    }
    let tile = w < h * 0.85;
    let r = (w / 100.).min(h / if tile { 245. } else { 190. });
    let [a, b, c, d, x, y] = g.transform;
    model(
        key,
        1.,
        0.,
        false,
        |u, v| {
            let (u, v) = (w * 0.5 + u * r, h * (if tile { 0.42 } else { 0.5 }) + v * r);
            [a * u + c * v + x, b * u + d * v + y]
        },
        alpha,
    )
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
    let element = Element::Mesh(MeshEl { tint: [1.; 4], quads: Arc::new(quads), ..Default::default() });
    c.list.push(c.layer, None, DrawEffects::NONE, element);
}

pub fn draw(c: &mut Canvas<'_>, key: &str, center: [f64; 2], scale: [f64; 2], face: f64, stride: f64, hit: bool) {
    let element = model(key, face, stride, hit, |u, v| [center[0] + u * scale[0], center[1] + v * scale[1]], 1.);
    c.list.push(c.layer, None, DrawEffects::NONE, element);
}

#[test]
fn the_grid_keeps_focus_colour_and_switches_pictures_on_the_same_material() {
    let first = Arc::new(LabAtlas::new([1; 32], [1; 2], vec![255; 4]).unwrap());
    let second = Arc::new(LabAtlas::new([2; 32], [1; 2], vec![0; 4]).unwrap());
    let mut brush = Mid::of("mod.test.fighter");
    assert!(roster_material("tile", &brush, &first).is_none());
    brush.set_vector("QuadColor", [0.2; 4]);
    let idle = roster_material("tile", &brush, &first).unwrap();
    brush.set_vector("QuadColor", [1.; 4]);
    let focus = roster_material("tile", &brush, &first).unwrap();
    assert_ne!(idle, focus);
    assert_eq!(focus.vectors, brush.vectors);
    assert_eq!(focus.path, "tile");
    assert!(Arc::ptr_eq(focus.lab_portrait.as_ref().unwrap(), &first));
    assert_ne!(focus, roster_material("tile", &brush, &second).unwrap());
}

#[test]
fn a_picture_is_centered_in_a_tile_and_fills_a_square_skin_icon() {
    let atlas = Arc::new(crate::element::LabAtlas::new([1; 32], [1; 2], vec![255; 4]).unwrap());
    for (height, icon) in [(160., false), (100., true), (160., true)] {
        let geometry = PaintGeometry { size: [100., height], transform: [1., 0., 0., 1., 0., 0.] };
        let Element::Mesh(mesh) = portrait(&geometry, "mod.test.fighter", 0.5, Some(&atlas), icon) else { panic!() };
        assert!(Arc::ptr_eq(mesh.lab_atlas.as_ref().unwrap(), &atlas));
        assert_eq!(mesh.tint[3], 0.5);
        let quad = &mesh.quads[0];
        assert_eq!(quad[0].pos, [if icon { 0. } else { 12. }, 0.]);
        assert_eq!(quad[2].pos, [0., height]);
        for q in quad {
            assert!((q.pos[0] - 50. - height * (q.uv[0] - 0.5)).abs() < 1e-10);
            assert_eq!(q.pos[1], height * q.uv[1]);
        }
    }
}
