use super::*;
use mvs_store::{KindRecord, Manifest, STORE_FORMAT, Store, write_manifest, writer::PackWriter};
use std::fs;

fn burst() -> SpriteBurst {
    serde_json::from_value(json!({"material":"spark", "count":6, "lifetime":0.5, "size":8,
        "spread":10, "velocity":[0,0,20], "color":[0.5,0.25,1,1]}))
    .unwrap()
}

#[test]
fn closed_recipe_and_finite_limits() {
    let b = burst();
    assert!(b.validate().is_ok());
    let mut unknown = serde_json::to_value(&b).unwrap();
    unknown["modules"] = json!([]);
    assert!(serde_json::from_value::<SpriteBurst>(unknown).is_err());
    for bad in [
        SpriteBurst { count: 65, ..b.clone() },
        SpriteBurst { count: 0, ..b.clone() },
        SpriteBurst { lifetime: f64::INFINITY, ..b.clone() },
        SpriteBurst { size: 0., ..b.clone() },
        SpriteBurst { velocity: [0., f64::NAN, 0.], ..b.clone() },
        SpriteBurst { spread: -1., ..b.clone() },
        SpriteBurst { color: [2.; 4], ..b.clone() },
        SpriteBurst { material: "/Material/Other".into(), ..b },
    ] {
        assert!(bad.validate().is_err());
    }
}

#[test]
fn finite_loops_alone_do_not_guarantee_particle_expiry() {
    let b = burst();
    assert!(finite_lifetime(&b.emitter("fixture")));
    let immortal = SpriteBurst { lifetime: 0., ..b }.emitter("fixture");
    assert_eq!(immortal.loops, 1.);
    assert!(!finite_lifetime(&immortal));
}

#[test]
fn package_travel_is_bounded_before_spawning() {
    use crate::{RandomStream, system::SystemInstance};
    let mut emitter = burst().emitter("fixture");
    emitter.bursts.clear();
    emitter.spu = Some(crate::template::SpawnPerUnit {
        value: emitter.lifetime.clone().unwrap(),
        unit: 1.,
        tol: 0.,
        max_frame: 0.,
        ignore_rate: true,
        process_rate: false,
        process_bursts: false,
        keep: [1.; 3],
    });
    let t = Arc::new(SystemTemplate {
        name: "fixture".into(),
        emitters: vec![Arc::new(emitter)],
        fixed_box: None,
        warmup: 0.,
        warmup_rate: 0.,
        orient_z: false,
    });
    let mut rng = RandomStream::new(1);
    let mut sys = SystemInstance::new(t, [0.; 3], [0.; 3], 1., Default::default(), false, &mut rng);
    assert_eq!(sys.emitters[0].batch_count(&sys.sys, 1024.), 1024.);
    sys.sys.package = true;
    for _ in 0..8 {
        sys.sys.loc[0] += 1e12;
        sys.tick(1. / 60., None, &mut rng);
    }
    assert_eq!(sys.emitters[0].particle_count(), 256);
}

