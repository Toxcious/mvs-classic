//! Response validation and dispatch at the boundary with the actor arenas.
use super::{Op, Pending, Rules, entities, run};
use crate::package::full::objects::{self, Objects};
use mvs_data::CharData;
use serde_json::{Value as Json, json};

const ID: &str = "mod.test.responses";

#[test]
fn autonomous_shots_need_rules_but_no_guest() {
    let mut d = crate::package::body(ID, Default::default());
    declare(&mut d);
    assert!(super::check(&d, false).unwrap_err().contains("require decisions"));
    Rules::default().install(&mut d).unwrap();
    super::check(&d, false).unwrap();
}

#[test]
fn latest_round_trips_the_highest_role_and_low_bits_without_aliasing() {
    let mut d = crate::package::body(ID, Default::default());
    declare(&mut d);
    let actors = d.fighter.actors.as_mut().unwrap();
    let base = actors["@body:0"].clone();
    actors.insert("@body:52".into(), base);
    let example = |mask: u64| {
        serde_json::from_value::<Rules>(json!({"events":[{"kind":10,"choices":[[
            {"do":"spawn","child":{"role":"@shot:1","aim":"target"},"target":{"latest":mask}}
        ]]}]}))
        .unwrap()
    };
    let mask = (1_u64 << 52) | 3;
    example(mask).install(&mut d).unwrap();
    assert!(super::check(&d, false).unwrap_err().contains("on_actor"));
    super::check(&d, true).unwrap();
    let rules = super::decode(&d.fighter.pawn[super::KEY]).unwrap();
    assert!(matches!(rules.events[0].choices[0][0], Op::Spawn { target: super::Target::Latest(n), .. } if n == mask));
    assert!(example(1_u64 << 53).install(&mut d).is_err());
    assert!(example((1_u64 << 52) | 4).install(&mut d).is_err());
}

fn declare(d: &mut CharData) {
    let rows = json!({"bodies":{
        "@body:0":{"settings":{},"components":{}},
        "@shot:1":{
            "settings":{"HitBoxDamage":{"Damage":1},"HitBoxOn?":false,"EnableProjectileMovement":true,
                        "MaxLifetime":1,"NumberOfActorsAllowed":1},
            "components":{
                "Capsule":{"BodyInstance":{"CollisionProfileName":"ProjectileNavPlatform"}},
                "ProjectileMovement":{},
                "HitBox":{"AttachParent":"Capsule","ComponentTags":["HitBox"],"SphereRadius":10},
                "HitBox2D":{"AttachParent":"Capsule","ComponentTags":["HitBox2D"],"CapsuleRadius":10},
                "HurtBox":{"AttachParent":"Capsule"},
                "Comp_Actor_Destructible":{"IsProjectile":true}
            }
        }
    }});
    serde_json::from_value::<Objects>(rows).unwrap().install(d).unwrap();
}

fn install(source: Json) -> Result<(), String> {
    let mut d = crate::package::body(ID, Default::default());
    declare(&mut d);
    serde_json::from_value::<Rules>(source).unwrap().install(&mut d)
}

fn listener(role: u8, op: Json) -> Json {
    json!({"events":[{"kind":entities::STEP,"role":role,"choices":[[op]]}]})
}

fn at(mut rules: Json, kind: i32) -> Json {
    rules["events"][0]["kind"] = json!(kind);
    rules
}

fn moving(mut rules: Json) -> Json {
    rules["body_motion"] = json!({"0":{
        "radius":10, "half_height":20, "gravity_scale":1, "bounciness":0.5, "friction":0.5
    }});
    rules
}

fn ending(rules: Json) -> Json {
    at(rules, entities::END)
}

fn then_write(mut rules: Json) -> Json {
    rules["events"][0]["choices"][0].as_array_mut().unwrap().push(json!({"do":"word","index":1,"value":2}));
    rules
}

