//! TimeUp's own note of how a level 1v1 was decided (`world/flow.rs`), at the timer's end of the baseline match that
//! runs out. Without a store or the baseline it checks nothing.

use mvs_sim::events::{Event, Tiebreak};
use mvs_sim_trace::harness;

/// The tiebreak of the match's TimeUp with this score and these damages set on the frame before it.
fn at_time_up(score: [f32; 2], damage: [f32; 2]) -> Option<Option<Tiebreak>> {
    let name = "m6-timeout";
    let time_up = |w: &mvs_sim::World| {
        let w = &mut w.clone();
        w.step(&[Default::default(), Default::default()]);
        w.events.iter().any(|e| matches!(e, Event::TimeUp { .. }))
    };
    let mut h = harness::at_baseline_where(name, 0, |w| w.flow.match_started && time_up(w))?;
    h.w.flow.team_knockouts = score.to_vec();
    for (n, d) in damage.into_iter().enumerate() {
        let f = h.fighter(n);
        h.w.fighter_mut(f).stats.damage = d;
    }
    h.step_recorded();
    let e = h.w.events.iter().find_map(|e| if let Event::TimeUp { tiebreak } = *e { Some(tiebreak) } else { None });
    Some(e.expect("the clock ran out"))
}

#[test]
fn a_level_duel_names_what_decided_it() {
    let Some(level) = at_time_up([1.0, 1.0], [40.0, 12.0]) else { return };
    assert_eq!(level, Some(Tiebreak::LowerDamage));
    assert_eq!(at_time_up([1.0, 1.0], [30.0, 30.0]), Some(Some(Tiebreak::TeamOrder)));
    assert_eq!(at_time_up([2.0, 1.0], [40.0, 12.0]), Some(None));
}
