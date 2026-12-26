//! Contact through the normal player input and simulation path.
#![cfg(feature = "custom-fighters")]
use mvs_sim::{
    InputState, MatchSetup, World, fighter,
    package::{Definition, Profile},
    setup::MatchPlayer,
};
const SOURCE: &str = include_str!("../../../examples/lab-fighters/cairn/moves/main.toml");
const ID: &str = "mod.example.cairn";
fn idle() -> [InputState; 2] {
    [InputState::default(); 2]
}

fn build(native: bool, script: &str) -> World {
    setup_match(native, script, 2)
}

fn setup_match(native: bool, script: &str, count: usize) -> World {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, if native { &["shaggy"] } else { &[] }, "trainingroomsmall").unwrap();
    let p = MatchPlayer { character: Some(ID.into()), ..Default::default() };
    let mut other = p.clone();
    if native {
        other.character = Some("shaggy".into());
    }
    let mut players = vec![p; count];
    players[1] = other;
    let setup = MatchSetup { players, friendly_fire: count > 2, ..Default::default() };
    let def = Definition::new(ID, Profile { speed: 500., ..Default::default() })
        .unwrap()
        .with_guards(vec![mvs_sim::package::Guard::Equipped { name: "armed".into(), tag: "Payload".into() }])
        .unwrap()
        .with_moves(script)
        .unwrap();
    let mut w = mvs_sim::package::lab_world(data, 7, &setup, &[def]).unwrap();
    let inputs = vec![InputState::default(); count];
    for _ in 0..90 {
        w.step(&inputs);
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
fn asymmetric_pause_interrupts_and_replays_both_release_orders() {
    for (attacker, victim) in [(4_i16, 8_i16), (8, 4), (0, 4), (4, 0)] {
        let source = SOURCE.replacen("pause = 4", &format!("pause = {victim}, attacker_pause = {attacker}"), 1);
        let mut w = build(false, &source);
        for tick in 0..5 {
            press(&mut w, tick == 0, tick == 2);
            if tick == 2 {
                assert!(play(&w, 1).is_some());
            }
        }
        let mut restored = w.clone();
        for elapsed in 0..16 {
            for (id, ticks) in [(w.players[0], attacker), (w.players[1], victim)] {
                assert_eq!(w.fighter(id).hit.hitpause, f32::from((ticks - elapsed).max(0)));
            }
            assert_eq!(damage(&w), [0., 7.]);
            assert!(!active(&w, 1), "the interrupted strike cannot recover after thawing");
            w.step(&idle());
            restored.step(&idle());
            assert_eq!(mvs_sim::state::hash_of(&w), mvs_sim::state::hash_of(&restored));
        }
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn asymmetric_pause_buffers_a_followup_on_the_attackers_clock() {
    for (attacker, victim) in [(4, 8), (8, 4)] {
        let source = SOURCE
            .replacen("pause = 4", &format!("pause = {victim}, attacker_pause = {attacker}"), 1)
            .replace("link = [12, 21]", "link = [2, 10]");
        let mut w = build(false, &source);
        for tick in 0..=10 + attacker {
            if tick == 6 {
                assert!(w.fighter(w.players[0]).hit.hitpause > 0.);
            }
            press(&mut w, tick == 0 || tick == 6, false);
            let uid = if tick < 10 + attacker { 1 } else { 2 };
            assert_eq!(play(&w, 0), Some(("@mod.example.cairn.Palm", uid)), "tick {tick}");
        }
    }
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
    for (gate, total) in [(true, 6.), (false, 2.)] {
        let gated = source.replace("window=\"second\"", &format!("window=\"second\", on_hit={gate}"));
        let mut w = build(false, &gated);
        for tick in 0..16 {
            press(&mut w, tick == 0, false);
        }
        assert_eq!(damage(&w), [0., total]);
    }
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

#[test]
#[ignore = "needs MVS_STORE"]
fn piston_reaches_only_with_the_baked_bone() {
    let source = include_str!("../../../examples/lab-fighters/rivet/moves/main.toml");
    let still = source.lines().filter(|l| !l.starts_with("track =")).collect::<Vec<_>>().join("\n");
    for (script, hit) in [(source, true), (still.as_str(), false)] {
        let mut w = build(false, script);
        place(&mut w, 175.);
        let b = w.players[1];
        let before = w.clone();
        let run = |w: &mut World| {
            for i in 0..24 {
                press(w, i == 0, false);
                w.events.clear();
            }
            assert_eq!(w.fighter(b).stats.damage > 0., hit);
            mvs_sim::state::hash_of(w)
        };
        let expected = run(&mut w);
        w.clone_from(&before);
        assert_eq!(run(&mut w), expected);
    }
}

#[test]
fn malformed_bone_track_is_rejected() {
    let source = include_str!("../../../examples/lab-fighters/rivet/moves/main.toml");
    let err = Definition::new(ID, Default::default())
        .unwrap()
        .with_moves(&source.replace("[41, 6], [36, 6]", "[41, 6]"))
        .unwrap_err();
    assert!(err.contains("24 samples"), "{err}");
}

fn palm_tracks(hurt: &str, scales: &str) -> String {
    SOURCE.replacen("frames = 26", &format!("frames = 26\n{hurt}"), 1).replacen(
        "spheres = [[75, 5, 42]]",
        &format!("spheres = [[75, 5, 42]]{scales}"),
        1,
    )
}

#[test]
fn rejects_malformed_collision_tracks() {
    for (hurt, scale, why) in [
        (String::new(), ", sphere_tracks = []".to_owned(), "per sphere"),
        (String::new(), ", sphere_tracks = [[[0,0]]]".to_owned(), "per sphere"),
        (String::new(), format!(", track = [{}], sphere_tracks = []", "[0,0],".repeat(26)), "cannot combine"),
        (String::new(), ", reaction = 7".to_owned(), "reaction"),
        (String::new(), ", stun_mult = -1".to_owned(), "HitStunMult"),
        (String::new(), ", kbi_mult = 65536".to_owned(), "KBI_Multiplier"),
        (String::new(), ", vacuum = {offset=[0,0],duration_ms=0,strength=1}".to_owned(), "duration_ms"),
        (String::new(), ", vacuum = {offset=[0,0],duration_ms=1,strength=2}".to_owned(), "strength"),
        ("hurt_track = [[0,0,20,30]]".to_owned(), String::new(), "26 samples"),
        (format!("hurt_track = [{}]", "[0,0,15,14],".repeat(26)), String::new(), "half height"),
        (String::new(), ", scale_track = [100]".to_owned(), "26 percentages"),
        (String::new(), format!(", scale_track = [{}]", "0,".repeat(26)), "1..=1000"),
        (String::new(), format!(", scale_track = [{}]", "1001,".repeat(26)), "1..=1000"),
    ] {
        let err = Definition::new(ID, Default::default()).unwrap().with_moves(&palm_tracks(&hurt, &scale)).unwrap_err();
        assert!(err.contains(why), "{err}");
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn growing_strike_has_one_contact_window() {
    let source = palm_tracks("", &format!(", scale_track = [{}{}]", "100,".repeat(6), "300,".repeat(20)));
    for (script, grows) in [(SOURCE, false), (source.as_str(), true)] {
        let mut w = build(false, script);
        place(&mut w, 205.);
        for tick in 0..5 {
            press(&mut w, tick == 0, false);
        }
        assert_eq!(damage(&w), [0., 0.]);
        let mut replay = w.clone();
        for _ in 5..18 {
            press(&mut w, false, false);
            press(&mut replay, false, false);
            assert_eq!(mvs_sim::state::hash_of(&w), mvs_sim::state::hash_of(&replay));
        }
        assert_eq!(damage(&w), [0., if grows { 7. } else { 0. }]);
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn moving_hurt_capsule_faces_the_other_player_then_reverts() {
    let source = palm_tracks(&format!("hurt_track = [{}{}]", "[0,0,40,90],".repeat(2), "[80,0,20,50],".repeat(24)), "");
    let mut w = build(false, &source);
    place(&mut w, 205.);
    // Give the defender two frames to lean toward the earlier strike.
    // Test both facings separately so hitstun cannot turn this into a trade.
    for left_first in [true, false] {
        let mut duel = w.clone();
        for tick in 0..6 {
            press(&mut duel, tick == if left_first { 0 } else { 1 }, tick == if left_first { 1 } else { 0 });
        }
        assert_eq!(damage(&duel), if left_first { [0., 7.] } else { [7., 0.] });
    }
    place(&mut w, 400.);
    let a = w.players[0];
    for tick in 0..10 {
        press(&mut w, tick == 0, false);
    }
    let pose = fighter::anim::sampled_boxes(&w, a).unwrap();
    assert_eq!(&pose[2..9], &[80., -30., 0., 80., 30., 0., 0.5]);
    w.fighter_mut(a).body.size_scale = 2.;
    let pose = fighter::anim::sampled_boxes(&w, a).unwrap();
    assert_eq!(&pose[2..9], &[160., -60., 0., 160., 60., 0., 1.]);
    w.fighter_mut(a).body.size_scale = 1.;
    for _ in 0..30 {
        press(&mut w, false, false);
    }
    let pose = fighter::anim::sampled_boxes(&w, a).unwrap();
    assert_eq!(&pose[2..9], &[0., -50., 0., 0., 50., 0., 1.]);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn independent_spheres_share_one_contact_and_pull_toward_the_attacker() {
    // The second sphere crosses the target first. The first follows during the same window.
    let a = format!("{}{}", "[0,0],".repeat(6), "[130,0],".repeat(20));
    let b = format!("{}{}", "[0,0],".repeat(4), "[130,0],".repeat(22));
    let source = palm_tracks("", &format!(", sphere_tracks = [[{a}],[{b}]], stun_mult = 2, kbi_mult = 0")).replacen(
        "[[75, 5, 42]]",
        "[[75, 5, 42],[75, 5, 42]]",
        1,
    );
    let pull =
        source.replacen("damage = 7", "damage = 7, vacuum = { offset = [0,0], duration_ms = 200, strength = 1 }", 1);
    for (script, inward) in [(&source, false), (&pull, true)] {
        let mut w = build(false, script);
        place(&mut w, 205.);
        let victim = w.players[1];
        let start = w.fighter(victim).body.x;
        let mut replay = w.clone();
        for tick in 0..18 {
            press(&mut w, tick == 0, false);
            press(&mut replay, tick == 0, false);
            assert_eq!(mvs_sim::state::hash_of(&w), mvs_sim::state::hash_of(&replay));
            if tick == 5 {
                assert_eq!(damage(&w), [0., 7.]);
            }
        }
        assert_eq!(damage(&w), [0., 7.]);
        assert_eq!(w.fighter(victim).body.x < start, inward);
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn immediate_cancels_act_before_the_window_closes() {
    for jump in [false, true] {
        let target = if jump { "@jump" } else { "@dodge" };
        for immediate in [false, true] {
            let source =
                SOURCE.replace("target = \"Palm\"", &format!("target = \"{target}\", immediate = {immediate}"));
            let mut w = build(false, &source);
            place(&mut w, 500.);
            let id = w.players[0];
            for tick in 0..18 {
                let input = InputState {
                    attack: tick == 0,
                    jump: jump && tick == 15,
                    dodge: !jump && tick == 15,
                    ..Default::default()
                };
                w.step(&[input, InputState::default()]);
            }
            assert_eq!(w.fighter(id).evade.evading, !jump && immediate);
            assert_eq!(fighter::grounded(&w, id), !(jump && immediate));
        }
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn sweet_region_has_its_own_track_and_shares_contact_history() {
    // At long range only the moving sweet region reaches. At short range
    // both regions reach during one window and must still hit only once.
    let track = format!("{}{}", "[130,0],".repeat(6), "[0,0],".repeat(20));
    let sweet = format!(
        ", sweet = {{ spheres = [[75,5,42]], track = [{track}], damage = 3, base = 100, scaling = 20, launch = [1,1], pause = 0 }}"
    );
    let source = palm_tracks("", &sweet);
    for (distance, expected) in [(105., 7.), (205., 3.), (400., 0.)] {
        let mut w = build(false, &source);
        place(&mut w, distance);
        let mut replay = w.clone();
        for tick in 0..18 {
            press(&mut w, tick == 0, false);
            press(&mut replay, tick == 0, false);
            assert_eq!(mvs_sim::state::hash_of(&w), mvs_sim::state::hash_of(&replay));
        }
        assert_eq!(damage(&w), [0., expected]);
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn followup_requires_a_matching_window_and_hit_result() {
    for landed in [false, true] {
        let source = SOURCE
            .replacen(
                "target = \"Palm\"",
                &format!("target = \"Finish\", button = \"attack\", direction = \"neutral\", immediate = true, on_hit = {landed}"),
                1,
            )
            .replace("name = \"PalmAir\"", "name = \"Finish\"\nbranch_only = true")
            .replace("air = true\nbutton = \"attack\"", "air = false\nbutton = \"special\"")
            .replacen(
                "direction = \"neutral\"\nslot = \"FullBody\"\nframes = 30",
                "direction = \"up\"\nslot = \"FullBody\"\nframes = 30",
                1,
            );
        for close in [false, true] {
            let mut w = build(false, &source);
            if !close {
                place(&mut w, 500.);
            }
            for tick in 0..21 {
                press(&mut w, tick == 0 || tick == 19, false);
            }
            assert_eq!(play(&w, 0).is_some_and(|(name, _)| name.ends_with(".Finish")), landed == close);
        }
    }
}

#[test]
fn rejects_invalid_regions_and_cancel_options() {
    for (source, why) in [
        (palm_tracks("", ", sweet = { damage = 2 }"), "missing field"),
        (SOURCE.replace("target = \"Palm\"", "target = \"Palm\", button = \"jump\""), "button"),
        (SOURCE.replace("target = \"Palm\"", "target = \"@jump\", button = \"special\""), "button"),
        (palm_tracks("", ", typo = true"), "unknown field"),
        (SOURCE.replace("target = \"Palm\"", "target = \"Palm\", direction = \"typo\""), "direction"),
        (SOURCE.replace("target = \"Palm\"", "target = \"@jump\", direction = \"up\""), "direction"),
        (SOURCE.replace("air = true", "air = true\nboth_sides = true"), "both_sides"),
    ] {
        let err = Definition::new(ID, Default::default()).unwrap().with_moves(&source).unwrap_err();
        assert!(err.contains(why), "{err}");
    }
}

#[test]
fn rejects_bad_capsules() {
    for (fields, reason) in [
        ("capsules = [[0,0,20,20,0]]", "radius"),
        ("capsules = [[0,0,20,20,5]], capsule_tracks = [[[0,0,0,0]]]", "per capsule"),
        (
            &format!("capsules = [[0,0,20,20,5]], track = [{}], capsule_tracks = []", "[0,0],".repeat(26)),
            "cannot combine",
        ),
    ] {
        let source = SOURCE.replacen("spheres = [[75, 5, 42]]", fields, 1);
        let err = Definition::new(ID, Default::default()).unwrap().with_moves(&source).unwrap_err();
        assert!(err.contains(reason), "{err}");
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn capsule_reaches_between_samples_in_both_directions() {
    let animated = format!(
        "spheres = [[40,0,20]], capsules = [[40,0,40,0,20]], capsule_tracks = [[{}{}]]",
        "[0,0,0,0],".repeat(6),
        "[0,0,480,0],".repeat(20)
    );
    for (fields, distance, hits) in [
        ("spheres = [[40,0,20],[280,0,20],[520,0,20]]", 160., false),
        (animated.as_str(), 160., true),
        (animated.as_str(), 650., false),
    ] {
        let source = SOURCE.replacen("spheres = [[75, 5, 42]]", fields, 1);
        for flip in [false, true] {
            let mut w = build(false, &source);
            place(&mut w, distance);
            for tick in 0..5 {
                press(&mut w, tick == 0 && !flip, tick == 0 && flip);
            }
            assert_eq!(damage(&w), [0., 0.], "{fields} {distance} {flip}");
            let mut replay = w.clone();
            for _ in 5..18 {
                press(&mut w, false, false);
                press(&mut replay, false, false);
                assert_eq!(mvs_sim::state::hash_of(&w), mvs_sim::state::hash_of(&replay));
            }
            let amount = if hits { 7. } else { 0. };
            assert_eq!(damage(&w), if flip { [amount, 0.] } else { [0., amount] }, "{fields}, {distance}, {flip}");
        }
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn capsule_scales_against_two_targets_in_one_window() {
    // Hurt extends 90 cm up. At 120 cm a radius of 20 misses and 40 connects.
    for (scale, expected) in [(100, 0.), (200, 7.)] {
        let fields = format!("capsules = [[40,120,520,120,20]], scale_track = [{}]", format!("{scale},").repeat(26));
        let source = SOURCE.replacen("spheres = [[75, 5, 42]]", &fields, 1);
        let mut w = setup_match(false, &source, 3);
        place(&mut w, 160.);
        let other = w.players[2];
        let body = &mut w.fighter_mut(other).body;
        body.x = 400.;
        body.prev_x = 400.;
        for tick in 0..20 {
            let mut input = [InputState::default(); 3];
            input[0].attack = tick == 0;
            w.step(&input);
        }
        for &id in &w.players[1..] {
            assert_eq!(w.fighter(id).stats.damage, expected, "scale {scale}, player {id:?}");
        }
    }
}
