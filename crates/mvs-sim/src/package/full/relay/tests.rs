//! Component entry, reflection factors, direction and input rejection.
use super::*;
use crate::package::full::objects::Objects;
use serde_json::json;

#[cfg(feature = "package-parity")]
mod projected;

#[test]
fn upright_capsules_include_tangent_contacts() {
    let hit = |x, y| contact::overlaps([x, y], 4., [10., 20.], [6., 16.]);
    assert!(hit(20., 20.));
    assert!(hit(10., 40.));
    assert!(hit(16., 38.));
    assert!(!hit(17., 38.));
    assert!(!hit(20.1, 20.));
}

#[test]
fn projected_direction_and_handler_ratios_preserve_signs() {
    let dir = |x, y| pulse::direction(x, y, 0.2).1;
    assert_eq!(dir(0., 0.).y, 0.2);
    assert_eq!(dir(1., -0.1).y, -1.);
    assert_eq!(dir(1., -1.).y, -0.2);
    assert_eq!(dir(-5., 3.).x, -dir(5., 3.).x);
    assert_eq!(scaled(Some(8.), Some(4.), Some(6.)), Some(12.));
    assert_eq!(scaled(Some(8.), Some(0.), Some(6.)), Some(8.));
    assert_eq!(scaled(Some(8.), Some(Real::MIN_POSITIVE), Some(Real::MAX)), Some(8.));
}

#[test]
fn contacts_are_local_and_bounded() {
    let mut d = crate::package::body("mod.test.relay", Default::default());
    let source = json!({"bodies":{"@body:0":{"settings":{},"components":{}}}});
    serde_json::from_value::<Objects>(source).unwrap().install(&mut d).unwrap();
    let row = json!({
        "radius":100,
        "contact":{"radius":200,"bodies":{"0":[[4,6]]},"damage":[8,1400,12],"effect_scale":1}
    });
    let c: Relay = serde_json::from_value(row.clone()).unwrap();
    c.validate(&d).unwrap();
    for (field, bad) in [
        ("radius", json!(-1)),
        ("bodies", json!({"1":[[1,2]]})),
        ("bodies", json!({"0":[[6,4]]})),
        ("bodies", json!({"0":[[1,2],[1,2],[1,2]]})),
        ("montage", json!("Unknown")),
        ("damage", json!([1, 3, -1])),
    ] {
        let mut v = row.clone();
        v["contact"][field] = bad;
        assert!(serde_json::from_value::<Relay>(v).unwrap().validate(&d).is_err());
    }
    let impact = json!({"radius":125,"impact":{"minimum_vertical":0.1,"hit":{"Damage":5}}});
    let mut c: Relay = serde_json::from_value(impact).unwrap();
    c.validate(&d).unwrap();
    c.impact.as_mut().unwrap().hit.insert("Foreign".into(), mvs_data::Value::Bool(true));
    assert!(c.validate(&d).is_err());
    assert!(serde_json::from_value::<Relay>(json!({"radius":1,"extra":false})).is_err());
}
