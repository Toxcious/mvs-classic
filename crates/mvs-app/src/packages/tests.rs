use super::*;
use crate::prepare::PrepKey;
use mvs_sim::InputState;
use std::fs;

pub(super) use super::trial::key;

#[cfg(feature = "package-parity")]
mod companion;
#[cfg(feature = "package-parity")]
mod feedback;
#[cfg(feature = "package-parity")]
mod fixture;
#[cfg(feature = "package-parity")]
mod full_script;
#[cfg(feature = "package-parity")]
mod hud;
#[cfg(feature = "package-parity")]
mod menu;
mod modular;
#[cfg(feature = "package-parity")]
mod pixels;
#[cfg(feature = "package-parity")]
mod presentation;
#[cfg(feature = "package-parity")]
mod sound;
mod variants;

const A: &str = "mod.test.a";
const B: &str = "mod.test.b";

struct Directory(std::path::PathBuf);
impl Directory {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("mvs-fighters-{name}-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        for name in ["a", "b"] {
            fs::create_dir(path.join(name)).unwrap();
        }
        Self(path)
    }
    fn write(&self, folder: &str, id: &str, speed: u32) {
        fs::write(
            self.0.join(folder).join("fighter.toml"),
            format!("format=2\nid='{id}'\nversion=1\nname='{id}'\nspeed={speed}\njump=1400\n"),
        )
        .unwrap();
    }
    fn example(&self, source: &Path, folder: &str, extras: &[&str]) {
        fs::create_dir(self.0.join("a/moves")).unwrap();
        for path in ["fighter.toml", "moves/main.toml"].iter().chain(extras) {
            fs::copy(source.join(folder).join(path), self.0.join("a").join(path)).unwrap();
        }
    }
    fn read(&self) -> Result<Plan, String> {
        Plan::read(&self.0)
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        for file in ["Bad.json", "desktop.ini"] {
            let _ = fs::remove_file(self.0.join(file));
        }
        for folder in ["a", "b"] {
            let path = self.0.join(folder);
            for file in [
                "fighter.toml",
                "moves/main.toml",
                "simulation.json",
                "presentation.json",
                "samples.bin",
                "fighter.wasm",
                "fighter.glb",
                "fighter.wav",
                "fighter.1.wav",
                "fighter.png",
                "fighter.portrait.png",
                "fighter.1.png",
            ] {
                let _ = fs::remove_file(path.join(file));
            }
            let _ = fs::remove_dir(path.join("moves"));
            let _ = fs::remove_dir_all(path.join("gameplay"));
            let _ = fs::remove_dir_all(path.join("presentation"));
            let _ = fs::remove_dir(path);
        }
        let _ = fs::remove_dir(&self.0);
    }
}

#[test]
fn simulation_preflight_uses_the_same_siblings_as_the_picker() {
    let dir = Directory::new("simulation");
    let folder = dir.0.join("a");
    fs::write(folder.join("fighter.toml"), "format=2\nid='mod.test.full'\nversion=1\nname='Test'\nsimulation=1")
        .unwrap();
    let catalog = Catalog::strict(&dir.0).unwrap();
    assert_eq!(catalog.rows.len(), 1);
    for (name, bytes) in [("simulation.json", b"{}".as_slice()), ("samples.bin", &[0; 4][..])] {
        let error = catalog.rows[0].load(false).unwrap_err();
        assert!(error.contains(name), "{error}");
        assert_eq!(preflight::report(&dir.0)["error"], error);
        fs::write(folder.join(name), bytes).unwrap();
    }
    // Both files exist but an empty JSON object must not enter a match as
    // a default, capsule-only fighter.
    let error = catalog.rows[0].load(false).unwrap_err();
    assert!(error.contains("simulation"), "{error}");
    assert_eq!(preflight::report(&dir.0)["error"], error);
}

#[test]
fn gameplay_admission_and_selected_revision_agree_across_cosmetic_updates() {
    let dir = Directory::new("admission");
    let path = dir.0.join("a/fighter.toml");
    let revision = |name: &str, version: u8, speed: u32| {
        let text = format!(
            "format=2\nid='{A}'\nversion={version}\nname='{name}'\nspeed={speed}\n\
             creator='{name}'\npage='https://a.b/{name}'\ndefault_skin={{ icon='{name}' }}\n\
             [[costumes]]\nid='extra'\nname='{name}'\n"
        );
        fs::write(&path, text).unwrap();
        let catalog = Catalog::strict(&dir.0).unwrap();
        let header = &catalog.rows[0];
        let play = header.play().unwrap();
        let loaded = header.load(false).unwrap();
        assert_eq!(play, loaded.play);
        (play, loaded.digest)
    };
    let base = revision("One", 1, 500);
    let cosmetic = revision("Two", 2, 500);
    assert_eq!(base.0, cosmetic.0);
    assert_ne!(base.1, cosmetic.1);
    let changed = revision("Two", 2, 600);
    assert_ne!(cosmetic.0, changed.0);
}

#[test]
fn roster_details_change_the_tile_and_leave_gameplay_alone() {
    let dir = Directory::new("roster");
    dir.write("a", A, 500);
    let path = dir.0.join("a/fighter.toml");
    let base = fs::read_to_string(&path).unwrap();
    let old = dir.read().unwrap();
    assert_eq!(old.roster()[0].difficulty, "Medium");
    let details = r#"
[roster]
class = "Tank"
type = "Hybrid"
property = "Sample"
experimental = true
difficulty = "High"
background = [0.2, 0.3, 0.4, 1.0]
"#;
    fs::write(&path, format!("{base}{details}")).unwrap();
    let new = dir.read().unwrap();
    let tile = &new.roster()[0];
    assert_eq!(tile.class, "Tank");
    assert_eq!(tile.kind, "Hybrid");
    assert_eq!(tile.property, "Sample");
    assert_eq!(tile.difficulty, "High");
    assert!(tile.experimental);
    assert_eq!(tile.background_color["B"], 0.4);
    assert_eq!(new.0[0].play, old.0[0].play);
    assert_ne!(new.0[0].digest, old.0[0].digest);
    for bad in ["difficulty='0'", "background=[1,2,3,4]", "type=\"one\\ntwo\"", "class='../name'", "hidden=true"] {
        fs::write(&path, format!("{base}[roster]\n{bad}")).unwrap();
        assert!(dir.read().is_err(), "{bad}");
    }
}

