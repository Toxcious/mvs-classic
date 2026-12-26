//! Ground-friction windows share one modifier map across montage layers.
use super::*;
use serde_json::json;

fn friction(key: Option<&str>, multiplier: f64) -> Notify {
    let mut n = state("AnimNotify_SetGroundFriction_C");
    n.p = serde_json::from_value(json!({"Friction Mult": multiplier})).unwrap();
    if let Some(key) = key {
        n.p.insert("Modify Name".into(), Value::Str(key.into()));
    }
    n
}

fn layers(last: &str) -> Timeline {
    let mut t = one();
    let first = &mut t.montages["Palm"];
    first.notifies = (0..7).map(|i| friction(Some(&format!("Key{i}")), 16.)).collect();
    let mut second = first.clone();
    second.name = "Slide".into();
    second.notifies = vec![friction(None, 16.), friction(Some(last), 0.)];
    t.montages.insert(second.name.clone(), second);
    t
}

#[test]
fn repeats_replace_a_factor_and_omission_uses_the_none_key() {
    layers("None").install(&mut body()).unwrap();
    layers("Key2").install(&mut body()).unwrap();
    let mut t = layers("Extra");
    layers("Extra").install(&mut body()).unwrap();
    t.montages["Slide"].notifies[1] = friction(Some("Extra"), 2.);
    let why = t.install(&mut body()).unwrap_err();
    assert!(why.contains("Slide.notifies[1]") && why.contains("8 distinct friction"), "{why}");
}

#[test]
fn finite_inputs_cannot_overflow_the_combined_friction() {
    let mut t = one();
    let notes = &mut t.montages["Palm"].notifies;
    for i in 0..7 {
        notes.push(friction(Some(&format!("Key{i}")), 1_000_000.));
    }
    notes.push(friction(None, 0.));
    let why = t.install(&mut body()).unwrap_err();
    assert!(why.contains("Friction Mult") && why.contains("0..16"), "{why}");
}
