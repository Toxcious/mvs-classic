//! Catalog picture names and scoped on-hit grants.

use super::{Bundle, PackageHud};
use crate::hud::Res;

const ID: &str = "mod.test.meter";

#[test]
fn pictures_and_grants_belong_to_their_package() {
    let hud: PackageHud =
        serde_json::from_str(r#"{"icons":{"ability":"pulse"},"meter":"portrait","enraged":true}"#).unwrap();
    hud.validate().unwrap();
    assert_eq!(hud.pictures().collect::<Vec<_>>(), ["portrait", "pulse"]);
    let mut b = Bundle::default();
    b.set_package_hud("batman", &hud);
    b.set_package_hud(ID, &hud);
    assert_eq!(b.package_hud.len(), 1);
    let bound = &b.package_hud[ID];
    assert_eq!(bound.meter.as_deref(), Some(ID));
    assert_eq!(bound.icons["ability"], "mod.test.meter#pulse");
    let res = Res { packages: b.package_hud, ..Default::default() };
    assert!(res.enraged("Buff_ScoobySnack_C"));
    assert!(res.enraged("@status.mod.test.meter.#on_hit"));
    assert!(!res.enraged("@status.mod.test.other.#on_hit"));
    assert!(!res.enraged("@status.mod.test.meter.on_hit"));
}

#[test]
fn each_slot_can_override_the_fighters_scoreboard_picture() {
    let hud: PackageHud =
        serde_json::from_str(r#"{"portrait":"face","skin_portraits":{"red":"red_face","blue":"portrait"}}"#).unwrap();
    hud.validate().unwrap();
    assert_eq!(hud.pictures().collect::<Vec<_>>(), ["face", "portrait", "red_face"]);
    let mut b = Bundle::default();
    b.set_package_hud(ID, &hud);
    let portrait = |skin| crate::hud::portrait_for(&b, ID, skin).unwrap();
    assert_eq!(portrait(None), "mod.test.meter#face");
    assert_eq!(portrait(Some("red")), "mod.test.meter#red_face");
    assert_eq!(portrait(Some("green")), "mod.test.meter#face");
    assert_eq!(portrait(Some("blue")), ID);
}

#[test]
fn internal_timers_are_opt_in_and_keep_the_slot_numbers() {
    let hud: PackageHud = serde_json::from_str(r#"{"internal_abilities":[1,5]}"#).unwrap();
    hud.validate().unwrap();
    assert!(hud.internal(1) && hud.internal(5));
    assert!(!hud.internal(2) && !hud.internal(-1));
    assert!(!PackageHud::default().internal(5));
}

#[test]
fn invalid_bindings_fail_before_paint() {
    for data in [
        r#"{"internal_abilities":[6]}"#,
        r#"{"internal_abilities":[0,0]}"#,
        r#"{"anchors":[0,9999]}"#,
        r#"{"portrait_material":" "}"#,
        r#"{"portrait_material":"stock","portrait":"face"}"#,
        r#"{"portrait":"../face"}"#,
        r#"{"skin_portraits":{"red":"other#face"}}"#,
        r#"{"meter":"../icon"}"#,
        r#"{"levels":[{"conditions":["a"],"fraction":1}]}"#,
        r#"{"meter":"abc","levels":[{"conditions":[],"fraction":1}]}"#,
        r#"{"meter":"abc","levels":[{"conditions":["a"],"fraction":-1}]}"#,
        r#"{"meter":"abc","indicators":[{"conditions":["a"],"icon":"i","opacity":1}]}"#,
        r#"{"meter":"abc","levels":[{"conditions":["a"],"fraction":1}],"indicators":[{"conditions":["a"],"icon":"../i","opacity":1}]}"#,
        r#"{"meter":"abc","levels":[{"conditions":["a"],"fraction":1}],"indicators":[{"conditions":["a"],"icon":"i","opacity":2}]}"#,
        r#"{"icons":{"a":"other#asset"}}"#,
        r#"{"icons":{"":"portrait"}}"#,
        r#"{"icons":{"a":" "}}"#,
    ] {
        assert!(serde_json::from_str::<PackageHud>(data).unwrap().validate().is_err(), "{data}");
    }
    let too_many = PackageHud {
        icons: (0..65).map(|k| (format!("ability{k}"), "portrait".to_owned())).collect(),
        ..Default::default()
    };
    assert!(too_many.validate().is_err());
    assert!(serde_json::from_str::<PackageHud>(r#"{"unknown":true}"#).is_err());
}

#[test]
fn meter_choices_are_ordered_scoped_and_reversible() {
    let hud: PackageHud = serde_json::from_str(
        r#"{
        "meter":"idle",
        "levels":[
            {"conditions":["a","b"],"fraction":1.0},
            {"conditions":["a"],"fraction":0.5}
        ],
        "indicators":[
            {"conditions":["b"],"icon":"active","opacity":0.4},
            {"conditions":["a"],"icon":"portrait","opacity":1.0}
        ]
    }"#,
    )
    .unwrap();
    hud.validate().unwrap();
    assert_eq!(hud.pictures().collect::<Vec<_>>(), ["idle", "active", "portrait"]);
    let mut b = Bundle::default();
    b.set_package_hud(ID, &hud);
    let bound = &b.package_hud[ID];
    assert_eq!(bound.reading(|_| true), Some((1.0, "mod.test.meter#active", 0.4)));
    assert_eq!(bound.reading(|c| c == "a"), Some((0.5, ID, 1.0)));
    assert_eq!(bound.reading(|c| c == "b"), Some((0.0, "mod.test.meter#active", 0.4)));
    assert_eq!(bound.reading(|_| false), Some((0.0, "mod.test.meter#idle", 1.0)));
    assert_eq!(PackageHud::default().reading(|_| true), None);
}
