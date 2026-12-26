//! Every example package against every beta fighter: two minutes of random presses each, with a rollback every three
//! seconds. Native code reads tables a package's compiled body has to fill, and only a match with the fighter that
//! reads one shows a gap.
#![cfg(feature = "custom-fighters")]
use mvs_sim::{InputState, MatchSetup, World, package::script, setup::MatchPlayer, state::hash_of};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::spark;

const TICKS: u32 = 7200;
const SAVE_EVERY: u32 = 180;
// Both ignored tests can run together under libtest. Give the worker pool
// the whole slot only while the separate roster load is idle.
static ROSTER_RUN: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn workers(available: usize, slot: Option<usize>, tests: Option<usize>) -> usize {
    let budget = slot.filter(|&n| n > 0).unwrap_or(6);
    budget.min(available).min(tests.unwrap_or(usize::MAX)).clamp(1, PACKAGES.len() * ROSTER.len())
}

#[test]
fn roster_workers_obey_both_caps() {
    assert_eq!(workers(16, None, None), 6);
    assert_eq!(workers(12, Some(12), Some(12)), 12);
    assert_eq!(workers(12, Some(4), Some(12)), 4);
    assert_eq!(workers(12, Some(9), Some(3)), 3);
    assert_eq!(workers(2, Some(12), None), 2);
    assert_eq!(workers(1, None, None), 1);
}

const PACKAGES: [(&str, &str); 16] = [
    (
        include_str!("../../../examples/lab-fighters/cairn/fighter.toml"),
        include_str!("../../../examples/lab-fighters/cairn/moves/main.toml"),
    ),
    (
        include_str!("../../../examples/lab-fighters/kite/fighter.toml"),
        include_str!("../../../examples/lab-fighters/kite/moves/main.toml"),
    ),
    (
        include_str!("../../../examples/lab-fighters/flint/fighter.toml"),
        include_str!("../../../examples/lab-fighters/flint/moves/main.toml"),
    ),
    (
        include_str!("../../../examples/lab-fighters/brook/fighter.toml"),
        include_str!("../../../examples/lab-fighters/brook/moves/main.toml"),
    ),
    (
        include_str!("../../../examples/lab-fighters/reed/fighter.toml"),
        include_str!("../../../examples/lab-fighters/reed/moves/main.toml"),
    ),
    (
        include_str!("../../../examples/lab-fighters/stress/fighter.toml"),
        include_str!("../../../examples/lab-fighters/stress/moves/main.toml"),
    ),
    (
        include_str!("../../../examples/lab-fighters/pip/fighter.toml"),
        include_str!("../../../examples/lab-fighters/pip/moves/main.toml"),
    ),
    spark::SPARK,
    spark::RELAY,
    spark::PRISM,
    spark::WINCH,
    spark::ORBIT,
    spark::ECLIPSE,
    spark::RALLY,
    spark::SQUALL,
    (
        include_str!("../../../examples/lab-fighters/rivet/fighter.toml"),
        include_str!("../../../examples/lab-fighters/rivet/moves/main.toml"),
    ),
];
const ROSTER: [&str; 23] = [
    "shaggy",
    "morty",
    "irongiant",
    "wonderwoman",
    "harley",
    "superman",
    "lebron",
    "arya",
    "batman",
    "creature",
    "blackadam",
    "bugs",
    "rick",
    "taz",
    "steven",
    "garnet",
    "finn",
    "jake",
    "tomandjerry",
    "velma",
    "marvin",
    "stripe",
    "gizmo",
];

struct Random(u64);

impl Random {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }

    /// Mostly walks at the other fighter (`toward`), so the two keep meeting.
    fn press(&mut self, toward: f32) -> InputState {
        InputState {
            x: [toward, toward, toward, 0., -toward][usize::try_from(self.below(5)).unwrap()],
            y: [0f32, 0., 1., -1.][usize::try_from(self.below(4)).unwrap()],
            attack: self.below(3) == 0,
            special: self.below(3) == 0,
            jump: self.below(5) == 0,
            dodge: self.below(8) == 0,
            item: self.below(9) == 0,
            ..InputState::default()
        }
    }
}

