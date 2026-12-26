//! Direction, speed, actor reference lifetime and rollback checks.
use super::*;
use trajectory::{arc, drive, fraction, returning, sample, toward, turn};

#[test]
fn octants_and_limits_are_mirrored_only_once() {
    let limits = [-20., 35.];
    for left in [false, true] {
        let side = if left { -1. } else { 1. };
        let start = [side, 0.];
        let tick = |v, stick| turn(start, v, left, stick, limits, 3600.);
        assert_eq!(tick(start, [0., 0.]), start);
        assert_eq!(tick(start, [side, 0.]), start);
        let up = tick(start, [0., 1.]);
        assert!((up[0] * side - 0.819152).abs() < 1e-5);
        assert!((up[1] - 0.57357645).abs() < 1e-5);
        assert_eq!(tick(up, [0., 1.]), up);
        assert_eq!(tick(start, [0., 0.1]), up);
        assert!((tick(start, [0., -1.])[1] + 0.34202015).abs() < 1e-5);
    }
    assert_eq!(fraction(4., 4., 4.), 1.);
    assert_eq!(fraction(-1., 1., 0.), -1.);
}

#[test]
fn controlled_flight_uses_stick_length_on_snap_and_preserves_a_stationary_shot() {
    let (snap, control) = drive([600., 0.], [0.5, 0.01], Some(300.), 0.);
    assert!(!control);
    assert!((snap[0] - 300.).abs() < 0.001 && (snap[1] - 6.).abs() < 0.001);
    let (turn, control) = drive([600., 0.], [0., -1.], Some(300.), 0.);
    assert!(control && turn[0] > 590. && turn[1] < -50.);
    let (free, control) = drive([600., 0.], [0., -1.], None, 3000.);
    assert!(!control && (free[0] - (600. + 3000. * DELTA_SECONDS)).abs() < 0.001);
    assert_eq!(drive([0., 0.], [1., 0.], Some(300.), 3000.).0, [0., 0.]);
    assert_eq!(trajectory::weighted_axis([0., 1.], [500., 0.], [-90., 90., 1000.]), 0.5);
}

#[test]
fn arc_preserves_speed_and_uses_leave_and_arrive_on_their_own_keys() {
    let keys = [[0., 0., 99., 1.], [2., 1., 0., 99.]];
    assert_eq!(sample(&keys, -1.), 0.);
    assert_eq!(sample(&keys, 1.), 0.75);
    assert_eq!(sample(&keys, 3.), 1.);
    for left in [true, false] {
        let [x, y] = arc([3., 4.], left, 0.5);
        assert_eq!(x < 0., left);
        assert!((x * x + y * y - 25.).abs() < 0.001);
        let v = arc([3., 4.], left, 0.);
        assert_eq!(v[0].to_bits(), 0);
        assert_eq!(v[1], 5.);
    }
}

#[test]
fn offset_target_and_ballistic_return_handle_overlap_zero_gravity_and_flight_time() {
    assert_eq!(toward([1., 2.], [1., 0.], [0., 2.]), [0., 0.]);
    assert_eq!(toward([1., 2.], [1., 0.], [0., 3.]), [0., 1.]);
    assert_eq!(returning([8., 1.], [0., 3.], 10., 0., 0., 5.), [-5., 12.]);
    let v = returning([0., 0.], [2200., 0.], 980., 1., 200., 400.);
    assert!((v[0] - 1000.).abs() < 0.001);
    assert_eq!(v[1], 980.);
    assert_eq!(returning([0., 0.], [0., 0.], 0., 1., 50., 400.), [400., 0.]);
}

