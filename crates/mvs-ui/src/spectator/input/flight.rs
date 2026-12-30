//! Held controls for free flight. Movement uses real time even when the fight slows down.

use crate::menu::input::{LEFT_STICK_DEAD_ZONE, MenuPad, RIGHT_STICK_DEAD_ZONE};
use crate::spectator::FreeCam;
use std::collections::HashSet;

// Time constants in seconds. A held input reaches 95% of its speed after three of these.
const TRAVEL: f32 = 0.042;
const LOOK: f32 = 0.025;
const ZOOM: f32 = 0.055;

#[derive(Debug, Default)]
pub(in crate::spectator) struct Flight {
    held: HashSet<&'static str>,
    // The trigger that selected this view must come up before it can lift the camera.
    can_rise: bool,
    // Amount of motion still to apply. A cut, chat or focus change drops all three together.
    travel: [f32; 3],
    turn: [f32; 2],
    zoom: f32,
}

impl Flight {
    pub(super) fn drag(&mut self, dx: f32, dy: f32) {
        self.turn[0] += dx * 0.18;
        self.turn[1] -= dy * 0.18;
    }

    pub(super) fn scroll(&mut self, notches: f32) {
        self.zoom += notches;
    }

    pub(super) fn keys_held(&self) -> bool {
        !self.held.is_empty()
    }

    pub(super) fn uses(key: &str) -> bool {
        matches!(
            key,
            "W" | "A"
                | "S"
                | "D"
                | "SpaceBar"
                | "LeftControl"
                | "RightControl"
                | "LeftShift"
                | "RightShift"
                | "Up"
                | "Down"
                | "Left"
                | "Right"
        )
    }

    pub(super) fn key(&mut self, key: &'static str, down: bool) -> bool {
        if !Self::uses(key) {
            return false;
        }
        if down {
            self.held.insert(key);
        } else {
            self.held.remove(key);
        }
        true
    }

    /// Return whether the viewer used a controller, so the dock can switch its prompts.
    pub(super) fn step(&mut self, camera: &mut FreeCam, dt: f32, pads: &[(usize, usize, MenuPad)]) -> bool {
        let held = |key: &str| self.held.contains(key);
        let axis = |plus: bool, minus: bool| f32::from(plus) - f32::from(minus);
        let mut forward = axis(held("W"), held("S"));
        let mut right = axis(held("D"), held("A"));
        let mut up = axis(held("SpaceBar"), held("LeftControl") || held("RightControl"));
        let mut fast = held("LeftShift") || held("RightShift");
        let mut yaw = axis(held("Right"), held("Left"));
        let mut pitch = axis(held("Up"), held("Down"));
        self.can_rise |= !pads.iter().any(|(_, _, p)| p.buttons & (1 << 7) != 0);
        let mut pad = false;
        for (_, _, state) in pads {
            let [lx, ly, rx, ry] = state.axes;
            let x = stick(lx, LEFT_STICK_DEAD_ZONE);
            let y = stick(-ly, LEFT_STICK_DEAD_ZONE);
            let h = stick(rx, RIGHT_STICK_DEAD_ZONE);
            let v = stick(-ry, RIGHT_STICK_DEAD_ZONE);
            let z = axis(self.can_rise && state.buttons & (1 << 7) != 0, state.buttons & (1 << 6) != 0);
            pad |= [x, y, h, v, z].iter().any(|&a| a != 0.);
            forward += y;
            right += x;
            up += z;
            yaw += h;
            pitch += v;
            fast |= state.buttons & (1 << 10) != 0;
        }
        // Normalize before easing so diagonals, speed changes and partial stick travel
        // all accelerate toward the requested velocity. Look reacts faster than travel.
        let speed = if fast { 3600. } else { 1200. }; // cm/s
        let length = (forward * forward + right * right + up * up).sqrt().max(1.);
        let rates = [forward, right, up].map(|v| v * speed / length);
        let [dx, dy] = ease(&mut self.turn, [yaw * 100., pitch * 75.], dt, LOOK);
        camera.look(dx, dy);
        camera.fly(ease(&mut self.travel, rates, dt, TRAVEL));
        let [zoom] = ease(std::array::from_mut(&mut self.zoom), [0.], dt, ZOOM);
        camera.zoom_by(zoom);
        pad
    }
}

/// Integrate an exponential response over the whole frame. For a held input the remaining
/// distance tends to rate × response time. Mouse and wheel deltas add distance directly,
/// so even a short flick between frames keeps its full angle as it settles.
fn ease<const N: usize>(pending: &mut [f32; N], rates: [f32; N], dt: f32, seconds: f32) -> [f32; N] {
    let blend = -(-dt / seconds).exp_m1();
    std::array::from_fn(|i| {
        let change = (rates[i] * seconds - pending[i]) * blend;
        pending[i] += change;
        let mut step = rates[i] * dt - change;
        if rates[i] == 0. && pending[i].abs() < 0.0001 {
            step += std::mem::take(&mut pending[i]);
        }
        step
    })
}

fn stick(value: f64, dead: f64) -> f32 {
    (((value.abs() - dead) / (1. - dead)).max(0.) * value.signum()) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tap_and_a_flick_cover_the_same_distance_across_uneven_frames() {
        // A 100 ms hold and a single mouse delta, followed by a full stop.
        for frames in [&[0.1][..], &[0.01; 10], &[0.007, 0.033, 0.014, 0.011, 0.035]] {
            let mut pending = [0., 18.];
            let mut total = [0., 0.];
            for &dt in frames {
                let [travel, angle] = ease(&mut pending, [1200., 0.], dt, TRAVEL);
                total[0] += travel;
                total[1] += angle;
            }
            let fraction = 1. - (-0.1 / TRAVEL).exp();
            assert!((total[0] - 1200. * (0.1 - TRAVEL * fraction)).abs() < 0.001);
            assert!((total[1] - 18. * fraction).abs() < 0.001);
            let mut last = [f32::INFINITY; 2];
            for _ in 0..60 {
                let step = ease(&mut pending, [0.; 2], 1. / 60., TRAVEL);
                for i in 0..2 {
                    assert!((0.0..=last[i] + 0.0001).contains(&step[i]));
                    total[i] += step[i];
                }
                last = step;
            }
            assert_eq!(last, [0.; 2]);
            assert!((total[0] - 120.).abs() < 0.001);
            assert!((total[1] - 18.).abs() < 0.001);
        }
    }

    #[test]
    fn boost_preserves_diagonal_speed_and_reversing_brakes_first() {
        let mut f = Flight::default();
        let mut camera = FreeCam::default();
        for key in ["W", "D", "LeftShift"] {
            f.key(key, true);
        }
        f.step(&mut camera, 1. / 60., &[]);
        let [forward, right, _] = f.travel;
        assert_eq!(forward, right);
        assert!((0.0..60.).contains(&forward.hypot(right)));
        for _ in 0..30 {
            f.step(&mut camera, 1. / 60., &[]);
        }
        assert!((f.travel[0].hypot(f.travel[1]) - 3600. * TRAVEL).abs() < 0.01);
        f.key("W", false);
        f.key("S", true);
        f.step(&mut camera, 1. / 60., &[]);
        assert!(f.travel[0] > 0.);
        f.step(&mut camera, 1. / 60., &[]);
        assert!(f.travel[0] < 0.);
    }
}
