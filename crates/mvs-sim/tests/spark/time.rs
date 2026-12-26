//! World-time deadlines and the same two players on the local clock.
use super::{
    build, press, replay,
    spark::{self, ECLIPSE, ECLIPSE_WASM},
    special, step_pair, words,
};
use mvs_sim::{
    InputState, World,
    package::script::time::{Cue, cues},
    snapshot::SnapshotRing,
    state::hash_of,
};

fn ready() -> World {
    ready_with(ECLIPSE)
}

fn ready_with(files: (&str, &str)) -> World {
    let mut w = build(2, files, ECLIPSE_WASM);
    while w.flow.tick < 118 {
        press(&mut w, InputState::default());
    }
    assert_eq!(w.flow.tick, 118);
    spark::in_range(&mut w);
    let b = w.players[1];
    let body = &mut w.fighter_mut(b).body;
    body.x = 360.;
    body.prev_x = 360.;
    assert_eq!(words(&w, 0), &[24, 0]);
    w
}

fn clocks(w: &World) -> [i32; 2] {
    [0, 1].map(|i| w.fighter(w.players[i]).clock.tick)
}

fn slow() -> InputState {
    InputState { y: -1., ..special() }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn six_ticks_expire_and_discard_held_edges() {
    let mut w = ready();
    step_pair(&mut w, special(), InputState::default());
    let start = clocks(&w);
    assert_eq!(words(&w, 0), &[0, 1]);
    assert!(cues(&w).next().is_none());
    for age in 0..6 {
        step_pair(&mut w, InputState::default(), slow());
        assert_eq!(clocks(&w), start);
        let cue = cues(&w).next().unwrap();
        assert_eq!((cue.age, cue.pulse, cue.key.owner), (age, age == 2, 0));
    }
    step_pair(&mut w, InputState::default(), slow());
    assert_eq!(w.flow.tick, 126);
    assert_eq!(clocks(&w), start.map(|n| n + 1));
    assert_eq!(words(&w, 1), &[24, 0]);
    assert_eq!(words(&w, 0), &[1, 1]);
    assert!(cues(&w).next().is_none());
}

#[test]
#[ignore = "needs MVS_STORE"]
fn stop_swap_ko_and_corrected_input() {
    let mut w = ready();
    let [a, b] = [w.players[0], w.players[1]];
    let mut ring = SnapshotRing::new(3, &w);
    ring.save(0, &w);
    press(&mut w, special());
    ring.save(1, &w);
    let start = clocks(&w);
    for x in [348., 336.] {
        press(&mut w, InputState::default());
        assert_eq!(w.fighter(b).body.x, x);
        assert_eq!(clocks(&w), start);
    }
    ring.save(2, &w);
    let run = |w: &mut World| {
        press(w, InputState::default());
        assert_eq!(w.flow.tick, 122);
        assert_eq!([w.fighter(a).body.x, w.fighter(b).body.x], [336., 0.]);
        let at_swap = (hash_of(w), cues(w).collect::<Vec<Cue>>());
        assert!(at_swap.1[0].pulse && at_swap.1[0].sound);
        // Fixture for the stage displacement on the next world step.
        // Leave the actual blast check and all cleanup to World::step.
        w.fighter_mut(a).body.x = 100000.;
        press(w, InputState::default());
        assert_eq!(w.flow.tick, 123);
        assert!(w.fighter(a).life.dead > 0.);
        assert_eq!(clocks(w)[1], start[1]);
        assert_eq!(w.fighter(b).body.x, 0.);
        assert!(cues(w).next().is_none());
        (at_swap, hash_of(w))
    };
    let expected = run(&mut w);
    assert!(ring.load(2, &mut w));
    assert_eq!(run(&mut w), expected);
    for n in 1..=3 {
        press(&mut w, InputState::default());
        assert_eq!(clocks(&w)[1], start[1] + n);
        assert!(cues(&w).next().is_none());
    }
    assert!(ring.load(0, &mut w));
    for _ in 119..=126 {
        press(&mut w, InputState::default());
        assert_eq!(words(&w, 0), &[24, 0]);
        assert!(cues(&w).next().is_none());
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn slow_survives_overlapping_stop() {
    let mut w = ready();
    step_pair(&mut w, special(), slow());
    let start = clocks(&w);
    assert_eq!(words(&w, 1), &[0, 1]);
    replay(&mut w, |w| {
        for elapsed in 1..=61 {
            press(w, InputState::default());
            let ticks = if elapsed <= 6 {
                0
            } else if elapsed <= 60 {
                (elapsed - 6) / 2
            } else {
                28
            };
            assert_eq!(clocks(w), start.map(|n| n + ticks), "step {elapsed}");
            assert_eq!(
                cues(w).count(),
                if elapsed <= 6 {
                    2
                } else if elapsed <= 60 {
                    1
                } else {
                    0
                }
            );
        }
    });
}

/// Eclipse with a stop of 60 ticks, longer than the 24 its script waits between casts.
fn long_stop() -> String {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/lab-fighters/eclipse/fighter.toml");
    let mut toml: toml::Table = mvs_fighter_format::author::load(&path).unwrap().1.parse().unwrap();
    let stop = toml["timelines"].as_array_mut().unwrap()[0].as_table_mut().unwrap();
    assert_eq!(stop["rate_q16"].as_integer(), Some(0));
    stop.insert("ticks".into(), 60.into());
    stop.remove("exchange");
    toml.to_string()
}

fn stopped(w: &World) -> bool {
    cues(w).any(|c| c.ticks == 60 && c.dim_percent == 48)
}

#[test]
#[ignore = "needs MVS_STORE"]
fn play_runs_as_long_as_a_stop_before_the_next() {
    let moves = long_stop();
    let mut w = ready_with((ECLIPSE.0, &moves));
    let start = clocks(&w);
    // Both players ask on every tick they can, one tick apart.
    let mut runs = vec![(false, 0)];
    for n in 0..400 {
        let on = if n % 2 == 0 { special() } else { InputState::default() };
        let off = if n % 2 == 0 { InputState::default() } else { special() };
        step_pair(&mut w, on, off);
        let now = stopped(&w);
        match runs.last_mut().unwrap() {
            (was, len) if *was == now => *len += 1,
            _ => runs.push((now, 1)),
        }
    }
    assert!(runs.len() >= 6, "{runs:?}");
    for &(stop, len) in &runs[1..runs.len() - 1] {
        assert!(if stop { len == 60 } else { len >= 60 }, "{runs:?}");
    }
    assert!(clocks(&w)[0] - start[0] >= 180);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn stops_of_one_tick_overlap_and_a_ko_shortens_the_rest() {
    let moves = long_stop();
    let mut w = ready_with((ECLIPSE.0, &moves));
    step_pair(&mut w, special(), special());
    step_pair(&mut w, InputState::default(), InputState::default());
    assert_eq!(cues(&w).filter(|c| c.age == 0).count(), 2);

    let mut w = ready_with((ECLIPSE.0, &moves));
    press(&mut w, special());
    for _ in 0..5 {
        press(&mut w, InputState::default());
    }
    let a = w.players[0];
    w.fighter_mut(a).body.x = 100000.;
    press(&mut w, InputState::default());
    assert!(w.fighter(a).life.dead > 0. && !stopped(&w));
    // The other player's next stop waits out the few ticks this one held, not the 60 it was to last.
    let mut waited = 0;
    while !stopped(&w) {
        waited += 1;
        assert!(waited < 20, "still refused");
        let input = if waited % 2 == 0 { special() } else { InputState::default() };
        step_pair(&mut w, InputState::default(), input);
    }
    assert!(waited >= 6, "{waited}");
}

#[test]
#[ignore = "needs MVS_STORE"]
fn refused_target_keeps_meter() {
    let mut w = ready();
    let b = w.players[1];
    w.fighter_mut(b).body.x = 2000.;
    step_pair(&mut w, special(), InputState::default());
    assert_eq!(words(&w, 0), &[24, 0]);
    press(&mut w, InputState::default());
    assert_eq!(cues(&w).count(), 0);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn hit_pause_waits_while_a_helper_platform_moves() {
    let mut w = super::opponents(2, ECLIPSE, ECLIPSE_WASM, Some((spark::ORBIT, spark::ORBIT_WASM)));
    spark::in_range(&mut w);
    let b = w.players[1];
    let body = &mut w.fighter_mut(b).body;
    body.x = 360.;
    body.prev_x = 360.;
    step_pair(&mut w, special(), slow());
    w.fighter_mut(b).hit.hitpause = 4.;
    press(&mut w, InputState::default());
    let x = w.runtime_solids.as_ref().unwrap()[0].at().0;
    for _ in 0..5 {
        step_pair(&mut w, InputState::default(), InputState::default());
        assert_eq!(w.fighter(b).hit.hitpause, 4.);
    }
    assert!(w.runtime_solids.as_ref().unwrap()[0].at().0 > x + 10.);
    press(&mut w, InputState::default());
    assert_eq!(w.fighter(b).hit.hitpause, 3.);
}

#[test]
fn reject_invalid_timelines_before_play() {
    for bad in [
        "ticks=0",
        "ticks=601",
        "ticks=10\npulse=10",
        "ticks=6\ndim_percent=91",
        "ticks=6\nsound=true",
        "ticks=6\nexchange={reach=50,pull_cm=1,swap_at=6}",
        "ticks=10\nrate_q16=65537",
    ] {
        let source = format!(
            "[[timelines]]\n{bad}\n{}\n[[moves]]{}",
            if bad.contains("rate_q16") { "" } else { "rate_q16=0" },
            ECLIPSE.1.split_once("[[moves]]").unwrap().1
        );
        let def = mvs_sim::package::Definition::new("mod.test.eclipse", Default::default())
            .unwrap()
            .with_script(serde_json::from_str(r#"{"abi":1,"words":2,"reset":"stock"}"#).unwrap(), ECLIPSE_WASM)
            .unwrap();
        assert!(def.with_moves(&source).err().unwrap().contains("timelines[0]"), "{bad}");
    }
}
