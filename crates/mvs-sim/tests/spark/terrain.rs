//! Scripted terrain goes through the host, stage collision and rollback ring.
use super::{press, replay, spark, special, step_pair, words};
use mvs_sim::{
    InputState, World,
    fighter::{self, PlatformRef},
    world::{blast, stage},
};

fn terrain(offset: [i16; 2], width: u16, height: u16, vx: i32, frames: u16) -> World {
    let moves = format!(
        r#"[[helpers]]
kind = "solid"
offset = {offset:?}
half_width = {width}
half_height = {height}
frames = {frames}

[[timelines]]
ticks = 6
rate_q16 = 0

{}"#,
        spark::WINCH.1
    );
    let code = wat::parse_str(format!(
        r#"(module
        (import "mvs_v1" "helper" (func $helper (param i32 i32) (result i32)))
        (import "mvs_v1" "direct" (func $direct (param i32 i32 i32 f32 f32 i32)))
        (import "mvs_v1" "pressed" (func $pressed (param i32) (result i32)))
        (import "mvs_v1" "consume" (func $consume (param i32)))
        (import "mvs_v1" "history" (func $history (param i32 i32) (result f32)))
        (import "mvs_v1" "clock" (func $clock (param i32 i32 i32 i32)))
        (import "mvs_v1" "fighter" (func $fighter (param i32 i32) (result f32)))
        (import "mvs_v1" "timeline" (func $timeline (param i32)))
        (import "mvs_v1" "write_i32" (func $write (param i32 i32)))
        (memory (export "memory") 1 1)
        (func (export "hit_given") (param f32))
        (func (export "before_control")
            (call $write (i32.const 0) (call $helper (i32.const 0) (i32.const 0)))
            (call $write (i32.const 1) (call $helper (i32.const 0) (i32.const 5)))
            (call $write (i32.const 2) (call $helper (i32.const 0) (i32.const 6)))
            (if (call $pressed (i32.const 1)) (then
                (call $consume (i32.const 1))
                (call $direct (i32.const 0) (call $helper (i32.const 0) (i32.const 0))
                    (i32.const 1) (f32.const {vx}) (f32.const 0) (i32.const 0))))
            (if (call $pressed (i32.const 2)) (then
                (call $consume (i32.const 2))
                (call $clock
                    (i32.trunc_f32_s (call $fighter (i32.const 1) (i32.const 10)))
                    (i32.trunc_f32_s (call $fighter (i32.const 1) (i32.const 11)))
                    (i32.const 0) (i32.const 6))))
            (if (call $pressed (i32.const 0)) (then
                (call $consume (i32.const 0))
                (call $timeline (i32.const 0))))))"#
    ))
    .unwrap();
    let mut w = super::build(2, (spark::WINCH.0, &moves), &code);
    spark::in_range(&mut w);
    step_pair(&mut w, special(), InputState::default());
    step_pair(&mut w, InputState::default(), InputState::default());
    w
}

fn deck(w: &World) -> (i32, f32, f32) {
    let mut boxes = stage::runtime_floor_boxes(w);
    let s = boxes.next().expect("spawned a solid");
    assert!(boxes.next().is_none());
    let (x, y) = s.at();
    (s.spec, x, y)
}

#[test]
#[ignore = "needs MVS_STORE"]
fn carries_two_riders_and_expires_on_world_time() {
    let mut w = terrain([0, 180], 180, 16, 120, 40);
    let (spec, x, y) = deck(&w);
    let riders = [w.players[0], w.players[1]];
    for f in riders {
        let body = &mut w.fighter_mut(f).body;
        body.y = y + 160.;
        body.prev_y = body.y;
        body.vy = -500.;
        fighter::set_grounded(&mut w, f, false);
    }
    replay(&mut w, |w| {
        for _ in 0..22 {
            press(w, InputState::default());
        }
        let start = riders.map(|f| w.fighter(f).body.x);
        let from = deck(w).1;
        assert!(from > x + 20.);
        for _ in 0..8 {
            press(w, InputState::default());
        }
        let travel = deck(w).1 - from;
        assert!(travel > 10.);
        for (f, initial) in riders.into_iter().zip(start) {
            assert_eq!(w.fighter(f).platforms.base, Some(PlatformRef::Runtime(spec)));
            assert!((w.fighter(f).body.x - initial - travel).abs() < 0.1);
        }
    });
    let mut ko = w.clone();
    replay(&mut ko, |w| {
        w.fighter_mut(riders[0]).body.x = 100000.;
        blast::check_blast(w, riders[0]);
        press(w, InputState::default());
        assert!(stage::runtime_solid_at(w, spec).is_none());
        assert!(!w.fighter(riders[1]).body.on_floor);
    });
    for _ in 0..5 {
        press(&mut w, InputState::default());
    }
    step_pair(&mut w, InputState { attack: true, ..Default::default() }, InputState::default());
    let mut obstructed = w.clone();
    replay(&mut obstructed, |w| {
        // Only the leading rider would hit this overhang. Neither rider
        // nor the deck may move through it while the controller is stopped.
        let x = deck(w).1;
        let leading = riders[1];
        let edge = w.fighter(leading).body.x + fighter::cap_radius(w, leading);
        let wall = stage::RuntimeSolidSpec {
            cls: "overhang".into(),
            floor: true,
            center: [0., -(edge + 11.), fighter::actor_y(w, leading)],
            half_extent: [60., 10., 10.],
            component: w.fighter(leading).ch,
            flags: None,
            rot: None,
        };
        assert!(stage::add_runtime_solid(w, 71, &wall));
        let positions = riders.map(|f| w.fighter(f).body.x);
        for _ in 0..3 {
            press(w, InputState::default());
            assert_eq!(stage::runtime_solid_at(w, spec).unwrap().0, x);
            assert_eq!(riders.map(|f| w.fighter(f).body.x), positions);
        }
        press(w, InputState::default());
        assert!(stage::runtime_solid_at(w, spec).is_none());
        for f in riders {
            assert_eq!(w.fighter(f).platforms.base, None);
        }
    });
    replay(&mut w, |w| {
        let clock = w.fighter(riders[0]).clock.tick;
        let x = deck(w).1;
        let positions = riders.map(|f| w.fighter(f).body.x);
        for _ in 0..3 {
            press(w, InputState::default());
        }
        assert!(deck(w).1 > x);
        for (f, initial) in riders.into_iter().zip(positions) {
            assert!((w.fighter(f).body.x - initial - (deck(w).1 - x)).abs() < 0.1);
        }
        press(w, InputState::default());
        assert_eq!(w.fighter(riders[0]).clock.tick, clock);
        assert!(stage::runtime_solid_at(w, spec).is_none());
        for f in riders {
            assert!(!w.fighter(f).body.on_floor);
            assert_ne!(w.fighter(f).platforms.base, Some(PlatformRef::Runtime(spec)));
        }
        for _ in 0..3 {
            press(w, InputState::default());
        }
        assert_eq!(words(w, 0), &[1, 0, 2]);
    });
}

