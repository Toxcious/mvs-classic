//! Package-level tests for a generated triangle and independent stage material recipes.
use super::*;
use crate::scene::Scene;
use serde_json::{Value, json};

fn pixel() -> Vec<u8> {
    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, 1, 1);
    encoder.set_color(png::ColorType::Rgba);
    encoder.write_header().unwrap().write_image_data(&[15, 25, 30, 255]).unwrap();
    png
}

fn triangle(png: &[u8], change: impl FnOnce(&mut Value)) -> Files {
    let mut doc = json!({
        "asset":{"version":"2.0"},"buffers":[{"byteLength":148+png.len()}],
        "bufferViews":[{"buffer":0,"byteLength":36},{"buffer":0,"byteOffset":36,"byteLength":36},
                       {"buffer":0,"byteOffset":72,"byteLength":24},{"buffer":0,"byteOffset":96,"byteLength":48},
                       {"buffer":0,"byteOffset":144,"byteLength":3},{"buffer":0,"byteOffset":148,"byteLength":png.len()}],
        "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"},
                     {"bufferView":1,"componentType":5126,"count":3,"type":"VEC3"},
                     {"bufferView":2,"componentType":5126,"count":3,"type":"VEC2"},
                     {"bufferView":3,"componentType":5126,"count":3,"type":"VEC4"},
                     {"bufferView":4,"componentType":5121,"count":3,"type":"SCALAR"}],
        "nodes":[{"mesh":0}],
        "meshes":[{"primitives":[{"attributes":{"POSITION":0,"NORMAL":1,"TEXCOORD_0":2,"TANGENT":3},"indices":4,"material":0}]}],
        "images":[{"mimeType":"image/png","bufferView":5}],"textures":[{"source":0},{"source":0}],
        "extensionsRequired":["KHR_materials_emissive_strength"],
        "materials":[{"name":"deck","pbrMetallicRoughness":{
            "baseColorTexture":{"index":0},"baseColorFactor":[0.5,1,1,1],
            "metallicRoughnessTexture":{"index":1},"roughnessFactor":0.2},
            "normalTexture":{"index":0,"scale":0.3},"emissiveFactor":[1,0,0],"doubleSided":true,
            "extensions":{"KHR_materials_emissive_strength":{"emissiveStrength":3}},"alphaMode":"MASK"}]
    });
    change(&mut doc);
    let mut text = serde_json::to_vec(&doc).unwrap();
    text.resize(text.len().next_multiple_of(4), b' ');
    let mut bin = Vec::new();
    for x in [
        0f32, 0., 0., 1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 1., 0., 0., 1., 0., 0., 1., 0., 0., 1., 1., 0., 0.,
        1., 1., 0., 0., 1., 1., 0., 0., 1.,
    ] {
        bin.extend(x.to_le_bytes());
    }
    bin.extend([0, 1, 2, 0]);
    bin.extend(png);
    bin.resize(bin.len().next_multiple_of(4), 0);
    let mut bytes = Vec::from(*b"glTF");
    for word in [2, (28 + text.len() + bin.len()) as u32, text.len() as u32] {
        bytes.extend(word.to_le_bytes());
    }
    bytes.extend(b"JSON");
    bytes.extend(text);
    bytes.extend((bin.len() as u32).to_le_bytes());
    bytes.extend(b"BIN\0");
    bytes.extend(bin);
    Files::from([("deck.glb".into(), Arc::from(bytes))])
}

fn scene() -> Scene {
    serde_json::from_value(json!({"version":1,"nodes":[
        {"id":"left","mesh":"deck.glb"},{"id":"right","mesh":"deck.glb"}
    ]}))
    .unwrap()
}

#[test]
fn glb_shares_one_png_across_colour_data_and_placements() {
    let mut scene = scene();
    let files = triangle(&pixel(), |_| {});
    scene.check_and_index(&files).unwrap();
    assert!(scene.used_materials.is_empty());
    let draws = scene.draws(&files).unwrap();
    let m = draws[0].pbr.as_ref().unwrap();
    assert!(Arc::ptr_eq(m, draws[1].pbr.as_ref().unwrap()));
    assert!(Arc::ptr_eq(m.base_color_map.as_ref().unwrap(), m.metallic_roughness_map.as_ref().unwrap()));
    assert_eq!(m.base_color, [0.5, 1., 1., 1.]);
    assert_eq!((m.metallic, m.roughness, m.normal_scale), (1., 0.2, 0.3));
    assert_eq!(m.emission, [3., 0., 0.]);
    assert_eq!(m.alpha_cutoff, Some(0.5));
    assert!(m.double_sided);
    let mut pixels = 32 * 1024 * 1024 - 1;
    check_images(&draws, &mut pixels).unwrap();
    assert_eq!(pixels, 32 * 1024 * 1024);
    assert!(check_images(&draws, &mut pixels).is_err());
}

