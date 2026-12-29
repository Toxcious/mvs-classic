//! Knockout and respawn behavior, including the fate of attached actors.

use mvs_sim::Event;
use mvs_sim::chars::arya::knife::{attached_to, listed_knife};
use mvs_sim::chars::creature::state::{get_tether_info, reindog};
use mvs_sim::fighter::control::pick_attack;
use mvs_sim::fighter::{FighterId, active_montage_name, actor_y, moves::recall_move};
use mvs_sim::input::{Btn, Dir, InputState, NO_INPUT};
use mvs_sim::setup::{INPUT_OPEN_TICKS, MatchPlayer, MatchSetup, Rules, TeamStyle};
use mvs_sim::snapshot::SnapshotRing;
use mvs_sim::state::hash_of;
use mvs_sim_trace::harness::{self, Harness};

const SIDE: InputState = InputState { x: 1.0, special: true, ..NO_INPUT };

fn player(character: &str, team: u8) -> MatchPlayer {
    MatchPlayer { character: Some(character.to_owned()), team: Some(team), ..MatchPlayer::default() }
}

fn ring_out(h: &mut Harness, f: FighterId) {
    let y = actor_y(&h.w, f);
    let far = h.w.stage.blast_outer.right + 500.0;
    recall_move(&mut h.w, f, far, y);
    let count = h.w.players.len();
    h.step(&[NO_INPUT; 4][..count]);
    assert!(h.w.fighter(f).life.dead > 0.0);
}

/// OnExitedArena @493 destroys the dagger before the next input can choose the dash.
/// Arya still has her cooldown attack on that input.
#[test]
fn arya_cannot_dash_to_a_fighter_who_just_rang_out() {
    for team in [1, 0] {
        let setup = MatchSetup {
            team_style: TeamStyle::TwoVsTwo,
            players: vec![player("arya", 0), player("shaggy", team), player("batman", 1 - team), player("superman", 1)],
            rules: Some(Rules { knockouts_to_win: 4.0, duration: 420.0, stocks: false }),
            ..MatchSetup::default()
        };
        let Some(mut h) = harness::fresh(&setup, 1) else { return };
        for _ in 0..150 {
            h.step(&[NO_INPUT; 4]);
        }
        let (arya, mark, other) = (h.fighter(0), h.fighter(1), h.fighter(3));
        for (f, x) in [(arya, -300.0), (mark, 200.0), (h.fighter(2), -1000.0), (other, 1000.0)] {
            let b = &mut h.w.fighter_mut(f).body;
            b.x = x;
            b.prev_x = x;
        }
        h.step(&[SIDE, NO_INPUT, NO_INPUT, NO_INPUT]);
        for _ in 0..60 {
            h.step(&[NO_INPUT; 4]);
        }
        let id = listed_knife(&h.w, arya).expect("live dagger");
        assert_eq!(attached_to(h.w.actors.projectiles.get(id).expect("dagger")), Some(mark));

        ring_out(&mut h, other);
        assert_eq!(listed_knife(&h.w, arya), Some(id));
        let dash = pick_attack(&mut h.w, arya, Btn::Special, Dir::Fwd, Dir::Fwd, None).expect("dagger dash");
        assert_eq!(h.w.names.str(dash.montage), "Arya_MoveToEnemy_montage");

        ring_out(&mut h, mark);
        h.step(&[SIDE, NO_INPUT, NO_INPUT, NO_INPUT]);
        let next = active_montage_name(&h.w, arya).expect("side special");
        assert_eq!(h.w.names.str(next), "Arya_Attack_Special_Forward_Montage2", "target team {team}");
        assert!(listed_knife(&h.w, arya).is_none());
    }
}

/// An instant respawn is owed on the next step. A zero countdown would leave the pawn outside the arena.
#[test]
fn room_respawn_delay_and_protection() {
    for (delay, protection, dead, protected) in [(0, 0, 120_u16, 92_u16), (1, 1, 1, 0), (2, 4, 60, 180)] {
        let setup = MatchSetup {
            team_style: TeamStyle::TwoVsTwo,
            players: ["shaggy", "batman", "superman", "arya"]
                .map(|ch| MatchPlayer { character: Some(ch.to_owned()), ..MatchPlayer::default() })
                .to_vec(),
            rules: Some(Rules { knockouts_to_win: 4.0, duration: 420.0, stocks: false }),
            physics: mvs_mutators::Physics {
                respawn_delay: delay,
                respawn_protection: protection,
                ..Default::default()
            },
            ..MatchSetup::default()
        };
        let Some(mut h) = harness::fresh(&setup, 1) else { return };
        for _ in 0..150 {
            h.step(&[NO_INPUT; 4]);
        }
        if delay == 0 {
            let mut missing = setup.clone();
            missing.physics.random_fighter = true;
            let err = mvs_sim::World::new(h.w.data.clone(), 1, &missing).expect_err("missing fighters must fail bind");
            assert_eq!(err.asset, "MatchSetup.physics.random_fighter");
        }
        // A setup without the intro never ran IntroCameraAll.
        for f in h.w.players.clone() {
            h.w.fighter_mut(f).vis.on_camera = true;
        }
        let f = h.fighter(0);
        ring_out(&mut h, f);
        assert_eq!(h.w.fighter(f).life.dead, mvs_sim::Real::from(dead));
        for _ in 0..dead {
            h.step(&[NO_INPUT; 4]);
        }
        assert_eq!(h.w.fighter(f).life.dead, 0.0);
        assert_eq!(h.w.fighter(f).invuln.invuln, mvs_sim::Real::from(protected));
        for _ in 0..2 {
            h.step(&[NO_INPUT; 4]);
        }
        assert_eq!(h.w.fighter(f).invuln.has_spawn_invuln, protected > 0);
        for _ in 2..protected {
            h.step(&[NO_INPUT; 4]);
        }
        assert_eq!(h.w.fighter(f).invuln.invuln_count, 0);
        assert!(!h.w.fighter(f).invuln.has_spawn_invuln);
        if delay == 1 {
            for _ in 2..35 {
                h.step(&[NO_INPUT; 4]);
            }
            assert!(h.w.fighter(f).vis.on_camera);
        }
    }
}

