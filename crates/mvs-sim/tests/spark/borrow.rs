//! Copy only an opted-in attack. The borrower still owns its cast and callbacks.
use super::{opponents, press, replay, spark, special, step_pair, words};
use mvs_sim::{InputState, MatchSetup, World, package, setup::MatchPlayer, world::blast};

fn borrower(id: i32, stock: i32, slot: i32, fallback: i32) -> Vec<u8> {
    wat::parse_str(format!(
        r#"(module
        (import "mvs_v1" "donor" (func $donor (param i32 i32) (result i32)))
        (import "mvs_v1" "borrow_move" (func $borrow (param i32 i32 i32 i32)))
        (import "mvs_v1" "input" (func $input (param i32) (result i32)))
        (import "mvs_v1" "pressed" (func $pressed (param i32) (result i32)))
        (import "mvs_v1" "consume" (func $consume (param i32)))
        (import "mvs_v1" "write_i32" (func $write (param i32 i32)))
        (memory (export "memory") 1 1)
        (func (export "hit_given") (param f32)
            (call $write (i32.const 5) (i32.const 1)))
        (func (export "on_signal") (param i32 i32)
            (if (i32.eqz (local.get 0)) (then
                (call $write (i32.const 6) (i32.add (local.get 1) (i32.const 1))))))
        (func (export "before_control")
            (call $write (i32.const 0) (call $donor (i32.const 0) (i32.const {slot})))
            (call $write (i32.const 1) (call $donor (i32.const 1) (i32.const {slot})))
            (call $write (i32.const 2) (call $donor (i32.const 2) (i32.const {slot})))
            (call $write (i32.const 3) (call $input (i32.const 5)))
            (if (call $pressed (i32.const 1)) (then
                (call $write (i32.const 4) (i32.const 1))
                (call $consume (i32.const 1))
                (call $borrow (i32.const {id}) (i32.const {stock}) (i32.const {slot}) (i32.const {fallback}))))))"#
    ))
    .unwrap()
}

fn exported() -> String {
    spark::WINCH.1.replace("[[moves]]", "[[moves]]\nexport = 1").replace("damage = 10", "damage = 24")
}

fn duel(guest: &[u8], moves: &str) -> World {
    // A real donor cast would change these private words.
    let donor = wat::parse_str(
        r#"(module
        (import "mvs_v1" "write_i32" (func $write (param i32 i32)))
        (memory (export "memory") 1 1)
        (func (export "before_control") (call $write (i32.const 0) (i32.const 47)))
        (func (export "hit_given") (param f32) (call $write (i32.const 1) (i32.const 1)))
        (func (export "on_signal") (param i32 i32)
            (if (i32.eqz (local.get 0)) (then (call $write (i32.const 2) (i32.const 1))))))"#,
    )
    .unwrap();
    let mut w = opponents(2, spark::SPARK, guest, Some(((spark::WINCH.0, moves), &donor)));
    spark::in_range(&mut w);
    w
}

fn montage(w: &World) -> &str {
    let m = w.fighter(w.players[0]).montages.montage.as_ref().unwrap();
    w.names.str(m.montage.name)
}

#[test]
#[ignore = "needs MVS_STORE"]
fn exported_hit_runs_with_local_index_credit_and_signal() {
    // Both sides call their move Tap. The donor's damage must win even
    // when the borrower selects its second local move for presentation.
    let mut w = duel(&borrower(1, 0, 1, 1), &exported());
    step_pair(&mut w, special(), InputState::default());
    assert_eq!(&words(&w, 0)[..3], &[0, 1, 0]);
    assert_ne!(montage(&w), "@mod.example.spark.Burst");
    assert_eq!(package::script::presented_montage(&w, w.players[0], montage(&w)), "@mod.example.spark.Burst");
    replay(&mut w, |w| {
        press(w, InputState::default());
        assert_eq!(words(w, 0)[3], 1);
        for _ in 0..12 {
            press(w, InputState::default());
        }
        assert_eq!(w.fighter(w.players[1]).stats.damage, 24.);
        assert_eq!(&words(w, 0)[4..7], &[1, 1, 2]);
        assert_eq!(words(w, 1), &[47, 0, 0]);
    });
}