#[test]
fn recommended_slots_are_bounded_and_the_signature_belongs_to_the_package() {
    let dir = Directory::new("recommended");
    let path = dir.0.join("a/fighter.toml");
    let base = format!(
        "format=2\nid='{A}'\nversion=1\nname='Test'\nsimulation=1\nperks=[{{id='mine',name='Test',description=''}}]\n"
    );
    let read = |field: &str| {
        fs::write(&path, format!("{base}{field}")).unwrap();
        Catalog::strict(&dir.0).map(|mut c| c.rows.remove(0).recommended)
    };
    assert_eq!(read("").unwrap(), None);
    assert_eq!(read("recommended=[]").unwrap(), Some(vec![]));
    assert_eq!(read("recommended=['mine','general','','']").unwrap().unwrap(), ["mine", "general", "", ""]);
    for bad in ["['other']", "['','x','x']", "['','','','','']", "['','mod.test.a#mine']"] {
        assert!(read(&format!("recommended={bad}")).is_err(), "{bad}");
    }
}

#[test]
fn short_perks_can_be_names_without_buff_grants() {
    let dir = Directory::new("named-perk");
    fs::write(
        dir.0.join("a/fighter.toml"),
        format!("format=2\nid='{A}'\nversion=1\nname='Test'\n[[perks]]\nid='Boost'\nname='Boost'\ndescription=''\n"),
    )
    .unwrap();
    assert!(dir.read().is_ok());
}

#[cfg(feature = "package-parity")]
fn reference_folder(name: &str, store: &mvs_store::Store) -> Directory {
    let dir = Directory::new(name);
    let folder = dir.0.join("a");
    let data = mvs_data::char_data(store, "shaggy").unwrap();
    let (json, samples) = mvs_sim::package::reference_source(&data);
    fs::write(folder.join("simulation.json"), json).unwrap();
    fs::write(folder.join("samples.bin"), samples).unwrap();
    fs::write(
        folder.join("fighter.toml"),
        format!("format=2\nid='{A}'\nversion=1\nname='Test'\nsimulation=1\n[[perks]]\nid='Perk_Shaggy_ExtraHungry'\nname='Boost'\ndescription=''\n"),
    )
    .unwrap();
    dir
}

#[cfg(feature = "package-parity")]
pub(super) fn reference_world(name: &str) -> mvs_sim::World {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let dir = reference_folder(name, &store);
    let k = key(discover(&dir), A, "shaggy");
    crate::prepare::PrepareJob::headless(k, store).run().unwrap().world
}

#[cfg(feature = "package-parity")]
#[test]
#[ignore = "needs MVS_STORE"]
fn simulation_preflight_matches_prepared_fighter_and_perk() {
    use mvs_sim::{combat::buffs::buff_of, state::hash_of};

    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let dir = reference_folder("simulation-load", &store);
    let report = preflight::report(&dir.0);
    assert_eq!(report["ok"], true, "{report}");
    let row = &report["packages"][0];
    assert_eq!(row["id"], A);
    assert_eq!(row["moves"], 27);
    let mut k = key(discover(&dir), A, "shaggy");
    let perk = &k.packages.1.rows[0].perks[0].id;
    // Keep the signature through the host's slot validation and the client's conversion at match start.
    let slots = serde_json::json!([format!("{A}#{perk}"), "", "", ""]);
    let accepted = mvs_protocol::queue_rules::clean_fighter_perks(&slots, Some(A));
    k.setup.players[0].perks = mvs_sim::setup::perk_list(&accepted);
    let prepared = crate::prepare::PrepareJob::headless(k.clone(), store.clone()).run().unwrap();
    let entry = &prepared.key.packages.0[0];
    assert_eq!(row["revision"], entry.revision());
    assert_eq!(k.packages.1.rows[0].play().unwrap(), entry.play);
    assert_eq!(row["track_bytes"], entry.definition.track_bytes());
    let mut world = prepared.world;
    assert_eq!(world.char_data(world.players[0]).key, A);
    let marker = world.lit("@fast_charge");
    assert!(buff_of(&world, world.players[0], marker).is_some());
    assert!(buff_of(&world, world.players[1], marker).is_none());
    k.packages = k.packages.select(&k.setup).unwrap();
    let mut direct = k.bind(k.data(&store).unwrap(), &store).unwrap();
    assert_eq!(hash_of(&world), hash_of(&direct));
    let attacks = entry.definition.simulation_moves();
    let mut attacked = false;
    for tick in 0..180 {
        let mut input = [InputState::default(); 2];
        input[0].attack = tick == 120;
        direct.step(&input);
        world.step(&input);
        assert_eq!(hash_of(&world), hash_of(&direct), "tick {tick}");
        if tick >= 120
            && let Some(m) = &world.fighter(world.players[0]).montages.montage
        {
            attacked |= attacks.contains_key(world.names.str(m.montage.name));
        }
    }
    assert!(attacked, "the prepared fighter never started a declared attack");

    let file = dir.0.join("a/fighter.toml");
    let text = fs::read_to_string(&file).unwrap();
    fs::write(&file, text.replace("Perk_Shaggy_ExtraHungry", "Typo")).unwrap();
    let error = dir.read().unwrap_err();
    assert!(error.contains("perks[0].id Typo") && error.contains("status.perks"), "{error}");
    assert_eq!(preflight::report(&dir.0)["error"], error);
    assert_eq!(discover(&dir).select(&k.setup).unwrap_err(), error);
}

