//! Convert between the rendered camera and the 2D fight plane for framing, picking, dragging and throws.

use super::{Command, FrameIn, MatchLoop, SandboxMenu, Session, Shell, Target, Update, edit_world, sim, words};
use mvs_sim::{World, fighter};
use mvs_ui::bundle::Bundle;
use mvs_ui::canvas::{Canvas, project};
use mvs_view::free_cam::{FreeCam, pivot_of};
use mvs_view::{Camera, MatchCamera, ViewPoser};

#[derive(Default)]
pub(super) struct Stage {
    pub(super) drawn: Option<Camera>,
}

impl Stage {
    /// Undo the projection used by Canvas, intersecting the ray with UE X = 0.
    pub(super) fn plane(&self, uv: [f32; 2]) -> Option<[f32; 2]> {
        let c = self.drawn.as_ref()?;
        let clip = &c.view_to_clip;
        let x = (2. * f64::from(uv[0]) - 1. - clip[2][0]) / clip[0][0];
        let y = (1. - 2. * f64::from(uv[1]) - clip[2][1]) / clip[1][1];
        let ray = [0, 1, 2].map(|i| {
            let r = c.translated_world_to_view[i];
            r[0] * x + r[1] * y + r[2]
        });
        let distance = -c.origin[0] / ray[0];
        if !distance.is_finite() || distance <= 0. {
            return None;
        }
        let p = [-(c.origin[1] + distance * ray[1]), c.origin[2] + distance * ray[2]];
        p.iter().all(|n| n.abs() <= 100_000.).then(|| p.map(|a| a as f32))
    }

    pub(super) fn pick(&self, w: &World, uv: [f32; 2]) -> Option<usize> {
        let [x, y] = self.plane(uv)?;
        let d = |f| {
            let b = &w.fighter(f).body;
            let h = fighter::capsule_half(w, f);
            let dy = ((fighter::actor_y(w, f) - y).abs() - h).max(0.);
            (b.x - x).powi(2) + dy.powi(2)
        };
        sim::fighters(w).into_iter().enumerate().min_by(|(_, a), (_, b)| d(*a).total_cmp(&d(*b))).map(|(i, _)| i)
    }

    pub(super) fn place(&self, w: &World, cmd: &mut Command, uv: [f32; 2]) -> bool {
        let Some(point) = self.plane(uv) else { return false };
        match cmd {
            Command::Spawn(request) | Command::Stream(request, ..) => request.position = Some(point),
            Command::Launch { target, velocity: Some(v), .. } => {
                let Some(&f) = sim::targets(w, *target).first() else { return false };
                let body = &w.fighter(f).body;
                v[0] *= point[0] - body.x;
                v[1] *= point[1] - body.y;
            }
            Command::Launch { position, .. } => *position = Some(point),
            _ => return false,
        }
        true
    }

    pub(super) fn hold(&self, m: &mut MatchLoop) {
        let (p, d) = pivot_of(&m.cam.rig.pov);
        m.cam.free = Some(FreeCam::held_at(p, d, 0., 0., 1.));
    }

    pub(super) fn pan(&self, m: &mut MatchLoop, sh: &Shell, input: &FrameIn, dt: f64) {
        let Some(camera) = &mut m.cam.free else { return };
        let pad = input.pad.unwrap_or_default();
        let held = |key| {
            !sh.devices.lab_keyboard_reserved()
                && if sh.script.is_some() { sh.devices.key_held(key) } else { sh.window.held(key) }
        };
        let axis = |plus, minus| f64::from(i8::from(plus) - i8::from(minus));
        let analog = |a: f64| if a.abs() > 0.25 { a } else { 0. };
        let right = axis(held("Right") || pad.buttons & (1 << 15) != 0, held("Left") || pad.buttons & (1 << 14) != 0);
        let up = axis(held("Up") || pad.buttons & (1 << 12) != 0, held("Down") || pad.buttons & (1 << 13) != 0);
        let zoom = axis(
            held("Equals") || held("Add") || pad.buttons & (1 << 7) != 0,
            held("Hyphen") || held("Subtract") || pad.buttons & (1 << 6) != 0,
        );
        let wheel: f64 = input
            .menu
            .iter()
            .filter_map(|e| match e {
                mvs_ui::menu::MenuInput::Wheel { notches } => Some(*notches),
                _ => None,
            })
            .sum();
        camera.zoom_by(zoom * dt * 10. + wheel);
        camera.zoom = camera.zoom.clamp(0.1, 5.);
        camera.pan_by(&m.cam.game_pov, dt * (right + analog(pad.axes[0])), dt * (up - analog(pad.axes[1])));
        camera.pan[0] = 0.;
        for v in &mut camera.pan {
            *v = v.clamp(-50_000., 50_000.);
        }
    }
}

