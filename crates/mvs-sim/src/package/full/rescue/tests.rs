//! Owner-only perks, rescue across packages, and the stock reset boundary.
use super::*;
use serde_json::json;

fn source() -> serde_json::Value {
    json!({
        "shared":[],
        "perks":{"return":{"buffs":["@rescue"],"spawnOnAllies":false}},
        "rescue":{"window":{"duration":2.5,"pull_time":0.2,"team":true,"hidden":true,"icon":"ReturnIcon","pop_text":"ReturnText"}}
    })
}

fn install(value: serde_json::Value) -> Result<CharData, String> {
    let mut d = crate::package::body("mod.test.return", Default::default());
    let s: status::Status = serde_json::from_value(value).map_err(|why| why.to_string())?;
    s.install(&mut d)?;
    validate_links(&d)?;
    Ok(d)
}

#[test]
fn temporary_grant_is_private_and_needs_the_owner_perk() {
    let d = install(source()).unwrap();
    let cls = marker(&d, SAVED).unwrap();
    assert_eq!(BuffClass::registered(&cls), Some(BuffClass::PackageSaved));
    assert_eq!(BuffClass::registered(&marker(&d, SAVE).unwrap()), Some(BuffClass::PackageRescue));
    assert!(!status::direct(SAVED));
    for (key, bad) in
        [("duration", json!(0)), ("pull_time", json!(11)), ("icon", json!(null)), ("appear_fx", json!("#invalid"))]
    {
        let mut v = source();
        v["rescue"]["window"][key] = bad;
        assert!(install(v).is_err(), "{key}");
    }
    let mut v = source();
    v["perks"]["return"]["spawnOnAllies"] = json!(true);
    assert!(install(v).is_err());
    let mut v = source();
    v["perks"]["return"]["buffs"] = json!([SAVED]);
    assert!(install(v).is_err());
    let mut v = source();
    v.as_object_mut().unwrap().remove("rescue");
    assert!(install(v).is_err());
}

#[test]
fn a_step_alone_needs_an_active_travel_guard() {
    let mut v = json!({"shared":[],"perks":{"jump":{"buffs":["@step_behind"],"spawnOnAllies":false}},
        "rescue":{"step":{"reach":80.,"height":120.,"gap":1.,"max_travel":160.}}});
    assert!(install(v.clone()).unwrap_err().contains("travel with a blast margin"));
    v["rescue"]["step"]["gap"] = json!(161.);
    assert!(install(v).unwrap_err().contains("max_travel"));
}

#[cfg(feature = "package-parity")]
fn world() -> (World, String) {
    use crate::{
        MatchSetup,
        package::{Definition, lab_world, reference_source},
        setup::{MatchPlayer, TeamStyle},
    };
    const KEY: &str = "mod.test.return";
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let mut data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
    data.buff_defaults = Some(mvs_data::shared(&store, mvs_data::path::BUFF_DEFAULTS).unwrap());
    let (json, samples) = reference_source(&data.chars["shaggy"]);
    let mut doc: serde_json::Value = serde_json::from_slice(&json).unwrap();
    doc["status"]["rescue"] = source()["rescue"].take();
    doc["status"]["perks"] = source()["perks"].take();
    doc["status"]["empower"] = json!({
        "duration":4, "health":[4,12], "armor":{"amount":30},
        "attack":{"duration":1,"damage":2,"knockback":1.5}
    });
    let moves = doc["timeline"]["montages"].as_object_mut().unwrap();
    let (key, m) = moves.iter_mut().find(|(_, m)| m["length"].as_f64().unwrap() >= 0.5).unwrap();
    let key = key.clone();
    let time = m["length"].as_f64().unwrap();
    let notes = m["notifies"].as_array_mut().unwrap();
    for (cls, p) in [
        ("@self_damage", json!({"PerSecond":60})),
        ("@empower", json!({})),
        ("@empower_attack", json!({})),
        ("@through_hit", json!({})),
    ] {
        notes.push(json!({"cls":cls,"inst":null,"t":time,"dur":0.1,"state":true,"tick":"Queued","track":0,"p":p}));
    }
    let socket = data.chars["shaggy"].boxes.shapes.iter().find_map(|s| s.name.strip_prefix("socket:")).unwrap();
    doc["capture"] = json!({"holds":[{"socket":socket,"offset":[0,0],"stun":2,"montages":[key]}]});
    let def = Definition::new(KEY, Default::default())
        .unwrap()
        .with_simulation(&serde_json::to_vec(&doc).unwrap(), &samples)
        .unwrap();
    let players = vec![
        MatchPlayer {
            character: Some(KEY.into()),
            team: Some(0),
            perks: vec![format!("{KEY}#return")],
            ..Default::default()
        },
        MatchPlayer { character: Some("shaggy".into()), team: Some(0), ..Default::default() },
        MatchPlayer { character: Some(KEY.into()), team: Some(1), ..Default::default() },
        MatchPlayer { character: Some("shaggy".into()), team: Some(1), ..Default::default() },
    ];
    let w = lab_world(data, 7, &MatchSetup { team_style: TeamStyle::TwoVsTwo, players, ..Default::default() }, &[def])
        .unwrap();
    (w, key)
}

