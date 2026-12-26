//! New contacts, reflection and the projectile's rollback state.
use super::*;
use crate::{Arena, actors::ProjectileClass, snapshot::SnapshotRing, state::hash_of};

#[cfg(feature = "package-parity")]
mod rally;

fn row() -> Volley {
    serde_json::from_str(
        r#"{
        "bodies":[0,1],"windows":{"racket":"active"},
        "loop_montage":"wait","swing_montage":"strike",
        "spawn_reach":80,"contact_box":[3,4],"capsule":[5,8],
        "swing_z":16,"swing_radius":45,
        "swing":{"damage":2,"base":400,"scaling":5,"direction":[0.75,0.5]},
        "returning":{"kind":"return","lift":800,"gravity":2,"lead":40,"minimum":200},
        "rebound":{"kind":"bounce","speed":[320,600]},
        "max_bounces":4,"reflected_bounces":1,"scale":1.1,
        "carried_scale":1.5,"carried_hit_scale":2,
        "reflected":{"damage":9,"base":1300,"scaling":12,"direction":[1,0.25]},
        "bounce_sound":"pkg_bounce"
    }"#,
    )
    .unwrap()
}

#[test]
fn volley_requires_compatible_motion_contacts_events_and_actor_windows() {
    let cfg = row();
    cfg.check().unwrap();
    let mut d = crate::package::body("mod.test.volley", Default::default());
    assert!(cfg.validate(&d).is_err());
    let mut m: mvs_data::fighter::Montage = serde_json::from_value(serde_json::json!({
        "name":"wait","length":1,"blendIn":0,"blendOut":0,"autoBlendOut":true,"blendOutTriggerTime":-1,
        "rateScale":1,"sections":[],"slots":[],"notifies":[{
            "cls":"AnimNotify_PlayMontageNotifyWindow","t":0,"dur":1,"state":true,"tick":"Queued","track":0,
            "p":{"NotifyName":"active"}
        }]
    }))
    .unwrap();
    let mut rows = mvs_data::fighter::Map::new();
    rows.insert(m.name.clone(), m.clone());
    m.name = "strike".into();
    rows.insert(m.name.clone(), m);
    d.fighter.actor_montages = Some(rows);
    cfg.validate(&d).unwrap();
    for bad in [
        Volley { bodies: vec![0, 0], ..row() },
        Volley { bodies: vec![32], ..row() },
        Volley { capsule: [8., 3.], ..row() },
        Volley { contact_box: [1., Real::NAN], ..row() },
        Volley { reflected: Strike { damage: Real::INFINITY, ..row().reflected }, ..row() },
        Volley { carried_hit_scale: 0., ..row() },
        Volley { rebound: row().returning, ..row() },
        Volley { return_sound: Some("pkg_bad#foreign".into()), ..row() },
        Volley { windows: Windows { racket: "absent".into(), serve: None }, ..row() },
        Volley { swing_montage: "absent".into(), ..row() },
    ] {
        assert!(bad.validate(&d).is_err());
    }
    let mut value = serde_json::to_value(row()).unwrap();
    value["swing"]["extra"] = serde_json::json!(true);
    assert!(serde_json::from_value::<Volley>(value).is_err());
}

#[test]
fn touching_either_side_fires_once_per_entry_and_tracks_generations() {
    let mut state = Rally::default();
    let a = ActorRef::Actor(ActorId::new(1, 0));
    let b = ActorRef::Actor(ActorId::new(1, 1));
    assert!(circle_box([-6., 8.], 5., [3., 4.]));
    assert!(!circle_box([6., -8.1], 5., [3., 4.]));
    assert!(enter(&mut state, a, true));
    assert!(!enter(&mut state, a, true));
    assert!(enter(&mut state, b, true));
    assert!(!enter(&mut state, a, false));
    assert_eq!(state.overlaps, [b]);
    assert!(enter(&mut state, a, true));
}

#[test]
fn only_the_first_miss_redirects_and_reflection_starts_a_separate_budget() {
    let mut state = Rally::default();
    assert_eq!(advance(&mut state, 2, 1), Action::Rebound);
    assert_eq!(advance(&mut state, 2, 1), Action::Continue);
    assert_eq!(advance(&mut state, 2, 1), Action::End);
    state.reflected = true;
    state.bounces = 0;
    assert_eq!(advance(&mut state, 2, 1), Action::Continue);
    assert_eq!(advance(&mut state, 2, 1), Action::End);
    state.bounces = 255;
    assert_eq!(advance(&mut state, 255, 255), Action::End);
}

#[test]
fn carried_return_restores_hit_scale_and_receiver_across_rewind() {
    let cfg = row();
    let f = FighterId::new(1, 0);
    let mut p = Projectile::new(Name::NONE, ProjectileClass::ScriptedShot, Some(f), 1, 0);
    let mut s = ScriptedShot::new(f, 2);
    let receiver = ActorRef::Actor(ActorId::new(3, 2));
    s.volley = Some(Box::new(Rally { receiver: Some(receiver), hit_scale: 1., ..Default::default() }));
    p.ext = ProjectileExt::ScriptedShot(Box::new(s));
    p.scale = 1.;
    p.hit_radius = 10.;
    p.bounce = 0.;
    let mut shots = Arena::default();
    let id = shots.insert(p);
    let mut ring = SnapshotRing::new(1, &shots);
    ring.save(7, &shots);
    let before = hash_of(&shots);
    let upgrade = |p: &mut Projectile| {
        cfg.upgrade(p, true, None);
        assert_eq!((p.scale, p.hit_radius, p.bounce), (1.5, 30., 1.));
        assert_eq!(p.hit.damage, Some(9.));
        assert_eq!(p.hit.hit_each_actor_only_once, Some(true));
        let ProjectileExt::ScriptedShot(s) = &p.ext else { unreachable!() };
        let r = s.volley.as_ref().unwrap();
        assert_eq!((r.receiver, r.hit_scale), (Some(receiver), 2.));
    };
    upgrade(shots.get_mut(id).unwrap());
    let after = hash_of(&shots);
    assert_ne!(before, after);
    assert!(ring.load(7, &mut shots));
    assert_eq!(hash_of(&shots), before);
    upgrade(shots.get_mut(id).unwrap());
    assert_eq!(hash_of(&shots), after);
}

#[cfg(feature = "package-parity")]
#[test]
#[ignore = "needs MVS_STORE"]
fn both_imported_returns_find_their_windows_and_distinct_gravity() {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &["tomandjerry"], "trainingroomsmall").unwrap();
    let d = &data.chars["tomandjerry"];
    let commands = crate::package::full::steering::reference(d);
    let command = |k: &str| commands.iter().find(|(name, _)| *name == k).unwrap().1.clone();
    for (role, expected) in [(2, 3.), (3, 0.)] {
        let c = Volley::project(d, role, command("Return"), command("Bounce"));
        c.validate(d).unwrap();
        let Steering::Return { gravity, .. } = c.returning else { unreachable!() };
        assert_eq!(gravity, expected);
    }
}
