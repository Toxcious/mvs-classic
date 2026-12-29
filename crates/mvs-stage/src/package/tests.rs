//! A creator folder, a read-only included stage and the switches' identities.

use super::*;
use std::fs;

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("mvs-stage-{name}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn identity_is_not_a_folder_name_and_duplicates_have_no_winner() {
    let root = Scratch::new("catalog");
    let folder = root.0.join("My landing");
    landing(&folder, "landing", "Landing").unwrap();
    let stage = load(&folder).unwrap();
    assert_eq!(stage.files.len(), 2);
    assert_eq!(stage.map, "map_stage_landing");
    assert_eq!(stage.layout.stage_name(), "Custom_stage_landing");
    assert!(stage.layout.floor.box_spec().is_some() && !stage.layout.waypoints.is_empty());
    assert_eq!(stage.layout.base, "m011_largenoplat");
    assert!(stage.layout.hide.is_empty() && stage.layout.pieces.is_empty());
    assert_eq!(stage.layout.floor.half_extent, Some([480., 2528., 1040.]));
    assert_eq!(crate::map_name(&stage.layout.key), stage.map);
    let copy = root.0.join("Renamed");
    fs::rename(&folder, &copy).unwrap();
    assert_eq!(load(&copy).unwrap().revision, stage.revision);
    landing(&folder, "landing", "Another copy").unwrap();
    let inventory = scan(&root.0);
    assert_eq!(inventory.errors.len(), 2);
    assert_eq!(inventory.invalid, ["map_stage_landing"]);
    assert_eq!(inventory.stages.len(), 1);
    assert!(inventory.stages[0].included());
    assert!(landing(&root.0.join("bad"), "moonbridge", "Moonbridge").is_err());
}

#[test]
fn a_script_added_after_approval_is_rejected_before_compilation() {
    let root = Scratch::new("approval");
    let folder = root.0.join("Stage");
    landing(&folder, "landing", "Landing").unwrap();
    let before = load(&folder).unwrap();
    assert!(before.source_current());
    let file = folder.join(MANIFEST);
    let mut text = fs::read_to_string(&file).unwrap();
    text.push_str("\nlogic = 'logic.json'\n[script]\napi = 1\nmodule = 'stage.wasm'\n");
    fs::write(file, text).unwrap();
    fs::write(folder.join("logic.json"), "{}").unwrap();
    fs::write(folder.join("stage.wasm"), "invalid module").unwrap();
    assert!(!before.source_current());
    let checked = scan_for_play(&root.0, |_, _| true, |p| p.included() || p.revision == before.revision);
    assert!(checked.errors.is_empty());
    assert_eq!(checked.disabled, [before.map]);
    assert_eq!(checked.stages.len(), 1);
    let launcher = scan_with(&root.0, |_| false);
    assert!(launcher.stages.is_empty());
    assert_eq!(launcher.invalid, ["map_stage_landing"]);
    assert!(launcher.errors[0].1.contains("stage script"));
    fs::remove_file(folder.join("layout.json")).unwrap();
    let off = scan_for_play(&root.0, |_, _| false, |_| false);
    assert_eq!(off.disabled, ["map_custom_moonbridge", "map_stage_landing"]);
    assert!(off.stages.is_empty() && off.errors.is_empty());
}

#[test]
fn only_the_required_revision_changes() {
    let root = Scratch::new("revisions");
    let folder = root.0.join("Stage");
    landing(&folder, "landing", "Landing").unwrap();
    let original = load(&folder).unwrap();
    let path = folder.join("stage.toml");
    fs::write(&path, fs::read_to_string(&path).unwrap().replace("Landing", "Landing Two")).unwrap();
    let renamed = load(&folder).unwrap();
    assert_ne!(original.revision, renamed.revision);
    assert_eq!(original.digest, renamed.digest);
    let mut layout = renamed.layout.clone();
    layout.snowy = true;
    let path = folder.join("layout.json");
    fs::write(&path, serde_json::to_vec(&layout).unwrap()).unwrap();
    let snow = load(&folder).unwrap();
    assert_eq!(renamed.gameplay, snow.gameplay);
    assert_ne!(renamed.presentation, snow.presentation);
    assert_ne!(renamed.digest, snow.digest);
    layout.spawns[0].loc[1] += 10.0;
    fs::write(&path, serde_json::to_vec(&layout).unwrap()).unwrap();
    let moved = load(&folder).unwrap();
    assert_ne!(snow.gameplay, moved.gameplay);
    assert_eq!(snow.presentation, moved.presentation);
    assert_ne!(snow.digest, moved.digest);
}

