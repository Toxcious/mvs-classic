//! Bind guest indices to the same local attack rows as normal controls.
//! The caller installs these rows and checks their targets before script binding.
use super::Move;
use mvs_data::{CharData, Value, fighter::AttackEntry, value::from_value};
use std::collections::BTreeMap;

const TABLES: [(&str, bool); 4] = [
    ("AttacksNormalGround", false),
    ("AttacksNormalAir", true),
    ("AttacksSpecialGround", false),
    ("AttacksSpecialAir", true),
];

pub(super) fn dodge(d: &CharData, name: &str) -> bool {
    let nav = &d.def.nav;
    nav.spot_dodge.as_deref() == Some(name)
        || nav.fwd_evade.as_deref() == Some(name)
        || nav.evades.iter().flatten().any(|row| row.attack_montage == name)
}

pub(super) fn moves(d: &CharData, names: &[String]) -> Result<Vec<Option<Move>>, String> {
    if names.is_empty() {
        return Ok(Vec::new());
    }
    if names.len() > 512 {
        return Err("script.moves exceeds 512 entries".into());
    }
    let mut indices = BTreeMap::new();
    for (i, name) in names.iter().enumerate() {
        if indices.insert(name.as_str(), i).is_some() {
            return Err(format!("script.moves[{i}] duplicate montage {name}"));
        }
        if dodge(d, name) {
            return Err(format!("script.moves[{i}] {name} is a dodge"));
        }
    }
    let mut out = vec![None; names.len()];
    for (key, air) in TABLES {
        let rows = d.fighter.pawn.get(key).and_then(Value::as_arr).ok_or_else(|| format!("missing {key}"))?;
        for (r, value) in rows.iter().enumerate() {
            let Some(name) = value.as_obj().and_then(|p| p.get("AttackMontage")).and_then(Value::as_str) else {
                continue;
            };
            let Some(&i) = indices.get(name) else { continue };
            if out[i].is_some() {
                return Err(format!("script.moves[{i}] ambiguous montage {name} at {key}[{r}]"));
            }
            let row: AttackEntry = from_value(value.clone()).map_err(|why| format!("{key}[{r}].{why}"))?;
            out[i] = Some(Move { air, row, script_only: false });
        }
    }
    if let Some(i) = out.iter().position(Option::is_none) {
        return Err(format!("script.moves[{i}] no local attack row for {}", names[i]));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{package::Definition, state::hash_of};
    use std::sync::Arc;

    fn definition() -> Definition {
        let mut def = Definition::new("mod.test.moves", Default::default()).unwrap();
        let d = Arc::make_mut(&mut def.0);
        d.fighter.pawn.insert("@simulation".into(), Value::Bool(true));
        for (key, _) in TABLES {
            d.fighter.pawn.insert(key.into(), Value::Arr(vec![]));
        }
        for (table, name, button) in [(0, "Palm", 0), (3, "Dive", 1)] {
            let row = serde_json::from_value(serde_json::json!({
                "AttackMontage":name, "RequiredButtonInput":button, "RequiredDirectionInput":4,
                "Conditions":[null, "PlayerInAirCondition_C"], "AllowPreAttackRotation":false
            }))
            .unwrap();
            d.fighter.pawn.insert(TABLES[table].0.into(), Value::Arr(vec![row]));
        }
        def
    }

    #[test]
    fn only_unambiguous_local_attacks_can_be_requested() {
        let mut def = definition();
        let d = Arc::make_mut(&mut def.0);
        let names = ["Palm".into()];
        assert!(moves(d, &["Missing".into()]).unwrap_err().contains("no local attack"));
        assert!(moves(d, &["Palm".into(), "Palm".into()]).unwrap_err().contains("duplicate"));
        assert!(moves(d, &vec!["Palm".into(); 513]).unwrap_err().contains("512"));
        d.def.nav.spot_dodge = Some("Palm".into());
        assert!(moves(d, &names).unwrap_err().contains("dodge"));
        d.def.nav.spot_dodge = None;
        let duplicate = d.fighter.pawn[TABLES[0].0].clone();
        d.fighter.pawn.insert(TABLES[1].0.into(), duplicate);
        assert!(moves(d, &names).unwrap_err().contains("ambiguous"));
    }

    #[test]
    fn full_guest_indices_and_pose_state_survive_snapshots() {
        use super::super::{Instance, Values};
        let config = || serde_json::from_str(r#"{"abi":1,"words":2,"reset":"stock","moves":["Dive","Palm"]}"#).unwrap();
        let short = Definition::new("mod.test.short", Default::default()).unwrap();
        assert!(short.with_script(config(), &[]).unwrap_err().contains("script.moves"));
        let guest = wat::parse_str(
            r#"(module
            (memory (export "memory") 1 1)
            (func (export "before_control"))
            (func (export "hit_given") (param f32)))"#,
        )
        .unwrap();
        let def = definition().with_script(config(), &guest).unwrap();
        let binding = def.1.unwrap();
        assert_eq!(binding.names, ["Dive", "Palm"]);
        let dive = binding.moves[0].as_ref().unwrap();
        assert!(dive.air && !dive.script_only);
        assert_eq!(dive.row.required_button_input, 1);
        assert_eq!(dive.row.conditions[1].as_deref(), Some("PlayerInAirCondition_C"));
        assert!(!binding.moves[1].as_ref().unwrap().air);
        let mut values = Values { instance: Some(Box::new(Instance::new(binding))), ..Default::default() };
        values[5] = 1.0_f32.to_bits().cast_signed();
        let saved = values.clone();
        values.instance.as_mut().unwrap().words[0] = 7;
        assert_ne!(hash_of(&values), hash_of(&saved));
        assert_eq!(values[5], saved[5]);
        values[5] = 0;
        values.clone_from(&saved);
        assert_eq!(hash_of(&values), hash_of(&saved));
        assert_eq!(values.instance.unwrap().words, [0, 0]);
    }
}