#[test]
fn profile_defaults_and_geometry() {
    let manifest = |fields: &str| {
        serde_json::from_str::<Manifest>(&format!(r#"{{"format":2,"id":"mod.test.a","name":"A","version":1{fields}}}"#))
    };
    let m = manifest(r#","radius":30,"jump":1234"#).unwrap();
    assert_eq!(m.profile.speed, 700.);
    assert_eq!(m.profile.jump, 1234.);
    assert_eq!(m.profile.radius, 30.);
    assert!(manifest(r#","unknown":100"#).is_err());
    assert!(manifest(r#","speed":400,"speed":500"#).is_err());
    let m = manifest(r#","jumps":0"#).unwrap();
    Definition::new(&m.id, m.profile).unwrap();
    for fields in [r#","radius":91"#, r#","inset":40"#, r#","terminal":0"#] {
        let m = manifest(fields).unwrap();
        assert!(Definition::new(&m.id, m.profile).is_err());
    }
}

#[test]
fn rejects_broken_catalogs() {
    let d = Directory::new("invalid");
    for bad in ["shaggy", "mod.bad", "mod.me...a", "mod.me.A", "mod.me.a/../b", "mod.me.a:b"] {
        d.write("a", bad, 500);
        assert!(d.read().is_err(), "{bad}");
    }
    fs::write(d.0.join("a/fighter.toml"), "format=2\nid='mod.test.a'\nversion=1\nname='A'\nrequires=[]").unwrap();
    assert!(d.read().unwrap_err().contains("requires"));
    d.write("a", A, 500);
    d.write("b", A, 500);
    assert!(d.read().unwrap_err().contains("duplicate"));
    d.write("b", B, 500);
    let plan = d.read().unwrap();
    assert_eq!(plan.0[0].id, A);
    let mut k = key(plan.clone(), A, B);
    k.setup.players[0].bot = true;
    assert!(plan.validate(&k.setup).is_err());
    d.write("a", A, 0);
    assert!(d.read().is_err());
    d.write("a", A, 500);
    fs::write(d.0.join("Bad.json"), "{}").unwrap();
    assert!(d.read().is_err());
    fs::remove_file(d.0.join("Bad.json")).unwrap();
    fs::write(d.0.join("a/fighter.toml"), vec![b' '; 1_048_577]).unwrap();
    assert!(d.read().unwrap_err().contains("1 MiB"));
}

#[test]
fn lists_and_texts_are_bounded() {
    let d = Directory::new("texts");
    let base = "format=2\nid='mod.test.a'\nversion=1\nname='A'\n";
    let read = |text: &str| {
        fs::write(d.0.join("a/fighter.toml"), format!("{base}{text}")).unwrap();
        d.read().map(|_| ())
    };
    let row = |kind: &str, i: usize| match kind {
        "costumes" => format!("[[costumes]]\nid='c{i}'\nname='C'\n"),
        _ => format!("[[{kind}]]\nid='c{i}'\nname='C'\ndescription='D'\n"),
    };
    for kind in ["costumes", "perks", "move_list"] {
        let rows = |n: usize| (0..n).map(|i| row(kind, i)).collect::<String>();
        let limit = if kind == "costumes" { 63 } else { 64 };
        read(&rows(limit)).unwrap();
        assert!(read(&rows(limit + 1)).unwrap_err().contains(&format!("at most {limit}")), "{kind}");
    }
    read("creator='Zoë'\n").unwrap();
    for bad in [
        "creator=\"A\\u001b[2J\"",
        "creator=\"A\\u202eB\"",
        "page=\"https://a.b/\\n\"",
        "page='https://a.b/c d'",
        "[[costumes]]\nid='c'\nname=\"C\\u0000\"",
        "[[perks]]\nid='p'\nname=\"P\\n\"\ndescription='D'",
        "[[move_list]]\nid='m'\nname='M'\ndescription=\"D\\u2029\"",
    ] {
        assert!(read(bad).is_err(), "{bad}");
    }
    assert!(read(&format!("page='https://{}'", "a".repeat(200))).is_err());
}

/// The moves are read from one text put together from the fighter's files: its line numbers mean nothing to a creator.
#[test]
fn a_misspelled_field_names_its_move() {
    let d = Directory::new("misspelled");
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/lab-fighters");
    d.example(&source, "squall", &["fighter.wasm", "fighter.glb", "fighter.wav", "fighter.1.wav"]);
    let file = d.0.join("a/moves/main.toml");
    let text = fs::read_to_string(&file).unwrap();
    // Serde lists valid keys on Move. Hit flattens Region, so it only names the bad key.
    for (after, typo, place, expected) in [
        ("[[moves]]", "framse", "Sweep", Some("frames")),
        ("[[moves.hits]]", "damge", "Sweep, hits", None),
        ("name = \"Tuck\"", "buton", "Tuck", Some("button")),
    ] {
        assert!(text.contains(after), "{after}");
        fs::write(&file, text.replacen(after, &format!("{after}\n{typo} = 5"), 1)).unwrap();
        let why = d.read().unwrap_err();
        let message = format!("move {place}: unknown field `{typo}`");
        let (_, detail) = why.split_once(&message).unwrap_or_else(|| panic!("{why}"));
        if let Some(key) = expected {
            assert!(detail.contains("expected") && detail.contains(&format!("`{key}`")), "{why}");
        }
        assert!(!why.contains("TOML parse error at line "), "{why}");
    }
}

#[test]
fn same_id_restart_and_removal() {
    let d = Directory::new("revision");
    fs::write(d.0.join("desktop.ini"), "irrelevant").unwrap();
    d.write("b", B, 800);
    d.write("a", A, 500);
    let before = key(d.read().unwrap(), A, B);
    assert_eq!(before.packages.0[0].id, A);
    assert_eq!(before, key(d.read().unwrap(), A, B));
    d.write("a", A, 650);
    assert_ne!(before, key(d.read().unwrap(), A, B));
    for file in ["a/fighter.toml", "b/fighter.toml"] {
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
    d.write("a", A, 500);
    d.write("b", B, 850);
    let plan = d.read().unwrap();
    let mut speeds = Vec::new();
    for (left, right) in [(A, B), (A, A), (B, B), (A, "shaggy"), ("shaggy", B), (A, "rick")] {
        let mut k = key(plan.clone(), left, right);
        k.packages = plan.select(&k.setup).unwrap();
        k.packages.validate(&k.setup).unwrap();
        let mut w = k.bind(k.data(&store).unwrap(), &store).unwrap();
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
    d.write("a", A, 700);
    let updated = key(d.read().unwrap(), A, "shaggy");
    assert_ne!(initial, updated);
    let old = initial.bind(initial.data(&store).unwrap(), &store).unwrap();
    assert_eq!(old.data.chars[A].def.max_walk, 500.);
    let mut w = updated.bind(updated.data(&store).unwrap(), &store).unwrap();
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
    for file in ["a/fighter.toml", "b/fighter.toml"] {
        fs::remove_file(d.0.join(file)).unwrap()
    }
    let vanilla = key(d.read().unwrap(), "shaggy", "rick");
    let clean = vanilla.bind(vanilla.data(&store).unwrap(), &store).unwrap();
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
            d.0.join("a/fighter.toml"),
            toml::to_string(&serde_json::json!({"format":2,"id":A,"name":"A","version":1,"guards":guards})).unwrap(),
        )
        .unwrap();
        assert!(d.read().unwrap_err().contains("fighter.toml"));
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn package_guards() {
    use mvs_sim::fighter::{anim::branches::cond_reset_ok, equip_add, equip_remove};
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let d = Directory::new("guards");
    fs::write(
        d.0.join("a/fighter.toml"),
        toml::to_string(&serde_json::json!({"format":2,"id":A,"name":"A","version":1,"guards":[
            {"kind":"equipped","name":"ready","tag":"RockMesh"},
            {"kind":"has_buff","name":"slow","class":"Buff_SlowDown_C"},
            {"kind":"has_buff","name":"exact","class":"Buff_SlowDown_C","exact":true}
        ]}))
        .unwrap(),
    )
    .unwrap();
    let k = key(d.read().unwrap(), A, A);
    let path = d.0.join("a/fighter.toml");
    let good = fs::read_to_string(&path).unwrap();
    fs::write(&path, good.replace("Buff_SlowDown_C", "Absent_C")).unwrap();
    let bad = key(d.read().unwrap(), A, A);
    let why = bad.bind(bad.data(&store).unwrap(), &store).err().unwrap();
    for field in [A, "fighter.toml", "guards.slow.class", "unknown buff Absent_C"] {
        assert!(why.contains(field), "{why}");
    }
    fs::write(path, good).unwrap();
    let mut w = k.bind(k.data(&store).unwrap(), &store).unwrap();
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
    for opponent in [None, Some(A), Some("shaggy"), Some("rick")] {
        let mut k = key(d.read().unwrap(), A, opponent.unwrap_or(A));
        if opponent.is_none() {
            k.setup.players.truncate(1);
        }
        let mut w = k.bind(k.data(&store).unwrap(), &store).unwrap();
        let a = w.players[0];
        let [slow, exact, class] = ["@guard.slow", "@guard.exact", "Buff_SlowDown_C"].map(|s| w.names.get(s).unwrap());
        assert!(w.char_data(a).fighter.buffs.is_none());
        assert!(w.data.buff_defaults.as_ref().unwrap().contains_key("Buff_SlowDown_C"));
        assert!(!cond_reset_ok(&mut w, a, slow));
        mvs_sim::combat::buffs::spawn_buff(&mut w, a, class, 1., None, Some(a), false, None).unwrap();
        for c in [slow, exact] {
            assert!(cond_reset_ok(&mut w, a, c));
        }
        if let Some(&other) = w.players.get(1) {
            assert!(!mvs_sim::combat::buffs::has_buff(&w, other, class));
        }
        mvs_sim::world::reset::reset(&mut w);
        assert!(!cond_reset_ok(&mut w, a, exact));
    }
}

/// Deliberately use a file stem different from the package ID. Neither the ID nor a manifest
/// field can direct the reader outside this directory.
fn spark_files(d: &Directory) {
    fs::create_dir(d.0.join("a/moves")).unwrap();
    fs::write(d.0.join("a/fighter.toml"), include_bytes!("../../../../examples/lab-fighters/spark/fighter.toml"))
        .unwrap();
    fs::write(d.0.join("a/moves/main.toml"), include_bytes!("../../../../examples/lab-fighters/spark/moves/main.toml"))
        .unwrap();
}
const SPARK: &str = "mod.example.spark";
const MODULE: &[u8] = include_bytes!("../../../../examples/lab-fighters/spark/fighter.wasm");

#[test]
fn script_revision_and_load_errors() {
    let dir = Directory::new("module");
    spark_files(&dir);
    let path = dir.0.join("a/fighter.wasm");
    let reason = || {
        let why = dir.read().unwrap_err();
        assert!(why.contains(SPARK) && why.contains("fighter.wasm"), "{why}");
        why
    };
    assert!(reason().contains("regular file"));
    fs::write(&path, b"bad").unwrap();
    assert!(reason().contains("Wasm"));
    fs::write(&path, vec![0; 1_048_577]).unwrap();
    assert!(reason().contains("1 MiB"));
    fs::write(&path, MODULE).unwrap();
    let original = key(dir.read().unwrap(), SPARK, "shaggy");
    assert_eq!(original, key(dir.read().unwrap(), SPARK, "shaggy"));
    // A valid, otherwise inert custom section changes only the module bytes.
    fs::write(&path, [MODULE, &[0, 2, 1, b'x']].concat()).unwrap();
    let revised = key(dir.read().unwrap(), SPARK, "shaggy");
    assert_ne!(original, revised);
    assert_ne!(original.packages.0[0].revision(), revised.packages.0[0].revision());
    assert_ne!(original.packages.0[0].play, revised.packages.0[0].play);
    assert_eq!(original.packages.0[0].visual, revised.packages.0[0].visual);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn failed_reload_keeps_a_runnable_revision() {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let dir = Directory::new("reload");
    spark_files(&dir);
    let path = dir.0.join("a/fighter.wasm");
    fs::write(&path, MODULE).unwrap();
    let active = key(dir.read().unwrap(), SPARK, "shaggy");
    let run = |k: &PrepKey| crate::prepare::PrepareJob::headless(k.clone(), store.clone()).run().unwrap().world;
    let mut live = run(&active);
    let revision = active.packages.playing(&live);
    fs::write(&path, b"bad").unwrap();
    assert!(dir.read().is_err());
    // Simulate ordinary Lab restart from the pinned plan while the on-disk build is broken.
    let mut pinned = run(&active);
    for _ in 0..90 {
        live.step(&[InputState::default(); 2]);
        pinned.step(&[InputState::default(); 2]);
    }
    assert_eq!(active.packages.playing(&live), revision);
    assert_eq!(mvs_sim::state::hash_of(&live), mvs_sim::state::hash_of(&pinned));
    let reading = mvs_sim::package::script::inspect(&live, live.players[0]).unwrap();
    assert!(!reading.disabled && reading.calls > 0);
    assert_eq!(reading.words.len(), 18);
    fs::write(&path, [MODULE, &[0, 2, 1, b'x']].concat()).unwrap();
    let revised = key(dir.read().unwrap(), SPARK, "shaggy");
    let new = run(&revised);
    assert_ne!(revision, revised.packages.playing(&new));
    assert_eq!(mvs_sim::package::script::inspect(&new, new.players[0]).unwrap().words, &[0; 18]);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn unselected_catalog_preserves_beta_match() {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let folder = std::env::var_os("MVS_LAB_FIGHTERS").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/lab-fighters"),
        std::path::PathBuf::from,
    );
    let plan = Plan(Arc::default(), Arc::new(Catalog::scan(&folder, None).unwrap()));
    assert!(!plan.roster().is_empty());
    assert!(plan.0.is_empty());
    let start = |catalog| {
        let k = key(catalog, "shaggy", "rick");
        crate::prepare::PrepareJob::headless(k, store.clone()).run().unwrap().world
    };
    let mut clean = start(Plan::default());
    let mut installed = start(plan);
    let hash = mvs_sim::state::hash_of;
    assert_eq!(hash(&clean), hash(&installed));
    let mut evaded = false;
    for tick in 1..=600 {
        let mut inputs = [InputState::default(); 2];
        inputs[0].dodge = tick == 60;
        inputs[0].jump = tick % 150 == 110;
        inputs[0].attack = tick % 90 == 0;
        inputs[1].special = tick % 90 == 80;
        inputs[1].x = if tick % 120 < 25 { -1. } else { 0. };
        clean.step(&inputs);
        installed.step(&inputs);
        evaded |= clean.fighter(clean.players[0]).evade.evading;
        assert_eq!(hash(&clean), hash(&installed), "tick {tick}");
    }
    assert!(evaded, "the baseline fighter never entered its dodge");
}

#[test]
fn shared_inline_parts_match_the_expanded_split_move() {
    let dir = Directory::new("shared");
    dir.write("a", A, 500);
    let path = dir.0.join("a/fighter.toml");
    let header = fs::read_to_string(&path).unwrap();
    let moves =
        include_str!("../../../../examples/lab-fighters/cairn/moves/main.toml").replace("damage = 7", "damage = 4.25");
    let templates = r#"
[hit_properties.light]
damage=4.25
base=450
[cancel_groups]
repeat=[{target="Palm"}]
"#;
    let inline = moves
        .replace("damage = 4.25, base = 450", "properties = 'light'")
        .replace("target = \"Palm\"", "group = 'repeat'")
        .replace("[12, 21]", "['strike.end+4', 'link.start+9']")
        .replace("frames = 26", "frames = 'link.end+5'");
    fs::write(&path, format!("{header}{templates}{inline}")).unwrap();
    let first = dir.read().unwrap();
    fs::write(path, header).unwrap();
    fs::create_dir(dir.0.join("a/moves")).unwrap();
    fs::write(dir.0.join("a/moves/main.toml"), moves).unwrap();
    let split = dir.read().unwrap();
    assert_eq!(first, split);
}

#[test]
fn move_catalog_validation_and_identity() {
    let d = Directory::new("scripts");
    let source = include_str!("../../../../examples/lab-fighters/cairn/moves/main.toml");
    d.write("a", A, 500);
    fs::create_dir(d.0.join("a/moves")).unwrap();
    let script = d.0.join("a/moves/main.toml");
    assert!(d.read().unwrap_err().contains("expected at least one"));
    assert_eq!(discover(&d).roster().len(), 1);
    fs::write(&script, source).unwrap();
    let first = d.read().unwrap();
    fs::write(&script, source.replace("damage = 7", "damage = 8")).unwrap();
    assert_ne!(first, d.read().unwrap());
    for (bad, field) in [
        (source.replace("[4, 8]", "[7, 7]"), "windows.strike"),
        (source.replace("target = \"Palm\"", "target = \"missing\""), "target"),
        (source.replace("slot = \"FullBody\"", "slot = \"unknown\""), "slot"),
        (source.replace("damage = 7", "damage = -1"), "damage"),
        (source.replace("42]]", "-1]]"), "spheres"),
        (source.replace("frames = 26", "frames = 26\nguards = [\"ghost\"]"), "guards"),
        (source.replace("base = 450", "base = 450, actor = \"unknown\""), "actor"),
        (" ".repeat(1_048_577), "1 MiB"),
    ] {
        fs::write(&script, bad).unwrap();
        let err = d.read().unwrap_err();
        assert!((err.contains(A) || err.contains("moves/main.toml")) && err.contains(field), "{field}: {err}");
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn guest_attack_respects_dodge_lock_and_recovers_through_blend_out() {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let plan = Plan::read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/lab-fighters")).unwrap();
    let k = key(plan, "mod.example.squall", "shaggy");
    let mut start = k.bind(k.data(&store).unwrap(), &store).unwrap();
    let id = start.players[0];
    let idle = InputState::default();
    for _ in 0..90 {
        start.step(&[idle; 2]);
    }
    start.step(&[InputState { dodge: true, ..idle }, idle]);
    for (tick, accepted) in [(5, false), (17, true), (23, true)] {
        let mut w = start.clone();
        for _ in 1..tick {
            w.step(&[idle; 2]);
        }
        let m = w.fighter(id).montages.montage.as_ref().unwrap();
        assert_eq!(mvs_sim::package::dodge_clip(w.names.str(m.montage.name)), Some("dodge.spot"));
        w.step(&[InputState { attack: true, ..idle }, idle]);
        let m = w.fighter(id).montages.montage.as_ref().unwrap();
        assert_eq!(w.names.str(m.montage.name) == "@mod.example.squall.Sweep", accepted, "tick {tick}");
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn installed_example_opens_on_the_same_tick_for_every_roster() {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let plan = Plan::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/lab-fighters").as_path()).unwrap();
    let id = "mod.example.cairn";
    for opponent in [None, Some(id), Some("shaggy"), Some("rick")] {
        let mut k = key(plan.clone(), id, opponent.unwrap_or(id));
        if opponent.is_none() {
            k.setup.players.truncate(1);
        }
        let mut w = k.bind(k.data(&store).unwrap(), &store).unwrap();
        let mut inputs = vec![InputState::default(); w.players.len()];
        for _ in 0..90 {
            w.step(&inputs);
        }
        for tick in 0..10 {
            inputs[0].attack = tick == 0;
            w.step(&inputs);
            let fighter = w.fighter(w.players[0]);
            let current = fighter.montages.montage.as_ref().unwrap();
            assert_eq!(w.names.str(current.montage.name), "@mod.example.cairn.Palm");
            assert_eq!(!fighter.montages.active_hits.is_empty(), (4..8).contains(&tick), "{opponent:?} tick {tick}");
        }
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn installed_pip_inspector_tracks_rewind() {
    use mvs_sim::package::{Reading, inspect};
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let plan = Plan::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/lab-fighters").as_path()).unwrap();
    let k = key(plan, "mod.example.pip", "shaggy");
    let mut w = k.bind(k.data(&store).unwrap(), &store).unwrap();
    for _ in 0..90 {
        w.step(&[InputState::default(); 2]);
    }
    let f = w.players[0];
    assert!(inspect(&w, w.players[1]).is_empty());
    let saved = w.clone();
    assert!(inspect(&w, f).contains(&Reading::Guard { name: "empty", pass: true }));
    let guards = inspect(&w, f).into_iter().filter_map(|r| match r {
        Reading::Guard { name, .. } => Some(name),
        Reading::Slot { .. } => None,
    });
    let declared = ["empty", "arc", "bolt", "ready", "crouched", "free", "high", "held", "lower", "raise"];
    assert_eq!(guards.collect::<Vec<_>>(), declared);
    for i in 0..4 {
        w.step(&[InputState { attack: i == 0, ..Default::default() }, InputState::default()]);
    }
    assert!(inspect(&w, f).contains(&Reading::Guard { name: "held", pass: true }));
    // A trace load into the same bound roster must restore this hand too.
    let book = mvs_sim_trace::Book::new(&w.data);
    let frame = mvs_sim_trace::frame_of(&w, &book, &[InputState::default(); 2], &[]).frame;
    let mut loaded = saved.clone();
    let result = mvs_sim_trace::load_frame(&mut loaded, &book, &frame);
    assert!(!result.misses.iter().any(|m| m.contains("packageSlots")), "{:?}", result.misses);
    assert_eq!(inspect(&loaded, f), inspect(&w, f));
    w.clone_from(&saved);
    assert_eq!(inspect(&w, f), inspect(&saved, f));
    assert!(inspect(&w, f).contains(&Reading::Guard { name: "empty", pass: true }));
}

#[test]
#[ignore = "needs MVS_STORE"]
fn installed_prism_has_a_rewindable_meter() {
    use mvs_sim::package::script::display;
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let plan = Plan::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/lab-fighters").as_path()).unwrap();
    let k = key(plan, "mod.example.prism", "shaggy");
    let mut w = k.bind(k.data(&store).unwrap(), &store).unwrap();
    let a = w.players[0];
    let b = w.players[1];
    let empty = display(&w, a).unwrap();
    assert_eq!((empty.value, empty.max, empty.form), (0, 1000, 0));
    assert!(display(&w, b).is_none());
    for _ in 0..90 {
        w.step(&[InputState::default(); 2]);
    }
    let saved = w.clone();
    for (id, x, facing) in [(a, 0., 1.), (b, 94., -1.)] {
        let body = &mut w.fighter_mut(id).body;
        body.x = x;
        body.prev_x = x;
        body.facing_dir = facing;
    }
    for i in 0..45 {
        w.step(&[InputState { attack: i == 0, ..Default::default() }, InputState::default()]);
    }
    assert_eq!(display(&w, a).unwrap().value, 1000);
    w.step(&[InputState { special: true, ..Default::default() }, InputState::default()]);
    assert_ne!(display(&w, a).unwrap().form, 0);
    w.clone_from(&saved);
    assert_eq!(display(&w, a), Some(empty));
}

#[test]
fn rejects_forms_and_meters_outside_the_profile() {
    let dir = Directory::new("forms");
    let source = include_str!("../../../../examples/lab-fighters/prism/fighter.toml");
    fs::create_dir(dir.0.join("a/moves")).unwrap();
    fs::write(dir.0.join("a/moves/main.toml"), include_str!("../../../../examples/lab-fighters/prism/moves/main.toml"))
        .unwrap();
    fs::write(dir.0.join("a/fighter.wasm"), include_bytes!("../../../../examples/lab-fighters/prism/fighter.wasm"))
        .unwrap();
    for (field, from, to) in [
        ("script.forms[0]", "1.25", "0.5"),
        ("script.forms[0]", "1.6", "-1"),
        ("script.forms[0]", "1.6", "1000"),
        ("script.meter", "1000", "0"),
        ("unknown meter word", r#"word = "meter""#, r#"word = "missing""#),
    ] {
        fs::write(dir.0.join("a/fighter.toml"), source.replace(from, to)).unwrap();
        let why = dir.read().unwrap_err();
        assert!(why.contains(field), "{why}");
    }
}

#[test]
fn rig_and_wave_are_validated_and_pinned() {
    let dir = Directory::new("rivet");
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/lab-fighters");
    dir.example(&source, "rivet", &["fighter.glb", "fighter.wav"]);
    let initial = dir.read().unwrap();
    let wave = dir.0.join("a/fighter.wav");
    let mut bytes = fs::read(&wave).unwrap();
    bytes[100] ^= 1;
    fs::write(&wave, &bytes).unwrap();
    assert_ne!(initial, dir.read().unwrap());
    bytes[24] = 0;
    fs::write(&wave, &bytes).unwrap();
    assert!(dir.read().unwrap_err().contains("PCM16"));
    let file = dir.0.join("a/fighter.glb");
    fs::write(&file, b"invalid").unwrap();
    assert!(dir.read().unwrap_err().contains("binary glTF"));
    assert!(initial.rig("mod.example.rivet").is_some());
}

#[test]
fn embedded_texture_and_extra_sample_pin_the_revision() {
    let dir = Directory::new("squall");
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/lab-fighters");
    dir.example(&source, "squall", &["fighter.wasm", "fighter.glb", "fighter.wav", "fighter.1.wav"]);
    let initial = dir.read().unwrap();
    fs::copy(dir.0.join("a/fighter.wav"), dir.0.join("a/fighter.1.wav")).unwrap();
    assert_ne!(initial, dir.read().unwrap());
    let file = dir.0.join("a/fighter.glb");
    let mut bytes = fs::read(&file).unwrap();
    let png = bytes.windows(8).position(|v| v == b"\x89PNG\r\n\x1a\n").unwrap();
    bytes[png] = 0;
    fs::write(file, bytes).unwrap();
    assert!(dir.read().is_err());
}

fn discover(d: &Directory) -> Plan {
    Plan(Arc::default(), Arc::new(Catalog::scan(&d.0, None).unwrap()))
}

#[test]
fn broken_neighbors_do_not_hide_valid_fighters() {
    let dir = Directory::new("neighbors");
    dir.write("a", A, 500);
    fs::write(dir.0.join("b/fighter.toml"), "{").unwrap();
    fs::write(dir.0.join("Bad.json"), "{}").unwrap();
    let plan = discover(&dir);
    assert_eq!(plan.roster().len(), 1);
    assert_eq!(plan.warnings().len(), 2);
    assert!(plan.warnings().iter().any(|e| e.contains("fighter.toml:1:")));
    assert!(plan.select(&key(Plan::default(), A, "shaggy").setup).is_ok());
    assert!(dir.read().is_err());
    dir.write("b", B, 0);
    assert_eq!(discover(&dir).roster()[0].slug, A);
    dir.write("b", A, 500);
    assert!(discover(&dir).roster().is_empty());
}

#[test]
fn select_only_picked_assets_and_pin_until_deselected() {
    let dir = Directory::new("lazy");
    spark_files(&dir);
    dir.write("b", B, 500);
    let plan = discover(&dir);
    assert_eq!(plan.roster().len(), 2);
    assert!(plan.0.is_empty());
    let left = key(Plan::default(), B, "shaggy").setup;
    let both = key(Plan::default(), B, SPARK).setup;
    let first = plan.select(&left).unwrap();
    assert_eq!(first.0.len(), 1);
    assert!(first.select(&both).unwrap_err().contains("fighter.wasm"));
    fs::write(dir.0.join("a/fighter.wasm"), MODULE).unwrap();
    let second = first.select(&both).unwrap();
    assert!(Arc::ptr_eq(&first.0[0], second.0.iter().find(|e| e.id == B).unwrap()));
    fs::remove_file(dir.0.join("a/fighter.wasm")).unwrap();
    assert_eq!(second.select(&both).unwrap(), second);
    assert!(discover(&dir).select(&both).is_err());
    assert!(second.select(&left).unwrap().select(&both).is_err());
    dir.write("b", B, 650);
    assert!(plan.select(&left).unwrap_err().contains("manifest changed"));
}

#[test]
#[ignore = "needs MVS_STORE"]
fn failed_background_pick_keeps_the_reason_and_previous_revision() {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let dir = Directory::new("bad-pick");
    spark_files(&dir);
    dir.write("b", B, 500);
    let active = discover(&dir).select(&key(Plan::default(), B, "shaggy").setup).unwrap();
    let job = crate::prepare::PrepareJob::headless(key(active.clone(), SPARK, "shaggy"), store);
    let mut pending = crate::prepare::Pending::start(job);
    while !pending.is_ready() {
        std::thread::yield_now();
    }
    assert!(matches!(pending.take(), Some(Ok(None))));
    assert!(pending.package_error().unwrap().contains("fighter.wasm"));
    assert_eq!(pending.key.packages, active);
}

/// 64 of the largest pictures fit one fighter; the next is refused before it is decoded.
#[test]
fn pictures_are_bounded_together() {
    let path = std::env::temp_dir().join(format!("mvs-fighter-picture-{}.png", std::process::id()));
    let mut png = png::Encoder::new(fs::File::create(&path).unwrap(), 256, 256);
    png.set_color(png::ColorType::Rgba);
    png.write_header().unwrap().write_image_data(&vec![128; 256 * 256 * 4]).unwrap();
    let mut left = super::portrait::PICTURES;
    for _ in 0..64 {
        super::portrait::read_png(&path, &mut left).unwrap();
    }
    assert!(super::portrait::read_png(&path, &mut left).unwrap_err().contains("16 MiB"));
    fs::remove_file(path).unwrap();
}

#[test]
fn selected_pictures_follow_the_revision_even_after_a_catalog_scan() {
    let dir = Directory::new("pinned-pictures");
    dir.write("a", A, 500);
    dir.write("b", B, 500);
    let path = dir.0.join("a/fighter.portrait.png");
    let write = |shade| {
        let mut png = png::Encoder::new(fs::File::create(&path).unwrap(), 1, 1);
        png.set_color(png::ColorType::Rgba);
        png.write_header().unwrap().write_image_data(&[shade; 4]).unwrap();
    };
    write(32);
    fs::copy(&path, dir.0.join("b/fighter.portrait.png")).unwrap();
    let picker = discover(&dir);
    let setup = key(Plan::default(), A, "shaggy").setup;
    write(96);
    let active = picker.select(&setup).unwrap();
    let pinned = active.portraits();
    assert_ne!(pinned[A], picker.portraits()[A]);
    assert_eq!(pinned[B], picker.portraits()[B]);
    write(128);
    assert_eq!(active.select(&setup).unwrap().portraits()[A], pinned[A]);
    let changed = picker.select(&setup).unwrap();
    assert_ne!(changed.portraits()[A], pinned[A]);
    assert_ne!(changed.0[0].visual, active.0[0].visual);
    assert_eq!(changed.0[0].play, active.0[0].play);
    fs::remove_file(&path).unwrap();
    let missing = picker.select(&setup).unwrap().portraits();
    assert!(!missing.contains_key(A));
    assert_eq!(missing[B], pinned[B]);
}

#[test]
fn catalog_reserves_roster_tiles_and_skips_optional_art_that_does_not_fit() {
    let dir = Directory::new("picture-limit");
    for (folder, id, size) in [("a", A, 2), ("b", B, 1)] {
        let root = dir.0.join(folder);
        fs::write(
            root.join("fighter.toml"),
            format!("format=2\nid='{id}'\nversion=1\nname='Test'\nsimulation=1\ndefault_skin={{icon='1'}}\n"),
        )
        .unwrap();
        for (file, width) in [("fighter.portrait.png", 1), ("fighter.1.png", size)] {
            let mut png = png::Encoder::new(fs::File::create(root.join(file)).unwrap(), width, width);
            png.set_color(png::ColorType::Rgba);
            png.write_header().unwrap().write_image_data(&vec![128; (width * width * 4) as usize]).unwrap();
        }
    }
    let index = Catalog::scan_with_picture_budget(&dir.0, 12).unwrap();
    assert_eq!(index.rows.len(), 2);
    assert_eq!(index.warnings.len(), 1);
    assert!(index.warnings[0].contains(A));
    assert!(index.portraits.contains_key(A) && index.portraits.contains_key(B));
    assert!(!index.portraits.contains_key(&format!("{A}#1")));
    assert!(index.portraits.contains_key(&format!("{B}#1")));
}

#[test]
fn portrait_is_optional_bounded_and_independent_of_the_fighter() {
    let dir = Directory::new("portraits");
    spark_files(&dir); // No Wasm. Discovery must still be able to paint the tile.
    let path = dir.0.join("a/fighter.portrait.png");
    assert!(discover(&dir).portraits().is_empty());
    let write = |size: u32| {
        let mut png = png::Encoder::new(fs::File::create(&path).unwrap(), size, size);
        png.set_color(png::ColorType::Rgba);
        png.write_header().unwrap().write_image_data(&vec![128; (size * size * 4) as usize]).unwrap();
    };
    write(256);
    let picker = discover(&dir);
    assert!(picker.0.is_empty());
    assert!(picker.portraits().contains_key(SPARK));
    write(257);
    for bytes in [None, Some(vec![0; 512 * 1024 + 1]), Some(vec![1; 12])] {
        if let Some(bytes) = bytes {
            fs::write(&path, bytes).unwrap();
        }
        let bad = discover(&dir);
        assert!(bad.portraits().is_empty());
        assert_eq!(bad.roster()[0].slug, SPARK);
        assert!(bad.warnings()[0].contains("fighter.portrait.png"));
    }
}
