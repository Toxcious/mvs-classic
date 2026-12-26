//! The notifies of a montage's slot tracks follow the AnimBP's Slot nodes
//! (`fighter::anim::slot_mix` slot_notifies_pass): Finn's neutral attack loop holds his walk's footsteps in its
//! GroundMovingSlot track, which play while he moves and not while he stands. Without a store it checks nothing.

use mvs_sim::events::Event;
use mvs_sim::fighter::FighterId;
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::world::World;
use mvs_sim_trace::harness::{self, Harness};

fn finn() -> Option<(Harness, FighterId)> {
    let player = |c: &str| MatchPlayer { character: Some(c.to_owned()), ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player("finn"), player("shaggy")], ..MatchSetup::default() };
    let mut h = harness::fresh(&setup, 1)?;
    for _ in 0..60 {
        h.step(&[NO_INPUT, NO_INPUT]);
    }
    let f = h.fighter(0);
    Some((h, f))
}

/// The names of the sounds since the last call.
fn sounds(w: &mut World) -> String {
    let evs = std::mem::take(&mut w.events);
    let name = |e: &Event| if let Event::Sound { ev, .. } = *e { Some(w.names.str(ev).to_owned()) } else { None };
    evs.iter().filter_map(name).collect::<Vec<_>>().join(" ")
}

/// The footstep sounds of `ticks` ticks of Finn holding attack with the stick at `x`(tick), after the charge's start
/// (30 ticks: a step already begun may still land).
fn steps(h: &mut Harness, f: FighterId, ticks: u32, x: impl Fn(u32) -> f32) -> usize {
    let mut n = 0;
    for t in 0..ticks {
        h.step(&[InputState { attack: true, x: x(t), ..NO_INPUT }, NO_INPUT]);
        assert!(h.w.fighter(f).montages.montage.is_some(), "tick {t}: the attack is held");
        let text = sounds(&mut h.w);
        if t >= 30 {
            n += text.matches("footstep").count();
        }
    }
    n
}

#[test]
fn finns_held_neutral_steps_only_while_he_moves() {
    let Some((mut h, f)) = finn() else { return };
    assert_eq!(steps(&mut h, f, 120, |_| 0.0), 0, "standing still");
    let Some((mut h, f)) = finn() else { return };
    // (neutral when pressed, then a walk)
    assert!(steps(&mut h, f, 120, |t| if t < 20 { 0.0 } else { 0.5 }) > 0, "walking");
}
