//! Owner-only statuses. Grant order, expiry and removals run through the
//! ordinary buff sweep. A marker can neither name a foreign class nor grant
//! another marker during its own removal.
use crate::{World, fighter::FighterId};
use mvs_data::{Props, Value, fighter::Map};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
pub(crate) struct Marker {
    replace: bool,
    refresh: bool,
    blockers: Vec<String>,
    breaks: Vec<String>,
    speed: Option<f64>,
    charge: Option<f64>,
    burst: bool,
}

pub(in crate::package::full) fn index(s: &str, limit: u8) -> Option<u8> {
    if !(1..=2).contains(&s.len()) || (s.len() > 1 && s.starts_with('0')) || !s.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    s.parse().ok().filter(|&n| n < limit)
}

pub(crate) fn valid(name: &str) -> bool {
    name.strip_prefix("@mark:").and_then(|s| index(s, 64)).is_some()
}

pub(super) fn install(markers: Map<Marker>, rows: &mut Map<Props>) -> Result<(), String> {
    let mut charge = 0;
    let mut speed = 0;
    for (name, m) in &markers {
        if !valid(name) {
            return Err(format!("status.markers.{name} expected @mark:0..63"));
        }
        let mut p = super::base();
        p.insert("CanOverride".into(), Value::Bool(m.replace));
        p.insert("CanRefresh".into(), Value::Bool(m.refresh));
        if m.burst {
            if !rows.contains_key("Buff_ApplyConfetti_C") {
                return Err(format!("status.markers.{name}.burst requires Buff_ApplyConfetti_C in status.shared"));
            }
            p.insert("@burst".into(), Value::Bool(true));
        }
        let mut state = Props::new();
        state.insert("Group".into(), Value::Str("None".into()));
        for (field, refs) in [("BlockerBuffs", &m.blockers), ("BreakBuffs", &m.breaks)] {
            if refs.len() > 64 {
                return Err(format!("status.markers.{name}.{field} exceeds 64 references"));
            }
            for (i, key) in refs.iter().enumerate() {
                if !markers.contains_key(key) || refs[..i].contains(key) {
                    return Err(format!("status.markers.{name}.{field}[{i}] missing or repeated marker {key}"));
                }
            }
            if !refs.is_empty() {
                state.insert(field.into(), Value::Arr(refs.iter().cloned().map(Value::Str).collect()));
            }
        }
        p.insert("StateInfo".into(), Value::Obj(state));
        // Even if all scaling markers are granted at once, the product stays
        // within 1/16..16. Neither expiration nor a blocked grant can exceed it.
        for (field, factor, count) in [("SpeedMod", m.speed, &mut speed), ("ChargeMod", m.charge, &mut charge)] {
            if let Some(v) = factor {
                *count += 1;
                if !(0.5..=2.).contains(&v) || *count > 4 {
                    return Err(format!("status.markers.{name}.{field} expected 0.5..2 on at most four markers"));
                }
                p.insert(field.into(), Value::Num(v));
                p.insert(format!("{field}Type"), Value::Num(1.));
            }
        }
        rows.insert(name.clone(), p);
    }
    Ok(())
}

