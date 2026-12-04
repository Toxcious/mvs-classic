//! A spawned actor's hit opens the hit-gated windows of the move that spawned it (CurrentAttackHitCondition reads the
//! fighter's LandedAttackIDs for the current attack, which the actor's hit fills): Wonder Woman's down attack
//! (WonderWoman_ChargeBracer_Montage) hits through WonderWoman_MeterBracerClash, and a jump pressed each tick takes her
//! out of the montage at about f87, not at the end of its window (f104.4, when only a melee hit set the flag).

use mvs_anim::montage::PROXY_NONE;
use mvs_sim::fighter::FighterId;
use mvs_sim::fighter::anim::montages::start_montage;
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness::{self, Harness};

const MONTAGE: &str = "WonderWoman_ChargeBracer_Montage";

fn player(c: &str, bot: bool) -> MatchPlayer {
    MatchPlayer { character: Some(c.to_owned()), bot, ..MatchPlayer::default() }
}

fn in_montage(h: &Harness, f: FighterId) -> bool {
    h.w.fighter(f).montages.montage.as_ref().is_some_and(|m| h.w.names.str(m.montage.name) == MONTAGE)
}

/// Ticks from the montage's start to its end (or 400), the jump pressed every other tick; None without a store.
fn run(jump: bool) -> Option<(usize, bool)> {
    let setup =
        MatchSetup { players: vec![player("wonderwoman", false), player("shaggy", true)], ..MatchSetup::default() };
    let mut h = harness::fresh(&setup, 1)?;
    let (ww, bot) = (h.fighter(0), h.fighter(1));
    for _ in 0..10 {
        h.step(&[NO_INPUT, NO_INPUT]);
    }
    let x = h.w.fighter(ww).body.x;
    let b = &mut h.w.fighter_mut(bot).body;
    b.x = x + 120.0;
    b.prev_x = b.x;
    let m = h.w.lit(MONTAGE);
    start_montage(&mut h.w, ww, m, &PROXY_NONE, None);
    let mut landed = false;
    for n in 1..=400 {
        // a press needs its release between: jump on the odd ticks
        h.step(&[InputState { jump: jump && n % 2 == 1, ..InputState::default() }, NO_INPUT]);
        let d = &h.w.fighter(ww).decay;
        landed |= d.landed_attack_ids.contains(&d.attack_count);
        if !in_montage(&h, ww) {
            return Some((n, landed));
        }
    }
    Some((400, landed))
}

#[test]
fn a_bracer_clash_hit_opens_the_jump_window() {
    let (Some((held, landed)), Some((pressed, _))) = (run(false), run(true)) else { return };
    assert!(landed, "the clash hits the bot");
    // the montage jumps to its release at once (no charge held) and the hit lands at 1.35 s; the window of a jump
    // opens at f86.6 (1.443 s): the montage is at 1.47 s (f88) on tick 31, the first odd one past it
    assert!(pressed <= 33, "the jump leaves at the window's start: tick {pressed}");
    assert!(held > 60, "without it the montage runs on: tick {held}");
}
