//! Buff_Damage_Electric calls Trigger during BeginPlay @303 before arming the timer @340.
//! SweepBuffState @1626 adds to a live actor without running BeginPlay a second time.

use mvs_sim::combat::buffs::{buff, buff_of, remove_buff_stack, spawn_buff};
use mvs_sim::input::NO_INPUT;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness::{self, Harness};

fn player(c: &str, team: u8) -> MatchPlayer {
    MatchPlayer { character: Some(c.to_owned()), team: Some(team), ..MatchPlayer::default() }
}

fn fresh(players: Vec<MatchPlayer>) -> Option<Harness> {
    let none = vec![NO_INPUT; players.len()];
    let mut h = harness::fresh(&MatchSetup { players, ..MatchSetup::default() }, 1)?;
    for _ in 0..13 {
        h.step(&none);
    }
    Some(h)
}

#[test]
fn losing_the_last_stack_before_the_timer_pass_keeps_the_first_hit() {
    let Some(mut h) = fresh(vec![player("blackadam", 0), player("shaggy", 1)]) else { return };
    let (adam, victim) = (h.fighter(0), h.fighter(1));
    let cls = h.w.lit("Buff_Damage_Electric_C");
    let before = h.w.fighter(victim).stats.damage;
    // Black Adam's chain @4953 applies a single stack with no fixed duration.
    let first = spawn_buff(&mut h.w, victim, cls, 0.0, Some(1), Some(adam), false, Some(adam)).expect("electric");
    assert!(spawn_buff(&mut h.w, victim, cls, 0.0, Some(1), Some(adam), false, Some(adam)).is_none());
    assert_eq!(buff(&h.w, first).expect("same actor").stacks, 2.0);
    remove_buff_stack(&mut h.w, victim, cls, 2);
    assert!(buff_of(&h.w, victim, cls).is_none());
    h.step(&[NO_INPUT; 2]);
    assert_eq!(h.w.fighter(victim).stats.damage, before + 1.0, "one hit from the original application");
}

#[test]
fn the_first_pulse_uses_the_fighters_in_range_at_application() {
    let Some(mut h) = fresh(vec![player("blackadam", 0), player("shaggy", 1), player("bugs", 1)]) else { return };
    let (adam, victim, nearby) = (h.fighter(0), h.fighter(1), h.fighter(2));
    let cls = h.w.lit("Buff_Damage_Electric_C");
    let y = h.w.fighter(victim).body.y;
    for (f, x) in [(adam, -300.0), (victim, 0.0), (nearby, 300.0)] {
        let body = &mut h.w.fighter_mut(f).body;
        body.x = x;
        body.y = y;
    }
    let damage = |h: &Harness| [adam, victim, nearby].map(|f| h.w.fighter(f).stats.damage);
    let [source, worn, chained] = damage(&h);
    spawn_buff(&mut h.w, victim, cls, 0.0, Some(1), Some(adam), false, Some(adam)).expect("electric");
    assert_eq!(damage(&h), [source, worn + 1.0, chained + 1.0], "the source team is excluded");
    h.w.fighter_mut(nearby).body.x = 1100.0;
    h.step(&[NO_INPUT; 3]);
    assert_eq!(damage(&h), [source, worn + 1.0, chained + 1.0], "no second hit in the timer pass");
    for _ in 0..48 {
        h.step(&[NO_INPUT; 3]);
    }
    assert_eq!(damage(&h), [source, worn + 2.0, chained + 1.0], "the repeating pulse checks the new positions");
}

/// The gauntlets' first HitEnemy spawns three electric stacks. The fighter's original hit has
/// already dealt its own damage before the buff's dealer credits the gauntlet giver.
#[test]
fn an_electric_gauntlet_hit_credits_the_strike_and_one_pulse_to_their_own_dealers() {
    use mvs_sim::combat::{DataEnum, HitPacket, hits};
    use mvs_sim::fighter::moves::V2;

    let Some(mut h) = fresh(vec![player("blackadam", 0), player("shaggy", 0), player("bugs", 1)]) else { return };
    let (adam, striker, victim) = (h.fighter(0), h.fighter(1), h.fighter(2));
    let gauntlets = h.w.lit("Buff_AllyElectricGauntlets_C");
    let electric = h.w.lit("Buff_Damage_Electric_C");
    spawn_buff(&mut h.w, striker, gauntlets, 4.0, Some(1), Some(adam), true, Some(adam)).expect("gauntlets");
    let id = h.w.flow.tick;
    let hit = HitPacket {
        attack_id: Some(id),
        attack_decay_type: Some(DataEnum::Value(5)),
        damage: Some(5.0),
        base_knock_back: Some(100.0),
        knock_back_scaling: Some(0.0),
        ..HitPacket::default()
    };
    hits::apply_hit(&mut h.w, striker, victim, &hit, 0.0, id, mvs_sim::names::Name::NONE, V2::default(), true, None);
    let status = buff_of(&h.w, victim, electric).expect("the gauntlets applied the debuff");
    assert_eq!(buff(&h.w, status).expect("electric").stacks, 3.0);
    assert_eq!(h.w.fighter(striker).stats.damage_dealt, 5.0);
    assert_eq!(h.w.fighter(adam).stats.damage_dealt, 1.0);
    assert_eq!(h.w.fighter(victim).stats.damage, 6.0);
    h.step(&[NO_INPUT; 3]);
    assert_eq!(h.w.fighter(victim).stats.damage, 6.0);
}