/// A live marker on the dealer may select the shared counter's burst at cap.
pub(crate) fn burst(w: &World, f: FighterId) -> bool {
    let d = crate::fighter::common::data_of(w, f);
    if !mvs_data::is_package_key(&d.key) {
        return false;
    }
    let Some(rows) = d.fighter.buffs.as_ref() else {
        return false;
    };
    w.fighter(f)
        .buffs
        .buffs
        .iter()
        .any(|b| b.frames > 0. && rows.get(w.names.str(b.cls)).is_some_and(|p| p.contains_key("@burst")))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn compile(json: &str) -> Result<Map<Props>, String> {
        let mut rows = Map::new();
        install(serde_json::from_str(json).map_err(|e| e.to_string())?, &mut rows)?;
        Ok(rows)
    }

    #[test]
    fn only_canonical_local_names() {
        for s in ["@mark:", "@mark:00", "@mark:+1", "@mark:64", "@mark:１", "@mark:1#other", "@rescue"] {
            assert!(!valid(s), "{s}");
        }
        for i in 0..64 {
            assert!(valid(&format!("@mark:{i}")));
        }
    }

    #[test]
    fn owner_markers_compile_as_single_stack_parent_buffs() {
        let rows=compile(r#"{"@mark:0":{"replace":true,"speed":0.8,"blockers":["@mark:1"]},"@mark:1":{"breaks":["@mark:0"],"charge":1.5}}"#).unwrap();
        assert_eq!(rows["@mark:0"]["SpeedMod"], Value::Num(0.8));
        assert_eq!(rows["@mark:1"]["ChargeModType"], Value::Num(1.));
        assert_eq!(rows["@mark:0"]["CanOverride"], Value::Bool(true));
        assert_eq!(rows["@mark:1"]["MaxStacks"], Value::Num(1.));
        let state = rows["@mark:1"]["StateInfo"].as_obj().unwrap();
        assert_eq!(state["BreakBuffs"], Value::Arr(vec![Value::Str("@mark:0".into())]));
    }

    #[test]
    #[cfg(feature = "package-parity")]
    #[ignore = "needs MVS_STORE"]
    fn marker_perks_block_break_and_restore_without_touching_a_mirror() {
        use crate::{
            MatchSetup,
            combat::buffs::spawn_buff,
            package::{Definition, hud_condition, lab_world, reference_source},
            setup::MatchPlayer,
            snapshot::SnapshotRing,
            state::hash_of,
        };
        use serde_json::json;
        const ID: &str = "mod.test.alternate";
        let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
        let data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
        let (json, samples) = reference_source(&data.chars["shaggy"]);
        let mut source: serde_json::Value = serde_json::from_slice(&json).unwrap();
        source["status"]["markers"] = json!({
            "@mark:0":{"blockers":["@mark:1"]},
            "@mark:1":{"breaks":["@mark:0"], "speed":1.25}
        });
        source["status"]["perks"]["first"] = json!({"buffs":["@mark:0"],"spawnOnAllies":false});
        let def = Definition::new(ID, Default::default())
            .unwrap()
            .with_simulation(&serde_json::to_vec(&source).unwrap(), &samples)
            .unwrap();
        let setup = MatchSetup {
            players: [true, false]
                .map(|perk| MatchPlayer {
                    character: Some(ID.into()),
                    perks: if perk { vec![format!("{ID}#first")] } else { vec![] },
                    ..Default::default()
                })
                .into(),
            ..Default::default()
        };
        let mut w = lab_world(data, 7, &setup, &[def]).unwrap();
        let (owner, mirror) = (w.players[0], w.players[1]);
        let (first, next) = (w.lit("@mark:0"), w.lit("@mark:1"));
        let speed = w.fighter(owner).buffs.speed_mod;
        let mut ring = SnapshotRing::new(1, &w);
        ring.save(0, &w);
        let replay = |w: &mut World| {
            assert_eq!(hud_condition(w, owner, "@has:0"), Some(true));
            spawn_buff(w, owner, next, 1., Some(1), Some(owner), false, None).unwrap();
            assert!(spawn_buff(w, owner, first, 1., Some(1), Some(owner), false, None).is_none());
            assert_eq!(hud_condition(w, owner, "@lacks:0"), Some(true));
            assert_eq!(hud_condition(w, owner, "@has:1"), Some(true));
            assert_eq!(hud_condition(w, mirror, "@has:1"), Some(false));
            assert_eq!(w.fighter(owner).buffs.speed_mod.to_bits(), (speed * 1.25).to_bits());
            hash_of(w)
        };
        let hash = replay(&mut w);
        assert!(ring.load(0, &mut w));
        assert_eq!(hash, replay(&mut w));
    }

    #[test]
    fn undeclared_dependencies_and_unbounded_modifiers_are_refused() {
        for bad in [
            r#"{"@mark:0":{"breaks":["@mark:1"]}}"#,
            r#"{"@mark:0":{"blockers":["Buff_Ice_C"]}}"#,
            r#"{"@mark:0":{"blockers":["@mark:0","@mark:0"]}}"#,
            r#"{"@mark:0":{"burst":true}}"#,
            r#"{"@mark:0":{"charge":0}}"#,
            r#"{"@mark:0":{"speed":2.1}}"#,
            r#"{"@mark:0":{"speed":2},"@mark:1":{"speed":2},"@mark:2":{"speed":2},"@mark:3":{"speed":2},"@mark:4":{"speed":2}}"#,
        ] {
            assert!(compile(bad).is_err(), "{bad}");
        }
    }
}
