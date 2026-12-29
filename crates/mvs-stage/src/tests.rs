use super::*;
use mvs_data::StageData;

/// A base stage with the fields a stage data needs and one platform, its own floor and edges.
pub(crate) fn base() -> StageData {
    serde_json::from_value(serde_json::json!({
        "name": "Map_Base", "units": "cm", "meshes": [], "materials": {},
        "spawns": [], "respawns": [], "waypoints": [], "lights": [],
        "floor": { "center": [0, 0, -1000], "halfExtent": [500, 2000, 1000], "top": 0, "profile": "Floor",
            "tags": ["TraceEdges"] },
        "platforms": [{ "name": "P", "center": [0, 0, 600], "halfExtent": [300, 400, 10], "top": 610,
            "y": [-400, 400], "z": [590, 610] }],
        "edges": [{ "owner": "Floor2", "cls": "StaticMeshActor", "loc": [0, 0, 0], "every": false, "tag": "None",
            "points": [[1, 1]] }],
        "queryBodies": [{ "name": "Q", "center": [0, 0, 0], "halfExtent": [1, 1, 1], "profile": "Custom",
            "objectType": "Portal" }],
        "postProcess": [],
        "skyLight": { "cubemap": "", "intensity": 1, "color": [1, 1, 1], "lowerHemisphere": [0, 0, 0] },
        "blastBoxes": {}, "camera": { "CameraFOV": 26 }, "cameraCenter": [9000, 0, 1000],
        "blastBoxCorners": { "topLeft": [0, 0], "bottomRight": [0, 0] }
    }))
    .expect("the base")
}

/// Every start the team styles need, at z 200.
fn starts(prefix: &str) -> serde_json::Value {
    let list: Vec<serde_json::Value> = (1..=4)
        .map(|k| {
            serde_json::json!({ "tag": format!("{prefix}{k}"), "tags": ["1v1", "2v2", "FreeForAll"],
                "loc": [0, 100 * k, 200], "yaw": -90 })
        })
        .collect();
    serde_json::Value::Array(list)
}

/// A layout over the base: one slab copied from the base's instance `Slab` at scale (1, 2, 1) drawing the platform
/// `S`, whose box is the slab's top 20 cm; a parked floor; the blast box.
fn layout() -> serde_json::Value {
    serde_json::json!({
        "key": "test", "base": "base", "hide": ["Slab"],
        "pieces": [{ "instance": "Slab", "loc": [-450, 100, 1000], "scale": [1, 2, 1], "light": "baked",
            "platform": "S" }],
        "floor": { "parked": true },
        "platforms": [{ "name": "S", "box": { "piece": "S.StaticMesh", "thickness": 20 } }],
        "blast": { "CollisionComp": { "center": [0, 0, 880], "halfExtent": [1000, 5000, 2400],
            "y": [-5000, 5000], "z": [-1520, 3280] } },
        "blastBoxCorners": { "topLeft": [4970, 3030], "bottomRight": [-4970, -1520] },
        "spawns": starts("Player"), "respawns": starts("Respawn"),
        "waypoints": [{ "name": "W", "loc": [0, 0, -3000], "position": 0, "edge": false, "recovery": 0 }],
        "items": [{ "origin": [0, 0, 1200], "extent": [100, 2000, 500] }]
    })
}

fn read(v: serde_json::Value) -> Layout {
    Layout::read(&v.to_string()).expect("the layout")
}

/// The slab's mesh: 280 deep, 438 across, its top 3.5 over its origin.
fn bounds(_: &Piece) -> Option<MeshBounds> {
    Some(MeshBounds { origin: [0.0, 0.0, -151.5], extent: [280.0, 438.0, 155.0] })
}