#[test]
fn listeners_require_an_event_source_for_their_role() {
    let rule = |role, kind| at(listener(role, json!({"do":"word","index":0,"value":2})), kind);
    for role in [0, 1] {
        for kind in [entities::REFLECT, 10, 11, 12, 13, 14, 15, 16, 17] {
            assert!(install(rule(role, kind)).is_err(), "role {role} kind {kind}");
        }
    }
    let mut d = crate::package::body(ID, Default::default());
    declare(&mut d);
    let shot = d.fighter.actors.as_mut().unwrap().get_mut("@shot:1").unwrap();
    shot.p.insert("CanBeReflected".into(), mvs_data::Value::Bool(true));
    serde_json::from_value::<Rules>(rule(1, entities::REFLECT)).unwrap().install(&mut d).unwrap();
    for kind in [15, 16, 17] {
        let mut rules = rule(0, kind);
        rules["hazard"] = json!({"0":{
            "trigger_radius":2,"hit_radius":3,"hurt_radius":1,"arm_delay":0,"trigger_delay":0,
            "timeout":2,"hit_duration":0.1,"destroy_delay":0.2,"hit":{"Damage":1}
        }});
        install(rules).unwrap();
    }
    let mut bounce = moving(rule(0, entities::BOUNCE));
    assert!(install(bounce.clone()).is_err());
    bounce["strike"] = json!({"0":{"radius":1,"enabled":true,"hit":{"Damage":1},"sustain_bounces":1}});
    install(bounce).unwrap();
    install(rule(1, entities::BOUNCE)).unwrap();
}

#[test]
fn contacts_can_supply_a_target_but_steps_and_markers_cannot() {
    let mut attach = listener(0, json!({"do":"attach"}));
    attach["follow"] = json!({"0":{"radius":3,"half_height":5,"standing_z":2,"crouching_z":1}});
    for rules in [
        attach,
        listener(1, json!({"do":"remember","slot":0})),
        listener(1, json!({"do":"flight","flight":{"kind":"block"}})),
        listener(1, json!({"do":"spawn","child":{"role":"@shot:1","aim":"target"}})),
    ] {
        for kind in [entities::BEGIN, entities::STEP, entities::ACTIVATE, entities::BOUNCE] {
            assert!(install(at(rules.clone(), kind)).is_err(), "{kind} {rules}");
        }
        install(at(rules, entities::HIT)).unwrap();
    }
    let marker = |target: Json| {
        json!({"events":[{"kind":10,"choices":[[
            {"do":"spawn","child":{"role":"@shot:1","aim":"target"},"target":target}
        ]]}]})
    };
    assert!(install(marker(json!("event"))).is_err());
    assert!(install(marker(json!({"saved":0}))).is_err());
    install(marker(json!("owner"))).unwrap();
    install(marker(json!({"latest":1}))).unwrap();
    install(json!({"events":[{"kind":11,"choices":[[
        {"do":"spawn","child":{"role":"@body:0"}}
    ]]}]}))
    .unwrap();
}

#[test]
fn steering_uses_a_target_or_an_explicit_fallback() {
    let steer = |command: Json, target: Json| listener(1, json!({"do":"steer","steering":command,"target":target}));
    for command in [
        json!({"kind":"return","lift":1,"gravity":1,"lead":1,"minimum":1}),
        json!({"kind":"bounce","speed":[100,200]}),
        json!({"kind":"home","offset":[0,0],"magnitude":50}),
        json!({"kind":"target","offset":[0,0],"speed":10}),
        json!({"kind":"capture","slot":0}),
    ] {
        assert!(install(steer(command.clone(), json!("event"))).is_err());
        install(steer(command.clone(), json!("owner"))).unwrap();
        install(at(steer(command, json!("event")), entities::HIT)).unwrap();
    }
    for command in [
        json!({"kind":"target","offset":[0,0],"speed":10,"ahead":20}),
        json!({"kind":"home","offset":[0,0],"magnitude":0}),
        json!({"kind":"capture","slot":0,"point":[0,10]}),
    ] {
        install(steer(command, json!("event"))).unwrap();
    }
    let launch = json!({"kind":"launch","speed":1,"from_target":true});
    assert!(install(steer(launch.clone(), json!("owner"))).is_err());
    assert!(install(steer(launch.clone(), json!("event"))).is_err());
    install(steer(launch, json!({"latest":1}))).unwrap();
}

#[test]
fn a_spent_shot_needs_an_arming_choice_even_if_begin_is_declared_last() {
    let pop = json!({"do":"spent","shot":{"kind":"pop","gravity":4,"velocity":[30,40],"seconds":1}});
    let mut rules = at(listener(1, pop), entities::HIT);
    assert!(install(rules.clone()).is_err());
    rules["events"].as_array_mut().unwrap().push(json!({
        "kind":entities::BEGIN,"role":1,"choices":[[{"do":"spent","shot":{"kind":"arm","slope":1}}]]
    }));
    install(rules).unwrap();
}

