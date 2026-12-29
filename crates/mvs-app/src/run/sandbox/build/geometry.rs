//! Block previews on the fight plane. Each drag starts from the committed piece,
//! so rounding a preview never changes the next pointer or stick delta.

use mvs_sim::{
    World,
    sandbox::build::{self, Block, Kind, UNIT},
};

const GRID: f32 = UNIT / 4.;
const CONTACT: f32 = GRID * 0.6;
const JITTER: f32 = 3.;
/// The same narrow strip used by hit testing to let a drag start on a face.
pub(super) const INSIDE: f32 = 8.;

pub(super) fn draw(w: &World, kind: Kind, turns: u8, start: [f32; 2], end: [f32; 2], snap: bool) -> Block {
    let scene = scene(w, None, snap);
    if kind == Kind::Block { scene.draw(start, end) } else { scene.place(kind, turns, end) }
}

pub(super) fn move_to(w: &World, index: usize, center: [f32; 2], snap: bool) -> Block {
    scene(w, Some(index), snap).move_to(center)
}

pub(super) fn snap_center(w: &World, index: usize, block: Block, center: [f32; 2], snap: bool) -> Block {
    scene(w, Some(index), snap).snap_center(block, center)
}

pub(super) fn resize(w: &World, index: usize, edge: usize, delta: [f32; 2], snap: bool) -> Block {
    scene(w, Some(index), snap).resize(edge, delta)
}

pub(super) fn rotate(w: &World, index: usize, snap: bool) -> Block {
    scene(w, Some(index), snap).rotate()
}

struct Scene<'a, F> {
    blocks: &'a [Block],
    selected: Option<usize>,
    snap: bool,
    floor: F,
}

fn scene(w: &World, selected: Option<usize>, snap: bool) -> Scene<'_, impl Fn(f32, f32) -> Option<f32> + '_> {
    Scene { blocks: build::blocks(w), selected, snap, floor: move |x, y| build::floor_y(w, x, y) }
}

#[derive(Clone, Copy, PartialEq)]
enum Axis {
    X,
    Y,
}

impl Axis {
    fn bounds(self, b: Block) -> [f32; 2] {
        let (center, half) = match self {
            Self::X => (b.x, b.w / 2.),
            Self::Y => (b.y, b.h / 2.),
        };
        [center - half, center + half]
    }

    fn across(self) -> Self {
        match self {
            Self::X => Self::Y,
            Self::Y => Self::X,
        }
    }
}

fn grid(value: f32) -> f32 {
    (value / GRID).round() * GRID
}