#[cfg(feature = "package-parity")]
#[test]
#[ignore = "needs MVS_STORE"]
fn shared_save_belongs_to_the_owner_and_ends_on_the_ally() {
    use crate::{
        combat::{
            buffs::{buff_mut, buff_of},
            holds::pull_tick,
        },
        events::NotifyRef,
        fighter::anim,
        package::full::{empower, travel},
        snapshot::SnapshotRing,
        state::hash_of,
        world::{blast::check_blast, flow::respawn},
    };
    let (mut w, key) = world();
    let (owner, ally, other) = (w.players[0], w.players[1], w.players[2]);
    assert!(!save(&mut w, other));
    assert!(save(&mut w, ally));
    assert!(hidden(&w, ally));
    assert!(!save(&mut w, owner));
    for _ in 0..15 {
        if w.fighter(ally).moves.pull.is_some() {
            pull_tick(&mut w, ally);
        }
    }
    assert!(!hidden(&w, ally));
    let cls = class(&w, owner, SAVED).unwrap();
    let active = buff_of(&w, ally, cls).unwrap();
    let frames = buff(&w, active).unwrap().frames;
    assert!(due(&w, ally).is_none());

    // Open each window through the registered handler. Leave the Ends
    // undelivered so only the stock reset can clean up these windows.
    let montage = w.lit(&key);
    let begin = |w: &mut World, class: &str| {
        let notes = &w.char_data(owner).fighter.montages[&key].notifies;
        let index = u32::try_from(notes.iter().position(|n| n.cls == class).unwrap()).unwrap();
        anim::begin(w, owner, NotifyRef { montage, index }, 0);
    };
    w.fighter_mut(owner).life.dead = 0.;
    w.fighter_mut(owner).life.cant_die = false;
    begin(&mut w, "@self_damage");
    let initial = w.fighter(owner).stats.damage;
    empower::tick(&mut w, owner);
    assert!(w.fighter(owner).stats.damage > initial);
    begin(&mut w, "@empower");
    begin(&mut w, "@empower_attack");
    begin(&mut w, "@through_hit");
    let guard = w.lit("@guard");
    let attack = w.lit("@guard_attack");
    let mut ring = SnapshotRing::new(1, &w);
    ring.save(0, &w);
    let before = hash_of(&w);
    let replay = |w: &mut World| {
        assert!(travel::through_hit(w, owner));
        assert!(buff_of(w, owner, guard).is_some());
        assert!(buff_of(w, owner, attack).is_some());
        assert!(!save(w, owner));
        w.fighter_mut(owner).life.blast_in = 2;
        w.fighter_mut(owner).body.x = w.stage.blast_outer.left - 1000.;
        check_blast(w, owner);
        assert!(w.fighter(owner).life.dead > 0.);
        // Skip the KO delay. Fighter tick normally reaches zero before
        // queuing Respawn. No ally frames elapse across this boundary.
        w.fighter_mut(owner).life.dead = 0.;
        respawn(w, owner);
        assert!(!travel::through_hit(w, owner));
        assert!(buff_of(w, owner, guard).is_none());
        assert!(buff_of(w, owner, attack).is_none());
        assert!(w.fighter(owner).stats.temp_health.iter().all(|p| p.kind != guard));
        assert!(matches!(&w.fighter(owner).cs,CharState::Package(s) if s.empower.is_none() && s.rescue == Some(false)));
        let damage = w.fighter(owner).stats.damage;
        empower::tick(w, owner);
        assert_eq!(w.fighter(owner).stats.damage, damage);
        assert_eq!(buff_of(w, ally, cls), Some(active));
        assert_eq!(buff(w, active).unwrap().frames, frames);
        assert!(!save(w, ally));
        buff_mut(w, active).unwrap().frames = 1.;
        assert_eq!(due(w, ally), Some(cls));
        assert!(save(w, owner));
        hash_of(w)
    };
    let h = replay(&mut w);
    assert!(ring.load(0, &mut w));
    assert_eq!(hash_of(&w), before);
    assert_eq!(h, replay(&mut w));
}

