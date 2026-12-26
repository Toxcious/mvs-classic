//! Run actual package moves and replay the boundary of each effect from a snapshot.
#![cfg(feature = "custom-fighters")]
use mvs_sim::{
    InputState, MatchSetup, World,
    fighter::anim::branches::cond,
    package::{Definition, Guard, Profile},
    setup::MatchPlayer,
    state::hash_of,
    world::{blast, flow, items, reset},
};
const MANIFEST: &str = include_str!("../../../examples/lab-fighters/kite/fighter.toml");
const KITE: &str = include_str!("../../../examples/lab-fighters/kite/moves/main.toml");
const ID: &str = "mod.example.kite";
const FOES: [Option<&str>; 4] = [None, Some(ID), Some("shaggy"), Some("rick")];

fn definition(script: &str) -> Result<Definition, String> {
    let mut m: serde_json::Value =
        serde_json::from_slice(&mvs_fighter_format::author::header_text(MANIFEST).unwrap()).unwrap();
    let mut guards: Vec<Guard> = serde_json::from_value(m["guards"].take()).unwrap();
    if script.contains("quick_charge") {
        guards.push(Guard::HasBuff {
            name: "boost".into(),
            class: "Buff_Perk_AbilityCooldownReduction_Small_C".into(),
            exact: true,
        });
        guards.push(Guard::HasBuff {
            name: "slow".into(),
            class: "Buff_Perk_DamageReduction_Small_C".into(),
            exact: true,
        });
    }
    let profile =
        Profile { speed: m["speed"].as_f64().unwrap(), jump: m["jump"].as_f64().unwrap(), ..Default::default() };
    Definition::new(ID, profile)?.with_guards(guards)?.with_moves(script)
}

fn build(foe: Option<&str>, script: &str, with_items: bool) -> World {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let native: Vec<_> = foe.filter(|k| *k != ID).into_iter().collect();
    let mut data = mvs_data::GameData::load(&store, &native, "trainingroomsmall").unwrap();
    data.buff_defaults = Some(mvs_data::shared(&store, mvs_data::path::BUFF_DEFAULTS).unwrap());
    assert_eq!(data.buff_defaults.as_ref().unwrap().len(), data.buff_supers.len());
    let players = std::iter::once(ID)
        .chain(foe)
        .map(|id| MatchPlayer { character: Some(id.into()), ..Default::default() })
        .collect();
    let mut setup = MatchSetup { players, ..Default::default() };
    if with_items {
        setup.mutators.push("Mutator_RandomItemSpawns".into());
    }
    mvs_sim::package::lab_world(data, 7, &setup, &[definition(script).unwrap()]).unwrap()
}

