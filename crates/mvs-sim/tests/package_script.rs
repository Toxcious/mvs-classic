//! Real Spark module through combat, rollback and guest faults.
#![cfg(feature = "custom-fighters")]
use mvs_sim::{
    InputState, MatchSetup, World,
    package::{self, script},
    setup::MatchPlayer,
    snapshot::SnapshotRing,
    state::hash_of,
    world::{blast, flow, reset},
};
use spark::{SPARK, WASM, burst, special, tap};
#[path = "spark/attachments.rs"]
mod attachments;
#[path = "spark/bodies.rs"]
mod bodies;
#[path = "spark/body_limits.rs"]
mod body_limits;
#[path = "spark/borrow.rs"]
mod borrow;
#[path = "spark/clocks.rs"]
mod clocks;
#[path = "spark/events.rs"]
mod events;
#[path = "spark/forms.rs"]
mod forms;
#[path = "spark/helpers.rs"]
mod helpers;
#[path = "spark/history.rs"]
mod history;
#[path = "spark/links.rs"]
mod links;
#[path = "spark/marks.rs"]
mod marks;
#[path = "spark/origin.rs"]
mod origin;
#[path = "spark/portals.rs"]
mod portals;
#[path = "spark/proxy.rs"]
mod proxy;
#[path = "spark/resolution.rs"]
mod resolution;
use crate::spark;
#[path = "spark/squall.rs"]
mod squall;
#[path = "spark/team.rs"]
mod team;
#[path = "spark/terrain.rs"]
mod terrain;
#[path = "spark/time.rs"]
mod time;

#[test]
#[ignore = "requires rustup target add wasm32v1-none"]
fn committed_spark_matches_source() {
    rebuild("squall", spark::SQUALL_WASM);
    rebuild("rally", spark::RALLY_WASM);
    rebuild("eclipse", spark::ECLIPSE_WASM);
    rebuild("orbit", spark::ORBIT_WASM);
    rebuild("winch", spark::WINCH_WASM);
    rebuild("prism", spark::PRISM_WASM);
    rebuild("spark", WASM);
    rebuild("relay", spark::RELAY_WASM);
}
fn rebuild(name: &str, expected: &[u8]) {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/lab-fighters");
    // wasm-ld writes the output filename into the name section.
    let scratch = std::env::temp_dir().join(format!("spark-{}", std::process::id()));
    std::fs::create_dir(&scratch).unwrap();
    let path = scratch.join("fighter.wasm");
    let status = std::process::Command::new("rustc")
        .current_dir(dir.join(name))
        .args([
            "--edition=2024",
            "--target",
            "wasm32v1-none",
            "--crate-type",
            "cdylib",
            "-C",
            "opt-level=s",
            "-C",
            "panic=abort",
            "-C",
            "link-arg=-zstack-size=16384",
            "-C",
            "link-arg=--initial-memory=65536",
            "-C",
            "link-arg=--max-memory=65536",
            "-o",
        ])
        .arg(&path)
        .arg("fighter.rs")
        .status()
        .unwrap();
    if !status.success() {
        let _ = std::fs::remove_dir(&scratch);
        panic!("install the target with rustup target add wasm32v1-none");
    }
    let result = std::fs::read(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(scratch).unwrap();
    assert!(result == expected, "rebuild {name}/fighter.wasm from fighter.rs with the pinned compiler");
}

fn build(n: usize, files: (&str, &str), wasm: &[u8]) -> World {
    matchup(n, files, wasm, false)
}

fn matchup(n: usize, files: (&str, &str), wasm: &[u8], against_relay: bool) -> World {
    opponents(n, files, wasm, against_relay.then_some((spark::RELAY, spark::RELAY_WASM)))
}

type Guest<'a> = ((&'a str, &'a str), &'a [u8]);
fn opponents(n: usize, files: (&str, &str), wasm: &[u8], other: Option<Guest<'_>>) -> World {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let mut data = mvs_data::GameData::load(&store, &[], "trainingroomsmall").unwrap();
    data.buff_defaults = Some(mvs_data::shared(&store, mvs_data::path::BUFF_DEFAULTS).unwrap());
    let (id, definition) = spark::package(files, wasm);
    let mut defs = vec![definition];
    let mut players = vec![MatchPlayer { character: Some(id), ..Default::default() }; n];
    if let Some((files, wasm)) = other {
        let (other, relay) = spark::package(files, wasm);
        players[1].character = Some(other);
        defs.push(relay);
    }
    let setup = MatchSetup { players, friendly_fire: true, ..Default::default() };
    let mut w = package::lab_world(data, 7, &setup, &defs).unwrap();
    let inputs = vec![InputState::default(); n];
    for _ in 0..90 {
        w.step(&inputs);
        w.events.clear();
    }
    w
}

