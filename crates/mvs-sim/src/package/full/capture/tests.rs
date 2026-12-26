//! Captures stay local to melee rows. The interruption, throw hit set and
//! carry timers belong to the same snapshot as the ordinary grapple.
use super::*;
use crate::state::hash_of;
use mvs_data::{boxes::BoxKind, fighter::Montage};
use serde_json::json;

const ID: &str = "mod.test.carry";
const CLASS: &str = "@status.mod.test.carry.#hold:0";

fn grab() -> serde_json::Value {
    json!({"OnHitBuffs":{"OnHitBuffs":[{
        "AppliedBuffs":"@hold:0","ApplyBuffEnemy?":true,"ApplyBuffHit?":true,"BuffDuration":1
    }]}})
}

fn montage(name: &str) -> Montage {
    serde_json::from_value(json!({
        "name":name,"length":2,"blendIn":0,"blendOut":0.1,"autoBlendOut":true,
        "blendOutTriggerTime":-1,"rateScale":1,
        "sections":[{"name":"Begin","t":0,"next":"None"}],"slots":[],
        "notifies":[
            {"cls":"AnimNotify_Hitframe_C","t":0,"dur":0.1,"state":true,"tick":"Queued","track":0,"p":grab()},
            {"cls":"@held_hit","t":1,"dur":0,"state":false,"tick":"Queued","track":0,
                "p":{"Hit":{"Damage":5,"KnockBackDirection":{"X":1,"Y":0}},"Release":true}}
        ]
    }))
    .unwrap()
}

fn source(socket: &str) -> serde_json::Value {
    json!({
        "holds":[{
            "socket":socket,"offset":[0,0],"stun":1,"floor_gap":3,"montages":["Grab","Turn"],
            "struggle":{"inputs":5,"fraction":0.25},
            "flight":{"radius":10,"minimum":0.25,"maximum":0.75,"damage":100,
                "hit":{"Damage":2,"KnockBackDirection":{"X":1,"Y":0}}}
        }],
        "carry":{"hold":0,"enter":"Grab","turn":"Turn","exit":"Exit","after":1,"pause_in":["Turn"]}
    })
}

fn insert(d: &mut CharData) {
    for name in ["Grab", "Turn", "Exit"] {
        let mut m = montage(name);
        if name != "Grab" {
            m.notifies.clear();
        }
        d.fighter.montages.insert(name.into(), m);
    }
}

fn base() -> CharData {
    let mut d = crate::package::body(ID, Default::default());
    d.fighter.buffs = Some(Default::default());
    let mut s = d.boxes.shapes[0].clone();
    s.name = "socket:Hook".into();
    s.kind = BoxKind::Socket;
    d.boxes.shapes.push(s);
    insert(&mut d);
    d
}

fn build(d: &mut CharData, v: serde_json::Value) -> Result<(), String> {
    let c = serde_json::from_value(v).map_err(|why| why.to_string())?;
    install(Some(c), d)
}

#[test]
fn melee_class_has_a_local_owner_and_requires_an_allowed_hit() {
    for bad in ["@hold:8", "@hold:00", "@hold:-1", CLASS] {
        assert!(!local(bad));
    }
    assert!(local("@hold:0") && local("@hold:7"));
    assert_eq!(owner(CLASS), Some(ID));
    assert_eq!(owner("@status.mod.test.carry.#hold:00"), None);
    let mut d = base();
    assert!(install(None, &mut d).unwrap_err().contains("capture.holds"));
    build(&mut d, source("Hook")).unwrap();
    let buffs = d.fighter.buffs.as_ref().unwrap();
    assert!(buffs.contains_key(CLASS) && !buffs.contains_key("@hold:0"));
    let p = &d.fighter.montages["Grab"].notifies[0].p;
    let rows = p["OnHitBuffs"].as_obj().unwrap()["OnHitBuffs"].as_arr().unwrap();
    assert_eq!(rows[0].as_obj().unwrap()["AppliedBuffs"].as_str(), Some(CLASS));
    for (field, val) in [
        ("ApplyBuffSelf?", json!(true)),
        ("ApplyBuffAlly?", json!(true)),
        ("ApplyBuffHit?", json!(false)),
        ("BuffDuration", json!(0)),
        ("BuffDuration", json!(11)),
        ("StackCount", json!(2)),
    ] {
        let mut p = grab();
        p["OnHitBuffs"]["OnHitBuffs"][0][field] = val;
        let mut d = base();
        d.fighter.montages["Grab"].notifies[0].p = serde_json::from_value(p).unwrap();
        assert!(build(&mut d, source("Hook")).is_err(), "{field}");
    }
}

