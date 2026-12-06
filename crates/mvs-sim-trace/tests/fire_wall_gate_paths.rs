//! A shot that destroys projectiles meeting an enemy fire wall (FireWallHazard_C, CanTakeDamage false): the build's
//! DamageAndLaunch ends at @51 (Hit = false), so the shot's HitNonPlayer never runs and it flies on. On a
//! fresh World of Bugs against Reindog; without a store the test checks nothing.

use mvs_sim::actors::ProjectileId;
use mvs_sim::combat::spawned_hits::projectile_hits_projectile;
use mvs_sim::input::NO_INPUT;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::world::spawning::comp_spawn_projectile;
use mvs_sim_trace::harness;

#[test]
fn a_destroy_projectiles_shot_flies_through_an_enemy_fire_wall() {
    let player =
        |c: &str, team| MatchPlayer { character: Some(c.to_owned()), team: Some(team), ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player("bugs", 0), player("creature", 1)], ..MatchSetup::default() };
    let Some(mut h) = harness::fresh(&setup, 1) else {
        eprintln!("note: no store; nothing checked");
        return;
    };
    for _ in 0..10 {
        h.step(&[NO_INPUT, NO_INPUT]);
    }
    let (bugs, enemy) = (h.fighter(0), h.fighter(1));
    let y = h.w.fighter(bugs).body.y + 1500.0;
    let up = [Some(0.0), Some(0.0), Some(1.0)];
    let shot_cls = h.w.lit("PieProjectile_C");
    let wall_cls = h.w.lit("FireWallHazard_C");
    let shot = comp_spawn_projectile(&mut h.w, bugs, shot_cls, 0.0, y, up, 1000.0, 3250.0, None).expect("the shot");
    let wall = comp_spawn_projectile(&mut h.w, enemy, wall_cls, 0.0, y, up, 0.0, 3250.0, None).expect("the wall");
    h.w.actors.projectiles.get_mut(shot).unwrap().hit.destroy_projectiles = Some(true);
    projectile_hits_projectile(&mut h.w, shot, wall, false);
    let alive = |w: &mvs_sim::World, id: ProjectileId| w.actors.projectiles.get(id).is_some_and(|p| !p.dead);
    assert!(alive(&h.w, shot), "the shot flew on");
    assert!(alive(&h.w, wall), "the wall stands");
}
