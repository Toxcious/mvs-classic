//! Budget the same group once per window and retain declaration order.
use super::*;
use serde_json::json;

fn row() -> Branch {
    Branch {
        attack: "Palm".into(),
        button: "EActionButton::AB_None".into(),
        direction: "EActionDirection::AD_Default".into(),
        conditions: vec![],
        priority: 0,
        ability_slot: None,
        allow_pre_attack_rotation: false,
        display_name: None,
        unique_id: "Reply".into(),
    }
}

fn repeated(windows: usize, rows: usize) -> Timeline {
    let mut t = one();
    let mut n = state("AnimNotify_BranchWindow_C");
    n.p = serde_json::from_value(json!({"MakeBranchesAutomatic": true,"BranchGroups":["Ground"]})).unwrap();
    t.montages["Palm"].notifies = vec![n; windows];
    t.branch_groups.insert("Ground".into(), BranchGroup { branch_groups: None, branches: Some(vec![row(); rows]) });
    t
}

#[test]
fn shared_and_cyclic_groups_count_once_per_window_without_reordering_the_source() {
    let mut t = repeated(4, 256);
    t.branch_groups["Ground"].branch_groups = Some(vec!["Again".into(), "Ground".into(), "Again".into()]);
    t.branch_groups.insert("Again".into(), BranchGroup { branch_groups: Some(vec!["Ground".into()]), branches: None });
    let mut d = body();
    let order = serde_json::to_vec(&t.branch_groups).unwrap();
    t.install(&mut d).unwrap();
    assert_eq!(serde_json::to_vec(&d.fighter.branch_groups).unwrap(), order);
    assert!(repeated(5, 256).install(&mut body()).unwrap_err().contains("expanded branch rows"));
    let mut t = repeated(4, 256);
    let n = &mut t.montages["Palm"].notifies[0];
    n.p.insert("Branches".into(), serde_json::from_value(json!([row()])).unwrap());
    assert!(t.install(&mut body()).unwrap_err().contains("expanded branch rows"));
}

#[test]
fn automatic_windows_bound_guard_and_exclusion_costs_even_on_short_timelines() {
    let guarded = || {
        let mut t = repeated(2, 256);
        for r in t.branch_groups["Ground"].branches.as_mut().unwrap() {
            r.conditions = vec![None; 8];
        }
        t
    };
    guarded().install(&mut body()).unwrap();
    let mut t = guarded();
    let n = &mut t.montages["Palm"].notifies[0];
    n.p.insert("BranchesToExclude".into(), Value::Arr(vec![Value::Str("Palm".into())]));
    assert!(t.install(&mut body()).unwrap_err().contains("exclusion"));
}

#[test]
fn group_labels_and_ids_cannot_expand_unbounded_strings() {
    let mut t = repeated(1, 1);
    t.branch_groups["Ground"].branches.as_mut().unwrap()[0].unique_id = "x".repeat(513);
    assert!(t.install(&mut body()).unwrap_err().contains("UniqueId"));
    let mut t = repeated(1, 1);
    t.branch_groups["Ground"].branches.as_mut().unwrap()[0].display_name = Some("x".repeat(513));
    assert!(t.install(&mut body()).unwrap_err().contains("DisplayName"));
}

#[test]
fn empty_groups_still_pay_for_repeated_lookups_and_window_polling() {
    repeated(64, 0).install(&mut body()).unwrap();
    assert!(repeated(65, 0).install(&mut body()).unwrap_err().contains("64 branch windows"));
    let mut t = repeated(16, 0);
    t.branch_groups["Ground"].branch_groups = Some(vec!["Ground".into(); 64]);
    assert!(t.install(&mut body()).unwrap_err().contains("branch group links"));
}

#[test]
fn distant_windows_do_not_stack_but_long_holds_and_fast_playback_can_join_them() {
    let spaced = || {
        let mut t = repeated(540, 24);
        let m = &mut t.montages["Palm"];
        m.length = 100.;
        for (i, n) in (0u16..).zip(&mut m.notifies) {
            n.t = f64::from(i) * 0.1;
        }
        t
    };
    spaced().install(&mut body()).unwrap();
    let mut t = spaced();
    t.montages["Palm"].rate_scale = 300.;
    assert!(t.install(&mut body()).unwrap_err().contains("expanded branch rows"));
    let mut t = spaced();
    for n in &mut t.montages["Palm"].notifies {
        n.dur = 5.;
    }
    assert!(t.install(&mut body()).unwrap_err().contains("expanded branch rows"));
}

#[test]
fn a_link_to_a_distant_section_collects_windows_on_both_sides() {
    let split = || {
        let mut t = repeated(5, 256);
        let m = &mut t.montages["Palm"];
        for (i, n) in m.notifies.iter_mut().enumerate() {
            n.t = if i < 2 { 0.01 } else { 0.95 };
        }
        t
    };
    split().install(&mut body()).unwrap();
    let mut t = split();
    t.montages["Palm"].sections[1].next = Some("Begin".into());
    assert!(t.install(&mut body()).unwrap_err().contains("expanded branch rows"));
}
