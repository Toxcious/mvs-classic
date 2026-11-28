//! The Gauntlet run's flow on a World of the dev store (`mvs_sim::modes::gauntlet`): the shop after a fifth wave
//! sells within the run's gold and is left for the next countdown, a bot seat's shop never stalls, a choice of the
//! wrong phase is ignored, a chest's draft has its rarity floor and spends the chest, a run started at wave 5 meets
//! its boss and its adds, and Second Wind brings the player back once. With no store the tests pass with a note.

use mvs_sim::fighter::FighterId;
use mvs_sim::modes::gauntlet::{self, Choice, EnemyTier, Phase, Rarity, Stock, director};
use mvs_sim::world::World;
use mvs_sim_trace::waves as run;

const CAST: [&str; 5] = ["shaggy", "batman", "superman", "wonderwoman", "taz"];

fn world(seed: i32) -> Option<World> {
    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else {
        eprintln!("note: no store at {}; nothing checked", mvs_store::dev_store_dir().display());
        return None;
    };
    let setup = mvs_sim_trace::gauntlet::bot_setup("superman", 3, CAST.iter().map(|s| (*s).to_owned()).collect());
    let data = run::data_for(&store, &setup, gauntlet::STAGE).expect("the data");
    Some(run::world(&data, &setup, seed).expect("the World"))
}

fn player(w: &World) -> FighterId {
    w.gauntlet.as_ref().and_then(|r| r.player).expect("the player")
}

fn phase(w: &World) -> Phase {
    gauntlet::status(w).expect("the status").phase
}

/// Steps until the run's phase is `p` (at most `ticks`), the player kept at 0 damage.
fn step_to(w: &mut World, p: Phase, ticks: i32) {
    let f = player(w);
    for _ in 0..ticks {
        if phase(w) == p {
            return;
        }
        w.fighter_mut(f).stats.damage = 0.0;
        run::step(w);
    }
    assert_eq!(phase(w), p, "after {ticks} ticks");
}

/// The wave in its Fight declared clear with `picks` picks and `chests` chests banked, its beat over: the next step
/// opens the intermission.
fn cleared(w: &mut World, picks: i32, chests: i32) {
    let tick = w.flow.tick;
    let r = w.gauntlet.as_deref_mut().expect("the run");
    r.picks = picks;
    r.chests = chests;
    r.phase = Phase::Clear;
    r.phase_at = tick - director::CLEAR_TICKS;
    run::step(w);
}

/// A run from wave 5 with `gold` gold, its fight under way, then declared clear: the shop open.
fn at_shop(seed: i32, gold: i32) -> Option<World> {
    let mut w = world(seed)?;
    gauntlet::start_at(&mut w, 5, 0, gold);
    step_to(&mut w, Phase::Fight, 400);
    cleared(&mut w, 0, 0);
    assert_eq!(phase(&w), Phase::Shop);
    Some(w)
}

