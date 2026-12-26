//! Validate authored bindings before a match and exercise teardown across a Lab reset.
use super::PackageEffects;
use serde_json::json;

#[cfg(feature = "package-parity")]
#[test]
#[ignore = "needs MVS_STORE"]
fn reflected_actors_keep_the_creators_cues_separate_from_pawn_montages() {
    use super::{Effects, Systems};
    use mvs_sim::{
        Event, MatchSetup,
        actors::{
            ActorRef, Projectile, ProjectileClass, ProjectileExt,
            actor_montage::{actor_notify_data, mesh_tick, montage_play},
            scripted::ScriptedShot,
        },
        fighter::match_side::notify_props,
        package::{Definition, companion_guest, lab_world, reference_source},
        setup::MatchPlayer,
    };
    const MOVE: &str = "Shaggy_Heavy_D_Montage";
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
    let (json, samples) = reference_source(&data.chars["shaggy"]);
    let mut source: serde_json::Value = serde_json::from_slice(&json).unwrap();
    source["objects"]["bodies"]["@shot:0"] = json!({
        "settings":{"HitBoxDamage":{"Damage":2},"HitBoxOn?":false,"EnableProjectileMovement":true,
            "CanBeReflected":true,"MaxLifetime":1},
        "components":{
            "Capsule":{"BodyInstance":{"CollisionProfileName":"ProjectileNavPlatform"}},
            "ProjectileMovement":{"ProjectileGravityScale":1},
            "HitBox":{"AttachParent":"Capsule","ComponentTags":["HitBox"],"SphereRadius":12},
            "HitBox2D":{"AttachParent":"Capsule","ComponentTags":["HitBox2D"],"CapsuleRadius":12},
            "HurtBox":{"AttachParent":"Capsule"},
            "Comp_Actor_Destructible":{"IsProjectile":true}
        }
    });
    source["decisions"] = json!({
        "events": [{"role":0, "kind":3, "choices":[[{"do":"word", "index":0, "value":1}]]}]
    });
    let guest = companion_guest();
    let keys = ["mod.test.first", "mod.test.second"];
    let defs = keys.map(|key| {
        let mut m = source["timeline"]["montages"][MOVE].clone();
        m["blendIn"] = json!(0);
        m["notifies"] = json!([
            {"cls":"Ak_OneShot_C","t":0.001,"dur":0,"state":false,"tick":"Queued","track":0,
             "p":{"AkEvent":"pkg_pop","Follow":true}},
            {"cls":"AnimNotify_PlayVFX_C","t":0.002,"dur":0.1,"state":true,"tick":"Queued","track":1,
             "p":{"ParticleTeam0":format!("PS_{}",key.rsplit('.').next().unwrap())}}
        ]);
        source["timeline"]["actor_montages"][MOVE] = m;
        Definition::new(key, Default::default())
            .unwrap()
            .with_simulation(&serde_json::to_vec(&source).unwrap(), &samples)
            .unwrap()
            .with_script(serde_json::from_value(json!({"abi":1,"words":2,"reset":"stock"})).unwrap(), &guest)
            .unwrap()
    });
    let players = keys.map(|key| MatchPlayer { character: Some(key.into()), ..Default::default() }).into();
    let mut w = lab_world(data, 7, &MatchSetup { players, ..Default::default() }, &defs).unwrap();
    let montage = w.lit(MOVE);
    for (i, key) in keys.into_iter().enumerate() {
        let (creator, owner) = (w.players[i], w.players[1 - i]);
        // Reflect changes the instigator. The emitter id stays with the original fighter.
        let emitter = w.fighter(creator).id;
        let cls = w.lit(&format!("@shot:0#{key}"));
        let mut shot = Projectile::new(cls, ProjectileClass::ScriptedShot, Some(owner), emitter, 1);
        shot.ext = ProjectileExt::ScriptedShot(Box::new(ScriptedShot::new(creator, 0)));
        shot.seq = 20 + emitter;
        let actor = ActorRef::Projectile(w.actors.projectiles.insert(shot));
        w.events.clear();
        assert!(montage_play(&mut w, actor, montage, 1., 0., false));
        mesh_tick(&mut w, actor);
        assert!(w.events.iter().any(|e| matches!(e, Event::Sound { fighter, ev, key:Some(k), .. }
            if *fighter == emitter && k.n == 20 + emitter && w.names.str(*ev) == "pkg_pop")));
        let cue = w.events.iter().find(|e| matches!(e, Event::ActorVfx { on: true, .. })).unwrap();
        let Event::ActorVfx { fighter, n, .. } = *cue else { unreachable!() };
        assert_eq!(fighter, emitter);
        let note = actor_notify_data(&w, &w.data, actor, n);
        assert_eq!(note.p["ParticleTeam0"].as_str(), Some(["PS_first", "PS_second"][i]));
        assert_eq!(notify_props(&w, creator, n), &w.char_data(creator).fighter.montages[MOVE].notifies[1].p);
        assert_ne!(notify_props(&w, creator, n), &note.p);
        let mut effects = Effects::default();
        effects.rage.insert(keys[1 - i].into(), Default::default());
        assert!(!effects.requested(&w, cue));
        effects.rage.insert(key.into(), Default::default());
        assert!(effects.requested(&w, cue));
        let stale = Event::ActorVfx { fighter, actor: -1, n, on: true, x: 0., y: 0. };
        assert!(!effects.requested(&w, &stale));
        let mut invalid = w.char_data(creator).clone();
        let table = invalid.fighter.actor_montages.as_mut().unwrap();
        table[MOVE].notifies[1]
            .p
            .insert("ParticleTeam0".into(), mvs_data::Value::Str(format!("${}/spark", keys[1 - i])));
        let error = Systems::new(&PackageEffects::default(), &invalid).err().unwrap();
        assert!(error.contains("foreign burst"), "{error}");
    }
}

