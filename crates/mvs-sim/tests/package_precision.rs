//! Exercise sub-frame marks, mirrored aim and all four Reed inputs with rollback.
#![cfg(feature = "custom-fighters")]
use mvs_sim::{
    InputState, MatchSetup, World,
    package::{Definition, debug},
    setup::MatchPlayer,
    state::hash_of,
};
const ID: &str = "mod.example.reed";
const REED: &str = include_str!("../../../examples/lab-fighters/reed/moves/main.toml");
fn def(script: &str) -> Result<Definition, String> {
    Definition::new(ID, Default::default())?.with_moves(script)
}
fn world(script: &str, n: usize) -> World {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &[], "trainingroomsmall").unwrap();
    let p = MatchPlayer { character: Some(ID.into()), ..Default::default() };
    let setup = MatchSetup { players: vec![p; n], ..Default::default() };
    let mut w = mvs_sim::package::lab_world(data, 7, &setup, &[def(script).unwrap()]).unwrap();
    for _ in 0..90 {
        w.step(&vec![InputState::default(); n]);
    }
    w
}
#[test]
fn bad_marks_and_values() {
    for (old, new) in [
        ("83.125ms", "900ms"),
        ("83.125ms", "-1ms"),
        ("83.125ms", "9.00001ms"),
        ("1250.5", "NaN"),
        ("4.25", "65536.01"),
        ("[-30, 55]", "[55, -30]"),
        ("[6, 11]", r#"["15ms", "15ms"]"#),
        ("[6, 11]", r#"["0ms", 4]"#),
    ] {
        assert!(def(&REED.replace(old, new)).is_err(), "{new}");
    }
}
#[test]
#[ignore = "needs MVS_STORE"]
fn fractional_marks() {
    let script = REED.replace("[6, 11]", r#"["98.125ms", "180.25ms"]"#).replace("at = 4,", r#"at = "67.125ms","#);
    let w = world(&script, 1);
    let moves = &w.data.chars[ID].fighter.montages;
    let find = |key: &str, cls: &str| moves[&format!("@{ID}.{key}")].notifies.iter().find(|n| n.cls == cls).unwrap();
    let hit = find("Slide", "AnimNotify_Hitframe_C");
    assert_eq!(hit.t, f64::from(0.098125f32));
    assert_eq!(hit.t + hit.dur, f64::from(0.18025f32));
    assert_eq!(moves[&format!("@{ID}.Hammer")].sections[1].t, f64::from(0.067125f32));
    assert_eq!(find("Needle", "@package.spawn").t, f64::from(0.083125f32));
}
#[test]
#[ignore = "needs MVS_STORE"]
fn recipes() {
    for n in 1..=2 {
        for name in ["Slide", "Rise", "Hammer", "Needle", "Live"] {
            let live = REED.replace("neutral = 0", "neutral = 0, live = true");
            let mut w = world(if name == "Live" { &live } else { REED }, n);
            let mut seen = false;
            let mut angles = Vec::new();
            for tick in 0..80 {
                let mut inputs = vec![InputState::default(); n];
                for (i, input) in inputs.iter_mut().enumerate() {
                    let face = w.fighter(w.players[i]).body.facing_dir;
                    match name {
                        "Slide" => {
                            input.attack = tick == 0;
                            input.x = face;
                        }
                        "Rise" => {
                            input.jump = tick == 0;
                            input.special = tick == 10;
                            input.y = 1.;
                        }
                        "Hammer" => input.attack = tick < 44,
                        _ => {
                            input.special = tick == 0;
                            input.y = if tick < 2 {
                                0.
                            } else if tick < 12 {
                                1.
                            } else {
                                -1.
                            };
                        }
                    }
                }
                let mut replay = w.clone();
                let f = w.players[0];
                let events = debug::step(&mut w, &inputs, f);
                replay.step(&inputs);
                assert_eq!(hash_of(&w), hash_of(&replay), "{name} {tick}");
                for event in events {
                    if let debug::Event::Aim { degrees } = event {
                        angles.push(degrees);
                    }
                }
                let expected = if name == "Live" { "Needle" } else { name };
                if w.players.iter().all(|&id| {
                    w.fighter(id)
                        .montages
                        .montage
                        .as_ref()
                        .is_some_and(|s| w.names.str(s.montage.name).ends_with(expected))
                }) {
                    seen = true;
                }
                if tick == 6 && matches!(name, "Needle" | "Live") {
                    assert_eq!(w.actors.projectiles.iter().count(), n);
                    for (_, p) in w.actors.projectiles.iter() {
                        assert!(p.vy > 0. && p.vx * p.facing > 0.);
                    }
                }
            }
            assert!(seen, "{name} in {n}");
            if name == "Needle" {
                assert_eq!(angles, vec![55.]);
            }
            if name == "Live" {
                assert!(angles.contains(&55.) && angles.contains(&-30.), "{angles:?}");
            }
        }
    }
}