#[cfg(feature = "package-parity")]
#[test]
#[ignore = "needs MVS_STORE"]
fn a_rescue_detaches_the_grip_and_owns_movement_until_arrival() {
    use crate::{
        combat::{
            buffs::buff_of,
            holds::{HoldHit, hold_tick, pull_tick},
        },
        state::hash_of,
    };
    let (mut w, _) = world();
    let (owner, ally, other) = (w.players[0], w.players[1], w.players[2]);
    let hold = w.lit("@status.mod.test.return.#hold:0");
    let saved = class(&w, owner, SAVED).unwrap();
    let catch = |w: &mut World| spawn_buff(w, ally, hold, 2., Some(1), Some(other), false, Some(other));
    assert!(catch(&mut w).is_some());
    for _ in 0..4 {
        assert!(!hold_tick(&mut w, ally));
    }
    assert!(w.fighter(ally).buffs.grappled);
    for vic in [owner, ally] {
        w.fighter_mut(other).holds.hold_hits.push(HoldHit { vic, p: Props::new() });
    }
    let before = w.clone();
    let replay = |w: &mut World| {
        assert!(save(w, ally));
        assert!(pulling(w, ally));
        assert!(w.fighter(ally).holds.hold.is_none() && !w.fighter(ally).buffs.grappled);
        assert!(w.fighter(other).holds.hold_victims.is_empty());
        let hits = &w.fighter(other).holds.hold_hits;
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].vic, owner);
        assert!(catch(w).is_none());
        for _ in 0..15 {
            pull_tick(w, ally);
        }
        assert!(!pulling(w, ally));
        assert!(buff_of(w, ally, saved).is_some());
        assert!(catch(w).is_some());
        hash_of(w)
    };
    let expected = replay(&mut w);
    w.clone_from(&before);
    assert_eq!(replay(&mut w), expected);
}

#[cfg(feature = "package-parity")]
#[test]
#[ignore = "needs MVS_STORE"]
fn an_exit_during_a_rescue_does_not_spend_a_second_save() {
    let (mut w, _) = world();
    let (owner, ally) = (w.players[0], w.players[1]);
    assert!(save(&mut w, ally));
    assert!(!save(&mut w, owner));
    reset(&mut w, owner);
    assert!(save(&mut w, ally));
    assert!(save(&mut w, owner));
}

#[cfg(feature = "package-parity")]
#[test]
#[ignore = "needs MVS_STORE"]
fn temporary_ko_immunity_delays_but_does_not_cancel_expiry() {
    use crate::{
        combat::{
            buffs::{buff_mut, buff_of, tick_buffs},
            holds::pull_tick,
        },
        state::hash_of,
        world::blast::check_blast,
    };
    let (mut w, _) = world();
    let (owner, ally) = (w.players[0], w.players[1]);
    let saved = class(&w, owner, SAVED).unwrap();
    w.fighter_mut(ally).life.dead = 0.;
    assert!(save(&mut w, ally));
    for _ in 0..15 {
        pull_tick(&mut w, ally);
    }
    let grant = buff_of(&w, ally, saved).unwrap();
    buff_mut(&mut w, grant).unwrap().frames = 2.;
    w.fighter_mut(ally).life.cant_die = true;
    for _ in 0..3 {
        tick_buffs(&mut w, ally, false);
        check_blast(&mut w, ally);
        assert_eq!(due(&w, ally), Some(saved));
        assert_eq!(w.fighter(ally).life.dead, 0.);
    }
    let before = w.clone();
    let replay = |w: &mut World| {
        w.fighter_mut(ally).life.cant_die = false;
        tick_buffs(w, ally, false);
        check_blast(w, ally);
        assert!(w.fighter(ally).life.dead > 0.);
        assert!(buff_of(w, ally, saved).is_none());
        hash_of(w)
    };
    let expected = replay(&mut w);
    w.clone_from(&before);
    assert_eq!(replay(&mut w), expected);
}
