use super::*;

#[test]
fn a_choice_reads_back_from_its_bytes() {
    let all = [
        Choice::Pick(0),
        Choice::Pick(2),
        Choice::Reroll,
        Choice::Banish(1),
        Choice::Skip,
        Choice::Buy(4),
        Choice::Continue,
    ];
    for c in all {
        assert_eq!(Choice::of_bytes(c.to_bytes()), Some(c), "{c:?}");
    }
    // (the bytes are stable: a recorded run reads them back)
    assert_eq!(Choice::Pick(1).to_bytes(), [0, 1]);
    assert_eq!(Choice::Continue.to_bytes(), [5, 0]);
    assert_eq!(Choice::of_bytes([6, 0]), None);
    assert_eq!(Choice::of_bytes([1, 3]), None);
}

#[test]
fn the_setup_is_a_crowd_mode_with_the_player_alone() {
    let s = setup(MatchPlayer { bot: true, ..MatchPlayer::default() }, vec!["shaggy".into()]);
    assert_eq!(s.players.len(), 1);
    assert!(!s.players[0].bot);
    assert_eq!(s.mode, Some(MatchMode::Gauntlet { cast: vec!["shaggy".into()] }));
    assert!(crowd::in_setup(&s));
    assert_eq!(s.mode.as_ref().map(MatchMode::cast), Some(&["shaggy".to_owned()][..]));
}

#[test]
fn xp_per_level_climbs_by_two() {
    assert_eq!((xp_next(0), xp_next(1), xp_next(5)), (3, 5, 13));
}

#[test]
fn each_level_reached_banks_a_pick() {
    let mut r = GauntletRun::default();
    gain_xp(&mut r, 2);
    assert_eq!((r.level, r.xp, r.picks), (0, 2, 0));
    gain_xp(&mut r, 1);
    assert_eq!((r.level, r.xp, r.picks), (1, 0, 1));
    // (one big gain climbs several levels: 3 + 5 + 7 = 15, 1 over)
    let mut r = GauntletRun::default();
    gain_xp(&mut r, 16);
    assert_eq!((r.level, r.xp, r.picks), (3, 1, 3));
}

#[test]
fn the_curves_first_rows() {
    use director::{CURVE, curve};
    let w1 = curve(1);
    assert_eq!((w1.quota, w1.cap, w1.level, w1.damage, w1.tier.dealt), (5, 2, 1, 100.0, 0.6));
    assert_eq!((curve(2).quota, curve(2).cap), (6, 3));
    assert_eq!((curve(3).quota, curve(3).damage, curve(3).tier.dealt), (7, 80.0, 0.7));
    // (waves 5 and 10 are plain waves at the Hard level until the bosses come)
    for wave in [5, 10] {
        let r = curve(wave);
        assert_eq!((r.level, r.damage, r.tier.dealt, r.mixed), (3, 0.0, 1.0, false), "wave {wave}");
    }
    assert!(curve(7).mixed && curve(8).mixed && !curve(6).mixed);
    // (a wave past the table plays its last row)
    assert_eq!(curve(11), CURVE[9]);
    assert_eq!(CURVE.len(), usize::try_from(G1_WAVES).expect("ten"));
    for (i, r) in CURVE.iter().enumerate() {
        assert!(r.quota >= 1 && r.cap >= 1 && (0.0..=1.0).contains(&r.tier.dealt), "wave {}", i + 1);
    }
}

#[test]
fn a_draw_of_a_hundred_reads_the_rarity_weights() {
    use draft::{RARITIES, rarity_of};
    assert_eq!(RARITIES.iter().map(|&(_, w)| w).sum::<i32>(), 100);
    let at = |n| RARITIES[rarity_of(n)].0;
    assert_eq!((at(0), at(59)), (Rarity::Common, Rarity::Common));
    assert_eq!((at(60), at(87)), (Rarity::Rare, Rarity::Rare));
    assert_eq!((at(88), at(97)), (Rarity::Epic, Rarity::Epic));
    assert_eq!((at(98), at(99)), (Rarity::Legendary, Rarity::Legendary));
}