#[cfg(feature = "package-parity")]
#[test]
#[ignore = "needs MVS_STORE"]
fn projected_rules_only_allow_volley_responses_with_a_begin_choice() {
    use crate::package::{Definition, companion_source};
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &["tomandjerry"], "trainingroomsmall").unwrap();
    let (source, samples) = companion_source(&data.chars["tomandjerry"]).unwrap();
    let load = |bytes: &[u8]| Definition::new(ID, Default::default()).unwrap().with_simulation(bytes, &samples);
    load(&source).unwrap();
    let mut source: Json = serde_json::from_slice(&source).unwrap();
    let events = source["decisions"]["events"].as_array_mut().unwrap();
    let begin = events.iter_mut().find(|e| e["role"] == 2 && e["kind"] == entities::BEGIN).unwrap();
    begin["choices"] = json!([]);
    let why = load(&serde_json::to_vec(&source).unwrap()).unwrap_err();
    assert!(why.contains("decisions.events["), "{why}");
}

#[test]
fn decisions_require_local_roles_and_compatible_shot_references() {
    let destroy = json!({"do":"destroy"});
    install(listener(0, destroy.clone())).unwrap();
    install(listener(1, destroy.clone())).unwrap();
    assert!(install(listener(2, destroy)).is_err());
    let spawn = |role: &str| listener(0, json!({"do":"spawn","child":{"role":role}}));
    install(spawn("@shot:1")).unwrap();
    for role in ["@shot:0", "@shot:2", "@shot:1#mod.test.peer", "@body:1", "Native_C"] {
        assert!(install(spawn(role)).is_err(), "{role}");
    }

    let fan = |source: &str, child: &str| {
        let mut rules = listener(1, json!({"do":"fan"}));
        rules["spread"] = json!({(source):{"child":child,"launches":[{"degrees":10,"rise":0}]}});
        rules
    };
    install(fan("@shot:1", "@shot:1")).unwrap();
    for child in ["@body:0", "@shot:2", "@shot:1#mod.test.peer"] {
        assert!(install(fan("@shot:1", child)).is_err(), "{child}");
    }
    assert!(install(fan("@body:0", "@shot:1")).is_err());
    assert!(install(listener(1, json!({"do":"blast","index":0}))).is_err());
}

#[test]
fn launching_a_body_needs_motion_on_the_child_role() {
    let launch = |speed, max_speed| {
        listener(1, json!({"do":"spawn","child":{"role":"@body:0","speed":speed,"max_speed":max_speed}}))
    };
    install(launch(0, 0)).unwrap();
    for rules in [launch(10, 10), launch(0, 10)] {
        assert!(install(rules.clone()).is_err());
        install(moving(rules)).unwrap();
    }
}

#[test]
fn flight_controllers_need_a_live_shot_even_if_the_body_can_move() {
    for steering in [
        json!({"kind":"drive","acceleration":1}),
        json!({"kind":"arc","keys":[[0,0,0,0],[1,1,0,0]]}),
        json!({"kind":"return","lift":1,"gravity":1,"lead":1,"minimum":1}),
        json!({"kind":"bounce","speed":[100,200]}),
        json!({"kind":"home","offset":[0,0],"magnitude":50}),
    ] {
        let op = json!({"do":"steer","steering":steering,"target":"owner"});
        install(listener(1, op.clone())).unwrap();
        assert!(install(ending(listener(1, op.clone()))).is_err());
        assert!(install(moving(listener(0, op))).is_err(), "{steering}");
    }
    let flight = json!({"do":"flight","flight":{"kind":"tick"}});
    install(listener(1, flight.clone())).unwrap();
    assert!(install(ending(listener(1, flight.clone()))).is_err());
    assert!(install(moving(listener(0, flight))).is_err());
}

#[test]
fn a_stationary_body_can_aim_but_needs_motion_to_launch() {
    for steering in [
        json!({"kind":"aim","start":[1,0],"limits":[-60,60],"speed":10}),
        json!({"kind":"target","offset":[0,0],"ahead":10}),
    ] {
        let rules = listener(0, json!({"do":"steer","steering":steering}));
        install(rules.clone()).unwrap();
        assert!(install(ending(rules)).is_err());
    }
    for steering in
        [json!({"kind":"launch","speed":100}), json!({"kind":"target","offset":[0,0],"speed":100,"ahead":10})]
    {
        let op = json!({"do":"steer","steering":steering});
        install(listener(1, op.clone())).unwrap();
        let body = listener(0, op);
        assert!(install(body.clone()).is_err());
        install(moving(body)).unwrap();
    }
    for op in [json!({"do":"launch","velocity":[1,1]}), json!({"do":"speed_limit","speed":1})] {
        let rules = moving(listener(0, op));
        install(rules.clone()).unwrap();
        assert!(install(ending(rules)).is_err());
    }
}

