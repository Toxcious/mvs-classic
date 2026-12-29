//! WW_EvadeProjectileBlock meets the Batarang's root capsule both before and after a hit.

use mvs_sim::World;
use mvs_sim::actors::WorldActorClass;
use mvs_sim::actors::shield_actor::shield_of;
use mvs_sim::chars::wonder_woman::state::wonder_woman;
use mvs_sim::events::{Event, UiAbilityOp};
use mvs_sim::fighter::control::has_ability_resources;
use mvs_sim::input::NO_INPUT;
use mvs_sim::setup::{INPUT_OPEN_TICKS, MatchPlayer, MatchSetup, Rules, TeamStyle};
use mvs_sim::snapshot::SnapshotRing;
use mvs_sim::state::hash_of;
use mvs_sim_trace::harness;

fn players(team: u8) -> Vec<MatchPlayer> {
    vec![
        MatchPlayer {
            character: Some("wonderwoman".into()),
            team: Some(0),
            perks: vec!["Perk_WonderWoman_ProjectileBlock".into()],
            ..MatchPlayer::default()
        },
        MatchPlayer { character: Some("batman".into()), team: Some(team), ..MatchPlayer::default() },
    ]
}

#[test]
fn the_dodge_shield_spends_its_cooldown_only_on_an_enemy_batarang() {
    for (team, through_ally) in [(1, false), (0, false), (1, true)] {
        let mut setup = MatchSetup { players: players(team), ..MatchSetup::default() };
        if through_ally {
            setup.team_style = TeamStyle::TwoVsTwo;
            setup.players.extend([0, 1].map(|t| MatchPlayer {
                character: Some("shaggy".into()),
                team: Some(t),
                ..MatchPlayer::default()
            }));
        }
        let mut inputs = vec![NO_INPUT; setup.players.len()];
        let Some(mut h) = harness::fresh(&setup, 1) else { return };
        let (ww, batman) = (h.fighter(0), h.fighter(1));
        for _ in 0..60 {
            if through_ally {
                // Run Batman's teammate into the path of the throw.
                inputs[3].x = if h.w.fighter(h.fighter(3)).body.x > 250.0 { -1.0 } else { 0.0 };
            }
            h.step(&inputs);
        }
        inputs.fill(NO_INPUT);
        for tick in 1..=52 {
            inputs[0].dodge = tick == 41;
            inputs[1].attack = tick <= 4;
            h.step(&inputs);
        }

        // At this distance the larger ThrowHitBox already reaches the shield. The root enters on its next move.
        let (id, actor) =
            h.w.actors
                .actors
                .iter()
                .find(|(_, a)| !a.dead && a.class == WorldActorClass::WWEvadeProjectileBlock)
                .expect("the neutral dodge raised the shield");
        let s = shield_of(actor).unwrap();
        let b = s.box_.unwrap();
        let (it, i) =
            h.w.actors
                .items
                .iter()
                .find(|(_, i)| !i.dead && i.box_on() && i.owner == Some(batman) && i.holder < 0 && i.vx < 0.0)
                .expect("the Batarang is incoming");
        let seq = i.seq;
        if through_ally {
            assert!(i.hit_set.contains(&h.w.fighter(h.fighter(3)).id));
            assert!(!i.thrown, "ItemActorParent @7609 clears IsThrown even on an ally");
        }
        assert_eq!(i.capsule_radius(), 72.0);
        assert!(i.x - s.x > b.hx + i.capsule_radius() && (i.y - s.y).abs() < b.hy);
        assert!(!s.inside_items.contains(&seq) && has_ability_resources(&h.w, ww, 2));

        h.step(&inputs);
        let s = h.w.actors.actors.get(id).and_then(shield_of).expect("the shield is still up");
        assert!(s.inside_items.contains(&seq), "the root entered the shield");
        let enemy = team == 1;
        assert_eq!(s.projectile_blocked, enemy);
        assert_eq!(wonder_woman(&h.w, ww).meter, if enemy { 0.2 } else { 0.0 });
        assert_eq!(has_ability_resources(&h.w, ww, 2), !enemy);
        h.step(&inputs);
        assert_eq!(h.w.actors.items.get(it).is_some_and(|i| !i.dead), !enemy);
    }
}