#[test]
fn eligibility_is_the_pool_less_the_banished_and_the_maxed() {
    use apply::*;
    let mut r = GauntletRun::default();
    for id in POOL {
        assert!(draft::eligible(&r, CardId(id)), "card {id}");
    }
    // (a card outside the run's pool is never drawn)
    assert!(!draft::eligible(&r, CardId(5)));
    assert!(!draft::eligible(&r, CardId(201)));
    r.banished.push(PILE_ON);
    assert!(!draft::eligible(&r, PILE_ON));
    // (a card climbs to its max level, then leaves the draws)
    r.build = vec![(HEAVY_FISTS, 2), (TRIPLE_JUMP, 1), (DODGE_ARMOR, 2)];
    assert!(draft::eligible(&r, HEAVY_FISTS));
    assert!(!draft::eligible(&r, TRIPLE_JUMP));
    assert!(!draft::eligible(&r, DODGE_ARMOR));
    r.build[0].1 = 3;
    assert!(!draft::eligible(&r, HEAVY_FISTS));
    assert_eq!(draft::level_of(&r, HEAVY_FISTS), 3);
    assert_eq!(draft::level_of(&r, SKY_SPLITTER), 0);
}

#[test]
fn a_card_sharing_a_tag_with_the_build_is_a_synergy() {
    use apply::*;
    let r = GauntletRun { build: vec![(HEAVY_FISTS, 1)], ..GauntletRun::default() };
    assert!(draft::synergy(&r, LAUNCH_PAD), "ground and ground");
    assert!(draft::synergy(&r, FLEET_FOOT), "ground and ground");
    assert!(!draft::synergy(&r, SKY_SPLITTER), "ground and air");
    assert!(!draft::synergy(&r, THICK_SKIN), "no tag");
    assert!(!draft::synergy(&GauntletRun::default(), LAUNCH_PAD), "an empty build");
    // (a card's own tags are no synergy: only another card of the build's)
    assert!(!draft::synergy(&r, HEAVY_FISTS), "the card itself");
    let r = GauntletRun { build: vec![(HEAVY_FISTS, 1), (LAUNCH_PAD, 1)], ..GauntletRun::default() };
    assert!(draft::synergy(&r, HEAVY_FISTS), "another ground card");
}

#[test]
fn every_pool_card_is_a_class_or_a_rule_and_the_rules_climb() {
    use apply::*;
    for id in POOL {
        let id = CardId(id);
        let rule = [VAMPIRES_KISS, RING_OUT_SNACK, BOUNTY_HUNTER, PIE_TIN].contains(&id);
        assert_eq!(class_of(id).is_none(), rule, "card {}", id.0);
    }
    let tiers = classes::TIERS.map(|t| t.class);
    for cls in tiers.into_iter().chain([classes::THICK_SKIN, classes::FLEET_FOOT, classes::QUICK_DRAW]) {
        let key = crate::names::code_str(cls).expect("a name literal");
        assert!(classes::def(key).is_some(), "{key}");
    }
    // (a tier's copy reaches its enemy's projectiles: GiveBuffToSpawnedActors, its dealt mod in its defaults)
    for t in classes::TIERS {
        let d = classes::def(crate::names::code_str(t.class).expect("a name literal")).expect("the tier");
        assert_eq!(d.get("GiveBuffToSpawnedActors"), Some(&mvs_data::value::Value::Bool(true)));
        assert_eq!(d.get("DealtDamageMods"), Some(&classes::damage_mods(t.dealt, 1.0)));
    }
    assert!(classes::def("Buff_Perk_JumpCount_C").is_none());
    let r = GauntletRun { build: vec![(RING_OUT_SNACK, 2)], ..GauntletRun::default() };
    assert_eq!((snack(&GauntletRun::default()), snack(&r)), (0.0, 7.0));
}

#[test]
fn each_bounty_hunter_level_adds_gold_on_a_ring_outs_two() {
    use apply::*;
    // (five ring-outs of 2 gold at each level: 10, then 2.4, 2.8, 3.2 each, the hundredths carried)
    let gold = |level: u8| {
        let mut r = GauntletRun::default();
        if level > 0 {
            r.build = vec![(BOUNTY_HUNTER, level)];
        }
        for _ in 0..5 {
            pay(&mut r, GOLD_RING_OUT);
        }
        (r.gold, r.gold_part)
    };
    assert_eq!([gold(0), gold(1), gold(2), gold(3)], [(10, 0), (12, 0), (14, 0), (16, 0)]);
    let mut r = GauntletRun { build: vec![(BOUNTY_HUNTER, 1)], ..GauntletRun::default() };
    pay(&mut r, GOLD_RING_OUT);
    assert_eq!((r.gold, r.gold_part), (2, 40));
    pay(&mut r, GOLD_CLEAR);
    assert_eq!((r.gold, r.gold_part), (14, 40));
}
