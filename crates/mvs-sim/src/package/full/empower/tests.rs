//! Shield-only and team grants, notify interruption and rollback.
use super::*;
use crate::package::full::status::Status;
use serde_json::{Value as Json, json};

const ID: &str = "mod.test.ward";
const SHARE: &str = "@status.mod.test.ward.#guard_ally";

fn source() -> Json {
    json!({
        "duration":4, "health":[4,12],
        "armor":{"amount":30,"resist_pierce":true,"suppress_pause":true},
        "resist_holds":true,
        "allies":{"duration":2,"radius":150,"health":3},
        "attack":{"duration":1,"damage":2,"knockback":1.5}
    })
}

fn install(cfg: Json) -> Result<CharData, String> {
    let status: Status = serde_json::from_value(json!({"shared":[], "empower":cfg})).map_err(|e| e.to_string())?;
    let mut d = crate::package::body(ID, Default::default());
    status.install(&mut d)?;
    Ok(d)
}

#[test]
fn a_fixed_health_grant_does_not_imply_armor_or_an_attack_bonus() {
    let d = install(json!({"duration":1, "health":[5,5]})).unwrap();
    let rows = d.fighter.buffs.as_ref().unwrap();
    assert_eq!(rows.len(), 1);
    assert!(!rows[GUARD].contains_key("ArmorStruct"));
    assert_eq!(rows[GUARD]["@resist_holds"], Value::Bool(false));
    assert!(validate_links(&d).unwrap_err().contains("@empower window"));
    for class in [GUARD, ATTACK, ALLY, SHARE] {
        assert!(!crate::package::full::status::direct(class));
    }
}

#[test]
fn class_names_and_armor_are_local_and_only_the_team_grant_crosses_packages() {
    let d = install(source()).unwrap();
    let rows = d.fighter.buffs.as_ref().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[GUARD]["ArmorStruct"].as_obj().unwrap()["ArmorType"].as_str(), Some(GUARD));
    assert_eq!(rows[GUARD]["@ally"].as_str(), Some(SHARE));
    assert_eq!(BuffClass::registered(SHARE), Some(BuffClass::PackageGuardAlly));
    assert_eq!(BuffClass::registered("@status.mod.test.ward.#guard"), None);
    assert_eq!(BuffClass::registered("@status.mod.test.ward.#guard_attack"), None);
    let mods = rows[ATTACK]["DealtDamageMods"].as_obj().unwrap();
    assert_eq!(mods["DamageMod"], Value::Num(2.));
    assert_eq!(mods["KnockBackMod"], Value::Num(1.5));
}

#[test]
fn refuse_out_of_range_values_and_unbound_slots() {
    for (field, value) in [
        ("duration", json!(0)),
        ("health", json!([8, 2])),
        ("armor", json!({"amount":-1})),
        ("allies", json!({"radius":-1,"health":4,"duration":2})),
        ("attack", json!({"duration":2,"damage":1000,"knockback":1})),
        ("cooldown_slot", json!(253)),
    ] {
        let mut bad = source();
        bad[field] = value;
        let err = install(bad).unwrap_err();
        assert!(err.contains(field), "{err}");
    }
    for bad in [json!({"PerSecond":0}), json!({"PerSecond":"1"}), json!({"PerSecond":2,"extra":3})] {
        assert!(notify("@self_damage", &serde_json::from_value(bad).unwrap()).is_err());
    }
    let p = serde_json::from_value(json!({"PerSecond":4})).unwrap();
    notify("@self_damage", &p).unwrap();
    assert!(notify("@empower", &p).is_err());
}

#[cfg(feature = "package-parity")]
mod runtime {
    use super::*;
    use crate::{
        MatchSetup,
        combat::{
            buffs::{Def, buff_damage_mod},
            defense::{absorb_temp_health, calculate_armor, temp_health_timer},
        },
        package::{Definition, lab_world, reference_source},
        setup::{MatchPlayer, TeamStyle},
        snapshot::SnapshotRing,
        state::hash_of,
    };

    // Exercise the same package compiler, native cooldown manager and
    // mixed roster buff lookup that a match uses.
    fn world() -> World {
        let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
        let data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
        let (json, samples) = reference_source(&data.chars["shaggy"]);
        let mut doc: Json = serde_json::from_slice(&json).unwrap();
        doc["status"]["empower"] = source();
        let abilities = doc["motion"]["abilities"].as_array_mut().unwrap();
        let slot = abilities.len();
        abilities.push(json!(mvs_data::def::AbilityDef {
            cooldown: 3.,
            icon: None,
            max_count: 0.,
            start_count: 0.,
            count_cooldown: 0.,
            count_spent_per_trigger: 0.,
            count_refreshed_per_cooldown: 0.,
            cooldown_always_visible: false,
            ally_cooldown_visible: false,
            foe_cooldown_visible: false,
            alternate_cooldowns: None,
            static_ability_cooldown: false,
            static_ammo_cooldown: false,
            refresh_cooldown_on_respawn: true,
        }));
        doc["status"]["empower"]["cooldown_slot"] = json!(slot);
        let moves = doc["timeline"]["montages"].as_object_mut().unwrap();
        let m = moves.values_mut().find(|m| m["length"].as_f64().unwrap() >= 0.5).unwrap();
        let time = m["length"].as_f64().unwrap();
        let notes = m["notifies"].as_array_mut().unwrap();
        for class in ["@empower", "@empower_attack", "@empower_consume"] {
            notes.push(
                json!({"cls":class,"inst":null,"t":time,"dur":0.1,"state":true,"tick":"Queued","track":0,"p":{}}),
            );
        }
        let bytes = serde_json::to_vec(&doc).unwrap();
        let def = Definition::new(ID, Default::default()).unwrap().with_simulation(&bytes, &samples).unwrap();
        let setup = MatchSetup {
            team_style: TeamStyle::TwoVsTwo,
            players: [(ID, 0), ("shaggy", 0), (ID, 1), ("shaggy", 1)]
                .map(|(key, team)| MatchPlayer { character: Some(key.into()), team: Some(team), ..Default::default() })
                .into(),
            ..Default::default()
        };
        let mut w = lab_world(data, 7, &setup, &[def]).unwrap();
        for f in w.players.clone() {
            let fi = w.fighter_mut(f);
            fi.body.x = 0.;
            fi.body.y = 0.;
            fi.life.dead = 0.;
            fi.abilities.disable_cd = false;
            fi.abilities.instant_cooldowns = false;
        }
        w
    }

