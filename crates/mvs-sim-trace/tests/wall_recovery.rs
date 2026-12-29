//! Wall jumps during recovery, including a refused jump branch and Rick's enlarged reach.

use mvs_sim::combat::buffs::spawn_buff;
use mvs_sim::fighter::{cap_half, cap_radius, moves, set_grounded};
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::math::narrow;
use mvs_sim::setup::{INPUT_OPEN_TICKS, MatchPlayer, MatchSetup};
use mvs_sim::state::hash_of;
use mvs_sim_trace::harness;

#[test]
fn a_refused_jump_in_the_bat_swing_window_still_reaches_the_wall() {
    let player =
        |name: &str, team| MatchPlayer { character: Some(name.to_owned()), team: Some(team), ..Default::default() };
    let setup = MatchSetup {
        players: vec![player("bugs", 0), player("rick", 1)],
        flow: true,
        local_play: true,
        ..Default::default()
    };
    let Some(mut h) = harness::fresh_on(&setup, 2812121, "m011") else { return };
    let bugs = h.fighter(0);
    for _ in 1..INPUT_OPEN_TICKS {
        h.step(&[NO_INPUT; 2]);
    }
    for t in 0..145 {
        let input = match t {
            0..=42 => InputState { x: -1.0, ..NO_INPUT },
            46 | 60 => InputState { jump: true, ..NO_INPUT },
            99 => InputState { y: 1.0, attack: true, ..NO_INPUT },
            100.. => InputState { x: 1.0, ..NO_INPUT },
            _ => NO_INPUT,
        };
        h.step(&[input, NO_INPUT]);
    }
    // Both presses meet the immediate window with no air jumps left. Only tick 147 reaches the wall.
    let before = h.w.clone();
    let mut jump = |at| {
        h.w.clone_from(&before);
        for t in 145..=151 {
            if t == at {
                assert_eq!(h.w.fighter(bugs).jump.jumps, 2);
                assert!(!mvs_sim::fighter::is_attacking(&h.w, bugs));
            }
            h.step(&[InputState { x: 1.0, jump: t == at, ..NO_INPUT }, NO_INPUT]);
        }
        assert_eq!(h.w.fighter(bugs).body.vy > 0.0, at == 147, "jump at {at}");
        hash_of(&h.w)
    };
    let recovered = jump(147);
    jump(145);
    assert_eq!(recovered, jump(147), "same recovery after rewind");
}

#[test]
fn enlarged_rick_pushes_off_when_the_diagonal_reaches_the_ledge() {
    let player = |name: &str| MatchPlayer { character: Some(name.to_owned()), bot: false, ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player("rick"), player("shaggy")], ..MatchSetup::default() };
    for (depth, push) in [(0.5, 0.0), (1.0, 600.0)] {
        let Some(mut h) = harness::fresh(&setup, 1) else { return };
        for _ in 0..120 {
            h.step(&[NO_INPUT; 2]);
        }
        let f = h.fighter(0);
        set_grounded(&mut h.w, f, false);
        let height = cap_half(&h.w, f);
        let buff = h.w.lit("Buff_Enlarge_C");
        spawn_buff(&mut h.w, f, buff, 3.75, Some(1), Some(f), true, None).expect("Rick enlarges himself");
        assert!(cap_half(&h.w, f) > height);

        let right = narrow(h.w.stage.ground.right);
        let top = narrow(h.w.stage.ground.top);
        let reach = cap_radius(&h.w, f) + 30.0;
        let fi = h.w.fighter_mut(f);
        fi.body.facing_dir = -1.0;
        fi.body.x = right + reach + 5.0;
        fi.body.y = top - height * depth;
        assert!(!moves::try_wall_jump(&mut h.w, f), "beyond the enlarged reach");

        // BaseFighter @62087-62248. At one capsule half height below the ledge, the diagonal hits
        // the wall just below its lip. At half that depth only the horizontal trace hits (@63158).
        h.w.fighter_mut(f).body.x = right + reach - 10.0;
        assert!(moves::try_wall_jump(&mut h.w, f));
        let impulse = h.w.fighter(f).moves.net.as_ref().expect("wall jump impulse");
        assert!(impulse.vy > 0.0);
        assert_eq!(impulse.vx, push, "lateral push at depth {depth}");
    }
}
