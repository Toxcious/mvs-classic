//! Physical pickup, release and rollback for a scripted body.
use super::*;
use crate::state::hash_of;
use serde_json::json;

fn rules() -> Follow {
    serde_json::from_value(json!({
        "radius": 4, "half_height": 8, "pickup_box": [9, 2],
        "standing_z": 10, "crouching_z": 4, "owner_delay": 3,
        "ally_pickup": true, "ally_after_bounce": true, "settle_frames": 2
    }))
    .unwrap()
}

#[test]
fn rejects_bad_dimensions_delays_and_missing_components() {
    let d = crate::package::body("mod.test.follow", Default::default());
    rules().validate(&d).unwrap();
    for (field, bad) in [
        ("radius", json!(0)),
        ("half_height", json!(3)),
        ("pickup_box", json!([1, -1])),
        ("standing_z", json!(65536)),
        ("crouching_z", json!(-65536)),
        ("owner_delay", json!(36001)),
        ("settle_frames", json!(36001)),
        ("ally_pickup", json!(false)),
        ("equipment", json!(true)),
        ("grant_status", json!(true)),
    ] {
        let mut v = serde_json::to_value(rules()).unwrap();
        v[field] = bad;
        assert!(serde_json::from_value::<Follow>(v).unwrap().validate(&d).is_err(), "{field}");
    }
    let mut v = serde_json::to_value(rules()).unwrap();
    v["creator"] = json!(1);
    assert!(serde_json::from_value::<Follow>(v).is_err());
}

#[test]
fn overlap_is_the_union_of_capsule_and_unscaled_box() {
    let cfg = rules();
    let on = |x, y, size| cfg.overlaps([0., 0.], [x, y], 2., 4., size);
    assert!(on(0., 11., 1.));
    assert!(!on(0., 12., 1.));
    assert!(on(0., 12., 2.));
    assert!(on(10., 0., 1.));
    assert!(!on(11., 0., 2.));
    assert!(!on(10.9, 5.9, 1.));
}

#[test]
fn gates_open_only_on_a_new_overlap() {
    let cfg = rules();
    let owner = FighterId::new(0, 0);
    let ally = FighterId::new(1, 0);
    let mut inside = Vec::new();
    let mut pick = |who, age, bounce, on| contact(&mut inside, who, on) && cfg.gate(who == owner, age, bounce);
    assert!(!pick(owner, 3, true, true));
    assert!(!pick(owner, 4, true, true));
    assert!(!pick(ally, 4, false, true));
    assert!(!pick(ally, 5, true, true));
    assert!(!pick(ally, 6, true, false));
    assert!(pick(ally, 7, true, true));
    assert!(!pick(owner, 7, true, false));
    assert!(pick(owner, 8, true, true));
    assert_eq!(inside, [ally, owner]);
}

#[test]
fn carry_stops_motion_and_release_keeps_creator_and_contact() {
    let owner = FighterId::new(0, 0);
    let ally = FighterId::new(1, 0);
    let mut b = ScriptedBody::new(owner, 4);
    b.vx = 30.;
    b.vy = 20.;
    b.grounded = true;
    b.motion.platform = Some(crate::fighter::PlatformRef::Stage(0));
    b.motion.anchor = [12., 5.];
    b.motion.prev_hit = true;
    b.motion.prev_nx = 0.6;
    b.motion.prev_ny = 0.8;
    b.motion.sliding = true;
    b.motion.speed = Some(3500.);
    let before = b.clone();
    let step = |b: &mut ScriptedBody| {
        carry(b, ally, -1., 6);
        assert_eq!(b.carrier, Some(ally));
        assert_eq!((b.vx, b.vy, b.grounded, b.facing, b.follow_delay), (0., 0., false, -1., 6));
        assert!(b.motion.platform.is_none());
        assert_eq!(b.motion.anchor, [0.; 2]);
        assert!(b.motion.prev_hit && b.motion.sliding);
        assert_eq!((b.motion.prev_nx, b.motion.prev_ny), (0.6, 0.8));
        assert_eq!(b.motion.speed, Some(3500.));
        let hash = hash_of(b);
        assert_eq!(detach(b), Some(ally));
        assert_eq!(detach(b), None);
        assert!(b.motion.prev_hit && b.motion.sliding);
        assert_eq!((b.entity.creator, b.carrier, b.follow_delay), (owner, None, 0));
        assert!(!contact(&mut b.follow_inside, ally, true));
        assert!(contact(&mut b.follow_inside, FighterId::new(1, 1), true));
        assert_ne!(hash, hash_of(b));
        (hash, hash_of(b))
    };
    let expected = step(&mut b);
    b = before;
    assert_eq!(step(&mut b), expected);
}

#[test]
fn retrieval_and_carrier_loss_choose_different_cooldowns() {
    assert!(!returns(false, false, false, false));
    assert!(returns(true, false, false, false));
    assert!(returns(false, true, false, false));
    assert!(!returns(false, true, true, false));
    assert!(returns(false, true, true, true));
}