    fn amount(w: &World, f: FighterId, key: &str) -> Option<Real> {
        w.fighter(f).stats.temp_health.iter().find(|p| w.names.str(p.kind) == key).map(|p| p.amount)
    }

    fn window(index: u32) -> NotifyRef {
        NotifyRef { montage: Name::NONE, index }
    }

    #[test]
    #[ignore = "needs MVS_STORE"]
    fn charge_allies_armor_and_independent_attack_window_rewind() {
        let mut w = world();
        let (f, ally, foe) = (w.players[0], w.players[1], w.players[2]);
        w.fighter_mut(f).charge.charge_pct = 0.5;
        grant(&mut w, f);
        assert_eq!(amount(&w, f, GUARD), Some(8.));
        assert_eq!(amount(&w, ally, SHARE), Some(3.));
        assert_eq!(amount(&w, foe, SHARE), None);
        assert!(!resists_holds(&w, ally));
        assert!(resists_holds(&w, f));
        assert!(!w.fighter(f).abilities.abilities.last().unwrap().cooldown);
        attack(&mut w, f, window(1));
        let class = w.lit(ATTACK);
        let bonus = buff_of(&w, f, class).unwrap();
        let mods = buff_damage_mod(&w, Def::of(row(&w, f, ATTACK)), false, 1.).unwrap();
        assert_eq!(mods.v[3], Some(2.));
        assert_eq!(mods.v[4], Some(1.5));
        let mut ring = SnapshotRing::new(1, &w);
        ring.save(0, &w);
        let replay = |w: &mut World| {
            let ar = calculate_armor(w, f, 9., 100., 1., 1., true, Some(foe), None);
            assert_eq!([ar.damage, ar.kb, ar.hs], [9., 0., 0.]);
            assert!(ar.suppresses_pause(true));
            assert!(!ar.suppresses_pause(false));
            assert_eq!(absorb_temp_health(w, f, 9.), 1.);
            assert!(guard(w, f).is_none());
            assert!(!resists_holds(w, f));
            assert!(w.fighter(f).abilities.abilities.last().unwrap().cooldown);
            assert_eq!(buff_of(w, f, class), Some(bonus));
            finish(w, f, window(2));
            assert_eq!(buff_of(w, f, class), Some(bonus));
            finish(w, f, window(1));
            assert!(buff_of(w, f, class).is_none());
            assert_eq!(amount(w, ally, SHARE), Some(3.));
            hash_of(w)
        };
        let hash = replay(&mut w);
        assert!(ring.load(0, &mut w));
        assert_eq!(replay(&mut w), hash);
    }

    #[test]
    #[ignore = "needs MVS_STORE"]
    fn no_refresh_range_expiry_and_stale_window_cleanup() {
        let mut w = world();
        let (f, ally) = (w.players[0], w.players[1]);
        w.fighter_mut(ally).body.x = 151.;
        w.fighter_mut(f).charge.charge_pct = 1.5;
        grant(&mut w, f);
        assert_eq!(amount(&w, ally, SHARE), None);
        assert_eq!(amount(&w, f, GUARD), Some(12.));
        let first = guard(&w, f).unwrap();
        attack(&mut w, f, window(1));
        grant(&mut w, f);
        assert_eq!(guard(&w, f), Some(first));
        end_buff(&mut w, f, first);
        assert_eq!(amount(&w, f, GUARD), None);
        w.fighter_mut(ally).body.x = 0.;
        grant(&mut w, f);
        let replacement = guard(&w, f).unwrap();
        finish(&mut w, f, window(1));
        assert_eq!(guard(&w, f), Some(replacement));
        let expiry = w.fighter(ally).clock.time + 3.;
        temp_health_timer(&mut w, ally, expiry, true);
        assert_eq!(amount(&w, ally, SHARE), None);
        let pack = w.lit(GUARD);
        remove_temp_health_pack(&mut w, f, pack);
        assert!(guard(&w, f).is_none());
    }

    #[test]
    #[ignore = "needs MVS_STORE"]
    fn self_damage_follows_the_current_window_and_resets_on_death() {
        let mut w = world();
        let f = w.players[0];
        let before = w.fighter(f).stats.damage;
        drain(&mut w, f, window(1), 30.);
        drain(&mut w, f, window(2), 60.);
        stop(&mut w, f, window(1));
        tick(&mut w, f);
        assert_eq!(w.fighter(f).stats.damage, before + 1.);
        w.fighter_mut(f).life.dead = 1.;
        tick(&mut w, f);
        reset(&mut w, f);
        w.fighter_mut(f).life.dead = 0.;
        tick(&mut w, f);
        assert_eq!(w.fighter(f).stats.damage, before + 1.);
    }
}
