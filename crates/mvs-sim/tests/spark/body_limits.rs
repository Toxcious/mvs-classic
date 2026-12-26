//! A small guest spends a pair of reservations on each special edge.
use super::{build, replay, spark, words};
use mvs_sim::{InputState, World, package::script, world::reset};

fn world(players: usize) -> World {
    let code = wat::parse_str(
        r#"(module
        (import "mvs_v1" "body" (func $body (param i32 i32) (result f32)))
        (import "mvs_v1" "puppet" (func $send (param i32 i32 i32 f32 f32 i32 f32 f32 i32)))
        (import "mvs_v1" "pressed" (func $pressed (param i32) (result i32)))
        (import "mvs_v1" "write_i32" (func $write (param i32 i32)))
        (memory (export "memory") 1 1)
        (func (export "hit_given") (param f32))
        (func $gen (param i32) (result i32)
            (i32.trunc_f32_s (call $body (local.get 0) (i32.const 12))))
        (func $spawn (param i32 f32)
            (call $send (local.get 0) (call $gen (local.get 0)) (i32.const 1)
                (local.get 1) (f32.const 80) (i32.const 1)
                (f32.const 0) (f32.const 0) (i32.const 0)))
        (func (export "before_control")
            (call $write (i32.const 1) (call $gen (i32.const 0)))
            (if (call $pressed (i32.const 1)) (then
                (call $write (i32.const 0) (i32.add (i32.const 1) (call $gen (i32.const 0))))
                (call $spawn (i32.const 0) (f32.const 120))
                (call $spawn (i32.const 1) (f32.const -120))))))"#,
    )
    .unwrap();
    build(players, spark::WINCH, &code)
}

fn step(w: &mut World, request: bool) {
    let input = if request { spark::special() } else { InputState::default() };
    w.step(&vec![input; w.players.len()]);
    w.events.clear();
}

#[test]
#[ignore = "needs MVS_STORE"]
fn reservations_share_the_live_limit_in_player_order() {
    let mut w = world(3);
    replay(&mut w, |w| step(w, true));
    assert_eq!((words(&w, 0)[0], words(&w, 1)[0], words(&w, 2)[0]), (1, 1, 0));
    assert!(script::inspect(&w, w.players[2]).unwrap().notice.unwrap().contains("match body limit"));
    replay(&mut w, |w| step(w, false));
    assert_eq!(w.pawns.as_ref().unwrap().len(), 7);
    step(&mut w, false);
    assert_eq!(w.pawns.as_ref().unwrap().len(), 3);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn full_reset_reclaims_body_budget_and_restores_the_original_handles() {
    let mut w = world(2);
    for _ in 0..8 {
        step(&mut w, true);
        step(&mut w, false);
        assert_eq!(w.pawns.as_ref().unwrap().len(), 6);
        step(&mut w, false);
    }
    let retired: Vec<_> = w.fighters.ids().filter(|&id| !w.players.contains(&id)).collect();
    assert_eq!(retired.len(), 32);
    replay(&mut w, |w| step(w, true));
    assert_eq!(&words(&w, 0)[..2], &[8, 8]);
    assert!(super::read(&w).notice.unwrap().contains("match body spawn limit"));
    replay(&mut w, reset::reset);
    assert_eq!(w.fighters.len(), 2);
    for _ in 0..90 {
        step(&mut w, false);
    }
    step(&mut w, true);
    step(&mut w, false);
    assert_eq!(w.pawns.as_ref().unwrap().len(), 6);
    assert_eq!(&words(&w, 0)[..2], &[1, 0]);
    assert!(retired.iter().all(|&id| !w.fighters.contains(id)));
}

#[test]
#[ignore = "needs MVS_STORE"]
fn blocked_after_reservation_retires_only_the_failed_handle() {
    let mut w = world(2);
    let owner = w.players[0];
    step(&mut w, true);
    let limit = w.stage.blast.right;
    let b = &mut w.fighter_mut(owner).body;
    b.x = limit - 80.;
    b.prev_x = b.x;
    b.facing_dir = 1.;
    replay(&mut w, |w| step(w, false));
    assert_eq!(words(&w, 0)[1], 1);
    let count =
        w.pawns.as_ref().unwrap().iter().filter(|&&id| w.fighter(id).life.minion_creator == Some(owner)).count();
    assert_eq!(count, 1);
}
