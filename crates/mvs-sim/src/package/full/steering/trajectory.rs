//! Direction and speed calculations in simulation coordinates. The rotation axis is
//! UE +X with (Y, Z) = (-x, y). The nearest-angle tie and rounding differ by operation.

use crate::{
    Real,
    consts::DELTA_SECONDS,
    math::{
        max, min, real,
        ue::{SMALL_NUMBER, deg_atan2, normal, rotate_angle_axis, round_to_int, safe_normal},
    },
};

type Pair = [Real; 2];

pub(super) fn toward([x, y]: Pair, [tx, ty]: Pair, [dx, dy]: Pair) -> Pair {
    let [_, nx, ny] = safe_normal([0., tx + dx - x, ty + dy - y], SMALL_NUMBER);
    [nx, ny]
}

fn rotate([x, y]: Pair, degrees: Real) -> Pair {
    let [_, u, v] = rotate_angle_axis([0., -x, y], degrees, [1., 0., 0.]);
    [-u, v]
}

fn nearest(a: Real, b: Real) -> Real {
    let d = a + 180. - (b + 180.);
    let s = if d.abs() < (d - 360.).abs() { d } else { d - 360. };
    if s.abs() < (d + 360.).abs() { s } else { d + 360. }
}

// NormalizeToRange extrapolates outside the range.
pub(super) fn fraction(v: Real, a: Real, b: Real) -> Real {
    if a == b {
        return if v < a { 0. } else { 1. };
    }
    let (lo, hi) = (min(a, b), max(a, b));
    (v - lo) / (hi - lo)
}

pub(super) fn axis([x, y]: Pair, left: bool, base: Real, [lo, hi]: Pair) -> Real {
    fraction(deg_atan2(y, if left { -x } else { x }), base + lo, base + hi) * 2. - 1.
}

// Aim turns toward a stick octant. Hold at the antipode or within one degree
// of the chosen limit. Equal limits allow free rotation.
pub(super) fn turn(start: Pair, now: Pair, left: bool, [mx, my]: Pair, [lo, hi]: Pair, speed: Real) -> Pair {
    if mx == 0. && my == 0. {
        return now;
    }
    let sign = |v: Real| {
        if v == 0. {
            0.
        } else if v > 0. {
            1.
        } else {
            -1.
        }
    };
    let angle = |[x, y]: Pair| deg_atan2(-x, y);
    let current = angle(now);
    let delta = nearest(current, deg_atan2(sign(mx), sign(-my)));
    if round_to_int(delta).abs() >= 179 {
        return now;
    }
    let mut step = speed * DELTA_SECONDS;
    if lo != hi {
        let (a, b) = if left { (hi, lo) } else { (-lo, -hi) };
        let limit = rotate(start, if delta < 0. { a } else { b });
        let remaining = real(round_to_int(nearest(current, angle(limit)))).abs();
        if remaining <= 1. {
            return now;
        }
        step = min(max(step, 0.), remaining);
    }
    rotate(now, if delta < 0. { step } else { -step })
}

fn length([x, y]: Pair) -> Real {
    (x * x + y * y).sqrt()
}

// Drive turns through the unrounded angle. Snapping retains the stick's
// magnitude. Growth is evaluated on the resulting vector, even in free flight.
pub(super) fn drive(velocity: Pair, [mx, my]: Pair, turn: Option<Real>, acceleration: Real) -> (Pair, bool) {
    let [vx, vy] = velocity;
    let (steered, control) = if let Some(rate) = turn {
        let delta = nearest(deg_atan2(vx, -vy), deg_atan2(mx, -my));
        let step = rate * DELTA_SECONDS;
        let v = if delta == 0. || (mx == 0. && my == 0.) {
            velocity
        } else if step > delta.abs() {
            let size = length(velocity);
            [mx * size, my * size]
        } else {
            rotate(velocity, if delta < 0. { -step } else { step })
        };
        (v, delta >= 0.)
    } else {
        (velocity, false)
    };
    let [_, nx, ny] = normal([0., -steered[0], steered[1]], 1e-4);
    let speed = length(steered) + DELTA_SECONDS * acceleration;
    ([-(nx * speed), ny * speed], control)
}

pub(super) fn weighted_axis(dir: Pair, velocity: Pair, [lo, hi, full]: [Real; 3]) -> Real {
    let weight = min(max(length(velocity) / full, 0.), 1.);
    let aim = fraction(deg_atan2(dir[1], dir[0].abs()), lo, hi);
    weight * (aim * 2. - 1.)
}

// Cubic rich-curve segments with separate arrive and leave tangents.
pub(super) fn sample(keys: &[[Real; 4]], t: Real) -> Real {
    if t <= keys[0][0] {
        return keys[0][1];
    }
    let Some(pair) = keys.windows(2).find(|p| t < p[1][0]) else { return keys[keys.len() - 1][1] };
    let (a, b) = (pair[0], pair[1]);
    let gap = b[0] - a[0];
    let u = (t - a[0]) / gap;
    let p1 = a[1] + (a[3] * gap) / 3.;
    let p2 = b[1] - (b[2] * gap) / 3.;
    let v = 1. - u;
    v * v * v * a[1] + 3. * v * v * u * p1 + 3. * v * u * u * p2 + u * u * u * b[1]
}

pub(super) fn arc(velocity: Pair, left: bool, value: Real) -> Pair {
    let [_, nx, ny] = normal([0., if left { value } else { -value }, 1. - value], 1e-4);
    let size = length(velocity);
    let x = nx * size;
    [if x == 0. { 0. } else { -x }, ny * size]
}

// The gravity used to estimate flight time is independent of the projectile's
// gravity after the return. Division by zero yields zero in the graph.
pub(super) fn returning([x, y]: Pair, [tx, ty]: Pair, lift: Real, gravity: Real, lead: Real, minimum: Real) -> Pair {
    let div = |a: Real, b: Real| if b == 0. { 0. } else { a / b };
    let z = ty - y + lift;
    let g = (9.8 * gravity) * 100.;
    let h = y + div(z * z, g * 2.) - ty;
    let t = div(z + g * max(div(h * 2., g), 0.).sqrt(), g);
    let speed = max(div((x - tx).abs() - lead, t), minimum);
    [if x <= tx { speed } else { -speed }, z]
}