#[test]
#[ignore = "needs MVS_STORE"]
fn wall_blocks_a_runner_until_expiry() {
    let mut w = terrain([240, 0], 24, 48, 0, 50);
    let (spec, x, _) = deck(&w);
    let b = w.players[1];
    let run = InputState { x: 1., ..Default::default() };
    replay(&mut w, |w| {
        for _ in 0..49 {
            w.step(&[InputState::default(), run]);
            assert!(w.fighter(b).body.x < x - 24.);
        }
        assert!(w.fighter(b).body.x > 120.);
        assert!(stage::runtime_solid_at(w, spec).is_some());
        for _ in 0..20 {
            w.step(&[InputState::default(), run]);
        }
        assert!(stage::runtime_solid_at(w, spec).is_none());
        assert!(w.fighter(b).body.x > x + 24.);
    });
}

#[test]
#[ignore = "needs MVS_STORE"]
fn occupied_spawn_releases_the_reservation() {
    for offset in [[94, 0], [240, -100]] {
        let w = terrain(offset, 30, 48, 0, 60);
        assert!(stage::runtime_floor_boxes(&w).next().is_none());
        assert_eq!(words(&w, 0), &[1, 0, 6]);
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn moving_wall_waits_for_a_pawn_to_clear() {
    let mut w = terrain([240, 0], 24, 48, -300, 60);
    let b = w.players[1];
    let start = deck(&w).1;
    replay(&mut w, |w| {
        let initial = w.fighter(b).body.x;
        let edge = initial + fighter::cap_radius(w, b) + 24.;
        for _ in 0..24 {
            press(w, InputState::default());
            assert!(deck(w).1 >= edge);
        }
        let stopped = deck(w).1;
        assert!(stopped < start);
        assert_eq!(w.fighter(b).body.x, initial);
        for _ in 0..4 {
            press(w, InputState::default());
            assert_eq!(deck(w).1, stopped);
        }
        let body = &mut w.fighter_mut(b).body;
        body.x = 400.;
        body.prev_x = body.x;
        press(w, InputState::default());
        assert!(deck(w).1 < stopped);
    });
}

#[test]
#[ignore = "needs MVS_STORE"]
fn frozen_rider_moves_with_the_deck_without_recording_local_history() {
    use mvs_sim::package::script::history;
    let mut w = terrain([0, 180], 180, 16, 120, 40);
    let [a, b] = [w.players[0], w.players[1]];
    let (spec, _, y) = deck(&w);
    for f in [a, b] {
        let body = &mut w.fighter_mut(f).body;
        body.y = y + 160.;
        body.prev_y = body.y;
        body.vy = -500.;
        fighter::set_grounded(&mut w, f, false);
    }
    for _ in 0..34 {
        press(&mut w, InputState::default());
    }
    press(&mut w, InputState { jump: true, ..Default::default() });
    let positions = [a, b].map(|f| w.fighter(f).body.x);
    let samples = [a, b].map(|f| history::len(&w, f));
    assert!(samples[1] > 0);
    let from = deck(&w).1;
    replay(&mut w, |w| {
        for _ in 0..4 {
            press(w, InputState::default());
        }
        let delta = deck(w).1 - from;
        assert!(delta > 0.);
        for (f, start) in [a, b].into_iter().zip(positions) {
            assert_eq!(w.fighter(f).platforms.base, Some(PlatformRef::Runtime(spec)));
            assert!((w.fighter(f).body.x - start - delta).abs() < 0.1);
        }
        press(w, InputState::default());
        assert_eq!(w.fighter(b).platforms.base, None);
        assert!(stage::runtime_solid_at(w, spec).is_none());
        assert_eq!(history::len(w, a), samples[0] + 5);
        assert_eq!(history::len(w, b), samples[1]);
    });
}
