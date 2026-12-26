//! A menu opens just its selected skin, without a world or another
//! fighter's preview in the catalog.
use mvs_render::menuscene::{
    format::{LevelName, SceneData, SceneMontage, load_level, load_preview},
    package::Loaded,
};
use mvs_store::Store;
use mvs_view::PreviewView;

fn same_animation(actual: &SceneMontage, expected: &SceneMontage) {
    assert_eq!(actual.name, expected.name);
    assert_eq!(actual.length, expected.length);
    assert_eq!(actual.sections, expected.sections, "{}", expected.name);
    assert_eq!(actual.segments, expected.segments, "{}", expected.name);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn package_previews_and_podium_use_the_selected_skin() {
    let store = Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let dir = super::fixture::presented("presentation-menu", &store);
    // This role needs its package-qualified simulation class even when
    // opening the preview directly, before a match has ever been created.
    let folder = dir.0.join("a");
    let simulation = folder.join("simulation.json");
    let presentation = folder.join("presentation.json");
    let mut sim: serde_json::Value = serde_json::from_slice(&std::fs::read(&simulation).unwrap()).unwrap();
    let mut view: serde_json::Value = serde_json::from_slice(&std::fs::read(&presentation).unwrap()).unwrap();
    sim["objects"]["bodies"]["@satchel"] = serde_json::json!({
        "settings":{"BlastRadius":240,"MaxKnockBackY":350,"MaxKnockBackZ":450,
            "GravityIncrementRate":0.1,"TerminalVelocity":-2000,"GravityIncrementValue":-35,
            "HitBoxDamage":{"Damage":1}},
        "components":{"radius":25,"attach_radius":30,"hurt_radius":20,"exit_radius":24,
            "root_scale":2,"attach_scale":0.5}
    });
    view["view"]["actors"]["@satchel"] = serde_json::json!({"draw":"Sandwich"});
    std::fs::write(simulation, serde_json::to_vec(&sim).unwrap()).unwrap();
    std::fs::write(presentation, serde_json::to_vec(&view).unwrap()).unwrap();
    let plan = dir.read().unwrap();
    let entry = plan.0[0].clone();
    let cd = entry.draw_data(&store).unwrap();
    let p = entry.presentation.as_ref().unwrap();
    let SceneData::Podium(scene) = load_level(&store, LevelName::Podium).unwrap().data else { panic!() };
    let podium = &scene.fighters["shaggy"];
    let skins = cd.fighter.skins.as_ref().unwrap();
    assert!(skins.len() > 1);
    for id in skins.keys() {
        let pick = if id == &cd.fighter.skin.name { "" } else { id.as_str() };
        let view = PreviewView::package(&store, cd.clone(), pick, &p.view, entry.clone()).unwrap();
        assert_eq!(&view.skin, id);
        let Loaded::Model(model) = Loaded::modeled(view, &cd, &p.menu).unwrap() else { panic!() };
        let (actual, victory, defeat) = model.scenes();
        let expected = load_preview(&store, "shaggy", pick).unwrap();
        assert_eq!(actual.skin, expected.skin);
        assert_eq!(actual.rig, expected.rig);
        assert_eq!(actual.mirror_when, expected.mirror_when);
        assert_eq!(actual.lights, expected.lights);
        for (key, placement) in expected.placements {
            assert_eq!(actual.placements[&key], placement, "{id} {key}");
        }
        if let Some(idle) = expected.preview_idle {
            same_animation(actual.preview_idle.as_ref().unwrap(), &idle);
        }
        if let Some(home) = expected.homescreen_idle {
            same_animation(actual.homescreen_idle.as_ref().unwrap(), &home);
        }
        let result = if pick.is_empty() { &podium.default } else { &podium.skins.as_ref().unwrap()[pick] };
        same_animation(victory, &result.victory);
        same_animation(defeat, &result.defeat);
    }
}
