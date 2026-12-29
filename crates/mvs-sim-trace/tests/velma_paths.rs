//! Velma's police call and arrest, beam evidence, slow grenade and carry pose.
//! Without a store the tests check nothing and say so.

use mvs_sim::chars::velma::police::call_police;
use mvs_sim::chars::velma::{police_w, velma};
use mvs_sim::combat::buffs::buff_of;
use mvs_sim::fighter::FighterId;
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::name;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness::{self, Harness};

const NONE: [InputState; 2] = [NO_INPUT, NO_INPUT];

fn player(c: &str, bot: bool) -> MatchPlayer {
    MatchPlayer { character: Some(c.to_owned()), bot, ..MatchPlayer::default() }
}

fn pair() -> Option<(Harness, FighterId, FighterId)> {
    let setup = MatchSetup { players: vec![player("velma", false), player("shaggy", true)], ..MatchSetup::default() };
    let mut h = harness::fresh(&setup, 1)?;
    for _ in 0..10 {
        h.step(&NONE);
    }
    let (v, s) = (h.fighter(0), h.fighter(1));
    Some((h, v, s))
}

/// VelmaChildBeam inherits SpawnProjectile from VelmaHealBeam. Its final blast drops one clue
/// on either Steven or Watermelon. The charging hits drop none.
#[test]
fn the_relay_drops_evidence_on_steven_and_watermelon() {
    use mvs_sim::actors::{ActorRef, WorldActorState};
    use mvs_sim::chars::steven::steven_of;
    use mvs_sim::chars::velma::evidence::{EVIDENCE_N, evidence_count};
    use mvs_sim::setup::{INPUT_OPEN_TICKS, Rules, TeamStyle};
    use mvs_sim::snapshot::SnapshotRing;
    use mvs_sim::state::hash_of;

    const FINAL: u32 = 207;
    let setup = MatchSetup {
        players: vec![player("velma", false), player("steven", false), player("shaggy", false), player("finn", false)],
        team_style: TeamStyle::TwoVsTwo,
        rules: Some(Rules { knockouts_to_win: 4.0, duration: 420.0, stocks: false }),
        flow: true,
        local_play: true,
        allow_hazards: true,
        ..MatchSetup::default()
    };
    let Some(mut h) = harness::fresh_on(&setup, 282204, "m011") else { return };
    h.w.bot_trees = Some(std::sync::Arc::new(h.w.data.bot_trees.clone()));
    let (velma, steven, shaggy) = (h.fighter(0), h.fighter(1), h.fighter(2));
    for _ in 1..INPUT_OPEN_TICKS {
        h.w.events.clear();
        h.step(&[NO_INPUT; 4]);
    }

    // Shaggy steps into Velma's beam and Finn clears the line of fire. Only Steven's plant changes.
    for plant in [false, true] {
        let mut w = h.w.clone();
        for t in 0..FINAL {
            let mut input = [NO_INPUT; 4];
            input[0].special = (95..169).contains(&t);
            if t == 0 && plant {
                input[1] = InputState { special: true, y: -1.0, ..NO_INPUT };
            }
            if (55..74).contains(&t) {
                input[1].x = 1.0;
            }
            if t < 38 {
                input[2].x = 1.0;
            }
            if t < 19 {
                input[3].x = 1.0;
            }
            w.events.clear();
            w.step(&input);
            assert!(!w.actors.actors.iter().any(|(_, a)| a.cls == EVIDENCE_N), "early clue at {t}");
        }
        let melon = steven_of(&w, steven).unwrap().pawn.watermelon_steven;
        assert_eq!(melon.is_some(), plant);
        let target = melon.unwrap_or(steven);
        let damage = w.fighter(target).stats.damage;
        let count = evidence_count(&w, velma);
        w.events.clear();
        let mut ring = SnapshotRing::new(1, &w);
        ring.save(FINAL, &w);
        // The Watermelon's controller advances on confirmed ticks and lives outside the snapshot.
        let controllers = w.pawn_ctl.clone();
        w.step(&[NO_INPUT; 4]);
        assert!(w.actors.actors.iter().any(|(_, a)| matches!(&a.state, WorldActorState::Beam(b)
            if b.holder == Some(shaggy) && !b.on && b.last_hit == Some(ActorRef::Fighter(target)))));
        assert_eq!(w.fighter(target).stats.damage - damage, 10.0);
        let owners: Vec<_> =
            w.actors.actors.iter().filter(|(_, a)| a.cls == EVIDENCE_N && !a.dead).map(|(_, a)| a.owner).collect();
        assert_eq!(owners, [velma], "plant={plant}");
        assert_eq!(evidence_count(&w, velma), count, "the clue must still be collected");
        let after = hash_of(&w);
        assert!(ring.load(FINAL, &mut w));
        w.pawn_ctl = controllers;
        w.events.clear();
        w.step(&[NO_INPUT; 4]);
        assert_eq!(hash_of(&w), after, "replay the final blast and its random draws");
    }
}

