//! Held movement uses the same charge fraction as damage, including after rollback.
#![cfg(feature = "custom-fighters")]
use mvs_sim::{
    InputState, MatchSetup,
    package::{self, Definition},
    setup::MatchPlayer,
    state::hash_of,
};

const ID: &str = "mod.test.charge";
const MOVE: &str = r#"
[[moves]]
name="Lunge"
air=false
button="attack"
direction="neutral"
slot="FullBody"
frames=22
windows={ dash=[14,20] }
movement=[{ kind="move",window="dash",distance=[60,0],finish="keep" }]
sections=[{ name="intro",at=0 }, { name="loop",at=2,repeat=true }, { name="end",at=12 }]
hold={ section="loop", release="end", ticks=20, damage=1, knockback=1 }
"#;

fn definition(extra: &str) -> Result<Definition, String> {
    Definition::new(ID, Default::default())?.with_moves(&MOVE.replace("knockback=1", &format!("knockback=1{extra}")))
}

#[test]
fn movement_scale_bounds() {
    for value in ["0.9", "1000001"] {
        let why = definition(&format!(", movement={value}")).unwrap_err();
        assert!(why.contains("hold.movement"), "{why}");
    }
    definition(", movement=1").unwrap();
    definition(", movement=\"1.85\"").unwrap();
}

#[test]
#[ignore = "needs MVS_STORE"]
fn charged_lunge_uses_release_fraction() {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let player = MatchPlayer { character: Some(ID.into()), ..Default::default() };
    let setup = MatchSetup { players: vec![player.clone(), player], ..Default::default() };
    for (extra, ticks, full) in [("", 40, 1.), (", movement=3", 12, 3.), (", movement=3", 40, 3.)] {
        let data = mvs_data::GameData::load(&store, &[], "trainingroomsmall").unwrap();
        let mut w = package::lab_world(data, 7, &setup, &[definition(extra).unwrap()]).unwrap();
        for _ in 0..90 {
            w.step(&[InputState::default(); 2]);
        }
        for _ in 0..ticks {
            w.step(&[InputState { attack: true, ..Default::default() }, InputState::default()]);
        }
        let mut replay = w.clone();
        let mut speed = None;
        for _ in 0..8 {
            w.step(&[InputState::default(); 2]);
            replay.step(&[InputState::default(); 2]);
            assert_eq!(hash_of(&w), hash_of(&replay));
            let fighter = w.fighter(w.players[0]);
            if let Some(cmd) = fighter.moves.move_cmds.first() {
                let fraction = fighter.charge.charge_pct;
                assert!((fraction - if ticks == 12 { 0.5 } else { 1. }).abs() < 0.055);
                // Sixty units in six ticks gives 600 units per second before charging.
                let expected = 600. * (1. + (full - 1.) * fraction);
                speed = Some((cmd.bx.abs(), expected));
                break;
            }
        }
        let (actual, expected) = speed.expect("release starts a movement command");
        assert!((actual - expected).abs() < 0.1, "{ticks} ticks: {actual} expected {expected}");
    }
}