#[test]
fn rejects_unknown_fields_unbound_sockets_bad_limits_and_unordered_curves() {
    use serde_json::json;
    let d = crate::package::body("mod.test.steering", Default::default());
    let command = |v| serde_json::from_value::<Steering>(v).unwrap();
    assert!(serde_json::from_value::<Steering>(json!({"kind":"launch","speed":1,"allow_foreign":true})).is_err());
    command(json!({"kind":"aim","start":[1,0],"limits":[-30,50],"speed":200})).check(&d).unwrap();
    for invalid in [
        json!({"kind":"aim","start":[0,0],"limits":[-30,50],"speed":200}),
        json!({"kind":"aim","start":[1,0],"limits":[-30,50],"speed":200,"trace":[30,10,5,50]}),
        json!({"kind":"target","socket":"socket:missing","offset":[0,0]}),
        json!({"kind":"capture","slot":4}),
        json!({"kind":"capture","slot":0,"point":[0,80000]}),
        json!({"kind":"retire","at_age":6,"unless":[]}),
        json!({"kind":"retire","at_age":6,"unless":["Unknown"]}),
        json!({"kind":"launch","socket":"socket:missing","speed":400}),
        json!({"kind":"drive","acceleration":0,"aim":[-45,90,0]}),
        json!({"kind":"arc","keys":[[0,1,0,0],[0,2,0,0]]}),
        json!({"kind":"arc","keys":[]}),
        json!({"kind":"return","lift":1,"gravity":0,"lead":0,"minimum":1,"flight":[1,2]}),
        json!({"kind":"home","offset":[0,0],"magnitude":-1}),
        json!({"kind":"launch","speed":1000000}),
    ] {
        assert!(command(invalid.clone()).check(&d).is_err(), "{invalid}");
    }
    assert!(Steering::Home { offset: [0., 0.], magnitude: Real::INFINITY }.check(&d).is_err());
    assert!(!direction([read(bits(Real::NAN)), 0.]));
}

#[test]
#[ignore = "needs MVS_STORE"]
fn steering_rewinds_and_does_not_retarget_a_recycled_slot() {
    use crate::{
        MatchSetup,
        actors::ProjectileClass,
        package::{Definition, lab_world},
        setup::MatchPlayer,
        snapshot::SnapshotRing,
        state::hash_of,
    };
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &[], "trainingroomsmall").unwrap();
    let id = "mod.test.flight";
    let setup = MatchSetup {
        players: vec![MatchPlayer { character: Some(id.into()), ..Default::default() }; 2],
        ..Default::default()
    };
    let def = Definition::new(id, Default::default()).unwrap();
    let mut w = lab_world(data, 7, &setup, &[def]).unwrap();
    let f = w.players[0];
    let new_shot = |w: &mut World, x| {
        let mut p =
            Projectile::new(crate::names::Name::NONE, ProjectileClass::ScriptedShot, Some(f), w.fighter(f).id, 0);
        p.ext = ProjectileExt::ScriptedShot(Box::new(entities::ScriptedShot::new(f, 0)));
        p.x = x;
        p.bounce = 0.;
        p.hit_on = true;
        w.actors.projectiles.insert(p)
    };
    let p = new_shot(&mut w, 0.);
    let q = new_shot(&mut w, 20.);
    let a = ActorRef::Projectile(p);
    let target = ActorRef::Projectile(q);
    Steering::Capture { slot: 0, point: Some([-2., 6.]) }.apply(&mut w, f, a, Some(target));
    let captured = entities::state(&w, a).unwrap();
    assert_eq!(captured.refs[0], Some(target));
    assert_eq!(captured.words[START_X..=CLOCK], [bits(-2.), bits(6.), bits(-1.)]);
    Steering::Aim { start: [1., 0.], limits: [-45., 45.], speed: 200., trace: None, reset: true }
        .apply(&mut w, f, target, None);
    Steering::Launch { speed: 500., from_target: true, socket: None }.apply(&mut w, f, a, Some(target));
    assert_eq!(w.actors.projectiles.get(p).unwrap().vx.abs(), 500.);
    let keys = vec![[0., 0., 0., 0.], [1., 1., 0., 0.]];
    Steering::Arc { keys: keys.clone(), reset: true }.apply(&mut w, f, a, None);
    let acceleration = |w: &World| projectile::home_accel(w, w.actors.projectiles.get(p).unwrap());
    for (magnitude, to, enabled) in [(1000., None, true), (0., Some(target), false)] {
        Steering::Home { offset: [0., 0.], magnitude }.apply(&mut w, f, a, to);
        let ProjectileExt::ScriptedShot(s) = &w.actors.projectiles.get(p).unwrap().ext else { unreachable!() };
        assert_eq!((s.home_on, s.home_target, s.home_mag), (enabled, None, magnitude));
        assert!(acceleration(&w).is_none());
    }
    Steering::Home { offset: [0., 0.], magnitude: 1000. }.apply(&mut w, f, a, Some(target));
    assert!((acceleration(&w).unwrap().x - 1000.).abs() < 0.001);
    let mut ring = SnapshotRing::new(1, &w);
    ring.save(0, &w);
    let replay = |w: &mut World| {
        Steering::Arc { keys: keys.clone(), reset: false }.apply(w, f, a, None);
        assert!(w.actors.projectiles.get(p).unwrap().vx.abs() > 0.);
        w.actors.projectiles.retain(|i, _| i != q);
        let other = new_shot(w, -20.);
        assert_ne!(other, q);
        assert_eq!(entities::state(w, a).unwrap().refs[0], Some(target));
        assert!(!entities::live(w, target));
        assert!(acceleration(w).is_none());
        Steering::Bounce { speed: [50., 100.], flight: Some([3., 0.6]), disable_hitbox: true }.apply(
            w,
            f,
            a,
            Some(ActorRef::Projectile(other)),
        );
        let v = w.actors.projectiles.get(p).unwrap();
        assert_eq!([v.vx, v.vy, v.grav_scale, v.bounce], [-50., 100., 3., 0.6]);
        assert!(!v.hit_on);
        assert!(matches!(&v.ext,ProjectileExt::ScriptedShot(s) if !s.home_on && s.home_target.is_none()));
        hash_of(w)
    };
    let hash = replay(&mut w);
    assert!(ring.load(0, &mut w));
    assert!(acceleration(&w).is_some());
    assert_eq!(hash, replay(&mut w));
}

