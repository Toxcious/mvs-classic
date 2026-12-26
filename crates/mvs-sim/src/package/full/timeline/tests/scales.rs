//! A HitframeWithSpecificScales uses the original tag in both the montage and
//! sequence packets, even when the sampler looks up the 2D component.
use super::*;
use crate::{
    combat::{DataVec, HitPacket},
    names::Names,
};
use serde_json::json;

fn scaled(rows: serde_json::Value) -> Notify {
    let mut n = state(SCALED_HIT);
    n.p = serde_json::from_value(json!({
        "HitBoxTags":["Hand","Foot"],
        "HitBoxScale":{"X":2,"Y":2,"Z":2},
        "Specific Scales Per Hit Box":rows
    }))
    .unwrap();
    n
}

#[test]
fn both_queues_preserve_per_tag_scale_and_fallback() {
    let mut d = with_hit_shape(&["Hand2D", "Foot2D"]);
    d.def.use_2d = true;
    let mut t = one();
    let mut n = scaled(json!([{"Key":"hAND","Value":{"X":0,"Y":1.5,"Z":3}}]));
    t.sequences.insert("PackageBody".into(), vec![n.clone()]);
    n.tick = NotifyTick::BranchingPoint;
    t.montages["Palm"].notifies.push(n);
    t.install(&mut d).unwrap();
    let mut names = Names::default();
    let tags = ["Hand", "Foot"].map(|tag| names.intern(tag));
    let key = names.intern("hAND");
    for n in [&d.fighter.montages["Palm"].notifies[0], &d.def.seq_notifies["PackageBody"][0]] {
        assert_eq!(n.cls, SCALED_HIT);
        let hit = HitPacket::from_props(&names, &n.p, None);
        assert_eq!(hit.hit_box_tags, tags);
        assert_eq!(hit.hit_box_scale, Some(DataVec { x: Some(2.), y: Some(2.), z: Some(2.) }));
        assert_eq!(hit.specific_scales, [(key, DataVec { x: Some(0.), y: Some(1.5), z: Some(3.) })]);
    }
}

#[test]
fn each_scale_needs_a_unique_active_tag_and_a_complete_vector() {
    let reject = |n: Notify, part: &str| {
        let mut t = one();
        t.montages["Palm"].notifies.push(n);
        let mut d = with_hit_shape(&["Hand", "Foot"]);
        d.def.use_2d = false;
        let err = t.install(&mut d).unwrap_err();
        assert!(err.contains("Palm.notifies[0]") && err.contains(part), "{err}");
    };
    let scale = json!({"Key":"Hand","Value":{"X":1,"Y":1,"Z":1}});
    let mut duplicate = scale.clone();
    duplicate["Key"] = json!("hand");
    for (rows, part) in [
        (json!([]), ": expected at least one scale"),
        (json!([scale, duplicate]), "[1].Key: duplicate"),
        (json!([{"Key":"Hand2D","Value":scale["Value"]}]), "[0].Key: Hand2D"),
        (json!([{"Value":scale["Value"]}]), "[0].Key: required"),
        (json!([{"Key":"Foot","Value":{"X":1,"Y":1}}]), "[0].Value.Z:"),
        (json!([{"Key":"Foot","Value":{"X":1,"Y":1,"Z":-1}}]), "[0].Value.Z:"),
        (json!([{"Key":"Foot","Value":{"X":1,"Y":1,"Z":1,"W":1}}]), "[0].Value.W:"),
        (json!(vec![scale.clone(); 129]), ": more than 128"),
    ] {
        reject(scaled(rows), &format!(".p.Specific Scales Per Hit Box{part}"));
    }
    let mut n = scaled(json!([scale]));
    n.cls = "AnimNotify_Hitframe_C".into();
    reject(n, ".p.Specific Scales Per Hit Box: unknown setting");
    let mut n = scaled(json!([{"Key":"Toe","Value":scale["Value"]}]));
    n.p.insert("HitBoxTags".into(), Value::Arr(vec![Value::Str("Hand".into()), Value::Str("Toe".into())]));
    reject(n, ".p.HitBoxTags[1]: no hit shape");
}
