use super::*;
use serde_json::json;

fn model() -> Model {
    let m = json!({
        "mesh":"hero",
        "materials":{
            "red":["$asset/r"],"blue":["$asset/b"],"local":["$asset/l"],
            "menu":["$asset/m"],"skinned":[true]
        }
    });
    serde_json::from_value(json!({
        "default":"base",
        "meshes":{"hero":"$asset/body","alt":"$asset/other"},
        "clips":{"idle":"$asset/clips/idle"},
        "skins":{
            "base":{"body":m,"parts":{"Hat":m}},
            "other":{"body":{"mesh":"alt","materials":m["materials"]}}
        },
        "armor":{"Hat":"primary"},
        "actors":{
            "held":{"mesh":"hero","materials":["$asset/l"]},
            "other.held":{"mesh":"alt","materials":["$asset/m"]}
        }
    }))
    .unwrap()
}

#[test]
fn models_are_closed_over_local_assets_and_declared_parts() {
    let m = model();
    m.validate().unwrap();
    assert_eq!(m.default_skin(), "base");
    assert_eq!(m.skins().collect::<Vec<_>>(), ["base", "other"]);
    for bad in ["/Game/Body", "$asset/../body", "$asset//body", "$asset/a?ctx=other", "$asset/"] {
        let mut m = m.clone();
        m.meshes["hero"] = bad.into();
        assert!(m.validate().is_err(), "{bad}");
    }
    let mut m = m;
    m.armor.insert("Boots".into(), Armor::Receive);
    assert!(m.validate().is_err());
}

#[test]
fn every_costume_and_prop_binds_each_material_slot() {
    let mut m = model();
    m.skins["other"].body.materials.red.clear();
    assert!(m.validate().is_err());
    let mut m = model();
    m.actors["other.held"].variants.insert("blue".into(), vec!["/Game/Material".into()]);
    assert!(m.validate().is_err());
    let mut m = model();
    m.skins["base"].parts["Hat"].mesh = "missing".into();
    assert!(m.validate().is_err());
    let mut v = serde_json::to_value(model()).unwrap();
    v["skins"]["base"]["body"]["shader"] = json!("foreign");
    assert!(serde_json::from_value::<Model>(v).is_err());
}

#[cfg(feature = "package-parity")]
#[test]
#[ignore = "needs MVS_STORE"]
fn concurrent_revisions_select_their_own_mesh_materials_and_props() {
    use crate::skins::{FighterDraws, Variant, skin_of};
    let store = Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let native = mvs_data::char_data(&store, "shaggy").unwrap();
    let draws = FighterDraws::load(&store, &native.key).unwrap();
    let make = |revision| {
        let mut d = (*native).clone();
        d.key = "mod.test.demo".into();
        let mut assets = Cosmetics::new(&d.key, &[revision; 32]).unwrap();
        let mut aliases = Map::<String>::new();
        let mut m = Model::project(&d, &draws, |kind, path| {
            let next = format!("asset{}", aliases.len());
            aliases
                .entry(format!("{kind}:{path}"))
                .or_insert_with(|| {
                    assets.alias(&store, kind, &next, path).unwrap();
                    format!("$asset/{next}")
                })
                .clone()
        });
        let held = m.actors["Sandwich"].clone();
        m.actors.insert(format!("{}.item", m.default), held);
        m.actors.insert("item".into(), m.actors["ScoobySnack"].clone());
        d.fighter.components.pawn.clear();
        m.apply(&mut d, &mut assets, &store).unwrap();
        let dr = FighterDraws::shared_for(&store, &d).unwrap();
        let skin = skin_of(&d.fighter, &dr, None).unwrap();
        let mat = dr.set(&skin.name, "", Variant::Blue).unwrap()[0].clone().unwrap();
        let prop = dr.skin_actor(&skin.name, "item", None).unwrap().0;
        assert_ne!(prop, dr.skin_actor("other", "item", None).unwrap().0);
        assert_eq!(MeshInfo::shared(&store, &skin.mesh).unwrap().path, skin.mesh);
        assert_eq!(skin.part_tags, [Some("shirt".into())]);
        (assets, [skin.mesh, mat, prop], std::sync::Arc::downgrade(&dr))
    };
    let (a, first, draws_a) = make(1);
    let (b, second, draws_b) = make(2);
    for (i, kind) in ["mesh", "material", "mesh"].into_iter().enumerate() {
        assert_ne!(first[i], second[i]);
        assert!(a.source(kind, &first[i]).is_some());
        assert_eq!(a.source(kind, &first[i]), b.source(kind, &second[i]));
    }
    assert!(draws_a.upgrade().is_some() && draws_b.upgrade().is_some());
    store.cache().trim(0);
    assert!(draws_a.upgrade().is_none() && draws_b.upgrade().is_none());
}
