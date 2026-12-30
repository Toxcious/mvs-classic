//! A spectator's shots over the running match camera. The rig still follows the fight between cuts.

use crate::camera::{Pov, rotation_axes, view_of_axes};
use crate::frame::M4;
use crate::free_cam::pivot_of;
use crate::ghost::Ghost;
use crate::{Camera, MatchCamera, ViewPoser};
use mvs_sim::World;

/// Follow takes the player's zero-based match slot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shot {
    #[default]
    Match,
    Follow(usize),
    Split,
    Wide,
    Ledge,
    Low,
    Sky,
    Free,
}

impl Shot {
    /// Keep the nine shortcuts stable across match sizes. The other players follow these in the cycling order.
    pub const PRESETS: [Self; 9] = [
        Self::Match,
        Self::Follow(0),
        Self::Follow(1),
        Self::Split,
        Self::Wide,
        Self::Ledge,
        Self::Low,
        Self::Sky,
        Self::Free,
    ];

    pub fn at(index: usize) -> Self {
        match Self::PRESETS.get(index) {
            Some(&shot) => shot,
            None => Self::Follow(index - Self::PRESETS.len() + 2),
        }
    }

    pub fn index(self) -> usize {
        match self {
            Self::Follow(i) if i >= 2 => i.saturating_add(Self::PRESETS.len() - 2),
            _ => Self::PRESETS.iter().position(|&s| s == self).unwrap_or_default(),
        }
    }
}

/// A fresh Free Cam takes its bearings from the match on its first frame, then flies independently.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FreeCam {
    pos: [f64; 3],
    yaw: f64,
    pitch: f64,
    lens: Option<f64>,
    zoom_steps: f64,
    travel: [f64; 3],
}

impl FreeCam {
    pub fn look(&mut self, right_deg: f32, up_deg: f32) {
        self.yaw = (self.yaw + f64::from(right_deg)) % 360.;
        self.pitch = (self.pitch + f64::from(up_deg)).clamp(-89., 89.);
    }

    /// One frame in centimetres along the lens, across the horizon and vertically.
    /// Skip travel from frames when another view, such as KO Zoom, took the screen.
    pub fn fly(&mut self, motion: [f32; 3]) {
        self.travel = motion.map(f64::from);
    }

    pub fn zoom_by(&mut self, wheel: f32) {
        self.zoom_steps = (self.zoom_steps + f64::from(wheel)).clamp(-8., 16.);
    }

    fn view(&mut self, game: &Pov, mut projection: M4) -> (Pov, M4) {
        let lens = *self.lens.get_or_insert_with(|| {
            self.pos = game.pos;
            let [x, y, z] = game.front;
            self.yaw += y.atan2(x).to_degrees();
            self.pitch = (self.pitch + z.clamp(-1., 1.).asin().to_degrees()).clamp(-89., 89.);
            projection[1][1]
        });
        // Use the new heading even for movement on the frame that selected Free Cam.
        let [front, right, up] = rotation_axes([self.pitch, self.yaw, 0.]);
        let [advance, strafe, lift] = std::mem::take(&mut self.travel);
        for i in 0..3 {
            self.pos[i] += front[i] * advance + right[i] * strafe;
        }
        self.pos[2] += lift;
        // Keep the entry field of view through changes in the stage lens, but honor a window resize.
        let scale = lens * (self.zoom_steps / 8.).exp2() / projection[1][1];
        projection[0][0] *= scale;
        projection[1][1] *= scale;
        (Pov { pos: self.pos, front, right, up }, projection)
    }
}

struct Target {
    point: [f64; 3],
    radius: f64,
}

/// The same interpolated position the fighter tag follows. A hidden fighter must not give away its position
/// through a camera cut, even if the viewer selected that slot before it disappeared.
fn target(w: &World, poser: &ViewPoser, alpha: f32, slot: usize) -> Option<Target> {
    let &f = w.players.get(slot)?;
    let pawn = w.fighters.get(f)?;
    if pawn.life.dead != 0. || pawn.vis.invisible || poser.ghost(w, f) != Ghost::Shown {
        return None;
    }
    #[cfg(feature = "custom-fighters")]
    if mvs_sim::package::hidden(w, f) {
        return None;
    }
    let p = poser.hud_point(w, f, alpha)?;
    let radius = f64::from(mvs_sim::fighter::cap_half(w, f)).max(120.);
    let point = [0., -p.x, p.y];
    point.iter().all(|n| n.is_finite()).then_some(Target { point, radius })
}

impl Target {
    /// Bias a close shot toward the stage so the recovery path stays visible. Keep even a launched player
    /// in the middle half of the full frame, since Split crops that frame to half width.
    fn follow(&self, pivot: &mut [f64; 3], half: [f64; 2]) {
        for (i, span) in half.into_iter().enumerate() {
            let k = i + 1;
            let toward_stage = (pivot[k] - self.point[k]) * 0.24;
            pivot[k] = self.point[k] + toward_stage.clamp(-0.2 * span, 0.2 * span);
        }
    }