fn play(package_index: usize, foe: &str, seed: u64) {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let mut data = mvs_data::GameData::load(&store, &[foe], "trainingroomsmall").unwrap();
    data.buff_defaults = Some(mvs_data::shared(&store, mvs_data::path::BUFF_DEFAULTS).unwrap());
    let (id, mut definition) = spark::package(
        PACKAGES[package_index],
        match PACKAGES[package_index] {
            spark::PRISM => spark::PRISM_WASM,
            spark::SQUALL => spark::SQUALL_WASM,
            spark::RALLY => spark::RALLY_WASM,
            spark::ECLIPSE => spark::ECLIPSE_WASM,
            spark::ORBIT => spark::ORBIT_WASM,
            spark::WINCH => spark::WINCH_WASM,
            spark::RELAY => spark::RELAY_WASM,
            _ => spark::WASM,
        },
    );
    if definition.needs_contacts() {
        static SOURCES: std::sync::OnceLock<mvs_data::ContactSources> = std::sync::OnceLock::new();
        definition
            .resolve_contacts(&data, SOURCES.get_or_init(|| mvs_data::ContactSources::read(&store).unwrap()))
            .unwrap();
    }
    let players = [id.as_str(), foe]
        .map(|key| MatchPlayer { character: Some(key.into()), ..Default::default() })
        .into_iter()
        .collect();
    let setup = MatchSetup { players, ..Default::default() };
    let mut w = mvs_sim::package::lab_world(data, 7, &setup, &[definition]).unwrap();
    if PACKAGES[package_index] == spark::SPARK {
        let mut trial = w.clone();
        let press = |w: &mut World, input| {
            w.step(&[input, InputState::default()]);
            w.events.clear();
        };
        for _ in 0..90 {
            press(&mut trial, InputState::default());
        }
        for _ in 0..20 {
            spark::tap(&mut trial, press);
            if script::inspect(&trial, trial.players[0]).unwrap().words[17] >= 10_000 {
                break;
            }
        }
        press(&mut trial, spark::special());
        spark::burst(&trial);
    }
    let mut random = Random(0x9E37_79B9 + seed * 7919);
    let mut held = [InputState::default(), InputState::default()];
    let mut saved: Option<World> = None;
    let mut since: Vec<[InputState; 2]> = Vec::new();
    for tick in 0..TICKS {
        let at = |w: &World, i: usize| w.fighter(w.players[i]).body.x;
        let right = at(&w, 0) < at(&w, 1);
        for (i, input) in held.iter_mut().enumerate() {
            if random.below(5) == 0 {
                *input = random.press(if right == (i == 0) { 1. } else { -1. });
            }
        }
        if tick % SAVE_EVERY == 0 {
            if let Some(mut old) = saved.take() {
                for inputs in &since {
                    old.step(inputs);
                }
                assert_eq!(hash_of(&old), hash_of(&w), "{id} against {foe}: rollback to tick {}", tick - SAVE_EVERY);
            }
            saved = Some(w.clone());
            since.clear();
        }
        w.step(&held);
        if matches!(
            PACKAGES[package_index],
            spark::RELAY | spark::PRISM | spark::WINCH | spark::ORBIT | spark::ECLIPSE | spark::RALLY | spark::SQUALL
        ) {
            let r = script::inspect(&w, w.players[0]).unwrap();
            assert!(!r.disabled, "{id} against {foe} tick {tick}: {:?}", r.notice);
        }
        w.events.clear();
        since.push(held);
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn every_package_plays_every_fighter() {
    let _run = ROSTER_RUN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let available = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    let cap = |key| std::env::var(key).ok().and_then(|s| s.parse().ok());
    let threads = workers(available, cap("MVS_MAX_THREADS"), cap("RUST_TEST_THREADS"));
    eprintln!("package roster: {} matches, {threads} workers", PACKAGES.len() * ROSTER.len());
    let next = AtomicUsize::new(0);
    let failed = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let job = next.fetch_add(1, Ordering::Relaxed);
                    let (package, foe) = (job / ROSTER.len(), job % ROSTER.len());
                    if package >= PACKAGES.len() {
                        break;
                    }
                    let seed = u64::try_from(job).unwrap();
                    if std::panic::catch_unwind(|| play(package, ROSTER[foe], seed)).is_err() {
                        failed.lock().unwrap().push(format!("example {package} against {}", ROSTER[foe]));
                    }
                }
            });
        }
    });
    let failed = failed.into_inner().unwrap();
    assert!(failed.is_empty(), "{failed:?}");
}

/// The compiled body states the machine flags the importer requires of every beta fighter.
#[test]
#[ignore = "needs MVS_STORE"]
fn package_layer_is_the_shared_one() {
    let _run = ROSTER_RUN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let mut data = mvs_data::GameData::load(&store, &ROSTER, "trainingroomsmall").unwrap();
    data.buff_defaults = Some(mvs_data::shared(&store, mvs_data::path::BUFF_DEFAULTS).unwrap());
    let (id, definition) = spark::package(PACKAGES[0], spark::WASM);
    let setup = MatchSetup {
        players: vec![MatchPlayer { character: Some(id.clone()), ..Default::default() }],
        ..Default::default()
    };
    let w = mvs_sim::package::lab_world(data, 7, &setup, &[definition]).unwrap();
    let layer = |key: &str| {
        let machines = &w.data.chars[key].fighter.slot_holds.layer;
        let mut rows: Vec<_> =
            machines.iter().map(|(name, m)| (name.clone(), m.reinit, m.skip_first, m.entry.clone())).collect();
        rows.sort();
        rows
    };
    for foe in ROSTER {
        assert_eq!(layer(&id), layer(foe), "{foe}");
    }
}