#[test]
fn composes_the_map() {
    let l = read(layout());
    let c = compose_stage(&base(), &[], &l, &bounds).expect("composed");
    let d = &c.data;
    assert_eq!(d.name, "Custom_test");
    // the parked floor: 25000 under the lowest waypoint
    assert_eq!(d.floor.top, -3000.0 - PARK_DEPTH + PARK_HALF);
    assert_eq!(d.floor.profile.as_deref(), Some("Floor"));
    let p = &d.platforms.as_ref().expect("platforms")[0];
    assert_eq!(p.name, "S");
    // top: 1000 - 151.5 + 155; across: 100 +- 2 x 438
    assert_eq!(p.top, 1003.5);
    assert_eq!(p.y, [100.0 - 876.0, 100.0 + 876.0]);
    assert_eq!(p.z, [983.5, 1003.5]);
    let edges = d.edges.as_ref().expect("edges");
    assert_eq!(edges.len(), 1, "the base's floor edges gone, the platform's own");
    assert_eq!(edges[0].platform, Some(0));
    assert!(d.query_bodies.is_none());
    assert_eq!(d.blast_boxes.len(), 1);
    assert_eq!(c.spawn_areas.len(), 1);
    assert_eq!(c.spawn_areas[0].big_object_x, [0.0]);
}

#[test]
fn blank_uses_match_defaults_without_inheriting_the_level() {
    let mut b = base();
    b.meshes.push(mvs_data::stage::StageMesh {
        name: "wall".into(),
        shape: "box".into(),
        loc: vec![0.; 3],
        rot: vec![0.; 3],
        scale: vec![1.; 3],
        material: None,
    });
    b.post_process.push("tint".into());
    b.radial_lights = Some(Vec::new());
    let mut l = read(layout());
    l.base = BLANK_BASE.into();
    l.hide.clear();
    l.platforms.clear();
    l.pieces.clear();
    let normal = compose_stage(&b, &[], &l, &bounds).unwrap().data;
    assert_eq!(normal.meshes.len(), 1);
    let mut source = serde_json::to_value(&l).unwrap();
    assert!(source.get("blank").is_none());
    source.as_object_mut().unwrap().remove("base");
    assert!(Layout::read(&source.to_string()).is_err());
    source["blank"] = true.into();
    l = read(source);
    assert_eq!(l.base, BLANK_BASE);
    let empty = compose_stage(&b, &[], &l, &bounds).unwrap().data;
    assert!(empty.meshes.is_empty() && empty.post_process.is_empty() && empty.radial_lights.is_none());
    assert_eq!(empty.camera_center, b.camera_center);
    assert_eq!(empty.spawns.len(), 4);
    l.hide.push("wall".into());
    assert!(check(&l).is_err());
    l.hide.clear();
    l.base = "other_stage".into();
    assert!(check(&l).is_err());
}

#[test]
fn a_rotated_piece_s_box_holds_its_corners() {
    let p = Piece {
        stage: None,
        instance: "X".into(),
        mesh: None,
        name: None,
        loc: [0.0, 0.0, 0.0],
        rot: [0.0, 90.0, 0.0],
        scale: [1.0, 2.0, 1.0],
        light: Light::Movable,
        floating: false,
        platform: None,
    };
    let b = piece_box(&p, MeshBounds { origin: [0.0; 3], extent: [10.0, 20.0, 5.0] });
    // yaw 90 turns local Y (40 across, scaled) onto world X
    assert!((b.half[0] - 40.0).abs() < 1e-9 && (b.half[1] - 10.0).abs() < 1e-9, "{b:?}");
}

#[test]
fn refuses_more_than_32_platforms() {
    let mut v = layout();
    let list: Vec<serde_json::Value> = (0..33)
        .map(
            |i| serde_json::json!({ "name": format!("P{i}"), "box": { "center": [0, 0, 0], "halfExtent": [1, 1, 1] } }),
        )
        .collect();
    v["platforms"] = serde_json::Value::Array(list);
    v["pieces"] = serde_json::json!([]);
    assert_eq!(check(&read(v)), Err(LayoutError::TooManyPlatforms(33)));
}

#[test]
fn refuses_a_missing_start() {
    let mut v = layout();
    v["respawns"].as_array_mut().unwrap().retain(|s| s["tag"] != "Respawn3");
    assert_eq!(check(&read(v)), Err(LayoutError::NoStart { tag: "Respawn3".into(), style: "2v2" }));
}

