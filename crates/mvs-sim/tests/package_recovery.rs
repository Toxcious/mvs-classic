//! A movement exit and a branch can overlap. A valid attack press wins.
#![cfg(feature = "custom-fighters")]

use mvs_sim::{
    InputState, MatchSetup, World,
    package::{Definition, Profile},
    setup::MatchPlayer,
};

const ID: &str = "mod.test.recovery";
const MOVES: &str = r#"
[[moves]]
name = "Start"
air = false
button = "attack"
direction = "neutral"
slot = "FullBody"
frames = 30
windows = { exit = [10, 21] }
movement = [{ window = "exit", kind = "recover" }]
cancels = [{ window = "exit", target = "Finish", direction = "back", immediate = true, turn = true }]

[[moves]]
name = "Finish"
air = false
button = "attack"
direction = "forward"
branch_only = true
slot = "FullBody"
frames = 20
windows = { strike = [5, 9] }
hits = [{ window = "strike", spheres = [[75, 5, 42]], damage = 4, base = 450, scaling = 80, launch = [1, 1], pause = 2 }]
"#;

fn start(source: &str) -> World {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &[], "trainingroomsmall").unwrap();
    let p = MatchPlayer { character: Some(ID.into()), ..Default::default() };
    let setup = MatchSetup { players: vec![p.clone(), p], ..Default::default() };
    let def = Definition::new(ID, Profile::default()).unwrap().with_moves(source).unwrap();
    let mut w = mvs_sim::package::lab_world(data, 7, &setup, &[def]).unwrap();
    for _ in 0..90 {
        w.step(&[InputState::default(); 2]);
    }
    let id = w.players[0];
    w.fighter_mut(id).body.facing_dir = 1.;
    w.step(&[InputState { attack: true, ..Default::default() }, InputState::default()]);
    assert_eq!(playing(&w), Some("@mod.test.recovery.Start"));
    w
}

fn playing(w: &World) -> Option<&str> {
    w.fighter(w.players[0]).montages.montage.as_ref().map(|m| w.names.str(m.montage.name))
}

#[test]
#[ignore = "needs MVS_STORE"]
fn movement_stops_the_attack_only_inside_the_exit_window() {
    let start = start(MOVES);
    for tick in [5, 15, 25] {
        let mut w = start.clone();
        for _ in 1..tick {
            w.step(&[InputState::default(); 2]);
        }
        let mut replay = w.clone();
        let inputs = [InputState { x: 1., ..Default::default() }, InputState::default()];
        w.step(&inputs);
        replay.step(&inputs);
        assert_eq!(mvs_sim::state::hash_of(&w), mvs_sim::state::hash_of(&replay));
        assert_eq!(playing(&w), (tick != 15).then_some("@mod.test.recovery.Start"), "tick {tick}");
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn back_press_can_turn_a_branch_only_finisher_before_the_movement_exit() {
    for (setting, facing) in [("", 1.), (", turn = false", 1.), (", turn = true", -1.)] {
        let mut w = start(&MOVES.replace(", turn = true", setting));
        for _ in 1..15 {
            w.step(&[InputState::default(); 2]);
        }
        w.step(&[InputState { x: -1., attack: true, ..Default::default() }, InputState::default()]);
        assert_eq!(playing(&w), Some("@mod.test.recovery.Finish"));
        assert_eq!(w.fighter(w.players[0]).body.facing_dir, facing, "{setting}");
    }
}

// A held-use override replaces neutral for a non-consumable item.
const ITEM: &str = r#"
[[moves]]
name="Start"
air=false
button="attack"
direction="neutral"
slot="FullBody"
frames=14
windows={}
[[moves.actors]]
at=3
model="Disc"
frames=300
offset=[0,0]
radius=32
motion={kind="item",speed_percent=105,gravity=100,bounce=150}
hit={damage=4,base=500,scaling=10,launch=[1,1],pause=2}

[[moves]]
name="Toss"
air=false
button="attack"
direction="forward"
branch_only=true
slot="FullBody"
frames=16
windows={}
throw=4
held_throw=[700,700]
"#;

#[test]
#[ignore = "needs MVS_STORE"]
fn held_item_uses_the_throw_override_and_replays() {
    let mut w = start(ITEM);
    let id = w.players[0];
    for _ in 0..18 {
        w.step(&[InputState::default(); 2]);
    }
    let item = w.fighter(id).items.held_item.expect("equipped");
    let mut replay = w.clone();
    for tick in 0..10 {
        let inputs = [InputState { attack: tick == 0, ..Default::default() }, InputState::default()];
        w.step(&inputs);
        replay.step(&inputs);
        assert_eq!(mvs_sim::state::hash_of(&w), mvs_sim::state::hash_of(&replay));
        assert_eq!(playing(&w), Some("@mod.test.recovery.Toss"));
    }
    assert!(w.fighter(id).items.held_item.is_none());
    let shot = w.actors.items.get(item).unwrap();
    assert!(shot.thrown && shot.vx > 0. && shot.vy > 0.);
}

#[test]
fn rejects_broken_item_bindings() {
    for (from, to, reason) in [
        ("speed_percent=105", "speed_percent=0", "speed_percent"),
        ("model=\"Disc\"", "model=\"../unsafe\"", "model"),
        ("branch_only=true", "branch_only=false", "held_throw"),
        ("[700,700]", "[1001,700]", "held_throw"),
        ("offset=[0,0]", "offset=[40,0]", "motion.item"),
    ] {
        let err = Definition::new(ID, Profile::default()).unwrap().with_moves(&ITEM.replace(from, to)).unwrap_err();
        assert!(err.contains(reason), "{err}");
    }
}
