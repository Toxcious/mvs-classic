//! The port's own dodge rules (the set-up's `dodge`, the Defense rows): the dodges a full meter holds, the refill
//! over time, half a dodge back on hits, and a steady invulnerability; the beta's meter by default.

use mvs_sim::setup::{DodgeRules, MatchPlayer, MatchSetup, Rules};
use mvs_sim::{InputState, Real};
use mvs_sim_trace::harness::{self, Harness};

fn player(ch: &str) -> MatchPlayer {
    MatchPlayer { bot: false, character: Some(ch.to_owned()), ..MatchPlayer::default() }
}

/// A 1v1 under `dodge`, its fighters landed and far apart.
fn landed(dodge: DodgeRules) -> Option<Harness> {
    let s = MatchSetup {
        players: vec![player("superman"), player("shaggy")],
        rules: Some(Rules { knockouts_to_win: 99.0, duration: 420.0, stocks: false }),
        dodge,
        ..MatchSetup::default()
    };
    let mut h = harness::fresh(&s, 11)?;
    idle(&mut h, 150);
    Some(h)
}

fn idle(h: &mut Harness, n: usize) {
    for _ in 0..n {
        h.step(&[InputState::default(); 2]);
    }
}

/// The first fighter's neutral dodge, played out; its meter and invulnerability after.
fn dodge(h: &mut Harness) -> (Real, Real) {
    let mut i = [InputState::default(); 2];
    i[0].dodge = true;
    h.step(&i);
    idle(h, 60);
    let e = &h.w.fighter(h.fighter(0)).evade;
    (e.evade_count, e.evade_invuln_time)
}

fn rules(count: u8, recharge: u8) -> DodgeRules {
    DodgeRules { count, recharge, ..DodgeRules::default() }
}

#[test]
fn a_dodge_spends_the_share_of_the_meter_its_count_gives() {
    for (count, spent) in [(12, 8.3), (6, 16.6), (24, 4.15)] {
        let Some(mut h) = landed(rules(count, 0)) else { return };
        let (meter, _) = dodge(&mut h);
        assert!((meter - spent).abs() < 0.01, "{count} dodges: one spends {spent}, the meter is {meter}");
    }
    // Unlimited spends none, every dodge with its whole invulnerability.
    let Some(mut h) = landed(rules(0, 2)) else { return };
    let first = dodge(&mut h);
    for _ in 0..20 {
        assert_eq!(dodge(&mut h), first, "no limit: the meter stays empty");
    }
    assert_eq!(first.0, 0.0);
}

#[test]
fn the_refill_waits_by_its_speed_or_never_comes() {
    // The ticks after one dodge until the meter is full again (None: not in a minute).
    let refill = |recharge: u8| {
        let mut h = landed(rules(12, recharge))?;
        dodge(&mut h);
        let a = h.fighter(0);
        Some((0..3600).find(|_| {
            idle(&mut h, 1);
            h.w.fighter(a).evade.evade_count == 0.0
        }))
    };
    let Some(normal) = refill(2) else { return };
    let ticks: Vec<_> = [4, 3, 2, 1].into_iter().map(|r| refill(r).flatten()).collect();
    assert!(ticks.iter().all(Option::is_some), "every speed refills: {ticks:?}");
    assert!(ticks.windows(2).all(|p| p[0] < p[1]), "very fast, fast, normal, slow in that order: {ticks:?}");
    assert_eq!(ticks[2], normal);
    assert_eq!(refill(0), Some(None), "no refill ever comes");
}

#[test]
fn a_steady_dodge_keeps_its_invulnerability_as_the_meter_empties() {
    let run = |steady: bool| {
        let mut h = landed(DodgeRules { steady, ..rules(12, 0) })?;
        let first = dodge(&mut h).1;
        let tenth = (0..9).map(|_| dodge(&mut h).1).last()?;
        Some((first, tenth))
    };
    let Some((first, tenth)) = run(false) else { return };
    assert!(tenth < first * 0.5, "the beta's fades: {first} then {tenth}");
    let Some((first, tenth)) = run(true) else { return };
    assert!(tenth == first && first > 0.0, "steady: {first} then {tenth}");
}

#[test]
fn recharge_on_hits_gives_both_fighters_half_a_dodge() {
    let run = |on_hits: bool| {
        let mut h = landed(DodgeRules { on_hits, ..rules(12, 0) })?;
        let (a, b) = (h.fighter(0), h.fighter(1));
        h.w.fighter_mut(a).evade.evade_count = 50.0;
        h.w.fighter_mut(b).evade.evade_count = 50.0;
        mvs_sim::combat::hit::record_damage(&mut h.w, a, 5.0, Some(b));
        Some((h.w.fighter(a).evade.evade_count, h.w.fighter(b).evade.evade_count))
    };
    let Some(off) = run(false) else { return };
    assert_eq!(off, (50.0, 50.0), "off: no meter back");
    let Some((taker, dealer)) = run(true) else { return };
    assert!((taker - 45.85).abs() < 0.01 && (dealer - 45.85).abs() < 0.01, "half a dodge each: {taker}, {dealer}");
}

#[test]
fn a_steady_meter_holds_exactly_its_count() {
    for count in [4, 6, 12] {
        let Some(mut h) = landed(DodgeRules { steady: true, ..rules(count, 0) }) else { return };
        let whole = (0..count).map(|_| dodge(&mut h).1).collect::<Vec<_>>();
        assert!(whole.iter().all(|&t| t > 0.0 && t == whole[0]), "{count}: every dodge of the meter whole: {whole:?}");
        let past = dodge(&mut h).1;
        assert_eq!(past, 0.0, "{count}: the dodge past a full meter has none");
    }
}
