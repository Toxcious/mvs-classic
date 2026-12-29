//! Comp_Pawn_DamageManager samples the victim's stick when DMHitPauseEnd calls ApplyKnockback.

use mvs_sim::InputState;
use mvs_sim::combat::hit::{ReceiveHitO, receive_hit};
use mvs_sim::fighter::{FighterId, tick};
use mvs_sim::input::NO_INPUT;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness::{self, Harness};

const LEFT: [InputState; 2] = [NO_INPUT, InputState { x: -1.0, ..NO_INPUT }];
const RIGHT: [InputState; 2] = [NO_INPUT, InputState { x: 1.0, ..NO_INPUT }];

fn pair() -> Option<Harness> {
    let player = |ch: &str| MatchPlayer { character: Some(ch.into()), ..Default::default() };
    let setup = MatchSetup { players: vec![player("batman"), player("shaggy")], ..Default::default() };
    harness::fresh(&setup, 1)
}

fn upward_hit(attacker: FighterId, paused: bool) -> ReceiveHitO {
    let pause = if paused { 0.025 } else { 0.0 };
    ReceiveHitO {
        damage: 5.0,
        vx: 0.0,
        vy: 1450.0,
        hitpause_frames: if paused { 2.0 } else { 0.0 },
        hitpause_sec: Some(pause),
        hitstun_frames: 18.0,
        hitstun_sec: Some(0.3),
        kb_stun_frames: 18.0,
        kb_stun_sec: Some(0.3),
        kbi: 1.0,
        dir_x: Some(0.0),
        dir_y: Some(1.0),
        att: Some(attacker),
        dealer: None,
        raw_damage: None,
        base_kb: None,
        kb_dist: 1000.0,
        hit_stun_mult: 1.0,
        hit_pause_time: pause,
    }
}

fn reverse_after_launch(paused: bool) {
    let Some(mut h) = pair() else { return };
    let victim = h.fighter(1);
    let hit = upward_hit(h.fighter(0), paused);
    h.step(if paused { &LEFT } else { &RIGHT });
    receive_hit(&mut h.w, victim, &hit);
    if paused {
        h.step(&LEFT);
        assert_eq!(h.w.fighter(victim).hit.hitpause, 1.0);
        h.step(&RIGHT);
    }
    assert_eq!(h.w.fighter(victim).hit.hitpause, 0.0);
    h.step(&LEFT);
    let vx = h.w.fighter(victim).hit.add_kb_vx;
    assert!(vx > 0.0, "holding right at DMHitPauseEnd must turn the upward launch right, got {vx}");
}

#[test]
fn di_uses_the_last_tick_of_hitpause() {
    reverse_after_launch(true);
}

#[test]
fn di_without_hitpause_uses_the_hit_tick() {
    reverse_after_launch(false);
}

#[test]
fn a_rehit_before_movement_uses_the_current_stick() {
    let Some(mut h) = pair() else { return };
    let victim = h.fighter(1);
    let hit = upward_hit(h.fighter(0), false);
    h.step(&LEFT);
    receive_hit(&mut h.w, victim, &hit);
    h.step(&LEFT);
    assert!(h.w.fighter(victim).hit.add_kb_vx < 0.0);

    // Already in hitstun, the victim can take another hit after reading the stick but before moving.
    tick::begin_frame_input(&mut h.w, victim, RIGHT[1]);
    receive_hit(&mut h.w, victim, &hit);
    tick::cmc_tick_own(&mut h.w, victim);
    let vx = h.w.fighter(victim).hit.add_kb_vx;
    assert!(vx > 0.0, "the second hit must see right, got {vx}");
}
