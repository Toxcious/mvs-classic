//! Check guest word, marker and equipment dependencies in ordinary condition lists.
//! Only the local rows that name a predicate install it for that fighter.
use super::status::markers;
use crate::{
    World,
    combat::conditions::Predicate,
    fighter::FighterId,
    names::{Name, Names},
    package::script,
    registry::entries::Condition,
};
use mvs_data::{CharData, Props, Value};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Word {
    index: usize,
    zero: bool,
}

impl Word {
    fn parse(name: &str) -> Option<Self> {
        let (prefix, digits) = name.split_once(':')?;
        let zero = match prefix {
            "@word" => false,
            "@zero" => true,
            _ => return None,
        };
        if !(1..=4).contains(&digits.len())
            || (digits.starts_with('0') && digits.len() > 1)
            || !digits.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        let index = digits.parse().ok()?;
        (index < 1024).then_some(Self { index, zero })
    }

    fn matches(self, value: i32) -> bool {
        (value == 0) == self.zero
    }
}

pub(super) fn valid(name: &str) -> bool {
    Word::parse(name).is_some()
        || local(name)
        || matches!(
            name,
            "Ability0Ready_C"
                | "Ability0NotReady_C"
                | "Ability1Ready_C"
                | "Ability1NotReady_C"
                | "Ability2Ready_C"
                | "Ability2NotReady_C"
                | "Ability3Ready_C"
                | "Ability4Ready_C"
                | "Ability4ReadyNot_C"
                | "Ability5Ready_C"
                | "Ability5NotReady_C"
                | "Charge100Percent_C"
                | "ChargeBetween50_100Percent_C"
                | "DownStickCondition_C"
        )
}

fn local(name: &str) -> bool {
    if name == "@hold_full" {
        return true;
    }
    let Some((kind, arg)) = name.split_once(':') else {
        return false;
    };
    match kind {
        "@has" | "@lacks" => markers::index(arg, 64).is_some(),
        "@last_not_item" => markers::index(arg, 8).is_some(),
        "@visible" | "@hidden" | "@equipped" | "@unequipped" => {
            (1..=64).contains(&arg.len())
                && arg.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
        }
        _ => false,
    }
}

fn check_local(d: &CharData, name: &str) -> Result<(), String> {
    let Some((kind, arg)) = name.split_once(':') else {
        return Ok(());
    };
    match kind {
        "@has" | "@lacks" => {
            let key = format!("@mark:{arg}");
            if !d.fighter.buffs.as_ref().is_some_and(|b| b.contains_key(&key)) {
                return Err(format!("condition {name} requires status.markers.{key}"));
            }
        }
        "@visible" | "@hidden" if !d.def.sub_meshes.iter().any(|tag| tag == arg) => {
            return Err(format!("condition {name} requires a declared submesh"));
        }
        "@last_not_item" => {
            super::items::resolve(d, &format!("@item:{arg}"))?;
        }
        // Equip tags are independent of mesh visibility. They can exist even
        // on a character without a mesh component for a particular tag.
        _ => {}
    }
    Ok(())
}

/// Read a package display condition from the same state as the simulation.
/// No script calls, extra name interning or advancing the condition are needed.
pub fn hud_condition(w: &World, f: FighterId, cond: &str) -> Option<bool> {
    if !local(cond) {
        return None;
    }
    let fighter = w.fighter(f);
    if cond == "@hold_full" {
        return Some(fighter.charge.hold_charge.as_ref().is_some_and(|h| h.at_max));
    }
    let (kind, arg) = cond.split_once(':')?;
    Some(match kind {
        "@has" | "@lacks" => {
            let present = fighter
                .buffs
                .buffs
                .iter()
                .any(|b| b.frames > 0. && w.names.str(b.cls).strip_prefix("@mark:") == Some(arg));
            present == (kind == "@has")
        }
        "@visible" | "@hidden" => {
            let tag = w.names.get(arg)?;
            fighter.pose.sub_hidden.contains(&tag) == (kind == "@hidden")
        }
        "@equipped" | "@unequipped" => {
            let present = w.names.get(arg).is_some_and(|tag| fighter.pose.equipped.contains(&tag));
            present == (kind == "@equipped")
        }
        "@last_not_item" => {
            use crate::actors::world_actor::{actor_cls, actor_dead};
            let last = fighter.items.spawned_actors.iter().rev().copied().find(|&a| !actor_dead(w, a));
            let hit = last.and_then(|a| actor_cls(w, a)).is_some_and(|cls| {
                w.names.str(cls).strip_prefix("@actor.item.").and_then(|item| item.split_once('#'))
                    == Some((arg, w.names.str(fighter.ch)))
            });
            !hit
        }
        _ => return None,
    })
}

