//! The port's own Parry (`mvs_sim::combat::parry`), on all match from the set-up's `parry` (the Parry row): a
//! neutral dodge early enough parries a jab, which stuns the attacker; without the rule the same dodge only dodges.

use mvs_sim::fighter::{FighterId, in_hitstun};
use mvs_sim::setup::{MatchPlayer, MatchSetup, Rules};
use mvs_sim::{InputState, Real};
use mvs_sim_trace::harness::{self, Harness};

fn player(ch: &str) -> MatchPlayer {
    MatchPlayer { bot: false, character: Some(ch.to_owned()), ..MatchPlayer::default() }
}

/// A 1v1 with Parry on (or off), its fighters landed and face to face, the second `gap` to the first's right.
fn facing(parry: bool, gap: Real) -> Option<Harness> {
    let s = MatchSetup {
        players: vec![player("superman"), player("shaggy")],
        rules: Some(Rules { knockouts_to_win: 99.0, duration: 420.0, stocks: false }),
        parry,
        ..MatchSetup::default()
    };
    let mut h = harness::fresh(&s, 11)?;
    idle(&mut h, 120);
    let (a, b) = (h.fighter(0), h.fighter(1));
    let x = h.w.fighter(a).body.x;
    h.w.fighter_mut(b).body.x = x + gap;
    h.w.fighter_mut(a).body.facing_dir = 1.0;
    h.w.fighter_mut(b).body.facing_dir = -1.0;
    idle(&mut h, 30);
    Some(h)
}

fn idle(h: &mut Harness, n: usize) {
    for _ in 0..n {
        h.step(&[InputState::default(); 2]);
    }
}

/// What a jab of the second fighter at the first, who dodges `lead` ticks after the press, comes to.
struct Exchange {
    parried: bool,
    stunned: bool,
    dodged: bool,
    damage: [Real; 2],
}

fn exchange(parry: bool, lead: usize) -> Option<Exchange> {
    let mut h = facing(parry, 110.0)?;
    let (a, b): (FighterId, FighterId) = (h.fighter(0), h.fighter(1));
    let d0 = [h.w.fighter(a).stats.damage, h.w.fighter(b).stats.damage];
    let (mut parried, mut stunned, mut dodged) = (false, false, false);
    for t in 0..90 {
        let mut i = [InputState::default(); 2];
        i[1].attack = t == 0;
        i[0].dodge = t == lead;
        h.step(&i);
        let p = &h.w.fighter(a).evade.parry;
        parried |= p.free_tick.is_some();
        stunned |= in_hitstun(&h.w, b);
        dodged |= h.w.fighter(a).evade.dodged_successfully;
    }
    let damage = [h.w.fighter(a).stats.damage - d0[0], h.w.fighter(b).stats.damage - d0[1]];
    Some(Exchange { parried, stunned, dodged, damage })
}

#[test]
fn a_neutral_dodge_early_in_its_window_parries_a_jab_and_stuns_the_attacker() {
    if facing(true, 110.0).is_none() {
        return;
    }
    let mut leads = Vec::new();
    for lead in 0..20 {
        let e = exchange(true, lead).expect("a match");
        if e.parried {
            assert!(e.stunned, "the attacker is stunned (dodge {lead} ticks after the jab)");
            assert_eq!(e.damage, [0.0, 0.0], "a parry deals no damage");
            leads.push(lead);
        }
    }
    assert!(!leads.is_empty(), "some dodge parries the jab");
    // The window is six ticks long: a few leads parry, not all of them.
    assert!(leads.len() <= 6, "parried at leads {leads:?}");
    // Without the rule the same dodges only dodge.
    for &lead in &leads {
        let e = exchange(false, lead).expect("a match");
        assert!(e.dodged && !e.parried && !e.stunned, "rule off, lead {lead}: a plain dodge");
    }
}