/// A fresh pawn keeps the player's score, team, health rules and stock count.
/// Replaying the same knockouts picks the same cast and reuses the same slots.
#[test]
fn room_random_fighter_repeated_respawns_rewind() {
    use mvs_sim::state::hash_of;
    use mvs_sim::world::{flow, reset};

    let setup = MatchSetup {
        team_style: TeamStyle::TwoVsTwo,
        players: ["shaggy", "batman", "superman", "arya"]
            .map(|ch| MatchPlayer { character: Some(ch.to_owned()), ..MatchPlayer::default() })
            .to_vec(),
        rules: Some(Rules { knockouts_to_win: 10.0, duration: 420.0, stocks: true }),
        physics: mvs_mutators::Physics {
            random_fighter: true,
            respawn_delay: 1,
            starting_damage: 25,
            ..Default::default()
        },
        ..MatchSetup::default()
    };
    let roster: Vec<_> = reset::respawn_roster().collect();
    assert_eq!(roster.len(), 23);
    assert!(!roster.contains(&mvs_sim::chars::velma::police::POLICE_DATA));
    let Some(mut h) = harness::fresh(&setup, 13) else { return };
    for key in &roster {
        assert!(h.w.data.chars.contains_key(*key), "missing respawn fighter {key}");
    }
    for _ in 0..150 {
        h.step(&[NO_INPUT; 4]);
    }
    // Keep an attached dagger live across the first throw out. Its callback must
    // finish on its owner, never on a new pawn with a different character.
    let arya = h.fighter(3);
    for (f, x) in [(arya, -300.0), (h.fighter(0), 200.0), (h.fighter(2), -1000.0), (h.fighter(1), 1000.0)] {
        let b = &mut h.w.fighter_mut(f).body;
        b.x = x;
        b.prev_x = x;
    }
    h.step(&[NO_INPUT, NO_INPUT, NO_INPUT, SIDE]);
    for _ in 0..60 {
        h.step(&[NO_INPUT; 4]);
    }
    let dagger = listed_knife(&h.w, arya).expect("live dagger");
    let initial = h.fighter(0);
    h.w.fighter_mut(initial).stats.ring_outs = 2;
    let snapshot = h.w.clone();
    let run = |h: &mut Harness| {
        ring_out(h, arya);
        h.step(&[NO_INPUT; 4]);
        assert_ne!(h.fighter(3), arya);
        assert!(h.w.actors.projectiles.get(dagger).is_none_or(|p| p.dead));
        for lost in 1..=6 {
            let old = h.fighter(0);
            let team = h.w.fighter(old).team.team;
            ring_out(h, old);
            h.step(&[NO_INPUT; 4]);
            let current = h.fighter(0);
            let pawn = h.w.fighter(current);
            assert_ne!(pawn.ch, h.w.fighter(old).ch);
            assert_eq!(pawn.id, 0);
            assert_eq!(pawn.team.team, team);
            assert_eq!(pawn.stats.kos, lost);
            assert_eq!(pawn.stats.ring_outs, 2);
            assert_eq!(pawn.stats.damage, 25.0);
            assert_eq!(h.w.flow.stocks.as_ref().unwrap()[0], 10 - lost);
            assert_eq!(flow::player_attacker(&h.w, Some(old)), Some(current));
            let key = h.w.names.str(pawn.ch);
            assert!(roster.contains(&key));
            let original = setup.players.iter().position(|p| p.character.as_deref() == Some(key));
            assert_eq!(reset::cast_slot(&h.w, 0), original);
            assert!(!h.w.all_ids().contains(&old));
            let mut used = Vec::new();
            for (_, character) in h.w.fighters.iter().filter(|(_, c)| c.id == 0) {
                assert!(!used.contains(&character.base_ch));
                used.push(character.base_ch);
            }
            for _ in 0..90 {
                h.step(&[NO_INPUT; 4]);
            }
        }
        hash_of(&h.w)
    };
    let expected = run(&mut h);
    h.w.clone_from(&snapshot);
    assert_eq!(run(&mut h), expected);
}