/// Follow the same interpolated positions as the rendered fighters. A second easing pass
/// here would make the view trail the fighter, particularly when slowing or stepping time.
fn follow_target(w: &World, target: Target, poser: &ViewPoser, cam: &mut MatchCamera, alpha: f32) -> Option<Camera> {
    let mut pivot = [0.; 3];
    let mut count = 0;
    for f in sim::targets(w, target) {
        let Some(p) = poser.hud_point(w, f, alpha) else { continue };
        if p.x.is_finite() && p.y.is_finite() {
            pivot[1] -= p.x;
            pivot[2] += p.y;
            count += 1;
        }
    }
    if count == 0 {
        return None;
    }
    let pivot = pivot.map(|n| n / f64::from(count));
    // Place the underlying rig first. Its distance and projection can change between
    // renders of a single tick. The poser and audio listener use the final rig pose.
    let game = cam.camera(alpha);
    let (_, distance) = pivot_of(&cam.game_pov);
    let follow = FreeCam::held_at(pivot, distance, 0., 0., 0.8);
    let (camera, pov) = follow.camera(&cam.game_pov, &game);
    cam.rig.pov = pov;
    cam.rig.root = pov.pos;
    Some(camera)
}

#[derive(Default)]
struct Batch {
    done: usize,
    last: Option<Command>,
    limit: Option<String>,
}

/// Manual placements are independent points, including repeated taps on the same spot.
fn single(spawn: sim::Spawn) -> sim::Spawn {
    sim::Spawn { count: 1, formation: sim::Formation::Stack, ..spawn }
}

impl Stage {
    fn batch(
        &self,
        world: &mut World,
        points: Vec<[f32; 2]>,
        spawn: sim::Spawn,
        mut record: impl FnMut(&Command),
    ) -> Batch {
        let spawn = single(spawn);
        let mut batch = Batch::default();
        let mut events = Vec::new();
        for uv in points {
            let mut cmd = Command::Spawn(spawn.clone());
            if !self.place(world, &mut cmd, uv) {
                continue;
            }
            if let Err(why) = edit_world(world, &cmd) {
                batch.limit = Some(why);
                break;
            }
            // edit_world clears the previous command's events. Present them in placement
            // order even when the last request hits capacity while the Lab is frozen.
            events.append(&mut world.events);
            record(&cmd);
            batch.done += 1;
            batch.last = Some(cmd);
            if let Some(s) = &mut world.sandbox
                && !s.message.is_empty()
            {
                batch.limit = Some(std::mem::take(&mut s.message));
                break;
            }
        }
        if batch.done > 0 {
            world.events = events;
        }
        batch
    }

    fn ghosts(&self, w: &World, camera: &Camera, size: [u32; 2], menu: &mut SandboxMenu) {
        menu.ghosts.clear();
        if !menu.placing {
            return;
        }
        let Some(Command::Spawn(r) | Command::Stream(r, ..)) = menu.placement_command() else { return };
        let mut spawn = single(r.clone());
        let owner = sim::targets(w, spawn.owner).first().copied();
        // Keep one marker per tap, then the cursor, even when no further spawns fit.
        for &uv in menu.pending.iter().chain(std::iter::once(&menu.placement)) {
            let point = self.plane(uv).and_then(|center| {
                spawn.position = Some(center);
                let [x, y] = sim::crowd::position(w, &spawn, owner?, 0);
                project(camera, size, f64::from(x), f64::from(y), 0.)
            });
            let screen =
                point.map_or_else(|| [uv[0] * size[0] as f32, uv[1] * size[1] as f32], |p| p.map(|x| x as f32));
            menu.ghosts.push(screen);
        }
    }
}