#[test]
fn legacy_material_override_replaces_only_the_named_placement() {
    let mut scene = scene();
    let files = triangle(&pixel(), |d| {
        d["extensionsRequired"] = json!(["KHR_materials_unlit"]);
        d["materials"][0]["extensions"] = json!({"KHR_materials_unlit":{}});
    });
    let imported = "/Game/Example.Ink";
    scene.nodes[0].material = Some(imported.into());
    scene.check_and_index(&files).unwrap();
    let draws = scene.draws(&files).unwrap();
    assert!(draws[0].pbr.is_none());
    assert_eq!(draws[0].material, imported);
    assert!(draws[1].pbr.as_ref().unwrap().unlit);
    assert_eq!(scene.used_materials, BTreeSet::from([imported.to_string()]));
}

#[test]
fn malformed_embedded_materials_fail_before_upload() {
    let png = pixel();
    for files in [
        triangle(&png[..png.len() / 2], |_| {}),
        triangle(&png, |d| d["images"][0]["uri"] = json!("elsewhere.png")),
        triangle(&png, |d| d["materials"][0]["normalTexture"]["texCoord"] = json!(1)),
        triangle(&png, |d| d["materials"][0]["alphaMode"] = json!("BLEND")),
        triangle(&png, |d| d["textures"][1]["source"] = json!(100)),
        triangle(&png, |d| {
            d["images"].as_array_mut().unwrap().push(json!({"mimeType":"image/png","bufferView":6}));
            d["bufferViews"].as_array_mut().unwrap().push(json!({"buffer":0, "byteLength":148+png.len()}));
        }),
        triangle(&png, |d| d["extensionsRequired"] = json!(["KHR_draco_mesh_compression"])),
    ] {
        assert!(scene().check_and_index(&files).is_err());
    }
}

#[test]
fn scene_maps_require_the_mesh_attributes_even_on_overrides() {
    for attribute in ["TEXCOORD_0", "TANGENT"] {
        let mut files = triangle(&pixel(), |doc| {
            doc["materials"][0] = json!({"name":"deck"});
            doc["meshes"][0]["primitives"][0]["attributes"].as_object_mut().unwrap().remove(attribute);
        });
        let mut scene = scene();
        scene.check_and_index(&files).unwrap();
        files.insert("map.png".into(), Arc::from(pixel()));
        scene.pbr.insert("deck".into(), Pbr { normal_map: Some("map.png".into()), ..Pbr::default() });
        assert!(scene.check_and_index(&files).is_err());
    }
}

#[test]
fn scene_recipe_replaces_named_glb_slot_without_an_imported_material() {
    let mut scene = scene();
    let mut files = triangle(&pixel(), |_| {});
    let mut recipe: Pbr = serde_json::from_value(json!({
        "roughnessMap":"matte.png", "metallicMap":"metal.png", "emissionMap":"matte.png",
        "uvScale":[2,1]
    }))
    .unwrap();
    scene.pbr.insert("deck".into(), recipe.clone());
    assert!(scene.check_and_index(&files).is_err());
    files.insert("matte.png".into(), Arc::from(pixel()));
    files.insert("metal.png".into(), Arc::from(pixel()));
    scene.check_and_index(&files).unwrap();
    let draws = scene.draws(&files).unwrap();
    let m = draws[0].pbr.as_ref().unwrap();
    assert_eq!(m.uv_scale, [2., 1.]);
    assert_eq!((m.metallic, m.roughness, m.emission), (1., 1., [1.; 3]));
    recipe.metallic = Some(0.);
    assert_eq!(recipe.resolve(&files).unwrap().metallic, 0.);
    assert!(Arc::ptr_eq(m.metallic_map.as_ref().unwrap(), &files["metal.png"]));
    assert!(Arc::ptr_eq(m.emission_map.as_ref().unwrap(), &files["matte.png"]));
    assert!(m.metallic_roughness_map.is_none());
    recipe.metallic_roughness_map = Some("metal.png".into());
    assert!(recipe.check().is_err());
    recipe.metallic_roughness_map = None;
    recipe.metallic = Some(1.1);
    assert!(recipe.check().is_err());
}
