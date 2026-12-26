//! Change one rule at a time in a complete, otherwise loadable fighter.
//! These checks stop at compilation, before any unsafe combination can run.
use mvs_sim::package::{Definition, reference_source};
use serde_json::{Value, json};

struct Source {
    json: Value,
    samples: Vec<u8>,
}

impl Source {
    fn compile(&self, source: &Value) -> Result<Definition, String> {
        Definition::new(super::ID, Default::default())?
            .with_simulation(&serde_json::to_vec(source).unwrap(), &self.samples)
    }

    fn reject(&self, fields: &[&str], change: impl FnOnce(&mut Value)) {
        let mut source = self.json.clone();
        change(&mut source);
        let Err(error) = self.compile(&source) else { panic!("accepted invalid {fields:?}") };
        assert!(fields.iter().all(|field| error.contains(*field)), "expected {fields:?}, got {error}");
    }
}

fn spawner<'a>(source: &'a mut Value, montage: &str, role: &str) -> &'a mut Value {
    source["timeline"]["montages"][montage]["notifies"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|n| n["p"]["ActorClass"] == role)
        .unwrap_or_else(|| panic!("missing {role} in {montage}"))
}

fn spawners(source: &Source) {
    const THROW: &str = "Shaggy_RockThrow_Ground_Montage";
    const WAVE: &str = "Shaggy_Rage_D_Montage";
    const BURST: &str = "Shaggy_Start_Ally_GroundNeutralSpecial_Montage";
    source.reject(&[THROW, ".p.AttachToActor", "CanBeReflected"], |s| {
        s["objects"]["bodies"]["@throw"]["settings"]["CanBeReflected"] = json!(true);
        spawner(s, THROW, "@throw")["p"]["AttachToActor"] = json!(true);
    });
    source.reject(&[THROW, ".p.Socket"], |s| {
        spawner(s, THROW, "@throw")["p"]["Socket"] = json!("NoSuchSocket");
    });
    source.reject(&[WAVE, ".p.Socket", "Root"], |s| {
        spawner(s, WAVE, "@wave")["p"]["Socket"] = json!("R_Hand");
    });
    for conditional in [false, true] {
        source.reject(&[BURST, ".p.DestroyAllActorsOnNotifyEnd", "MaxLifetime"], |s| {
            s["objects"]["bodies"]["@burst"]["settings"].as_object_mut().unwrap().remove("MaxLifetime");
            let n = spawner(s, BURST, "@burst");
            n["p"]["DestroyAllActorsOnNotifyEnd"] = json!(conditional);
            if conditional {
                n["cls"] = json!("AnimNotify_ConditionalSpawner_C");
                n["p"]["Conditions"] = json!(["RageCondition_C"]);
            }
        });
    }
}

fn state(class: &str, props: Value) -> Value {
    json!({"cls": class, "t": 0.0, "dur": 0.1, "state": true, "tick": "Queued", "track": 0, "p": props})
}

const MOVE: &str = "Shaggy_Heavy_D_Montage";

fn insert(s: &mut Value, entry: Value) {
    let rows = s["timeline"]["montages"][MOVE]["notifies"].as_array_mut().unwrap();
    let i = rows.partition_point(|n| n["t"].as_f64().unwrap() < 0.);
    rows.insert(i, entry);
}

fn grants(source: &Source) {
    let ally = || json!({"Buff": "@on_hit", "BuffSelf": false, "BuffAllAllies": true, "BuffDuration": 2.0});
    let mut explicit = source.json.clone();
    insert(&mut explicit, state("AnimNotify_ApplyBuff_C", ally()));
    source.compile(&explicit).unwrap();
    for (field, value) in [
        ("BuffSelf", json!(true)),
        ("Condition", json!("RageCondition_C")),
        ("DestroyBuffsOnNotifyEnd", json!(true)),
        ("BuffDuration", json!(0.0)),
    ] {
        source.reject(&[MOVE, &format!(".p.{field}")], |s| {
            let mut props = ally();
            props[field] = value;
            insert(s, state("AnimNotify_ApplyBuff_C", props));
        });
    }
    source.reject(&["BuffDuration", "status.on_hit.duration"], |s| {
        let mut props = ally();
        props.as_object_mut().unwrap().remove("BuffDuration");
        s["status"]["on_hit"]["duration"] = json!(0.0);
        insert(s, state("AnimNotify_ApplyBuff_C", props));
    });
    source.reject(&["status.perks", "@threshold", "parts.rage"], |s| {
        s["hooks"]["team_pickup_interval"] = Value::Null;
        s["hooks"]["spend_on_full_charge"] = json!(false);
        s["parts"]["rage"] = Value::Null;
    });
}

fn timelines(source: &Source) {
    for (class, field, value) in
        [("AnimNotify_SetNoWallSlide_C", "HitNoWallSlideCD", 1_000_000.), ("AnimNotify_Equip_C", "RandomWeight", 0.5)]
    {
        source.reject(&[MOVE, &format!(".p.{field}")], |s| {
            insert(s, state(class, json!({(field): value})));
        });
    }
    source.reject(&["sequences.", "AnimNotify_BlockFastFall_C"], |s| {
        let entries = s["timeline"]["sequences"].as_object_mut().unwrap().values_mut().next().unwrap();
        *entries = Value::Array(vec![state("AnimNotify_BlockFastFall_C", json!({}))]);
    });
    // Repurpose a hurt shape without taking any existing attack's tags.
    // In one case only the wrong dimension exists, in the other the right
    // dimension exists exclusively on a KnockBack component.
    for knockback in [false, true] {
        source.reject(&[MOVE, "HitBoxTags", "got 0"], |s| {
            let planar = s["motion"]["use_2d"].as_bool().unwrap();
            let shape = s["geometry"]["shapes"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|shape| shape["kind"] == "hurt")
                .unwrap();
            shape["kind"] = json!("hit");
            let tag = if planar == knockback { "ProbeHand2D" } else { "ProbeHand" };
            shape["tags"] = json!([tag]);
            let name = shape["name"].clone();
            if knockback {
                let excluded = s["motion"]["knock_back_shapes"].as_array_mut().unwrap();
                if !excluded.contains(&name) {
                    excluded.push(name);
                }
            }
            insert(s, state("AnimNotify_Hitframe_C", json!({"HitBoxTags": ["ProbeHand"]})));
        });
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn invalid_rules_fail_at_compilation() {
    let store = mvs_store::Store::open(mvs_store::dev_store_dir()).unwrap();
    let data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
    let (bytes, samples) = reference_source(&data.chars["shaggy"]);
    let source = Source { json: serde_json::from_slice(&bytes).unwrap(), samples };
    source.compile(&source.json).unwrap();
    spawners(&source);
    grants(&source);
    timelines(&source);
    for (field, base) in [("nav_sets", "nav"), ("anim_sets", "anim"), ("timings", "timing")] {
        source.reject(&[&format!("motion.{field}")], |s| {
            s["motion"][field] = json!({"alternate": s["motion"][base]});
        });
    }
    source.reject(&["motion.blend"], |s| {
        s["motion"]["blend"] = json!({
            "onTrue":"alternate", "onFalse":"base", "blendTime":{},
            "blendType":"Linear", "resetChildOnActivation":false
        });
    });
}