#[test]
fn the_shop_sells_within_the_gold_and_is_left_for_the_next_wave() {
    let Some(mut w) = at_shop(7, 200) else { return };
    let s = gauntlet::status(&w).expect("the status");
    let shop = s.shop.expect("the shop");
    assert_eq!((shop.slots[0].stock, shop.slots[0].price), (Stock::Reroll, 15));
    assert_eq!((shop.slots[1].stock, shop.slots[4].stock), (Stock::Heal, Stock::SecondWind));
    assert!(shop.slots.iter().all(|sl| !sl.bought && sl.affordable));
    // (a draft's choices do nothing in the shop)
    for c in [Choice::Pick(0), Choice::Skip, Choice::Reroll, Choice::Banish(0)] {
        assert!(!gauntlet::choose(&mut w, c), "{c:?} in the shop");
    }
    let rerolls = w.gauntlet.as_deref().expect("the run").rerolls;
    assert!(gauntlet::choose(&mut w, Choice::Buy(0)));
    assert!(!gauntlet::choose(&mut w, Choice::Buy(0)), "a bought slot");
    assert!(!gauntlet::choose(&mut w, Choice::Buy(5)), "a slot out of range");
    assert!(gauntlet::choose(&mut w, Choice::Buy(4)));
    let r = w.gauntlet.as_deref().expect("the run");
    assert_eq!((r.gold, r.rerolls, r.rerolls_bought, r.second_wind), (200 - 15 - 150, rerolls + 1, 1, true));
    // (35 gold left: the heal's 25, then nothing more)
    w.fighter_mut(player(&w)).stats.damage = 100.0;
    assert!(gauntlet::choose(&mut w, Choice::Buy(1)));
    assert_eq!(w.fighter(player(&w)).stats.damage, 100.0 - gauntlet::shop::HEAL);
    assert!(!gauntlet::choose(&mut w, Choice::Buy(2)) && !gauntlet::choose(&mut w, Choice::Buy(3)), "past the gold");
    assert_eq!(w.gauntlet.as_deref().expect("the run").gold, 10);
    assert!(gauntlet::status(&w).and_then(|s| s.shop).expect("the shop").slots[0].bought);
    assert!(gauntlet::choose(&mut w, Choice::Continue));
    let s = gauntlet::status(&w).expect("the status");
    assert_eq!((s.phase, s.wave), (Phase::Countdown, 6));
    assert!(s.shop.is_none());
    assert!(!gauntlet::choose(&mut w, Choice::Continue) && !gauntlet::choose(&mut w, Choice::Buy(1)), "no shop open");
}

#[test]
fn a_bot_seats_shop_buys_what_it_can_and_never_stalls() {
    let Some(mut w) = at_shop(11, 1000) else { return };
    assert!(!gauntlet::holds(&w), "a bot seat holds nothing");
    for _ in 0..gauntlet::DRAFT_WAIT + 2 {
        run::step(&mut w);
    }
    let r = w.gauntlet.as_deref().expect("the run");
    assert_eq!((r.phase, r.wave), (Phase::Countdown, 6));
    assert!(r.second_wind && r.rerolls_bought == 1, "1000 gold buys every slot");
    assert!(r.gold < 1000 - 150);
}

#[test]
fn a_drafts_choices_ignore_the_shops() {
    let Some(mut w) = world(7) else { return };
    step_to(&mut w, Phase::Fight, 400);
    assert!(!gauntlet::choose(&mut w, Choice::Buy(0)) && !gauntlet::choose(&mut w, Choice::Continue), "a fight");
    cleared(&mut w, 1, 0);
    assert_eq!(phase(&w), Phase::Draft);
    assert!(!gauntlet::choose(&mut w, Choice::Buy(0)) && !gauntlet::choose(&mut w, Choice::Continue), "a draft");
    assert_eq!(phase(&w), Phase::Draft);
}

#[test]
fn a_chests_draft_has_its_floor_and_spends_the_chest() {
    let Some(mut w) = world(7) else { return };
    step_to(&mut w, Phase::Fight, 400);
    cleared(&mut w, 1, 1);
    // (the level's pick first, with no floor; then the chest's, from Rare)
    let d = gauntlet::status(&w).and_then(|s| s.draft).expect("the pick's draft");
    assert_eq!(d.floor, None);
    let gold = w.gauntlet.as_deref().expect("the run").gold;
    assert!(gauntlet::choose(&mut w, Choice::Skip));
    let s = gauntlet::status(&w).expect("the status");
    let d = s.draft.expect("the chest's draft");
    assert_eq!((d.floor, s.picks, s.chests), (Some(Rarity::Rare), 0, 1));
    assert!(gauntlet::choose(&mut w, Choice::Skip));
    let s = gauntlet::status(&w).expect("the status");
    assert_eq!((s.phase, s.wave, s.chests, s.picks), (Phase::Countdown, 2, 0, 0));
    assert_eq!(w.gauntlet.as_deref().expect("the run").gold, gold + 2 * gauntlet::SKIP_GOLD);
}