#[test]
fn holding_condition_requires_capture_and_uses_its_own_handler() {
    use super::super::predicates;
    let mut d = base();
    d.fighter.pawn.insert("@simulation".into(), Value::Bool(true));
    d.def.taunts.push(mvs_data::fighter::Taunt { montage: "Grab".into(), conds: vec!["@holding".into()] });
    assert!(predicates::check_words(&d, 0).unwrap_err().contains("simulation.capture"));
    let mut names = Names::default();
    bind(&mut names, &d);
    assert!(names.get("@holding").is_none());
    build(&mut d, source("Hook")).unwrap();
    predicates::check_words(&d, 0).unwrap();
    bind(&mut names, &d);
    predicates::bind(&mut names, &d);
    let key = (names.get(ID).unwrap(), names.get("@holding").unwrap());
    assert!(matches!(names.conditions.get(&key), Some(Condition::Fn(_))));
}

#[test]
fn reject_invalid_sockets_timers_and_nested_hit_grants() {
    assert!(build(&mut base(), source("Missing")).is_err());
    for (pointer, value) in [
        ("/holds/0/stun", json!(0)),
        ("/holds/0/struggle/inputs", json!(0)),
        ("/holds/0/flight/minimum", json!(0.9)),
        ("/holds/0/flight/damage", json!(0)),
        ("/holds/0/flight/hit", grab()),
        ("/carry/after", json!(2)),
        ("/carry/pause_in", json!(["Exit"])),
        ("/carry/hold", json!(9)),
        ("/holds/0/montages", json!(["Exit", "Turn"])),
    ] {
        let mut c = source("Hook");
        *c.pointer_mut(pointer).unwrap() = value;
        assert!(build(&mut base(), c).is_err(), "{pointer}");
    }
    let mut p = montage("Grab").notifies.remove(1).p;
    assert!(notify("@held_hit", &p).is_ok());
    p.insert("Hit".into(), serde_json::from_value(grab()).unwrap());
    assert!(notify("@held_hit", &p).is_err());
    assert!(notify("@release", &p).is_err());
    assert!(notify("@release", &Props::new()).is_ok());
}

#[test]
fn flight_uses_stun_fraction_and_opens_on_landing_or_bounce() {
    let p: Props = serde_json::from_value(source("Hook")["holds"][0]["flight"].clone()).unwrap();
    let mut t = Thrown {
        victim: FighterId::new(1, 1),
        class: Name::NONE,
        age: 0.,
        total: 0.,
        bounced: -1.,
        air: false,
        hit: Vec::new(),
    };
    assert!(!t.open(&p, 60., false, 0., -1.));
    assert!(t.clone().open(&p, 40., false, 0., -1.));
    assert!(!t.clone().open(&p, 40., false, 100., -1.));
    assert!(t.clone().open(&p, 60., false, 100., 0.));
    assert!(t.clone().open(&p, 60., true, 100., -1.));
    let mut carry = CarryState { flight: Some(t), ..Default::default() };
    let saved = carry.clone();
    carry.flight.as_mut().unwrap().hit.push(FighterId::new(2, 1));
    assert_ne!(hash_of(&carry), hash_of(&saved));
    carry.clone_from(&saved);
    assert_eq!(hash_of(&carry), hash_of(&saved));
}

#[cfg(feature = "package-parity")]
fn world() -> World {
    use crate::{
        MatchSetup,
        package::{Definition, lab_world, reference_source},
        setup::MatchPlayer,
    };
    use std::sync::Arc;
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let mut data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
    data.buff_defaults = Some(mvs_data::shared(&store, mvs_data::path::BUFF_DEFAULTS).unwrap());
    let (json, samples) = reference_source(&data.chars["shaggy"]);
    let mut def = Definition::new(ID, Default::default()).unwrap().with_simulation(&json, &samples).unwrap();
    let d = Arc::make_mut(&mut def.0);
    insert(d);
    let socket = d.boxes.shapes.iter().find_map(|s| s.name.strip_prefix("socket:")).unwrap().to_owned();
    build(d, source(&socket)).unwrap();
    let setup = MatchSetup {
        players: [(ID, 0), ("shaggy", 1), ("shaggy", 1), ("shaggy", 0)]
            .map(|(key, team)| MatchPlayer { character: Some(key.into()), team: Some(team), ..Default::default() })
            .into(),
        ..Default::default()
    };
    lab_world(data, 7, &setup, &[def]).unwrap()
}

