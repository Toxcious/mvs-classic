//! An actor a notify spawns, its owner hit in the same frame behind the notify: the actor's BeginPlay binds the
//! owner's KnockedBack inside the owner's notify (the build's spawn), so the hit that comes after it in the frame
//! reaches the binding. The port serves the spawn behind every fighter's tick (`spawning::serve_requests`) and its
//! BeginPlay reads the owner as the request found it (`spawning::owner_at_spawn`). Each case finds the frame the
//! actor is born in, then places and times Shaggy's jab (Shaggy ticks behind the owner) so its hit lands in that
//! frame behind the owner's notify.
//! Unverified: no oracle probe of these Worlds was run here; the triage's oracle probe of Tom's lure (a hit on the
//! lure's spawn tick leaves it alive for good, hits a tick later end it) is the TS side, and the TS keeps the bug.

use mvs_anim::montage::PROXY_NONE;
use mvs_sim::World;
use mvs_sim::events::Event;
use mvs_sim::fighter::FighterId;
use mvs_sim::fighter::anim::montages::start_montage;
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness::{self, Harness};

const NONE: [InputState; 2] = [NO_INPUT, NO_INPUT];
/// The steps ahead of the owner's montage in which Shaggy's jab may start.
const PRE: usize = 20;

fn player(c: &str) -> MatchPlayer {
    MatchPlayer { character: Some(c.to_owned()), ..MatchPlayer::default() }
}

fn place(h: &mut Harness, f: FighterId, x: f32, facing: f32) {
    let b = &mut h.w.fighter_mut(f).body;
    b.x = x;
    b.prev_x = x;
    b.facing_dir = facing;
}

/// The live projectiles of class `cls`.
fn count(w: &World, cls: &str) -> usize {
    let c = w.lit(cls);
    w.actors.projectiles.iter().filter(|(_, p)| p.cls == c && !p.dead).count()
}

/// An actor of class `cls` ended in the last step (its EndPlay's DeathVFX event).
fn died(w: &World, cls: &str) -> bool {
    let c = w.lit(cls);
    w.events.iter().any(|e| matches!(e, Event::ProjectileDeath { cls, .. } if *cls == c))
}

/// A case: `who` against Shaggy, landed, facing each other; `montage` of the owner spawns `cls`.
struct Case {
    base: World,
    owner: FighterId,
    shaggy: FighterId,
    montage: &'static str,
    cls: &'static str,
    /// The step after the montage's start whose step spawns `cls`.
    born: usize,
}

fn case(who: &str, montage: &'static str, cls: &'static str) -> Option<Case> {
    let setup = MatchSetup { players: vec![player(who), player("shaggy")], ..MatchSetup::default() };
    let mut h = harness::fresh(&setup, 1)?;
    for _ in 0..10 {
        h.step(&NONE);
    }
    let (owner, shaggy) = (h.fighter(0), h.fighter(1));
    place(&mut h, owner, 0.0, 1.0);
    place(&mut h, shaggy, 400.0, -1.0);
    h.step(&NONE);
    let base = h.w.clone();
    let m = h.w.lit(montage);
    start_montage(&mut h.w, owner, m, &PROXY_NONE, None);
    for born in 1..=60 {
        h.step(&NONE);
        if count(&h.w, cls) > 0 {
            return Some(Case { base, owner, shaggy, montage, cls, born });
        }
    }
    panic!("{who}'s {montage} spawned no {cls} in 60 steps");
}

