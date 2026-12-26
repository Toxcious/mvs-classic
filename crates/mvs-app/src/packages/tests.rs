use super::*;
use crate::prepare::PrepKey;
use mvs_sim::InputState;

fn key(plan: Plan, a: &str, b: &str) -> PrepKey {
    let mut setup = crate::run::default_setup();
    setup.flow = false;
    for (p, id) in setup.players.iter_mut().zip([a, b]) {
        p.character = Some(id.into());
        p.bot = false
    }
    PrepKey {
        packages: plan,
        setup,
        seed: 7,
        stage: mvs_sim_trace::TRACE_STAGE.into(),
        me: 0,
        online: false,
        prefs: Default::default(),
        level_kept: false,
    }
}

const A: &str = "mod.test.a";
const B: &str = "mod.test.b";

struct Directory(std::path::PathBuf);
impl Directory {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("mvs-fighters-{name}-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn write(&self, file: &str, id: &str, speed: u32, dependencies: &[&str]) {
        let requires: Vec<_> = dependencies.iter().map(|id| serde_json::json!({"id":id,"version":1})).collect();
        fs::write(
            self.0.join(file),
            serde_json::json!({"format":1,"id":id,"version":1,"name":id,"speed":speed,"jump":1400,"requires":requires})
                .to_string(),
        )
        .unwrap();
    }
    fn read(&self) -> Result<Plan, String> {
        Plan::read(&self.0)
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        for f in ["a.json", "b.json", "Bad.json", "desktop.ini"] {
            let _ = fs::remove_file(self.0.join(f));
        }
        let _ = fs::remove_dir(&self.0);
    }
}

