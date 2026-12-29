//! Buff_Low_Damage_Electric (`combat::electric`), the data-only child of Buff_Damage_Electric: its imported class
//! default carries the parent's whole Damage struct with Damage 0.5, and the entry runs the parent's pulses at that
//! damage. Tree Fort's pillars allow only the first trigger. Fresh worlds, skipped without a store.

use mvs_sim::actors::ActorRef;
use mvs_sim::combat::buffs::{buff_of, spawn_buff};
use mvs_sim::fighter::common::buff_def;
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness::{self, Harness};

const NONE: [InputState; 2] = [NO_INPUT, NO_INPUT];

fn pair() -> Option<Harness> {
    let player =
        |c: &str, team| MatchPlayer { character: Some(c.to_owned()), team: Some(team), ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player("wonderwoman", 0), player("shaggy", 1)], ..MatchSetup::default() };
    let mut h = harness::fresh(&setup, 1)?;
    for _ in 0..10 {
        h.step(&NONE);
    }
    Some(h)
}

#[test]
fn the_child_default_holds_the_parents_damage_struct_at_half() {
    let Some(h) = pair() else { return };
    let ww = h.fighter(0);
    let cls = h.w.lit("Buff_Low_Damage_Electric_C");
    let d = buff_def(&h.w, ActorRef::Fighter(ww), cls).expect("Wonder Woman's data holds Buff_Low_Damage_Electric_C");
    let dmg = d.get("Damage").and_then(|v| v.as_obj()).expect("a Damage struct");
    let num = |k: &str| dmg.get(k).and_then(mvs_data::value::Value::as_f64);
    assert_eq!(num("Damage"), Some(0.5), "the child's own value");
    // the parent's members, written only in its default
    assert_eq!(dmg.get("ArmorPierce").and_then(mvs_data::value::Value::as_bool), Some(true));
    assert_eq!(num("BaseKnockBack"), Some(0.0));
    assert_eq!(num("HitStunMult"), Some(0.0));
    assert!(dmg.len() > 5, "the whole struct, not the child's one member: {:?}", dmg.keys().collect::<Vec<_>>());
    assert_eq!(d.get("DamageIntervalTimer").and_then(mvs_data::value::Value::as_f64), Some(0.8));
    assert_eq!(d.get("ChainLightningRange").and_then(mvs_data::value::Value::as_f64), Some(500.0));
}

#[test]
fn the_child_pulses_at_half_damage() {
    let Some(mut h) = pair() else { return };
    let (ww, s) = (h.fighter(0), h.fighter(1));
    let cls = h.w.lit("Buff_Low_Damage_Electric_C");
    let before = h.w.fighter(s).stats.damage;
    spawn_buff(&mut h.w, s, cls, 5.0, Some(0), Some(ww), true, Some(s)).expect("the buff spawns");
    // BeginPlay already triggered. The timer must not trigger again in this frame.
    h.step(&NONE);
    let first = h.w.fighter(s).stats.damage;
    assert!((first - before - 0.5).abs() < 1e-6, "one pulse of 0.5: {before} -> {first}");
    // the looping timer: the next Trigger 0.8 s (48 frames) after the spawn's frame (the spawn here is made between
    // two steps, so it counts from the frame before the first step)
    let mut n = 0;
    while h.w.fighter(s).stats.damage == first && n < 60 {
        h.step(&NONE);
        n += 1;
    }
    let second = h.w.fighter(s).stats.damage;
    assert!(buff_of(&h.w, s, cls).is_some(), "the buff lives");
    assert!((47..=48).contains(&n), "the second pulse after {n} steps");
    assert!((second - first - 0.5).abs() < 1e-6, "the second pulse: {first} -> {second}");
}

/// Adam strikes the right pillar from the upper floor. Below, Steven can be inside the planar
/// circle but outside the sphere. The pillar root is 345 units behind the play plane.
#[test]
fn a_tree_fort_pillar_chains_once_only_to_enemies_in_the_sphere() {
    use mvs_sim::Event;
    use mvs_sim::setup::{INPUT_OPEN_TICKS, Rules, TeamStyle};
    use mvs_sim::snapshot::SnapshotRing;
    use mvs_sim::state::hash_of;
    use mvs_sim::world::stage_actors::StageActorOwn;

    let player =
        |name: &str, team| MatchPlayer { character: Some(name.to_owned()), team: Some(team), ..MatchPlayer::default() };
    let setup = MatchSetup {
        players: vec![player("jake", 0), player("steven", 1), player("blackadam", 0), player("superman", 1)],
        team_style: TeamStyle::TwoVsTwo,
        rules: Some(Rules { knockouts_to_win: 4.0, duration: 420.0, stocks: false }),
        flow: true,
        local_play: true,
        allow_hazards: true,
        ..MatchSetup::default()
    };
    let Some(mut h) = harness::fresh_on(&setup, 2_801_740, "treehouse") else { return };
    for _ in 1..INPUT_OPEN_TICKS {
        h.step(&[NO_INPUT; 4]);
    }
    let start = h.w.clone();
    let adam = h.fighter(2);
    let hp = |w: &mvs_sim::World| {
        w.stage_run
            .as_ref()
            .unwrap()
            .actors
            .iter()
            .find_map(|a| match &a.own {
                StageActorOwn::Pillar(p) if a.x > 0.0 => Some(p.hp),
                _ => None,
            })
            .expect("right pillar")
    };
    // At rest Steven's capsule is 397 or 567 units from the root, Jake's 443.
    for (seat, stop, expected) in [(1, 1450.0, 1.0), (1, 1180.0, 0.0), (0, 1450.0, 0.0)] {
        h.w.clone_from(&start);
        let target = h.fighter(seat);
        for t in 0..104 {
            let mut inputs = [NO_INPUT; 4];
            if h.w.fighter(target).body.x < stop {
                inputs[seat].x = 1.0;
            }
            if t < 32 {
                inputs[3].x = -1.0;
            }
            if t < 66 {
                inputs[2].x = 1.0;
            } else if t == 66 {
                inputs[2].attack = true;
            }
            h.w.events.clear();
            h.step(&inputs);
        }
        assert_eq!(hp(&h.w), 15.0);
        assert_eq!(h.w.fighter(target).stats.damage, 0.0);
        let mut ring = SnapshotRing::new(1, &h.w);
        ring.save(104, &h.w);
        let mut first = None;
        for _ in 0..2 {
            assert!(ring.load(104, &mut h.w));
            let mut hits = Vec::new();
            for t in 104..=200 {
                h.w.events.clear();
                h.step(&[NO_INPUT; 4]);
                assert_eq!(hp(&h.w), 1.0);
                for e in &h.w.events {
                    if let Event::Hit { attacker, victim, damage, speed, lockout, light, .. } = *e {
                        assert_eq!(attacker, h.w.fighter(adam).id);
                        assert_eq!(victim, h.w.fighter(target).id);
                        assert!(light);
                        assert_eq!((speed, lockout), (0.0, 0.0));
                        hits.push((t, damage));
                    }
                }
            }
            assert_eq!(hits, if expected > 0.0 { vec![(104, 1.0)] } else { vec![] });
            assert_eq!(h.w.fighter(target).stats.damage, expected);
            assert_eq!(h.w.fighter(adam).stats.damage_dealt, expected);
            let hash = hash_of(&h.w);
            assert_eq!(*first.get_or_insert(hash), hash);
        }
    }
}