#[cfg(feature = "package-parity")]
#[test]
#[ignore = "needs MVS_STORE"]
fn pausing_a_carry_does_not_extend_the_victims_stun_deadline() {
    use crate::{combat::buffs::spawn_buff, fighter::tick::begin_frame};
    let mut w = world();
    let (f, v) = (w.players[0], w.players[1]);
    let c = w.lit(CLASS);
    let turn = w.lit("Turn");
    play(&mut w, f, turn);
    assert!(spawn_buff(&mut w, v, c, 1., Some(1), Some(f), false, Some(f)).is_some());
    let frames = |w: &World| w.fighter(v).buffs.buffs.iter().find(|b| b.cls == c).unwrap().frames;
    let grant = frames(&w);
    let initial = w.fighter(v).buffs.buff_stun;
    assert!(initial > 1. && initial < 100.);
    for _ in 0..100 {
        if w.fighter(v).buffs.buff_stun == 1. {
            break;
        }
        begin_frame(&mut w, v);
        w.fighter_mut(v).buffs.struggle.as_mut().unwrap().count = 1.;
        tick(&mut w, f);
        assert_eq!(frames(&w), grant);
        assert_eq!(w.fighter(v).buffs.struggle.as_ref().unwrap().count, 0.);
    }
    assert_eq!(w.fighter(v).buffs.buff_stun, 1.);
    assert!(w.fighter(v).holds.hold.as_ref().is_some_and(|h| h.bound));
    assert!(holding(&w, f));
    begin_frame(&mut w, v);
    assert!(!w.fighter(v).buffs.buff_stunned);
    assert!(!holding(&w, f) && !spares(&w, f, v));
}

#[cfg(feature = "package-parity")]
#[test]
#[ignore = "needs MVS_STORE"]
fn interrupted_hold_and_thrown_overlap_restore_together() {
    use crate::combat::{buffs::spawn_buff, holds::holder_interrupted};
    let mut w = world();
    let (f, v, other, ally) = (w.players[0], w.players[1], w.players[2], w.players[3]);
    let c = w.lit(CLASS);
    let n = NotifyRef { montage: w.lit("Grab"), index: 1 };
    assert!(spawn_buff(&mut w, v, c, 1., Some(1), Some(f), false, Some(f)).is_some());
    assert!(spares(&w, f, v) && holding(&w, f) && hidden(&w, v));
    assert!(blocked(&w, other, c, 1., Some(f)) && blocked(&w, ally, c, 1., Some(f)));
    let saved = w.clone();
    holder_interrupted(&mut w, f);
    assert!(!spares(&w, f, v) && !holding(&w, f));
    w.clone_from(&saved);
    let run = |w: &mut World| {
        strike(w, f, n);
        assert!(thrown(w, f) == Some(v) && !spares(w, f, v));
        assert_eq!(w.fighter(f).holds.hold_hits.len(), 1);
        let x = w.fighter(v).body.x;
        let y = w.fighter(v).body.y;
        for id in [other, ally] {
            w.fighter_mut(id).body.x = x;
            w.fighter_mut(id).body.y = y;
        }
        flight(w, f);
        flight(w, f);
        let q = &w.fighter(f).holds.hold_hits;
        assert_eq!(q.len(), 2);
        assert_eq!(q[1].vic, other);
        hash_of(w)
    };
    let hash = run(&mut w);
    w.clone_from(&saved);
    assert_eq!(hash, run(&mut w));
    assert_eq!(thrown(&w, f), Some(v));
    rescued(&mut w, v);
    assert!(thrown(&w, f).is_none() && !hidden(&w, v));
    assert_eq!(w.fighter(f).holds.hold_hits.len(), 1);
    assert_eq!(w.fighter(f).holds.hold_hits[0].vic, other);
}