#[test]
fn profile_defaults_and_geometry() {
    let manifest = |fields: &str| {
        serde_json::from_str::<Manifest>(&format!(r#"{{"format":1,"id":"mod.test.a","name":"A","version":1{fields}}}"#))
    };
    let m = manifest(r#","radius":30,"jump":1234"#).unwrap();
    assert_eq!(m.profile.speed, 700.);
    assert_eq!(m.profile.jump, 1234.);
    assert_eq!(m.profile.radius, 30.);
    assert!(manifest(r#","unknown":100"#).is_err());
    assert!(manifest(r#","speed":400,"speed":500"#).is_err());
    for fields in [r#","radius":80"#, r#","inset":40"#, r#","terminal":2500"#, r#","jumps":0"#] {
        let m = manifest(fields).unwrap();
        assert!(Definition::new(&m.id, m.profile).is_err());
    }
}

#[test]
fn rejects_broken_catalogs() {
    let d = Directory::new("invalid");
    for bad in ["shaggy", "mod.bad", "mod.me...a", "mod.me.A", "mod.me.a/../b", "mod.me.a:b"] {
        d.write("a.json", bad, 500, &[]);
        assert!(d.read().is_err(), "{bad}");
    }
    d.write("a.json", A, 500, &[B]);
    assert!(d.read().is_err());
    d.write("b.json", B, 500, &[A]);
    assert!(d.read().unwrap_err().contains("cycle"));
    d.write("b.json", A, 500, &[]);
    assert!(d.read().unwrap_err().contains("duplicate"));
    d.write("b.json", B, 500, &[]);
    let plan = d.read().unwrap();
    assert_eq!(plan.0[0].id, B);
    let mut k = key(plan.clone(), A, B);
    k.setup.players[0].bot = true;
    assert!(plan.validate(&k.setup).is_err());
    d.write("a.json", A, 500, &[B, B]);
    assert!(d.read().is_err());
    d.write("a.json", A, 0, &[]);
    assert!(d.read().is_err());
    d.write("a.json", A, 500, &[]);
    d.write("Bad.json", "mod.test.c", 500, &[]);
    assert!(d.read().is_err());
    fs::remove_file(d.0.join("Bad.json")).unwrap();
    fs::write(d.0.join("a.json"), vec![b' '; 16385]).unwrap();
    assert!(d.read().unwrap_err().contains("16 KiB"));
}

#[test]
fn same_id_restart_and_removal() {
    let d = Directory::new("revision");
    fs::write(d.0.join("desktop.ini"), "irrelevant").unwrap();
    d.write("b.json", B, 800, &[]);
    d.write("a.json", A, 500, &[]);
    let before = key(d.read().unwrap(), A, B);
    assert_eq!(before.packages.0[0].id, A);
    assert_eq!(before, key(d.read().unwrap(), A, B));
    d.write("a.json", A, 650, &[]);
    assert_ne!(before, key(d.read().unwrap(), A, B));
    for file in ["a.json", "b.json"] {
        fs::remove_file(d.0.join(file)).unwrap()
    }
    let empty = d.read().unwrap();
    assert_eq!(empty, Plan::default());
    assert!(empty.validate(&before.setup).is_err());
    assert!(empty.validate(&crate::run::default_setup()).is_ok());
}

#[test]
#[ignore = "uses the local MVS_STORE"]
fn package_match() {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let d = Directory::new("matches");
    d.write("a.json", A, 500, &[]);
    d.write("b.json", B, 850, &[]);
    let plan = d.read().unwrap();
    let mut speeds = Vec::new();
    for (left, right) in [(A, B), (A, A), (B, B), (A, "shaggy"), ("shaggy", B), (A, "rick")] {
        let k = key(plan.clone(), left, right);
        k.packages.validate(&k.setup).unwrap();
        let mut w = k.bind(k.data(&store).unwrap()).unwrap();
        let prepared = crate::prepare::PrepareJob::headless(k.clone(), store.clone()).run().unwrap();
        assert_eq!(prepared.key, k);
        let mut poser = prepared.poser;
        let _ = poser.warm_meshes(&w);
        let mut copy = prepared.world;
        let mut max_speed = 0.0f32;
        for i in 0..360 {
            let mut input = [InputState::default(); 2];
            // Wait for the floor. The peak during the initial fall is not walking speed.
            input[0].x = if i <= 30 {
                0.0
            } else if i % 120 < 60 {
                0.8
            } else {
                -0.8
            };
            input[0].jump = i == 100;
            input[1].attack = i % 30 == 0;
            w.step(&input);
            copy.step(&input);
            let f = w.fighter(w.players[0]);
            assert_eq!(mvs_sim::state::hash_of(&w), mvs_sim::state::hash_of(&copy));
            if (40..60).contains(&i) {
                max_speed = max_speed.max(f.body.vx.abs());
            }
            poser.place(&w);
        }
        assert_eq!(w.names.str(w.fighter(w.players[0]).ch), left);
        if left == right {
            speeds.push(max_speed);
        }
        mvs_sim::world::reset::reset(&mut w);
        assert_eq!(w.names.str(w.fighter(w.players[0]).ch), left);
    }
    assert!((speeds[0] - 500.).abs() < 0.01 && (speeds[1] - 850.).abs() < 0.01, "{speeds:?}");
    let initial = key(plan, A, "shaggy");
    d.write("a.json", A, 700, &[]);
    let updated = key(d.read().unwrap(), A, "shaggy");
    assert_ne!(initial, updated);
    let old = initial.bind(initial.data(&store).unwrap()).unwrap();
    assert_eq!(old.data.chars[A].def.max_walk, 500.);
    let mut w = updated.bind(updated.data(&store).unwrap()).unwrap();
    assert_eq!(w.data.chars[A].def.max_walk, 700.);
    let [player, foe] = [w.players[0], w.players[1]];
    let mut hit = false;
    for tick in 0..600 {
        let mut input = [InputState::default(); 2];
        if tick % 60 == 0 {
            let opponent = w.fighter(foe);
            let (x, y) = (opponent.body.x + opponent.body.facing_dir * 90., opponent.body.y);
            let body = &mut w.fighter_mut(player).body;
            body.x = x;
            body.y = y;
            input[1].attack = true;
        }
        w.step(&input);
        if w.fighter(player).stats.damage > 0.0 {
            hit = true;
            break;
        }
    }
    assert!(hit, "the native jab never connected");
    // Cross the blast boundary after hitstop. The sim handles the ring-out and rebirth.
    w.fighter_mut(player).body.x = 100000.;
    let mut dead = false;
    for _ in 0..600 {
        w.step(&[InputState::default(); 2]);
        dead |= w.fighter(player).life.dead != 0.;
        if dead && w.fighter(player).life.dead == 0. {
            break;
        }
    }
    assert!(dead && w.fighter(player).life.dead == 0.);
    assert_eq!(w.names.str(w.fighter(player).ch), A);
    for file in ["a.json", "b.json"] {
        fs::remove_file(d.0.join(file)).unwrap()
    }
    let vanilla = key(d.read().unwrap(), "shaggy", "rick");
    let clean = vanilla.bind(vanilla.data(&store).unwrap()).unwrap();
    assert!(!clean.data.chars.contains_key(A));
    assert!(key(Plan::default(), A, B).data(&store).is_err());
}

#[test]
fn rejects_invalid_guards() {
    let d = Directory::new("guards-invalid");
    let g = serde_json::json!({"kind":"equipped","name":"ready","tag":"Item"});
    for guards in [
        vec![g.clone(), g.clone()],
        vec![serde_json::json!({"kind":"has_buff","name":"ready","class":"../bad"})],
        vec![serde_json::json!({"kind":"unknown","name":"ready"})],
    ] {
        fs::write(
            d.0.join("a.json"),
            serde_json::json!({"format":1,"id":A,"name":"A","version":1,"guards":guards}).to_string(),
        )
        .unwrap();
        assert!(d.read().unwrap_err().contains("a.json"));
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn package_guards() {
    use mvs_sim::fighter::{anim::branches::cond_reset_ok, equip_add, equip_remove};
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let d = Directory::new("guards");
    fs::write(
        d.0.join("a.json"),
        serde_json::json!({"format":1,"id":A,"name":"A","version":1,"guards":[
            {"kind":"equipped","name":"ready","tag":"RockMesh"},
            {"kind":"has_buff","name":"slow","class":"Buff_SlowDown_C"},
            {"kind":"has_buff","name":"exact","class":"Buff_SlowDown_C","exact":true}
        ]})
        .to_string(),
    )
    .unwrap();
    let k = key(d.read().unwrap(), A, A);
    let mut w = k.bind(k.data(&store).unwrap()).unwrap();
    let [a, b] = [w.players[0], w.players[1]];
    let [ready, slow, exact, tag, class] =
        ["@guard.ready", "@guard.slow", "@guard.exact", "RockMesh", "Buff_SlowDown_C"]
            .map(|s| w.names.get(s).unwrap_or_else(|| panic!("{s}")));
    assert!(!cond_reset_ok(&mut w, a, slow));
    assert!(!cond_reset_ok(&mut w, b, exact));
    assert!(!mvs_sim::combat::buffs::has_buff(&w, a, class));
    assert!(!cond_reset_ok(&mut w, a, ready));
    equip_add(&mut w, a, tag);
    assert!(cond_reset_ok(&mut w, a, ready));
    assert!(!cond_reset_ok(&mut w, b, ready));
    equip_remove(&mut w, a, tag);
    assert!(!cond_reset_ok(&mut w, a, ready));
    // A package-only match has no defaults for this data-defined buff.
    // Test a real grant in a mixed match, still reading the package pawn.
    let k = key(d.read().unwrap(), A, "shaggy");
    let mut w = k.bind(k.data(&store).unwrap()).unwrap();
    let a = w.players[0];
    let [slow, exact, class] = ["@guard.slow", "@guard.exact", "Buff_SlowDown_C"].map(|s| w.names.get(s).unwrap());
    assert!(!cond_reset_ok(&mut w, a, slow));
    mvs_sim::combat::buffs::spawn_buff(&mut w, a, class, 1., None, Some(a), false, None).unwrap();
    for c in [slow, exact] {
        assert!(cond_reset_ok(&mut w, a, c));
        assert!(!mvs_sim::combat::buffs::has_buff(&w, w.players[1], class));
    }
    mvs_sim::world::reset::reset(&mut w);
    assert!(!cond_reset_ok(&mut w, a, exact));
}
