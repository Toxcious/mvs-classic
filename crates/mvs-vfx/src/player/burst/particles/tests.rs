//! Closed author schema, emitter limits and match-local registration.
use super::*;

fn emitter() -> Value {
    json!({"material":"spark", "duration":0.2,"batches":[{"at":0,"count":3}],
        "lifetime":{"values":[0.05,0.2],"mode":"uniform"},
        "size":{"values":[1,2,3]}, "color":{"values":[1,1,1]}, "alpha":{"values":[1]},
        "alpha_scale":{"hz":1,"values":[1,0]}, "parameters":[{"curve":{"values":[0.5]},"team":true}]})
}

fn parse(e: Value) -> Result<PackageParticles, String> {
    let v: PackageParticles = serde_json::from_value(json!({"emitters":[e]})).map_err(|why| why.to_string())?;
    v.validate()?;
    Ok(v)
}

fn tick_fixture(row: Value) -> (crate::system::SystemInstance, crate::RandomStream) {
    let e = parse(row).unwrap().emitters.remove(0);
    let mesh = e.mesh.as_ref().map(|_| (Arc::<str>::from("fixture"), [1.; 3]));
    let mut template = EmitterTemplate::new(&e.modules("fixture"), mesh);
    template.package_limit = e.spacing.as_ref().map(|_| spacing::LIMIT);
    let t = Arc::new(crate::system::SystemTemplate {
        name: "fixture".into(),
        emitters: vec![Arc::new(template)],
        fixed_box: None,
        warmup: 0.,
        warmup_rate: 0.,
        orient_z: false,
    });
    let mut rng = crate::RandomStream::new(1);
    let mut sys = crate::system::SystemInstance::new(t, [0.; 3], [0.; 3], 1., Default::default(), false, &mut rng);
    sys.sys.package = true;
    sys.tick(1. / 60., None, &mut rng);
    (sys, rng)
}

#[test]
fn variable_batches_keep_their_upper_bound_and_spawn_timing() {
    let mut row = emitter();
    row["batches"] = json!([{"at":0,"low":4,"count":3}]);
    assert!(parse(row.clone()).is_err());
    row["batches"][0]["low"] = json!(2);
    row["velocity"] = json!({"values":[0,0,60]});
    row["world_velocity"] = json!(true);
    row["sort"] = json!("newest");
    let (sys, _) = tick_fixture(row.clone());
    assert!((2..=3).contains(&sys.emitters[0].particle_count()));
    assert_eq!(sys.emitters[0].t.bursts[0].count_low, 2.);
    assert_eq!(sys.emitters[0].t.sort, crate::draw::SortMode::AgeNewestFirst);
    assert_eq!(sys.emitters[0].particle(0).loc[2], 0.);
    row["legacy_spawn"] = json!(true);
    row["batches"] = json!([{"at":0,"count":2}]);
    let (sys, _) = tick_fixture(row);
    // Half a tick of burst interpolation, then one tick of movement.
    assert_eq!(sys.emitters[0].particle(0).loc[2], 1.5);
}

#[test]
fn mesh_orientation_is_separate_from_spin_and_dies_with_owner() {
    let mut row = emitter();
    row["orientation"] = json!({"values":[0,-90,45]});
    assert!(parse(row.clone()).is_err());
    row["mesh"] = json!("$asset/ball");
    row["spin"] = json!({"values":[0,1,0]});
    row["kill_on_deactivate"] = json!(true);
    let (mut sys, mut rng) = tick_fixture(row);
    sys.tick(1. / 60., None, &mut rng);
    assert_eq!(sys.emitters[0].particle(0).mesh_init, [0., -90., 45.]);
    sys.deactivate();
    assert!(sys.emitters[0].dead);
}

#[test]
fn sprite_and_ribbon_emit_by_travel_and_respect_the_cap() {
    for ribbon in [true, false] {
        let mut row = emitter();
        row["ribbon"] = json!(ribbon);
        row["batches"] = json!([]);
        row["spacing"] = json!({"unit":100,"ignore_rate":true,"tolerance":0});
        row["lifetime"] = json!({"values":[1]});
        let (mut sys, mut rng) = tick_fixture(row);
        assert_eq!(sys.emitters[0].particle_count(), 0);
        sys.sys.loc[0] = 201.;
        sys.tick(1. / 60., None, &mut rng);
        assert_eq!(sys.emitters[0].particle_count(), 2);
        for _ in 0..4 {
            sys.sys.loc[0] += 10_000.;
            sys.tick(1. / 60., None, &mut rng);
            assert_eq!(sys.emitters[0].particle_count(), spacing::LIMIT);
        }
    }
}

#[test]
fn distance_sources_cannot_cycle_or_exceed_the_budget() {
    let mut trail = emitter();
    trail["ribbon"] = json!(true);
    trail["batches"] = json!([]);
    trail["spacing"] = json!({"source":0,"trails":3});
    assert!(parse(trail.clone()).is_err());
    let rows = |emitters: Value| {
        let system: PackageParticles = serde_json::from_value(json!({"emitters":emitters})).unwrap();
        system.validate()
    };
    assert!(rows(json!([emitter(), trail])).is_ok());
    assert!(rows(json!([emitter(), trail, trail, trail])).is_err());
    trail["spacing"] = json!({"unit":0});
    assert!(parse(trail).is_err());
}