// Attack and inline branch rows keep their original property bags. A
// notify can also have one Condition or BranchWindowConditions of its own.
fn fields<'a>(p: &'a Props, add: &mut impl FnMut(&'a str)) {
    if let Some(name) = p.get("Condition").and_then(Value::as_str) {
        add(name);
    }
    for key in ["Conditions", "BranchWindowConditions"] {
        if let Some(rows) = p.get(key).and_then(Value::as_arr) {
            for name in rows.iter().filter_map(Value::as_str) {
                add(name);
            }
        }
    }
}

enum Source {
    Word(Word),
    Attachment,
    Capture,
    Local,
}

fn referenced(d: &CharData) -> BTreeMap<&str, Source> {
    let mut result = BTreeMap::new();
    if !super::active(d) {
        return result;
    }
    let mut add = |name| {
        if matches!(name, "@attached" | "@detached") {
            result.insert(name, Source::Attachment);
        } else if name == "@holding" {
            result.insert(name, Source::Capture);
        } else if local(name) {
            result.insert(name, Source::Local);
        } else if let Some(word) = Word::parse(name) {
            result.insert(name, Source::Word(word));
        }
    };
    let f = &d.fighter;
    for key in ["AttacksNormalGround", "AttacksNormalAir", "AttacksSpecialGround", "AttacksSpecialAir"] {
        if let Some(rows) = f.pawn.get(key).and_then(Value::as_arr) {
            for p in rows.iter().filter_map(Value::as_obj) {
                fields(p, &mut add);
            }
        }
    }
    for row in d.def.nav.evades.iter().flatten() {
        for name in row.conditions.iter().flatten() {
            add(name);
        }
    }
    for row in f.branch_groups.values().flat_map(|g| g.branches.iter().flatten()) {
        for name in row.conditions.iter().flatten() {
            add(name);
        }
    }
    let sequences = d.def.seq_notifies.values().flatten();
    for n in f.montages.values().flat_map(|m| &m.notifies).chain(sequences) {
        fields(&n.p, &mut add);
        if let Some(rows) = n.p.get("Branches").and_then(Value::as_arr) {
            for p in rows.iter().filter_map(Value::as_obj) {
                fields(p, &mut add);
            }
        }
    }
    for taunt in &d.def.taunts {
        for name in &taunt.conds {
            add(name);
        }
    }
    for taunt in f.taunt_table.iter().flat_map(|t| t.values()) {
        for name in &taunt.conds {
            add(name);
        }
    }
    result
}

pub(super) fn check_words(d: &CharData, words: usize) -> Result<(), String> {
    for (name, source) in referenced(d) {
        match source {
            Source::Local => check_local(d, name)?,
            Source::Capture if !super::capture::installed(d) => {
                return Err(format!("condition {name} requires simulation.capture"));
            }
            Source::Attachment if !super::equipment::installed(d) => {
                return Err(format!("condition {name} requires simulation.attachment"));
            }
            Source::Word(word) if word.index >= words => {
                return Err(format!("condition {name} needs script word {}, only {words} available", word.index));
            }
            _ => {}
        }
    }
    Ok(())
}

pub(super) fn bind(names: &mut Names, d: &CharData) {
    let owner = names.intern(&d.key);
    for (name, source) in referenced(d) {
        // These declarations install their own condition handlers.
        if matches!(source, Source::Attachment | Source::Capture) {
            continue;
        }
        let id = names.intern(name);
        names.conditions.insert((owner, id), Condition::Shared(Predicate::Package(id)));
    }
}

