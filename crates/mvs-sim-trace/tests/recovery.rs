//! BaseFighter's first jump after walking off a ledge. Both fighters have the first jump left,
//! but only the one on the floor gets JumpFromGround in HandleNewJumpMovement.

use mvs_sim::InputState;
use mvs_sim::fighter::set_grounded;
use mvs_sim::input::NO_INPUT;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness::{self, Harness};

const JUMP: InputState = InputState { jump: true, ..NO_INPUT };

/// Give the second Shaggy a few ticks of free fall clear of walls. The first stays on the floor.
fn ready() -> Option<Harness> {
    let player = MatchPlayer { character: Some("shaggy".to_owned()), ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player; 2], ..MatchSetup::default() };
    let mut h = harness::fresh(&setup, 1)?;
    for _ in 0..150 {
        h.step(&[NO_INPUT; 2]);
    }
    let air = h.fighter(1);
    h.w.fighter_mut(air).body.y += 600.0;
    set_grounded(&mut h.w, air, false);
    for _ in 0..5 {
        h.step(&[NO_INPUT; 2]);
    }
    assert!(h.w.fighter(h.fighter(0)).body.on_floor);
    let a = h.w.fighter(air);
    assert!(!a.body.on_floor && a.body.vy < 0.0);
    assert_eq!(a.jump.jumps, 0);
    Some(h)
}

#[test]
fn the_first_down_press_on_landing_does_not_arm_fast_fall() {
    // Find the contact tick without assuming a fall speed or platform height.
    let Some(mut control) = ready() else { return };
    let air = control.fighter(1);
    let landing = (1..=90)
        .find(|_| {
            control.step(&[NO_INPUT; 2]);
            control.w.fighter(air).body.on_floor
        })
        .expect("touchdown");
    for early in [false, true] {
        let Some(mut h) = ready() else { return };
        for tick in 1..=landing {
            let down = tick >= landing - i32::from(early);
            h.step(&[NO_INPUT, InputState { y: if down { -1.0 } else { 0.0 }, ..NO_INPUT }]);
        }
        let a = h.w.fighter(h.fighter(1));
        assert!(a.body.on_floor);
        assert_eq!(a.fast_fall.ff_check_tick >= 0, early, "a pending delay survives the landing");
    }
}

/// BaseFighter checks GetIsInAir after movement (@35528, @35916, @3777). The tick that
/// leaves the floor counts toward FastFallDelay (@4408). Releasing before it fires cancels the fall.
#[test]
fn walking_off_with_down_starts_fast_fall_on_the_crossing_tick() {
    for held in [true, false] {
        let Some(mut h) = ready() else { return };
        let f = h.fighter(0);
        h.w.fighter_mut(f).body.x = mvs_sim::math::narrow(h.w.stage.ground.left) + 100.0;
        let walk = InputState { x: -1.0, ..NO_INPUT };
        let down = InputState { y: -1.0, ..walk };
        for _ in 0..30 {
            h.step(&[down, NO_INPUT]);
            let a = h.w.fighter(f);
            if !a.body.on_floor {
                break;
            }
            assert_eq!(a.fast_fall.ff_check_tick, -1);
        }
        let a = h.w.fighter(f);
        assert!(!a.body.on_floor && a.body.vx < 0.0);
        assert_eq!(a.fast_fall.ff_check_tick, a.clock.tick + 3);
        for tick in 1..=5 {
            h.step(&[if held { down } else { walk }, NO_INPUT]);
            let a = h.w.fighter(f);
            assert_eq!(a.fast_fall.fast_falling, held && tick >= 3, "held {held}, tick {tick}");
            assert_eq!(a.body.vy <= -2750.0, held && tick == 5, "held {held}, tick {tick}");
        }
    }
}

