//! Flight timing, overlap history and the projected component.
use super::*;
use crate::{fighter::FighterId, state::hash_of};
use serde_json::json;

fn example() -> Strike {
    serde_json::from_value(json!({
        "enabled":true, "radius":10, "plane_radius":12, "attack_type":1,
        "sustain_bounces":1, "stop_speed":50, "direction_ticks":2,
        "falling":{"base_knock_back":60,"knock_back_scaling":2},
        "hit":{"Damage":4,"HitEachActorOnlyOnce":true,"BaseKnockBack":100}
    }))
    .unwrap()
}

fn actor(rule: &Strike) -> ScriptedBody {
    let mut s = ScriptedBody::new(FighterId::new(0, 0), 0);
    s.strike = Some(Box::new(rule.initial([0., 0.])));
    s.hit = rule.packet(&Names::default());
    s
}

#[test]
fn malformed_shapes_delays_packets_and_unknown_montages_fail() {
    let d = crate::package::body("mod.test.strike", Default::default());
    example().validate(&d).unwrap();
    for (field, bad) in [
        ("/radius", json!(0)),
        ("/plane_radius", json!(-1)),
        ("/attack_type", json!(3)),
        ("/initial_facing", json!(0)),
        ("/bounce_sound", json!("pkg_")),
        ("/land_sound", json!("pkg_1#pkg_other")),
        ("/sustain_bounces", json!(256)),
        ("/stop_speed", json!(-1)),
        ("/bounce_montage", json!("missing")),
        ("/falling/knock_back_scaling", json!(65536)),
        ("/direction_ticks", json!(0)),
        ("/disable_ticks", json!(36001)),
        ("/elemental_proof", json!(true)),
        ("/hit/Damage", json!(-1)),
    ] {
        let mut v = serde_json::to_value(example()).unwrap();
        *v.pointer_mut(field).unwrap() = bad;
        assert!(serde_json::from_value::<Strike>(v).unwrap().validate(&d).is_err(), "{field}");
    }
    let mut v = serde_json::to_value(example()).unwrap();
    v["falling"]["raw"] = json!(1);
    assert!(serde_json::from_value::<Strike>(v).is_err());
    for key in ["HitOnlyOneFighter", "Unknown"] {
        let mut rule = example();
        rule.hit.insert(key.into(), Value::Bool(true));
        assert!(rule.validate(&d).is_err());
    }
}

#[test]
fn class_profiles_and_plane_selection_match_the_hit_pass() {
    let mut d = crate::package::body("mod.test.strike", Default::default());
    let rule = example();
    assert!(rule.bind(&mut d, 0).is_err());
    let def = mvs_data::fighter::ActorDef { p: Props::new(), components: Props::new(), supers: None, ifaces: None };
    d.fighter.actors = Some([("@body:0".into(), def)].into());
    rule.bind(&mut d, 0).unwrap();
    let bound = &d.fighter.actors.as_ref().unwrap()["@body:0"];
    assert_eq!(bound.p["ProjectileAttackType"].as_f64(), Some(1.));
    for k in ["ReflectDamageArea", "ReflectDamageArea2D"] {
        let shape = bound.components[k].as_obj();
        assert_eq!(crate::combat::spawned_hits::hit_box_types(shape), hit_types());
    }
    let s = actor(&rule);
    let flat = rule.sphere(&s, 2., true);
    let sphere = rule.sphere(&s, 2., false);
    assert_eq!((flat.z, flat.r), (None, 24.));
    assert_eq!((sphere.z, sphere.r), (Some(0.), 20.));
}

#[test]
fn falling_writes_the_packet_once_and_preserves_incoming_velocity() {
    let rule = example();
    let mut s = actor(&rule);
    (s.vx, s.vy) = (100., 2.);
    assert_eq!(dealer_motion(&s).2, Some([100., 2.]));
    receive_tick(&mut s, rule.falling);
    assert_eq!(s.hit.base_knock_back, Some(100.));
    s.vy = -2.;
    receive_tick(&mut s, rule.falling);
    assert_eq!((s.hit.base_knock_back, s.hit.knock_back_scaling), (Some(60.), Some(2.)));
    s.vx = -40.;
    assert_eq!(dealer_motion(&s), (-40., -2., Some([100., -2.])));
    s.hit.base_knock_back = Some(90.);
    receive_tick(&mut s, rule.falling);
    assert_eq!(s.hit.base_knock_back, Some(90.));
}

#[test]
fn slow_bounce_stops_aiming_and_landing_clears_all_victim_history() {
    let rule = example();
    let mut s = actor(&rule);
    let victim = ActorRef::Actor(ActorId::new(1, 0));
    let h = s.strike.as_mut().unwrap();
    h.hit_set.insert(3);
    h.over.insert(victim);
    h.once.insert(victim);
    s.vx = 50.;
    s.bounces = 1;
    rebound(&mut s, 0, &mut Impacts::default());
    let h = s.strike.as_ref().unwrap();
    assert!(h.active && !h.aiming && h.hit_set.contains(&3));
    s.vy = -2.;
    receive_tick(&mut s, rule.falling);
    assert_eq!(s.hit.base_knock_back, Some(100.));
    let mut replay = s.clone();
    for b in [&mut s, &mut replay] {
        b.bounces += 1;
        rebound(b, 0, &mut Impacts::default());
        let h = b.strike.as_ref().unwrap();
        assert!(h.land_pending && !h.active);
        assert!(h.over.is_empty() && h.once.is_empty() && h.hit_set.is_empty());
    }
    assert_eq!(hash_of(&s), hash_of(&replay));
}