#[test]
#[ignore = "needs MVS_STORE"]
fn inaccessible_exports_take_the_borrowers_local_path() {
    let public = exported();
    let private = public.replace("export = 1", "");
    let air = public.replace("air = false", "air = true");
    for (id, stock, slot, moves, query) in [
        (1, 0, 1, &private, 0),
        (1, 0, 1, &air, 2),
        (1, 0, 4, &public, 0),
        (1, 1, 1, &public, 1),
        (127, 0, 1, &public, 1),
        (0, 0, 1, &public, 1),
    ] {
        let mut w = duel(&borrower(id, stock, slot, 0), moves);
        replay(&mut w, |w| {
            press(w, special());
            assert_eq!(words(w, 0)[1], query);
            assert_eq!(montage(w), "@mod.example.spark.Tap");
            for _ in 0..12 {
                press(w, InputState::default());
            }
            assert_eq!(w.fighter(w.players[1]).stats.damage, 10.);
            assert_eq!(words(w, 0)[5], 1);
        });
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn donor_loss_does_not_replace_an_in_flight_cast() {
    let mut w = duel(&borrower(1, 0, 1, 0), &exported());
    let donor = w.players[1];
    let mut already_cast = w.clone();
    press(&mut already_cast, special());
    let name = montage(&already_cast).to_owned();
    assert_ne!(name, "@mod.example.spark.Tap");
    for (world, started) in [(&mut w, false), (&mut already_cast, true)] {
        replay(world, |w| {
            w.fighter_mut(donor).body.x = 100000.;
            blast::check_blast(w, donor);
            press(w, if started { InputState::default() } else { special() });
            assert!(w.fighter(donor).life.dead > 0.);
            assert_eq!(words(w, 0)[1], 0);
            assert_eq!(montage(w), if started { name.as_str() } else { "@mod.example.spark.Tap" });
        });
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn a_copy_cannot_interrupt_a_locked_attack() {
    let mut w = duel(&borrower(1, 0, 1, 0), &exported());
    press(&mut w, InputState { attack: true, ..Default::default() });
    step_pair(&mut w, special(), InputState::default());
    assert_eq!(words(&w, 0)[4], 0);
    assert_eq!(montage(&w), "@mod.example.spark.Tap");
}

#[test]
#[ignore = "needs MVS_STORE"]
fn scriptless_ally_can_lend_but_unselected_packages_cannot() {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
    let (id, borrow) = spark::package(spark::SPARK, &borrower(1, 0, 1, 0));
    let manifest = spark::WINCH.0.split_once("[script]").unwrap().0;
    let (offer, lend) = spark::package((manifest, &exported()), &[]);
    let defs = [lend, borrow];
    for (fighter, ally) in [(offer, true), ("shaggy".to_string(), false)] {
        let setup = MatchSetup {
            players: [id.clone(), fighter]
                .into_iter()
                .map(|character| MatchPlayer { character: Some(character), ..Default::default() })
                .collect(),
            ..Default::default()
        };
        let mut w = package::lab_world(data.clone(), 7, &setup, &defs).unwrap();
        for _ in 0..90 {
            press(&mut w, InputState::default());
        }
        spark::in_range(&mut w);
        if ally {
            let [a, b] = [w.players[0], w.players[1]];
            w.fighter_mut(b).team.team = w.fighter(a).team.team;
        }
        step_pair(&mut w, special(), InputState::default());
        assert_eq!(&words(&w, 0)[..3], &[0, 0, i32::from(ally)]);
        assert_eq!(montage(&w) == "@mod.example.spark.Tap", !ally);
    }
}

#[test]
#[ignore = "needs MVS_STORE"]
fn corrected_local_attack_discards_predicted_borrow_and_alias() {
    use mvs_sim::{snapshot::SnapshotRing, state::hash_of};
    let mut w = duel(&borrower(1, 0, 1, 1), &exported());
    let mut corrected = w.clone();
    let mut ring = SnapshotRing::new(1, &w);
    ring.save(0, &w);
    press(&mut w, special());
    for _ in 0..12 {
        press(&mut w, InputState::default());
    }
    assert_eq!(w.fighter(w.players[1]).stats.damage, 24.);
    assert!(ring.load(0, &mut w));
    for n in 0..13 {
        let input = InputState { attack: n == 0, ..Default::default() };
        press(&mut w, input);
        press(&mut corrected, input);
        assert_eq!(hash_of(&w), hash_of(&corrected));
    }
    assert_eq!(w.fighter(w.players[1]).stats.damage, 10.);
    assert_eq!(words(&w, 0)[4], 0);
    assert_eq!(words(&w, 0)[6], 1);
}

#[test]
#[ignore = "needs MVS_STORE"]
fn explicit_donor_wins_over_nearer_offer_and_reloads_do_not_leak() {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &[], "trainingroomsmall").unwrap();
    let (id, copy) = spark::package(spark::SPARK, &borrower(2, 0, 1, 0));
    let manifest = spark::WINCH.0.split_once("[script]").unwrap().0;
    let (near, lend) = spark::package((manifest, &exported()), &[]);
    let replacement = manifest.replace("mod.example.winch", "mod.example.second");
    let setup = MatchSetup {
        players: [id, near, "mod.example.second".into()]
            .into_iter()
            .map(|character| MatchPlayer { character: Some(character), ..Default::default() })
            .collect(),
        friendly_fire: true,
        ..Default::default()
    };
    for (source, damage) in [(exported().replace("damage = 24", "damage = 16"), 16.), (spark::WINCH.1.to_owned(), 10.)]
    {
        let (_, far) = spark::package((&replacement, &source), &[]);
        let mut w = package::lab_world(data.clone(), 7, &setup, &[lend.clone(), copy.clone(), far]).unwrap();
        for _ in 0..90 {
            w.step(&[InputState::default(); 3]);
            w.events.clear();
        }
        spark::in_range(&mut w);
        let b = &mut w.fighter_mut(w.players[2]).body;
        b.x = 600.;
        b.prev_x = b.x;
        replay(&mut w, |w| {
            for tick in 0..13 {
                let mut inputs = [InputState::default(); 3];
                if tick == 0 {
                    inputs[0] = special();
                }
                w.step(&inputs);
                w.events.clear();
            }
            assert_eq!(w.fighter(w.players[1]).stats.damage, damage);
            assert_eq!(w.fighter(w.players[2]).stats.damage, 0.);
        });
    }
}
