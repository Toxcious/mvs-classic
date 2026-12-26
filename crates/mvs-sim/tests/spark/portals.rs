//! Drive paired gates through the public guest API, including rollback at entry and release.
use super::{build, press, replay, spark, special, step_pair, words};
use mvs_sim::{
    InputState, World,
    package::script,
    world::{blast, stage},
};

fn pair(mask: i32, x: i32) -> World {
    let code = wat::parse_str(format!(
        r#"(module
        (import "mvs_v1" "puppet" (func $spawn (param i32 i32 i32 f32 f32 i32 f32 f32 i32)))
        (import "mvs_v1" "gate" (func $gate (param i32 i32 f32 f32 f32 f32 f32 i32 i32)))
        (import "mvs_v1" "portal" (func $get (param i32) (result f32)))
        (import "mvs_v1" "fighter" (func $fighter (param i32 i32) (result f32)))
        (import "mvs_v1" "pressed" (func $pressed (param i32) (result i32)))
        (import "mvs_v1" "consume" (func $consume (param i32)))
        (import "mvs_v1" "write_i32" (func $write (param i32 i32)))
        (memory (export "memory") 1 1)
        (func (export "hit_given") (param f32))
        (func (export "before_control") (local $y f32)
            (local.set $y (f32.add (call $fighter (i32.const 0) (i32.const 1)) (f32.const 12)))
            (call $write (i32.const 0) (i32.trunc_f32_s (call $get (i32.const 1))))
            (if (call $pressed (i32.const 2)) (then
                (call $consume (i32.const 2))
                (call $spawn (i32.const 0) (i32.const 0) (i32.const 1)
                    (f32.const -220) (f32.const 40) (i32.const 90)
                    (f32.const 0) (f32.const 0) (i32.const 0))))
            (if (call $pressed (i32.const 1)) (then
                (call $consume (i32.const 1))
                (call $write (i32.const 1) (i32.const 77))
                (call $gate (i32.const 0) (i32.const 1) (f32.const {x}) (local.get $y)
                    (f32.const 320) (local.get $y) (f32.const 40) (i32.const 18) (i32.const {mask}))))
            (if (call $pressed (i32.const 0)) (then
                (call $consume (i32.const 0))
                (call $gate (i32.trunc_f32_s (call $get (i32.const 0))) (i32.const -1)
                    (f32.const 0) (f32.const 0) (f32.const 0) (f32.const 0) (f32.const 0) (i32.const 0) (i32.const 0))))))"#
    )).unwrap();
    let mut w = build(2, spark::WINCH, &code);
    spark::in_range(&mut w);
    w
}

#[test]
#[ignore = "needs MVS_STORE"]
fn transit_latches_until_exit_and_expires_once() {
    let mut w = pair(1, 0);
    let a = w.players[0];
    step_pair(&mut w, special(), InputState::default());
    assert_eq!(words(&w, 0)[1], 77);
    assert_eq!(w.fighter(a).body.x, 320.);
    replay(&mut w, |w| {
        for _ in 0..5 {
            press(w, InputState::default());
            assert_eq!(w.fighter(a).body.x, 320.);
        }
        assert_eq!(words(w, 0)[0], 13);
        for x in [220., 320.] {
            let b = &mut w.fighter_mut(a).body;
            b.x = x;
            b.prev_x = x;
            press(w, InputState::default());
        }
        assert_eq!(w.fighter(a).body.x, 0.);
        for _ in 0..15 {
            press(w, InputState::default());
        }
        assert_eq!(script::portal(w, a)[..2], [1., 0.]);
    });
}

#[test]
#[ignore = "needs MVS_STORE"]
fn masks_obstruction_and_stock_loss() {
    let mut w = pair(1, 94);
    let b = w.players[1];
    step_pair(&mut w, special(), InputState::default());
    assert_eq!(w.fighter(b).body.x, 94.);
    let mut w = pair(4, 94);
    let a = w.players[0];
    let b = w.players[1];
    let shape = stage::RuntimeSolidSpec {
        cls: "wall".into(),
        floor: true,
        center: [0., -320., w.fighter(a).body.y + 12.],
        half_extent: [60., 55., 60.],
        component: w.fighter(a).ch,
        flags: None,
        rot: None,
    };
    assert!(stage::add_runtime_solid(&mut w, 71, &shape));
    step_pair(&mut w, special(), InputState::default());
    assert_eq!(w.fighter(b).body.x, 94.);
    replay(&mut w, |w| {
        stage::remove_runtime_solid(w, 71);
        press(w, InputState::default());
        assert_eq!(w.fighter(b).body.x, 320.);
        w.fighter_mut(a).body.x = 100000.;
        blast::check_blast(w, a);
        press(w, InputState::default());
        assert_eq!(script::portal(w, a)[1], 0.);
    });
}

#[test]
#[ignore = "needs MVS_STORE"]
fn stale_and_overlapping_orders_are_atomic() {
    for x in [300, 180] {
        let mut w = pair(1, x);
        let a = w.players[0];
        if x == 180 {
            step_pair(&mut w, special(), InputState::default());
            step_pair(&mut w, InputState { attack: true, ..Default::default() }, InputState::default());
            assert_eq!(script::portal(&w, a)[..2], [1., 0.]);
        }
        let before = words(&w, 0).to_vec();
        step_pair(&mut w, special(), InputState::default());
        assert_eq!(words(&w, 0), before);
        assert_eq!(script::portal(&w, a)[1], 0.);
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn shared_exit_stays_latched_when_the_first_pair_closes() {
    let mut w = pair(7, 0);
    let [a, b] = [w.players[0], w.players[1]];
    step_pair(&mut w, special(), special());
    assert_eq!(w.fighter(a).body.x, 320.);
    assert_eq!(script::portal(&w, b)[1], 18.);
    step_pair(&mut w, InputState { attack: true, ..Default::default() }, InputState::default());
    assert_eq!(script::portal(&w, a)[1], 0.);
    for _ in 0..3 {
        step_pair(&mut w, InputState::default(), InputState::default());
        assert_eq!(w.fighter(a).body.x, 320.);
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn ally_gate_admits_a_teammate_and_preserves_motion() {
    let mut w = pair(2, 94);
    let [a, b] = [w.players[0], w.players[1]];
    w.fighter_mut(b).team.team = w.fighter(a).team.team;
    w.fighter_mut(b).body.vx = 420.;
    let mut control = w.clone();
    press(&mut control, InputState::default());
    step_pair(&mut w, special(), InputState::default());
    assert_eq!(w.fighter(b).body.x, 320.);
    assert!(w.fighter(b).body.vx > 0.);
    assert_eq!(w.fighter(b).body.vx, control.fighter(b).body.vx);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn summons_require_both_permission_and_owner_relation() {
    for (mask, expected) in [(1, -220.), (12, -220.), (9, 320.)] {
        let mut w = pair(mask, -220);
        press(&mut w, InputState { jump: true, ..Default::default() });
        for _ in 0..15 {
            press(&mut w, InputState::default());
        }
        let m = w.pawns.as_ref().unwrap().iter().copied().find(|f| w.fighter(*f).life.is_minion).unwrap();
        step_pair(&mut w, special(), InputState::default());
        assert_eq!(w.fighter(m).body.x, expected, "mask {mask}");
    }
}
