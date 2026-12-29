//! A teammate inside Iron Giant's turret waits unseen at (0, 500) with his actor's collision off
//! (Buff_C017_Ally_Pilot @1502: SetActorEnableCollision(false)), so nothing meets him there: no trace match has a
//! pilot. A fresh 2v2 World (Iron Giant 0 and his teammate Jake 2 against Black Adam 1 and Shaggy 3).

use mvs_sim::chars::iron_giant::turret::{pilot_stage, toggle_ally_turret};
use mvs_sim::fighter::{FighterId, actor_collision_off, grounded, no_hit};
use mvs_sim::setup::{MatchPlayer, MatchSetup, TeamStyle};
use mvs_sim::{InputState, Real};
use mvs_sim_trace::harness::{self, Harness};

const NONE: InputState = mvs_sim::input::NO_INPUT;

/// The World with Jake placed in the turret.
fn piloted() -> Option<Harness> {
    let player = |c: &str| MatchPlayer { character: Some(c.to_owned()), ..MatchPlayer::default() };
    let setup = MatchSetup {
        team_style: TeamStyle::TwoVsTwo,
        players: vec![player("irongiant"), player("blackadam"), player("jake"), player("shaggy")],
        ..MatchSetup::default()
    };
    let mut h = harness::fresh(&setup, 1)?;
    for _ in 0..10 {
        h.step(&[NONE; 4]);
    }
    let (g, a) = (h.fighter(0), h.fighter(2));
    toggle_ally_turret(&mut h.w, g, true);
    h.step(&[NONE; 4]);
    for _ in 0..40 {
        h.step(&[NONE, NONE, InputState { x: 1.0, ..NONE }, NONE]);
        if mvs_sim::chars::iron_giant::state::giant(&h.w, g).ally_turret.as_ref().unwrap().jump_on_ally.is_some() {
            break;
        }
    }
    h.step(&[NONE, NONE, InputState { item: true, ..NONE }, NONE]);
    for _ in 0..12 {
        h.step(&[NONE; 4]);
    }
    assert_eq!(pilot_stage(&h.w, a), 2, "Jake is in the turret");
    Some(h)
}

/// `f` at `x`, at the height of the pilot.
fn place(h: &mut Harness, f: FighterId, x: Real) {
    let b = &mut h.w.fighter_mut(f).body;
    (b.x, b.y) = (x, 500.0);
}

/// Black Adam's move from beside the pilot's place, held for a tick, leaves the pilot untouched and in the turret.
fn attack(input: InputState) {
    let Some(mut h) = piloted() else { return };
    let (adam, jake) = (h.fighter(1), h.fighter(2));
    place(&mut h, adam, -300.0);
    let right = InputState { x: 1.0, ..NONE };
    h.step(&[NONE, right, NONE, NONE]);
    h.step(&[NONE, right, NONE, NONE]);
    for i in 0..120 {
        h.step(&[NONE, if i == 0 { input } else { NONE }, NONE, NONE]);
        let f = h.w.fighter(jake);
        assert_eq!((f.stats.damage, f.body.x, f.body.y), (0.0, 0.0, 500.0), "the pilot at tick {i}");
        assert_eq!(pilot_stage(&h.w, jake), 2, "still in the turret at tick {i}");
    }
}

#[test]
fn a_normal_attack_does_not_meet_the_pilot() {
    attack(InputState { attack: true, ..NONE });
}

/// The electric chain, which held him and dropped him through the stage.
#[test]
fn the_electric_chain_does_not_meet_the_pilot() {
    attack(InputState { special: true, ..NONE });
}

/// The jump out puts the collision back on, and he lands on the stage.
#[test]
fn the_pilot_can_be_hit_again_once_out() {
    let Some(mut h) = piloted() else { return };
    let jake = h.fighter(2);
    assert!(actor_collision_off(&h.w, jake) && no_hit(&h.w, jake));
    h.step(&[NONE, NONE, InputState { jump: true, ..NONE }, NONE]);
    h.step(&[NONE; 4]);
    assert_eq!(pilot_stage(&h.w, jake), -1);
    assert!(!actor_collision_off(&h.w, jake) && !no_hit(&h.w, jake));
    for _ in 0..90 {
        h.step(&[NONE; 4]);
    }
    assert!(grounded(&h.w, jake) && h.w.fighter(jake).life.dead <= 0.0, "he lands");
}
