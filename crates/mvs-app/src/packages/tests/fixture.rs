//! Project the developer's import into a temporary package for the presentation tests.
//! Only the writer reads the source fighter. The package names individual assets in the store.
mod actors;
mod view;

use super::{A, Directory, reference_folder};
use mvs_store::Store;
use mvs_view::skins::{FighterDraws, Model};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path, sync::Arc};

pub(super) fn presented(name: &str, store: &Store) -> Directory {
    let dir = reference_folder(name, store);
    write_presentation(&dir.0.join("a"), store);
    dir
}

// The skin table contains overrides only. The podium has the resolved montage names.
fn podium_montages(store: &Store, data: &mut mvs_data::CharData) {
    use mvs_render::menuscene::format::{LevelName, SceneData, load_level};
    let SceneData::Podium(scene) = load_level(store, LevelName::Podium).unwrap().data else {
        panic!("missing podium");
    };
    let podium = &scene.fighters[&data.key];
    for (id, skin) in data.fighter.skins.as_mut().unwrap() {
        let look = if id == &podium.default.skin { &podium.default } else { &podium.skins.as_ref().unwrap()[id] };
        for (binding, name) in
            [(&mut skin.victory_montage, &look.victory.name), (&mut skin.defeat_montage, &look.defeat.name)]
        {
            assert!(data.fighter.montages.contains_key(name), "missing podium montage {name}");
            assert_eq!(binding.get_or_insert_with(|| name.clone()), name);
        }
    }
}

fn write_presentation(folder: &Path, store: &Store) {
    let game = mvs_data::GameData::load(store, &["shaggy"], "trainingroomsmall").unwrap();
    let anchors = ["Bottom", "Top"].map(|which| crate::run::widget_z(&game, "shaggy", which));
    let bundle = mvs_ui::bundle::Bundle::load(store, "hud").unwrap();
    let mut data = game.chars["shaggy"].clone();
    podium_montages(store, Arc::make_mut(&mut data));
    let mut rigs = BTreeMap::new();
    let source = Arc::make_mut(&mut data);
    for (id, skin) in source.fighter.skins.as_mut().unwrap() {
        let pick = if id == &source.fighter.skin.name { "" } else { id.as_str() };
        let entry = mvs_render::menuscene::format::load_preview(store, &source.key, pick).unwrap();
        skin.lighting = Some(entry.rig.clone());
        rigs.insert(entry.rig, json!({"mirror_when":entry.mirror_when,"lights":entry.lights}));
    }
    let draws = FighterDraws::load(store, &data.key).unwrap();
    let mut aliases = BTreeMap::new();
    let model = Model::project(&data, &draws, |kind, path| {
        let next = aliases.len();
        let local = aliases.entry((kind.to_owned(), path.to_owned())).or_insert_with(|| format!("{kind}/{next}"));
        format!("$asset/{local}")
    });
    let assets = aliases
        .into_iter()
        .map(|((kind, source), local)| json!({"kind": kind, "source": source, "local": local}))
        .collect::<Vec<_>>();
    let mut view = view::project(&data, store);
    view["actors"] = actors::project(&data, store);
    let presentation = json!({
        "assets": assets,
        "model": model,
        "menu":{"rigs":rigs},
        "view": view,
        "effects": mvs_render::fx::PackageEffects::project(&data),
        "hud": {"enraged": true, "anchors": anchors, "portrait_material": bundle.portraits["shaggy"]}
    });
    fs::write(folder.join("presentation.json"), serde_json::to_vec(&presentation).unwrap()).unwrap();

    let path = folder.join("fighter.toml");
    let mut header = fs::read_to_string(&path).unwrap().parse::<toml::Table>().unwrap();
    assert_eq!(header["id"].as_str(), Some(A));
    let costumes = data
        .fighter
        .skins
        .as_ref()
        .unwrap()
        .keys()
        .filter(|&id| id != &data.fighter.skin.name)
        .map(|id| {
            assert!(draws.look(id).is_some(), "missing look for {id}");
            toml::Value::try_from(json!({"id": id, "name": id})).unwrap()
        })
        .collect();
    header.insert("costumes".into(), toml::Value::Array(costumes));
    header.insert("presentation".into(), toml::Value::Integer(1));
    fs::write(path, toml::to_string(&header).unwrap()).unwrap();
}

