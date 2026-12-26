//! Load a local companion projection through the picker, then rewind a scripted ground special.
use super::{Directory, discover, key, preflight};
use crate::prepare::PrepareJob;
use mvs_sim::{
    InputState, World,
    actors::WorldActorState,
    chars::CharState,
    input::NO_INPUT,
    package::{companion_guest, companion_header, companion_source, has_simulation, script::inspect},
    snapshot::SnapshotRing,
    state::hash_of,
};
use mvs_store::Store;
use std::fs;

const ID: &str = "mod.test.companion";

fn folder(store: &Store) -> Directory {
    let dir = Directory::new("companion-catalog");
    let path = dir.0.join("a");
    let source = mvs_data::char_data(store, "tomandjerry").unwrap();
    let (json, samples) = companion_source(&source).unwrap();
    fs::write(path.join("fighter.toml"), companion_header()).unwrap();
    fs::write(path.join("simulation.json"), json).unwrap();
    fs::write(path.join("samples.bin"), samples).unwrap();
    fs::write(path.join("fighter.wasm"), companion_guest()).unwrap();
    dir
}

fn frame(w: &mut World, tick: u32) -> u64 {
    let press = tick == 120;
    let input = InputState { special: press, y: if press { -1. } else { 0. }, ..NO_INPUT };
    w.events.clear();
    w.step(&[input, NO_INPUT]);
    let guest = inspect(w, w.players[0]).expect("bound companion guest");
    assert!(!guest.disabled && guest.strikes == 0 && guest.notice.is_none(), "guest at {tick}: {:?}", guest.notice);
    hash_of(w)
}

#[test]
#[ignore = "requires the developer store"]
fn companion_catalog_and_prepared_rollback() {
    let store = Store::open(mvs_store::dev_store_dir()).unwrap();
    let dir = folder(&store);
    let report = preflight::report(&dir.0);
    assert_eq!(report["ok"], true, "{report}");
    let [row] = report["packages"].as_array().unwrap().as_slice() else { panic!("{report}") };
    assert_eq!(row["id"], ID);
    let mut k = key(discover(&dir), ID, "shaggy");
    k.packages = k.packages.select(&k.setup).unwrap();
    let [entry] = k.packages.0.as_ref() else { panic!("expected the companion alone") };
    assert_eq!(row["revision"], entry.revision());
    assert_eq!(row["track_bytes"], entry.definition.track_bytes());
    let moves = entry.definition.simulation_moves();
    assert!(!moves.is_empty());
    assert_eq!(row["moves"], moves.len());
    let mut direct = k.bind(k.data(&store).unwrap(), &store).unwrap();
    let prepared = PrepareJob::headless(k.clone(), store).run().unwrap();
    assert_eq!(prepared.key.packages.0[0].digest, entry.digest);
    let mut w = prepared.world;
    let f = w.players[0];
    assert!(!w.data.chars.contains_key("tomandjerry"));
    assert!(matches!(&w.fighter(f).cs, CharState::Package(_)));
    let d = w.char_data(f);
    assert_eq!(d.key, ID);
    assert!(has_simulation(d));
    let actors = d.fighter.actors.as_ref().unwrap();
    assert_eq!(actors.len(), 14);
    for role in 0..14 {
        let family = if role < 9 { "shot" } else { "body" };
        let class = format!("@{family}:{role}#{ID}");
        assert!(actors.contains_key(&class), "missing {class}");
    }
    assert_eq!(d.fighter.actor_montages.as_ref().unwrap().len(), 7);
    assert!(inspect(&w, w.players[1]).is_none());
    assert_eq!(hash_of(&w), hash_of(&direct));

    let trap = w.lit(&format!("@body:13#{ID}"));
    let mut seen = false;
    let mut ring = SnapshotRing::new(1, &w);
    for start in (0..210).step_by(30) {
        ring.save(start, &w);
        let mut hashes = Vec::new();
        for tick in start..start + 30 {
            let hash = frame(&mut w, tick);
            assert_eq!(frame(&mut direct, tick), hash, "direct tick {tick}");
            hashes.push(hash);
            for (_, actor) in w.actors.actors.iter().filter(|(_, a)| a.owner == f && !a.dead) {
                assert!(matches!(&actor.state, WorldActorState::ScriptedBody(_)));
                if actor.cls == trap {
                    assert!(tick >= 120, "trap before input");
                    seen = true;
                }
            }
        }
        assert!(ring.load(start, &mut w));
        for (tick, hash) in (start..).zip(hashes) {
            assert_eq!(frame(&mut w, tick), hash, "rewind tick {tick}");
        }
    }
    let words = inspect(&w, f).unwrap().words;
    assert!(words[0] > 0, "guest did not run control");
    assert!(seen, "ground down special did not spawn a local trap");
    assert!(words[1] > 0, "guest did not handle any actor decisions");
}
