//! Comp_Pawn_DamageManager samples the victim's stick when DMHitPauseEnd calls ApplyKnockback.

use mvs_sim::InputState;
use mvs_sim::combat::hit::{ReceiveHitO, receive_hit};
use mvs_sim::fighter::{FighterId, cap_radius, tick};
use mvs_sim::input::NO_INPUT;
use mvs_sim::math::ue;
use mvs_sim::setup::{KoZoomRule, MatchPlayer, MatchSetup};
use mvs_sim_trace::harness::{self, Harness};

const LEFT: [InputState; 2] = [NO_INPUT, InputState { x: -1.0, ..NO_INPUT }];
const RIGHT: [InputState; 2] = [NO_INPUT, InputState { x: 1.0, ..NO_INPUT }];

fn pair(victim: &str) -> Option<Harness> {
    let player = |ch: &str| MatchPlayer { character: Some(ch.into()), ..Default::default() };
    let setup = MatchSetup { players: vec![player("batman"), player(victim)], ..Default::default() };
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
    let Some(mut h) = pair("shaggy") else { return };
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
    let Some(mut h) = pair("shaggy") else { return };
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

#[test]
fn launch_uses_the_victims_horizontal_and_vertical_di() {
    let up = InputState { y: 1.0, ..NO_INPUT };
    for (name, horizontal, vertical) in [("shaggy", 10.5, 15.0), ("irongiant", 15.0, 19.0)] {
        let Some(mut h) = pair(name) else { return };
        let victim = h.fighter(1);
        for _ in 0..120 {
            h.step(&[NO_INPUT; 2]);
        }
        for _ in 0..9 {
            h.step(&[NO_INPUT, InputState { jump: true, ..NO_INPUT }]);
        }
        let air = h.w.clone();
        for (x, y, stick, kbi, expected) in [
            (1.0, 0.0, up, 1.0, horizontal),
            (0.0, 1.0, RIGHT[1], 1.0, 90.0 - vertical),
            (0.0, 1.0, RIGHT[1], 0.0, 90.0), // IgnoreKBI
            (0.0, 1.0, NO_INPUT, 1.0, 90.0),
            (0.0, -1.0, RIGHT[1], 1.0, -90.0),
        ] {
            h.w = air.clone();
            h.step(&[NO_INPUT, stick]);
            assert!(!h.w.fighter(victim).body.on_floor);
            let hit = ReceiveHitO {
                vx: x * 1450.0,
                vy: y * 1450.0,
                kbi,
                dir_x: Some(x),
                dir_y: Some(y),
                ..upward_hit(h.fighter(0), true)
            };
            receive_hit(&mut h.w, victim, &hit);
            for _ in 0..3 {
                h.step(&[NO_INPUT, stick]);
            }
            let hit = &h.w.fighter(victim).hit;
            let angle = ue::deg_atan2(hit.add_kb_vy, hit.add_kb_vx);
            assert!((angle - expected).abs() < 0.001, "{name} expected {expected} degrees, got {angle}");
        }
    }
}

#[test]
fn combo_di_is_added_after_scaling_the_base_angle() {
    let Some(mut h) = pair("irongiant") else { return };
    let victim = h.fighter(1);
    h.step(&RIGHT);
    let hit = upward_hit(h.fighter(0), false);
    receive_hit(&mut h.w, victim, &hit);
    let f = h.w.fighter_mut(victim);
    f.attackers.di_combo = 6.0;
    f.moves.folds.get_or_insert_default().di = Some(0.5);
    h.step(&RIGHT);
    let hit = &h.w.fighter(victim).hit;
    let turn = ue::deg_atan2(hit.add_kb_vx, hit.add_kb_vy);
    assert!((turn - (19.0 * 0.5 + 10.5)).abs() < 0.001, "got {turn} degrees");
}

#[test]
fn ko_zoom_allows_the_victims_full_di_turn() {
    // At 5000 speed the 18-tick forecast covers about 1019 units sideways after a 10.5 degree turn
    // and 1001 after a 15 degree turn. Only Iron Giant can keep his capsule inside.
    for (name, lethal) in [("shaggy", true), ("irongiant", false)] {
        let Some(mut h) = pair(name) else { return };
        std::sync::Arc::make_mut(&mut h.w.setup).ko_zoom = KoZoomRule::EveryKo;
        let victim = h.fighter(1);
        let x = h.w.stage.blast.right + cap_radius(&h.w, victim) - 1010.0;
        let f = h.w.fighter_mut(victim);
        f.body.x = x;
        f.body.y = 900.0;
        f.body.on_floor = false;
        let hit =
            ReceiveHitO { vx: 5000.0, vy: 0.0, dir_x: Some(1.0), dir_y: Some(0.0), ..upward_hit(h.fighter(0), true) };
        receive_hit(&mut h.w, victim, &hit);
        assert_eq!(h.w.holding(), lethal, "{name}");
    }
}