#[test]
#[ignore = "needs MVS_STORE"]
fn presentation_changes_the_visual_digest_and_revision_only() {
    let store = Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let dir = reference_folder("presentation-digests", &store);
    let folder = dir.0.join("a");
    let before = dir.read().unwrap();
    write_presentation(&folder, &store);
    let after = dir.read().unwrap();
    let a = &before.0[0];
    let b = &after.0[0];
    assert_eq!(a.play, b.play);
    assert_ne!(a.visual, b.visual);
    assert_ne!(a.digest, b.digest);
    let report = crate::packages::preflight::report(&dir.0);
    assert_eq!(report["ok"], true, "{report}");
    assert_eq!(report["packages"][0]["revision"], b.revision());
    assert_eq!(report["packages"][0]["presentation"]["skins"], 5);
    assert!(report["packages"][0]["presentation"]["imports"].as_u64().unwrap() > 0);

    // Loading the view may install draw paths but must not affect a single simulation tick.
    let load = |plan| {
        let k = super::key(plan, A, "shaggy");
        k.bind(k.data(&store).unwrap(), &store).unwrap()
    };
    let (mut simple, mut presented) = (load(before.clone()), load(after.clone()));
    let hash = mvs_sim::state::hash_of;
    assert_eq!(hash(&simple), hash(&presented));
    for tick in 0..360 {
        let mut input = [mvs_sim::InputState::default(); 2];
        input[0].attack = (120..150).contains(&tick);
        input[0].special = (220..275).contains(&tick);
        simple.step(&input);
        presented.step(&input);
        assert_eq!(hash(&simple), hash(&presented), "cosmetic changes altered tick {tick}");
    }

    // Hash the file itself, including bytes that disappear in a JSON round trip.
    let path = folder.join("presentation.json");
    let mut bytes = fs::read(&path).unwrap();
    bytes.push(b'\n');
    fs::write(&path, bytes).unwrap();
    let edited = dir.read().unwrap();
    let c = &edited.0[0];
    assert_eq!(b.play, c.play);
    assert_ne!(b.visual, c.visual);
    assert_ne!(b.digest, c.digest);

    fs::remove_file(path).unwrap();
    let error = dir.read().unwrap_err();
    assert!(error.contains("presentation.json"), "{error}");
}

#[test]
#[ignore = "needs MVS_STORE"]
fn presentation_requires_declared_assets_and_real_sources() {
    let store = Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let dir = presented("presentation-missing", &store);
    let path = dir.0.join("a/presentation.json");
    let mut doc: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();

    // Reject duplicate fields, aliases and unexpected keys before opening the store.
    let bytes = serde_json::to_string(&doc).unwrap();
    for field in [r#""view":{}"#, r#""inherits":"other""#] {
        let invalid = format!("{{{field},{}", &bytes[1..]);
        fs::write(&path, invalid).unwrap();
        let error = dir.read().unwrap_err();
        assert!(error.contains("presentation.json"), "{error}");
    }
    let alias = doc["assets"][0].clone();
    doc["assets"].as_array_mut().unwrap().push(alias);
    fs::write(&path, serde_json::to_vec(&doc).unwrap()).unwrap();
    assert!(dir.read().unwrap_err().contains("repeated"));
    doc["assets"].as_array_mut().unwrap().pop();

    // Missing logical references must be caught even without a store.
    let assets = doc["assets"].take();
    doc["assets"] = json!([]);
    fs::write(&path, serde_json::to_vec(&doc).unwrap()).unwrap();
    let error = dir.read().unwrap_err();
    assert!(error.contains("presentation"), "{error}");

    // The intro asks for the draw by name independently of the held prop.
    doc["assets"] = assets;
    let mut renamed = doc.clone();
    let draws = renamed["model"]["actors"].as_object_mut().unwrap();
    let item = draws.remove("Sandwich").unwrap();
    draws.insert("renamed".into(), item);
    for role in renamed["view"]["actors"].as_object_mut().unwrap().values_mut() {
        role["draw"] = json!("renamed");
    }
    fs::write(&path, serde_json::to_vec(&renamed).unwrap()).unwrap();
    let key = super::key(dir.read().unwrap(), A, "shaggy");
    let error = crate::prepare::PrepareJob::headless(key, store.clone()).run().unwrap_err();
    assert!(error.contains("missing montage mesh Sandwich"), "{error}");

    // A valid reference to a missing entry fails the real match load.
    let missing = "/Game/Test/Missing.Missing";
    doc["assets"][0]["source"] = json!(missing);
    fs::write(&path, serde_json::to_vec(&doc).unwrap()).unwrap();
    let key = super::key(dir.read().unwrap(), A, "shaggy");
    let error = crate::prepare::PrepareJob::headless(key, store).run().unwrap_err();
    assert!(error.contains(missing), "{error}");
}
