//! A shot can outlive the move which reserved it.
use super::{build, press, read, replay, spark, special, words};
use mvs_sim::InputState;

#[test]
#[ignore = "needs MVS_STORE"]
fn delayed_helper_retains_the_original_cast() {
    let wasm=wat::parse_str(r#"(module
        (import "mvs_v1" "input" (func $input (param i32) (result i32)))
        (import "mvs_v1" "pressed" (func $pressed (param i32) (result i32)))
        (import "mvs_v1" "start_move" (func $start (param i32)))
        (import "mvs_v1" "event" (func $event (param i32) (result i32)))
        (import "mvs_v1" "helper" (func $helper (param i32 i32) (result i32)))
        (import "mvs_v1" "direct_cast" (func $cast (param i32 i32 i32 f32 f32 i32)))
        (import "mvs_v1" "direct" (func $direct (param i32 i32 i32 f32 f32 i32)))
        (import "mvs_v1" "write_i32" (func $write (param i32 i32)))
        (memory (export "memory") 1 1)
        (func (export "before_control")
            (if (call $pressed (i32.const 0)) (then (call $start (i32.const 0))))
            (if (i32.and (i32.eqz (call $input (i32.const 5))) (i32.eqz (call $helper (i32.const 3) (i32.const 1))))
                (then (call $cast (i32.const 3) (i32.const 0) (i32.const 2) (f32.const 0) (f32.const 0) (i32.const 0))
                      (call $write (i32.const 0) (call $input (i32.const 11)))))
            (if (call $pressed (i32.const 1))
                (then (call $write (i32.const 1) (call $helper (i32.const 3) (i32.const 10)))
                      (call $direct (i32.const 3) (i32.const 0) (i32.const 0) (f32.const 0) (f32.const 0) (i32.const 1)))))
        (func (export "hit_given") (param f32)
            (call $write (i32.const 2) (call $event (i32.const 3)))
            (call $write (i32.const 3) (call $event (i32.const 4)))
            (call $write (i32.const 4) (call $event (i32.const 5)))
            (call $write (i32.const 5) (call $event (i32.const 6)))
            (call $write (i32.const 6) (call $event (i32.const 8)))
            (call $write (i32.const 7) (call $event (i32.const 2)))))"#).unwrap();
    let mut w = build(2, spark::ORBIT, &wasm);
    spark::in_range(&mut w);
    let b = w.players[1];
    let body = &mut w.fighter_mut(b).body;
    body.x = 600.;
    body.prev_x = 600.;
    for i in 0..34 {
        replay(&mut w, |w| press(w, InputState { attack: i == 0, ..Default::default() }));
    }
    assert!(w.fighter(w.players[0]).montages.montage.is_none());
    assert_eq!(w.fighter(b).stats.damage, 0.);
    spark::in_range(&mut w);
    replay(&mut w, |w| press(w, special()));
    let cast = words(&w, 0)[0];
    assert_ne!(cast, -1);
    assert_eq!(words(&w, 0), &[cast, cast, 3, 0, 3, cast, 0, w.fighter(w.players[0]).id], "{:?}", read(&w).notice);
    assert!(w.fighter(b).stats.damage > 0.);
}
