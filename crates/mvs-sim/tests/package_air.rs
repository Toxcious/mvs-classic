//! Free and repeated air starts use the same snapshotted counters.
#![cfg(feature = "custom-fighters")]
use mvs_sim::{InputState, MatchSetup, World, package::Definition, setup::MatchPlayer, state::hash_of};
const ID: &str = "mod.test.aerial";
const SCRIPT: &str = r#"
[[moves]]
name="Air"
button="special"
direction="neutral"
slot="FullBody"
air=true
frames=6
windows={ glide=[0,6] }
movement=[{kind="gravity",window="glide",scale=0}]
"#;
fn world(script: &str) -> World {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &[], "trainingroomsmall").unwrap();
    let p = MatchPlayer { character: Some(ID.into()), ..Default::default() };
    let setup = MatchSetup { players: vec![p.clone(), p], ..Default::default() };
    let def = Definition::new(ID, Default::default()).unwrap().with_moves(script).unwrap();
    let mut w = mvs_sim::package::lab_world(data, 7, &setup, &[def]).unwrap();
    for i in 0..100 {
        w.step(&[InputState { jump: i == 90, ..Default::default() }; 2]);
    }
    for f in w.players.clone() {
        let body = &mut w.fighter_mut(f).body;
        body.y += 650.;
        body.prev_y = body.y;
        body.vy = 0.;
    }
    assert!(mvs_sim::fighter::in_air(&w, w.players[0]));
    w
}
fn press(w: &mut World) {
    for i in 0..9 {
        let mut copy = w.clone();
        let input = [InputState { special: i == 0, ..Default::default() }; 2];
        w.step(&input);
        copy.step(&input);
        assert_eq!(hash_of(w), hash_of(&copy));
    }
}
#[test]
#[ignore = "needs MVS_STORE"]
fn repeated_special() {
    for (header, expected) in [("", 2), ("air_specials=1", 1), ("air_specials=5", 3), ("air_specials=\"unlimited\"", 3)]
    {
        let mut w = world(&format!("{header}\n{SCRIPT}"));
        let f = w.players[0];
        let count = w.fighter(f).decay.attack_count;
        for _ in 0..3 {
            press(&mut w);
        }
        assert_eq!(w.fighter(f).decay.attack_count - count, expected, "{header}");
        assert_eq!(w.fighter(f).air.air_specials, if header.contains("unlimited") { 0 } else { expected });
        for _ in 0..160 {
            w.step(&[InputState::default(); 2]);
        }
        assert_eq!(w.fighter(f).air.air_specials, 0);
    }
}
#[test]
#[ignore = "needs MVS_STORE"]
fn optional_cost_and_cooldown() {
    for (policy, expected, spent) in [("spend_use=false", 2, 0), ("refund_use=true", 2, 0), ("air_cooldown=60", 1, 1)] {
        let mut w = world(&format!("{SCRIPT}\n{policy}"));
        let f = w.players[0];
        let count = w.fighter(f).decay.attack_count;
        press(&mut w);
        press(&mut w);
        assert_eq!(w.fighter(f).decay.attack_count - count, expected, "{policy}");
        assert_eq!(w.fighter(f).air.air_specials, spent);
    }
}
