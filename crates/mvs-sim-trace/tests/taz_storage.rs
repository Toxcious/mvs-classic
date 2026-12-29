//! Pawn_C015 stores both ProjectileMovement speeds before stopping the eaten actor (@274, @345).
//! The spit caps them separately (AnimNotify_C015ResetConditionalSpawner @1275-1782).

use mvs_sim::Real;
use mvs_sim::actors::item::ItemExt;
use mvs_sim::chars::taz::state::taz_of;
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::math::min;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness::{self, Harness};

fn batarang(h: &Harness, player: usize) -> Option<(Real, Real)> {
    let owner = h.fighter(player);
    h.w.actors.items.iter().find_map(|(_, i)| match &i.ext {
        ItemExt::Batarang(b) if !i.dead && i.owner == Some(owner) => Some((b.initial_speed, i.max_speed)),
        _ => None,
    })
}

#[test]
fn taz_spits_the_batarang_at_its_stored_speeds() {
    check_throw(false);
}

#[test]
fn taz_caps_a_charged_batarang_only_when_spitting_it() {
    check_throw(true);
}

fn check_throw(charged: bool) {
    let player =
        |c: &str, team| MatchPlayer { character: Some(c.to_owned()), team: Some(team), ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player("taz", 0), player("batman", 1)], ..MatchSetup::default() };
    let Some(mut h) = harness::fresh(&setup, 1) else { return };
    for _ in 0..60 {
        h.step(&[NO_INPUT; 2]);
    }
    let taz = h.fighter(0);
    let thrown = (0..70)
        .find_map(|tick| {
            h.step(&[NO_INPUT, InputState { attack: charged || tick == 0, ..NO_INPUT }]);
            batarang(&h, 1)
        })
        .expect("Batman throws the Batarang");
    assert_ne!(thrown.0, thrown.1);
    assert_eq!(thrown.0 > 3500.0, charged);

    // Hold neutral special while the Batarang crosses the stage.
    let eat = InputState { special: true, ..NO_INPUT };
    assert!(
        (0..50).any(|_| {
            h.step(&[eat, NO_INPUT]);
            taz_of(&h.w, taz).unwrap().projectiles_being_eaten > 0.0
        }),
        "Taz catches the Batarang"
    );
    let stored = taz_of(&h.w, taz).unwrap();
    assert_eq!(h.w.names.str(stored.stored_projectile), "Item_BatarangV2_C");
    assert_eq!((stored.stored_starting_speed, stored.stored_max_speed), thrown);
    for _ in 0..80 {
        h.step(&[NO_INPUT; 2]);
    }
    assert!(batarang(&h, 1).is_none());

    h.step(&[InputState { special: true, y: -1.0, ..NO_INPUT }, NO_INPUT]);
    let spit = (0..30)
        .find_map(|_| {
            h.step(&[NO_INPUT; 2]);
            batarang(&h, 0)
        })
        .expect("Taz spits the Batarang");
    assert_eq!(spit, (min(thrown.0, 3500.0), min(thrown.1, 3500.0)));
}
