//! Contact through the normal player input and simulation path.
#![cfg(feature = "custom-fighters")]
use mvs_sim::{
    InputState, MatchSetup, World, fighter,
    package::{Definition, Profile},
    setup::MatchPlayer,
};
const SOURCE: &str = include_str!("../../../examples/lab-fighters/cairn.toml");
const ID: &str = "mod.example.cairn";
fn idle() -> [InputState; 2] {
    [InputState::default(); 2]
}

fn build(native: bool, script: &str) -> World {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, if native { &["shaggy"] } else { &[] }, "trainingroomsmall").unwrap();
    let p = MatchPlayer { character: Some(ID.into()), ..Default::default() };
    let mut other = p.clone();
    if native {
        other.character = Some("shaggy".into());
    }
    let setup = MatchSetup { players: vec![p, other], ..Default::default() };
    let def = Definition::new(ID, Profile { speed: 500., ..Default::default() })
        .unwrap()
        .with_guards(vec![mvs_sim::package::Guard::Equipped { name: "armed".into(), tag: "Payload".into() }])
        .unwrap()
        .with_moves(script)
        .unwrap();
    let mut w = mvs_sim::package::lab_world(data, 7, &setup, &[def]).unwrap();
    for _ in 0..90 {
        w.step(&idle());
    }
    place(&mut w, 105.);
    w
}

fn place(w: &mut World, dist: f32) {
    let [a, b] = [w.players[0], w.players[1]];
    for (id, x, dir) in [(a, 0., 1.), (b, dist, -1.)] {
        let body = &mut w.fighter_mut(id).body;
        body.x = x;
        body.prev_x = x;
        body.facing_dir = dir;
    }
}

fn press(w: &mut World, a: bool, b: bool) {
    let mut inputs = idle();
    inputs[0].attack = a;
    inputs[1].attack = b;
    w.step(&inputs);
}

fn active(w: &World, n: usize) -> bool {
    !w.fighter(w.players[n]).montages.active_hits.is_empty()
}

fn damage(w: &World) -> [f32; 2] {
    [0, 1].map(|i| w.fighter(w.players[i]).stats.damage)
}

fn play(w: &World, n: usize) -> Option<(&str, u32)> {
    w.fighter(w.players[n]).montages.montage.as_ref().map(|m| (w.names.str(m.montage.name), m.montage.uid))
}

#[test]
#[ignore = "needs MVS_STORE"]
fn contact_clock_and_rollback() {
    let mut w = build(false, SOURCE);
    let [a, b] = [w.players[0], w.players[1]];
    for tick in 0..5 {
        press(&mut w, tick == 0, false);
        assert_eq!(play(&w, 0), Some(("@mod.example.cairn.Palm", 1)));
        assert_eq!(active(&w, 0), tick == 4);
        assert_eq!(damage(&w), [0., if tick == 4 { 7. } else { 0. }]);
    }
    let mut replay = w.clone();
    for tick in 5..34 {
        for id in [a, b] {
            assert_eq!(w.fighter(id).hit.hitpause, f32::from((9_i16 - tick).max(0)));
        }
        w.step(&idle());
        replay.step(&idle());
        assert_eq!(mvs_sim::state::hash_of(&w), mvs_sim::state::hash_of(&replay));
        assert_eq!(active(&w, 0), tick < 12, "tick {tick}");
        assert_eq!(damage(&w), [0., 7.], "a single window cannot rehit");
    }
    assert!(play(&w, 0).is_none());
}