#[test]
fn burst_bindings_are_local() {
    let mut value = json!({
        "bursts": {"spark": {"material":"PS_Test", "count":2, "lifetime":0.1, "size":8., "velocity":[0.,0.,80.]}},
        "activation": {"template":"$spark", "scale":1.}
    });
    let parse = |v| serde_json::from_value::<PackageEffects>(v).unwrap();
    parse(value.clone()).validate().unwrap();
    value["activation"]["template"] = json!("$mod.test.other/spark");
    assert!(parse(value).validate().unwrap_err().contains("unknown burst"));
}

#[test]
fn authored_attachments_are_bounded_and_only_name_local_templates() {
    let trail = json!({"template": "PS_Test", "effect": {"rotation": [0., 90., 0.]}});
    let socket = json!({"template": "PS_Test", "socket": "R_Hand"});
    let mut effects: PackageEffects = serde_json::from_value(json!({
        "throw": trail,
        "on_hit": {"applied": [socket]}
    }))
    .unwrap();
    effects.validate().unwrap();
    assert_eq!(effects.throw.as_ref().unwrap().effect.scale, [1.; 3]);
    effects.throw.as_mut().unwrap().effect.scale[1] = f64::INFINITY;
    assert!(effects.validate().unwrap_err().contains("throw.effect.scale"));
    for (row, field) in [
        (json!({"pickup": {"template": "../test", "parent": {}, "offset": [0,0,0]}}), "pickup.template"),
        (json!({"burst": {"template": "PS_Test", "effect": {"location": [1e30,0,0]}}}), "burst.effect.location"),
        (json!({"wave": {"stages": ["A", "B", "C", ""]}}), "wave.stages[3]"),
        (json!({"activation": {"template": "PS_Test", "scale": 0}}), "activation.scale"),
        (json!({"on_hit": {"removed": vec![socket; 9]}}), "on_hit.removed"),
    ] {
        let invalid: PackageEffects = serde_json::from_value(row).unwrap();
        assert!(invalid.validate().unwrap_err().contains(field));
    }
    assert!(serde_json::from_value::<PackageEffects>(json!({"class":"Other"})).is_err());
}

#[cfg(feature = "package-parity")]
#[test]
#[ignore = "needs MVS_STORE"]
fn package_projectile_attachments_follow_death_and_snapshot_restore() {
    use super::Fx;
    use mvs_sim::{
        MatchSetup,
        actors::{ProjectileClass, projectile::Projectile},
        package::{Definition, lab_world, reference_source},
        setup::MatchPlayer,
        snapshot::SnapshotRing,
    };
    const KEY: &str = "mod.test.cascade";
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
    let effects = PackageEffects::project(&data.chars["shaggy"]);
    let (json, samples) = reference_source(&data.chars["shaggy"]);
    let def = Definition::new(KEY, Default::default()).unwrap().with_simulation(&json, &samples).unwrap();
    let setup = MatchSetup {
        players: [0, 1]
            .map(|team| MatchPlayer { character: Some(KEY.into()), team: Some(team), ..Default::default() })
            .to_vec(),
        ..Default::default()
    };
    let mut w = lab_world(data, 7, &setup, &[def]).unwrap();
    let mut fx = Fx::new(&store, 7).unwrap();
    let mut bad = effects.clone();
    bad.throw.as_mut().unwrap().template = "PS_MissingTestTemplate".into();
    assert!(fx.set_package_effects(&w, KEY, &bad).is_err());
    assert!(fx.packages.actors.is_empty());
    fx.set_package_effects(&w, KEY, &effects).unwrap();
    let f = w.players[0];
    let cls = w.lit("@throw#mod.test.cascade");
    let mut shot = Projectile::new(cls, ProjectileClass::HealingThrow, Some(f), w.fighter(f).id, 0);
    shot.seq = 42;
    let id = w.actors.projectiles.insert(shot);
    let mut ring = SnapshotRing::new(1, &w);
    ring.save(0, &w);
    for _ in 0..2 {
        fx.step(&w, &[], &[]).unwrap();
        let trail = fx.projectiles[&42].h.unwrap();
        assert!(fx.player.alive(trail));
        fx.step(&w, &[], &[]).unwrap();
        assert_eq!(fx.projectiles[&42].h, Some(trail));
        w.actors.projectiles.get_mut(id).unwrap().dead = true;
        fx.step(&w, &[], &[]).unwrap();
        assert!(!fx.player.alive(trail));
        assert!(!fx.projectiles.contains_key(&42));
        assert!(ring.load(0, &mut w));
        fx.clear();
    }
}