#[test]
fn blank_and_original_art_are_pinned_to_the_presentation() {
    let root = Scratch::new("author-art");
    let folder = root.0.join("Stage");
    blank(&folder, "aurora", "Aurora").unwrap();
    let scene = folder.join("scene.json");
    let mut recipe = serde_json::json!({
        "version":1,
        "nodes":[{"id":"block","half":[10,20,30]}],
        "pbr":{"sign":{"baseColorMap":"sign.png"}},
        "particles":[{"shape":"glow","at":[0,0,50],"rate":1,"lifetime":1,"size":[1,2],"color":[1,1,1,1]}]
    });
    fs::write(&scene, recipe.to_string()).unwrap();
    assert!(load(&folder).is_err());
    let image = |color| {
        let file = fs::File::create(folder.join("sign.png")).unwrap();
        let mut encoder = png::Encoder::new(file, 1, 1);
        encoder.set_color(png::ColorType::Rgb);
        encoder.write_header().unwrap().write_image_data(&[color, 12, 35]).unwrap();
    };
    image(13);
    let first = load(&folder).unwrap();
    assert!(first.scene.as_ref().unwrap().used_materials.is_empty());
    assert!(first.files.contains_key("sign.png"));
    recipe["nodes"][0]["material"] = "sign".into();
    fs::write(&scene, recipe.to_string()).unwrap();
    let sign = load(&folder).unwrap();
    let catalog = scan_for_play(&root.0, |_, _| true, |p| p.revision == sign.revision);
    let menu = &catalog.stages[0];
    assert_eq!(menu.digest, sign.digest);
    assert!(menu.files.is_empty() && menu.resident().is_none());
    let active = menu.acquire().unwrap().unwrap();
    assert_eq!(active.files, sign.files);
    let lease = Arc::downgrade(&active);
    image(21);
    assert!(Arc::ptr_eq(&active, &menu.acquire().unwrap().unwrap()));
    assert!(!menu.source_current());
    drop(active);
    assert!(lease.upgrade().is_none());
    assert!(menu.acquire().is_err());
    let changed = load(&folder).unwrap();
    assert_eq!(changed.gameplay, sign.gameplay);
    assert_ne!(changed.presentation, sign.presentation);
    assert!(!sign.source_current());
    let mut layout = changed.layout.clone();
    layout.blank = false;
    fs::write(folder.join("layout.json"), serde_json::to_vec(&layout).unwrap()).unwrap();
    let inherited = load(&folder).unwrap();
    assert_eq!(changed.gameplay, inherited.gameplay);
    assert_ne!(changed.presentation, inherited.presentation);
    recipe["particles"][0]["object"] = "missing_lift".into();
    fs::write(&scene, recipe.to_string()).unwrap();
    assert!(load(&folder).is_err());
}