#[test]
fn a_run_from_wave_5_meets_its_boss_and_its_adds() {
    let Some(mut w) = world(7) else { return };
    gauntlet::start_at(&mut w, 5, 3, 40);
    let s = gauntlet::status(&w).expect("the status");
    assert_eq!((s.wave, s.quota, s.level, s.gold), (5, 1, 3, 40));
    step_to(&mut w, Phase::Fight, 400);
    let p = player(&w);
    let mut boss = None;
    let mut adds = 0;
    for _ in 0..40 * 60 {
        w.fighter_mut(p).stats.damage = 0.0;
        run::step(&mut w);
        let s = gauntlet::status(&w).expect("the status");
        boss = boss.or(s.enemies.iter().find(|e| e.tier == EnemyTier::Boss).map(|e| e.fighter));
        let r = w.gauntlet.as_deref().expect("the run");
        adds = adds.max(r.enemies.iter().filter(|&&e| director::is_add(r, e)).count());
        if boss.is_some() && adds >= 2 {
            break;
        }
    }
    let boss = boss.expect("the boss spawns");
    assert_eq!(adds, 2, "its two adds");
    let midboss = w.lit(director::MID_BOSS);
    assert!(mvs_sim::combat::buffs::has_buff(&w, boss, midboss));
    assert_eq!(director::taken_knockback(&w, boss), director::BOSS_KNOCKBACK, "under the floor");
    // (an add's ring-out counts nothing toward the quota; the boss's clears the wave and drops its chest)
    let r = w.gauntlet.as_deref().expect("the run");
    let add = *r.enemies.iter().find(|&&e| director::is_add(r, e)).expect("an add");
    gauntlet::round_end(&mut w, add);
    assert_eq!((phase(&w), gauntlet::status(&w).expect("the status").rung_out), (Phase::Fight, 0));
    let score = w.gauntlet.as_deref().expect("the run").score;
    gauntlet::round_end(&mut w, boss);
    let s = gauntlet::status(&w).expect("the status");
    assert_eq!((s.phase, s.rung_out, s.stats.bosses, s.drops), (Phase::Clear, 1, 1, 1));
    assert!(w.gauntlet.as_deref().expect("the run").enemies.is_empty(), "the adds leave with the boss");
    assert!(i64::from(s.score) > i64::from(score));
    run::step(&mut w);
    assert!(gauntlet::status(&w).expect("the status").enemies.is_empty(), "and leave the HUD");
    // (the intermission's drafts, then the shop)
    for _ in 0..director::CLEAR_TICKS + 2 {
        if phase(&w) != Phase::Clear {
            break;
        }
        run::step(&mut w);
    }
    for _ in 0..20 {
        if phase(&w) != Phase::Draft {
            break;
        }
        assert!(gauntlet::choose(&mut w, Choice::Skip));
    }
    assert_eq!(phase(&w), Phase::Shop);
}

#[test]
fn second_wind_brings_the_player_back_once() {
    let Some(mut w) = world(7) else { return };
    step_to(&mut w, Phase::Fight, 400);
    let p = player(&w);
    w.gauntlet.as_deref_mut().expect("the run").second_wind = true;
    w.fighter_mut(p).stats.damage = 80.0;
    gauntlet::round_end(&mut w, p);
    assert!(w.fighter(p).vis.invisible);
    run::step(&mut w);
    let r = w.gauntlet.as_deref().expect("the run");
    assert_eq!((r.phase, r.second_wind, r.second_wind_used), (Phase::Fight, false, true));
    assert!(!w.fighter(p).vis.invisible && w.fighter(p).stats.damage == 0.0);
    // (the second ring-out ends the run, and the shop stocks no second one)
    gauntlet::round_end(&mut w, p);
    assert_eq!(phase(&w), Phase::Fell);
}
