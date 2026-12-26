//! Shape, local pose and socket-axis blocks in a single sample file.

use super::{Geometry, LIMIT};
use crate::combat::boxes::{BoxSampler, BoxTables, CH_ITEM, CH_PROJ};
use mvs_anim::skel_pose::{Skel, SkelPose, SkelScratch, sample_clip, write_shapes};
use mvs_data::CharData;
use serde_json::{Value, json};

fn body() -> CharData {
    crate::package::body("mod.test.geometry", Default::default())
}

fn bind(d: CharData) -> Skel {
    let sk = d.boxes.skel.clone().unwrap();
    let clips: Vec<_> = sk.clips.keys().cloned().collect();
    Skel::new(d.boxes, sk, d.box_data.0, &clips, &[]).unwrap()
}

fn source() -> Value {
    json!({
        "mesh_scale": 1, "mesh_z": 0, "center": "Root",
        "shapes": [
            {"kind":"hit", "name":"Plane", "bone":"Tip", "center":true, "extent":[1,2,3], "absolute_rotation":false,
             "overlaps":["ItemDestructible","ProjectileDestructible"]},
            {"kind":"socket", "name":"socket:Grip", "bone":"Root", "track_axes":true}
        ],
        "clips": [
            {"name":"Move","frames":2,"length":1,"rate":1,"root_motion":false},
            {"name":"Idle","frames":1,"length":1,"rate":1,"root_motion":false}
        ],
        "skel": {
            "bones":[
                {"name":"Root","rest":[0,0,0, 0,0,0,1, 1,1,1]},
                {"name":"Tip","parent":0,"rest":[0,0,0, 0,0,0,1, 1,1,1]}
            ],
            "attachments":[
                {"bone":1,"location":[0,0,0],"rotation":[0,0,0,1]},
                {"bone":0,"location":[0,0,0],"rotation":[0,0,0,1]}
            ],
            "masks":{"end":[1]},
            "clips":[{"name":"Idle","channels":[0,0]},{"name":"Move","channels":[0,7]}]
        }
    })
}

fn samples() -> Vec<u8> {
    // Three 18-word shape frames. The last half-axis may point backwards.
    let mut data = vec![0f32; 54];
    data[5] = 1.;
    data[9] = 2.;
    data[13] = -3.;
    // Two full two-bone poses, then two animated tip transforms.
    data.extend([0., 0., 0., 0., 0., 0., 1., 1., 1., 1.].repeat(6));
    data[104] = 2.;
    data.extend([1., 0., 0., 0., 1., 0., 0., 0., 1.].repeat(3));
    data.into_iter().flat_map(f32::to_le_bytes).collect()
}

#[test]
fn raw_box_axes_are_perpendicular_or_entirely_inactive() {
    let mut d = body();
    for axes in [
        [1., 0., 0., 1., 0., 0., 1., 0., 0.],
        [1., 0., 0., -2., 0.0001, 0., 0., 0., 1.],
        [1., 0., 0., 0., 1., 0., 1., 1., 0.],
        [1., 0., 0., 0., 0., 0., 0., 0., 1.],
        [1., 0., 0., 0., 1., 0., 0., 0., 1e-22f32],
    ] {
        let mut bytes = samples();
        let start = (18 + 5) * 4;
        bytes[start..start + 36].copy_from_slice(&axes.into_iter().flat_map(f32::to_le_bytes).collect::<Vec<_>>());
        let err = serde_json::from_value::<Geometry>(source()).unwrap().install(&mut d, &bytes).unwrap_err();
        assert!(err.contains("box axes"), "{err}");
    }
    assert_eq!(d.boxes.stride, 9);
    serde_json::from_value::<Geometry>(source()).unwrap().install(&mut d, &samples()).unwrap();
    assert_eq!(&d.box_data.0[23..32], &[0.; 9]);
}

// Two perpendicular bases separated by a half turn around (1,1,1).
// At the midpoint all three interpolated half-axes equal (1,1,1).
fn half_turn(d: &mut CharData) {
    let mut g = Geometry::project(d);
    g.shapes.push(
        serde_json::from_value(json!({
            "kind":"hit","name":"Tilt","tags":["Tilt"],"extent":[3,3,3],"order":2047
        }))
        .unwrap(),
    );
    let mut data = Vec::new();
    for (frame, axes) in d
        .box_data
        .0
        .as_chunks::<9>()
        .0
        .iter()
        .zip([[3., 0., 0., 0., 3., 0., 0., 0., 3.], [-1., 2., 2., 2., -1., 2., 2., 2., -1.]])
    {
        data.extend_from_slice(frame);
        data.extend([0.; 3]);
        data.extend(axes);
    }
    d.def.use_2d = false;
    let bytes: Vec<_> = data.into_iter().flat_map(f32::to_le_bytes).collect();
    g.install(d, &bytes).unwrap();
}

