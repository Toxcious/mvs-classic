//! Base_AnimBP's Movement machine picks Ground or Air by IsFalling, not by the floor: off the floor a fighter that
//! flies, is held by a stun or has its movement off is in the ground states, and a fall puts him back in the air ones.

use mvs_sim::fighter::Fighter;
use mvs_sim::fighter::anim::{AIR_STATES, GroundState};
use mvs_sim::input::NO_INPUT;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness::{self, Harness};

fn high_up() -> Option<Harness> {
    let player = |c: &str| MatchPlayer { character: Some(c.to_owned()), bot: false, ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player("shaggy"), player("shaggy")], ..MatchSetup::default() };
    let mut h = harness::fresh(&setup, 1)?;
    for _ in 0..400 {
        h.step(&[NO_INPUT, NO_INPUT]);
    }
    let f = h.fighter(0);
    h.w.fighter_mut(f).body.y += 1500.0;
    mvs_sim::fighter::set_grounded(&mut h.w, f, false);
    for _ in 0..5 {
        h.step(&[NO_INPUT, NO_INPUT]);
    }
    assert!(in_air_state(&h), "falls: {:?}", h.w.fighter(f).sm.gs);
    Some(h)
}

fn in_air_state(h: &Harness) -> bool {
    AIR_STATES.contains(&h.w.fighter(h.fighter(0)).sm.gs)
}

fn held(hold: impl Fn(&mut Fighter, bool)) {
    let Some(mut h) = high_up() else { return };
    let f = h.fighter(0);
    hold(h.w.fighter_mut(f), true);
    h.step(&[NO_INPUT, NO_INPUT]);
    assert_eq!(h.w.fighter(f).sm.gs, GroundState::A2g, "Air to Ground in the first update");
    let y = h.w.fighter(f).body.y;
    for _ in 0..60 {
        let x = h.w.fighter_mut(f);
        hold(x, true);
        x.body.y = y;
        h.step(&[NO_INPUT, NO_INPUT]);
    }
    let x = h.w.fighter(f);
    assert!(!x.body.on_floor, "in the air");
    assert!(!in_air_state(&h) && x.sm.gs != GroundState::A2g, "then Ground: {:?}", x.sm.gs);
    hold(h.w.fighter_mut(f), false);
    h.step(&[NO_INPUT, NO_INPUT]);
    assert!(in_air_state(&h), "falls again: {:?}", h.w.fighter(f).sm.gs);
}

#[test]
fn a_flying_fighter_is_in_the_ground_states() {
    held(|x, on| {
        x.moves.flying = on;
        x.body.vx = 0.0;
        x.body.vy = 0.0;
    });
}

#[test]
fn a_fighter_with_its_movement_off_is_in_the_ground_states() {
    held(|x, on| x.moves.move_none = on);
}