#[cfg(feature = "package-parity")]
#[test]
#[ignore = "needs MVS_STORE"]
fn reference_steering_survives_projection_and_socket_validation() {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &["tomandjerry"], "trainingroomsmall").unwrap();
    let d = &data.chars["tomandjerry"];
    let mut labels = std::collections::BTreeSet::new();
    for (name, command) in reference(d) {
        assert!(labels.insert(name));
        let c: Steering = serde_json::from_slice(&serde_json::to_vec(&command).unwrap()).unwrap();
        c.check(d).unwrap();
        match (name, c) {
            ("Home" | "BallHome", Steering::Home { magnitude, .. }) => assert!(magnitude > 0.),
            ("Aim", Steering::Aim { speed, limits, .. }) => {
                assert_eq!([speed, limits[0], limits[1]], [200., -45., 45.])
            }
            _ => {}
        }
    }
}

#[cfg(feature = "package-parity")]
#[test]
#[ignore = "needs MVS_STORE"]
fn all_four_releases_keep_the_imported_montage_activation_times() {
    use crate::package::{Definition, companion_source};
    use mvs_data::fighter::Notify;
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &["tomandjerry"], "trainingroomsmall").unwrap();
    let source = &data.chars["tomandjerry"];
    let (json, samples) = companion_source(source).unwrap();
    let def = Definition::new("mod.test.aim", Default::default()).unwrap().with_simulation(&json, &samples).unwrap();
    let events = |rows: &[Notify], role: &str| {
        rows.iter()
            .filter(|n| {
                n.cls == "AnimNotify_ActivateSpawned_C"
                    && n.p.get("SpawnedActorClass").and_then(mvs_data::Value::as_str) == Some(role)
            })
            .map(|n| (n.t.to_bits(), n.track, n.state))
            .collect::<Vec<_>>()
    };
    for (stem, actor, role) in [
        ("Tom_and_Jerry_SlingShot", "TomAndJerry_SlingShot_Aim_02_C", "@body:12"),
        ("Tom_and_Jerry_NoJerry_SlingShot", "TomAndJerry_NoJerry_SlingShot_Aim_C", "@body:9"),
    ] {
        for suffix in ["_Montage", "_Air_Montage"] {
            let key = format!("{stem}{suffix}");
            let original = events(&source.fighter.montages[&key].notifies, actor);
            assert!(!original.is_empty(), "{key}");
            assert_eq!(events(&def.data().fighter.montages[&key].notifies, role), original, "{key}");
        }
    }
}