#[test]
fn a_collapsed_interpolation_is_inactive_only_for_package_boxes() {
    use crate::combat::boxes::{WorldSphere, usable_hit_box};
    let mut d = body();
    half_turn(&mut d);
    let t = BoxTables::of(&d.boxes, &d.box_data);
    let mut row = [0.; 21];
    for (time, active) in [(0., true), (0.5, false), (0.501, false), (1., true)] {
        assert!(BoxSampler::sample(&t, "PackageBody", time, &mut row));
        let s = WorldSphere { bx: Some(row[12..].try_into().unwrap()), z: Some(0.), ..Default::default() };
        assert_eq!(usable_hit_box(&d.key, &s), active);
        assert!(usable_hit_box("native", &s));
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn collapsed_pose_cannot_reach_a_hurt_test() {
    use crate::{
        MatchSetup,
        combat::{HitPacket, boxes::CH_HURT, hit::hurt_hit, phases::hit_spheres},
        package::{Definition, lab_world},
        setup::MatchPlayer,
    };
    const ID: &str = "mod.test.collapse";
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &[], "trainingroomsmall").unwrap();
    let mut def = Definition::new(ID, Default::default()).unwrap();
    half_turn(std::sync::Arc::make_mut(&mut def.0));
    let setup = MatchSetup {
        players: [0, 1]
            .map(|team| MatchPlayer { character: Some(ID.into()), team: Some(team), ..Default::default() })
            .to_vec(),
        ..Default::default()
    };
    let mut w = lab_world(data, 7, &setup, &[def]).unwrap();
    let (a, v) = (w.players[0], w.players[1]);
    for f in [a, v] {
        let fi = w.fighter_mut(f);
        fi.body.x = 0.;
        fi.body.y = 0.;
        fi.body.facing_dir = 1.;
    }
    let hit = HitPacket { hit_box_tags: vec![w.lit("Tilt")], ..Default::default() };
    let mut row = [0.; 21];
    for (time, active) in [(0., true), (0.5, false), (1., true)] {
        let d = w.char_data(a);
        assert!(BoxSampler::sample(&BoxTables::of(&d.boxes, &d.box_data), "PackageBody", time, &mut row));
        let shapes = hit_spheres(&mut w, a, &hit, &row, CH_HURT, 1., 1., None);
        assert_eq!(shapes.len(), usize::from(active));
        assert_eq!(hurt_hit(&mut w, v, &shapes, &row).is_some(), active);
    }
}

#[test]
fn pose_block_drives_box_axes_and_keeps_socket_axes_separate() {
    let mut d = body();
    let bytes = samples();
    serde_json::from_value::<Geometry>(source()).unwrap().install(&mut d, &bytes).unwrap();
    Geometry::project(&d).install(&mut d, &bytes).unwrap();
    let sampler = BoxSampler::new(&d.boxes, &mut Default::default()).unwrap();
    assert_eq!(sampler.offsets, [2, 14]);
    assert_eq!(sampler.com_dirs, [5, 8, 11]);
    assert_eq!(sampler.shape_ch[0], CH_PROJ | CH_ITEM);
    let t = BoxTables::of(&d.boxes, &d.box_data);
    assert_eq!(t.stride, 18);
    assert_eq!(t.socket_axes.unwrap().offset, 114);
    assert_eq!(BoxSampler::axes_into(&t, 1, "Idle", 0.).unwrap(), t.data[132..]);
    let sk = bind(d);
    assert_eq!(sk.sk.offset, 54);
    assert_eq!(sk.sk.clips["Move"].o, 20);
    assert_eq!(sk.masks["end"], [0., 1.]);
    let mut pose = SkelPose::new(sk.n);
    sample_clip(&sk, &sk.clips[sk.clip_index["Move"]], 0.5, &mut pose);
    let mut row = [0.; 18];
    write_shapes(&sk, &mut SkelScratch::new(sk.n), &pose, &mut row);
    assert_eq!(row[2..5], [100., 0., 0.]);
    assert_eq!(row[5..14], [1., 0., 0., 0., 0., 2., 0., 3., 0.]);
}

#[test]
fn bad_hierarchies_links_channels_and_extents_are_rejected() {
    let mut d = body();
    let bytes = samples();
    for (field, bad) in [
        ("/center", json!("Missing")),
        ("/skel/bones/1/parent", json!(1)),
        ("/skel/bones/1/parent", Value::Null),
        ("/skel/bones/1/name", json!("root")),
        ("/skel/bones/1/rest/6", json!(0)),
        ("/skel/bones/0/rest/7", json!(1e12)),
        ("/skel/attachments", json!([])),
        ("/skel/attachments/0/bone", json!(2)),
        ("/skel/attachments/0/bone", json!(0)),
        ("/skel/attachments/0/location/2", json!(-65)),
        ("/skel/attachments/0/rotation/0", json!(0.5)),
        ("/skel/masks/end", json!([1, 1])),
        ("/skel/masks/end", json!([2])),
        ("/skel/clips/1/name", json!("Idle")),
        ("/skel/clips/1/name", json!("Unknown")),
        ("/skel/clips/1/channels", json!([7])),
        ("/skel/clips/1/channels", json!([0, 8])),
        ("/shapes/0/extent/1", json!(0)),
        ("/shapes/0/overlaps", json!(["Pawn", "Pawn"])),
        ("/shapes/0/overlaps", json!(["Everything"])),
        ("/shapes/0/kind", json!("hurt")),
        ("/shapes/0/extent", Value::Null),
    ] {
        let mut v = source();
        *v.pointer_mut(field).unwrap() = bad;
        assert!(serde_json::from_value::<Geometry>(v).unwrap().install(&mut d, &bytes).is_err(), "{field}");
    }
    let mut v = source();
    v["skel"]["clips"][0]["offset"] = json!(2);
    assert!(serde_json::from_value::<Geometry>(v).is_err());
    let mut v = source();
    v["shapes"][0]["extent"] = json!([1, 2]);
    assert!(serde_json::from_value::<Geometry>(v).is_err());
    for order in [-1, 2048, i32::MAX] {
        let mut v = source();
        v["shapes"][0]["order"] = json!(order);
        assert!(serde_json::from_value::<Geometry>(v).unwrap().install(&mut d, &bytes).unwrap_err().contains("order"));
    }
    assert_eq!(d.boxes.stride, 9);
}

#[test]
fn reject_bad_base_and_animated_samples_and_excessive_spans() {
    let mut d = body();
    let mut geometry = serde_json::from_value::<Geometry>(source()).unwrap();
    geometry.clips[0].frames = u32::MAX;
    assert_eq!(geometry.install(&mut d, &[]).unwrap_err(), LIMIT);
    let install =
        |d: &mut CharData, data: &[u8]| serde_json::from_value::<Geometry>(source()).unwrap().install(d, data);
    let bytes = samples();
    assert!(install(&mut d, &bytes[..bytes.len() - 4]).is_err());
    for (i, value) in [(60, 0f32), (81, 65.), (104, f32::NAN), (110, 0.5), (113, -65.)] {
        let mut bad = bytes.clone();
        bad[i * 4..][..4].copy_from_slice(&value.to_le_bytes());
        assert!(install(&mut d, &bad).is_err(), "{i}");
    }
    let mut bad = bytes;
    // Even when two local scales come from different clips, a mask can combine them.
    for i in [61, 111] {
        bad[i * 4..][..4].copy_from_slice(&40f32.to_le_bytes());
    }
    assert!(install(&mut d, &bad).unwrap_err().contains("scale chain"));
    assert_eq!(d.boxes.stride, 9);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn local_skeleton_projection_roundtrips_all_geometry() {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &["tomandjerry"], "trainingroomsmall").unwrap();
    let native = &data.chars["tomandjerry"];
    let source = serde_json::to_vec(&Geometry::project(native)).unwrap();
    let bytes: Vec<_> = native.box_data.0.iter().flat_map(|x| x.to_le_bytes()).collect();
    let mut d = body();
    serde_json::from_slice::<Geometry>(&source).unwrap().install(&mut d, &bytes).unwrap();
    assert!(serde_json::to_vec(&d.boxes).unwrap() == serde_json::to_vec(&native.boxes).unwrap());
    assert!(d.box_data.0.iter().map(|x| x.to_bits()).eq(native.box_data.0.iter().map(|x| x.to_bits())));
    BoxSampler::new(&d.boxes, &mut Default::default()).unwrap();
    let sk = bind(d);
    assert!(!sk.clips.is_empty() && !sk.masks.is_empty());
    let mut pose = SkelPose::new(sk.n);
    let mut scratch = SkelScratch::new(sk.n);
    let mut row = vec![0.; sk.index.stride as usize];
    for clip in &sk.clips {
        sample_clip(&sk, clip, clip.length, &mut pose);
        write_shapes(&sk, &mut scratch, &pose, &mut row);
        assert!(row.iter().all(|v| v.is_finite()));
    }
}