#[test]
fn local_burst_warms_plays_expires_and_releases() {
    let dir = std::env::temp_dir().join(format!("mvs-vfx-burst-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let mut pack = PackWriter::create(&dir.join("test.pack")).unwrap();
    let index = json!({"kind":"index","version":1,"systems":{"spark":{"path":"/Spark.Spark"}},"meshes":{}});
    let system = json!({"kind":"system","version":1,"path":"/Spark.Spark","system":{"emitters":[
        {"name":"sprite","modules":[{"type":"Required","Material":"fixture?ctx=sprite","EmitterLoops":0}]}
    ]}});
    pack.add("/Test/Index.Owners", "application/json", &serde_json::to_vec(&index).unwrap()).unwrap();
    pack.add("/Test/Spark.Spark", "application/json", &serde_json::to_vec(&system).unwrap()).unwrap();
    pack.add("fixture", "application/json", b"{}").unwrap();
    pack.finish().unwrap();
    let record = KindRecord {
        version: 1,
        file: "test.pack".into(),
        entries: 3,
        bytes: 0,
        failed: 0,
        partial: false,
        reads: Default::default(),
    };
    let kinds = ["mesh", "particles", "material"].map(|k| (k.into(), record.clone())).into();
    write_manifest(
        &dir,
        &Manifest { format: STORE_FORMAT, build_id: "test".into(), catalog: None, catalog_version: None, kinds },
    )
    .unwrap();
    let mut p = Player::new(&Store::open(&dir).unwrap(), 1).unwrap();
    let path = format!("/UserModel/mod.test.demo/{}/spark", "ab".repeat(32));
    let alias = "$mod.test.demo/spark";
    particles::tests::registration(&mut p);
    let b = burst();
    assert!(p.register_burst("spark", &b).is_err());
    assert!(p.register_burst(&path, &SpriteBurst { material: "missing".into(), ..b.clone() }).is_err());
    p.register_burst(&path, &b).unwrap();
    // Two previews can share an alias with the match and still show
    // different revisions. No scope can look up another one's template.
    let preview = |digest: &str| {
        let mut worker = Player::new(&Store::open(&dir).unwrap(), 1).unwrap();
        let scoped = format!("/UserModel/mod.test.demo/{}/spark", digest.repeat(32));
        worker.register_burst(&scoped, &b).unwrap();
        (worker.into_preview_systems(), scoped)
    };
    let mut worker = Player::new(&Store::open(&dir).unwrap(), 1).unwrap();
    assert_eq!(worker.emitter_count("spark"), Some(1));
    assert!(!worker.package_one_shot("spark"));
    let imports = worker.into_preview_systems();
    let (a, first) = preview("cd");
    let (c, third) = preview("ef");
    let at = Attachment { loc: [0.; 3], rot: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]], scale: None };
    let id = p.spawn_preview(&imports, "spark", &at, &[]).unwrap();
    assert!(p.system(id).unwrap().sys.package);
    assert!(!p.spawn_package);
    assert!(p.spawn_preview(&a, "spark", &at, &[]).is_none());
    p.kill(id);
    for (scope, expected) in [(&a, first), (&c, third)] {
        let id = p.spawn_preview(scope, alias, &at, &[]).unwrap();
        assert_eq!(p.system(id).unwrap().t.name.as_ref(), expected);
        assert!(p.system(id).unwrap().sys.package);
        assert!(p.spawn_preview(scope, "$mod.test.foreign/spark", &at, &[]).is_none());
        assert!(p.spawn_preview(scope, &path, &at, &[]).is_none());
        p.kill(id);
    }
    p.tick(1. / 60.);
    let second = path.replace("/spark", "/second");
    // A later duplicate cannot poison either name for the corrected retry.
    assert!(p.register_package([], [(&second[..], &b), (&path[..], &b)]).is_err());
    assert_eq!(p.emitter_count(&second), None);
    assert_eq!(p.emitter_count("$mod.test.demo/second"), None);
    p.register_package([], [(&second[..], &b)]).unwrap();
    assert_eq!(p.emitter_count("$mod.test.demo/second"), Some(1));
    assert!(p.register_burst(&path, &b).is_err());
    assert!(p.immortal("spark"));
    assert!(!p.immortal(alias));
    assert!(!p.package_one_shot("spark"));
    assert!(p.package_one_shot(alias));
    assert_eq!(p.emitter_count(&path), Some(1));
    assert_eq!(p.emitter_count(alias), Some(1));
    assert_eq!(p.unported(alias), None);
    let draws = p.warm_with_systems(&[], &[alias, &path]);
    assert_eq!(draws.len(), 1);
    assert_eq!(draws[0].0.as_ref(), "fixture?ctx=sprite");
    let spawn = |p: &mut Player| p.spawn_before_manager(alias, [0.; 3], [0.; 3], [1.; 3], &[]);
    let id = spawn(&mut p).unwrap();
    p.tick(1. / 60.);
    assert_eq!(p.particles(id, 0), 6);
    for particle in p.system(id).unwrap().emitters[0].particles() {
        assert!((10.0..=30.0).contains(&particle.vel[2]));
        assert_eq!(particle.size[0], 8.);
    }
    for _ in 0..60 {
        p.tick(1. / 60.);
    }
    assert!(p.system(id).is_none());
    for _ in 0..MAX_LIVE {
        assert!(spawn(&mut p).is_some());
    }
    assert!(spawn(&mut p).is_none());
    assert!(p.spawn_preview(&a, alias, &at, &[]).is_none());
    assert!(p.spawn_preview(&imports, "spark", &at, &[]).is_none());
    p.clear_bursts();
    assert!(p.live.is_empty());
    assert_eq!(p.emitter_count(alias), None);
    assert!(p.immortal("spark"));
    p.register_burst(&path, &b).unwrap();
    // Both bindings of the same installed looping template can coexist.
    // Only the package's instances compete with its own authored bursts.
    let imported = |p: &mut Player| p.spawn("spark", [0.; 3], [0.; 3], [1.; 3], &[]);
    let stock = imported(&mut p).unwrap();
    p.spawn_package = true;
    for _ in 0..MAX_LIVE {
        assert!(imported(&mut p).is_some());
    }
    assert!(imported(&mut p).is_none());
    p.spawn_package = false;
    assert!(spawn(&mut p).is_none());
    let second = imported(&mut p).unwrap();
    p.clear_bursts();
    assert!(p.alive(stock) && p.alive(second));
    assert_eq!(p.live_packages, 0);
    p.spawn_package = true;
    assert!(imported(&mut p).is_some());
    p.clear();
    assert_eq!(p.live_packages, 0);
    drop(p);
    fs::remove_dir_all(&dir).unwrap();
}