impl Session {
    pub(super) fn finish_placement(
        &mut self,
        m: &mut MatchLoop,
        sh: &mut Shell,
        points: Vec<[f32; 2]>,
        spawn: sim::Spawn,
    ) -> Update {
        let total = points.len();
        let kind = spawn.kind.clone();
        let batch = self.stage.batch(&mut m.world, points, spawn, |cmd| self.presets.command(cmd));
        let update = if let Some(last) = batch.last {
            self.history.changed(m, &last);
            if let Command::Spawn(request) = last {
                self.placed = Some(request);
            }
            Update::Place
        } else {
            Update::None
        };
        let feedback = |why: String| {
            if batch.done == 0 { why } else { words::placement_partial(&kind, batch.done, total, &why) }
        };
        if let Some(why) = batch.limit {
            self.blocked_sound(sh, m.real);
            self.menu.notice = feedback(why);
            self.menu.open = false;
        } else if batch.done == 0 || batch.done < total {
            self.menu.notice = feedback(words::NO_POINT.into());
            self.menu.open = true;
        } else {
            let large_crowd = matches!(kind, sim::SpawnKind::Bot(_))
                && self.menu.extras < sim::BATCH_LIMIT
                && self.menu.extras + batch.done >= sim::BATCH_LIMIT;
            self.menu.notice = words::placed(&kind, batch.done, large_crowd);
            self.menu.open = false;
        }
        update
    }

    pub(in crate::run) fn follow_camera(
        &self,
        w: &World,
        poser: &ViewPoser,
        cam: &mut MatchCamera,
        alpha: f32,
    ) -> Option<Camera> {
        // None keeps the manually panned free camera. All restores the match camera.
        if self.menu.build.active {
            return None;
        }
        let target = self.menu.camera?;
        cam.free = None;
        if target == Target::All {
            return None;
        }
        follow_target(w, target, poser, cam, alpha)
    }

