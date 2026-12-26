//! Sweep, rebound and support checks, plus an imported movement comparison.

use super::*;
use crate::{fighter::FighterId, world::stage_query::Shapes};
use mvs_collision::Ground;
use serde_json::json;

const FLOOR: Ground = Ground { left: -100., right: 100., bottom: -40., top: 0. };

fn config() -> BodyMotion {
    serde_json::from_value(json!({
        "radius":2,"half_height":3,"gravity_scale":1,"bounciness":0.5,"friction":0.25,
        "pass_rising":true, "after_bounce":{"count":1,"bounciness":0,"friction":1},
        "after_ticks":{"ticks":3,"gravity_scale":2}
    }))
    .unwrap()
}

fn actor() -> ScriptedBody {
    ScriptedBody::new(FighterId::new(0, 0), 0)
}

fn space(boxes: &[Ground]) -> Space<'_> {
    Space { ground: &FLOOR, shapes: Shapes::boxes(boxes), radius: 2., half_height: 3., ignore: None }
}

#[test]
fn limits_and_switches_are_checked() {
    let d = crate::package::body("mod.test.motion", Default::default());
    config().validate(&d).unwrap();
    for (field, bad) in [
        ("/radius", json!(0)),
        ("/half_height", json!(1)),
        ("/max_speed", json!(-1)),
        ("/friction", json!(1000)),
        ("/gravity_scale", json!(33)),
        ("/bounciness", json!(1.1)),
        ("/after_bounce/count", json!(0)),
        ("/after_bounce/friction", json!(-1)),
        ("/after_ticks/ticks", json!(36001)),
        ("/after_ticks/gravity_scale", json!(-3)),
    ] {
        let mut v = serde_json::to_value(config()).unwrap();
        *v.pointer_mut(field).unwrap() = bad;
        assert!(serde_json::from_value::<BodyMotion>(v).unwrap().validate(&d).is_err(), "{field}");
    }
    let mut v = serde_json::to_value(config()).unwrap();
    v["after_ticks"]["extra"] = json!(true);
    assert!(serde_json::from_value::<BodyMotion>(v).is_err());
}

#[test]
fn gravity_is_delayed_and_motion_replays_from_restored_state() {
    let cfg = config();
    let mut s = actor();
    s.y = 40.;
    s.entity.age = 3;
    cfg.advance(&mut s, &space(&[]));
    assert_eq!((s.y, s.vy), (40. - GRAVITY_Z * DT * 0.5 * DT, -GRAVITY_Z * DT));
    s.entity.age = 4;
    cfg.advance(&mut s, &space(&[]));
    assert_eq!(s.vy, -GRAVITY_Z * DT - 2. * GRAVITY_Z * DT);
    s.motion.speed = Some(120.);
    s.vy = -120.;
    let mut restored = s.clone();
    for body in [&mut s, &mut restored] {
        for _ in 0..60 {
            cfg.advance(body, &space(&[]));
            assert!(body.vy.abs() <= 120.001);
        }
        assert!(body.follow_bounced && body.grounded && body.bounces >= 2);
        assert!((3.0..=4.25).contains(&body.y));
    }
    assert_eq!(crate::state::hash_of(&s), crate::state::hash_of(&restored));
}

#[test]
fn fast_sweeps_rebound_from_a_thin_wall_and_escape_penetration() {
    let wall = Ground { left: 10., right: 10.1, bottom: 0., top: 100. };
    let blockers = [wall];
    let mut cfg = config();
    cfg.gravity_scale = 0.;
    let mut s = actor();
    s.y = 20.;
    s.vx = 2400.;
    s.vy = 160.;
    cfg.advance(&mut s, &space(&blockers));
    assert_eq!(s.bounces, 1);
    assert!(s.follow_bounced && !s.grounded && s.x < 8.);
    assert_eq!((s.vx, s.vy), (-1200., 120.));
    let mut trapped = actor();
    trapped.y = 2.;
    space(&[]).safe_move(&mut trapped, 0., 1.);
    assert!(trapped.y >= 4.);
}

#[test]
fn a_moving_floor_carries_once_and_ends_at_its_ledge() {
    let mut s = actor();
    s.y = 13.;
    let floor = Ground { left: -10., right: 10., top: 14., bottom: 13. };
    let blockers = [floor];
    let env = space(&blockers);
    let mut cfg = config();
    cfg.gravity_scale = 0.;
    env.carry(&mut s, Surface::Box(floor), 3., 4.);
    assert_eq!((s.x, s.y), (3., 17.));
    assert_eq!(cfg.advance(&mut s, &env), Some(Surface::Box(floor)));
    assert!(s.grounded);
    s.vx = 1200.;
    assert_eq!(cfg.advance(&mut s, &env), None);
    assert!(!s.grounded);
    space(&[]).carry(&mut s, Surface::Box(floor), 30., 40.);
    assert_eq!(s.y, 17.);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn projected_flight_matches_imported_body_through_first_bounce() {
    use crate::{
        MatchSetup, actors::world_actor::actor_entry, chars::tom_and_jerry::jerry, registry::ActorHooks,
        setup::MatchPlayer,
    };
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &["tomandjerry"], "trainingroomsmall").unwrap();
    let mut cfg = BodyMotion::project(&data.chars["tomandjerry"], jerry::JERRY);
    cfg.max_speed = 3500.;
    cfg.validate(&data.chars["tomandjerry"]).unwrap();
    let setup = MatchSetup {
        players: vec![MatchPlayer { character: Some("tomandjerry".into()), ..Default::default() }],
        ..Default::default()
    };
    let mut w = World::new(std::sync::Arc::new(data), 7, &setup).unwrap();
    let f = w.players[0];
    w.fighter_mut(f).body.x = -1000.;
    let y = crate::math::narrow(w.stage.ground.top) + 360.;
    let id = jerry::spawn_jerry(&mut w, f, 0., y, 30., -200., false, cfg.max_speed).unwrap();
    let ActorHooks::World(hooks) = actor_entry(&w, ActorRef::Actor(id)).unwrap().hooks else { panic!() };
    let step = hooks.step.unwrap();
    let mut s = ScriptedBody::new(f, 0);
    let native = jerry::jerry_of(&w, id).unwrap();
    (s.x, s.y, s.vx, s.vy) = (native.x, native.y, native.vx, native.vy);
    let scale = w.actors.actors.get(id).unwrap().size_scale.unwrap_or(1.);
    for age in 1..=34 {
        s.entity.age = age;
        let blockers = w.blocker_shapes(BlockKind::Pawn);
        cfg.advance(
            &mut s,
            &Space {
                ground: &w.stage.ground,
                shapes: blockers.view(),
                radius: cfg.radius * scale,
                half_height: cfg.half_height * scale,
                ignore: None,
            },
        );
        step(&mut w, id);
        let native = jerry::jerry_of(&w, id).unwrap();
        assert_eq!((s.x, s.y, s.vx, s.vy), (native.x, native.y, native.vx, native.vy), "tick {age}");
    }
    assert!(s.follow_bounced);
}
