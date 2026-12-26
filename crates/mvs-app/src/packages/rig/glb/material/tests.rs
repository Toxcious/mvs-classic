use super::*;
use serde_json::{Value, json};

fn idle() -> BTreeMap<String, Clip> {
    let mut clip: Clip = serde_json::from_value(json!({})).unwrap();
    clip.index = 4;
    clip.frames = 13;
    [("idle".into(), clip)].into()
}

fn material(props: Value) -> Result<(Textures, Materials), String> {
    // Reuse a tiny embedded PNG. Only the material stage needs testing here.
    let bytes = include_bytes!("../../../../../../../examples/lab-fighters/rivet/fighter.glb");
    let mut src = Input::parse(bytes).unwrap();
    src.doc.materials[0] = serde_json::from_value(props).map_err(|why| why.to_string())?;
    for p in &mut src.doc.meshes[0].primitives {
        p.attributes.insert("TANGENT".into(), 0);
        p.attributes.insert("TEXCOORD_0".into(), 0);
    }
    make(&src, "/UserModel/test", &[Some(0), Some(0)], &idle(), &mut Cache::cold([33; 32]))
}

#[test]
fn shared_images_keep_distinct_colour_spaces() {
    let (textures, materials) = material(json!({
        "pbrMetallicRoughness": {"baseColorTexture":{"index":0}, "baseColorFactor":[1,0.5,1,1]},
        "normalTexture": {"index":0,"scale":0.8},
        "emissiveTexture": {"index":0},
        "emissiveFactor": [1,1,1],
        "extras": {"mvsMaterial":{"mask":0, "orm":0, "colour":[0.5,1,1], "glowColour":[1,2,3]}}
    }))
    .unwrap();
    assert_eq!(textures.len(), 2);
    let list = materials.pose(4, 0);
    assert_eq!(list[0], list[1]);
    let mat = &list[0];
    assert_eq!(mat.path.as_ref(), SHADER);
    let map = |name: &str| &mat.textures.iter().find(|(k, _)| k.as_ref() == name).unwrap().1;
    assert_eq!(map("Normal"), map("Mask"));
    assert_eq!(map("ORM"), map("Mask"));
    assert_eq!(map("BaseColor"), map("Emissive"));
    assert_eq!(textures[map("BaseColor")][7], 1);
    assert_eq!(textures[map("Normal")][7], 0);
    assert_eq!(mat.vectors[0].1, [0.5, 0.5, 1., 0.]);
    assert_eq!(mat.vectors[1].1, [1., 2., 3., 1.]);
    assert!(mat.scalars.iter().any(|(k, v)| k.as_ref() == "Normal_Strength" && *v == 0.8));
    let mut px = [255, 255, 255, 48];
    tint_emissive(&mut px, [0., 0.5, 1.]);
    assert_eq!(px, [0, 188, 255, 48]);
}

#[test]
fn animated_materials_seek_without_history_or_team_changes() {
    let (_, materials) = material(json!({"extras":{"mvsMaterial":{
        "emissive": 2, "tracks":[
            {"clip":"idle","parameter":"emissive","keys":[[2,0],[6,10],[9,4]]},
            {"clip":"idle","parameter":"hue","keys":[[0,0.1]]}
        ]
    }}}))
    .unwrap();
    let sample = |clip, frame| {
        let mat = &materials.pose(clip, frame)[0];
        assert_eq!(mat.scalars[0].0.as_ref(), "Team");
        assert_eq!(mat.scalars[1].0.as_ref(), "ColorMap");
        let value = |name: &str| mat.scalars.iter().find(|(k, _)| k.as_ref() == name).unwrap().1;
        (value("Emissive_Mult"), value("HueShift"))
    };
    assert_eq!(sample(4, 4), (5., 0.1));
    assert_eq!(sample(4, 12), (4., 0.1));
    assert_eq!(sample(4, 0), (0., 0.1));
    assert_eq!(sample(2, 4), (2., 0.));
    assert_eq!(sample(4, 4), (5., 0.1));
}

#[test]
fn deny_unknown_recipes_bad_references_and_tracks() {
    let repeated = vec![json!({"clip":"idle","parameter":"glow","keys":[[0,1]]}); 129];
    for (field, why) in [
        (json!({"tracks": repeated}), "128"),
        (json!({"shader":"/Other"}), "shader"),
        (json!({"mask":100_000}), "texture"),
        (json!({"colour":[1,0,-0.1]}), "colour"),
        (json!({"tracks":[{"clip":"missing","parameter":"glow","keys":[[0,1]]}]}), "clip"),
        (json!({"tracks":[{"clip":"idle","parameter":"glow","keys":[[13,1]]}]}), "frame"),
        (json!({"tracks":[{"clip":"idle","parameter":"glow","keys":[[0,1],[0,2]]}]}), "increasing"),
        (json!({"tracks":[{"clip":"idle","parameter":"team","keys":[[0,1]]}]}), "team"),
        (json!({"tracks":[{"clip":"idle","parameter":"hue","keys":[[0,2]]}]}), "Hue"),
    ] {
        let error = material(json!({"extras":{"mvsMaterial":field}})).unwrap_err();
        assert!(error.contains(why), "{error}");
    }
    assert!(material(json!({"normalTexture":{"index":0,"texCoord":1}})).unwrap_err().contains("TEXCOORD_0"));
}