#[test]
fn blocking_a_spent_batarang_prevents_the_pickup_refund() {
    let setup = MatchSetup {
        players: players(1),
        rules: Some(Rules { knockouts_to_win: 3.0, duration: 420.0, stocks: false }),
        flow: true,
        local_play: true,
        allow_hazards: true,
        ..MatchSetup::default()
    };
    let Some(mut h) = harness::fresh_on(&setup, 2_800_400, "m011") else { return };
    let (ww, batman) = (h.fighter(0), h.fighter(1));
    for _ in 1..INPUT_OPEN_TICKS {
        h.step(&[NO_INPUT; 2]);
    }
    // Let the throw hit Wonder Woman, then run toward the loose item when hitstun ends.
    for tick in 0..=78 {
        let mut input = [NO_INPUT; 2];
        if tick < 20 {
            input[0].x = 1.0;
        }
        input[1].attack = tick < 4;
        h.step(&input);
    }
    assert!(h.w.fighter(ww).stats.damage > 0.0);
    let (it, item) = h.w.actors.items.iter().find(|(_, i)| !i.dead && i.owner == Some(batman)).expect("spent Batarang");
    assert!(!item.box_on() && item.holder < 0 && item.no_collision != Some(true));
    let mut ring = SnapshotRing::new(1, &h.w);
    ring.save(78, &h.w);
    let approach = |w: &mut World, dodge: i32, block_at: Option<i32>| {
        let block = block_at.is_some();
        let mut pulses = 0;
        let mut refund = 0.0;
        for tick in 79..=157 {
            let mut input = [NO_INPUT; 2];
            if tick <= dodge {
                input[0].x = 1.0;
            }
            input[0].dodge = tick == dodge;
            if (dodge + 20..dodge + 46).contains(&tick) {
                input[1].x = -1.0;
            }
            w.events.clear();
            let before = w.fighter(batman).abilities.abilities[0].cd_frames;
            w.step(&input);
            let elapsed = before - w.fighter(batman).abilities.abilities[0].cd_frames;
            if elapsed > 1.0 {
                refund += elapsed;
            }
            for event in w.events.iter() {
                if let Event::UiAbility { fighter: 0, n: 2, op: UiAbilityOp::Update { pulse: true, cd, .. } } = event {
                    assert_eq!(Some(tick), block_at);
                    assert_eq!(*cd, 5.0);
                    pulses += 1;
                }
            }
            if tick == 124 {
                // After the block's delayed destruction, before Batman can reach the pickup.
                assert_eq!(w.actors.items.get(it).is_some_and(|i| !i.dead), !block);
            }
        }
        assert_eq!(pulses, i32::from(block));
        assert_eq!(wonder_woman(w, ww).meter, if block { 0.2 } else { 0.0 });
        assert_eq!(has_ability_resources(w, ww, 2), !block);
        // Only a near miss leaves Batman the pickup, worth 67.5% of the 14 second cooldown.
        assert_eq!(refund, if block { 0.0 } else { 567.0 });
        hash_of(w)
    };
    let blocked = approach(&mut h.w, 112, Some(117));
    assert!(ring.load(78, &mut h.w));
    // Dodging at 102 reaches the capsule on the shield's last step, just before ClearShield runs.
    approach(&mut h.w, 102, Some(116));
    assert!(ring.load(78, &mut h.w));
    approach(&mut h.w, 100, None);
    assert!(ring.load(78, &mut h.w));
    assert_eq!(approach(&mut h.w, 112, Some(117)), blocked);
}