fn read(w: &World) -> script::Reading<'_> {
    script::inspect(w, w.players[0]).unwrap()
}

fn press(w: &mut World, input: InputState) {
    w.step(&[input, InputState::default()]);
    w.events.clear();
}

fn replay(w: &mut World, act: impl Fn(&mut World)) {
    let mut ring = SnapshotRing::new(1, w);
    ring.save(0, w);
    act(w);
    let hash = hash_of(w);
    assert!(ring.load(0, w));
    act(w);
    assert_eq!(hash, hash_of(w));
}

#[test]
#[ignore = "needs MVS_STORE"]
fn item_edge_is_consumed_once_and_rollback_restores_it() {
    for index in [4, 5] {
        let wasm = wat::parse_str(format!(
            r#"(module
            (import "mvs_v1" "pressed" (func $edge (param i32) (result i32)))
            (import "mvs_v1" "consume" (func $take (param i32)))
            (import "mvs_v1" "read_i32" (func $read (param i32) (result i32)))
            (import "mvs_v1" "write_i32" (func $write (param i32 i32)))
            (memory (export "memory") 1 1)
            (func (export "hit_given") (param f32))
            (func (export "before_control")
              (if (call $edge (i32.const 4)) (then
                (call $write (i32.const 0) (i32.add (call $read (i32.const 0)) (i32.const 1)))
                (call $take (i32.const {index}))))))"#
        ))
        .unwrap();
        let mut w = build(2, SPARK, &wasm);
        replay(&mut w, |w| {
            let item = InputState { item: true, ..Default::default() };
            press(w, item);
            assert_eq!(w.fighter(w.players[0]).controls.prev.item, index == 4);
            press(w, item);
            assert_eq!(read(w).words[0], i32::from(index == 4));
            press(w, InputState::default());
            press(w, item);
            assert_eq!(read(w).words[0], if index == 4 { 2 } else { 0 });
        });
    }
}

