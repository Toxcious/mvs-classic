//! C017_CannonShotAim @1643-2019 normalizes from the wrist in 3D before dropping the depth axis.

use mvs_sim::actors::{ProjectileClass, WorldActorClass, WorldActorState};
use mvs_sim::chars::iron_giant::{giant_w, pawn::set_alternate_mode};
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::registry::ActorHooks;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::{Real, World};
use mvs_sim_trace::harness;

fn fire(w: &mut World, extra: Real, facing: Real) -> (Real, Real) {
    let (id, _) = w
        .actors
        .actors
        .iter()
        .find(|(_, a)| a.class == WorldActorClass::C017CannonShotAim && !a.dead)
        .expect("down special spawned the cannon aimer");
    let a = w.actors.actors.get_mut(id).unwrap();
    let WorldActorState::CannonAim(aim) = &mut a.state else { panic!("cannon aim") };
    aim.offset += extra;
    let ActorHooks::World(hooks) = w.registry.actors.get("C017_CannonShotAim_C").unwrap().hooks else {
        panic!("cannon aimer hooks");
    };
    (hooks.activate.unwrap())(w, id);
    let (_, shot) = w.actors.projectiles.iter().find(|(_, p)| p.class == ProjectileClass::C017CannonShot).unwrap();
    assert!(shot.vx * facing > 0.0 && shot.vy < 0.0, "shot travels forward and down");
    (shot.init_speed.unwrap(), shot.max_speed)
}

#[test]
fn the_same_wrist_depth_reduces_a_near_shots_speed_more() {
    let player = |ch: &str| MatchPlayer { character: Some(ch.into()), ..Default::default() };
    let setup = MatchSetup { players: vec![player("irongiant"), player("shaggy")], ..Default::default() };
    let Some(mut h) = harness::fresh(&setup, 1) else { return };
    for _ in 0..40 {
        h.step(&[NO_INPUT; 2]);
    }
    let g = h.fighter(0);
    giant_w(&mut h.w, g).hover_rage.as_mut().unwrap().rage = 100.0;
    set_alternate_mode(&mut h.w, g, true);
    for facing in [1.0, -1.0] {
        let mut w = h.w.clone();
        w.fighter_mut(g).body.facing_dir = facing;
        w.step(&[InputState { y: -1.0, special: true, ..NO_INPUT }, NO_INPUT]);
        for _ in 0..30 {
            w.step(&[InputState { special: true, ..NO_INPUT }, NO_INPUT]);
        }
        // Activate twice from exactly the same weapon pose, changing only the aim point.
        let (near, near_cap) = fire(&mut w.clone(), 0.0, facing);
        let (far, far_cap) = fire(&mut w, 1000.0, facing);
        assert!(near < far && far < 5000.0, "facing {facing}, near {near}, far {far}");
        assert_eq!((near_cap, far_cap), (5000.0, 5000.0));
    }
}
