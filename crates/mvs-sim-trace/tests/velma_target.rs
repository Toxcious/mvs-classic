//! VelmamSassFollowUpProjectile searches the Pawn channel after Delay(0) (@15-67).
//! An attached Gizmo has no collision until he leaves his teammate's back.

use mvs_sim::actors::ActorRef;
use mvs_sim::chars::gizmo::attach::ally_attach;
use mvs_sim::chars::velma::mark::SASS_FOLLOW_UP;
use mvs_sim::fighter::{FighterId, actor_collision_off, actor_y, set_grounded};
use mvs_sim::input::NO_INPUT;
use mvs_sim::math::ue::size2d;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::world::World;
use mvs_sim::world::spawning::comp_spawn_projectile;
use mvs_sim_trace::harness;

fn target(w: &mut World, velma: FighterId, gizmo: FighterId, carrier: FighterId) -> ActorRef {
    let class = w.names.get(SASS_FOLLOW_UP).expect("Velma's follow-up");
    let shot = comp_spawn_projectile(w, velma, class, 0.0, 770.0, [Some(0.0); 3], 0.0, 0.0, None).expect("follow-up");
    w.step(&[NO_INPUT; 4]);
    let distance = |f| size2d([w.fighter(f).body.x - w.fighter(velma).body.x, actor_y(w, f) - actor_y(w, velma)]);
    assert!(distance(gizmo) < distance(carrier), "Gizmo is the closer enemy");
    let p = w.actors.projectiles.get(shot).expect("live follow-up");
    p.buff_home.as_ref().expect("homing after Delay(0)").to
}

#[test]
fn the_follow_up_ignores_a_rider_until_he_detaches() {
    let player = |c: &str, team| MatchPlayer { character: Some(c.into()), team: Some(team), ..MatchPlayer::default() };
    let setup = MatchSetup {
        players: vec![player("velma", 0), player("shaggy", 0), player("gizmo", 1), player("shaggy", 1)],
        ..MatchSetup::default()
    };
    let Some(mut h) = harness::fresh(&setup, 1) else { return };
    for _ in 0..10 {
        h.step(&[NO_INPUT; 4]);
    }
    let (velma, ally, gizmo, carrier) = (h.fighter(0), h.fighter(1), h.fighter(2), h.fighter(3));
    // Velma is above the opposing pair, closer to the rider than to his carrier.
    for (f, x, y) in [(velma, -420.0, 940.0), (ally, -920.0, 600.0), (carrier, 360.0, 360.0)] {
        set_grounded(&mut h.w, f, false);
        h.w.fighter_mut(f).body.x = x;
        h.w.fighter_mut(f).body.y = y;
    }
    let attach = ally_attach(&h.w, gizmo).expect("Gizmo's attach").attach_to_actor;
    attach(&mut h.w, gizmo, Some(carrier), true);
    assert!(actor_collision_off(&h.w, gizmo));

    // Comp_C023A_AllyAttach @799 restores collision. Damage immunity alone doesn't hide a Pawn.
    let mut detached = h.w.clone();
    attach(&mut detached, gizmo, None, false);
    assert!(!actor_collision_off(&detached, gizmo));
    detached.fighter_mut(gizmo).invuln.damage_disabled = true;
    assert_eq!(target(&mut detached, velma, gizmo, carrier), ActorRef::Fighter(gizmo));
    assert_eq!(target(&mut h.w, velma, gizmo, carrier), ActorRef::Fighter(carrier));
}
