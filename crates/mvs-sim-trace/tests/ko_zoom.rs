//! An attack with both sides at match point. Compare every advancing step with the plain match.
use mvs_sim::{input::NO_INPUT, setup::KoZoomRule, state::hash_of};
use mvs_sim_trace::harness;
use std::sync::Arc;

#[test]
fn ko_zoom_winning_hit_adds_only_holds() {
    use mvs_sim::{
        ai::bt::BtBot,
        setup::{MatchPlayer, MatchSetup, Rules},
    };
    // This match-point throw clears the stage on both DI turns.
    let player = |key: &str, bot| MatchPlayer {
        character: Some(key.to_owned()),
        starting_damage: Some(320.0),
        bot,
        difficulty: if bot { Some(8.0) } else { None },
        ..Default::default()
    };
    let setup = MatchSetup {
        players: vec![player("batman", false), player("shaggy", true)],
        rules: Some(Rules { knockouts_to_win: 1.0, duration: 60.0, stocks: false }),
        flow: true,
        ko_zoom: KoZoomRule::FinalKo,
        ..Default::default()
    };
    let Some(mut h) = harness::fresh_on(&setup, 1, "trainingroomsmall") else { return };
    let trees = Arc::new(h.w.data.bot_trees.clone());
    h.w.bot_trees = Some(trees.clone());
    let mut bot = BtBot::match_bot(12346, &trees, 8);
    let me = h.w.players[1];
    let mut plain = h.w.clone();
    Arc::make_mut(&mut plain.setup).ko_zoom = KoZoomRule::Off;
    let mut other_bot = BtBot::match_bot(12346, &trees, 8);
    for _ in 0..800 {
        h.w.events.clear();
        plain.events.clear();
        let inputs = [NO_INPUT, bot.think(&mut h.w, me)];
        let reference = [NO_INPUT, other_bot.think(&mut plain, me)];
        h.w.step(&inputs);
        plain.step(&reference);
        if h.w.ko_zoom().is_some() {
            break;
        }
    }
    assert!(h.w.holding(), "the attack must actually trigger KO Zoom");
    let mut holds = 0;
    for _ in 0..mvs_sim::world::KoZoom::END {
        let held = h.w.holding();
        let before = h.w.flow.tick;
        h.w.events.clear();
        h.w.step(&[NO_INPUT; 2]);
        if held {
            holds += 1;
            assert_eq!(h.w.flow.tick, before);
            assert!(h.w.events.is_empty());
        } else {
            plain.events.clear();
            plain.step(&[NO_INPUT; 2]);
            assert_eq!(h.w.flow.tick, plain.flow.tick);
        }
    }
    assert!(holds >= 29);
    assert!(h.w.ko_zoom().is_none());
    assert_eq!(hash_of(&h.w), hash_of(&plain));
    for _ in 0..90 {
        if h.w.flow.match_over {
            break;
        }
        h.w.events.clear();
        h.w.step(&[NO_INPUT; 2]);
    }
    assert!(h.w.flow.match_over);
}

/// The floor blocks a spike. The same hit below the ledge can finish the match.
#[test]
fn spike_needs_a_clear_path() {
    use mvs_sim::combat::hit::{ReceiveHitO, receive_hit};
    let Some(mut h) = harness::at_baseline("finn-combat", 6600) else { return };
    let setup = Arc::make_mut(&mut h.w.setup);
    setup.rules.as_mut().unwrap().knockouts_to_win = 1.0;
    setup.ko_zoom = KoZoomRule::FinalKo;
    let victim = h.fighter(0);
    let attacker = h.fighter(1);
    let hit = ReceiveHitO {
        damage: 8.0,
        vx: 0.0,
        vy: -18000.0,
        hitpause_frames: 8.0,
        hitpause_sec: None,
        hitstun_frames: 80.0,
        hitstun_sec: None,
        kb_stun_frames: 80.0,
        kb_stun_sec: None,
        kbi: 1.0,
        dir_x: Some(0.0),
        dir_y: Some(-1.0),
        att: Some(attacker),
        dealer: None,
        raw_damage: None,
        base_kb: None,
        kb_dist: 10000.0,
        hit_stun_mult: 1.0,
        hit_pause_time: 0.15,
    };
    for offstage in [false, true] {
        let mut w = h.w.clone();
        let (x, y) = if offstage {
            (w.stage.blast.right - 450.0, w.stage.blast.bottom + 250.0)
        } else {
            (0.0, mvs_sim::math::narrow(w.stage.ground.top) + 450.0)
        };
        let f = w.fighter_mut(victim);
        f.body.x = x;
        f.body.y = y;
        f.body.on_floor = false;
        receive_hit(&mut w, victim, &hit);
        assert_eq!(w.holding(), offstage);
    }
}