#[test]
fn texture_slots_are_local_and_exclusive_with_a_sheet() {
    let mut row = emitter();
    row["textures"] = json!([null, "$asset/gradient", "$asset/mask"]);
    assert!(parse(row.clone()).is_ok());
    row["sheet"] = json!({"texture":"$asset/puff"});
    assert!(parse(row.clone()).is_err());
    row["sheet"] = Value::Null;
    for slots in [json!([null]), json!(["$asset/../path"]), json!(["$asset/a,b"]), json!(vec!["$asset/t"; 9])] {
        row["textures"] = slots;
        assert!(parse(row.clone()).is_err());
    }
}

#[test]
fn batches_must_fit_before_the_emitter_wraps() {
    let mut row = emitter();
    row["duration"] = json!(0.02);
    row["batches"][0]["at"] = json!(0.019);
    assert!(parse(row.clone()).is_err());
    row["batches"][0]["at"] = json!(0.02 - 1. / 60.);
    assert!(parse(row).is_ok());
}

#[test]
fn rejects_bad_curves_and_unbounded_work() {
    let mut row = emitter();
    assert!(!parse(row.clone()).unwrap().repeats());
    row["repeat"] = json!(true);
    assert!(parse(row.clone()).unwrap().repeats());
    for (field, v) in [
        ("mesh", json!("/UserModel/another")),
        ("mesh", json!("$asset/../mesh")),
        ("material", json!("$cross")),
        ("modules", json!([])),
        ("batches", json!([{"at":1,"count":1}])),
        ("size", json!({"values":[1,2,3],"mode":"uniform"})),
        ("spin", json!({"values":[1,2,3]})),
        ("lifetime", json!({"values":[0]})),
        ("alpha_scale", json!({"values":[1,0]})),
        ("velocity", json!({"values":[0,0,0],"stride":2})),
        ("delay", json!(-1)),
        ("rate", json!(1000)),
        ("duration", json!(0.001)),
    ] {
        let mut bad = row.clone();
        bad[field] = v;
        assert!(parse(bad).is_err(), "{field}");
    }
    row["batches"] = json!([{"at":0,"count":64}]);
    row["duration"] = json!(0.02);
    assert!(parse(row).is_err());
}

#[test]
fn mesh_allowance_depends_on_geometry() {
    let mut row = emitter();
    row["mesh"] = json!("$asset/plane");
    row["batches"][0]["count"] = json!(64);
    assert!(parse(row.clone()).is_err());
    row["simple_mesh"] = json!(true);
    assert!(parse(row).is_ok());
    let mesh = |skeleton: Value, vertices: usize| {
        let json = json!({"bounds":{"extent":[1,2,3]},"skeleton":skeleton,
           "lods":[{"vertices":vertices,"sections":[{"count":3}]}]});
        let body = serde_json::to_vec(&json).unwrap();
        let mut bytes = b"MVM1".to_vec();
        bytes.extend((body.len() as u32).to_le_bytes());
        bytes.extend(body);
        bytes
    };
    assert_eq!(static_mesh("shape", &mesh(Value::Null, 3), true).unwrap(), [1., 2., 3.]);
    assert!(static_mesh("rig", &mesh(json!({}), 3), false).is_err());
    assert!(static_mesh("cut", &[0; 2], false).is_err());
    assert!(static_mesh("heavy", &mesh(Value::Null, 17), true).is_err());
    assert!(static_mesh("heavy", &mesh(Value::Null, 17), false).is_ok());
}

#[test]
fn team_opacity_maps_and_clamps_the_parameter() {
    let mut row = emitter();
    row["team_alpha"] = json!([0.25, 0.75, 1, 0]);
    let e = parse(row.clone()).unwrap().emitters.remove(0);
    let modules = e.modules("fixture").modules;
    let alpha = crate::data::dist(modules.iter().find(|m| m["type"] == "Color").unwrap(), "StartAlpha");
    for (team, value) in [(0., 1.), (0.5, 0.5), (1., 0.)] {
        let mut rng = crate::RandomStream::new(1);
        let params = [("Team".into(), team)].into();
        assert_eq!(crate::distribution::sample1(&alpha, 0., &params, &mut rng), value);
    }
    row["team_alpha"] = json!([0.25, 0.25, 1, 0]);
    assert!(parse(row).is_err());
}

// Share the local synthetic pack with the single-burst tests.
pub(in crate::player::burst) fn registration(p: &mut Player) {
    let path = format!("/UserModel/mod.test.demo/{}/dust", "ab".repeat(32));
    let mut system = parse(emitter()).unwrap();
    system.emitters.push(system.emitters[0].clone());
    system.emitters[1].index = 9;
    assert!(p.register_particles(&path, &system).is_err());
    system.emitters[1].index = 0;
    system.emitters[1].mesh = Some("$asset/mesh".into());
    assert!(p.register_particles(&path, &system).is_err());
    system.emitters[1].mesh = None;
    p.register_particles(&path, &system).unwrap();
    let alias = "$mod.test.demo/dust";
    assert_eq!(p.emitter_count(alias), Some(2));
    assert!(p.package_one_shot(alias));
    let id = p.spawn_before_manager(alias, [0.; 3], [0.; 3], [1.; 3], &[]).unwrap();
    p.tick(1. / 60.);
    assert_eq!(p.particles(id, 0), 3);
    assert_eq!(p.particles(id, 1), 3);
    for _ in 0..45 {
        p.tick(1. / 60.);
    }
    assert!(p.system(id).is_none());
    p.clear_bursts();
    assert_eq!(p.emitter_count(alias), None);
}
