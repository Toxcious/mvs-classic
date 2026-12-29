//! Synthetic binary glTF scenes exercise the entire loader, including the coordinate change.
use super::*;
use serde_json::{Value, json};

fn parts_for(data: &[u8], animation: Option<&str>) -> Result<Parts, String> {
    let mut left = 64 << 20;
    Ok(read(data, BTreeSet::from([animation]), &mut left)?.remove(&animation).unwrap())
}

fn triangle(indices: [u8; 3]) -> (Value, Vec<u8>) {
    let doc = json!({
        "asset":{"version":"2.0"},"buffers":[{"byteLength":0}],
        "bufferViews":[{"buffer":0,"byteLength":36},{"buffer":0,"byteOffset":36,"byteLength":36},
                       {"buffer":0,"byteOffset":72,"byteLength":3}],
        "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"},
                    {"bufferView":1,"componentType":5126,"count":3,"type":"VEC3"},
                    {"bufferView":2,"componentType":5121,"count":3,"type":"SCALAR"}],
        "nodes":[{"mesh":0,"translation":[0,1,0],"children":[1]},{"mesh":0,"translation":[0,0,2]}],
        "meshes":[{"primitives":[{"attributes":{"POSITION":0,"NORMAL":1},"indices":2}]}],
    });

    let mut bin = Vec::new();
    for f in [0f32, 0., 0., 1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 1., 0., 0., 1.] {
        bin.extend(f.to_le_bytes());
    }
    bin.extend(indices);
    bin.push(0);
    (doc, bin)
}

fn glb((mut doc, bin): (Value, Vec<u8>)) -> Vec<u8> {
    doc["buffers"][0]["byteLength"] = bin.len().into();
    let mut text = serde_json::to_vec(&doc).unwrap();
    text.resize(text.len().next_multiple_of(4), b' ');
    let mut bytes = Vec::from(*b"glTF");
    for word in [2, (28 + text.len() + bin.len()) as u32, text.len() as u32] {
        bytes.extend(word.to_le_bytes());
    }
    bytes.extend(b"JSON");
    bytes.extend(text);
    bytes.extend((bin.len() as u32).to_le_bytes());
    bytes.extend(b"BIN\0");
    bytes.extend(bin);
    bytes
}

#[test]
fn rigid_glb_shares_batches_and_converts_parent_positions_to_world_centimetres() {
    let data = glb(triangle([0, 1, 2]));
    let parts = parts_for(&data, None).unwrap();
    assert_eq!(parts.len(), 2);
    assert!(Arc::ptr_eq(&parts[0].0, &parts[1].0));
    assert_eq!([parts[1].1[3], parts[1].1[7], parts[1].1[11]], [0., 200., 100.]);
    assert_eq!(parts[1].0.positions[2], [0., 0., 100.]);
    assert!(parts_for(&data[..data.len() - 1], None).is_err());
    let mut scene: super::super::Scene =
        serde_json::from_value(json!({"version":1,"nodes":[{"id":"test","mesh":"prop.glb"}]})).unwrap();
    let files = super::super::Files::from([("prop.glb".into(), Arc::from(glb(triangle([0, 1, 3]))))]);
    assert!(scene.check_and_index(&files).unwrap_err().contains("triangle streams"));
}

fn animated() -> (Value, Vec<u8>) {
    let (mut doc, mut bin) = triangle([0, 1, 2]);
    for (count, kind, component, bytes) in [
        (2, "SCALAR", 5126, floats(&[0., 2.])),
        (2, "VEC3", 5126, floats(&[0., 1., 0., 0., 3., 0.])),
        (3, "VEC4", 5121, vec![0; 12]),
        (3, "VEC4", 5121, [255, 0, 0, 0].repeat(3)),
        (1, "MAT4", 5126, floats(&[1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., -1., -2., 1.])),
    ] {
        let id = doc["bufferViews"].as_array().unwrap().len();
        doc["bufferViews"]
            .as_array_mut()
            .unwrap()
            .push(json!({"buffer":0,"byteOffset":bin.len(),"byteLength":bytes.len()}));
        doc["accessors"]
            .as_array_mut()
            .unwrap()
            .push(json!({"bufferView":id,"count":count,"type":kind,"componentType":component,"normalized":id==6}));
        bin.extend(bytes);
    }
    doc["nodes"] = json!([
        {"children":[1]},
        {"matrix":[1,0,0,0, 0,1,0,0, 0,0,1,0, 0,0,2,1]},
        {"mesh":0,"skin":0},
    ]);
    doc["skins"] = json!([{"joints":[1],"inverseBindMatrices":7}]);
    doc["animations"] = json!([
        {"channels":[{"sampler":0,"target":{"node":0,"path":"translation"}}],"samplers":[{"input":3,"output":4}]},
        {"name":"stepped","channels":[{"sampler":0,"target":{"node":0,"path":"translation"}}],"samplers":[{"input":3,"output":4,"interpolation":"STEP"}]}
    ]);
    let attr = &mut doc["meshes"][0]["primitives"][0]["attributes"];
    attr["JOINTS_0"] = json!(5);
    attr["WEIGHTS_0"] = json!(6);
    (doc, bin)
}

