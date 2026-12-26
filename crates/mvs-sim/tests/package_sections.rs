//! Exercise actual attack starts, native section links and jump input through the Lab world.
#![cfg(feature = "custom-fighters")]
use mvs_sim::{
    InputState, MatchSetup, World,
    package::{Definition, Profile},
    setup::MatchPlayer,
};
const ID: &str = "mod.test.links";
const MOVE: &str = r#"
[[moves]]
name="Track"
air=false
button="attack"
direction="neutral"
slot="FullBody"
frames=22
windows={ gate=[3,8], strike=[13,16] }
hits=[{ window="strike", spheres=[[90,5,45]], damage=7, base=300, scaling=80, launch=[2,1], pause=2 }]
sections=[{ name="intro",at=0 }, { name="loop",at=2,repeat=true }, { name="end",at=12 }]
jumps=[{ window="gate",to="end",released="attack" }]
"#;
fn definition(script: &str) -> Result<Definition, String> {
    Definition::new(ID, Profile::default())?
        .with_guards(vec![
            mvs_sim::package::Guard::Grounded { name: "floor".into() },
            mvs_sim::package::Guard::HoldingDown { name: "down".into() },
            mvs_sim::package::Guard::ChargeAtLeast { name: "half".into(), percent: 50 },
            mvs_sim::package::Guard::Charged { name: "full".into() },
            mvs_sim::package::Guard::Not { name: "empty".into(), guard: "full".into() },
        ])?
        .with_moves(script)
}
fn world(script: &str) -> World {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &[], "trainingroomsmall").unwrap();
    let p = MatchPlayer { character: Some(ID.into()), ..Default::default() };
    let setup = MatchSetup { players: vec![p.clone(), p], ..Default::default() };
    let mut w = mvs_sim::package::lab_world(data, 7, &setup, &[definition(script).unwrap()]).unwrap();
    for _ in 0..90 {
        w.step(&[InputState::default(); 2]);
    }
    w
}
fn tick(w: &mut World, held: bool) -> Option<f64> {
    let inputs = [InputState { attack: held, ..Default::default() }, InputState::default()];
    let mut replay = w.clone();
    w.step(&inputs);
    replay.step(&inputs);
    assert_eq!(mvs_sim::state::hash_of(w), mvs_sim::state::hash_of(&replay));
    w.fighter(w.players[0]).montages.montage.as_ref().filter(|s| !s.ended).map(|s| s.pos * 60.)
}
#[test]
fn rejects_broken_links() {
    for (a, b, field) in [
        ("at=2,", "at=0,", "sections[1].at"),
        ("to=\"end\"", "to=\"missing\"", "jumps[0].to"),
        ("repeat=true", "loop_ticks=0", "loop_ticks"),
        ("released=\"attack\"", "input=\"bad\"", "input"),
        ("released=\"attack\"", "guard=\"bad\"", "guard"),
        ("name=\"loop\"", "name=\"INTRO\"", "sections[1].name"),
    ] {
        let error = definition(&MOVE.replace(a, b)).unwrap_err();
        assert!(error.contains(field), "{field}: {error}");
    }
}
#[test]
#[ignore = "needs MVS_STORE"]
fn held_loop_and_timeout() {
    let mut w = world(MOVE);
    for i in 0..104 {
        let pos = tick(&mut w, true).unwrap();
        assert!(pos < 12.001, "{i}: {pos}");
    }
    let end = tick(&mut w, false).unwrap();
    assert!((end - 12.).abs() < 0.001, "{end}");
    assert!(tick(&mut w, false).unwrap() > 12.);
    for _ in 0..15 {
        tick(&mut w, false);
    }
    assert!(tick(&mut w, false).is_none());
    for selector in ["held=\"attack\"", "input=\"neutral\"", "guard=\"empty\"", "guard=\"empty\", once=true"] {
        let mut w = world(&MOVE.replace("released=\"attack\"", selector));
        for _ in 0..3 {
            assert!(tick(&mut w, true).unwrap() < 12.);
        }
        let end = tick(&mut w, true).unwrap();
        assert!((end - 12.).abs() < 0.001, "{selector}: {end}");
    }
    let timed = MOVE.replace("repeat=true", "loop_ticks=40");
    let mut w = world(&timed);
    for _ in 0..41 {
        assert!(tick(&mut w, true).unwrap() < 12.001);
    }
    assert!((tick(&mut w, true).unwrap() - 12.).abs() < 0.001);
    assert!(tick(&mut w, true).unwrap() > 12.);
}
/// A timed loop plays its whole count however long the section before it was held, and again when it is entered again.
#[test]
#[ignore = "needs MVS_STORE"]
fn timed_loop_counts_from_its_entry() {
    let head = MOVE.split("sections=").next().unwrap().replace("gate=[3,8]", "gate=[0,6]");
    let timed = format!(
        r#"{head}
sections=[{{ name="wait",at=0,repeat=true }}, {{ name="spin",at=6,loop_ticks=30 }}, {{ name="end",at=12 }}]
jumps=[{{ window="gate",to="spin",released="attack" }}]"#
    );
    let spin = |w: &mut World, held: &dyn Fn(usize) -> bool| {
        (0..200).filter(|&i| tick(w, held(i)).is_some_and(|p| (5.999..11.999).contains(&p))).count()
    };
    let counts = [5, 60, 150].map(|hold| spin(&mut world(&timed), &|i| i < hold));
    assert_eq!(counts, [30; 3]);
    let again = timed
        .replace(r#"released="attack" }]"#, r#"released="attack" }, { window="strike",to="spin",held="attack" }]"#);
    // The end jumps back into the loop while the button is down.
    let twice = spin(&mut world(&again), &|i| i < 5 || (30..60).contains(&i));
    assert_eq!(twice, 60);
}
fn full(w: &World) -> bool {
    mvs_sim::package::inspect(w, w.players[0]).contains(&mvs_sim::package::Reading::Guard { name: "full", pass: true })
}
fn hold() -> String {
    let script = MOVE.split("jumps=").next().unwrap();
    format!(
        r#"{script}
hold={{ section="loop", release="end", ticks=20, damage="1.5", knockback="1.25" }}"#
    )
}
#[test]
#[ignore = "needs MVS_STORE"]
fn release_uses_elapsed_and_does_not_restart() {
    for (ticks, pct) in [(2, 0.), (12, 0.5), (40, 1.)] {
        let mut w = world(&hold());
        for i in 0..ticks {
            tick(&mut w, true);
            assert!(!full(&w), "tick {i}");
        }
        tick(&mut w, false);
        let c = &w.fighter(w.players[0]).charge;
        assert!(c.charge_released, "{ticks} ticks: {}", c.charge_pct);
        assert!((c.charge_pct - pct).abs() < 0.055, "{ticks} got {}", c.charge_pct);
        assert!((c.charge_mult - (1. + pct * 0.25)).abs() < 0.02);
        assert!((c.charge_dmg_mult - (1. + pct * 0.5)).abs() < 0.03);
        assert_eq!(full(&w), pct == 1.);
        let readings = mvs_sim::package::inspect(&w, w.players[0]);
        for (name, pass) in [("half", c.charge_pct >= 0.5), ("floor", true), ("down", false)] {
            assert!(readings.contains(&mvs_sim::package::Reading::Guard { name, pass }));
        }
        for _ in 0..20 {
            tick(&mut w, false);
        }
        assert!(!full(&w));
        let c = &w.fighter(w.players[0]).charge;
        assert_eq!(c.charge_notify, -1);
        assert_eq!(c.charge_pct, 0.);
    }
}
#[test]
#[ignore = "needs MVS_STORE"]
fn full_hold_on_timeout_and_single_pass() {
    for (mode, ticks) in [("", 12), (",loop_ticks=48", 50), (",loop_ticks=50", 52)] {
        let script = hold().replace(",repeat=true", mode).replace("ticks=20, ", "");
        let mut w = world(&script);
        for _ in 0..ticks {
            tick(&mut w, true);
        }
        assert!(full(&w), "mode {mode}, pct {}", w.fighter(w.players[0]).charge.charge_pct);
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn interruption_discards_charge() {
    let mut w = world(&hold());
    for _ in 0..10 {
        tick(&mut w, true);
    }
    let f = w.players[0];
    assert!(w.fighter(f).charge.charge_pct > 0.);
    let mut replay = w.clone();
    for run in [&mut w, &mut replay] {
        mvs_sim::fighter::anim::stop_montage(run, f, None, None);
        assert_eq!(run.fighter(f).charge.charge_notify, -1);
        assert_eq!(run.fighter(f).charge.charge_pct, 0.);
        assert_eq!(run.fighter(f).charge.charge_dmg_mult, 1.);
        assert_eq!(run.fighter(f).charge.charge_mult, 1.);
        assert!(run.fighter(f).branching.charge_btn.is_none());
        assert!(!full(run));
    }
    assert_eq!(mvs_sim::state::hash_of(&w), mvs_sim::state::hash_of(&replay));
}
#[test]
#[ignore = "needs MVS_STORE"]
fn released_contact_scales_damage() {
    let mut damage = 0.;
    for ticks in [1, 12, 40] {
        let mut w = world(&hold());
        let [a, b] = [w.players[0], w.players[1]];
        for (f, x, d) in [(a, 0., 1.), (b, 105., -1.)] {
            let body = &mut w.fighter_mut(f).body;
            body.x = x;
            body.prev_x = x;
            body.facing_dir = d;
        }
        for _ in 0..ticks {
            tick(&mut w, true);
        }
        for _ in 0..7 {
            tick(&mut w, false);
        }
        let hit = w.fighter(b).stats.damage;
        assert!(hit > damage, "{ticks} ticks: {hit} after {damage}");
        damage = hit;
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn charging_during_jump_and_forced_release() {
    let mut w = world(&hold().replace("air=false", "air=true"));
    w.step(&[InputState { jump: true, ..Default::default() }, InputState::default()]);
    for _ in 0..5 {
        tick(&mut w, false);
    }
    for _ in 0..7 {
        tick(&mut w, true);
    }
    let owner = w.players[0];
    let c = &w.fighter(owner).charge;
    assert!(c.charge_pct > 0. && !c.charge_released);
    let input =
        InputState { attack: true, force_release: Some(mvs_sim::input::AttackBtn::Attack), ..Default::default() };
    let mut replay = w.clone();
    for run in [&mut w, &mut replay] {
        run.step(&[input, InputState::default()]);
        let c = &run.fighter(owner).charge;
        assert!(c.charge_released && c.charge_pct < 1.);
    }
    assert_eq!(mvs_sim::state::hash_of(&w), mvs_sim::state::hash_of(&replay));
}

#[test]
fn rejects_invalid_release_thresholds() {
    for percent in [0, 101] {
        let guard = mvs_sim::package::Guard::ChargeAtLeast { name: "half".into(), percent };
        let result = Definition::new(ID, Profile::default()).unwrap().with_guards(vec![guard]);
        assert!(result.unwrap_err().contains("percent"));
    }
}
