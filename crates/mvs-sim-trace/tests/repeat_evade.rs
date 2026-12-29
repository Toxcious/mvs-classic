//! BaseFighter BPI_EvadeFromBranch can accept a second dodge without starting another evade.
//! Only an accepted branch consumes the immediate jump window.

use mvs_anim::montage::PROXY_NONE;
use mvs_sim::fighter::anim::{advance_montage, start_montage, window_press};
use mvs_sim::fighter::{in_air, set_grounded};
use mvs_sim::input::{Btn, InputState, NO_INPUT};
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness::{self, Harness};

const FORWARD: InputState = InputState { x: -1.0, ..NO_INPUT };
const DODGE: InputState = InputState { dodge: true, ..FORWARD };
const JUMP: InputState = InputState { jump: true, ..FORWARD };

fn ready(character: &str) -> Option<Harness> {
    let player = |c: &str| MatchPlayer { character: Some(c.into()), ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player("batman"), player(character)], ..MatchSetup::default() };
    let mut h = harness::fresh(&setup, 1)?;
    for _ in 0..120 {
        h.step(&[NO_INPUT; 2]);
    }
    Some(h)
}

#[test]
fn a_repeated_forward_dodge_consumes_the_jump_window_only_when_immediate() {
    // Steven buffers the repeat in a separate window. Shaggy can branch to evade at once.
    for (character, repeat, jumps) in [("shaggy", false, 1), ("steven", true, 1), ("shaggy", true, 0)] {
        let Some(mut h) = ready(character) else { return };
        let f = h.fighter(1);
        for input in [DODGE, FORWARD, FORWARD] {
            h.step(&[NO_INPUT, input]);
        }
        assert!(h.w.fighter(f).evade.evading && !in_air(&h.w, f));
        for input in [if repeat { DODGE } else { FORWARD }, FORWARD, JUMP] {
            h.step(&[NO_INPUT, input]);
        }
        assert_eq!(h.w.fighter(f).jump.jumps, jumps, "{character}, repeat={repeat}");
    }
}

#[test]
fn an_exhausted_air_dodge_preserves_the_jump_window() {
    let Some(mut h) = ready("shaggy") else { return };
    let f = h.fighter(1);
    let w = &mut h.w;
    set_grounded(w, f, false);
    w.fighter_mut(f).body.y += 600.0;
    w.fighter_mut(f).air.air_evades = 2;
    let attack = w.lit("Shaggy_AirAttack_U_Montage");
    start_montage(w, f, attack, &PROXY_NONE, None);
    for _ in 0..20 {
        advance_montage(w, f, 0, 1.0);
    }
    assert!(in_air(w, f));
    // The immediate window handles Dodge, but BPI_EvadeFromBranch @75 refuses it.
    assert!(window_press(w, f, Btn::Dodge, false));
    assert!(!w.fighter(f).evade.evading);
    assert!(window_press(w, f, Btn::Jump, false), "the immediate window survives");
}