#[test]
fn include_uses_checked_bytes_and_stays_inside_the_package() {
    let root = Scratch::new("sources");
    let folder = root.0.join("Stage");
    landing(&folder, "landing", "Landing").unwrap();
    let old = load(&folder).unwrap();
    let file = folder.join("layout.json");
    let deck = folder.join("deck.json");
    fs::rename(&file, &deck).unwrap();
    fs::write(&file, r#"{"$include":"deck.json"}"#).unwrap();
    let split = load(&folder).unwrap();
    assert_eq!(split.digest, old.digest);
    assert_eq!(split.files.len(), 3);
    fs::write(&file, r#"{"$include":"../outside.json","\u0024include":"deck.json"}"#).unwrap();
    assert!(load(&folder).is_err());
    fs::write(&file, r#"{"$include":"deck.json"}"#).unwrap();
    fs::write(&deck, r#"{"$include":"layout.json"}"#).unwrap();
    assert!(load(&folder).is_err());
    fs::write(root.0.join("outside.json"), &old.files["layout.json"]).unwrap();
    fs::write(&deck, r#"{"$include":"../outside.json"}"#).unwrap();
    assert!(load(&folder).is_err());
    fs::write(&deck, &old.files["layout.json"]).unwrap();
    fs::write(folder.join("fighter.toml"), "").unwrap();
    assert!(load(&folder).is_err());
}

#[test]
fn malformed_vectors_are_rejected_before_composition() {
    let root = Scratch::new("bounds");
    let folder = root.0.join("Stage");
    landing(&folder, "landing", "Landing").unwrap();
    let valid = load(&folder).unwrap();
    for path in ["/spawns/0/loc", "/respawns/0/loc", "/waypoints/0/loc", "/blast/CollisionComp/z"] {
        let mut layout = serde_json::to_value(&valid.layout).unwrap();
        *layout.pointer_mut(path).unwrap() = serde_json::json!([]);
        fs::write(folder.join("layout.json"), serde_json::to_vec(&layout).unwrap()).unwrap();
        assert!(load(&folder).is_err(), "{path}");
    }
}

#[test]
fn recursive_and_oversized_input_is_refused_before_allocation() {
    for path in ["../x.json", "x/../y.json", "a\\b.json", "X:/x.json", "x.js", "NUL.json", "a//b.json"] {
        assert!(file_limit(path).is_none(), "{path}");
    }
    let root = Scratch::new("limits");
    let folder = root.0.join("Stage");
    landing(&folder, "landing", "Landing").unwrap();
    let file = folder.join("layout.json");
    fs::write(&file, "[".repeat(10_000)).unwrap();
    assert!(load(&folder).unwrap_err().contains("48 levels"));
    fs::write(&file, format!("[{}0]", "0,".repeat(32_768))).unwrap();
    assert!(load(&folder).unwrap_err().contains("32,768"));
    let header = folder.join("stage.toml");
    fs::write(header, format!("format = {}0", "{a.b.c=[".repeat(1000))).unwrap();
    assert!(id(&folder).is_err());
}

#[test]
fn editable_copy_preserves_bridge_content_but_cannot_claim_its_identity() {
    let original = Layout::read(crate::SHIPPED_FILES[0]).unwrap();
    assert_eq!(serde_json::to_vec(&original).unwrap(), serde_json::to_vec(&included().layout).unwrap());
    let root = Scratch::new("copy");
    let folder = editable_copy(&root.0, "my_bridge").unwrap();
    let copy = load(&folder).unwrap();
    assert!(!copy.included());
    assert_eq!(copy.map, "map_stage_my_bridge");
    assert_eq!(copy.layout.base, "m011");
    assert!(folder.join("geometry.json").is_file());
    assert_eq!(copy.files["geometry.json"], included().files["geometry.json"]);
    assert_eq!(copy.presentation, included().presentation);
    assert_eq!(copy.gameplay, included().gameplay);
    assert!(editable_copy(&root.0, "my_bridge").is_err());
    assert!(editable_copy(&root.0, "../escape").is_err());
}

#[test]
fn playback_keeps_only_its_checked_revision_without_activating_it() {
    let root = Scratch::new("replay");
    let folder = root.0.join("saved");
    crate::logic::make_switchyard(&folder, "yard_history", "Previous").unwrap();
    let stage = load(&folder).unwrap();
    assert!(matches_digest(&stage.gameplay, &stage.presentation, &stage.digest));
    assert!(!matches_digest(&stage.presentation, &stage.gameplay, &stage.digest));
    verify_copy(&folder, &stage).unwrap();
    assert!(replay(&folder, "map_stage_other", &stage.digest, &stage.layout.base).is_err());
    assert!(replay(&folder, &stage.map, &stage.digest, "different").is_err());
    let pinned = replay(&folder, &stage.map, &stage.digest, &stage.layout.base).unwrap();
    let lease = Arc::downgrade(pinned.replay.as_ref().unwrap());
    assert_eq!(for_layout(&pinned).unwrap().digest, stage.digest);
    let data = crate::compose_stage(&crate::tests::base(), &[], &pinned, &|_| None).unwrap().data;
    assert_eq!(data.name, stage.layout.stage_name());
    assert!(for_stage(&data).unwrap().program.is_some());
    let restored: Layout = serde_json::from_slice(&serde_json::to_vec(pinned.as_ref()).unwrap()).unwrap();
    assert!(restored.replay.is_none());
    assert!(find(&stage.map).is_none());
    assert!(crate::layout_of_map(&stage.map).is_none());
    drop(pinned);
    let mut changed = stage.layout.clone();
    changed.snowy = !changed.snowy;
    fs::write(folder.join(LAYOUT), serde_json::to_vec(&changed).unwrap()).unwrap();
    assert!(verify_copy(&folder, &stage).is_err());
    assert!(replay(&folder, &stage.map, &stage.digest, &stage.layout.base).is_err());
    assert_eq!(for_stage(&data).unwrap().digest, stage.digest);
    let restored: mvs_data::stage::StageData = serde_json::from_slice(&serde_json::to_vec(&data).unwrap()).unwrap();
    assert!(for_stage(&restored).is_none());
    drop(data);
    assert!(lease.upgrade().is_none());
}