fn replay(w: &mut World, act: impl Fn(&mut World)) {
    let mut restored = w.clone();
    act(w);
    act(&mut restored);
    assert_eq!(hash_of(w), hash_of(&restored));
}
fn step(w: &mut World, button: &str) {
    let mut inputs = vec![InputState::default(); w.players.len()];
    inputs[0].item = button == "item";
    inputs[0].attack = button == "attack";
    inputs[0].special = matches!(button, "special" | "up");
    if button == "up" {
        inputs[0].y = 1.;
    }
    replay(w, |w| w.step(&inputs));
}
fn check(w: &mut World, key: &str) -> bool {
    let g = w.names.get(&format!("@guard.{key}")).unwrap();
    cond(w, w.players[0], g)
}
fn settle(w: &mut World) {
    let idle = vec![InputState::default(); w.players.len()];
    for _ in 0..90 {
        w.step(&idle);
    }
}
fn ko(w: &mut World) {
    let f = w.players[0];
    w.fighter_mut(f).body.x = 100000.;
    blast::check_blast(w, f);
    assert_ne!(w.fighter(f).life.dead, 0.);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn kite_stock_and_consume() {
    for foe in FOES {
        let mut w = build(foe, KITE, false);
        assert!(check(&mut w, "sail") && check(&mut w, "breeze"));
        step(&mut w, "");
        assert!(!check(&mut w, "spool"));
        settle(&mut w);
        let f = w.players[0];
        let mut blocked = w.clone();
        step(&mut blocked, "special");
        assert!(blocked.fighter(f).montages.montage.is_none());
        for tick in 0..26 {
            step(&mut w, if tick == 0 { "attack" } else { "" });
            assert_eq!(check(&mut w, "spool"), tick >= 8, "{foe:?} {tick}");
        }
        if foe == Some(ID) {
            let g = w.names.get("@guard.spool").unwrap();
            let b = w.players[1];
            assert!(!cond(&mut w, b, g));
        }
        let mut stock = w.clone();
        for tick in 0..9 {
            step(&mut w, if tick == 0 { "special" } else { "" });
            assert_eq!(check(&mut w, "spool"), tick < 5);
            assert!(w.fighter(f).montages.montage.is_some());
        }
        replay(&mut stock, ko);
        assert!(!check(&mut stock, "sail") && !check(&mut stock, "spool"));
        replay(&mut stock, |w| flow::respawn(w, f));
        assert!(check(&mut stock, "sail") && !check(&mut stock, "spool"));
        replay(&mut stock, reset::reset);
        assert!(check(&mut stock, "sail") && !check(&mut stock, "spool"));
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn held_item() {
    for foe in FOES {
        let mut w = build(foe, KITE, true);
        settle(&mut w);
        let f = w.players[0];
        let class = w.names.get("Item_Rock_C").unwrap();
        let src = items::resolve_def(&w, None, "Item_Rock_C").unwrap();
        let body = &w.fighter(f).body;
        let (x, y) = (body.x, body.y + 75.);
        let rock = items::spawn_world_item(&mut w, class, src, x, y).unwrap();
        for _ in 0..60 {
            step(&mut w, "");
            if w.fighter(f).items.item_reachable {
                break;
            }
        }
        assert!(w.fighter(f).items.item_reachable);
        for tick in 0..15 {
            step(&mut w, if tick == 0 { "item" } else { "" });
        }
        assert_eq!(w.fighter(f).items.held_item, Some(rock));
        assert!(check(&mut w, "cargo"));
        let it = w.fighter(f).items.held_item.unwrap();
        let mut dropped = w.clone();
        replay(&mut dropped, |w| items::drop_held_item(w, f));
        assert!(!check(&mut dropped, "cargo") && !check(&mut dropped, "spool"));
        for tick in 0..6 {
            step(&mut w, if tick == 0 { "up" } else { "" });
        }
        assert!(w.fighter(f).items.held_item.is_none());
        assert!(w.actors.items.get(it).unwrap().thrown);
        assert!(!check(&mut w, "cargo") && check(&mut w, "spool"));
    }
}

const CHARGE: &str = r#"
[effects]
start = [{ op = "perk", target = "boost" }, { op = "equip", target = "spool" }]
quick_charge = ["boost", "spool"]
respawn = [{ op = "perk", target = "boost" }]
rage = [{ op = "equip", target = "sail", when = "boost" }, { op = "consume", target = "spool" }, { op = "remove", target = "boost" }]
rage_end = [{ op = "consume", target = "sail" }]

[[moves]]
name = "Charge"
button = "special"
air = false
direction = "neutral"
slot = "FullBody"
frames = 140
windows = { build = [0, 130] }
charge = "build"
actions.3 = [{ op = "buff", target = "slow" }]
actions.9 = [{ op = "remove", target = "slow" }]
"#;

#[test]
#[ignore = "needs MVS_STORE"]
fn rage_and_perk() {
    let mut timings = Vec::new();
    for foe in FOES {
        let mut w = build(foe, CHARGE, false);
        let f = w.players[0];
        assert!(check(&mut w, "boost"));
        settle(&mut w);
        // Same perk without the equipment must still need the full charge.
        let mut ordinary = w.clone();
        let tag = ordinary.names.get("spool").unwrap();
        mvs_sim::fighter::equip_remove(&mut ordinary, f, tag);
        for tick in 0..126 {
            step(&mut ordinary, "special");
            if tick < 119 {
                assert!(!ordinary.fighter(f).rage.rage_enabled);
            }
        }
        assert!(ordinary.fighter(f).rage.rage_enabled);

        for tick in 0..135 {
            step(&mut w, "special");
            assert_eq!(check(&mut w, "slow"), (3..9).contains(&tick), "{tick}");
            if w.fighter(f).rage.rage_enabled {
                assert!((89..=92).contains(&tick), "early charge {tick}");
                assert!(!check(&mut w, "spool"));
                timings.push(tick);
                break;
            }
            assert!(check(&mut w, "boost") && !check(&mut w, "sail"));
        }
        assert!(check(&mut w, "sail") && !check(&mut w, "boost"));
        w.fighter_mut(f).rage.rage_timer = 1.;
        step(&mut w, "");
        assert!(!check(&mut w, "sail"));
        replay(&mut w, ko);
        replay(&mut w, |w| flow::respawn(w, f));
        assert!(check(&mut w, "boost"));
    }
    assert_eq!(timings, vec![timings[0]; 4]);
}
#[test]
fn rejects_bad_effects() {
    for (bad, field) in [
        (CHARGE.replace("quick_charge = [\"boost\"", "quick_charge = [\"unknown\""), "quick_charge"),
        (KITE.replace("actions.8", "actions.22"), "actions.22"),
        (KITE.replace("when = \"sail\"", "when = \"typo\""), "when"),
        (KITE.replace("op = \"equip\"", "op = \"perk\""), "op"),
        (KITE.replace("target = \"spool\"", "target = \"missing\""), "target"),
        (KITE.replace("pickup = 2", "pickup = 12"), "pickup"),
        (KITE.replace("throw = 3", "throw = 18"), "throw"),
    ] {
        let why = definition(&bad).unwrap_err();
        assert!(why.contains(field), "{why}");
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn signature_perks_are_read_only() {
    let w = build(Some("shaggy"), KITE, false);
    let d = Definition::new(ID, Profile::default())
        .unwrap()
        .with_guards(vec![Guard::HasBuff {
            name: "sail".into(),
            class: "Buff_Shaggy_ExtraHungry_C".into(),
            exact: true,
        }])
        .unwrap();
    d.validate_buffs(&w.data).unwrap();
    let script = KITE
        .replace("op = \"equip\", target = \"sail\"", "op = \"perk\", target = \"sail\"")
        .replace("op = \"consume\", target = \"sail\"", "op = \"remove\", target = \"sail\"");
    let d = d
        .with_guards(vec![
            Guard::HasBuff { name: "breeze".into(), class: "Buff_Perk_AirControl_Small_C".into(), exact: true },
            Guard::Equipped { name: "cargo".into(), tag: "cargo".into() },
            Guard::Equipped { name: "spool".into(), tag: "spool".into() },
        ])
        .unwrap()
        .with_moves(&script)
        .unwrap();
    let why = d.validate_effects(&w.data).unwrap_err();
    assert!(why.contains("fighter-owned") && why.contains("Buff_Shaggy_ExtraHungry_C"), "{why}");
}
