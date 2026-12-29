//! Projectiles that bind a fighter's OnExitedArena must end before the next move selection.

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
    h.step(&[NO_INPUT; 4]);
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