/// ButtonRelease @121973: a tap cuts at SingleJumpMinTime (0.15 s) from the ground and
/// DoubleJumpMinTime (0.20 s) out of a fall. The cut impulse takes effect one tick later.
#[test]
fn first_jump_tap_while_falling_cuts_later() {
    let Some(mut h) = ready() else { return };
    h.step(&[JUMP; 2]);
    for tick in 1..=13 {
        h.step(&[NO_INPUT; 2]);
        for (slot, cut) in [(0, 9), (1, 12)] {
            let f = h.w.fighter(h.fighter(slot));
            assert_eq!(f.jump.jumps, 1);
            assert_eq!(f.jump.jump_stop_gate, tick < cut, "slot {slot}, tick {tick}");
            if tick == cut {
                assert!(f.body.vy > 1000.0);
            } else if tick == cut + 1 {
                assert!(f.body.vy < 1000.0);
            }
        }
    }
}

/// @69980 skips the LastJumpTime write in a fall. Hold Jump and press Down two ticks later.
/// The first FastFallDelay expires while a jump from the floor still blocks fast fall.
#[test]
fn first_jump_while_falling_keeps_fast_fall_available() {
    let Some(mut h) = ready() else { return };
    let (ground, air) = (h.fighter(0), h.fighter(1));
    let before = h.w.fighter(air).jump.last_jump_time;
    h.step(&[JUMP; 2]);
    h.step(&[JUMP; 2]);
    assert_eq!(h.w.fighter(air).jump.last_jump_time, before);
    assert!(h.w.fighter(ground).jump.last_jump_time > before);
    for _ in 0..4 {
        h.step(&[InputState { y: -1.0, ..JUMP }; 2]);
    }
    assert!(h.w.fighter(air).fast_fall.fast_falling);
    assert!(!h.w.fighter(ground).fast_fall.fast_falling);
}

/// OnLanded resets CurrentJumpNumber before HandleNewJumpMovement. The floor restarts the
/// fast-fall delay, but a zero jump count still selects DoubleJumpMinTime (@121973-122074).
#[test]
fn landing_on_the_press_changes_when_the_first_jump_cuts() {
    let Some(mut h) = ready() else { return };
    let air = h.fighter(1);
    let floor = h.w.fighter(h.fighter(0)).body.y;
    let a = h.w.fighter_mut(air);
    a.body.y = floor + 4.0;
    a.body.vy = -1200.0;
    let before = a.jump.last_jump_time;
    h.step(&[NO_INPUT, JUMP]);
    let a = h.w.fighter(air);
    assert!(a.body.on_floor && a.moves.jump_launched);
    assert_eq!(a.jump.jumps, 0);
    assert!(a.jump.last_jump_time > before);
    for tick in 1..=12 {
        h.step(&[NO_INPUT; 2]);
        assert_eq!(h.w.fighter(air).jump.jump_stop_gate, tick < 12, "tick {tick}");
    }
}

/// A jump tapped during Shaggy's jab is already up when the branch fires. The minimum
/// starts at StartJump, one tick before HandleNewJumpMovement checks the button.
#[test]
fn jump_released_in_the_jab_buffer_cuts_at_the_ground_minimum() {
    let Some(mut h) = ready() else { return };
    let f = h.fighter(0);
    let side = InputState { x: 1.0, ..NO_INPUT };
    h.step(&[side, NO_INPUT]);
    h.step(&[InputState { attack: true, ..side }, NO_INPUT]);
    for _ in 0..8 {
        h.step(&[NO_INPUT; 2]);
    }
    h.step(&[JUMP, NO_INPUT]);
    h.step(&[NO_INPUT; 2]);
    assert!(h.w.fighter(f).branching.queued.is_some());
    for _ in 0..15 {
        h.step(&[NO_INPUT; 2]);
        if h.w.fighter(f).moves.ground_jump.is_some() {
            break;
        }
    }
    let a = h.w.fighter(f);
    assert!(a.body.on_floor && a.moves.ground_jump.is_some());
    for tick in 1..=10 {
        h.step(&[NO_INPUT; 2]);
        let a = h.w.fighter(f);
        assert_eq!(a.jump.jump_stop_gate, tick < 9, "tick {tick}");
        if tick == 9 {
            assert!(a.body.vy > 1000.0);
        } else if tick == 10 {
            assert!(a.body.vy < 1000.0);
        }
    }
}
