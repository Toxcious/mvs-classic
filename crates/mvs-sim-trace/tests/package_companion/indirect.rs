//! Static links in the imported fighter. Native code can play a montage without
//! a data link, as rocket::self_overlap does. This check grants no loader exemption.

use serde_json::{Value, json};

const ACTOR: &str = "Cheese_SpawnedActor_C";
const SPAWNERS: [(&str, usize); 2] = [("Tom_and_Jerry_Cheese_Air_Montage", 4), ("Tom_and_Jerry_Cheese_Montage", 8)];

// Include keys as well as values. A lookup table can link a montage by its key.
fn links(value: &Value, path: &str, found: &mut Vec<String>) {
    let target = |s: &str| s.eq_ignore_ascii_case(ACTOR) || SPAWNERS.iter().any(|(m, _)| s.eq_ignore_ascii_case(m));
    match value {
        Value::Object(map) => {
            for (key, v) in map {
                let at = format!("{path}.{key}");
                if target(key) {
                    found.push(format!("{at} (key)"));
                }
                links(v, &at, found);
            }
        }
        Value::Array(values) => {
            for (i, v) in values.iter().enumerate() {
                links(v, &format!("{path}[{i}]"), found);
            }
        }
        Value::String(s) if target(s) => found.push(format!("{path} = {s}")),
        _ => {}
    }
}

#[test]
#[ignore = "requires the developer store"]
fn only_two_unlinked_montages_name_the_unregistered_actor() {
    let store = mvs_store::Store::open(mvs_store::dev_store_dir()).unwrap();
    let data = mvs_data::char_data(&store, "tomandjerry").unwrap();
    assert!(!mvs_sim::registry::registry().actors.contains(ACTOR));
    let mut expected = vec![format!("$.fighter.actors.{ACTOR} (key)")];
    for (name, i) in SPAWNERS {
        let at = format!("$.fighter.montages.{name}");
        let notify = &data.fighter.montages[name].notifies[i];
        assert_eq!(notify.cls, "AnimNotify_Spawner_C", "{at}.notifies[{i}]");
        expected.push(format!("{at} (key)"));
        expected.push(format!("{at}.name = {name}"));
        expected.push(format!("{at}.notifies[{i}].p.ActorClass = {ACTOR}"));
    }

    // Cover the tables, branches, other montages, actors and sequences together.
    // The sample buffer is numeric and cannot contain name references.
    let records = json!({
        "fighter": &data.fighter, "boxes": &data.boxes, "def": &data.def,
        "defExtra": &data.def_extra, "perks": &data.perks, "skinAudio": &data.skin_audio
    });
    let mut found = Vec::new();
    links(&records, "$", &mut found);
    found.sort_unstable();
    expected.sort_unstable();
    assert_eq!(found, expected, "recheck the spawners and their incoming links");
}