fn full() -> World {
    let mut w = build(2, SPARK, WASM);
    for _ in 0..20 {
        tap(&mut w, press);
        if read(&w).words[17] >= 10_000 {
            return w;
        }
    }
    panic!("meter never filled: {:?}", read(&w).words);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn every_tick_restored() {
    let mut w = build(2, SPARK, WASM);
    let idle = read(&w).fuel;
    let mut peak = 0;
    let mut direct = w.clone();
    for _ in 0..17 {
        tap(&mut direct, press);
        tap(&mut w, |w, input| {
            replay(w, |w| press(w, input));
            let r = read(w);
            peak = peak.max(r.fuel);
            assert_eq!(r.words[..16].iter().sum::<i32>(), r.words[17]);
        });
        assert_eq!(hash_of(&w), hash_of(&direct));
    }
    assert_eq!(read(&w).words[16], 1, "17 contacts wrap the history");
    assert_eq!(script::inspect(&w, w.players[1]).unwrap().words, &[0; 18]);
    spark::in_range(&mut w);
    spark::in_range(&mut direct);
    replay(&mut w, |w| press(w, special()));
    press(&mut direct, special());
    assert_eq!(hash_of(&w), hash_of(&direct));
    burst(&w);
    eprintln!("Spark fuel: idle {idle}, peak during Tap {peak}, activation {}", read(&w).fuel);
    for _ in 0..45 {
        replay(&mut w, |w| press(w, InputState::default()));
        press(&mut direct, InputState::default());
        assert_eq!(hash_of(&w), hash_of(&direct));
    }
    assert!(read(&w).words[17] > 0, "Burst itself deals damage");
    let a = w.players[0];
    let ko = |w: &mut World| {
        w.fighter_mut(a).body.x = 100000.;
        blast::check_blast(w, a);
    };
    let mut lab = w.clone();
    replay(&mut w, ko);
    ko(&mut direct);
    assert!(w.fighter(a).life.dead > 0.);
    assert_eq!(hash_of(&w), hash_of(&direct));
    replay(&mut w, |w| flow::respawn(w, a));
    flow::respawn(&mut direct, a);
    assert_eq!(hash_of(&w), hash_of(&direct));
    assert_eq!(read(&w).words, &[0; 18]);
    replay(&mut lab, reset::reset);
    assert_eq!(read(&lab).words, &[0; 18]);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn copies_can_diverge_in_parallel() {
    let mut keep = full();
    let mut spend = keep.clone();
    let words = read(&keep).words.to_owned();
    std::thread::scope(|s| {
        for (w, activate) in [(&mut spend, true), (&mut keep, false)] {
            s.spawn(move || {
                for _ in 0..20 {
                    let mut copy = w.clone();
                    press(&mut copy, InputState { special: activate, ..Default::default() });
                    if activate {
                        burst(&copy);
                    } else {
                        assert_eq!(read(&copy).words, read(w).words);
                    }
                }
            });
        }
    });
    assert_eq!(read(&keep).words, words);
    assert_eq!(hash_of(&keep), hash_of(&spend));
}

#[test]
#[ignore = "needs MVS_STORE"]
fn refused_batch_preserves_press_and_meter() {
    let ready = full();
    let a = ready.players[0];
    for case in ["busy", "hitstun", "air"] {
        let mut w = ready.clone();
        match case {
            "busy" => press(&mut w, InputState { attack: true, ..Default::default() }),
            "hitstun" => w.fighter_mut(a).hit.hitstun = 10.,
            _ => {
                press(&mut w, InputState { jump: true, ..Default::default() });
                for _ in 0..10 {
                    press(&mut w, InputState::default());
                }
                assert!(!w.fighter(a).body.on_floor);
            }
        }
        let words = read(&w).words.to_owned();
        replay(&mut w, |w| press(w, special()));
        assert_eq!(read(&w).words, words, "{case}");
        assert!(w.fighter(a).controls.inp.special && !w.fighter(a).controls.prev.special, "{case}");
        assert!(read(&w).notice.is_some() && !read(&w).disabled, "{case}");
    }
}

// Keep Spark's imports and its pressed(SPECIAL) branch. Replace only the
// branch body, preserving the section sizes with nops. Even on a fault,
// the guest first stages a meter write that the host must discard.
fn faulty(instructions: &[u8]) -> Vec<u8> {
    let mut wasm = WASM.to_owned();
    let start = wasm.windows(5).position(|s| s == [0x45, 0x0d, 0, 0x41, 17]).unwrap() + 3;
    let end = start + wasm[start..].windows(3).position(|s| s == [0x0b; 3]).unwrap() + 1;
    let body = &mut wasm[start..end];
    body.fill(1);
    // i32.const 17; i32.const 7; call write_i32
    body[..6].copy_from_slice(&[0x41, 17, 0x41, 7, 0x10, 4]);
    body[6..6 + instructions.len()].copy_from_slice(instructions);
    wasm
}

fn fallback(w: &mut World) {
    let a = w.players[0];
    assert!(read(w).disabled && read(w).notice.is_some());
    assert_eq!(read(w).words, &[0; 18]);
    assert!(!script::inspect(w, w.players[1]).unwrap().disabled);
    press(w, InputState { attack: true, ..Default::default() });
    let m = w.fighter(a).montages.montage.as_ref().unwrap();
    assert_eq!(w.names.str(m.montage.name), "@mod.example.spark.Tap");
    w.fighter_mut(a).body.x = 100000.;
    blast::check_blast(w, a);
    flow::respawn(w, a);
    assert!(read(w).disabled);
    reset::reset(w);
    assert!(!read(w).disabled);
    assert_eq!(read(w).strikes, 0);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn trap_and_bad_word_disable_only_the_caller() {
    // unreachable, then a different module with read_i32(18); drop.
    for code in [&[0][..], &[0x41, 18, 0x10, 1, 0x1a]] {
        let mut w = build(2, SPARK, &faulty(code));
        replay(&mut w, |w| press(w, special()));
        fallback(&mut w);
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn third_overrun_disables_even_after_restore() {
    // loop { br 0 }
    let mut w = build(2, SPARK, &faulty(&[0x03, 0x40, 0x0c, 0, 0x0b]));
    press(&mut w, special());
    assert_eq!(read(&w).strikes, 1);
    assert!(read(&w).notice.is_some());
    assert_eq!(read(&w).words, &[0; 18]);
    let mut spaced = w.clone();
    for _ in 0..61 {
        press(&mut spaced, InputState::default());
    }
    for world in [&mut w, &mut spaced] {
        press(world, InputState::default());
        press(world, special());
        assert!(!read(world).disabled);
        press(world, InputState::default());
        replay(world, |w| press(w, special()));
    }
    assert!(!read(&spaced).disabled);
    assert_eq!(read(&w).strikes, 3);
    fallback(&mut w);
}

#[test]
#[ignore = "needs MVS_STORE and exclusive CPU timing"]
fn rollback_cost() {
    for (n, depth) in [(4, 24), (8, 16)] {
        for (name, files) in [("Reed", REED), ("Spark", SPARK)] {
            let mut w = build(n, files, WASM);
            let mut ring = SnapshotRing::new(depth, &w);
            let mut inputs = vec![InputState::default(); n];
            ring.save(0, &w);
            let mut timings = Vec::new();
            for run in 0..220 {
                let start = std::time::Instant::now();
                assert!(ring.load(0, &mut w));
                for tick in 0..depth {
                    ring.save(u32::try_from(tick).unwrap(), &w);
                    inputs.fill(InputState { attack: tick == 0, special: tick == 12, ..Default::default() });
                    w.step(&inputs);
                    w.events.clear();
                }
                let elapsed = start.elapsed();
                if run >= 20 {
                    timings.push(elapsed);
                }
            }
            if files == SPARK {
                assert!(read(&w).calls > 0 && !read(&w).disabled);
            }
            timings.sort_unstable();
            eprintln!(
                "{name} {n}x{depth} rollback incl. restore and saves: median {:?}, p99 {:?}",
                timings[99], timings[197]
            );
        }
    }
}

fn relay() -> World {
    let mut w = build(2, spark::RELAY, spark::RELAY_WASM);
    spark::in_range(&mut w);
    w
}

fn step_pair(w: &mut World, a: InputState, b: InputState) {
    replay(w, |w| {
        w.step(&[a, b]);
        w.events.clear();
    });
}

fn words(w: &World, i: usize) -> &[i32] {
    let r = script::inspect(w, w.players[i]).unwrap();
    assert!(!r.disabled, "{:?}", r.notice);
    r.words
}

#[test]
#[ignore = "needs MVS_STORE"]
fn frozen_contact_and_defense_order() {
    let mut w = relay();
    for tick in 0..15 {
        step_pair(&mut w, InputState { attack: tick == 0, x: 1., ..Default::default() }, InputState::default());
        if words(&w, 0)[3] > 0 {
            break;
        }
    }
    let a = words(&w, 0);
    let b = words(&w, 1);
    assert_eq!((a[1], b[2]), (600, 600), "{a:?} {b:?}");
    assert_eq!((a[3], b[4]), (500, 500));
    assert_eq!((a[5], b[6]), (1, 1));
}

#[test]
#[ignore = "needs MVS_STORE"]
fn guard_counters_once() {
    let mut w = relay();
    for tick in 0..15 {
        step_pair(
            &mut w,
            InputState { attack: tick == 0, x: 1., ..Default::default() },
            InputState { y: -1., ..Default::default() },
        );
        if words(&w, 1)[6] == 2 {
            break;
        }
    }
    let b = words(&w, 1);
    assert_eq!((b[0], b[4], b[6], b[7]), (0, 0, 2, 1), "{b:?}");
    assert_eq!(words(&w, 0)[5], 2);
    for _ in 0..25 {
        step_pair(&mut w, InputState::default(), InputState::default());
    }
    assert!(words(&w, 1)[3] > 0, "counter must land: {:?}", words(&w, 1));
}

#[test]
#[ignore = "needs MVS_STORE"]
fn reflected_shot_changes_credit() {
    let mut w = relay();
    let b = w.players[1];
    w.fighter_mut(b).body.x = 260.;
    w.fighter_mut(b).body.prev_x = 260.;
    let mut reflected = false;
    for tick in 0..55 {
        step_pair(
            &mut w,
            InputState { special: tick == 0, ..Default::default() },
            InputState { y: -1., ..Default::default() },
        );
        reflected |= words(&w, 1)[6] == 3;
        if words(&w, 1)[3] > 0 {
            break;
        }
    }
    assert!(reflected, "{:?} {:?} {:?}", words(&w, 0), words(&w, 1), script::inspect(&w, b).unwrap().notice);
    assert!(words(&w, 1)[3] > 0, "{:?} {:?}", words(&w, 0), words(&w, 1));
    assert_eq!(words(&w, 0)[4], words(&w, 1)[3]);
    assert_eq!(words(&w, 0)[3], 0);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn branch_into_aimed_shot() {
    let mut w = relay();
    press(&mut w, InputState { attack: true, x: 1., ..Default::default() });
    replay(&mut w, |w| press(w, InputState { special: true, y: 0.5, ..Default::default() }));
    let m = w.fighter(w.players[0]).montages.montage.as_ref().unwrap();
    assert_eq!(w.names.str(m.montage.name), "@mod.example.relay.Needle", "{:?}", read(&w).notice);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn charged_move_uses_timed_armor_and_releases() {
    let mut w = relay();
    let a = w.players[0];
    for i in 0..28 {
        replay(&mut w, |w| press(w, InputState { attack: true, ..Default::default() }));
        if i == 1 {
            assert_eq!(w.fighter(a).armor.armor_packs.len(), 1);
        }
    }
    assert!(w.fighter(a).armor.armor_packs.is_empty());
    replay(&mut w, |w| press(w, InputState::default()));
    let c = &w.fighter(a).charge;
    assert!(c.charge_released && c.charge_pct > 0.25, "charge {}", c.charge_pct);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn refused_reflection_preserves_guard_and_native_damage() {
    let moves = spark::RELAY.1.replace("reflectable = true", "reflectable = false");
    let mut w = build(2, (spark::RELAY.0, &moves), spark::RELAY_WASM);
    spark::in_range(&mut w);
    for tick in 0..30 {
        step_pair(
            &mut w,
            InputState { special: tick == 0, ..Default::default() },
            InputState { y: -1., ..Default::default() },
        );
        if words(&w, 1)[4] != 0 {
            break;
        }
    }
    let b = words(&w, 1);
    assert_eq!((b[0], b[4], b[6]), (1, 625, 1), "{b:?}");
}

const REED: (&str, &str) = (
    include_str!("../../../examples/lab-fighters/reed/fighter.toml"),
    include_str!("../../../examples/lab-fighters/reed/moves/main.toml"),
);

#[test]
#[ignore = "needs MVS_STORE"]
fn relay_matches_reeds_motion_charge_and_aim() {
    for mode in 0..3 {
        let mut reed = build(2, REED, &[]);
        let mut guest = relay();
        spark::in_range(&mut reed);
        for w in [&mut reed, &mut guest] {
            let b = w.players[1];
            w.fighter_mut(b).body.x = 550.;
            w.fighter_mut(b).body.prev_x = 550.;
        }
        let mut aimed = false;
        let mut moved = false;
        for i in 0..24 {
            let input = match mode {
                0 => InputState { attack: i == 0, x: 1., ..Default::default() },
                1 => InputState { attack: i < 22, ..Default::default() },
                _ => InputState { special: i == 0, y: if i == 0 { 0. } else { 0.5 }, ..Default::default() },
            };
            press(&mut reed, input);
            press(&mut guest, input);
            if i == 1 {
                let name = ["Slide", "Hammer", "Needle"][mode];
                for w in [&guest, &reed] {
                    let m = w.fighter(w.players[0]).montages.montage.as_ref().unwrap();
                    assert_eq!(w.names.str(m.montage.name).rsplit('.').next(), Some(name));
                }
            }
            moved |= guest.fighter(guest.players[0]).body.x != 0.;
            let motion = |w: &World| {
                let f = w.fighter(w.players[0]);
                let b = &f.body;
                let shot = w.actors.projectiles.iter().next().map(|(_, p)| (p.vx, p.vy));
                ([b.x, b.y, b.vx, b.vy, f.charge.charge_pct], shot)
            };
            assert_eq!(motion(&guest), motion(&reed), "mode {mode} tick {i}");
            aimed |= motion(&guest).1.is_some_and(|(_, vy)| vy != 0.);
        }
        let a = guest.fighter(guest.players[0]);
        match mode {
            0 => assert!(moved),
            1 => assert!(a.charge.charge_released),
            _ => assert!(aimed),
        }
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn flint_shot_keeps_its_class_when_relay_takes_ownership() {
    let files = (
        include_str!("../../../examples/lab-fighters/flint/fighter.toml"),
        include_str!("../../../examples/lab-fighters/flint/moves/main.toml"),
    );
    let moves = files.1.replace("clank = true", "clank = true\nreflectable = true");
    for guard in [false, true] {
        let mut w = matchup(2, (files.0, &moves), &[], true);
        spark::in_range(&mut w);
        let b = w.players[1];
        w.fighter_mut(b).body.x = 260.;
        w.fighter_mut(b).body.prev_x = 260.;
        for tick in 0..50 {
            step_pair(
                &mut w,
                InputState { attack: tick == 0, ..Default::default() },
                InputState { y: if guard { -1. } else { 0. }, ..Default::default() },
            );
        }
        let b = words(&w, 1);
        if guard {
            assert_eq!((b[3], b[4], b[6]), (900, 0, 3), "{b:?}");
        } else {
            assert_eq!((b[2], b[4]), (700, 600), "{b:?}");
        }
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn reflection_cancels_already_queued_overlaps() {
    let mut w = build(3, spark::RELAY, spark::RELAY_WASM);
    spark::in_range(&mut w);
    let [a, b, c] = [w.players[0], w.players[1], w.players[2]];
    for f in [b, c] {
        let y = w.fighter(a).body.y;
        let body = &mut w.fighter_mut(f).body;
        body.x = 260.;
        body.prev_x = 260.;
        body.y = y;
        body.prev_y = y;
    }
    for tick in 0..30 {
        replay(&mut w, |w| {
            w.step(&[
                InputState { special: tick == 0, ..Default::default() },
                InputState { y: -1., ..Default::default() },
                InputState::default(),
            ]);
            w.events.clear();
        });
        if words(&w, 1)[6] == 3 {
            assert_eq!(words(&w, 2)[7], 0);
            return;
        }
    }
    panic!("expected reflection");
}

fn prism() -> World {
    let mut w = build(2, spark::PRISM, spark::PRISM_WASM);
    tap(&mut w, |w, input| replay(w, |w| press(w, input)));
    assert_eq!(meter(&w).value, 1000);
    w
}

fn meter(w: &World) -> script::Display {
    script::display(w, w.players[0]).unwrap()
}

#[test]
#[ignore = "needs MVS_STORE"]
fn prism_refused_draw_matches_open_space() {
    let mut w = prism();
    let mut open = w.clone();
    replay(&mut open, |w| press(w, special()));
    assert_ne!(meter(&open).form, 0, "{:?}", read(&open).notice);
    let a = w.players[0];
    let y = w.fighter(a).body.y;
    // Approach the underside of a solid while airborne. A one-way
    // platform above a fighter is intentionally ignored by movement.
    let ground = w.stage.ground;
    w.fighter_mut(a).body.on_floor = false;
    w.stage.ground.bottom = f64::from(y) + 99.;
    w.stage.ground.top = f64::from(y) + 135.;
    let before = words(&w, 0).to_vec();
    replay(&mut w, |w| press(w, special()));
    assert_eq!(words(&w, 0), before);
    assert_eq!(meter(&w).form, 0);
    assert!(read(&w).notice.unwrap().contains("clearance"));
    w.stage.ground = ground;
    press(&mut w, InputState::default());
    replay(&mut w, |w| press(w, special()));
    assert!(read(&w).notice.is_none());
    assert_eq!(meter(&w), meter(&open));
    assert_eq!(words(&w, 0), words(&open, 0));
}

#[test]
#[ignore = "needs MVS_STORE"]
fn prism_deck_and_forced_exit() {
    use mvs_sim::fighter;
    let mut w = prism();
    let a = w.players[0];
    let mut deck = Vec::new();
    for draw in 0..3 {
        if draw > 0 {
            for _ in 0..4 {
                if meter(&w).value == 1000 {
                    break;
                }
                tap(&mut w, press);
            }
        }
        replay(&mut w, |w| press(w, special()));
        let m = meter(&w);
        assert!(m.form > 0, "{m:?} {:?}", read(&w).notice);
        assert_eq!((m.remaining, m.value), (300, 0));
        deck.push(m.form);
        let index = m.form as usize - 1;
        let scale = [1.25, 1.5, 1.75][index];
        assert_eq!(fighter::cap_half(&w, a), 90. * scale);
        let hurt = fighter::anim::sampled_boxes(&w, a).unwrap();
        assert_eq!((hurt[3], hurt[6], hurt[8]), (-50. * scale, 50. * scale, scale));
        assert_eq!(fighter::cap_radius(&w, a), 40. * scale);
        assert_eq!(fighter::max_walk(&w, a), 700. * [1.6, 1., 0.6][index]);
        for _ in 0..298 {
            press(&mut w, InputState::default());
        }
        replay(&mut w, |w| press(w, InputState { attack: true, ..Default::default() }));
        let name = w.fighter(a).montages.montage.as_ref().unwrap().montage.name;
        assert!(w.names.str(name).ends_with(["Dash", "Lift", "Crush"][index]));
        assert_eq!(meter(&w).remaining, 1);
        replay(&mut w, |w| press(w, InputState::default()));
        assert_eq!(meter(&w).form, 0);
        assert_eq!(fighter::cap_half(&w, a), 90.);
        assert_eq!(fighter::max_walk(&w, a), 700.);
        assert!(!fighter::has_attack_inst(&w, a));
    }
    deck.sort_unstable();
    assert_eq!(deck, [1, 2, 3]);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn prism_mirrors_and_resets() {
    let mut w = prism();
    let [a, b] = [w.players[0], w.players[1]];
    press(&mut w, special());
    let first = words(&w, 0).to_vec();
    assert_eq!(words(&w, 1), [0; 6]);
    assert!(meter(&w).form > 0);
    for _ in 0..55 {
        press(&mut w, InputState::default());
    }
    for id in [a, b] {
        let body = &mut w.fighter_mut(id).body;
        body.vx = 0.;
        body.vy = 0.;
    }
    spark::in_range(&mut w);
    let floor = w.fighter(a).body.y - mvs_sim::fighter::cap_half(&w, a);
    w.fighter_mut(b).body.y = floor + 90.;
    for i in 0..45 {
        step_pair(&mut w, InputState::default(), InputState { attack: i == 0, ..Default::default() });
    }
    step_pair(&mut w, InputState::default(), special());
    assert_ne!(words(&w, 1)[1], 0, "{:?} {:?}", words(&w, 1), script::inspect(&w, b).unwrap().notice);
    assert_ne!(words(&w, 1)[1], first[1]);
    assert_eq!(words(&w, 0), first);
    w.fighter_mut(a).body.x = 100000.;
    blast::check_blast(&mut w, a);
    flow::respawn(&mut w, a);
    assert_eq!(meter(&w).form, 0);
    assert_eq!(words(&w, 0), [0; 6]);
    reset::reset(&mut w);
    for id in [a, b] {
        assert_eq!(script::display(&w, id).unwrap().form, 0);
        assert_eq!(script::inspect(&w, id).unwrap().words, [0; 6]);
        assert_eq!(mvs_sim::fighter::cap_half(&w, id), 90.);
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn prism_preserves_a_size_buff_across_expiry() {
    use mvs_sim::{combat::buffs, fighter};
    let mut w = prism();
    let a = w.players[0];
    press(&mut w, special());
    let height = fighter::cap_half(&w, a);
    assert!(height > 90.);
    for _ in 0..299 {
        press(&mut w, InputState::default());
    }
    replay(&mut w, |w| {
        buffs::set_size_scale_to(w, a, 1.25);
        assert_eq!(fighter::cap_half(w, a), height * 1.25);
        press(w, InputState::default());
    });
    assert_eq!(meter(&w).form, 0);
    assert_eq!(fighter::cap_half(&w, a), 90. * 1.25);
}
