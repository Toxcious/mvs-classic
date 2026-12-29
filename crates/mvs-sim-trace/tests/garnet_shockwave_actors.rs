//! GarnetShockwaveHitBox on a deployed Jerry (a spawned actor) and Watermelon Steven (a minion).
//! Without a store these tests check nothing.

use mvs_anim::montage::PROXY_NONE;
use mvs_sim::actors::ActorId;
use mvs_sim::actors::world_actor::WorldActorState;
use mvs_sim::chars::steven::steven_of;
use mvs_sim::chars::tom_and_jerry::jerry::{jerry_of, spawn_jerry};
use mvs_sim::events::Event;
use mvs_sim::fighter::anim::montages::start_montage;
use mvs_sim::fighter::{FighterId, active_montage_name, actor_y};
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::setup::{INPUT_OPEN_TICKS, MatchPlayer, MatchSetup, Rules, TeamStyle};
use mvs_sim::snapshot::SnapshotRing;
use mvs_sim::state::hash_of;
use mvs_sim_trace::harness::{self, Harness};

const NONE: [InputState; 2] = [NO_INPUT, NO_INPUT];

fn player(c: &str, team: u8) -> MatchPlayer {
    MatchPlayer { character: Some(c.to_owned()), team: Some(team), ..MatchPlayer::default() }
}

fn place(h: &mut Harness, f: FighterId, x: mvs_sim::Real) {
    let b = &mut h.w.fighter_mut(f).body;
    b.x = x;
    b.prev_x = x;
}

/// Garnet at x 0, Tom at x -1200 (she turns to him: the base trail runs that way), and his Jerry dropped `dx` from her
/// and left to come to rest on the floor, his own hit box off, as a player meets him.
fn world(dx: mvs_sim::Real) -> Option<(Harness, FighterId, ActorId)> {
    let setup = MatchSetup { players: vec![player("garnet", 0), player("tomandjerry", 1)], ..MatchSetup::default() };
    let mut h = harness::fresh(&setup, 1)?;
    for _ in 0..40 {
        h.step(&NONE);
    }
    let (g, tom) = (h.fighter(0), h.fighter(1));
    place(&mut h, g, 0.0);
    place(&mut h, tom, -1200.0);
    let (x, y) = (dx, actor_y(&h.w, g) + 200.0);
    let j = spawn_jerry(&mut h.w, tom, x, y, 0.0, 0.0, false, 0.0).expect("Jerry spawns");
    for _ in 0..150 {
        h.step(&NONE);
    }
    let s = jerry_of(&h.w, j).expect("he lies there");
    assert!(s.floor_attached && !s.hit_on, "at rest");
    assert_eq!(s.hp, 10.0);
    Some((h, g, j))
}

/// The ticks from the montage's start until his health fell (or he was gone), up to 120.
fn first_hit(h: &mut Harness, g: FighterId, j: ActorId) -> Option<usize> {
    let m = h.w.lit("Garnet_Attack_Ground_D_Montage");
    start_montage(&mut h.w, g, m, &PROXY_NONE, None);
    for n in 1..=120 {
        h.step(&NONE);
        let hp = jerry_of(&h.w, j).filter(|_| h.w.actors.actors.get(j).is_some_and(|a| !a.dead)).map(|s| s.hp);
        if hp.is_none_or(|hp| hp < 10.0) {
            return Some(n);
        }
    }
    None
}

#[test]
fn the_shockwave_hits_a_deployed_jerry_in_its_way() {
    let Some((mut h, g, j)) = world(-300.0) else { return };
    assert!(first_hit(&mut h, g, j).is_some(), "Jerry takes the shockwave's hit");
}

/// In the Throne Room the right trail crosses the floor seam to Steven on the elevator.
/// On Sky Arena the left trail reaches a teammate's plant at his starting position.
#[test]
fn the_shockwave_hits_enemy_steven_and_his_watermelon_once_each_and_spares_allies() {
    for allies in [false, true] {
        let (stage, seed, plant, slot) = if allies { ("m011", 1601, 0, 2) } else { ("m008", 1604, 40, 1) };
        let players = if allies {
            vec![player("garnet", 0), player("batman", 1), player("steven", 0), player("shaggy", 1)]
        } else {
            vec![player("garnet", 0), player("steven", 1)]
        };
        let idle = &[NO_INPUT; 4][..players.len()];
        let setup = MatchSetup {
            players,
            team_style: if allies { TeamStyle::TwoVsTwo } else { TeamStyle::OneVsOne },
            rules: Some(Rules { knockouts_to_win: if allies { 4.0 } else { 3.0 }, duration: 420.0, stocks: false }),
            flow: true,
            local_play: true,
            allow_hazards: true,
            ..MatchSetup::default()
        };
        let Some(mut h) = harness::fresh_on(&setup, seed, stage) else { return };
        h.w.bot_trees = Some(std::sync::Arc::new(h.w.data.bot_trees.clone()));
        let (g, s) = (h.fighter(0), h.fighter(slot));
        for _ in 1..INPUT_OPEN_TICKS {
            h.step(idle);
        }
        let slam = plant + 180;
        for t in 0..=slam {
            let mut input = [NO_INPUT; 4];
            if !allies && t < 62 {
                input[0].x = 1.0;
            }
            if !allies && t < 21 {
                input[slot].x = 1.0;
            }
            if t == plant {
                input[slot] = InputState { special: true, y: -1.0, ..NO_INPUT };
            }
            if t == slam {
                input[0] = InputState { attack: true, y: -1.0, ..NO_INPUT };
            }
            h.step(&input[..idle.len()]);
        }
        assert_eq!(active_montage_name(&h.w, g), Some(h.w.lit("Garnet_Attack_Ground_D_Montage_v3")));
        let mut ring = SnapshotRing::new(1, &h.w);
        ring.save(0, &h.w);
        let run = |h: &mut Harness| {
            let mut hits = Vec::new();
            let mut melon = None;
            let mut left_reached_ally = false;
            for tick in 1..=40 {
                h.w.events.clear();
                h.step(idle);
                if let Some(m) = steven_of(&h.w, s).unwrap().pawn.watermelon_steven {
                    melon = Some(h.w.fighter(m).id);
                    if allies {
                        let x = h.w.fighter(m).body.x;
                        left_reached_ally |= h.w.actors.actors.iter().any(|(_, a)| {
                            matches!(&a.state, WorldActorState::ShockwaveHitBox(trail) if trail.hit_on && trail.hx <= x)
                        });
                    }
                }
                for e in &h.w.events {
                    if let Event::Hit { attacker, victim, damage, .. } = e
                        && *attacker == h.w.fighter(g).id
                    {
                        hits.push((tick, *victim, *damage));
                    }
                }
            }
            if allies {
                assert!(left_reached_ally, "the left trail reached the allied Watermelon");
            }
            for id in [h.w.fighter(s).id, melon.expect("Watermelon spawned")] {
                let damage: Vec<_> = hits.iter().filter(|hit| hit.1 == id).map(|hit| hit.2).collect();
                if allies {
                    assert!(damage.is_empty(), "ally {id} took {damage:?}");
                } else {
                    assert!(damage.contains(&1.0), "electric splash on {id}");
                    assert_eq!(damage.iter().filter(|&&d| d == 5.0).count(), 1, "direct hit on {id}: {hits:?}");
                }
            }
            (hits, hash_of(&h.w))
        };
        let first = run(&mut h);
        assert!(ring.load(0, &mut h.w));
        assert_eq!(run(&mut h), first, "replay across the summon on {stage}");
    }
}
