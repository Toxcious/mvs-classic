//! Morty's marker finishes its rewind with a direct launch and the buff's separate NetImpulse.

use mvs_anim::montage::PROXY_NONE;
use mvs_sim::combat::hit::{ReceiveHitO, kb_stun_times, receive_hit};
use mvs_sim::consts::KB_MULT;
use mvs_sim::events::Event;
use mvs_sim::fighter::anim::montages::start_montage;
use mvs_sim::input::NO_INPUT;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness;

fn recall(stunned: bool) {
    let player = |ch: &str| MatchPlayer { character: Some(ch.into()), ..Default::default() };
    let setup = MatchSetup { players: vec![player("morty"), player("shaggy")], ..Default::default() };
    let Some(mut h) = harness::fresh(&setup, 1) else { return };
    let idle = [NO_INPUT; 2];
    for _ in 0..10 {
        h.step(&idle);
    }
    let morty = h.fighter(0);
    let down = h.w.lit("C019_Special_Down_Montage");
    start_montage(&mut h.w, morty, down, &PROXY_NONE, None);
    for _ in 0..360 {
        // A hit just before the automatic recall lasts through the marker's half-second rewind.
        if stunned && h.w.actors.markers.iter().any(|(_, m)| m.age + 1 == m.auto_tick) {
            let dist = 3200.0;
            let stun = kb_stun_times(dist, 1.0);
            let hit = ReceiveHitO {
                damage: 8.0,
                vx: 0.0,
                vy: dist * KB_MULT,
                hitpause_frames: 12.0,
                hitpause_sec: Some(0.2),
                hitstun_frames: stun.kb_stun_frames,
                hitstun_sec: Some(stun.kb_stun_sec),
                kb_stun_frames: stun.kb_stun_frames,
                kb_stun_sec: Some(stun.kb_stun_sec),
                kbi: 1.0,
                dir_x: Some(0.0),
                dir_y: Some(1.0),
                att: Some(h.fighter(1)),
                dealer: None,
                raw_damage: None,
                base_kb: None,
                kb_dist: dist,
                hit_stun_mult: 1.0,
                hit_pause_time: 0.2,
            };
            receive_hit(&mut h.w, morty, &hit);
        }
        h.step(&idle);
        if h.w.events.iter().any(|e| matches!(e, Event::MarkerBurst { .. })) {
            break;
        }
    }
    let fighter = h.w.fighter(morty);
    assert_eq!(fighter.moves.impulse.as_ref().map(|i| i.vy), Some(1.0), "the marker's direct launch");
    assert_eq!(fighter.moves.net.as_ref().map(|i| (i.vx, i.vy)), Some((-10.0, 1000.0)), "the buff's impulse");
    h.step(&idle);
    let fighter = h.w.fighter(morty);
    assert_eq!(fighter.hit.hitstun > 0.0, stunned);
    assert_eq!(fighter.hit.hitpause, 0.0);
    assert!(fighter.moves.net.is_none(), "OnMovementUpdated must consume the stored impulse");
    if stunned {
        assert!(fighter.moves.impulse.is_none(), "only the direct launch applies in hitstun");
        for _ in 0..30 {
            h.step(&idle);
            if h.w.fighter(morty).hit.hitstun == 0.0 {
                break;
            }
        }
        assert_eq!(h.w.fighter(morty).hit.hitstun, 0.0);
        h.step(&idle);
        assert!(h.w.fighter(morty).body.vy <= 0.0, "no delayed launch on recovery");
    } else {
        assert_eq!(fighter.moves.impulse.as_ref().map(|i| i.vy), Some(1000.0));
        h.step(&idle);
        assert!(h.w.fighter(morty).body.vy > 0.0, "the buff launches Morty on the next move");
    }
}

#[test]
fn hitstun_drops_the_recall_impulse() {
    recall(true);
}

#[test]
fn unstunned_recall_launches_on_the_next_move() {
    recall(false);
}