impl<F: Fn(f32, f32) -> Option<f32>> Scene<'_, F> {
    fn piece(&self) -> Block {
        // A stale selection must fail validation even if a gesture ended after an undo.
        self.selected.and_then(|i| self.blocks.get(i)).copied().unwrap_or(Block {
            kind: Kind::Block,
            turns: 0,
            x: 0.,
            y: 0.,
            w: 0.,
            h: 0.,
        })
    }

    // Prefer a physical surface to a grid line. A distant block on the same row
    // should not attract the cursor. Only the moving edge can snap during a resize.
    fn contact(&self, b: Block, axis: Axis, moving: Option<usize>) -> Option<f32> {
        let edges = axis.bounds(b);
        let [lo, hi] = axis.across().bounds(b);
        let mut shift = f32::INFINITY;
        if axis == Axis::Y
            && moving != Some(1)
            && let Some(top) = (self.floor)(b.x, edges[0])
        {
            let lift = top - edges[0];
            // Aiming the initial piece directly at the floor places it on top.
            if self.selected.is_none() && moving.is_none() && (0.0..=b.h / 2. + CONTACT).contains(&lift) {
                return Some(lift);
            }
            if lift.abs() <= CONTACT {
                shift = lift;
            }
        }
        for (i, &other) in self.blocks.iter().enumerate() {
            if Some(i) == self.selected {
                continue;
            }
            let [a, z] = axis.across().bounds(other);
            if z < lo - CONTACT || a > hi + CONTACT {
                continue;
            }
            for (side, edge) in edges.into_iter().enumerate() {
                if moving.is_some_and(|s| s != side) {
                    continue;
                }
                for target in axis.bounds(other) {
                    let delta = target - edge;
                    if delta.abs() <= CONTACT && delta.abs() < shift.abs() {
                        shift = delta;
                    }
                }
            }
        }
        shift.is_finite().then_some(shift)
    }

    // Aim at the face itself or up to half a piece away. Testing the pointer
    // matters here: an unsnapped piece can be halfway through the wall.
    fn place(&self, kind: Kind, turns: u8, [x, y]: [f32; 2]) -> Block {
        let [w, h] = kind.size();
        let mut b = Block { kind, turns: 0, x, y, w, h };
        for _ in 0..turns {
            b = b.turned();
        }
        let Block { w, h, .. } = b;
        if !self.snap {
            return b;
        }
        let mut nearest = f32::INFINITY;
        let mut face = None;
        for &other in self.blocks {
            let dx = (x - other.x).abs() - other.w / 2.;
            let dy = (y - other.y).abs() - other.h / 2.;
            let gap = dx.max(dy);
            let half = if dx >= dy { w * 0.5 } else { h * 0.5 };
            if (-INSIDE..=half + CONTACT).contains(&gap) && dx.min(dy) <= CONTACT && gap.abs() < nearest {
                nearest = gap.abs();
                face = Some((if dx >= dy { Axis::X } else { Axis::Y }, other));
            }
        }
        // Keep the new piece flush at corners, even on an off-grid wall.
        let align = |v: f32, [lo, hi]: [f32; 2], size: f32| {
            if hi - lo >= size { v.max(lo + size * 0.5).min(hi - size * 0.5) } else { v }
        };
        match face {
            Some((Axis::X, wall)) => {
                b.x = wall.x + (x - wall.x).signum() * (wall.w + w) / 2.;
                let y = self.contact(b, Axis::Y, None).map_or_else(|| grid(y), |d| y + d);
                b.y = align(y, Axis::Y.bounds(wall), h);
            }
            Some((Axis::Y, wall)) => {
                b.y = wall.y + (y - wall.y).signum() * (wall.h + h) / 2.;
                let x = self.contact(b, Axis::X, None).map_or_else(|| grid(x), |d| x + d);
                b.x = align(x, Axis::X.bounds(wall), w);
            }
            None => {
                b.x = self.contact(b, Axis::X, None).map_or_else(|| grid(x), |d| x + d);
                b.y = self.contact(b, Axis::Y, None).map_or_else(|| grid(y), |d| y + d);
            }
        }
        b
    }

    fn draw(&self, start: [f32; 2], end: [f32; 2]) -> Block {
        let b = self.place(Kind::Block, 0, start);
        let b = self.extend(b, Axis::X, end[0] - start[0], end[0]);
        self.extend(b, Axis::Y, end[1] - start[1], end[1])
    }

    // The leading edge runs ahead of the pointer by the size of the starting
    // square. Stop it at a facing wall while the pointer is still in the gap.
    fn extend(&self, b: Block, axis: Axis, delta: f32, end: f32) -> Block {
        let positive = delta > 0.;
        if !self.snap || delta.abs() < JITTER {
            return self.stretch(b, axis, positive, delta, UNIT);
        }
        let side = usize::from(positive);
        let sign = delta.signum();
        let edge = axis.bounds(b)[side];
        let [lo, hi] = axis.across().bounds(b);
        let mut distance = delta.abs();
        for &other in self.blocks {
            let [a, z] = axis.across().bounds(other);
            if z <= lo + 0.01 || a >= hi - 0.01 {
                continue;
            }
            let target = axis.bounds(other)[1 - side];
            let gap = sign * (target - edge);
            if gap >= -0.01 && sign * (end - target) <= INSIDE {
                distance = distance.min(gap.max(0.));
            }
        }
        self.stretch(b, axis, positive, sign * distance, UNIT)
    }

    fn move_to(&self, [x, y]: [f32; 2]) -> Block {
        let original = self.piece();
        let mut b = self.snap_center(original, [x, y]);
        if (x - original.x).abs() < JITTER {
            b.x = original.x;
        }
        if (y - original.y).abs() < JITTER {
            b.y = original.y;
        }
        b
    }

    fn snap_center(&self, original: Block, [x, y]: [f32; 2]) -> Block {
        let mut b = Block { x, y, ..original };
        if self.snap {
            b.x = self.contact(b, Axis::X, None).map_or_else(|| original.x + grid(x - original.x), |d| x + d);
            b.y = self.contact(b, Axis::Y, None).map_or_else(|| original.y + grid(y - original.y), |d| y + d);
        }
        b
    }

    fn resize(&self, edge: usize, [dx, dy]: [f32; 2]) -> Block {
        let b = self.piece();
        match edge {
            0 | 2 => self.stretch(b, Axis::X, edge == 2, dx, build::MIN),
            1 | 3 => self.stretch(b, Axis::Y, edge == 1, dy, build::MIN),
            _ => b,
        }
    }

    fn stretch(&self, b: Block, axis: Axis, positive: bool, delta: f32, min: f32) -> Block {
        if delta.abs() < JITTER {
            return b;
        }
        let side = usize::from(positive);
        let fixed = axis.bounds(b)[1 - side];
        let sign = if positive { 1. } else { -1. };
        let size = match axis {
            Axis::X => b.w,
            Axis::Y => b.h,
        };
        let sized = |by: f32| {
            let length = (size + sign * by).max(min);
            if length == size {
                return b;
            }
            let center = fixed + sign * length / 2.;
            match axis {
                Axis::X => Block { x: center, w: length, ..b },
                Axis::Y => Block { y: center, h: length, ..b },
            }
        };
        let raw = sized(delta);
        if !self.snap || size + sign * delta <= min {
            return raw;
        }
        match self.contact(raw, axis, Some(side)) {
            Some(d) => sized(delta + d),
            None => sized(grid(delta)),
        }
    }

    fn rotate(&self) -> Block {
        let b = self.piece();
        if b.w == b.h {
            return b.turned();
        }
        // Keep the pivot even for odd grid widths. Only a nearby seam can shift it.
        self.snap_center(b.turned(), [b.x, b.y])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn space(blocks: &[Block]) -> Scene<'_, impl Fn(f32, f32) -> Option<f32>> {
        Scene { blocks, selected: Some(0), snap: true, floor: |_, _| None }
    }

    #[test]
    fn devices_keep_their_footprint_at_the_floor_and_on_a_block() {
        let wall = Block { kind: Kind::Block, turns: 0, x: 0., y: 200., w: 2000., h: 400. };
        let floor = -8.5;
        let mut scene = Scene { blocks: &[], selected: None, snap: true, floor: |_, _| Some(floor) };
        for kind in Kind::ALL {
            if kind == Kind::Block {
                continue;
            }
            let [w, h] = kind.size();
            for turns in 0..4 {
                let (w, h) = if turns & 1 == 0 { (w, h) } else { (h, w) };
                let b = scene.place(kind, turns, [0., floor]);
                assert_eq!(b, Block { kind, turns, x: 0., y: floor + h / 2., w, h });
                let rotated = space(&[b]).rotate();
                assert_eq!(rotated, Block { turns: (turns + 1) % 4, w: h, h: w, ..b });
                scene.blocks = std::slice::from_ref(&wall);
                let above = scene.place(kind, turns, [0., 400.]);
                assert_eq!(above, Block { y: 400. + h / 2., ..b });
                scene.blocks = &[];
            }
        }
    }

    #[test]
    fn click_keeps_the_square_and_drag_extends_it_in_each_quadrant() {
        let mut scene = space(&[]);
        scene.selected = None;
        let start = [4., 7.];
        assert_eq!(scene.draw(start, [6., 5.]), Block { kind: Kind::Block, turns: 0, x: 0., y: 0., w: 100., h: 100. });
        for x in [-1., 1.] {
            for y in [-1., 1.] {
                let b = scene.draw(start, [start[0] + x * 106., start[1] + y * 54.]);
                assert_eq!(b, Block { kind: Kind::Block, turns: 0, x: x * 50., y: y * 25., w: 200., h: 150. });
            }
        }
        scene.snap = false;
        assert_eq!(
            scene.draw(start, [-102., 61.]),
            Block { kind: Kind::Block, turns: 0, x: -49., y: 34., w: 206., h: 154. }
        );
    }

    #[test]
    fn a_wall_starts_on_the_floor_and_a_roof_joins_both_wall_tops() {
        let floor = -8.5;
        let mut scene = Scene { blocks: &[], selected: None, snap: true, floor: |_, _| Some(floor) };
        let wall = scene.draw([0., -9.], [0., 291.]);
        assert_eq!(Axis::Y.bounds(wall), [floor, 391.5]);
        // A short neighbor's top cannot pull a new square through the native floor.
        let low = [Block { kind: Kind::Block, turns: 0, x: 100., y: floor + 25., w: 100., h: 50. }];
        scene.blocks = &low;
        assert_eq!(scene.draw([0., floor], [0., floor]).y, floor + 50.);
        let walls = [wall, Block { x: 500., ..wall }];
        scene.blocks = &walls;
        let roof = scene.draw([0., 442.5], [490., 442.5]);
        assert_eq!(Axis::Y.bounds(roof)[0], Axis::Y.bounds(wall)[1]);
        assert_eq!(Axis::X.bounds(roof), [-50., 550.]);
        scene.snap = false;
        assert_eq!(scene.draw([0., -9.], [0., -9.]).y, -9.);
    }

    #[test]
    fn drawing_from_either_side_fills_the_gap_even_when_aiming_just_inside_a_wall() {
        let wall = Block { kind: Kind::Block, turns: 0, x: 2.25, y: 200.5, w: UNIT, h: 400. };
        let walls = [wall, Block { x: 499.75, ..wall }];
        let mut scene = space(&walls);
        scene.selected = None;
        for x in [46., 52.25, 55., 98.] {
            assert_eq!(Axis::X.bounds(scene.draw([x, 205.], [x, 205.])), [52.25, 152.25]);
            for end in [438., 449.75, 453.] {
                let bridge = scene.draw([x, 205.], [end, 205.]);
                assert_eq!(Axis::X.bounds(bridge), [52.25, 449.75]);
                assert_eq!(scene.draw([end, 205.], [x, 205.]), bridge);
            }
        }
        let start = [55., 398.];
        assert_eq!(Axis::Y.bounds(scene.draw(start, start)), [300.5, 400.5]);
        scene.snap = false;
        assert_eq!(scene.draw(start, start), Block { kind: Kind::Block, turns: 0, x: 55., y: 398., w: UNIT, h: UNIT });
    }

    #[test]
    fn drawing_from_a_platform_face_joins_it_from_above_or_below() {
        let platform = Block { kind: Kind::Block, turns: 0, x: 0., y: 9.5, w: 400., h: UNIT };
        let blocks = [platform];
        let mut scene = space(&blocks);
        scene.selected = None;
        assert_eq!(Axis::Y.bounds(scene.draw([0., 58.], [0., 158.])), [59.5, 259.5]);
        assert_eq!(Axis::Y.bounds(scene.draw([0., -38.], [0., -138.])), [-240.5, -40.5]);
    }

    #[test]
    fn moving_preserves_dimensions_and_finds_nearby_faces_before_the_grid() {
        let piece = Block { kind: Kind::Block, turns: 0, x: 42.75, y: 60.125, w: 125., h: 150. };
        let wall = Block { x: 339.25, w: 100., ..piece };
        let blocks = [piece, wall];
        let mut scene = space(&blocks);
        assert_eq!(scene.move_to([45., 62.]), piece);
        assert_eq!(scene.move_to([223., 60.125]), Block { x: 226.75, ..piece });
        // The same x coordinate well above the wall only sees the grid.
        assert_eq!(scene.move_to([223., 660.125]), Block { x: 217.75, y: 660.125, ..piece });
        scene.snap = false;
        assert_eq!(scene.move_to([223., 60.125]), Block { x: 223., ..piece });
    }

    #[test]
    fn resizing_pins_the_opposite_edge_and_cannot_turn_the_piece_inside_out() {
        let piece = Block { kind: Kind::Block, turns: 0, x: 10., y: 22., w: 100., h: 150. };
        let blocks = [piece, Block { x: 290.25, ..piece }];
        let scene = space(&blocks);
        assert_eq!(scene.resize(2, [1., 300.]), piece);
        assert_eq!(Axis::X.bounds(scene.resize(2, [181., 0.])), [-40., 240.25]);
        assert_eq!(Axis::X.bounds(scene.resize(0, [500., 0.])), [10., 60.]);
        assert_eq!(Axis::Y.bounds(scene.resize(1, [0., -500.])), [-53., -3.]);
        assert_eq!(Axis::Y.bounds(scene.resize(3, [0., -34.])), [-78., 97.]);
    }

    #[test]
    fn a_turned_preview_snaps_without_attracting_its_original_piece() {
        let block = Block { kind: Kind::Block, turns: 0, x: 0., y: 0., w: UNIT, h: 125. };
        let blocks = [block, Block { x: 353.25, h: 300., ..block }];
        let mut scene = space(&blocks);
        let turned = scene.rotate();
        assert_eq!(scene.snap_center(turned, [118., 0.]), Block { x: 125., ..turned });
        assert_eq!(scene.snap_center(turned, [237., 1.]), Block { x: 240.75, ..turned });
        scene.snap = false;
        assert_eq!(scene.snap_center(turned, [237., 1.]), Block { x: 237., y: 1., ..turned });
    }

    #[test]
    fn turning_an_odd_number_of_grid_cells_keeps_the_pivot() {
        let block = Block { kind: Kind::Block, turns: 0, x: 12.5, y: 9.25, w: 125., h: 200. };
        let turned = space(&[block]).rotate();
        assert_eq!(turned, Block { w: 200., h: 125., ..block });
        assert_eq!(space(&[turned]).rotate(), block);
    }
}