#[test]
#[ignore = "needs MVS_STORE"]
fn air_and_landing() {
    let base = build(false, SOURCE);
    for height in [230., 12.] {
        let mut w = base.clone();
        let a = w.players[0];
        for id in [a, w.players[1]] {
            fighter::set_grounded(&mut w, id, false);
            w.fighter_mut(id).body.y += height;
        }
        for tick in 0..14 {
            press(&mut w, tick == 0, false);
            assert_eq!(play(&w, 0), Some(("@mod.example.cairn.PalmAir", 1)));
            assert_eq!(active(&w, 0), (5..13).contains(&tick));
            assert_eq!(damage(&w), [0., if tick >= 5 { 8. } else { 0. }]);
            if tick <= 5 {
                assert_eq!(fighter::grounded(&w, a), height == 12. && tick >= 4);
            }
        }
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn remote_targets_teams_and_invulnerability() {
    let base = build(false, SOURCE);
    let [a, b] = [base.players[0], base.players[1]];
    for case in ["team", "invulnerable", "miss"] {
        let mut w = base.clone();
        match case {
            "team" => w.fighter_mut(b).team.team = w.fighter(a).team.team,
            "invulnerable" => fighter::control::enable_invulnerability(&mut w, b, true, false),
            _ => place(&mut w, 400.),
        }
        for tick in 0..14 {
            press(&mut w, tick == 0, false);
            assert_eq!(active(&w, 0), (4..8).contains(&tick));
            assert_eq!(damage(&w), [0., 0.], "{case}");
        }
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn native_dodge_avoids_the_same_strike() {
    let base = build(true, SOURCE);
    for dodge in [false, true] {
        let mut w = base.clone();
        for tick in 0..16 {
            let mut input = idle();
            input[0].attack = tick == 0;
            input[1].dodge = dodge && tick == 2;
            w.step(&input);
            if tick == 4 {
                assert!(active(&w, 0));
                assert_eq!(fighter::invulnerable(&w, w.players[1]), dodge);
            }
        }
        assert_eq!(damage(&w), [0., if dodge { 0. } else { 7. }]);
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn interruption_and_trade() {
    let base = build(false, SOURCE);
    let mut w = base.clone();
    for tick in 0..16 {
        press(&mut w, tick == 0, tick == 2);
        if tick == 2 {
            assert!(play(&w, 1).is_some());
        }
        if tick >= 4 {
            assert!(!active(&w, 1));
            assert_eq!(damage(&w), [0., 7.]);
        }
    }
    // Both hitframes are already open when the two fighters come into range.
    // Activating them in range would let the first mesh update interrupt the second.
    for (mut w, expected) in
        [(base, [7., 0.]), (build(false, &SOURCE.replace("damage = 7", "damage = 7, ignore_hitstun = true")), [7., 7.])]
    {
        place(&mut w, 400.);
        for tick in 0..5 {
            press(&mut w, tick == 0, tick == 0);
        }
        assert!(active(&w, 0) && active(&w, 1));
        place(&mut w, 105.);
        w.step(&idle());
        // HitBoxHandler checks the attacker's hitstun again before the
        // second pending contact. Only IgnoreHitStun lets it through.
        assert_eq!(damage(&w), expected);
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn ring_out_from_launch() {
    let mut w = build(false, SOURCE);
    let b = w.players[1];
    w.fighter_mut(b).stats.damage = 900.;
    for tick in 0..120 {
        press(&mut w, tick == 0, false);
        if tick == 4 {
            assert_eq!(damage(&w), [0., 907.]);
        }
        if w.fighter(b).life.dead != 0. {
            assert!(tick > 4);
            return;
        }
    }
    panic!("launch did not cross the blast boundary");
}

#[test]
#[ignore = "needs MVS_STORE"]
fn mirror_cancels() {
    let mut w = build(false, SOURCE);
    place(&mut w, 400.);
    for tick in 0..29 {
        let attack = tick == 0 || tick == 15;
        press(&mut w, attack, attack);
        for n in 0..2 {
            assert_eq!(play(&w, n), Some(("@mod.example.cairn.Palm", if tick < 21 { 1 } else { 2 })));
            assert_eq!(active(&w, n), (4..8).contains(&tick) || tick >= 26, "tick {tick}");
        }
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn guarded_input_is_per_fighter() {
    let mut w = build(false, &SOURCE.replace("frames = 26", "frames = 26\nguards = [\"armed\"]"));
    place(&mut w, 400.);
    let tag = w.names.get("payload").unwrap();
    let b = w.players[1];
    fighter::equip_add(&mut w, b, tag);
    press(&mut w, true, true);
    assert!(play(&w, 0).is_none());
    assert!(play(&w, 1).is_some());
}

#[test]
#[ignore = "needs MVS_STORE"]
fn a_new_strike_can_rehit() {
    let source = r#"
[[moves]]
name="Double"
button="attack"
direction="neutral"
slot="FullBody"
air=false
frames=22
windows={ first=[2,5], second=[9,12] }
hits=[
  {window="first", spheres=[[75,5,42],[70,4,36]], damage=2, base=0, scaling=0, launch=[1,1], pause=0},
  {window="second", spheres=[[75,5,42]], damage=4, base=450, scaling=80, launch=[1,1], pause=2}
]
"#;
    let mut w = build(false, source);
    for tick in 0..16 {
        press(&mut w, tick == 0, false);
        let expected = match tick {
            0..=1 => 0.,
            2..=8 => 2.,
            _ => 6.,
        };
        assert_eq!(damage(&w), [0., expected], "tick {tick}");
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn mirror_guards_on_the_cancel_window() {
    let mut w = build(false, &SOURCE.replace("target = \"Palm\"", "target = \"Palm\", guards = [\"armed\"]"));
    place(&mut w, 400.);
    let tag = w.names.get("payload").unwrap();
    let b = w.players[1];
    fighter::equip_add(&mut w, b, tag);
    for tick in 0..22 {
        let attack = tick == 0 || tick == 15;
        press(&mut w, attack, attack);
    }
    assert_eq!(play(&w, 0).unwrap().1, 1);
    assert_eq!(play(&w, 1).unwrap().1, 2);
}
