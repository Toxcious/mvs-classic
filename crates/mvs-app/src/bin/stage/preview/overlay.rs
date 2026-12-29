//! Project authored shapes or a running match onto the camera and an inset of the full blast region.

use mvs_data::StageData;
use mvs_view::{Camera, HudPoint};

type Point = [f64; 2];
type Color = [u8; 3];
const SOLID: Color = [50, 229, 255];
const PLATFORM: Color = [255, 199, 71];
const BLAST: Color = [255, 69, 87];
const START: Color = [101, 255, 140];
const RESPAWN: Color = [210, 141, 255];
const PATH: Color = [255, 255, 255];
const ZONE: Color = [255, 144, 82];

pub(super) fn match_frame(px: &mut [u8], size: [u32; 2], camera: &Camera, world: &mvs_sim::World) {
    let data = &world.data.stage;
    let logic = mvs_stage::package::lookup(&data.name).and_then(|p| p.logic.as_ref());
    draw(px, size, camera, data, logic, Some(world));
}

pub(super) fn draw(
    px: &mut [u8],
    size: [u32; 2],
    camera: &Camera,
    data: &StageData,
    logic: Option<&mvs_stage::logic::Logic>,
    world: Option<&mvs_sim::World>,
) {
    let Some(blast) = data.blast_boxes.get(mvs_stage::BLAST_BOX) else { return };
    let mut lines = Vec::new();
    let mut rect = |c: &[f64], h: &[f64], angle: i32, color| {
        let (s, k) = (f64::from(angle) * 0.01).to_radians().sin_cos();
        let points = [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]].map(|[a, b]| {
            let (y, z) = (h[1] * a, h[2] * b);
            [c[1] + k * y + s * z, c[2] - s * y + k * z]
        });
        for i in 0..4 {
            lines.push((points[i], points[(i + 1) % 4], color));
        }
    };
    if let Some(w) = world {
        let b = &w.stage.ko_box;
        rect(&b.center.map(f64::from), &b.half_extent.map(f64::from), 0, BLAST);
    } else {
        rect(&blast.center, &blast.half_extent, 0, BLAST);
    }
    rect(&data.floor.center, &data.floor.half_extent, 0, SOLID);
    for (i, s) in data.solids.iter().flatten().enumerate() {
        if let Some(now) = world.and_then(|w| w.stage_run.as_ref()?.solids.get(i)) {
            if now.enabled {
                let center = [0., s.center[1] - f64::from(now.m.dx), s.center[2] + f64::from(now.m.dy)];
                rect(&center, &s.half_extent, now.rotation.angle.unwrap_or_default(), SOLID);
            }
        } else if s.enabled != Some(false) {
            rect(&s.center, &s.half_extent, 0, SOLID);
        }
    }
    if let Some(w) = world {
        for p in &w.stage.stage_platforms {
            let [l, r, t, b] = [p.left, p.right, p.top, p.bottom].map(f64::from);
            rect(&[0., -(l + r) * 0.5, (t + b) * 0.5], &[0., (r - l) * 0.5, (t - b) * 0.5], 0, PLATFORM);
        }
    } else {
        for p in data.platforms.iter().flatten() {
            rect(&p.center, &p.half_extent, 0, PLATFORM);
        }
    }
    let mut paths = Vec::new();
    for obj in logic.into_iter().flat_map(|l| &l.objects) {
        let zone = world.map_or(obj.zone, |w| w.stage_zone(&obj.name)).map(|zone| {
            let [x0, y0, x1, y1] = zone.map(f64::from);
            let center = [0., -(x0 + x1) / 2., (y0 + y1) / 2.];
            rect(&center, &[0., (x1 - x0) / 2., (y1 - y0) / 2.], 0, ZONE);
            center
        });
        let Some(path) = obj.path else { continue };
        let center = obj
            .solid
            .and_then(|i| data.solids.as_ref()?.get(i as usize).map(|s| &s.center))
            .or_else(|| obj.platform.and_then(|i| data.platforms.as_ref()?.get(i as usize).map(|p| &p.center)))
            .map(|v| [v[1], v[2]])
            .or_else(|| zone.map(|v| [v[1], v[2]]));
        if let Some([x, y]) = center {
            paths.push(([x, y], [x - f64::from(path.to[0]), y + f64::from(path.to[1])], PATH));
        }
    }
    lines.extend(paths);
    let mut cross = |at: &[f64], r, color| {
        let (x, y) = (at[1], at[2]);
        lines.push(([x - r, y], [x + r, y], color));
        lines.push(([x, y - r], [x, y + r], color));
    };
    for p in &data.spawns {
        cross(&p.loc, 62., START);
    }
    for p in &data.respawns {
        cross(&p.loc, 52., RESPAWN);
    }
    for p in &data.waypoints {
        cross(&p.loc, 30., PATH);
    }

    let project = |[y, z]: Point| {
        let point = HudPoint { x: -y, y: z, d: 0., mesh_z: 0., mesh_scale: 1. };
        let at = mvs_app::run::anchor(camera, size, &point, 0.);
        [f64::from(at.x), f64::from(at.y)]
    };
    for &(a, b, color) in &lines {
        line(px, size, project(a), project(b), color);
    }

    // A close camera usually leaves the blast lines off screen.
    let [w, h] = size;
    let (mw, mh) = (w / 4, h / 5);
    for y in 8..8 + mh {
        for x in 8..8 + mw {
            let at = ((y * w + x) * 4) as usize;
            px[at..at + 3].copy_from_slice(&[17, 23, 36]);
        }
    }
    let (cx, cy) = (f64::from(mw) * 0.5, f64::from(mh) * 0.5);
    let scale = ((cx - 5.) / blast.half_extent[1]).min((cy - 5.) / blast.half_extent[2]);
    let small = |[y, z]: Point| {
        [
            8. + cx - ((y - blast.center[1]) * scale).clamp(-cx, cx),
            8. + cy - ((z - blast.center[2]) * scale).clamp(-cy, cy),
        ]
    };
    for (a, b, color) in lines {
        line(px, size, small(a), small(b), color);
    }
}

fn line(px: &mut [u8], size: [u32; 2], a: Point, b: Point, color: Color) {
    // Clip first so work is bounded by the picture even for an enormous off-screen floor.
    let (mut lo, mut hi) = (0.0_f64, 1.0_f64);
    let d = [b[0] - a[0], b[1] - a[1]];
    for i in 0..2 {
        let max = f64::from(size[i] - 1);
        if d[i] == 0. {
            if !(0.0..=max).contains(&a[i]) {
                return;
            }
        } else {
            let left = -a[i] / d[i];
            let right = (max - a[i]) / d[i];
            lo = lo.max(left.min(right));
            hi = hi.min(left.max(right));
        }
    }
    if lo > hi {
        return;
    }
    let n = (((hi - lo) * d[0].abs().max(d[1].abs())).ceil() as u32).max(1);
    for k in 0..=n {
        let f = lo + (hi - lo) * f64::from(k) / f64::from(n);
        let x = (a[0] + f * d[0]).round() as u32;
        let y = (a[1] + f * d[1]).round() as u32;
        for dy in 0..=1 {
            for dx in 0..=1 {
                if x + dx < size[0] && y + dy < size[1] {
                    let at = ((y + dy) * size[0] + x + dx) as usize * 4;
                    px[at..at + 3].copy_from_slice(&color);
                }
            }
        }
    }
}
