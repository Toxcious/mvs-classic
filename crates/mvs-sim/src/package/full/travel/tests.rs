//! A synthetic pair of attack montages, including an automatic landing transition.
use super::*;
use crate::{
    MatchSetup,
    consts::GRAVITY_SCALE,
    package::{Definition, lab_world},
    setup::MatchPlayer,
    state::hash_of,
};
use mvs_data::fighter::{Montage, Notify, NotifyTick};
use serde_json::{Value as Json, json};
use std::sync::Arc;

const ID: &str = "mod.test.travel";

fn montage(key: &str, notifies: Vec<Notify>) -> Montage {
    let mut m: Montage = serde_json::from_value(json!({
        "name":key,"length":1,"blendIn":0,"blendOut":0.1,"autoBlendOut":true,"blendOutTriggerTime":-1,"rateScale":1,
        "sections":[{"name":"Begin","t":0,"next":"None"}],
        "slots":[{"slot":"FullBody","segments":[{"anim":"PackageBody","animType":"AnimSequence",
            "start":0,"a0":0,"a1":1,"rate":1,"loops":1}]}],
        "notifies":[]
    }))
    .unwrap();
    m.notifies = notifies;
    m
}

fn window(class: &str, fields: Json) -> Notify {
    Notify {
        cls: class.into(),
        inst: None,
        t: 0.,
        dur: 0.1,
        state: true,
        tick: NotifyTick::Queued,
        track: 0,
        seq: None,
        slot: None,
        p: serde_json::from_value(fields).unwrap(),
    }
}

fn on_land(name: &str) -> Notify {
    window("@on_land", json!({"Montage": name}))
}

#[test]
fn malformed_controls_and_instant_travel_are_rejected() {
    use super::super::settings::check;
    for (class, fields) in [
        (KEY, json!({})),
        (KEY, json!({"Speed":0})),
        (KEY, json!({"Speed":1e-80})),
        (KEY, json!({"Speed":12,"Stop":0})),
        (KEY, json!({"Speed":-65536})),
        ("@clamp", json!({})),
        ("@clamp", json!({"MaxX":-1})),
        ("@clamp", json!({"MaxZ":1})),
        ("@gravity", json!({"Still":true})),
        ("@gravity", json!({"Scale":17})),
        ("@gravity", json!({"Scale":1,"Falling": "false"})),
        ("@gravity", json!({"Scale":0.5,"Still":true,"MaxFallSpeed":0})),
        ("@through_hit", json!({"Scale":1})),
        ("@on_land", json!({"Montage":" "})),
    ] {
        assert!(check("Move", &window(class, fields)).is_err(), "{class}");
    }
    let instant = |class, fields| Notify { state: false, dur: 0., ..window(class, fields) };
    check("Move", &instant("@clamp", json!({"MaxY":0}))).unwrap();
    assert!(check("Move", &instant(KEY, json!({"Speed":1}))).is_err());
}

#[test]
fn guards_require_local_montages_and_landings_cannot_chain() {
    let mut d = crate::package::body(ID, Default::default());
    install(None, &mut d).unwrap();
    assert!(!d.fighter.pawn.contains_key(KEY));
    d.fighter.montages.insert("Step".into(), montage("Step", vec![on_land("Follow")]));
    assert!(install(None, &mut d).is_err());
    d.fighter.montages.insert("Follow".into(), montage("Follow", vec![on_land("Step")]));
    assert!(install(None, &mut d).is_err());
    d.fighter.montages["Follow"].notifies.clear();
    for props in [
        json!({"blast_margin":5}),
        json!({"guarded":["Step"]}),
        json!({"guarded":["Step","Step"],"blast_margin":5}),
        json!({"guarded":["Unknown"],"blast_margin":5}),
        json!({"air_speed":0}),
        json!({"air_speed":9}),
        json!({"hide_while_invulnerable":true}),
    ] {
        assert!(install(Some(serde_json::from_value(props).unwrap()), &mut d).is_err());
    }
    install(None, &mut d).unwrap();
    assert!(d.fighter.pawn.contains_key(KEY));
    assert!(!has_guard(&d));
    assert_eq!(limit(110., -100., 100., 20.), 80.);
    assert_eq!(limit(-110., -100., 100., 20.), -80.);
    assert_eq!(limit(0., -50., 100., 80.), 25.);
}