#[test]
fn each_early_impact_can_reverse_the_launch_direction() {
    let mut s = actor(&Strike { sustain_bounces: 3, ..example() });
    for (n, vx, expected) in [(1, 100., -1.), (2, -100., 1.), (3, 100., 1.)] {
        s.bounces = n;
        s.vx = vx;
        rebound(&mut s, 0, &mut Impacts::default());
        assert_eq!(s.hit.knock_back_direction_vector.unwrap().x, Some(expected));
        assert!(s.strike.as_ref().unwrap().aiming);
    }
}

#[test]
fn repeated_floor_contacts_keep_the_first_two_positions_and_honor_later_motion_changes() {
    for (response_at, count) in [(0, 2), (1, 2), (4, 4)] {
        let mut s = actor(&example());
        let mut impacts = Impacts::default();
        s.vx = 90.;
        for i in 1..=8 {
            s.x = crate::real(i);
            s.y = -s.x;
            s.bounces += 1;
            rebound(&mut s, response_at, &mut impacts);
        }
        assert_eq!(s.bounces, count);
        assert_eq!(impacts.bounce, Some(([1., -1.], true)));
        assert_eq!(impacts.landing, Some([2., -2.]));
    }
}

#[cfg(feature = "package-parity")]
#[test]
#[ignore = "needs MVS_STORE"]
fn projected_launch_and_drop_keep_their_distinct_delays_and_rewind() {
    use crate::{
        MatchSetup,
        actors::world_actor::actor_entry,
        combat::elem::elem_of,
        package::{Definition, companion_guest, companion_source, full::child::Child, lab_world},
        registry::ActorHooks,
        setup::MatchPlayer,
    };
    const KEY: &str = "mod.test.strike";
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let mut data = mvs_data::GameData::load(&store, &["tomandjerry"], "trainingroomsmall").unwrap();
    data.buff_defaults = Some(mvs_data::shared(&store, mvs_data::path::BUFF_DEFAULTS).unwrap());
    let (json, samples) = companion_source(&data.chars["tomandjerry"]).unwrap();
    let config = serde_json::from_value(json!({"abi":1,"words":2,"reset":"stock"})).unwrap();
    let def = Definition::new(KEY, Default::default())
        .unwrap()
        .with_simulation(&json, &samples)
        .unwrap()
        .with_script(config, &companion_guest())
        .unwrap();
    let players = vec![MatchPlayer { character: Some(KEY.into()), ..Default::default() }; 2];
    let mut w = lab_world(data, 7, &MatchSetup { players, ..Default::default() }, &[def]).unwrap();
    let f = w.players[0];
    w.fighter_mut(f).body.x = -1000.;
    w.fighter_mut(f).body.facing_dir = -1.;
    let saved = w.clone();
    for (child, enabled) in [(Child::project("@body:10", 3500.), true), (Child::project_drop("@body:11"), false)] {
        w.clone_from(&saved);
        child.spawn(&mut w, f, ActorRef::Fighter(f), None);
        let id = w.actors.actors.iter().find(|(_, a)| a.owner == f && !a.dead).unwrap().0;
        let me = ActorRef::Actor(id);
        assert_eq!(active(&w, id), enabled);
        assert!(!can_clank(&w, id));
        assert_eq!(entities::body(&w, id).unwrap().facing, 1.);
        let ActorHooks::World(hooks) = actor_entry(&w, me).unwrap().hooks else { panic!() };
        let step = hooks.step.unwrap();
        let y = crate::math::narrow(w.stage.ground.top) + 360.;
        let b = entities::body_mut(&mut w, id).unwrap();
        (b.x, b.y, b.vx, b.vy) = (0., y, 30., -200.);
        let before = w.clone();
        let run = |w: &mut World| {
            // The caller drains step events. Restoring a snapshot skips them.
            w.events.clear();
            let fire = elem_of(w, me, BuffClass::BuffElementalFireproof).unwrap();
            let ice = elem_of(w, me, BuffClass::BuffElementalIceproof).unwrap();
            assert!(fire.passive && ice.passive && fire.serial < ice.serial);
            step(w, id);
            step(w, id);
            let b = entities::body(w, id).unwrap();
            assert_eq!(b.hit.base_knock_back, Some(1250.));
            assert_eq!(b.hit.knock_back_direction_vector.unwrap().x, Some(if enabled { -1. } else { 1. }));
            for _ in 2..90 {
                step(w, id);
                let b = entities::body(w, id).unwrap();
                assert_eq!(active(w, id), enabled && b.bounces < 2);
            }
            assert_eq!(entities::body(w, id).unwrap().bounces, 2);
            assert!(!active(w, id));
            assert!(elem_of(w, me, BuffClass::BuffElementalFireproof).unwrap().passive);
            let names = ["sfx_cha_tomandjerry_paddleball_nojerry_bounce", "sfx_cha_tomandjerry_paddleball_bounce"];
            let events = w
                .events
                .iter()
                .filter_map(|e| match e {
                    Event::Sound { ev, x: Some(_), y: Some(_), key: Some(key), .. } if key.tag == name!("ak") => {
                        Some(w.names.str(*ev))
                    }
                    _ => None,
                })
                .filter(|event| names.contains(event))
                .collect::<Vec<_>>();
            assert_eq!(events, names);
            hash_of(w)
        };
        let hash = run(&mut w);
        w.clone_from(&before);
        assert_eq!(run(&mut w), hash);
    }
}