fn floats(data: &[f32]) -> Vec<u8> {
    data.iter().flat_map(|x| x.to_le_bytes()).collect()
}

#[test]
fn skinned_primitive_can_loop_and_seek_a_named_clip_without_advancing_state() {
    let data = glb(animated());
    let parts = parts_for(&data, None).unwrap();
    let skin = parts[0].2.as_ref().unwrap();
    assert!(skin.is_skinned());
    assert_eq!(skin.vertices().len(), 3);
    assert_eq!(skin.vertices()[2].weights, [1., 0., 0., 0.]);
    let mut palette = Vec::new();
    for time in [1., 0., 3., 0.5] {
        assert_eq!(skin.sample(time, &mut palette), IDENTITY);
        let mut expected = IDENTITY;
        expected[11] = 100. * (time % 2.);
        assert_eq!(palette, [expected]);
    }
    let parts = parts_for(&data, Some("stepped")).unwrap();
    parts[0].2.as_ref().unwrap().sample(1., &mut palette);
    assert_eq!(palette, [IDENTITY]);
    assert!(parts_for(&data, Some("missing")).is_err());
    let mut left = 1;
    assert!(read(&data, BTreeSet::from([None]), &mut left).is_err());
}

#[test]
fn rigid_animation_replaces_local_transform_and_clears_previous_joint_palette() {
    let (mut doc, bin) = animated();
    doc["nodes"][1]["mesh"] = json!(0);
    doc["nodes"].as_array_mut().unwrap().pop();
    doc["skins"] = json!([]);
    doc["meshes"][0]["primitives"][0]["attributes"] = json!({"POSITION":0,"NORMAL":1});
    let parts = parts_for(&glb((doc, bin)), None).unwrap();
    let anim = parts[0].2.as_ref().unwrap();
    let mut palette = vec![IDENTITY];
    let m = anim.sample(0.5, &mut palette);
    assert_eq!([m[3], m[7], m[11]], [0., 200., 150.]);
    assert!(palette.is_empty());
    assert!(anim.vertices().is_empty());
}

#[test]
fn rejects_bad_skin_streams_and_bad_track_times_before_upload() {
    for (accessor, offset, value) in [(5usize, 0, 1), (6, 0, 0), (3, 7, 0)] {
        let (doc, mut bin) = animated();
        let start = doc["bufferViews"][accessor]["byteOffset"].as_u64().unwrap() as usize;
        bin[start + offset] = value;
        assert!(parts_for(&glb((doc, bin)), None).is_err());
    }
    let (mut doc, bin) = animated();
    doc["nodes"][1]["matrix"][0] = json!(-1);
    assert!(parts_for(&glb((doc, bin)), None).is_err());
    let (mut doc, bin) = animated();
    doc["nodes"][1]["children"] = json!([0]);
    assert!(parts_for(&glb((doc, bin)), None).is_err());
}