    /// Minimum arm length for this fighter. After a turn the near fighter gets bigger and a horizontal gap
    /// can become a vertical one. Fit both axes at the near side of the fighter, with room for its tag.
    fn fit(&self, pivot: [f64; 3], axes: [[f64; 3]; 3], lens: [f64; 2]) -> f64 {
        let [depth, x, y] = axes.map(|axis| (0..3).map(|i| (self.point[i] - pivot[i]) * axis[i]).sum::<f64>());
        let width = (x.abs() + self.radius) * lens[0] / 0.88;
        let height = (y.abs() + self.radius) * lens[1] / 0.76;
        width.max(height) + self.radius - depth
    }
}

/// Apply a spectator's cut after calling `cam.camera(alpha)` for the regular view. Split uses Follow(1) first,
/// then Split (the left view) over the same regular view, so the poser and listener get the left camera.
// Deviation: the spectator can cut to another angle. The beta has only the match camera.
pub fn camera(
    shot: Shot,
    free: &mut FreeCam,
    w: &World,
    poser: &ViewPoser,
    cam: &mut MatchCamera,
    alpha: f32,
    game: &Camera,
) -> Camera {
    // Looking up with the normal wide lens can expose the top of the stage painting.
    // Pull back and narrow the field of view together to keep the fighters the same size.
    let focal = if shot == Shot::Low { 1.45 } else { 1. };
    let mut projection = game.view_to_clip;
    projection[0][0] *= focal;
    projection[1][1] *= focal;
    let lens = [projection[0][0], projection[1][1]];
    let (mut pivot, arm) = pivot_of(&cam.game_pov);
    // Swing round the outside of either ledge. Ease through the stage centre without flipping sides.
    let [a, b] = w.stage.ko_box.y.map(f64::from);
    let side = (((a + b) * 0.5 - pivot[1]) / ((b - a) * 0.14).max(1.)).clamp(-1., 1.);
    // The stage backdrop ends just outside the arena. Turn back toward the deck on the left,
    // and lower the overhead view near either edge so a recovery stays in front of the platform.
    let inward = 1. + 2. * side.min(0.);
    let angle = |yaw, pitch: f64| rotation_axes([-pitch, 180. - yaw, 0.]);
    let straight = [cam.game_pov.front, cam.game_pov.right, cam.game_pov.up];
    let (axes, magnification, slot) = match shot {
        Shot::Match => return game.clone(),
        Shot::Follow(i) => (straight, 1.3, Some(i)),
        Shot::Split => (straight, 1.3, Some(0)),
        Shot::Wide => (angle(0., 8.), 0.78, None),
        Shot::Ledge => (angle(18. * side, 5.), 1.3, None),
        Shot::Low => {
            // A deep deck can hide a grounded fighter. Limit how far the lens can drop behind its front lip.
            let depth = w.data.stage.floor.half_extent.first().copied().unwrap_or_default();
            let drop = 42_f64.atan2(depth).to_degrees().min(3.);
            (angle(13. * inward, -drop), 1.12, None)
        }
        Shot::Sky => (angle(12. * inward, 34. - 12. * side.abs()), 1.08, None),
        Shot::Free => {
            let (pov, projection) = free.view(&cam.game_pov, projection);
            return place(cam, pov, projection);
        }
    };
    let mut distance = arm * focal / magnification;
    if let Some(i) = slot {
        let Some(fighter) = target(w, poser, alpha, i) else {
            // In Split the other half may already have moved the listener.
            return if cam.rig.pov == cam.game_pov { game.clone() } else { cam.camera(alpha) };
        };
        fighter.follow(&mut pivot, lens.map(|scale| distance / scale));
        distance = distance.max(fighter.fit(pivot, axes, lens));
    } else {
        if shot == Shot::Wide {
            // Don't back the lens past the live arena while the blast box shrinks.
            let [bottom, top] = w.stage.ko_box.z.map(f64::from);
            let limit = ((b - a) * lens[0]).min((top - bottom) * lens[1]) * 0.5;
            distance = distance.min(limit.max(arm));
        }
        for i in 0..w.players.len() {
            if let Some(fighter) = target(w, poser, alpha, i) {
                distance = distance.max(fighter.fit(pivot, axes, lens));
            }
        }
    }
    let [front, right, up] = axes;
    let pos = [0, 1, 2].map(|i| pivot[i] - front[i] * distance.min(80_000.));
    if !pos.iter().all(|v| v.is_finite()) {
        return game.clone();
    }
    place(cam, Pov { pos, front, right, up }, projection)
}