    pub(in crate::run) fn draw(
        &mut self,
        w: &World,
        poser: &ViewPoser,
        alpha: f32,
        bundle: &Bundle,
        mut canvas: Canvas<'_>,
    ) {
        self.stage.drawn = Some(canvas.camera.clone());
        self.menu.size = canvas.size.map(|n| n as f32);
        self.stage.ghosts(w, canvas.camera, canvas.size, &mut self.menu);
        // Keep the label on the same frame as the fighter, including during slow playback.
        if self.menu.build.active {
            self.build_overlay(w);
        } else if let Target::One(i) = self.menu.target
            && let Some(&f) = sim::fighters(w).get(i)
            && let Some(at) = poser.hud_point(w, f, alpha)
        {
            let tag = mvs_ui::menu::screens::sandbox::fighter_tag(w, f, i);
            let above = fighter::actor_y(w, f) + fighter::capsule_half(w, f) - fighter::mesh_wy(w, f);
            canvas.label(at.x, at.y + f64::from(above) + 25., &[tag], [255, 222, 64], -20.);
        }
        mvs_ui::menu::screens::sandbox::draw(&self.menu, bundle, canvas.fonts, canvas.list, self.menu.size);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn camera() -> Camera {
        Camera {
            origin: [-1800., 250., -125.],
            translated_world_to_view: [[0., 0., 1., 0.], [-1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 0., 1.]],
            view_to_clip: [[0.8, 0., 0., 0.], [0., 1.7, 0., 0.], [0.12, -0.05, 0., 1.], [0., 0., 10., 0.]],
        }
    }

    #[test]
    fn placement_is_inverse_of_rendered_projection() {
        let cam = camera();
        let p = project(&cam, [1280, 720], -80., -15., 0.).unwrap();
        let s = Stage { drawn: Some(cam) };
        let [x, y] = s.plane([(p[0] / 1280.) as f32, (p[1] / 720.) as f32]).unwrap();
        assert!((x + 80.).abs() < 0.001 && (y + 15.).abs() < 0.001);
        assert!(s.plane([f32::NAN, 0.]).is_none());
    }

    fn lab() -> Option<(mvs_store::Store, World)> {
        let root = std::env::var_os("MVS_STORE").map_or_else(mvs_store::dev_store_dir, std::path::PathBuf::from);
        let Ok(store) = mvs_store::Store::open(root) else {
            eprintln!("no dev store: skipped");
            return None;
        };
        let setup = mvs_sim::MatchSetup { flow: false, rules: None, ..crate::run::default_setup() };
        let data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
        let mut world = World::new(data.into(), 7, &setup).unwrap();
        sim::enable(&mut world);
        Some((store, world))
    }

    #[test]
    fn follow_centers_the_drawn_pose_between_ticks() {
        let Some((store, mut w)) = lab() else { return };
        let mut poser = ViewPoser::new(&store, &w).unwrap();
        let mut cam = MatchCamera::new(&w, 16. / 9.);
        let spawn = sim::Spawn { count: 2, behavior: sim::Behavior::Idle, ..sim::Spawn::default() };
        sim::crowd::spawn(&mut w, &spawn).unwrap();
        poser.place(&w);
        cam.step(&w);
        let extra = w.players.len();
        for f in sim::fighters(&w) {
            let b = &mut w.fighter_mut(f).body;
            b.prev_x = b.x;
            b.prev_y = b.y;
            b.x += 60.;
            b.y += 30.;
        }
        poser.place(&w);
        cam.step(&w);

        for target in [Target::Me, Target::One(extra), Target::Bots] {
            let ids = sim::targets(&w, target);
            if target == Target::Bots {
                assert!(ids.len() >= 2);
            }
            let at = |a| poser.hud_point(&w, ids[0], a).unwrap();
            assert!((at(1.).x - at(0.).x - 60.).abs() < 0.01);
            // Several draws of one tick, then the same frozen frame twice.
            for alpha in [0., 0.125, 0.5, 0.75, 1., 1.] {
                let view = follow_target(&w, target, &poser, &mut cam, alpha).unwrap();
                let mut center = [0., 0.];
                for &f in &ids {
                    let p = poser.hud_point(&w, f, alpha).unwrap();
                    center[0] += p.x / ids.len() as f64;
                    center[1] += p.y / ids.len() as f64;
                }
                let [x, y] = project(&view, [1280, 720], center[0], center[1], 0.).unwrap();
                assert!((x - 640.).abs() < 0.01 && (y - 360.).abs() < 0.01, "{target:?} {alpha}: {x}, {y}");
                assert!((pivot_of(&cam.rig.pov).1 - pivot_of(&cam.game_pov).1 * 0.8).abs() < 0.01);
            }
        }
        assert!(follow_target(&w, Target::One(999), &poser, &mut cam, 1.).is_none());
    }

    #[test]
    fn overlapping_taps_keep_their_events_and_stop_at_capacity() {
        let Some((_store, mut world)) = lab() else { return };
        let spawn = sim::Spawn { count: sim::BATCH_LIMIT, behavior: sim::Behavior::Idle, ..sim::Spawn::default() };
        sim::crowd::spawn(&mut world, &spawn).unwrap();
        let left = sim::MAX_TARGETS - sim::fighters(&world).len();
        sim::crowd::spawn(&mut world, &sim::Spawn { count: left - 2, ..spawn.clone() }).unwrap();
        let stage = Stage { drawn: Some(camera()) };
        let tap = [0.54, 0.4];
        let points = vec![tap, tap, [0.6, 0.7]];
        let mut saved = Vec::new();
        let batch = stage.batch(&mut world, points, spawn, |cmd| saved.push(cmd.clone()));
        assert_eq!(batch.done, 2);
        assert!(batch.limit.is_some());
        assert_eq!(batch.last.as_ref(), saved.last());
        assert_eq!(saved.len(), 2);
        assert_eq!(saved[0], saved[1]);
        let Command::Spawn(request) = &saved[0] else { panic!("expected spawn") };
        assert_eq!(request.count, 1);
        assert_eq!(request.position, stage.plane(tap));
        let adds = world.events.iter().filter(|e| matches!(e, mvs_sim::Event::PriorityAdd { .. })).count();
        assert_eq!(adds, 2);

        // A removed bot changes the target list index, not the number the picker and HUD show.
        let first = world.players.len();
        let roster = sim::fighters(&world);
        let next = roster[first + 1];
        sim::crowd::remove(&mut world, roster[first]).unwrap();
        assert_eq!(sim::fighters(&world)[first], next);
        assert_eq!(mvs_ui::menu::screens::sandbox::fighter_number(&world, next, first), first + 1);
    }
}
