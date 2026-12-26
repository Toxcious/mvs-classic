//! A remote attack belongs to the controller but starts beside the drone.
use super::{build, press, replay, spark, special, words};
use mvs_sim::InputState;

#[test]
#[ignore = "needs MVS_STORE"]
fn remote_hit_preserves_controller_and_child_across_rollback() {
    let code = wat::parse_str(
        r#"(module
        (import "mvs_v1" "direct" (func $direct (param i32 i32 i32 f32 f32 i32)))
        (import "mvs_v1" "direct_from" (func $from (param i32 i32 i32 f32 f32 i32 i32 i32)))
        (import "mvs_v1" "pressed" (func $pressed (param i32) (result i32)))
        (import "mvs_v1" "write_i32" (func $write (param i32 i32)))
        (import "mvs_v1" "event" (func $event (param i32) (result i32)))
        (memory (export "memory") 1 1)
        (func (export "before_control")
            (if (call $pressed (i32.const 1)) (then
                (call $direct (i32.const 5) (i32.const 0) (i32.const 1) (f32.const 0) (f32.const 0) (i32.const 0))))
            (if (call $pressed (i32.const 0)) (then
                (call $write (i32.const 0) (i32.const 1))
                (call $from (i32.const 2) (i32.const 0) (i32.const 2) (f32.const 0) (f32.const 0)
                    (i32.const 1) (i32.const 5) (i32.const 0)))))
        (func (export "hit_given") (param f32)
            (call $write (i32.const 1) (call $event (i32.const 3)))
            (call $write (i32.const 2) (call $event (i32.const 5)))
            (call $write (i32.const 3) (call $event (i32.const 8)))
            (call $write (i32.const 4) (call $event (i32.const 2)))))"#,
    )
    .unwrap();
    let mut w = build(2, spark::ORBIT, &code);
    spark::in_range(&mut w);
    let [a, b] = [w.players[0], w.players[1]];
    let attack = InputState { attack: true, ..Default::default() };
    // A missing source rejects the whole command, including the word write.
    replay(&mut w, |w| press(w, attack));
    assert_eq!(words(&w, 0)[0], 0);
    press(&mut w, special());
    press(&mut w, InputState::default());
    let body = &mut w.fighter_mut(a).body;
    body.x = -500.;
    body.prev_x = -500.;
    replay(&mut w, |w| press(w, attack));
    assert_eq!(words(&w, 0)[0], 1);
    assert_eq!(w.fighter(b).stats.damage, 0.);
    replay(&mut w, |w| press(w, InputState::default()));
    assert_eq!(&words(&w, 0)[..5], &[1, 3, 2, 0, w.fighter(a).id]);
    assert!(w.fighter(b).stats.damage > 0.);
}