fn world() -> World {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &[], "trainingroomsmall").unwrap();
    let mut def = Definition::new(ID, Default::default()).unwrap();
    let d = Arc::make_mut(&mut def.0);
    d.fighter.actors = Some(Default::default());
    d.fighter.buffs = Some(Default::default());
    super::super::hooks::Hooks::default().install(d).unwrap();
    let windows = vec![
        window(KEY, json!({"Speed":960,"Stop":true})),
        window("@gravity", json!({"Scale":0.25,"Falling":true,"MaxFallSpeed":40})),
        window("@gravity", json!({"Scale":0.5,"Still":true})),
        window("@clamp", json!({"MaxX":8})),
        window("@through_hit", json!({})),
        on_land("Follow"),
        window(KEY, json!({"Speed":480})),
        window("@clamp", json!({"MaxX":3,"MaxY":4})),
        window("@through_hit", json!({})),
    ];
    for n in &windows {
        super::super::settings::check("Step", n).unwrap();
    }
    d.fighter.montages.insert("Step".into(), montage("Step", windows));
    d.fighter.montages.insert("Follow".into(), montage("Follow", vec![]));
    let settings = json!({"air_speed":1.5,"guarded":["Follow"],"blast_margin":39,"hide_while_invulnerable":true});
    install(Some(serde_json::from_value(settings).unwrap()), d).unwrap();
    assert!(has_guard(d));
    let setup = MatchSetup {
        players: vec![MatchPlayer { character: Some(ID.into()), ..Default::default() }; 2],
        ..Default::default()
    };
    let mut w = lab_world(data, 7, &setup, &[def]).unwrap();
    for i in 0..2 {
        let f = w.players[i];
        let fi = w.fighter_mut(f);
        fi.life.dead = 0.;
        fi.body.on_floor = true;
        fi.body.x = 0.;
        fi.body.facing_dir = 1.;
    }
    w
}