/// From the case's base, Shaggy placed `gap` in front of the owner, the owner's montage started after `PRE` steps and
/// Shaggy's jab timed so its hit lands in the actor's spawn step (the owner's knock-backs rise in that step and not
/// before, and the actor is born in it: the hit comes behind the owner's notify); the World after that step.
fn hit_on_spawn(c: &Case) -> Option<World> {
    let (o, s) = (c.owner, c.shaggy);
    let end = PRE + c.born;
    for gap in [100.0, 130.0, 160.0, 190.0, 220.0, 250.0, 280.0, 310.0, 340.0, 370.0, 400.0] {
        for jab_at in 1..end {
            let mut w = c.base.clone();
            let x = w.fighter(o).body.x + gap;
            let b = &mut w.fighter_mut(s).body;
            b.x = x;
            b.prev_x = x;
            let kb0 = w.fighter(o).attackers.knocked_back_count;
            for n in 1..=end {
                if n == PRE + 1 {
                    let m = w.lit(c.montage);
                    start_montage(&mut w, o, m, &PROXY_NONE, None);
                }
                if n == jab_at {
                    let jab = w.lit("Shaggy_NeutralAttack1_Montage");
                    start_montage(&mut w, s, jab, &PROXY_NONE, None);
                }
                w.events.clear();
                w.step(&NONE);
                let hit = w.fighter(o).attackers.knocked_back_count != kb0;
                if n < end && hit {
                    break;
                }
                if n == end && hit && (count(&w, c.cls) > 0 || died(&w, c.cls)) {
                    return Some(w);
                }
            }
        }
    }
    None
}

/// Tom hit on the tick FishingLure_C is born (the triage's oracle probe: the lure stayed for good, with no montage).
#[test]
fn toms_lure_ends_when_he_is_hit_on_its_spawn_tick() {
    let Some(c) = case("tomandjerry", "Tom_and_Jerry_Fishing_Ground_Montage", "FishingLure_C") else { return };
    let mut w = hit_on_spawn(&c).expect("a jab that lands on the lure's spawn tick");
    w.step(&NONE);
    w.step(&NONE);
    assert_eq!(count(&w, c.cls), 0, "the lure's OnOwnerKB ends it at its first tick");
}

/// Batman hit on the tick his grapple hook is born: its KnockedBack test (`grapple::owner_left`) ends it.
#[test]
fn batmans_grapple_ends_when_he_is_hit_on_its_spawn_tick() {
    let Some(c) = case("batman", "Batman_Special_F_Montage", "GrappleHookProjectileV2_C") else { return };
    let mut w = hit_on_spawn(&c).expect("a jab that lands on the hook's spawn tick");
    for _ in 0..3 {
        w.step(&NONE);
    }
    assert_eq!(count(&w, c.cls), 0, "the hook goes once its owner is knocked back");
}

/// GrappleHookProjectileV2 OnJump @6081 listens to OnIsJumping. A first jump after walking
/// off the edge broadcasts it even though the fast-fall delay's LastJumpTime stays unchanged.
#[test]
fn batmans_first_jump_in_a_fall_ends_the_grapple() {
    let Some(c) = case("batman", "Batman_Special_F_Montage", "GrappleHookProjectileV2_C") else { return };
    let mut w = c.base;
    let m = w.lit(c.montage);
    start_montage(&mut w, c.owner, m, &PROXY_NONE, None);
    for _ in 0..c.born {
        w.step(&NONE);
    }
    // Leave the hook live and clear the firing montage so the owner can jump.
    mvs_sim::fighter::anim::montages::stop_montage(&mut w, c.owner, Some(0.0), None);
    w.fighter_mut(c.owner).body.y += 600.0;
    mvs_sim::fighter::set_grounded(&mut w, c.owner, false);
    w.step(&NONE);
    assert_eq!(count(&w, c.cls), 1);
    let b = w.fighter(c.owner);
    assert!(!b.body.on_floor && b.jump.jumps == 0);
    let (start, last) = (b.jump.jump_start_time, b.jump.last_jump_time);
    let mut idle = w.clone();
    idle.step(&NONE);
    assert_eq!(count(&idle, c.cls), 1, "the hook would survive this step without the jump");

    w.step(&[InputState { jump: true, ..NO_INPUT }, NO_INPUT]);
    let b = w.fighter(c.owner);
    assert!(b.jump.jump_start_time > start && b.jump.jumps == 1);
    assert_eq!(b.jump.last_jump_time, last);
    assert_eq!(count(&w, c.cls), 0);
}
