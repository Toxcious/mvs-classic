//! Snowball Effect (Buff_CullTheWeak): the port gives the buff Buff_PaintedTarget's base DealtDamageMods (DamageMod 1,
//! Multiply), so a hit on the fighter with the most damage deals 10% more a stack, as the perk's Description says; the
//! build's data leaves the perk inert (`combat/perks/marks.rs`). Without a store it checks nothing.

use mvs_sim::actors::ActorRef;
use mvs_sim::combat::HitPacket;
use mvs_sim::combat::buffs::{apply_dealt_damage_mods, spawn_buff};
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness::{self, Harness};

const NONE: [InputState; 2] = [NO_INPUT, NO_INPUT];
const CULL: &str = "Buff_CullTheWeak_C";

fn match_of_two() -> Option<Harness> {
    let player =
        |c: &str, team| MatchPlayer { character: Some(c.to_owned()), team: Some(team), ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player("shaggy", 0), player("shaggy", 1)], ..MatchSetup::default() };
    let mut h = harness::fresh(&setup, 1)?;
    for _ in 0..10 {
        h.step(&NONE);
    }
    Some(h)
}

/// The damage of a 10-damage hit from fighter 0, holding the buff at `stacks`, on fighter 1, with the two fighters'
/// damage `mine` and `theirs`.
fn hit_damage(stacks: i32, mine: f32, theirs: f32) -> Option<f32> {
    let mut h = match_of_two()?;
    let (me, them) = (h.fighter(0), h.fighter(1));
    let w = &mut h.w;
    let cls = w.lit(CULL);
    spawn_buff(w, me, cls, -1.0, Some(stacks), Some(me), false, Some(me)).expect("the perk's buff spawns");
    w.fighter_mut(me).stats.damage = mine;
    w.fighter_mut(them).stats.damage = theirs;
    let p = HitPacket { damage: Some(10.0), ..HitPacket::default() };
    let out = apply_dealt_damage_mods(w, me, ActorRef::Fighter(them), &p, true);
    Some(out.damage.expect("the hit keeps its damage"))
}

#[test]
fn the_most_damaged_takes_ten_percent_more_a_stack() {
    let Some(one) = hit_damage(1, 0.0, 50.0) else { return };
    assert!((one - 11.0).abs() < 1e-4, "one stack: {one}");
    let two = hit_damage(2, 0.0, 50.0).expect("store");
    assert!((two - 12.0).abs() < 1e-4, "two stacks: {two}");
}

#[test]
fn a_victim_without_the_most_damage_takes_the_hit_as_it_is() {
    let Some(d) = hit_damage(1, 50.0, 20.0) else { return };
    assert!((d - 10.0).abs() < 1e-4, "less damaged victim: {d}");
    let tie = hit_damage(1, 30.0, 30.0).expect("store");
    assert!((tie - 10.0).abs() < 1e-4, "a tie refuses: {tie}");
}
