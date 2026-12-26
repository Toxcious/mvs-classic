use super::*;
use mvs_view::anim::Clips;

fn file(desc: Value, body: &[u8]) -> Arc<Vec<u8>> {
    let head = serde_json::to_vec(&desc).unwrap();
    let mut bytes = b"FAS1".to_vec();
    bytes.extend((head.len() as u32).to_le_bytes());
    bytes.extend(head);
    bytes.extend(body);
    Arc::new(bytes)
}

fn rig() -> Value {
    json!({"bones":["root"],"parents":[-1],"pose":[0,0,0,0,0,0,1,1,1,1]})
}

fn clip() -> Value {
    json!({"type":"clip","skeleton":"rig","frames":2,"length":1,"rateScale":1,
    "interpolation":0,"rootMotion":false,"forceRootLock":false,"rootLock":0,"normalizedRootMotionScale":false,
    "curves":[{"name":"visible","keys":[{"time":0,"value":1,"arrive":0,"leave":0,"interp":1}]}]})
}

fn track() -> Vec<u8> {
    let mut b = vec![0, 0];
    b.extend((-1i32).to_le_bytes());
    b.extend(0x1900_0002u32.to_le_bytes());
    b.extend(0f32.to_le_bytes());
    b.extend(1f32.to_le_bytes());
    b.extend([0, 1]);
    b.extend((-2i32).to_le_bytes());
    b
}

fn triangle() -> (Value, Vec<u8>) {
    let h = json!({"type":"mesh","rig":rig(),"slots":["base"],"sections":[[0,3]],"vertices":3});
    let mut body = vec![0u8; 3 * 40 + 12];
    for index in 0..3 {
        body[3 * 36 + 4 * index] = 255;
        body[3 * 40 + 4 * index] = index as u8;
    }
    (h, body)
}

fn sources() -> Files {
    let mut skeleton = rig();
    skeleton["type"] = json!("skeleton");
    let (h, b) = triangle();
    [
        ("rig".into(), file(skeleton, &[])),
        ("body".into(), file(h, &b)),
        ("move".into(), file(clip(), &track())),
        ("mask".into(), file(json!({"type":"texture","width":4,"height":4,"format":0,"srgb":true}), &[0; 8])),
    ]
    .into()
}

#[test]
fn separate_sources_can_be_loaded_by_the_view() {
    super::super::tests::with_stores("sources", |store, other| {
        let mut names = Cosmetics::new("mod.test.sources", &[1; 32]).unwrap();
        let mut out = LibraryAssets::default();
        compile(sources(), &names, &mut out).unwrap();
        out.publish(&store, &mut names).unwrap();
        let body = names.expand("mesh", "$asset/body").unwrap();
        let mesh = MeshInfo::shared(&store, &body).unwrap();
        let path = names.expand("animation", "$asset/move").unwrap();
        let clips = Clips::load(&store, [("move", path.as_str())]).unwrap();
        let anim = &clips.clips[clips.get("move").unwrap()].anim;
        assert_eq!(anim.skeleton, names.expand("skeleton", "$asset/rig").unwrap());
        assert_eq!(anim.curve("visible", 0.), Some(1.));
        assert_eq!(mesh.bones().len(), 1);
        assert!(MeshInfo::shared(&other, &body).is_err());
    });
}

#[test]
fn mip_levels_are_optional_and_bounded_by_the_image() {
    let names = Cosmetics::new("mod.test.sources", &[1; 32]).unwrap();
    let mut out = LibraryAssets::default();
    let mut files = sources();
    let texture = |n, count| {
        file(json!({"type":"texture","width":4,"height":4,"format":0,"srgb":true,"levels":n}), &vec![0; count])
    };
    files.insert("cloth".into(), texture(3, 24));
    compile(files, &names, &mut out).unwrap();
    assert_eq!(out.textures["mask"][14], 1);
    assert_eq!(out.textures["cloth"][14], 3);
    for (n, count) in [(0, 0), (3, 23), (3, 25), (4, 32), (256, 8)] {
        let files = Files::from([("bad".to_owned(), texture(n, count))]);
        assert!(compile(files, &names, &mut LibraryAssets::default()).is_err());
    }
}

#[test]
fn invalid_sources_never_reach_the_view() {
    let names = Cosmetics::new("mod.test.sources", &[1; 32]).unwrap();
    let invalid = |source| {
        let mut files = sources();
        files.insert("test".into(), source);
        assert!(compile(files, &names, &mut LibraryAssets::default()).is_err());
    };
    invalid(Arc::new(b"MVM1".to_vec()));
    invalid(Arc::new(b"FAS1\xff\xff\xff\xff".to_vec()));
    invalid(file(json!({"type":"shader"}), &[]));
    invalid(file(json!({"type":"texture","width":4,"height":4,"format":0,"srgb":true}), &[0; 7]));
    invalid(file(json!({"type":"texture","width":4,"height":4,"format":9,"srgb":true}), &[0; 16]));
    let mut h = clip();
    h["skeleton"] = json!("/Game/unrelated");
    invalid(file(h, &track()));
    for (i, b) in [(0, 1), (18, 1), (19, 0), (6, 3)] {
        let mut data = track();
        data[i] = b;
        invalid(file(clip(), &data));
    }
    let mut data = track();
    data[10..14].copy_from_slice(&f32::NAN.to_le_bytes());
    invalid(file(clip(), &data));
    let (mut h, body) = triangle();
    for (i, b) in [(3 * 28, 1), (3 * 36, 254), (3 * 40, 3)] {
        let mut data = body.clone();
        data[i] = b;
        invalid(file(h.clone(), &data));
    }
    h["rig"]["parents"][0] = json!(0);
    invalid(file(h, &body));
}