#[test]
fn refuses_a_missing_blast_box() {
    let mut v = layout();
    v["blast"] = serde_json::json!({ "CollisionCompWarningBox": v["blast"]["CollisionComp"].clone() });
    assert_eq!(check(&read(v)), Err(LayoutError::NoBlastBox));
}

#[test]
fn refuses_a_baked_piece_of_another_stage() {
    let mut v = layout();
    v["pieces"][0]["stage"] = serde_json::json!("m008");
    let e = check(&read(v));
    assert_eq!(e, Err(LayoutError::BakedFromOtherStage { piece: "S.StaticMesh".into(), stage: "m008".into() }));
}

/// A mesh piece reads and checks with a name, movable, no instance or stage; it is never the base's moved in place,
/// and a piece with neither an instance nor a mesh is refused.
#[test]
fn a_mesh_piece_is_checked() {
    let with = |piece: serde_json::Value| {
        let mut v = layout();
        v["pieces"].as_array_mut().unwrap().push(piece);
        read(v)
    };
    let mesh = serde_json::json!({ "path": "/Game/Pine.Pine", "materials": ["/Game/Leaf.Leaf", "/Game/Bark.Bark"] });
    let good = serde_json::json!({ "mesh": mesh, "name": "Pine", "loc": [-2600, 1000, 0], "light": "movable" });
    let l = with(good.clone());
    check(&l).expect("a mesh piece");
    let p = &l.pieces[1];
    assert_eq!(p.mesh.as_ref().map(|m| m.materials.len()), Some(2));
    assert!(!l.moved_in_place(p));
    assert_eq!(l.piece_name(p), "Pine");
    let refused = |change: &dyn Fn(&mut serde_json::Value)| {
        let mut p = good.clone();
        change(&mut p);
        matches!(check(&with(p)), Err(LayoutError::Invalid(_)))
    };
    assert!(refused(&|p| p["light"] = serde_json::json!("baked")), "baked");
    assert!(refused(&|p| p["instance"] = serde_json::json!("Slab")), "an instance too");
    assert!(refused(&|p| p["stage"] = serde_json::json!("m010")), "a stage too");
    assert!(refused(&|p| _ = p.as_object_mut().unwrap().remove("name")), "no name");
    assert!(refused(&|p| p["mesh"]["materials"] = serde_json::json!([])), "no materials");
    assert!(refused(&|p| _ = p.as_object_mut().unwrap().remove("mesh")), "neither");
}

#[test]
fn refuses_unknown_fields() {
    let mut v = layout();
    v["rise"] = serde_json::json!(1);
    assert!(matches!(Layout::read(&v.to_string()), Err(LayoutError::Json(_))));
}

#[test]
fn the_base_s_look_stays() {
    let mut data_stage = base();
    data_stage.name = "Map_Base".into();
    let l = read(layout());
    let c = compose_stage(&data_stage, &[], &l, &bounds).expect("composed");
    assert_eq!(c.data.sky_light.intensity, 1.0, "the base's look stays");
}

/// The team styles here are the sim's.
#[test]
fn start_styles_are_the_sims() {
    let tags: Vec<&str> = START_STYLES.iter().map(|s| s.0).collect();
    assert_eq!(tags, mvs_sim::setup::START_TAGS);
}

/// The custom stages' name prefix is the sim's.
#[test]
fn the_prefix_is_the_sims() {
    assert_eq!(CUSTOM_PREFIX, mvs_sim::stages::statics::CUSTOM_PREFIX);
}

/// The platform tests' layout stays out of the game.
#[test]
fn rising_is_a_fixture_only() {
    let l = Layout::read(include_str!("../fixtures/rising.json")).expect("rising");
    check(&l).expect("rising");
    assert_eq!(l.key, "rising");
    assert!(layout_of_map("map_custom_rising").is_none());
    assert!(crate::is_gone_map("map_custom_rising"));
    assert!(!crate::is_gone_map("map_custom_moonbridge") && !crate::is_gone_map("map_m009"));
}

