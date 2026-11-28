//! The cards' own checks with no store: the pool, the classes, the rule cards' sums, the draft's weights and the
//! cursed count. The World's (a sweep of every card on every fighter, the kinds against the data, the cursed rule in
//! a draft) are `mvs-sim-trace/tests/gauntlet_cards.rs`.

use super::*;
use apply::*;
use catalogue::{CARDS, Mech};

#[test]
fn the_pool_is_every_row_but_the_systems_helper_tv_shockwave_and_the_evolutions() {
    for c in CARDS {
        let out = c.mech == Mech::System || c.rarity == Rarity::Evolution || [57, 66].contains(&c.id.0);
        assert_eq!(in_pool(c.id), !out, "{}", c.key);
    }
    for id in POOL {
        assert!(catalogue::card_of(CardId(id)).is_some(), "card {id}");
    }
    let mut ids = POOL.to_vec();
    ids.dedup();
    assert_eq!(ids.len(), POOL.len());
}

#[test]
fn every_pool_card_is_a_class_or_a_rule_and_every_own_class_has_its_defaults() {
    for id in POOL.map(CardId) {
        assert_ne!(class_of(id).is_some(), RULES.contains(&id), "card {}", id.0);
    }
    for k in classes::all() {
        assert!(classes::def(k).is_some(), "{k}");
    }
    for id in POOL.map(CardId) {
        if let Some(k) = class_of(id).and_then(crate::names::code_str).filter(|k| k.starts_with("Buff_Gauntlet")) {
            assert!(classes::def(k).is_some(), "card {}: {k}", id.0);
        }
    }
    // (a hooked class is registered under its own name, so the dealt pass and the signals find its hooks)
    use crate::combat::BuffClass;
    for c in [BuffClass::GauntletBully, BuffClass::GauntletOverclock] {
        let k = c.registered_name().expect("registered");
        assert!(classes::def(k).is_some(), "{k}");
        assert_eq!(BuffClass::ALL.iter().filter(|x| x.registered_name() == Some(k)).count(), 1);
    }
}

#[test]
fn a_cards_class_stacks_at_least_to_its_max_level() {
    use mvs_data::value::Value;
    for id in POOL.map(CardId) {
        let Some(k) = class_of(id).and_then(crate::names::code_str).filter(|k| k.starts_with("Buff_Gauntlet")) else {
            continue;
        };
        let d = classes::def(k).expect("defaults");
        let max = d.get("MaxStacks").and_then(Value::as_f64).expect("MaxStacks");
        let level = catalogue::card_of(id).expect("a card").max_level;
        assert!(max >= f64::from(level), "card {}: {max} stacks for {level} levels", id.0);
    }
}

#[test]
fn scholar_and_bounty_board_count_in_hundredths() {
    let mut r = GauntletRun { build: vec![(SCHOLAR, 1)], ..GauntletRun::default() };
    // (1 XP at +20 %: 1 now and 0.2 kept, the fifth gives the sixth)
    let got: Vec<i32> = (0..5).map(|_| scholar(&mut r, 1)).collect();
    assert_eq!(got, [1, 1, 1, 1, 2]);
    assert_eq!(r.xp_part, 0);
    assert_eq!(scholar(&mut GauntletRun::default(), 3), 3);
    let mut r = GauntletRun { build: vec![(BOUNTY_BOARD, 1), (BOUNTY_HUNTER, 1)], ..GauntletRun::default() };
    pay(&mut r, GOLD_RING_OUT);
    assert_eq!((r.gold, r.gold_part), (4, 80));
}

#[test]
fn blood_price_halves_every_heal() {
    let mut r = GauntletRun { build: vec![(RING_OUT_SNACK, 3)], ..GauntletRun::default() };
    assert_eq!((heal_mult(&r), snack(&r)), (1.0, 10.0));
    r.build.push((BLOOD_PRICE, 1));
    assert_eq!((heal_mult(&r), snack(&r)), (0.5, 5.0));
}

#[test]
fn lucky_moves_weight_up_and_keeps_a_hundred() {
    assert_eq!(draft::weights(0), draft::RARITIES.map(|(_, w)| w));
    for luck in 0..=3 {
        let w = draft::weights(luck);
        assert_eq!(w.iter().sum::<i32>(), 100);
        assert!(w.iter().all(|&x| x > 0));
    }
    assert_eq!(draft::weights(3), [42, 34, 16, 8]);
    assert_eq!(draft::rarity_in(&draft::weights(3), 41), 0);
    assert_eq!(draft::rarity_in(&draft::weights(3), 92), 3);
}

#[test]
fn a_held_relic_and_a_maxed_card_leave_the_draws_and_cursed_cards_are_counted() {
    let mut r = GauntletRun::default();
    let demolition = CardId(59);
    assert!(draft::eligible(&r, demolition));
    r.relics.push(relics::RelicId(59));
    assert!(!draft::eligible(&r, demolition), "a relic bought in a shop is not drawn as a card");
    r.build = vec![(HEAVY_FISTS, 3), (CardId(101), 1), (CardId(106), 1)];
    assert_eq!(super::score::cursed(&r), 2);
    assert!(!draft::eligible(&r, CardId(101)));
    assert_eq!(relics::every(&r), relics::EVERY);
    r.relics.push(relics::RelicId(60));
    assert_eq!(relics::every(&r), relics::EVERY * 0.5);
    assert_eq!(relics::pool(&r), ["Item_Dynamite_C", "Item_ProximityMine_C", "Item_LargeHeal_C"]);
}