#[test]
fn placements_choose_independent_clips_of_one_glb() {
    let mut scene: super::super::Scene = serde_json::from_value(json!({"version":1,"nodes":[
        {"id":"first","mesh":"figure.glb"},
        {"id":"second","mesh":"figure.glb","animation":"stepped"},
        {"id":"third","mesh":"figure.glb"}
    ]}))
    .unwrap();
    let (mut doc, mut bin) = animated();
    doc["animations"][0]["name"] = json!("smooth");
    scene.nodes[2].animation = Some("smooth".into());
    let mut image = Vec::new();
    let mut encoder = png::Encoder::new(&mut image, 1, 1);
    encoder.set_color(png::ColorType::Rgba);
    encoder.write_header().unwrap().write_image_data(&[90, 140, 200, 255]).unwrap();
    doc["bufferViews"].as_array_mut().unwrap().push(json!({"buffer":0,"byteOffset":bin.len(),"byteLength":24}));
    bin.extend(floats(&[0., 0., 1., 0., 0., 1.]));
    doc["accessors"].as_array_mut().unwrap().push(json!({"bufferView":8,"count":3,"type":"VEC2","componentType":5126}));
    doc["bufferViews"]
        .as_array_mut()
        .unwrap()
        .push(json!({"buffer":0,"byteOffset":bin.len(),"byteLength":image.len()}));
    bin.extend(image);
    bin.resize(bin.len().next_multiple_of(4), 0);
    doc["images"] = json!([{"mimeType":"image/png","bufferView":9}]);
    doc["textures"] = json!([{"source":0}]);
    doc["materials"] = json!([{"pbrMetallicRoughness":{"baseColorTexture":{"index":0}}}]);
    let primitive = &mut doc["meshes"][0]["primitives"][0];
    primitive["material"] = json!(0);
    primitive["attributes"]["TEXCOORD_0"] = json!(8);
    let files = super::super::Files::from([("figure.glb".into(), Arc::from(glb((doc, bin))))]);
    scene.check_and_index(&files).unwrap();
    let draws = scene.draws(&files).unwrap();
    assert_eq!(draws.len(), 3);
    let first = draws[0].animation.as_ref().unwrap();
    for draw in &draws[1..] {
        assert!(Arc::ptr_eq(&draws[0].geometry, &draw.geometry));
        assert!(Arc::ptr_eq(draws[0].pbr.as_ref().unwrap(), draw.pbr.as_ref().unwrap()));
        assert!(std::ptr::eq(first.vertices(), draw.animation.as_ref().unwrap().vertices()));
    }
    assert!(!first.same_skin(draws[1].animation.as_ref().unwrap()));
    assert!(first.same_skin(draws[2].animation.as_ref().unwrap()));
    let mut pixels = 0;
    super::super::material::check_images(&draws, &mut pixels).unwrap();
    assert_eq!(pixels, 1);
    let mut palette = Vec::new();
    for (draw, height) in draws.iter().zip([100., 0., 100.]) {
        assert!(draw.pbr.is_some());
        draw.animation.as_ref().unwrap().sample(1., &mut palette);
        assert_eq!(palette[0][11], height);
    }
}

#[test]
fn rotating_joint_respects_glb_basis_and_ignores_mesh_transform() {
    let (mut doc, mut bin) = animated();
    doc["nodes"][2]["translation"] = json!([5, 6, 7]);
    doc["nodes"][1] = json!({});
    doc["skins"][0] = json!({"joints":[1]});
    doc["animations"][0]["channels"][0]["target"]["path"] = json!("rotation");
    doc["animations"][0]["samplers"][0]["output"] = json!(8);
    doc["bufferViews"].as_array_mut().unwrap().push(json!({"buffer":0,"byteOffset":bin.len(),"byteLength":32}));
    doc["accessors"].as_array_mut().unwrap().push(json!({"bufferView":8,"count":2,"type":"VEC4","componentType":5126}));
    bin.extend(floats(&[0., 0., 0., 1., 0., 0., 1., 0.]));
    let parts = parts_for(&glb((doc, bin)), None).unwrap();
    let mut palette = Vec::new();
    let local = parts[0].2.as_ref().unwrap().sample(1., &mut palette);
    assert_eq!(local, IDENTITY);
    let matrix = palette[0];
    // Halfway through a glTF Z half-turn, the X axis points up in scene space.
    assert!(matrix[0].abs() < 1e-5 && matrix[4].abs() < 1e-5 && (matrix[8] - 1.).abs() < 1e-5);
    assert_eq!([matrix[3], matrix[7], matrix[11]], [0.; 3]);
}

#[test]
fn only_mesh_descendants_of_the_default_scene_are_drawn() {
    let (mut doc, bin) = triangle([0, 1, 2]);
    doc["nodes"].as_array_mut().unwrap().push(json!({"mesh":0,"translation":[5,0,0]}));
    doc["scenes"] = json!([{"nodes":[0]},{"nodes":[2]}]);
    assert_eq!(parts_for(&glb((doc.clone(), bin.clone())), None).unwrap().len(), 2);
    doc["scene"] = json!(1);
    let selected = parts_for(&glb((doc.clone(), bin.clone())), None).unwrap();
    assert_eq!(selected.len(), 1);
    assert_eq!(selected[0].1[3], 500.);
    doc["scene"] = json!(2);
    assert!(parts_for(&glb((doc.clone(), bin.clone())), None).is_err());
    doc["scene"] = json!(1);
    doc["scenes"][1]["nodes"] = json!([3]);
    assert!(parts_for(&glb((doc, bin)), None).is_err());
}

#[test]
fn a_direct_imported_material_slot_keeps_its_original_render_path() {
    let (mut doc, bin) = triangle([0, 1, 2]);
    doc["materials"] = json!([{"name":"/Game/Example.Ink"}]);
    doc["meshes"][0]["primitives"][0]["material"] = json!(0);
    let files = super::super::Files::from([("figure.glb".into(), Arc::from(glb((doc, bin))))]);
    let scene: super::super::Scene =
        serde_json::from_value(json!({"version":1,"nodes":[{"id":"a","mesh":"figure.glb"}]})).unwrap();
    let draws = scene.draws(&files).unwrap();
    assert_eq!(draws[0].material, "/Game/Example.Ink");
    assert!(draws[0].pbr.is_none());
}
