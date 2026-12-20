//! The custom game's final-hit camera. Fall back to the fighter centres on a seek past contact.

use mvs_sim::{World, world::KoZoom};
use mvs_view::{
    Camera, MatchCamera,
    free_cam::{FreeCam, pivot_of},
};

fn ease(x: f64) -> f64 {
    let v = x.clamp(0.0, 1.0);
    v * v * (3.0 - 2.0 * v)
}

/// Start at contact and give the normal camera control again as the launch gathers speed.
fn weight(age: f64) -> f64 {
    let frame = age * 60.0;
    1.0 - ease((frame - f64::from(KoZoom::CONTACT) - 3.0) / 8.0)
}

// Close quickly, recoil a little, then creep towards the suspended hit.
fn push(age: f64) -> f64 {
    let frame = age * 60.0;
    0.53 + 0.49 * ease(frame / 5.0) - 0.10 * ease((frame - 5.0) / 6.0) + 0.08 * ease((frame - 11.0) / 39.0)
}

#[derive(Clone, Copy)]
pub(super) struct Contact {
    tick: i32,
    point: [f64; 2],
    angle: f32,
}

impl Contact {
    // Match the native impact effect, including its height floor and nearest bone.
    pub(super) fn find(world: &World, z: KoZoom, fx: &mvs_render::fx::Fx) -> Option<Self> {
        let id = world.fighter(z.victim).id;
        world.events.iter().rev().find_map(|e| {
            if let mvs_sim::Event::HitVfx { victim, x, y, z_floor, vx, vy, .. } = *e
                && victim == id
            {
                let [_, u, v] = fx.nearest_bone(id, [0.0, f64::from(-x), f64::from(y.max(z_floor))]);
                return Some(Self { tick: z.at_tick, point: [u, v], angle: vy.atan2(-vx) });
            }
            None
        })
    }

    pub(super) fn for_hit(self, z: KoZoom) -> bool {
        self.tick == z.at_tick
    }
}

// Centimetres on the drawn meshes only. Keep the vibration tied to the match clock.
pub(super) fn shake(age: f32) -> f32 {
    let frame = age * 60.0;
    let amplitude = (23.0 - frame * 0.31).max(0.0) * ((KoZoom::CONTACT as f32 - frame) / 9.0).clamp(0.0, 1.0);
    let wave = [0.85, -0.6, 0.2, -0.95, 0.65, -0.35, 1.0, -0.55, 0.4, -0.85, 0.7];
    amplitude * wave[frame as usize % wave.len()]
}

// Separate stacked silhouettes equally about the hit, easing back before launch.
// The contact positions stay fixed even when the attack moves through the victim.
fn separation(dx: f32, dy: f32, age: f32) -> f32 {
    let release = ease((f64::from(age) * 60.0 - 42.0) / 8.0) as f32;
    let close = 1.0 - ease((f64::from(dy.abs()) - 175.0) / 150.0) as f32;
    dx.signum() * (180.0 - dx.abs()).max(0.0) * 0.5 * close * (1.0 - release)
}

pub(super) fn pose(
    world: &World,
    z: KoZoom,
    age: f32,
    angle: f32,
    fighters: &mut [mvs_view::FighterPose],
    actors: &mut [mvs_view::ActorPose],
) {
    use mvs_sim::actors::{ActorRef, WorldActorState};

    let victim = world.fighter(z.victim).id;
    let hitter = z.hitter.map(|f| world.fighter(f).id);
    // During the burst, other players can completely cover the contact. Leave
    // their simulation and sockets intact and restore them with the stage.
    let bystander = |id: i64| {
        z.age < KoZoom::CONTACT
            && hitter.is_some()
            && Some(id) != hitter.map(i64::from)
            && id != i64::from(victim)
            && world.players.len() > 2
            && world.players.iter().any(|&p| i64::from(world.fighter(p).id) == id)
    };
    let offset = z.hitter_point.map_or(0.0, |(x, y)| separation(z.x - x, y - z.y, age));
    let (up, right) = angle.sin_cos();
    let shift = shake(age);
    let place = |id: i64, meshes: &mut [mvs_view::MeshPose]| {
        let (x, y) = if id == i64::from(victim) {
            (shift * right - offset, shift * up)
        } else if hitter.map(i64::from) == Some(id) {
            (offset, 0.0)
        } else {
            return;
        };
        for mesh in meshes {
            // Suppress the native hit flash on the frozen pose only.
            if id == i64::from(victim) {
                for material in &mut mesh.materials {
                    for (key, value) in &mut material.scalars {
                        if key.eq_ignore_ascii_case("ColorMap") {
                            *value = 0.0;
                        }
                    }
                }
            }
            mesh.to_world[7] += x;
            mesh.to_world[11] += y;
        }
    };
    for fighter in fighters {
        if bystander(i64::from(fighter.fighter)) {
            fighter.hidden = true;
            fighter.outline = false;
        }
        place(i64::from(fighter.fighter), &mut fighter.meshes);
    }
    // Move replacement bodies with their owners. Detached projectiles keep their own positions.
    for actor in actors {
        let owner = if let Some(second) = &actor.second {
            second.fighter
        } else if let Some(ActorRef::Actor(id)) = actor.actor
            && let Some(a) = world.actors.actors.get(id)
            && matches!(a.state, WorldActorState::JakeHorse(_) | WorldActorState::JakeHouse(_))
        {
            world.fighter(a.owner).id
        } else {
            continue;
        };
        if bystander(i64::from(owner)) {
            actor.meshes.clear();
        } else {
            place(i64::from(owner), &mut actor.meshes);
        }
    }
}

