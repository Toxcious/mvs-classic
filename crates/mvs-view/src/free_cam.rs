//! (the port's own) A developer free camera: an orbit about a pivot that replaces the match camera's view after the
//! rig has placed it (the rig keeps running underneath).
//!
//! The orbit is the game's view turned: the pivot is the point on the stage's plane (UE X = 0) the game's lens looks
//! at, the distance the lens's from it. `yaw` turns the lens's heading about UE Z, `pitch` raises the lens (degrees,
//! positive looks down more), `zoom` scales the distance, `pan` moves the pivot. All zero and zoom 1 give the game's
//! camera. The pivot follows the rig's view each frame, or stays where it was when the follow was switched off.

use crate::camera::{Pov, look_at};
use crate::frame::Camera;

/// The farthest the lens goes from the pivot, cm: inside the projection's far plane.
const MAX_DIST: f64 = 80_000.0;
/// The distance taken where the game's view does not look at the stage's plane, cm.
const FALLBACK_DIST: f64 = 7000.0;
const MAX_ELEVATION: f64 = 89.0;

fn rad(d: f64) -> f64 {
    d * std::f64::consts::PI / 180.0
}

fn norm(v: [f64; 3]) -> [f64; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    v.map(|c| c / l)
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// The orbit's state.
#[derive(Clone, Debug, PartialEq)]
pub struct FreeCam {
    /// Degrees added to the game's heading about UE Z.
    pub yaw: f64,
    /// Degrees the lens is raised over the game's view (positive looks down more).
    pub pitch: f64,
    /// The distance from the pivot as a factor of the game's.
    pub zoom: f64,
    /// The pivot's move from the game's, UE cm.
    pub pan: [f64; 3],
    /// Degrees the view is turned about its own forward axis (positive: the horizon's right end rises).
    pub roll: f64,
    /// The lens's length as a factor of the game's: 2 shows half as wide a field.
    pub lens: f64,
    /// The distance from the pivot before `zoom`, cm, in place of the game's.
    pub dist: Option<f64>,
    /// The picture moved on the screen, in clip units across and up (2 the picture's width or height): a part of a
    /// pixel, for pictures averaged into one with smooth edges.
    pub shift: [f64; 2],
    /// The pivot tracks the game's view; false: it stays where `follow(false)` found it.
    following: bool,
    held: Option<([f64; 3], f64)>,
    /// How far the pivot is from the game's (0) to the held one (1).
    toward: f64,
    start: [f64; 3],
}

impl FreeCam {
    /// An orbit that starts `yaw`, `pitch` degrees and `zoom` times the distance from the game's view.
    pub fn new(yaw: f64, pitch: f64, zoom: f64) -> FreeCam {
        FreeCam {
            yaw,
            pitch,
            zoom: zoom.clamp(0.02, 40.0),
            pan: [0.0; 3],
            roll: 0.0,
            lens: 1.0,
            dist: None,
            shift: [0.0; 2],
            following: true,
            held: None,
            toward: 1.0,
            start: [yaw, pitch, zoom],
        }
    }

    /// An orbit about a fixed world `pivot` (UE cm) at `dist` cm times `zoom`, not following the game's view.
    pub fn held_at(pivot: [f64; 3], dist: f64, yaw: f64, pitch: f64, zoom: f64) -> FreeCam {
        let mut c = FreeCam::new(yaw, pitch, zoom);
        c.following = false;
        c.held = Some((pivot, dist.max(1.0)));
        c
    }

    /// An orbit about a pivot `toward` of the way from the game's view's (0) to the fixed world `pivot` at `dist`
    /// (1), each frame: a hold let go of, or taken, over some frames.
    pub fn held_toward(pivot: [f64; 3], dist: f64, toward: f64, yaw: f64, pitch: f64, zoom: f64) -> FreeCam {
        let mut c = FreeCam::held_at(pivot, dist, yaw, pitch, zoom);
        c.toward = toward.clamp(0.0, 1.0);
        c
    }

    /// The pivot and its distance of the game's `pov`: the held one, the game's, or the point between them.
    fn pivot(&self, pov: &Pov) -> ([f64; 3], f64) {
        let Some((held, d)) = self.held else { return pivot_of(pov) };
        if self.toward >= 1.0 {
            return (held, d);
        }
        let (game, gd) = pivot_of(pov);
        ([0, 1, 2].map(|k| game[k] + (held[k] - game[k]) * self.toward), gd + (d - gd) * self.toward)
    }

    /// The held pivot and its distance, where the orbit holds one.
    pub fn held_pivot(&self) -> Option<([f64; 3], f64)> {
        self.held
    }

    /// Back to the game's view (the start orbit's when the run gave one is not kept: 5 on the keypad is the game's).
    pub fn reset(&mut self) {
        *self = FreeCam::new(0.0, 0.0, 1.0);
    }

    /// Back to the orbit the flag gave.
    pub fn restart(&mut self) {
        let [y, p, z] = self.start;
        *self = FreeCam::new(y, p, z);
    }

    pub fn orbit(&mut self, dyaw: f64, dpitch: f64) {
        self.yaw = (self.yaw + dyaw) % 360.0;
        self.pitch = (self.pitch + dpitch).clamp(-170.0, 170.0);
    }

    /// `notches` of the wheel (up positive): each takes a tenth off the distance.
    pub fn zoom_by(&mut self, notches: f64) {
        self.zoom = (self.zoom * 0.9f64.powf(notches)).clamp(0.02, 40.0);
    }

    /// Moves the pivot `right` and `up` of `pov`'s view, as fractions of the distance to it.
    pub fn pan_by(&mut self, pov: &Pov, right: f64, up: f64) {
        let d = self.dist(pov);
        for k in 0..3 {
            self.pan[k] += (pov.right[k] * right + pov.up[k] * up) * d;
        }
    }

    /// Whether the pivot follows the game's view.
    pub fn following(&self) -> bool {
        self.following
    }

    /// Switches following: off holds the pivot (and its distance) where the game's view has it now.
    pub fn toggle_follow(&mut self, pov: &Pov) {
        if self.following {
            self.held = Some(pivot_of(pov));
        } else {
            self.held = None;
        }
        self.following = !self.following;
    }

    fn dist(&self, pov: &Pov) -> f64 {
        (self.dist.unwrap_or(self.pivot(pov).1) * self.zoom).min(MAX_DIST)
    }

    /// The free view of the game's `pov`.
    pub fn view(&self, pov: &Pov) -> Pov {
        let (pivot, d0) = self.pivot(pov);
        let pivot = [0, 1, 2].map(|k| pivot[k] + self.pan[k]);
        let d = (self.dist.unwrap_or(d0) * self.zoom).min(MAX_DIST);
        let f = pov.front;
        let heading = f[1].atan2(f[0]) + rad(self.yaw);
        let elevation = (f[2].clamp(-1.0, 1.0).asin() - rad(self.pitch)).clamp(rad(-MAX_ELEVATION), rad(MAX_ELEVATION));
        let front = [elevation.cos() * heading.cos(), elevation.cos() * heading.sin(), elevation.sin()];
        let level = norm(cross([0.0, 0.0, 1.0], front));
        let level_up = cross(front, level);
        let (s, c) = rad(self.roll).sin_cos();
        let right = [0, 1, 2].map(|k| level[k] * c + level_up[k] * s);
        let up = [0, 1, 2].map(|k| level_up[k] * c - level[k] * s);
        let pos = [0, 1, 2].map(|k| pivot[k] - front[k] * d);
        Pov { pos, right, up, front }
    }

    /// The drawn camera of the game's `pov` and `game` (its projection): the free view's origin and rotation.
    pub fn camera(&self, pov: &Pov, game: &Camera) -> (Camera, Pov) {
        let p = self.view(pov);
        let target = [0, 1, 2].map(|k| p.pos[k] + p.front[k] * 1000.0);
        let mut view = look_at(p.pos, target);
        if self.roll != 0.0 {
            // (look_at's columns are the level view's right, up and forward: the rolled view's own in their place)
            for (k, row) in view.iter_mut().enumerate().take(3) {
                row[0] = p.right[k];
                row[1] = p.up[k];
            }
        }
        let mut view_to_clip = game.view_to_clip;
        if self.lens != 1.0 {
            view_to_clip[0][0] *= self.lens;
            view_to_clip[1][1] *= self.lens;
        }
        // (clip x and y each take the view depth times its term of the third row, and w is the view depth)
        view_to_clip[2][0] += self.shift[0];
        view_to_clip[2][1] += self.shift[1];
        (Camera { origin: p.pos, translated_world_to_view: view, view_to_clip }, p)
    }
}

/// The point of the stage's plane (UE X = 0) the game's lens looks at and the lens's distance from it.
pub fn pivot_of(pov: &Pov) -> ([f64; 3], f64) {
    let f = pov.front;
    let d = if f[0] < -0.05 { -pov.pos[0] / f[0] } else { FALLBACK_DIST };
    let d = if d > 1.0 { d } else { FALLBACK_DIST };
    ([0, 1, 2].map(|k| pov.pos[k] + f[k] * d), d)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The game's lens: 9000 out on UE X, 100 up, 5 degrees down.
    fn game_pov() -> Pov {
        let a = rad(5.0);
        Pov {
            pos: [9000.0, 120.0, 800.0],
            right: [0.0, -1.0, 0.0],
            up: [-a.sin(), 0.0, a.cos()],
            front: [-a.cos(), 0.0, -a.sin()],
        }
    }

    fn near(a: [f64; 3], b: [f64; 3]) {
        for k in 0..3 {
            assert!((a[k] - b[k]).abs() < 1e-6, "{a:?} {b:?}");
        }
    }

    #[test]
    fn the_default_orbit_is_the_games_camera() {
        let g = game_pov();
        let p = FreeCam::new(0.0, 0.0, 1.0).view(&g);
        near(p.pos, g.pos);
        near(p.front, g.front);
        near(p.right, g.right);
        near(p.up, g.up);
    }

    #[test]
    fn a_quarter_turn_looks_from_the_side_at_the_same_pivot() {
        let g = game_pov();
        let (pivot, d) = pivot_of(&g);
        let p = FreeCam::new(90.0, 0.0, 1.0).view(&g);
        assert!(p.front[0].abs() < 1e-9);
        let d2 = (0..3).map(|k| (p.pos[k] - pivot[k]).powi(2)).sum::<f64>().sqrt();
        assert!((d2 - d).abs() < 1e-6);
        let seen = [0, 1, 2].map(|k| p.pos[k] + p.front[k] * d);
        near(seen, pivot);
    }

    #[test]
    fn a_rolled_view_keeps_its_forward_and_its_level_view_is_look_ats() {
        let g = game_pov();
        let game = Camera { origin: g.pos, translated_world_to_view: [[0.0; 4]; 4], view_to_clip: [[1.0; 4]; 4] };
        let mut c = FreeCam::new(20.0, 3.0, 1.0);
        let (level, p0) = c.camera(&g, &game);
        // (the level view's matrix columns are the pov's right, up and forward)
        for k in 0..3 {
            assert!((level.translated_world_to_view[k][0] - p0.right[k]).abs() < 1e-9);
            assert!((level.translated_world_to_view[k][1] - p0.up[k]).abs() < 1e-9);
            assert!((level.translated_world_to_view[k][2] - p0.front[k]).abs() < 1e-9);
        }
        c.roll = 90.0;
        c.lens = 2.0;
        let (rolled, p) = c.camera(&g, &game);
        near(p.front, p0.front);
        near(p.right, p0.up);
        assert_eq!(rolled.view_to_clip[0][0], 2.0);
        assert_eq!(rolled.view_to_clip[2][2], 1.0);
    }

    #[test]
    fn a_fixed_distance_takes_the_games_place() {
        let g = game_pov();
        let (pivot, _) = pivot_of(&g);
        let mut c = FreeCam::new(0.0, 0.0, 0.5);
        c.dist = Some(2000.0);
        let p = c.view(&g);
        let d = (0..3).map(|k| (p.pos[k] - pivot[k]).powi(2)).sum::<f64>().sqrt();
        assert!((d - 1000.0).abs() < 1e-6);
    }

    #[test]
    fn a_pivot_held_half_way_moves_half_as_far_as_the_games() {
        let g = game_pov();
        let (pivot, d) = pivot_of(&g);
        let c = FreeCam::held_toward(pivot, d, 0.5, 0.0, 0.0, 1.0);
        let mut moved = g;
        moved.pos[1] += 500.0;
        let mut half = g.pos;
        half[1] += 250.0;
        near(c.view(&moved).pos, half);
    }

    #[test]
    fn a_held_pivot_stays_while_the_game_moves() {
        let g = game_pov();
        let mut c = FreeCam::new(0.0, 0.0, 1.0);
        c.toggle_follow(&g);
        let mut moved = g;
        moved.pos[1] += 500.0;
        near(c.view(&moved).pos, g.pos);
    }
}