/// A new map over a base takes its blast box, starts, waypoints and item area, parks the floor and composes.
#[test]
fn a_starter_over_the_base_composes() {
    let mut b = base();
    let full = read(layout());
    b.blast_boxes = full.blast.clone();
    b.spawns = full.spawns.clone();
    b.respawns = full.respawns.clone();
    b.waypoints = full.waypoints.clone();
    let area = mvs_data::SpawnArea {
        level: "L".into(),
        actor: "A".into(),
        origin: vec![1.0, 2.0, 3.0],
        extent: vec![4.0, 5.0, 6.0],
        root: vec![1.0, 2.0, 3.0],
        big_object_x: vec![0.0],
    };
    let l = starter(&b, std::slice::from_ref(&area), "new", "base");
    assert_eq!((l.key.as_str(), l.base.as_str(), l.floor.parked), ("new", "base", true));
    assert!(l.pieces.is_empty() && l.platforms.is_empty() && l.hide.is_empty());
    assert_eq!(l.items[0].origin, [1.0, 2.0, 3.0]);
    let c = compose_stage(&b, &[area], &l, &bounds).expect("composed");
    assert!(c.data.platforms.is_none());
    assert_eq!(c.data.spawns.len(), 4);
}

/// A rise is copied to the platform's data; one that also moves, has no speed or height, or leaves its box outside
/// it is refused.
#[test]
fn a_rise_is_checked_and_kept() {
    let with = |rise: serde_json::Value, moving: bool| {
        let mut v = layout();
        v["platforms"][0]["rise"] = rise;
        if moving {
            v["platforms"][0]["moving"] =
                serde_json::json!({ "start": [0, 0, 0], "curves": [{ "d": [0, 0, 1], "duration": 1 }] });
        }
        compose_stage(&base(), &[], &read(v), &bounds).map(|c| c.data)
    };
    let rise = serde_json::json!({ "bottom": -1800, "top": 3700, "speed": 300 });
    let d = with(rise.clone(), false).expect("composed");
    let r = d.platforms.as_ref().unwrap()[0].rise.as_ref().expect("the rise kept");
    assert_eq!((r.bottom, r.top, r.speed), (-1800.0, 3700.0, 300.0));
    let invalid = |e: Result<_, LayoutError>| matches!(e, Err(LayoutError::Invalid(_)));
    assert!(invalid(with(rise, true)), "moves and rises");
    assert!(invalid(with(serde_json::json!({ "bottom": -1800, "top": 3700, "speed": 0 }), false)), "no speed");
    assert!(invalid(with(serde_json::json!({ "bottom": 3700, "top": -1800, "speed": 300 }), false)), "no height");
    assert!(invalid(with(serde_json::json!({ "bottom": 2000, "top": 3700, "speed": 300 }), false)), "outside");
}

/// Every shipped file reads and passes the check, its map found by name and its key once.
#[test]
fn the_shipped_layouts_read_and_pass() {
    let all = shipped();
    assert_eq!(all.len(), super::shipped::FILES.len(), "a shipped file that does not read");
    for l in &all {
        check(l).unwrap_or_else(|e| panic!("{}: {e}", l.key));
        let name = map_name(&l.key);
        assert!(is_custom_map(&name) && name.starts_with("map_"));
        assert_eq!(layout_of_map(&name).map(|x| x.key), Some(l.key.clone()));
        assert_eq!(all.iter().filter(|x| x.key == l.key).count(), 1, "{}: two layouts", l.key);
    }
    assert!(layout_of_map("map_m011").is_none());
    assert_eq!(fingerprint().is_empty(), all.is_empty());
}

