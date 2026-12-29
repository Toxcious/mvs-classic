//! Reindog's lingering fire has CanTakeDamage off. DamageAndLaunch @51 returns Hit = false,
//! so neither a shot nor a thrown item should spend its hit on the flames.

use mvs_sim::InputState;
use mvs_sim::actors::{ActorRef, ProjectileClass, ProjectileId};
use mvs_sim::combat::spawned_hits::projectile_hits_projectile;
use mvs_sim::input::NO_INPUT;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::world::spawning::comp_spawn_projectile;
use mvs_sim_trace::harness;

fn against_reindog(attacker: &str) -> MatchSetup {
    let player =
        |c: &str, team| MatchPlayer { character: Some(c.to_owned()), team: Some(team), ..MatchPlayer::default() };
    MatchSetup { players: vec![player(attacker, 0), player("creature", 1)], ..MatchSetup::default() }
}

#[test]
fn a_destroy_projectiles_shot_flies_through_an_enemy_fire_wall() {
    let setup = against_reindog("bugs");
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

fn throw_through_fire(fire: ProjectileClass) {
    let mut setup = against_reindog("batman");
    if fire == ProjectileClass::FireStormHazard {
        setup.players[1].perks.push("Perk_Creature_FireStorm".into());
    }
    let Some(mut h) = harness::fresh(&setup, 1) else {
        eprintln!("note: no store; nothing checked");
        return;
    };
    for _ in 0..90 {
        h.step(&[NO_INPUT, NO_INPUT]);
    }
    let (batman, reindog) = (h.fighter(0), h.fighter(1));
    for (fighter, x, facing) in [(batman, -800.0, 1.0), (reindog, 800.0, -1.0)] {
        let body = &mut h.w.fighter_mut(fighter).body;
        (body.x, body.prev_x, body.facing_dir) = (x, x, facing);
    }

    // Let down special land before Batman throws. The traveling fireball can clank.
    let down_special = InputState { special: true, y: -1.0, ..NO_INPUT };
    for t in 0..165 {
        h.step(&[NO_INPUT, if t < 4 { down_special } else { NO_INPUT }]);
    }
    let shots = &h.w.actors.projectiles;
    assert!(!shots.iter().any(|(_, p)| !p.dead && p.class == ProjectileClass::Firebolt));
    let (wall, _) = shots.iter().find(|(_, p)| !p.dead && p.class == fire).expect("down special left fire");

    let batarang = h.w.lit("Item_BatarangV2_C");
    let mut touched = false;
    for t in 0..70 {
        h.step(&[InputState { attack: t < 4, ..NO_INPUT }, NO_INPUT]);
        if let Some((_, item)) = h.w.actors.items.iter().find(|(_, i)| !i.dead && i.cls == batarang)
            && item.overlapping.contains(&ActorRef::Projectile(wall))
        {
            touched = true;
            assert!(item.hit_on && item.vx > 0.0, "the fire stopped the Batarang");
        }
        if h.w.fighter(reindog).stats.damage > 0.0 {
            break;
        }
    }
    assert!(touched, "the Batarang must overlap the fire");
    assert!(h.w.fighter(reindog).stats.damage > 0.0, "the Batarang must hit Reindog");
    assert!(h.w.actors.projectiles.get(wall).is_some_and(|p| !p.dead), "the fire must remain");
}

#[test]
fn batarang_flies_through_reindogs_ground_fire() {
    throw_through_fire(ProjectileClass::FireWallHazard);
}

#[test]
fn batarang_flies_through_reindogs_fire_storm() {
    throw_through_fire(ProjectileClass::FireStormHazard);
}