/// SpawnPoliceServer: the minion made, her flag down, the call's Delay 1 running; a second call while it runs does
/// nothing.
#[test]
fn the_call_spawns_one_police() {
    let Some((mut h, v, _)) = pair() else { return };
    call_police(&mut h.w, v);
    let m = velma(&h.w, v).police.expect("a police spawned");
    assert!(!velma(&h.w, v).allow_police_call);
    assert!(velma(&h.w, v).call.delay1 > 0);
    assert_eq!(velma(&h.w, v).call.last_spawn, Some(m));
    assert!(police_w(&mut h.w, m).target_loop);
    call_police(&mut h.w, v);
    assert_eq!(velma(&h.w, v).police, Some(m));
}

/// HandleActorCollision: the targeted enemy inside the car's body after its ArrestEnabled is arrested and held.
#[test]
fn the_targeted_enemy_inside_the_car_is_arrested() {
    let Some((mut h, v, s)) = pair() else { return };
    call_police(&mut h.w, v);
    let m = velma(&h.w, v).police.expect("a police spawned");
    let (x, y) = (h.w.fighter(m).body.x, h.w.fighter(m).body.y);
    let b = &mut h.w.fighter_mut(s).body;
    (b.x, b.prev_x, b.y, b.prev_y) = (x, x, y, y);
    let p = police_w(&mut h.w, m);
    p.targeted_enemy = Some(s);
    p.arrest_enabled = true;
    p.target_loop = false;
    h.step(&NONE);
    assert!(buff_of(&h.w, s, name!("Buff_Arrested_C")).is_some(), "the enemy is arrested");
}

/// SlowtoStunGrenade: an enemy in its Box gets Buff_SlowIntoStun with the grenade as its trap, then Buff_Ice from
/// ApplyIce after ApplyIceTime; leaving the Box ends the slow. (No match spawns the vial.)
#[test]
fn the_grenade_slows_an_enemy_into_ice() {
    use mvs_sim::chars::velma::gadgets::spawn_grenade;
    let Some((mut h, v, s)) = pair() else { return };
    let (x, y) = (h.w.fighter(s).body.x, h.w.fighter(s).body.y);
    spawn_grenade(&mut h.w, v, x, y);
    h.step(&NONE);
    assert!(buff_of(&h.w, s, name!("Buff_SlowIntoStun_C")).is_some(), "the enemy is slowed");
    for _ in 0..40 {
        h.step(&NONE);
    }
    assert!(buff_of(&h.w, s, name!("Buff_Ice_C")).is_some(), "the slow turns to ice");
    assert!(buff_of(&h.w, v, name!("Buff_SlowIntoStun_C")).is_none(), "the owner is not slowed");
    let b = &mut h.w.fighter_mut(s).body;
    (b.x, b.prev_x) = (b.x + 5000.0, b.x + 5000.0);
    h.step(&NONE);
    assert!(buff_of(&h.w, s, name!("Buff_SlowIntoStun_C")).is_none(), "leaving the box ends the slow");
}

/// Velma's pickup carry (Velma_Special_Pickup_HoldPose_Montage) through her own hit pause in bot-ffa-c: the slot
/// graph's base (CarryRun, the heaviest part, with an empty mix) stands still through the pause, where the oracle
/// showed the montage's first track (NoCarryRun) whole (`fighter/tick.rs` `paused_pose`).
#[test]
fn the_carry_run_keeps_its_pose_through_her_hit_pause() {
    let holds = |w: &mvs_sim::world::World| {
        let fi = w.fighter(w.pawns.as_ref().unwrap_or(&w.players)[1]);
        fi.hit.hitpause > 0.0
            && w.names.str(fi.anim.anim) == "Velma_Special_Pickup_CarryRun"
            && fi
                .montages
                .montage
                .as_ref()
                .is_some_and(|m| w.names.str(m.montage.name) == "Velma_Special_Pickup_HoldPose_Montage")
    };
    let Some(mut h) = harness::at_baseline_where("bot-ffa-c", 1900, holds) else { return };
    let v = h.fighter(1);
    let pose = |h: &Harness| {
        let fi = h.w.fighter(v);
        let mix: Vec<_> = velma(&h.w, v).pawn.slot_mix.slot_mix.iter().map(|m| (m.anim, m.time, m.w)).collect();
        (fi.anim.anim, fi.anim.anim_time, mix)
    };
    let before = pose(&h);
    assert_eq!(before.0, h.w.lit("Velma_Special_Pickup_CarryRun"));
    let mut paused = 0;
    while h.w.fighter(v).hit.hitpause > 0.0 {
        h.step_recorded();
        if h.w.fighter(v).hit.hitpause > 0.0 {
            assert_eq!(pose(&h), before, "tick {}: the pose moved in the pause", h.w.flow.tick);
            paused += 1;
        }
    }
    assert!(paused >= 5, "a pause of {paused} ticks");
}