#[cfg(feature = "package-parity")]
fn team_world(shared: bool) -> World {
    use crate::{
        MatchSetup,
        package::{Definition, companion_guest, companion_source, lab_world},
        setup::{MatchPlayer, TeamStyle},
    };
    const KEY: &str = "mod.test.follow";
    const OTHER: &str = "mod.test.other";
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let mut data = mvs_data::GameData::load(&store, &["tomandjerry"], "trainingroomsmall").unwrap();
    data.buff_defaults = Some(mvs_data::shared(&store, mvs_data::path::BUFF_DEFAULTS).unwrap());
    let (source, samples) = companion_source(&data.chars["tomandjerry"]).unwrap();
    let definition = |key, json: &[u8]| {
        let config = serde_json::from_value(json!({"abi":1,"words":2,"reset":"stock"})).unwrap();
        Definition::new(key, Default::default())
            .unwrap()
            .with_simulation(json, &samples)
            .unwrap()
            .with_script(config, &companion_guest())
            .unwrap()
    };
    let mut isolated: serde_json::Value = serde_json::from_slice(&source).unwrap();
    let follow = isolated["status"]["follow"].as_object_mut().unwrap();
    assert_eq!(follow.remove("shared_grant"), Some(json!(true)));
    let isolated = serde_json::to_vec(&isolated).unwrap();
    let player = |id: &str, team| MatchPlayer { character: Some(id.into()), team: Some(team), ..Default::default() };
    let setup = MatchSetup {
        team_style: TeamStyle::TwoVsTwo,
        players: vec![player(KEY, 0), player(KEY, 0), player(OTHER, 0), player(OTHER, 1)],
        ..Default::default()
    };
    let json = if shared { &source } else { &isolated };
    let defs = [definition(KEY, json), definition(OTHER, &source)];
    lab_world(data, 7, &setup, &defs).unwrap()
}

#[cfg(feature = "package-parity")]
#[test]
#[ignore = "needs MVS_STORE"]
fn pickup_closes_only_the_remaining_contacts_and_rewinds() {
    use crate::package::full::child::Child;
    let mut w = team_world(true);
    let [first, owner, last] = [w.players[0], w.players[1], w.players[2]];
    Child::project("@body:10", 3500.).spawn(&mut w, owner, ActorRef::Fighter(owner), None);
    let a = *w.fighter(owner).items.spawned_actors.last().unwrap();
    let ActorRef::Actor(id) = a else { unreachable!() };
    for f in [first, owner, last] {
        let fighter = w.fighter_mut(f);
        fighter.life.dead = 0.;
        fighter.body.x = 0.;
        fighter.body.y = 100.;
    }
    let y = actor_y(&w, owner);
    let b = entities::body_mut(&mut w, id).unwrap();
    b.entity.age = 31;
    b.x = 0.;
    b.y = y;
    b.follow_inside = vec![last, first];
    let saved = w.clone();
    let run = |w: &mut World| {
        tick(w, a);
        let b = entities::body(w, id).unwrap();
        assert!(b.follow_return && !entities::live(w, a));
        assert_eq!(b.follow_inside, [first, owner]);
        hash_of(b)
    };
    let expected = run(&mut w);
    w.clone_from(&saved);
    assert_eq!(run(&mut w), expected);
}

#[cfg(feature = "package-parity")]
#[test]
#[ignore = "needs MVS_STORE"]
fn simultaneous_followers_share_only_when_the_package_opts_in() {
    use crate::package::full::child::Child;
    let spawn = |w: &mut World, f, role| {
        Child::project(role, 3500.).spawn(w, f, ActorRef::Fighter(f), None);
        *w.fighter(f).items.spawned_actors.last().unwrap()
    };
    for shared in [true, false] {
        let mut w = team_world(shared);
        let (one, two, ally) = (w.players[0], w.players[1], w.players[2]);
        let a = spawn(&mut w, one, "@body:10");
        let b = spawn(&mut w, two, "@body:11");
        assert!(attach(&mut w, a, ally));
        assert!(!attach(&mut w, a, ally));
        let saved = w.clone();
        let accepted = attach(&mut w, b, ally);
        assert_eq!(accepted, shared);
        assert!(status::has_follow(&w, one, ally));
        assert_eq!(status::has_follow(&w, two, ally), shared);
        status::remove_follow(&mut w, two, ally);
        status::remove_follow(&mut w, ally, ally);
        status::release_follow(&mut w, ally, ally);
        assert!(status::has_follow(&w, one, ally));
        if shared {
            let both = w.clone();
            for actor in [a, b] {
                w.clone_from(&both);
                assert!(pickup(&mut w, actor));
                assert!(!status::has_follow(&w, one, ally));
                assert!(!status::has_follow(&w, two, ally));
            }
        } else {
            assert_eq!(hash_of(&w), hash_of(&saved));
            let second = spawn(&mut w, one, "@body:11");
            assert!(!attach(&mut w, second, ally));
            status::remove_follow(&mut w, one, ally);
            assert!(!attach(&mut w, b, ally));
            assert!(release(&mut w, a));
            assert!(attach(&mut w, b, ally));
            assert!(status::has_follow(&w, two, ally));
            w.clone_from(&saved);
            k2_destroy_actor(&mut w, a);
            assert!(!attach(&mut w, b, ally));
        }
    }
}