/// Coral Cove's boxes are all given by hand (it composes with no mesh bounds, as the sim's tests compose it), its sea
/// reaches the stage data and its islands are its floor and solids.
#[test]
fn coral_composes_with_its_sea() {
    let l = Layout::read(include_str!("../fixtures/coral.json")).expect("coral");
    let c = compose_stage(&base(), &[], &l, &|_| None).expect("composed");
    let sea = c.data.sea.as_ref().expect("the sea");
    assert_eq!(sea.style, "tropical");
    assert!(sea.low < sea.high && sea.period > 0.0);
    assert!(!l.floor.parked, "the main island is the floor");
    assert_eq!(c.data.solids.as_ref().map(Vec::len), Some(5));
}

/// Frostfall Village's boxes are all given by hand; its pond is still icy water across its own span only, the ice a
/// solid whose top is at or just over the surface, over a floor of its own; the great pine is a mesh piece; its own
/// sky is snow.
#[test]
fn frost_composes_with_its_pond() {
    let l = Layout::read(include_str!("../fixtures/frost.json")).expect("frost");
    let c = compose_stage(&base(), &[], &l, &|_| None).expect("composed");
    let sea = c.data.sea.as_ref().expect("the pond");
    assert_eq!((sea.style.as_str(), sea.low, sea.period), ("ice", sea.high, 0.0));
    let [lo, hi] = sea.across.expect("the pond's span");
    let solid = |n: &str| c.data.solids.iter().flatten().find(|s| s.name == n).expect(n).clone();
    let (ice, bed) = (solid("PondIce"), solid("PondFloor"));
    let top = ice.center[2] + ice.half_extent[2];
    assert!(top >= sea.high && top - sea.high <= 40.0, "the ice's top {top} against the surface {}", sea.high);
    assert_eq!((ice.center[1] - ice.half_extent[1], ice.center[1] + ice.half_extent[1]), (lo, hi));
    assert!(bed.center[2] + bed.half_extent[2] < sea.low - 200.0, "the pond is deep");
    assert!(!l.floor.parked, "the square is the floor");
    assert!(l.pieces.iter().any(|p| p.mesh.is_some() && p.name.as_deref() == Some("GreatPine")));
    assert!(l.pieces.iter().all(|p| p.light == Light::Movable));
    assert_eq!((l.time.as_deref(), l.sky.as_deref()), (None, Some("snow")));
}

/// A layout's own shapes, lights and snow read and pass, and are written back only when given; an unknown entry, too
/// many rows, a flat shape or a light with no reach is refused.
#[test]
fn a_layouts_own_shapes_are_checked() {
    let mut v = layout();
    v["looks"] = serde_json::json!([
        { "entry": "StringLights", "center": [500, 0, -80], "u": [0, 1100, 0], "v": [0, 0, 80] },
        { "entry": "TreeDecor", "center": [-1800, 1000, 650], "u": [0, 650, 0], "v": [0, 0, 820],
            "params": [[300, 55, 11, 0.37], [-2600, 1000, -150, 1505], [560, 220, 0, 0]] },
    ]);
    v["lights"] = serde_json::json!([{ "at": [-1800, 1000, 650], "color": [4, 2.6, 1.3], "radius": 1400 }]);
    v["snowy"] = serde_json::json!(true);
    let l = read(v.clone());
    assert_eq!(check(&l), Ok(()));
    assert_eq!(l.looks[1].params[1], [-2600.0, 1000.0, -150.0, 1505.0]);
    assert!(l.snowy);
    let plain = serde_json::to_string(&read(layout())).expect("written");
    assert!(!plain.contains("looks") && !plain.contains("lights") && !plain.contains("snowy"));
    let refused = |field: &str, k: usize, value: serde_json::Value| {
        let mut w = v.clone();
        w[field][k] = value;
        assert!(matches!(check(&read(w)), Err(LayoutError::Invalid(_))), "{field}");
    };
    refused("looks", 0, serde_json::json!({ "entry": "Tree", "center": [0, 0, 0], "u": [0, 1, 0], "v": [0, 0, 1] }));
    refused("looks", 0, serde_json::json!({ "entry": "Star", "center": [0, 0, 0], "u": [0, 0, 0], "v": [0, 0, 1] }));
    refused(
        "looks",
        0,
        serde_json::json!({ "entry": "Star", "center": [0, 0, 0], "u": [0, 1, 0], "v": [0, 0, 1],
        "params": vec![[0, 0, 0, 0]; 9] }),
    );
    refused("lights", 0, serde_json::json!({ "at": [0, 0, 0], "color": [1, 1, 1], "radius": 0 }));
}