// Frame both players, leaving room for the contact drift and the lens recoil.
fn composition(hit: [f64; 2], source: Option<[f64; 2]>, half: f64, aspect: f64) -> ([f64; 2], [f64; 2], f64) {
    let [x, y] = hit;
    let [dx, dy] = source.map_or([0.0; 2], |[u, v]| [u - x, v - y]);
    let distance = dx.hypot(dy);
    let contact = (0.32 * distance).min(half * 0.55) / distance.max(1.0);
    let center = [x + 0.5 * dx, y + 0.5 * dy];
    let padding = (half * 1.52).max(267.0);
    let span = (padding + 0.59 * dy.abs() + 0.1 * dx.abs()).max((padding + 0.59 * dx.abs()) / aspect);
    (center, [x + contact * dx, y + contact * dy], span)
}

pub(super) fn frame(
    world: &World,
    z: KoZoom,
    age: f32,
    rig: &mut MatchCamera,
    game: Camera,
    impact: Option<Contact>,
) -> (Camera, Option<[f32; 4]>) {
    let half = f64::from(mvs_sim::fighter::capsule_half(world, z.victim));
    let source = z.hitter_point.map(|(x, y)| [-f64::from(x), f64::from(y)]);
    let aspect = (game.view_to_clip[1][1] / game.view_to_clip[0][0]).abs();
    let half = z.hitter.map_or(half, |id| half.max(f64::from(mvs_sim::fighter::capsule_half(world, id))));
    let (center, contact, span) = composition([-f64::from(z.x), f64::from(z.y)], source, half, aspect);
    let (contact, angle) = impact.map_or_else(
        || {
            let a = source.map_or(0.0, |[u, v]| (f64::from(z.y) - v).atan2(-f64::from(z.x) - u));
            (contact, a as f32)
        },
        |hit| (hit.point, hit.angle),
    );
    let (pivot, dist) = pivot_of(&rig.game_pov);
    let amount = weight(f64::from(age));
    let mut shot = FreeCam::new(0.0, 0.0, 1.0);
    let frame = f64::from(age) * 60.0;
    let recoil = 0.047 * span * (frame * 0.92).sin() * (-0.32 * frame).exp();
    let (up, right) = f64::from(angle).sin_cos();
    let drift = ease(frame / 50.0) * 0.13;
    shot.pan = [
        0.0,
        (center[0] - pivot[1] + (contact[0] - center[0]) * drift + recoil * right) * amount,
        (center[1] - pivot[2] + (contact[1] - center[1]) * drift + recoil * up) * amount,
    ];

    let field = dist / game.view_to_clip[1][1];
    shot.lens = 1.0 + ((field / span).clamp(1.0, 4.6) - 1.0) * amount * push(f64::from(age));
    let (camera, pov) = shot.camera(&rig.game_pov, &game);
    rig.rig.pov = pov;
    rig.rig.root = pov.pos;
    (camera, Some([contact[0] as f32, contact[1] as f32, age * 60.0, angle]))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lens_releases_at_normal_speed() {
        assert_eq!(weight(0.0), 1.0);
        assert!(push(0.0) < push(0.1));
        assert!(push(0.09) > push(0.2));
        assert!(push(0.2) < push(0.81));
        assert_eq!(push(0.84), 1.0);
        assert!(shake(0.0).abs() > shake(0.7).abs());
        assert!(shake(0.2) * shake(0.217) < 0.0);
        assert_eq!(shake(0.84), 0.0);
        assert_eq!(weight(0.2), 1.0);
        assert_eq!(weight(0.88), 1.0);
        assert_eq!(weight(0.82), 1.0);
        assert!(weight(1.05) < weight(0.95));
        assert_eq!(weight(1.17), 0.0);
        assert_eq!(weight(1.02), 0.0);
    }
    #[test]
    fn stacked_poses_separate_only_during_contact() {
        assert_eq!(separation(60.0, 40.0, 0.3), 60.0);
        assert_eq!(separation(-60.0, 40.0, 0.3), -60.0);
        assert_eq!(separation(220.0, 40.0, 0.3), 0.0);
        assert_eq!(separation(0.0, 400.0, 0.3), 0.0);
        assert_eq!(separation(0.0, 40.0, 0.85), 0.0);
    }
    #[test]
    fn both_players_fit_during_the_push() {
        for source in [[2020.0, 30.0], [-1230.0, 900.0], [20.0, -1170.0]] {
            let hit = [20.0, 30.0];
            for aspect in [1.33, 1.78, 2.4] {
                let (center, contact, span) = composition(hit, Some(source), 200.0, aspect);
                assert!((contact[0] - hit[0]).hypot(contact[1] - hit[1]) <= 111.0);
                for point in [hit, source] {
                    for (axis, extent) in [span * aspect, span].into_iter().enumerate() {
                        let aim = center[axis] + 0.13 * (contact[axis] - center[axis]);
                        assert!((point[axis] - aim).abs() + 200.0 < extent / 1.02);
                    }
                }
            }
        }
    }
}
