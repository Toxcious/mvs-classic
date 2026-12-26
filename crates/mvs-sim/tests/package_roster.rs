//! Every example package against every beta fighter: two minutes of random presses each, with a rollback every three
//! seconds. Native code reads tables a package's compiled body has to fill, and only a match with the fighter that
//! reads one shows a gap.
#![cfg(feature = "custom-fighters")]
use mvs_sim::{
    InputState, MatchSetup, World,
    package::{Definition, Guard, Profile},
    setup::MatchPlayer,
    state::hash_of,
};
use std::sync::atomic::{AtomicUsize, Ordering};

const TICKS: u32 = 7200;
const SAVE_EVERY: u32 = 180;
const THREADS: usize = 6;
const PACKAGES: [(&str, &str); 7] = [
    (
        include_str!("../../../examples/lab-fighters/cairn.json"),
        include_str!("../../../examples/lab-fighters/cairn.toml"),
    ),
    (
        include_str!("../../../examples/lab-fighters/kite.json"),
        include_str!("../../../examples/lab-fighters/kite.toml"),
    ),
    (
        include_str!("../../../examples/lab-fighters/flint.json"),
        include_str!("../../../examples/lab-fighters/flint.toml"),
    ),
    (
        include_str!("../../../examples/lab-fighters/brook.json"),
        include_str!("../../../examples/lab-fighters/brook.toml"),
    ),
    (
        include_str!("../../../examples/lab-fighters/reed.json"),
        include_str!("../../../examples/lab-fighters/reed.toml"),
    ),
    (
        include_str!("../../../examples/lab-fighters/stress.json"),
        include_str!("../../../examples/lab-fighters/stress.toml"),
    ),
    (include_str!("../../../examples/lab-fighters/pip.json"), include_str!("../../../examples/lab-fighters/pip.toml")),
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

/// The manifest's id and its definition. The app's resolver owns the manifest's other fields.
fn package((manifest, script): (&str, &str)) -> (String, Definition) {
    let mut m: serde_json::Value = serde_json::from_str(manifest).unwrap();
    let fields = m.as_object_mut().unwrap();
    let id = fields["id"].as_str().unwrap().to_owned();
    let state = fields.remove("state").map_or_else(Vec::new, |g| serde_json::from_value(g).unwrap());
    let guards: Vec<Guard> = fields.remove("guards").map_or_else(Vec::new, |g| serde_json::from_value(g).unwrap());
    for key in ["format", "id", "version", "name", "moves", "requires"] {
        fields.remove(key);
    }
    let profile: Profile = serde_json::from_value(m).unwrap();
    let definition =
        Definition::new(&id, profile).unwrap().with_state(state, guards).unwrap().with_moves(script).unwrap();
    (id, definition)
}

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
    let (id, mut definition) = package(PACKAGES[package_index]);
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
        w.events.clear();
        since.push(held);
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn every_package_plays_every_fighter() {
    let next = AtomicUsize::new(0);
    let failed = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..THREADS {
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
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let mut data = mvs_data::GameData::load(&store, &ROSTER, "trainingroomsmall").unwrap();
    data.buff_defaults = Some(mvs_data::shared(&store, mvs_data::path::BUFF_DEFAULTS).unwrap());
    let (id, definition) = package(PACKAGES[0]);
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