/// A layout's solids are numbered by their place when composed: the editor leaves gaps where it deleted one, and the
/// sim reads a solid's run boxes by its id.
#[test]
fn solids_are_numbered_by_their_place() {
    let mut l = Layout::read(include_str!("../fixtures/coral.json")).expect("coral");
    l.solids[0].id = 900;
    let c = compose_stage(&base(), &[], &l, &|_| None).expect("composed");
    let ids: Vec<i32> = c.data.solids.iter().flatten().map(|s| s.id).collect();
    assert_eq!(ids, (0..5).collect::<Vec<i32>>());
}

#[test]
fn a_real_floor_registers_its_outline() {
    let mut l = read(layout());
    let edges = |l: &Layout| compose_stage(&base(), &[], l, &bounds).unwrap().data.edges.unwrap();
    assert!(l.floor.parked);
    assert_eq!(edges(&l).len(), 1, "the platform's alone");
    l.floor.parked = false;
    l.floor.center = Some([0.0, 100.0, -900.0]);
    l.floor.half_extent = Some([410.0, 2450.0, 900.0]);
    let e = edges(&l);
    assert_eq!(e.len(), 2);
    assert_eq!(e[0].platform, Some(0));
    assert_eq!(e[1].floor, Some(true));
    assert_eq!(e[1].platform, None);
    assert_eq!(e[1].loc, [0.0, 100.0, -900.0]);
    assert_eq!(e[1].points, [[2450.0, 900.0], [-2450.0, 900.0], [-2450.0, -900.0], [2450.0, -900.0]]);
}

/// FreeForAll's shrunk box keeps its distance from the blast box on every side.
#[test]
fn the_shrunk_box_follows_the_blast_box() {
    let mut b = base();
    let from = read(layout()).blast["CollisionComp"].clone();
    b.blast_boxes.insert("CollisionComp".into(), from.clone());
    b.blast_shrink = Some(mvs_data::stage::BlastShrink {
        center: vec![-255.0, 0.0, 780.0],
        half_extent: vec![1000.0, 3000.0, 1200.0],
        jump_out_buffer_top: 0.0,
    });
    let mut l = read(layout());
    l.blast["CollisionComp"] = from.clone();
    let shrunk = |l: &Layout| compose_stage(&b, &[], l, &bounds).unwrap().data.blast_shrink.unwrap();
    let s = shrunk(&l);
    assert_eq!((s.center[1], s.half_extent[1], s.center[2], s.half_extent[2]), (0.0, 3000.0, 780.0, 1200.0));
    let c = &mut l.blast["CollisionComp"];
    c.y = vec![from.y[0] - 900.0, from.y[1] + 1100.0];
    c.z = vec![from.z[0], from.z[1] + 200.0];
    let s = shrunk(&l);
    assert_eq!((s.center[1], s.half_extent[1]), (100.0, 4000.0));
    assert_eq!((s.center[2], s.half_extent[2]), (880.0, 1300.0));
}

#[test]
fn the_shipped_moonbridge_has_one_continuous_deck() {
    let l = layout_of_map("map_custom_moonbridge").expect("Moonbridge");
    assert_eq!(l.base, "m011");
    let d = compose_stage(&base(), &[], &l, &|_| None).expect("explicit deck bounds").data;
    assert_eq!(d.floor.top, 0.0);
    assert_eq!(d.floor.half_extent[1], 2500.0);
    assert!(d.platforms.is_none());
    let edges = d.edges.expect("deck");
    assert_eq!(edges.len(), 1);
    assert_eq!(edges[0].floor, Some(true));
    assert_eq!(edges[0].loc, d.floor.center);
    assert_eq!(d.spawns.len(), 8);
}