#[test]
#[ignore = "needs MVS_STORE"]
fn travel_stops_at_teleport_or_a_ledge_and_preserves_a_hit_launch() {
    let mut w = world();
    let f = w.players[0];
    let n = NotifyRef { montage: w.lit("Step"), index: 0 };
    assert_eq!(air_speed(&w, f), 1.5);
    begin(&mut w, f, n, 0);
    tick(&mut w, f);
    assert!((w.fighter(f).moves.net.as_ref().unwrap().vx - 960.).abs() < 0.01);
    cancel(&mut w, f);
    tick(&mut w, f);
    assert!(w.fighter(f).moves.net.is_none());
    w.fighter_mut(f).body.vx = 50.;
    end(&mut w, f, n, 0);
    assert_eq!(w.fighter(f).body.vx, 0.);
    begin(&mut w, f, n, 0);
    tick(&mut w, f);
    let cap = fighter::max_walk(&w, f);
    w.fighter_mut(f).body.vx = -3. * cap;
    w.fighter_mut(f).body.on_floor = false;
    tick(&mut w, f);
    assert_eq!(w.fighter(f).body.vx, -cap);
    assert!(w.fighter(f).moves.net.is_none());
    w.fighter_mut(f).body.on_floor = true;
    tick(&mut w, f);
    assert!(w.fighter(f).moves.net.is_none());
    begin(&mut w, f, n, 0);
    w.fighter_mut(f).body.vx = 50.;
    w.fighter_mut(f).hit.hitstun = 1.;
    tick(&mut w, f);
    end(&mut w, f, n, 0);
    assert_eq!(w.fighter(f).body.vx, 50.);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn adjacent_gravity_windows_and_clamps_respect_stun_and_gravity_overrides() {
    let mut w = world();
    let f = w.players[0];
    let montage = w.lit("Step");
    let n = |index| NotifyRef { montage, index };
    w.fighter_mut(f).body.on_floor = false;
    w.fighter_mut(f).body.vy = 80.;
    begin(&mut w, f, n(1), 0);
    assert_eq!(w.fighter(f).moves.net_gravity, Some(GRAVITY_SCALE));
    w.fighter_mut(f).body.vy = -80.;
    tick(&mut w, f);
    assert_eq!(w.fighter(f).body.vy, -40.);
    assert_eq!(w.fighter(f).moves.net_gravity, Some(GRAVITY_SCALE * 0.25));
    begin(&mut w, f, n(2), 0);
    end(&mut w, f, n(1), 0);
    assert_eq!(w.fighter(f).moves.net_gravity, Some(GRAVITY_SCALE * 0.5));
    assert_eq!(w.fighter(f).body.vy, 0.);
    w.fighter_mut(f).body.vx = 45.;
    w.fighter_mut(f).hit.hitstun = 1.;
    begin(&mut w, f, n(3), 0);
    tick(&mut w, f);
    assert_eq!(w.fighter(f).body.vx, 45.);
    w.fighter_mut(f).hit.hitstun = 0.;
    w.fighter_mut(f).moves.gravity_mod_count = 1;
    w.fighter_mut(f).moves.net_gravity = Some(2.);
    tick(&mut w, f);
    assert_eq!(w.fighter(f).body.vx, 8.);
    end(&mut w, f, n(2), 0);
    assert_eq!(w.fighter(f).moves.net_gravity, Some(2.));
    end(&mut w, f, n(3), 0);
    w.fighter_mut(f).body.vx = -40.;
    tick(&mut w, f);
    assert_eq!(w.fighter(f).body.vx, -40.);
    instant(&mut w, f, n(3));
    assert_eq!(w.fighter(f).body.vx, -8.);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn overlapping_controls_close_on_either_end_without_restoring_an_outer_window() {
    let mut w = world();
    let f = w.players[0];
    let montage = w.lit("Step");
    let n = |index| NotifyRef { montage, index };

    // A nested two-axis clamp replaces the first. Ending the inner
    // window leaves both axes free, including the outer one's axis.
    begin(&mut w, f, n(3), 0);
    begin(&mut w, f, n(7), 0);
    w.fighter_mut(f).body.vx = 20.;
    w.fighter_mut(f).body.vy = -20.;
    tick(&mut w, f);
    assert_eq!((w.fighter(f).body.vx, w.fighter(f).body.vy), (3., -4.));
    end(&mut w, f, n(7), 0);
    w.fighter_mut(f).body.vx = 20.;
    w.fighter_mut(f).body.vy = -20.;
    tick(&mut w, f);
    assert_eq!((w.fighter(f).body.vx, w.fighter(f).body.vy), (20., -20.));
    end(&mut w, f, n(3), 0);

    // A frame crossing adjacent queued windows can begin the second
    // stride before the first ends. The active stride supplies Stop.
    begin(&mut w, f, n(6), 0);
    begin(&mut w, f, n(0), 0);
    tick(&mut w, f);
    assert!((w.fighter(f).moves.net.as_ref().unwrap().vx - 960.).abs() < 0.01);
    end(&mut w, f, n(6), 0);
    tick(&mut w, f);
    assert!(w.fighter(f).moves.net.is_none());
    assert_eq!(w.fighter(f).body.vx, 0.);
    end(&mut w, f, n(0), 0);

    begin(&mut w, f, n(4), 0);
    begin(&mut w, f, n(8), 0);
    assert!(through_hit(&w, f));
    end(&mut w, f, n(4), 0);
    assert!(!through_hit(&w, f));
    end(&mut w, f, n(8), 0);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn landing_end_consumes_only_the_branch_pending_before_its_attack() {
    use crate::registry::CharHooks;
    use std::sync::LazyLock;
    static HOOKS: LazyLock<CharHooks> = LazyLock::new(|| CharHooks {
        montage_started: Some(|w, f, _| {
            assert!(state(w, f).unwrap().active.landing.is_none());
            let n = NotifyRef { montage: w.lit("Step"), index: 5 };
            begin(w, f, n, 0);
        }),
        ..Default::default()
    });

    let mut w = world();
    let f = w.players[0];
    let n = NotifyRef { montage: w.lit("Step"), index: 5 };
    w.fighter_mut(f).body.on_floor = false;
    begin(&mut w, f, n, 0);
    end(&mut w, f, n, 0);
    assert!(state(&w, f).unwrap().active.landing.is_none());

    w.fighter_mut(f).body.on_floor = true;
    w.fighter_mut(f).hooks.char = &HOOKS;
    begin(&mut w, f, n, 0);
    end(&mut w, f, n, 0);
    assert_eq!(fighter::active_montage_name(&w, f), Some(w.lit("Follow")));
    assert_eq!(state(&w, f).unwrap().active.landing, Some(w.lit("Follow")));
}

#[test]
#[ignore = "needs MVS_STORE"]
fn hit_pause_and_landing_follow_the_restored_pawn_only() {
    use crate::combat::hit::dealt_hit_pause;
    let mut w = world();
    let (f, other) = (w.players[0], w.players[1]);
    let montage = w.lit("Step");
    let n = |index| NotifyRef { montage, index };
    let blank = hash_of(&w.fighter(f).cs);
    w.fighter_mut(f).body.on_floor = false;
    begin(&mut w, f, n(4), 0);
    begin(&mut w, f, n(5), 0);
    land(&mut w, f);
    let saved = w.fighter(f).cs.clone();
    assert_ne!(hash_of(&saved), blank);
    reset(&mut w, f);
    assert_eq!(hash_of(&w.fighter(f).cs), blank);
    w.fighter_mut(f).cs.clone_from(&saved);
    for who in [f, other] {
        w.fighter_mut(who).hit.in_hit_pause_pose = false;
        dealt_hit_pause(&mut w, who, 4., 0.07, true, 0.07);
    }
    assert_eq!(w.fighter(f).hit.queued_hit_pause, 0.);
    assert_eq!(w.fighter(other).hit.queued_hit_pause, 4.);
    end(&mut w, f, n(4), 0);
    assert!(!through_hit(&w, f));
    w.fighter_mut(f).body.on_floor = true;
    w.fighter_mut(f).invuln.invuln_count = 1;
    assert!(!hidden(&w, f));
    end(&mut w, f, n(5), 0);
    assert_eq!(fighter::active_montage_name(&w, f), Some(w.lit("Follow")));
    // Starting the branch can have cleared a spawn or dodge invulnerability.
    w.fighter_mut(f).invuln.invuln_count = 1;
    assert!(hidden(&w, f));
    w.fighter_mut(f).invuln.invuln_count = 0;
    assert!(!hidden(&w, f));
    let uid = w.fighter(f).montages.montage.as_ref().unwrap().montage.uid;
    land(&mut w, f);
    assert_eq!(w.fighter(f).montages.montage.as_ref().unwrap().montage.uid, uid);
}