#[test]
fn removal_must_be_last_and_end_can_spawn_from_the_final_transform() {
    let mut pickup = listener(0, json!({"do":"pickup"}));
    pickup["follow"] = json!({"0":{"radius":3,"half_height":5,"standing_z":2,"crouching_z":1}});
    for rules in [
        listener(0, json!({"do":"destroy"})),
        listener(1, json!({"do":"flight","flight":{"kind":"stop_and_destroy"}})),
        pickup,
    ] {
        install(rules.clone()).unwrap();
        assert!(install(then_write(rules.clone())).is_err());
        assert!(install(ending(rules)).is_err());
    }
    install(ending(listener(1, json!({"do":"spawn","child":{"role":"@body:0"}})))).unwrap();
}

#[test]
#[ignore = "needs MVS_STORE"]
fn steering_a_body_respects_its_carrier_and_starts_a_fresh_flight() {
    use crate::{
        MatchSetup,
        actors::ActorRef,
        package::{Definition, lab_world},
        setup::MatchPlayer,
    };
    use std::sync::Arc;
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &[], "trainingroomsmall").unwrap();
    let mut def = Definition::new(ID, Default::default()).unwrap();
    let d = Arc::make_mut(&mut def.0);
    declare(d);
    objects::scope(d).unwrap();
    let players = vec![MatchPlayer { character: Some(ID.into()), ..Default::default() }; 2];
    let mut w = lab_world(data, 7, &MatchSetup { players, ..Default::default() }, &[def]).unwrap();
    let (owner, peer) = (w.players[0], w.players[1]);
    let spawn = serde_json::from_value(json!({"do":"spawn","child":{"role":"@body:0"}})).unwrap();
    let marker = Pending { actor: ActorRef::Fighter(owner), kind: 10, target: None, cue: None };
    run(&mut w, owner, &marker, &spawn);
    let a = w.fighter(owner).items.spawned_actors[0];
    let ActorRef::Actor(id) = a else { unreachable!() };
    let ev = Pending { actor: a, kind: entities::STEP, target: None, cue: None };
    let steer = |command: Json| serde_json::from_value(json!({"do":"steer","steering":command})).unwrap();
    let aim = steer(json!({"kind":"aim","start":[0,1],"limits":[-90,90],"speed":1,"reset":true}));
    let fire = steer(json!({"kind":"launch","speed":100}));
    run(&mut w, owner, &ev, &aim);
    let body = entities::body_mut(&mut w, id).unwrap();
    body.bounces = 3;
    body.grounded = true;
    body.motion.speed = Some(120.);
    body.motion.sliding = true;
    body.carrier = Some(peer);
    run(&mut w, owner, &ev, &fire);
    assert_eq!(entities::body(&w, id).unwrap().vy, 0.);
    let body = entities::body_mut(&mut w, id).unwrap();
    body.carrier = None;
    body.tethered = true;
    run(&mut w, owner, &ev, &fire);
    assert_eq!(entities::body(&w, id).unwrap().vy, 0.);
    entities::body_mut(&mut w, id).unwrap().tethered = false;
    run(&mut w, owner, &ev, &fire);
    let body = entities::body(&w, id).unwrap();
    assert_eq!([body.vx, body.vy], [0., 100.]);
    assert_eq!(body.bounces, 0);
    assert!(!body.grounded && !body.motion.sliding);
    assert_eq!(body.motion.speed, Some(120.));
}

