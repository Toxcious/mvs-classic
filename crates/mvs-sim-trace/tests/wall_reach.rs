//! BaseFighter's wall slide and wall jump traces against stage edges and curved walls.

use mvs_sim::actors::ActorRef;
use mvs_sim::combat::buffs::spawn_buff;
use mvs_sim::fighter::traces::box_trace_single;
use mvs_sim::fighter::traces::solids::fighter_polys;
use mvs_sim::fighter::{cap_half, cap_radius, moves, set_grounded};
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::math::narrow;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness;

#[test]
fn enlargement_extends_wall_reach_without_raising_the_trace() {
    let player = |name: &str| MatchPlayer { character: Some(name.to_owned()), bot: false, ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player("rick"), player("shaggy")], ..MatchSetup::default() };
    let Some(mut h) = harness::fresh(&setup, 1) else { return };
    for _ in 0..120 {
        h.step(&[NO_INPUT; 2]);
    }
    let f = h.fighter(0);
    set_grounded(&mut h.w, f, false);
    let right = narrow(h.w.stage.ground.right);
    // BaseFighter @80854, @81251. The trace's bottom just clears the ledge at this centre height.
    let edge_y = narrow(h.w.stage.ground.top) - cap_half(&h.w, f) * 0.45 + 60.0;
    let radius = cap_radius(&h.w, f);
    let fi = h.w.fighter_mut(f);
    fi.body.facing_dir = -1.0;
    fi.air.last_move_in = -1.0;
    fi.body.vy = -100.0;
    fi.body.x = right + radius + 35.0;
    fi.body.y = edge_y - 5.0;
    assert!(moves::wall_trace(&h.w, f), "ordinary reach just below the ledge");
    h.w.fighter_mut(f).body.x = right + radius * 1.4 + 35.0;
    assert!(!moves::wall_trace(&h.w, f), "beyond ordinary reach");

    // PolymorphGrenade @728-949. The extra reach comes from the scaled radius (@80965-81015).
    let buff = h.w.lit("Buff_Enlarge_C");
    spawn_buff(&mut h.w, f, buff, 3.75, Some(1), Some(f), true, None).expect("Rick enlarges himself");
    assert!(cap_radius(&h.w, f) > radius);
    h.w.fighter_mut(f).body.y = edge_y + 5.0;
    assert!(!moves::wall_trace(&h.w, f), "still above the ledge");
    let fi = h.w.fighter_mut(f);
    fi.body.y = edge_y - 5.0;
    fi.jump.jumps = 2;
    fi.air.air_evades = 2;
    fi.air.air_specials = 2;
    moves::wall_slide_check(&mut h.w, f, &[]);
    let fi = h.w.fighter(f);
    assert!(fi.wall.wall_sliding, "the enlarged fighter reaches the wall at the same height");
    assert_eq!((fi.jump.jumps, fi.air.air_evades, fi.air.air_specials), (0, 0, 0));
}

/// The live left pillar, the fighter's x when touching its left edge and the cap's centre height.
fn left_pillar() -> Option<(harness::Harness, f32, f32)> {
    let player = || MatchPlayer { character: Some("shaggy".to_owned()), bot: false, ..Default::default() };
    let setup = MatchSetup { players: vec![player(), player()], allow_hazards: true, ..Default::default() };
    let mut h = harness::fresh_on(&setup, 1, "treehouse")?;
    for _ in 0..120 {
        h.step(&[NO_INPUT; 2]);
    }
    let f = h.fighter(0);
    let mut polys = Vec::new();
    fighter_polys(&h.w, f, &mut polys);
    let cap = polys.iter().find(|q| q.bounds().right < 0.0).expect("left pillar cap");
    let bounds = cap.bounds();
    let middle = narrow((bounds.bottom + bounds.top) * 0.5);
    let edge = narrow(bounds.left) - cap_radius(&h.w, f);
    Some((h, edge, middle))
}

#[test]
fn tree_fort_wall_jump_reaches_farther_up_the_curve_than_wall_slide() {
    let Some((mut h, edge, middle)) = left_pillar() else { return };
    let f = h.fighter(0);
    let start = h.w.clone();
    // At 90 above the centre the level ray still reaches the cap (BaseFighter @63158).
    // The slide sweep hits a face with |normal.Y| about 0.875, short of the 0.9 cutoff (@81636).
    for (dy, gap, slide, jump) in [
        (50.0, 10.0, true, true),
        (33.65, 10.0, true, true),
        (36.25, 10.0, true, true),
        (90.0, 10.0, false, true),
        (50.0, 60.0, false, false),
        (-330.0, 10.0, true, true), // rectangular trunk below the cap
    ] {
        h.w = start.clone();
        let (x, y) = (edge - gap, middle + dy);
        set_grounded(&mut h.w, f, false);
        let fi = h.w.fighter_mut(f);
        (fi.body.x, fi.body.y, fi.body.prev_x, fi.body.prev_y) = (x, y, x, y);
        (fi.body.vx, fi.body.vy, fi.body.facing_dir) = (0.0, -100.0, 1.0);
        (fi.jump.jumps, fi.air.air_evades, fi.air.air_specials) = (2, 2, 2);
        assert_eq!(moves::wall_trace(&h.w, f), slide, "slide at height {dy}, gap {gap}");
        for _ in 0..2 {
            h.step(&[InputState { jump: true, ..NO_INPUT }, NO_INPUT]);
        }
        let fi = h.w.fighter(f);
        assert_eq!(fi.jump.jumps, if jump { 1 } else { 2 }, "jumps at height {dy}, gap {gap}");
        assert_eq!(fi.body.vy > 0.0, jump, "recovery at height {dy}, gap {gap}");
    }
}

#[test]
fn wall_slide_tests_only_the_first_blocking_face() {
    let Some((mut h, edge, middle)) = left_pillar() else { return };
    let f = h.fighter(0);
    let (x, y) = (edge - 10.0, middle + 90.0);
    let fi = h.w.fighter_mut(f);
    (fi.body.x, fi.body.y, fi.body.facing_dir) = (x, y, 1.0);
    let z = y + fi.capsule.cap_half_u * 0.45;
    let end = x + cap_radius(&h.w, f) + 40.0;
    // Introduce a vertical face behind the sloping cap, then in front. Both lie in reach.
    // BaseFighter @81251 takes one blocking hit before testing its normal.
    for (distance, slide) in [(112.0, false), (90.0, true)] {
        let g = &mut h.w.stage.ground;
        (g.left, g.right) = (f64::from(x + distance), f64::from(x + 200.0));
        (g.bottom, g.top) = (f64::from(z - 100.0), f64::from(z + 100.0));
        let first = box_trace_single(&mut h.w, x, z, end, z, 0.0, 60.0, 0.0, 2, &[], Some(ActorRef::Fighter(f)))
            .expect("channel 2 hit");
        assert!(!first.initial);
        assert_eq!(first.nx.abs() > 0.9, slide, "first normal at {distance}");
        assert_eq!(moves::wall_trace(&h.w, f), slide, "vertical face at {distance}");
    }
}
