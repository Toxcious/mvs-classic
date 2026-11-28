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
fn the_curve_has_a_row_per_wave_and_its_bosses() {
    use director::{Boss, CURVE, EXPERT, curve};
    assert_eq!(CURVE.len(), usize::try_from(WAVES).expect("twenty"));
    let w1 = curve(1);
    assert_eq!((w1.quota, w1.cap, w1.levels, w1.damage, w1.tier.dealt), (5, 2, [1; 3], 100.0, 0.6));
    assert_eq!((curve(2).quota, curve(2).cap), (6, 3));
    assert_eq!((curve(3).quota, curve(3).damage, curve(3).tier.dealt, curve(3).elites), (7, 80.0, 0.7, 1));
    // (no elite before wave 3, no event before wave 4)
    assert!(CURVE[..2].iter().all(|r| r.elites == 0));
    assert!(CURVE[..3].iter().all(|r| r.event == 0) && curve(4).event == 25);
    // (the bosses: waves 5, 10, 15, 20; a boss wave's quota is its boss, the pack's three; no event on one)
    let bosses: Vec<(i32, Boss)> = (1..=WAVES).filter_map(|w| curve(w).boss.map(|b| (w, b))).collect();
    assert_eq!(bosses, [(5, Boss::Mini), (10, Boss::Giant), (15, Boss::Pack), (20, Boss::Final)]);
    for (wave, b) in bosses {
        let r = curve(wave);
        assert_eq!(r.quota, if b == Boss::Pack { 3 } else { 1 }, "wave {wave}");
        assert_eq!((r.event, r.damage), (0, 0.0), "wave {wave}");
        assert!(r.cap >= r.quota + r.adds, "wave {wave}");
    }
    assert_eq!(curve(15).elites, 3);
    // (the Expert only for the final boss)
    for (i, r) in CURVE.iter().enumerate() {
        let wave = i32::try_from(i + 1).expect("a wave");
        assert_eq!(r.levels.contains(&EXPERT), wave == 20, "wave {wave}");
        assert!(r.quota >= 1 && r.cap >= 1 && r.elites <= r.quota, "wave {wave}");
        assert!((0.0..=1.2).contains(&r.tier.dealt) && (0..=100).contains(&r.event), "wave {wave}");
    }
    // (mixed levels: Easy and Medium in 6-9, Medium and Hard in 11-14, led by Hard in 16-19)
    assert!(curve(6).levels.contains(&1) && curve(6).levels.contains(&2));
    assert!(curve(11).levels.contains(&2) && curve(11).levels.contains(&3));
    assert!(curve(17).levels.iter().filter(|&&l| l == 3).count() >= 2);
    // (a wave past the table plays its last row)
    assert_eq!(curve(21), CURVE[19]);
}

#[test]
fn an_elite_is_spaced_through_its_wave() {
    use director::is_elite;
    let at = |q, e| (0..q).filter(|&n| is_elite(n, q, e)).collect::<Vec<i32>>();
    assert_eq!(at(7, 0), Vec::<i32>::new());
    assert_eq!(at(7, 1), [6]);
    assert_eq!(at(10, 2), [4, 9]);
    assert_eq!(at(3, 3), [0, 1, 2]);
    assert_eq!(at(14, 4).len(), 4);
}

#[test]
fn the_score_is_the_plans_sums() {
    use score::*;
    // (a ring-out: 10 x tier x (1 + wave / 10), 5 a juggle's hit)
    assert_eq!(ring_out_points(EnemyTier::Plain, 1), 11);
    assert_eq!(ring_out_points(EnemyTier::Elite(Elite::Giant), 10), 60);
    assert_eq!(ring_out_points(EnemyTier::Boss, 20), 300);
    let mut r = GauntletRun { wave: 5, ..GauntletRun::default() };
    ring_out(&mut r, EnemyTier::Boss, 4);
    assert_eq!(r.score, 150 + 20);
    assert_eq!((r.stats.ring_outs, r.stats.best_combo, r.stats.bosses, r.stats.elites), (1, 4, 1, 0));
    ring_out(&mut r, EnemyTier::Elite(Elite::ShieldsUp), 2);
    assert_eq!((r.score, r.stats.best_combo, r.stats.elites), (170 + 45 + 10, 4, 1));
    // (a clear: 50 x the wave, 100 more with no hit)
    let mut r = GauntletRun { wave: 7, ..GauntletRun::default() };
    wave_clear(&mut r);
    assert_eq!((r.score, r.stats.no_hit_waves), (450, 1));
    r.hit = true;
    wave_clear(&mut r);
    assert_eq!((r.score, r.stats.no_hit_waves), (800, 1));
    // (a victory: 2000 and 2 a second under 30 minutes)
    let mut r = GauntletRun::default();
    victory(&mut r, 25 * 3600);
    assert_eq!(r.score, 2000 + 300 * 2);
    let mut r = GauntletRun::default();
    victory(&mut r, 40 * 3600);
    assert_eq!(r.score, 2000);
    // (no cursed card: the score as it is)
    assert_eq!(total(&r), 2000);
}

#[test]
fn a_cursed_card_raises_the_total_a_tenth() {
    let Some(x) = catalogue::CARDS.iter().find(|c| c.rarity == Rarity::Cursed) else { return };
    let r = GauntletRun { score: 1000, build: vec![(x.id, 1)], ..GauntletRun::default() };
    assert_eq!(score::total(&r), 1100);
    let Some(y) = catalogue::CARDS.iter().find(|c| c.rarity == Rarity::Cursed && c.id != x.id) else { return };
    let r = GauntletRun { score: 1000, build: vec![(x.id, 1), (y.id, 2)], ..GauntletRun::default() };
    assert_eq!(score::total(&r), 1210);
}

#[test]
fn a_no_hit_clear_gives_half_again_the_gold() {
    assert_eq!((clear_gold(true), clear_gold(false)), (GOLD_CLEAR, GOLD_CLEAR * 3 / 2));
}

#[test]
fn an_elite_or_a_boss_always_drops_a_chest_a_plain_one_by_luck() {
    use chest::*;
    for n in [0, 50, 99] {
        assert!(drops(EnemyTier::Boss, 0, n) && drops(EnemyTier::Elite(Elite::IceCharge), 0, n));
    }
    assert!(drops(EnemyTier::Plain, 0, PLAIN_CHANCE - 1) && !drops(EnemyTier::Plain, 0, PLAIN_CHANCE));
    assert!(drops(EnemyTier::Plain, 2, PLAIN_CHANCE + LUCK_CHANCE));
    assert_eq!(FLOOR, Rarity::Rare);
}

#[test]
fn a_bought_reroll_costs_more_each_time() {
    use shop::*;
    let mut r = GauntletRun::default();
    assert_eq!(price(&r, Stock::Reroll), REROLL_PRICE);
    r.rerolls_bought = 2;
    assert_eq!(price(&r, Stock::Reroll), REROLL_PRICE + 2 * REROLL_RISE);
    assert!(price(&r, Stock::SecondWind) > price(&r, Stock::Relic(RelicId(59))));
    assert!((5..=15).step_by(5).all(after) && !after(20) && !after(4));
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