#[test]
#[ignore = "needs MVS_STORE"]
fn destroy_response_targets_the_world_body_and_survives_rewind() {
    use crate::{
        MatchSetup,
        actors::ActorRef,
        package::{Definition, lab_world},
        setup::MatchPlayer,
        state::hash_of,
    };
    use std::sync::Arc;
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &[], "trainingroomsmall").unwrap();
    let mut def = Definition::new(ID, Default::default()).unwrap();
    let d = Arc::make_mut(&mut def.0);
    declare(d);
    objects::scope(d).unwrap();
    let players = vec![MatchPlayer { character: Some(ID.into()), ..Default::default() }; 2];
    let mut w = lab_world(data, 7, &MatchSetup { players, ..Default::default() }, &[def]).unwrap();
    let (owner, peer) = (w.players[0], w.players[1]);
    let spawn: Op = serde_json::from_value(json!({"do":"spawn","child":{"role":"@body:0"}})).unwrap();
    for f in [owner, peer] {
        run(&mut w, f, &Pending { actor: ActorRef::Fighter(f), kind: 10, target: None, cue: None }, &spawn);
    }
    let body = w.fighter(owner).items.spawned_actors[0];
    let other = w.fighter(peer).items.spawned_actors[0];
    assert!(matches!(body, ActorRef::Actor(_)));
    assert_ne!(body, other);
    let before = w.clone();
    let ev = Pending { actor: body, kind: entities::STEP, target: None, cue: None };
    let check = |w: &mut crate::World| {
        assert!(entities::live(w, body));
        run(w, owner, &ev, &Op::Destroy);
        assert!(!entities::live(w, body));
        assert!(entities::live(w, other));
        hash_of(w)
    };
    let after = check(&mut w);
    w.clone_from(&before);
    assert_eq!(check(&mut w), after);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn synchronous_end_spawns_stop_at_the_depth_limit_even_with_a_free_slot() {
    use crate::{
        MatchSetup,
        actors::ActorRef,
        chars::CharState,
        package::{Definition, lab_world, script},
        setup::MatchPlayer,
        state::hash_of,
    };
    use std::sync::Arc;
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &[], "trainingroomsmall").unwrap();
    let mut def = Definition::new(ID, Default::default()).unwrap();
    let d = Arc::make_mut(&mut def.0);
    declare(d);
    let spawn = json!({"do":"spawn","child":{"role":"@shot:1"}});
    let rules: Rules = serde_json::from_value(json!({"events":[
        {"role":1,"kind":entities::END,"choices":[[spawn.clone()]]}
    ]}))
    .unwrap();
    rules.install(d).unwrap();
    objects::scope(d).unwrap();
    // The guest tries one further replacement than the engine permits.
    // Bound the attempt even if the engine's depth check regresses.
    let guest = wat::parse_str(
        r#"(module
        (import "mvs_v1" "read_i32" (func $read (param i32) (result i32)))
        (import "mvs_v1" "write_i32" (func $write (param i32 i32)))
        (import "mvs_v1" "act" (func $act (param i32)))
        (memory (export "memory") 1 1)
        (func (export "before_control"))
        (func (export "hit_given") (param f32))
        (func (export "on_actor") (param i32 i32 i32 i32)
            i32.const 0 call $read i32.const 4 i32.ge_u if return end
            i32.const 0 i32.const 0 call $read i32.const 1 i32.add call $write
            i32.const 0 call $act))"#,
    )
    .unwrap();
    let config = serde_json::from_value(json!({"abi":1,"words":1,"reset":"stock"})).unwrap();
    let def = def.with_script(config, &guest).unwrap();
    let players = vec![MatchPlayer { character: Some(ID.into()), ..Default::default() }; 2];
    let mut w = lab_world(data, 7, &MatchSetup { players, ..Default::default() }, &[def]).unwrap();
    let f = w.players[0];
    // This small synthetic package omits the fighter's animation layers.
    let decisions = super::initial(w.char_data(f));
    let CharState::Package(values) = &mut w.fighter_mut(f).cs else { panic!("guest missing") };
    values.decisions = decisions;
    let spawn = serde_json::from_value::<Op>(spawn).unwrap();
    let ev = Pending { actor: ActorRef::Fighter(f), kind: 10, target: None, cue: None };
    run(&mut w, f, &ev, &spawn);
    let cls = w.lit("@shot:1#mod.test.responses");
    let before = w.clone();
    let check = |w: &mut crate::World| {
        assert_eq!(script::word(w, f, 0), 0);
        run(w, f, &ev, &spawn);
        // The second shot evicts the first. Each synchronous END spawns
        // a replacement that evicts its predecessor, always with one live shot.
        assert_eq!(script::word(w, f, 0), 3);
        let shots = w.actors.projectiles.iter().filter(|(_, p)| p.cls == cls);
        assert_eq!(shots.filter(|(_, p)| !p.dead).count(), 1);
        let cx = super::context(w, f).unwrap();
        assert_eq!(cx.depth, 0);
        assert!(cx.pending.is_empty());
        hash_of(w)
    };
    let after = check(&mut w);
    w.clone_from(&before);
    assert_eq!(check(&mut w), after);
}