pub(in crate::package) fn test(w: &World, f: FighterId, id: Name) -> Option<bool> {
    let Some(word) = Word::parse(w.names.str(id)) else {
        return hud_condition(w, f, w.names.str(id));
    };
    // Copies can share the fighter definition without owning a guest.
    Some(script::scripted(w, f) && word.matches(script::word(w, f, word.index)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marker_and_mesh_conditions_are_bound_only_for_declared_inputs() {
        for name in ["@has:01", "@lacks:64", "@visible:CAP", "@hidden:", "@last_not_item:8", "@equipped:foreign.0"] {
            assert!(!valid(name), "{name}");
        }
        let mut d = crate::package::body("mod.test.turn", Default::default());
        d.fighter.pawn.insert("@simulation".into(), Value::Bool(true));
        d.def.taunts.push(mvs_data::fighter::Taunt {
            montage: "A".into(),
            conds: ["@has:0", "@lacks:0", "@hidden:ring", "@unequipped:stone", "@hold_full"].map(str::to_owned).into(),
        });
        assert!(check_words(&d, 0).unwrap_err().contains("@mark:0"));
        d.fighter.buffs = Some([("@mark:0".into(), Props::new())].into());
        assert!(check_words(&d, 0).unwrap_err().contains("submesh"));
        d.def.sub_meshes.push("ring".into());
        check_words(&d, 0).unwrap();
        let mut names = Names::default();
        bind(&mut names, &d);
        assert_eq!(names.conditions.len(), 5);
    }

    #[test]
    fn both_attachment_conditions_require_an_owner_and_keep_their_own_handler() {
        for condition in ["@attached", "@detached"] {
            let mut d = crate::package::body("mod.test.check", Default::default());
            d.fighter.pawn.insert("@simulation".into(), Value::Bool(true));
            d.def.taunts.push(mvs_data::fighter::Taunt { montage: "Show".into(), conds: vec![condition.into()] });
            let why = check_words(&d, 0).unwrap_err();
            assert!(why.contains(condition) && why.contains("simulation.attachment"), "{why}");

            d.def.sub_meshes.push("gear".into());
            let gear: super::super::equipment::Attachment = serde_json::from_str(r#"{"tag":"gear"}"#).unwrap();
            gear.install(&mut d).unwrap();
            check_words(&d, 0).unwrap();
            let mut names = Names::default();
            super::super::equipment::bind(&mut names, &d);
            bind(&mut names, &d);
            let key = (names.get(&d.key).unwrap(), names.get(condition).unwrap());
            assert!(matches!(names.conditions.get(&key), Some(Condition::Fn(_))));
        }
    }

    #[test]
    fn predicates_have_one_spelling_per_word_and_sense() {
        for name in [
            "@word:",
            "@zero:01",
            "@word:+1",
            "@word:-1",
            "@word: 2",
            "@zero:1024",
            "@Word:0",
            "@word:3:0",
            "@word:foo",
            "!@zero:0",
            "@word:１２",
        ] {
            assert!(!valid(name), "{name}");
        }
        for (name, index, zero) in [("@word:0", 0, false), ("@zero:1023", 1023, true)] {
            let word = Word::parse(name).unwrap();
            assert_eq!(word.index, index);
            for value in [i32::MIN, -1, 0, 1, i32::MAX] {
                assert_eq!(word.matches(value), (value == 0) == zero);
            }
        }
    }

    #[test]
    fn evade_notify_and_inline_branch_inputs_are_checked() {
        let mut d = crate::package::body("mod.test.check", Default::default());
        d.fighter.pawn.insert("@simulation".into(), Value::Bool(true));
        d.def.nav.evades = Some(
            serde_json::from_str(
                r#"[{
            "RequiredButtonInput":3,"RequiredDirectionInput":4,"AttackMontage":"Duck",
            "Conditions":["@word:0"],"AllowPreAttackRotation":false
        }]"#,
            )
            .unwrap(),
        );
        let entries = serde_json::from_str(
            r#"[{
            "cls":"AnimNotify_BranchWindow_C","t":0,"dur":1,"state":true,"tick":"Queued","track":0,
            "p":{"BranchWindowConditions":["@word:1"],"Branches":[{"Conditions":["@word:2"]}]}
        },{
            "cls":"Ak_OneShotWithCondition_C","t":1,"dur":0,"state":false,"tick":"Queued","track":0,
            "p":{"Condition":"@word:3"}
        }]"#,
        )
        .unwrap();
        d.def.seq_notifies.insert("Tap".into(), entries);
        for i in 0..4 {
            assert!(check_words(&d, i).unwrap_err().contains(&format!("@word:{i}")));
        }
        check_words(&d, 4).unwrap();
    }

    #[test]
    fn conditions_use_local_words_and_ignore_unrelated_strings() {
        let mut d = crate::package::body("mod.test.check", Default::default());
        d.fighter.pawn.insert("@simulation".into(), Value::Bool(true));
        let rows = serde_json::from_str(r#"[{"AttackMontage":"@word:99","Conditions":[null,"@word:1","@equipped"]}]"#)
            .unwrap();
        d.fighter.pawn.insert("AttacksSpecialGround".into(), rows);
        d.def.taunts.push(mvs_data::fighter::Taunt { montage: "Show".into(), conds: vec!["@zero:2".into()] });
        assert!(check_words(&d, 0).unwrap_err().contains("@word:1"));
        assert!(check_words(&d, 2).unwrap_err().contains("@zero:2"));
        check_words(&d, 3).unwrap();
        let mut names = Names::default();
        bind(&mut names, &d);
        let owner = names.get(&d.key).unwrap();
        let other = names.intern("mod.test.other");
        for name in ["@word:1", "@zero:2"] {
            let id = names.get(name).unwrap();
            assert!(
                matches!(names.conditions.get(&(owner,id)), Some(Condition::Shared(Predicate::Package(k))) if *k == id)
            );
            assert!(!names.conditions.contains_key(&(other, id)));
        }
        assert_eq!(names.conditions.len(), 2);
    }
}
