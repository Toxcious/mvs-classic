//! A variant is selected and checked like any other independent fighter.
use super::{A, Directory, key};
use crate::packages::{menu, preflight};
use mvs_protocol::fighters::{FighterRow, same_gameplay};
use std::fs;

fn write(dir: &Directory, base: &str, changes: &str) {
    fs::write(
        dir.0.join("a/fighter.toml"),
        format!("format=2\nversion=1\nid='{A}'\nname='Alternate'\n[variant]\nbase='{base}'\n{changes}"),
    )
    .unwrap();
}

#[test]
fn variant_digests_pin_base_and_overrides_and_reject_unknown_fields() {
    let dir = Directory::new("variant-admission");
    let read = |base, changes| {
        write(&dir, base, changes);
        let report = preflight::report(&dir.0);
        assert_eq!(report["ok"], true, "{report}");
        let row = &report["packages"][0];
        assert_eq!(row["variant"]["base"], base);
        let loaded = dir.read().unwrap();
        let play = loaded.1.rows[0].play().unwrap();
        assert_eq!(loaded.0[0].play, play);
        let row = FighterRow {
            id: A.into(),
            name: "Alternate".into(),
            version: 1,
            page: String::new(),
            play: row["play_digest"].as_str().unwrap().into(),
        };
        assert!(row.valid());
        [row]
    };
    let a = read("shaggy", "");
    let b = read("taz", "");
    let c = read("shaggy", "hits=[{montage='Tap',damage=2}]");
    let d = read("shaggy", "hits=[{montage='Tap',damage=3}]");
    assert!(!same_gameplay(&a, &b));
    assert!(!same_gameplay(&a, &c));
    assert!(!same_gameplay(&c, &d));
    assert!(same_gameplay(&c, &read("shaggy", "hits=[{montage='Tap',damage=2}]")));
    for (base, changes, needle) in [
        ("mod.test.other", "", "variant.base"),
        ("missing", "", "variant.base"),
        ("shaggy", "unknown=2", "unknown"),
        ("shaggy", "hits=[{montage='Tap',unlisted=4}]", "unlisted"),
        ("shaggy", "hits=[{montage='Tap',damage=-1}]", "damage"),
        ("shaggy", "hits=[{montage='Tap',damage=2},{montage='Tap',base=1}]", "repeats"),
    ] {
        write(&dir, base, changes);
        let why = dir.read().unwrap_err();
        assert!(why.contains(needle), "{why}");
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn variant_menu_picks_and_prepared_match_keep_the_selected_id() {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let dir = Directory::new("variant-menu");
    let base = "shaggy";
    write(&dir, base, "");
    let plan = dir.read().unwrap();
    let bundle = mvs_ui::Bundle::load(&store, "menu").unwrap();
    let menu_data = bundle.menu.as_ref().unwrap();
    let mut tile = plan.roster().remove(0);
    let info = menu::variant_menu(menu_data, &plan.1.rows[0], &mut tile, |_| false).unwrap();
    let preview = mvs_ui::menu::screens::pre_match::setup::spec_of(&tile, "", 0).unwrap();
    assert_eq!(preview.key, base);
    assert_eq!(tile.fighter.as_deref(), Some(A));
    assert_eq!(info.display_name, "Alternate");
    assert_eq!(info.skins.len(), menu_data.fighters[base].skins.len());
    assert!(!tile.unpictured());
    let first = &info.signatures[0].slug;
    let slots = mvs_protocol::queue_rules::clean_fighter_perks(&serde_json::json!([first]), Some(A));
    let mut k = key(plan, A, "taz");
    k.setup.players[0].perks = mvs_sim::setup::perk_list(&slots);
    let prepared = crate::prepare::PrepareJob::headless(k, store).run().unwrap();
    let w = &prepared.world;
    assert_eq!(prepared.key.setup.players[0].character.as_deref(), Some(A));
    assert_eq!(w.names.str(w.fighter(w.players[0]).ch), base);
    assert_eq!(mvs_sim::package::roster_key(w, w.players[0]), A);
    assert_eq!(w.names.str(w.fixed.perks[0][0]), first.split_once('#').unwrap().1);
    assert!(prepared.key.packages.playing(w).contains(A));

    let suite = dir.0.join("trial.json");
    let json = serde_json::json!({"schema":1,"fighter":A,"cases":[{
        "name":"Find neutral","ticks":160,
        "inputs":[{"tick":100,"attack":true,"duration":2}],
        "expect":[{"tick":1,"damage":0}]
    }]});
    fs::write(&suite, json.to_string()).unwrap();
    let store_dir = std::path::PathBuf::from(std::env::var("MVS_STORE").unwrap());
    // The guide keeps the input script outside the fighter folder.
    let result = crate::packages::trial::report(&store_dir, &dir.0.join("a"), &suite, None);
    fs::remove_file(suite).unwrap();
    assert_eq!(result["ok"], true, "{result}");
    let hits = &result["variant_hit_counts"];
    assert!(result["reached"].as_array().unwrap().iter().any(|key| hits[key.as_str().unwrap()].as_u64().is_some()));
}