fn place(cam: &mut MatchCamera, pov: Pov, projection: M4) -> Camera {
    cam.rig.pov = pov;
    cam.rig.root = pov.pos;
    let axes = [pov.front, pov.right, pov.up];
    Camera { origin: pov.pos, translated_world_to_view: view_of_axes(axes), view_to_clip: projection }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mvs_sim::setup::{MatchPlayer, MatchSetup};
    use mvs_sim::world::own_rules::{GHOST_BEAT, GHOST_FLASH};

    fn screen(camera: &Camera, point: [f64; 3]) -> [f64; 2] {
        let [x, y, depth] = [0, 1, 2].map(|column| {
            (0..3).map(|r| (point[r] - camera.origin[r]) * camera.translated_world_to_view[r][column]).sum::<f64>()
        });
        assert!(depth > 0.);
        [x * camera.view_to_clip[0][0] / depth, y * camera.view_to_clip[1][1] / depth]
    }

    #[test]
    fn free_cam_flies_in_the_new_heading_and_holds_its_own_pose_and_lens() {
        let [front, right, up] = rotation_axes([-10., 180., 0.]);
        let game = Pov { pos: [5000., 0., 400.], front, right, up };
        let lens = crate::camera::perspective(45., 2., 0.1, 100000.);
        let mut free = FreeCam::default();
        free.look(450., 10.);
        free.fly([72., 96., 0.]);
        let (turned, _) = free.view(&game, lens);
        let [x, y, z] = turned.pos;
        assert!(x > game.pos[0] && y < 0.);
        assert!(((x - game.pos[0]).hypot(y) - 120.).abs() < 0.001);
        assert!((z - game.pos[2]).abs() < 0.001);

        free.look(0., 120.);
        free.fly([0., 0., 360.]);
        free.zoom_by(8.);
        let (raised, zoomed) = free.view(&game, lens);
        assert_eq!(raised.pos, [x, y, z + 360.]);
        assert!(raised.front[2] > 0.99 && raised.front[2] < 1.);
        assert_eq!(zoomed[1][1], lens[1][1] * 2.);

        let moved = Pov { pos: [4000., 250., 0.], front: [-1., 0., 0.], ..game };
        let resized = crate::camera::perspective(60., 1.5, 0.1, 100000.);
        let (held, projection) = free.view(&moved, resized);
        assert_eq!(held, raised);
        assert!((projection[1][1] - zoomed[1][1]).abs() < 1e-6);
        assert!((projection[1][1] / projection[0][0] - 1.5).abs() < 1e-6);
    }

    #[test]
    fn a_cut_keeps_the_recovery_in_view_and_releases_a_hidden_target() {
        let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else {
            eprintln!("no dev store, skipping the spectator camera");
            return;
        };
        let setup = MatchSetup {
            players: vec![MatchPlayer { character: Some("shaggy".into()), ..Default::default() }; 2],
            mutators: vec!["Chaos_Ghosts".into()],
            ..Default::default()
        };
        let data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
        let mut w = World::new(std::sync::Arc::new(data), 7, &setup).unwrap();
        w.flow.tick = GHOST_BEAT;
        let mut poser = ViewPoser::new_local(&store, &w, 2, true, &crate::skins::ViewPrefs::default()).unwrap();
        for (i, (x, y)) in [(1450., -400.), (900., 210.)].into_iter().enumerate() {
            let f = w.fighter_mut(w.players[i]);
            f.body.x = x;
            f.body.y = y;
            f.vis.on_camera = true;
            f.vis.invisible = false;
            f.capsule.capsule_off = false;
        }
        poser.place(&w);
        let mut cam = MatchCamera::new(&w, 16. / 9.);
        cam.after_seek(&w);
        let game = cam.camera(1.);
        let points = [0, 1].map(|i| target(&w, &poser, 1., i).unwrap().point);
        let free = &mut FreeCam::default();
        for shot in [Shot::Ledge, Shot::Low, Shot::Sky, Shot::Wide] {
            let cut = camera(shot, free, &w, &poser, &mut cam, 1., &game);
            assert_ne!(cut, game);
            for point in points {
                let [x, y] = screen(&cut, point);
                assert!(x.abs() <= 0.88 && y.abs() <= 0.76, "{shot:?} ({x}, {y})");
            }
        }
        let right = camera(Shot::Follow(1), free, &w, &poser, &mut cam, 1., &game);
        let left = camera(Shot::Split, free, &w, &poser, &mut cam, 1., &game);
        assert_ne!(left, right);
        assert_eq!(cam.rig.root, left.origin);
        assert!(screen(&left, points[0])[0].abs() < 0.25);
        assert!(screen(&right, points[1])[0].abs() < 0.25);
        assert_eq!(cam.camera(1.), game);

        w.fighter_mut(w.players[0]).vis.invisible = true;
        camera(Shot::Follow(1), free, &w, &poser, &mut cam, 1., &game);
        assert_eq!(camera(Shot::Split, free, &w, &poser, &mut cam, 1., &game), game);
        assert_eq!(cam.rig.pov, cam.game_pov);
        w.flow.tick = GHOST_FLASH;
        poser.place(&w);
        for shot in [Shot::Follow(1), Shot::Follow(7)] {
            assert_eq!(camera(shot, free, &w, &poser, &mut cam, 1., &game), game);
        }
        free.fly([0., 120., 0.]);
        let detached = camera(Shot::Free, free, &w, &poser, &mut cam, 1., &game);
        assert_ne!(detached.origin, game.origin);
        assert_eq!(cam.rig.root, detached.origin);
        assert_eq!(cam.rig.pov.pos, detached.origin);
        assert_eq!(cam.camera(1.), game);
    }
}
