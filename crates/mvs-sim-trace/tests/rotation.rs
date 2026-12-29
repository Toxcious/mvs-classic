//! Switchyard's span in the match. The platform, edge, projectile and bot
//! queries must all agree on its current position after a rewind.
use super::freight::{hit_switch, switchyard};
use mvs_sim::{
    InputState, World,
    actors::{
        Projectile, ProjectileClass,
        projectile_move::{self, HitShape},
    },
    ai::{sweep::trace_sweep, util::waypoints},
    fighter::{
        body::{self, PlatformRef},
        traces::{
            self,
            edges::{self, EdgeRef},
        },
    },
    names::Name,
    snapshot::SnapshotRing,
    state::hash_of,
    world::{spawned_platform::BlockKind, stage_query::StageShape},
};

fn idle(w: &mut World, ticks: usize) {
    for _ in 0..ticks {
        w.step(&[InputState::default(), InputState::default()]);
        w.events.clear();
    }
}

fn ride(w: &mut World) -> (PlatformRef, f32) {
    let id = w.players[1];
    let span = w.stage_run.as_ref().unwrap().boxes.iter().position(|b| b.solid == 0).unwrap();
    let base = PlatformRef::Solid(u32::try_from(span).unwrap());
    body::set_grounded(w, id, true);
    w.fighter_mut(id).platforms.base = Some(base);
    let y = body::stand_y_of(w, id);
    let b = &mut w.fighter_mut(id).body;
    b.x = 100.;
    b.y = y;
    b.prev_x = b.x;
    b.prev_y = b.y;
    b.vx = 0.;
    b.vy = 0.;
    (base, y)
}

#[test]
fn a_translation_carries_once_and_a_blocked_turn_keeps_both_coordinates() {
    let Some(mut w) = switchyard() else { return };
    idle(&mut w, 45);
    let id = w.players[1];
    let (base, y) = ride(&mut w);
    let mut state = w.stage_logic().unwrap().clone();
    state.objects[0].x = 25;
    state.objects[0].y = 10;
    assert!(w.restore_stage_logic(state));
    idle(&mut w, 1);
    assert_eq!(w.fighter(id).platforms.base, Some(base));
    assert_eq!(w.fighter(id).body.x, 125.);
    assert!((w.fighter(id).body.y - y - 10.).abs() < 0.01);
    assert_eq!(w.stage_run.as_ref().unwrap().solids[0].rotation.angle, None);

    // The span would carry its rider through the main floor.
    let mut state = w.stage_logic().unwrap().clone();
    state.objects[0].x = 35;
    state.objects[0].y = -480;
    state.objects[0].centidegrees = 100;
    assert!(w.restore_stage_logic(state));
    idle(&mut w, 1);
    let state = w.stage_logic().unwrap();
    let o = &state.objects[0];
    assert_eq!((o.x, o.y, o.centidegrees), (25, 10, 0));
    assert!(state.events.iter().any(|e| e[0] == mvs_stage::logic::Trigger::Blocked as i32 && e[1] == 0));
    assert_eq!(w.fighter(id).body.x, 125.);
    assert_eq!(w.fighter(id).platforms.base, Some(base));
}

#[test]
fn the_span_carries_a_rider_then_releases_him_and_replays_the_turn() {
    let Some(mut w) = switchyard() else { return };
    hit_switch(&mut w);
    idle(&mut w, 45);
    let id = w.players[1];
    let (base, y) = ride(&mut w);
    idle(&mut w, 10);
    let deck = PlatformRef::Poly(0);
    let f = w.fighter(id);
    assert_eq!(f.platforms.base, Some(deck));
    assert!(f.body.x < 100. && f.body.y > y);
    assert!(!f.platforms.platforms.contains(&base));
    assert_eq!(w.stage_run.as_ref().unwrap().solids[0].rotation.angle, Some(1500));
    let mut jump = w.clone();
    body::impart_base(&mut jump, id, deck);
    assert!(jump.fighter(id).body.vx < f.body.vx);
    assert!(jump.fighter(id).body.vy > f.body.vy);

    let mut saves = SnapshotRing::new(1, &w);
    saves.save(0, &w);
    let top = body::floor_top(&w, id);
    idle(&mut w, 27);
    assert_ne!(w.fighter(id).platforms.base, Some(deck), "the face is too steep to walk");
    let expected = hash_of(&w);
    assert!(saves.load(0, &mut w));
    assert_eq!(body::floor_top(&w, id), top);
    idle(&mut w, 27);
    assert_eq!(hash_of(&w), expected);
}

#[test]
fn the_vertical_span_stops_a_projectile_and_a_fast_pawn_and_is_visible_to_bots() {
    let Some(mut w) = switchyard() else { return };
    hit_switch(&mut w);
    let edge = edges::edge_poly_of(&w, EdgeRef::Solid(0));
    assert!(edge >= 0);
    let before = edges::edge_poly_points(&w, edge);
    idle(&mut w, 105);
    assert_eq!(w.stage_run.as_ref().unwrap().solids[0].rotation.angle, Some(9000));
    let after = edges::edge_poly_points(&w, edge);
    assert!(after.iter().any(|p| p[2] == 300.));
    for (old, new) in before.iter().zip(&after) {
        assert_eq!((new[1], new[2]), (old[2], -old[1]), "an edge follower keeps its next corner");
    }
    let lift = &w.stage.stage_platforms[0];
    assert!(waypoints(&w).any(|p| p.y == -(lift.left + lift.right) * 0.5 && p.z == lift.top + 100.));
    assert!(waypoints(&w).any(|p| p.y == 0. && p.z == 750.));
    let bot = trace_sweep(&mut w, 200., 500., -200., 500., 5., None).unwrap();
    assert!(matches!(bot.shape, StageShape::Poly(ref p) if p.solid == 0));

    let mut p = Projectile::new(Name::NONE, ProjectileClass::ShaggySandwichProjectile, None, 0, 0);
    p.x = -200.;
    p.y = 500.;
    p.scale = 1.;
    p.cap_h = 8.;
    p.cap_r = 8.;
    let shapes = w.blocker_shapes(BlockKind::Trace);
    assert!(projectile_move::move_comp(&mut p, &w.stage.ground, shapes.view(), 400., 0., false));
    assert_eq!(p.hit_shape, HitShape::Poly(0));
    assert!(p.hit_nx < -0.99 && p.x < -20.);

    let id = w.players[1];
    body::set_grounded(&mut w, id, false);
    let wall = mvs_sim::fighter::moves::trace_block(&w, id, -200., 400., 200., 400.).unwrap();
    assert!((wall.x + 20.).abs() < 0.01 && wall.ny.abs() < 0.01);
    let b = &mut w.fighter_mut(id).body;
    b.prev_x = -200.;
    b.prev_y = 400.;
    b.x = 200.;
    b.y = 400.;
    b.vx = 900.;
    traces::collide_polys(&mut w, id, false);
    assert!(w.fighter(id).body.x < -20. && w.fighter(id).body.vx.abs() < 0.01);
    idle(&mut w, 1);
    assert!(!edges::edge_poly_live(&w, edge));
    assert!(w.blocker_shapes(BlockKind::Trace).polys.iter().all(|q| q.solid != 0));
}
