//! WW_ShieldActor BlockCollision catches BugsBunnyRocketFProjectile by its forward HitBox.
//! The actor location supplies BlockHitLocation after the overlap begins.

use mvs_sim::actors::WorldActorClass;
use mvs_sim::actors::projectile::{hit_collision, hit_xy};
use mvs_sim::actors::shield_actor::{live, meets, meets_comp, shield_of, shield_step};
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::world::spawning::comp_spawn_projectile;
use mvs_sim_trace::harness;

const NONE: [InputState; 2] = [NO_INPUT; 2];

#[test]
fn wonder_womans_shield_catches_the_leading_edge_of_bugs_rocket() {
    for facing in [-1.0, 1.0] {
        let player =
            |c: &str, team| MatchPlayer { character: Some(c.to_owned()), team: Some(team), ..MatchPlayer::default() };
        let setup = MatchSetup { players: vec![player("wonderwoman", 0), player("bugs", 1)], ..MatchSetup::default() };
        let Some(mut h) = harness::fresh(&setup, 1) else { return };
        for _ in 0..60 {
            h.step(&NONE);
        }
        let bugs = h.fighter(1);
        for (f, side) in [(h.fighter(0), facing), (bugs, -facing)] {
            let b = &mut h.w.fighter_mut(f).body;
            (b.x, b.prev_x, b.facing_dir) = (-700.0 * side, -700.0 * side, side);
        }

        // Let the rocket enable its own HitBox @388-399 out of reach of either fighter.
        let cls = h.w.lit("BugsBunnyRocketFProjectile_C");
        // InitialMovementDirection.Y is local to Bugs, who already faces the shield.
        let dir = [Some(0.0), Some(1.0), Some(0.0)];
        let rocket = comp_spawn_projectile(&mut h.w, bugs, cls, 800.0 * facing, 650.0, dir, 1200.0, 1200.0, None)
            .expect("the rocket");
        for _ in 0..6 {
            h.step(&NONE);
        }
        let id = (0..60)
            .find_map(|tick| {
                h.step(&[InputState { x: facing, special: tick == 0, ..NO_INPUT }, NO_INPUT]);
                h.w.actors.actors.iter().find_map(|(id, a)| {
                    (!a.dead && a.class == WorldActorClass::WWShieldActor && shield_of(a).is_some_and(live))
                        .then_some(id)
                })
            })
            .expect("Wonder Woman raised her shield");

        let s = shield_of(h.w.actors.actors.get(id).unwrap()).unwrap();
        let b = s.box_.expect("BlockCollision");
        let p = h.w.actors.projectiles.get(rocket).expect("the rocket is still flying");
        assert!(hit_collision(p) && meets_comp(&h.w, rocket, h.w.lit("HitBox")));
        let (x, y) = hit_xy(&h.w, p);
        let lead = (p.x - x) * facing;
        assert!(lead > 2.0, "HitBox is ahead of the root by {lead}");
        let edge = b.hx + p.hit_radius;
        let seq = p.seq;
        let (sx, sy) = (s.x, s.y - (y - p.y));

        // At the trailing edge only the root is close enough. The hit sphere has already passed.
        let p = h.w.actors.projectiles.get_mut(rocket).unwrap();
        (p.x, p.y) = (sx - facing * (edge - 1.0), sy);
        let s = shield_of(h.w.actors.actors.get(id).unwrap()).unwrap();
        let behind = meets(&h.w, s, rocket, &b);

        // On approach the hit sphere crosses the front face one unit before this sample.
        h.w.actors.projectiles.get_mut(rocket).unwrap().x = sx + facing * (edge + lead - 1.0);
        shield_step(&mut h.w, id);
        assert!(h.w.actors.projectiles.get(rocket).is_none_or(|p| p.dead), "Blocked destroys the rocket at once");
        assert!(shield_of(h.w.actors.actors.get(id).unwrap()).unwrap().inside.contains(&seq));
        assert!(!behind, "an overlap with the root alone cannot block");
    }
}