#[test]
fn room_random_fighter_keeps_a_delayed_hits_player_rules_and_credit() {
    let p = mvs_mutators::Physics { random_fighter: true, respawn_delay: 1, ..Default::default() };
    // A mirror 1v1 must also draw outside the starting pair. There is no
    // original loadout for the new character, so use its default taunts.
    let setup = MatchSetup {
        team_style: TeamStyle::OneVsOne,
        players: vec![MatchPlayer { character: Some("shaggy".to_owned()), ..MatchPlayer::default() }; 2],
        rules: Some(Rules { knockouts_to_win: 4.0, duration: 420.0, stocks: false }),
        physics: p.with_scope(5, 0, mvs_mutators::Physics { damage: 150, ..p }),
        ..MatchSetup::default()
    };
    let Some(mut h) = harness::fresh(&setup, 17) else { return };
    for _ in 0..150 {
        h.step(&[NO_INPUT; 2]);
    }
    let (old, victim) = (h.fighter(0), h.fighter(1));
    ring_out(&mut h, old);
    h.step(&[NO_INPUT; 2]);
    let current = h.fighter(0);
    assert_ne!(old, current);
    assert_ne!(h.w.names.str(h.w.fighter(current).ch), "shaggy");
    assert_eq!(mvs_sim::world::reset::cast_slot(&h.w, 0), None);
    assert!(h.w.fighter(current).anim.taunt_slots.is_some());
    let dealt = mvs_sim::combat::hit::apply_direct_damage(&mut h.w, victim, 10.0, Some(old));
    assert_eq!(dealt, 15.0);
    assert_eq!(h.w.fighter(current).stats.damage_dealt, dealt);
    assert_eq!(h.w.fighter(old).stats.damage_dealt, 0.0);
}

/// TetherProjectile @1097 binds Rick's exit. A late end lets the pull delay Reindog's next attack.
#[test]
fn reindog_cannot_pull_an_ally_who_just_rang_out() {
    let setup = MatchSetup {
        team_style: TeamStyle::TwoVsTwo,
        players: vec![player("creature", 0), player("taz", 1), player("rick", 0), player("finn", 1)],
        rules: Some(Rules { knockouts_to_win: 4.0, duration: 420.0, stocks: false }),
        flow: true,
        local_play: true,
        allow_hazards: true,
        ..MatchSetup::default()
    };
    let Some(mut h) = harness::fresh_on(&setup, 2_810_010, "m011") else { return };
    let (dog, taz, rick) = (h.fighter(0), h.fighter(1), h.fighter(2));
    for _ in 1..INPUT_OPEN_TICKS {
        h.step(&[NO_INPUT; 4]);
    }
    // Reindog turns left and casts. Rick runs off the ledge while Taz closes in.
    for t in 0..106 {
        let mut keys = [NO_INPUT; 4];
        if t < 4 {
            keys[0].x = -1.0;
        }
        keys[0].special = t == 6;
        if (18..92).contains(&t) {
            keys[2].x = -1.0;
        }
        if (50..101).contains(&t) {
            keys[1].x = -1.0;
        }
        h.step(&keys);
    }
    assert!(get_tether_info(&h.w, dog).attached_to_ally);
    let mut ring = SnapshotRing::new(1, &h.w);
    ring.save(105, &h.w);
    let play = |h: &mut Harness| {
        h.w.events.clear();
        h.step(&[NO_INPUT; 4]);
        assert!(h.w.fighter(rick).life.dead > 0.0);
        assert!(reindog(&h.w, dog).tether.is_none());
        let end = h.w.lit("sfx_cha_reindog_tether_end");
        assert_eq!(h.w.events.iter().filter(|e| matches!(e, Event::Sound { ev, .. } if *ev == end)).count(), 1);
        h.step(&[InputState { special: true, ..NO_INPUT }, NO_INPUT, NO_INPUT, NO_INPUT]);
        assert!(h.w.fighter(rick).moves.pull.is_none());
        for _ in 108..110 {
            h.step(&[NO_INPUT; 4]);
        }
        h.step(&[InputState { x: 1.0, attack: true, ..NO_INPUT }, NO_INPUT, NO_INPUT, NO_INPUT]);
        let attack = active_montage_name(&h.w, dog).expect("attack at 110");
        assert_eq!(h.w.names.str(attack), "Creature_Attack_N_01_Montage");
        for _ in 111..120 {
            h.step(&[NO_INPUT; 4]);
        }
        assert_eq!(h.w.fighter(taz).stats.damage, 0.0);
        h.step(&[NO_INPUT; 4]);
        assert!(h.w.fighter(taz).stats.damage > 0.0, "Reindog hits Taz at 120");
        (hash_of(&h.w), h.w.events.clone())
    };
    let first = play(&mut h);
    assert!(ring.load(105, &mut h.w));
    assert_eq!(play(&mut h), first);
}
