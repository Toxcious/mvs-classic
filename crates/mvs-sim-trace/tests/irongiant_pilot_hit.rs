//! A teammate inside Iron Giant's turret waits unseen at (0, 500) with his actor's collision off
//! (Buff_C017_Ally_Pilot @1502: SetActorEnableCollision(false)), so nothing meets him there: no trace match has a
//! pilot. A fresh 2v2 World (Iron Giant 0 and his teammate Jake 2 against Black Adam 1 and Shaggy 3).

use mvs_sim::chars::iron_giant::state::giant;
use mvs_sim::chars::iron_giant::turret::{pilot_stage, toggle_ally_turret};
use mvs_sim::fighter::{FighterId, actor_collision_off, grounded, no_hit};
use mvs_sim::input::{AttackBtn, Btn, Order};
use mvs_sim::setup::{INPUT_OPEN_TICKS, MatchPlayer, MatchSetup, Rules, TeamStyle};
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

fn attack_key() -> InputState {
    let mut order = Order { len: 1, ..Order::default() };
    order.btns[0] = Some(Btn::Attack);
    InputState { attack: true, order: Some(order), axis: true, ..NONE }
}

/// Three teammate ringouts fill the meter. On her return Wonder Woman walks into the prompt.
#[test]
fn boarding_uses_the_attack_direction_and_the_separate_item_event() {
    let player = |c: &str, team| MatchPlayer { character: Some(c.into()), team: Some(team), ..MatchPlayer::default() };
    let setup = MatchSetup {
        team_style: TeamStyle::TwoVsTwo,
        players: vec![player("irongiant", 0), player("creature", 1), player("wonderwoman", 0), player("arya", 1)],
        rules: Some(Rules { knockouts_to_win: 4.0, duration: 420.0, stocks: false }),
        flow: true,
        local_play: true,
        allow_hazards: true,
        ..MatchSetup::default()
    };
    let Some(mut h) = harness::fresh_on(&setup, 2800060, "m011") else { return };
    let (g, a) = (h.fighter(0), h.fighter(2));
    for _ in 1..INPUT_OPEN_TICKS {
        h.step(&[NONE; 4]);
    }
    let left = InputState { x: -1.0, axis: true, ..NONE };
    for t in 0..731 {
        let ally = if t <= 580 || t >= 709 { left } else { NONE };
        h.step(&[InputState { special: t == 581, ..NONE }, NONE, ally, NONE]);
    }
    assert_eq!(giant(&h.w, g).ally_turret.as_ref().unwrap().jump_on_ally, Some(a));
    let prompt = h.w.clone();
    let item = InputState { item: true, ..NONE };
    for offset in -2..=2 {
        h.w = prompt.clone();
        for j in -2..=0 {
            let key = if j == 0 { attack_key() } else { NONE };
            let ally = InputState { x: if j < offset { -1.0 } else { 0.0 }, axis: true, ..key };
            h.step(&[NONE, NONE, ally, NONE]);
        }
        assert_eq!(pilot_stage(&h.w, a) >= 0, offset < 0, "release tick relative to Attack {offset}");
        if offset == 1 {
            h.step(&[NONE; 4]);
            h.step(&[NONE; 4]);
            assert!(mvs_sim::fighter::is_attacking(&h.w, a));
            h.step(&[NONE, NONE, item, NONE]);
            assert_eq!(pilot_stage(&h.w, a), -1, "Item during Combo 1");
        }
    }
    for pickup in [false, true] {
        h.w = prompt.clone();
        h.w.fighter_mut(a).controls.prefs.attack_picks_up_items = pickup;
        h.step(&[NONE; 4]);
        h.step(&[NONE; 4]);
        let up = InputState { force_press: Some(AttackBtn::Attack), force_dir: Some(0), force: true, ..attack_key() };
        h.step(&[NONE, NONE, up, NONE]);
        h.step(&[NONE, NONE, InputState { attack: true, ..NONE }, NONE]);
        assert_eq!(pilot_stage(&h.w, a), -1);
        h.step(&[NONE, NONE, attack_key(), NONE]);
        assert_eq!(pilot_stage(&h.w, a) >= 0, pickup, "second binding");
        assert_eq!(giant(&h.w, g).ally_turret.as_ref().unwrap().fire, 0, "boarding cannot fire a shot");
    }
}

#[test]
fn releasing_one_attack_binding_stops_the_turret_until_the_next_press() {
    let Some(mut h) = piloted() else { return };
    let g = h.fighter(0);
    let held = InputState { attack: true, ..NONE };
    let release = InputState { force_release: Some(AttackBtn::Attack), ..held };
    for input in [attack_key(), attack_key(), release] {
        h.step(&[NONE, NONE, input, NONE]);
    }
    let state = |h: &Harness| {
        let t = giant(&h.w, g).ally_turret.as_ref().unwrap();
        (t.held, t.fire, t.shot)
    };
    assert_eq!(state(&h), (false, 2, 1));
    let saved = h.w.clone();
    for final_release in [false, true] {
        h.w = saved.clone();
        for _ in 0..18 {
            h.step(&[NONE, NONE, held, NONE]);
        }
        assert_eq!(state(&h), (false, 0, 1));
        let mut again = attack_key();
        again.order.as_mut().unwrap().repress(AttackBtn::Attack);
        if final_release {
            again.release(AttackBtn::Attack);
        }
        h.step(&[NONE, NONE, again, NONE]);
        assert_eq!(state(&h), (!final_release, 2, 2));
    }
}
