//! HarleyBomb and HarleyJackInTheBox met by an enemy projectile's hit body: the clank of pfgDoDamage @20004 and its hit
//! back (Handle Projectile Clank @582: each class's own packet), the bomb's queued Detonate Server (HarleyBomb
//! @6382-6408, @8956-9052), the two as the dealer, the bomb blocked by a shield (Blocked @5114, its blast sparing
//! the blocker), and a thrown bomb's PlayerAttachCollision. On fresh Worlds; without a store they check nothing.
//! Unverified: no oracle probe exists; the asserts are the build's graphs and data.

use std::sync::Arc;

use mvs_data::value::Props;
use mvs_sim::actors::world_actor::WorldActorState;
use mvs_sim::actors::{ActorId, ActorRef, ProjectileId};
use mvs_sim::chars::harley::actors::JackBox;
use mvs_sim::chars::harley::bomb::Bomb;
use mvs_sim::chars::steven::{steven_of, watermelon};
use mvs_sim::combat::hits::{DamageCall, do_damage};
use mvs_sim::events::{Event, NotifyRef};
use mvs_sim::fighter::match_side::{Foreign, SpawnRequest};
use mvs_sim::fighter::moves::V2;
use mvs_sim::input::NO_INPUT;
use mvs_sim::names::Name;
use mvs_sim::setup::{INPUT_OPEN_TICKS, MatchPlayer, MatchSetup, Rules};
use mvs_sim::snapshot::SnapshotRing;
use mvs_sim::state::hash_of;
use mvs_sim::world::capsules_in_sphere;
use mvs_sim::world::spawning::{comp_spawn_projectile, spawn_world_actor};
use mvs_sim_trace::harness::{self, Harness};

const BOMB: &str = "HarleyBomb_C";
const JACK: &str = "HarleyJackInTheBox_C";
/// ProjectileAttackType.
const NORMAL: i32 = 0;
const HEAVY: i32 = 1;
const LIGHT: i32 = 2;

/// Harley on team 0, Shaggy on `team` (a third fighter keeps the match going), ten ticks in, and Harley's `cls` high
/// above her, a bomb held in place.
fn harley(cls: &str, team: u8) -> Option<(Harness, ActorId, V2)> {
    let p = |c: &str, t| MatchPlayer { character: Some(c.to_owned()), team: Some(t), ..MatchPlayer::default() };
    let players = vec![p("harley", 0), p("shaggy", team), p("shaggy", 1)];
    let mut h = harness::fresh(&MatchSetup { players, ..MatchSetup::default() }, 1)?;
    for _ in 0..10 {
        step(&mut h);
    }
    let f = h.fighter(0);
    let b = &h.w.fighter(f).body;
    let at = V2 { x: b.x, y: b.y + 800.0 };
    let r = SpawnRequest {
        cls: h.w.lit(cls),
        n: NotifyRef { montage: Name::NONE, index: 0 },
        attack_id: h.w.fighter(f).decay.attack_count,
        foreign: Foreign::None,
        copy: None,
        charge: None,
        aim: None,
        props: Some(Arc::new(Props::new())),
        instigator: None,
        origin: Some(V2 { x: at.x, y: at.y }),
    };
    let id = spawn_world_actor(&mut h.w, f, &r).expect("the actor spawns");
    let place = match &mut h.w.actors.actors.get_mut(id).expect("it lives").state {
        WorldActorState::HarleyBomb(b) => {
            (b.x, b.y, b.state) = (at.x, at.y, 1);
            at
        }
        // (it spawns at Harley's feet, where a shot would hit her; it never moves. The middle of its HurtBox)
        WorldActorState::JackBox(j) => {
            (j.x, j.y, j.grounded) = (at.x, at.y, false);
            V2 { x: j.x, y: j.y + 60.0 }
        }
        _ => panic!("not Harley's"),
    };
    Some((h, id, place))
}

fn step(h: &mut Harness) {
    h.step(&[NO_INPUT; 3]);
}

fn bomb(h: &Harness, id: ActorId) -> &Bomb {
    match &h.w.actors.actors.get(id).expect("the bomb").state {
        WorldActorState::HarleyBomb(b) => b,
        _ => panic!("no bomb"),
    }
}

fn jack(h: &Harness, id: ActorId) -> &JackBox {
    match &h.w.actors.actors.get(id).expect("the box").state {
        WorldActorState::JackBox(j) => j,
        _ => panic!("no jack-in-the-box"),
    }
}

fn gone(h: &Harness, id: ActorId) -> bool {
    h.w.actors.actors.get(id).is_none_or(|a| a.dead)
}

fn shot_gone(h: &Harness, id: ProjectileId) -> bool {
    h.w.actors.projectiles.get(id).is_none_or(|p| p.dead)
}

/// Fighter 1's sandwich (CanProjectileClank and TakesDamage) at rest at `at`: 5 damage, its hit box on or off, its
/// attack type and DestroyProjectiles as given. It spawns far off: its hit box deals inside the spawn, with the class's
/// own DestroyProjectiles (true).
fn shot(h: &mut Harness, at: &V2, on: bool, attack_type: i32, destroys: bool) -> ProjectileId {
    let (f, cls) = (h.fighter(1), h.w.lit("ShaggySandwichProjectile_C"));
    let id = comp_spawn_projectile(&mut h.w, f, cls, at.x + 1500.0, at.y, [Some(0.0); 3], 0.0, 0.0, None);
    let id = id.expect("it spawns");
    let p = h.w.actors.projectiles.get_mut(id).expect("it lives");
    (p.x, p.y, p.hit_on, p.hit_var, p.attack_type) = (at.x, at.y, on, on, attack_type);
    (p.vx, p.vy) = (0.0, 0.0);
    p.hit.damage = Some(5.0);
    p.hit.destroy_projectiles = Some(destroys);
    id
}

#[test]
fn an_enemy_shot_clanks_with_the_bomb() {
    let Some((mut h, id, at)) = harley(BOMB, 1) else { return };
    let s = shot(&mut h, &at, true, NORMAL, false);
    step(&mut h);
    assert!(gone(&h, id), "ReceiveAnyDamage of the clank's hit: Detonate Server");
    assert!(shot_gone(&h, s), "the bomb's ProjectileClankHitbox (Damage 1) on the shot");
}

#[test]
fn a_shot_that_does_not_clank_leaves_the_bomb() {
    for (team, on) in [(0, true), (1, false)] {
        let Some((mut h, id, at)) = harley(BOMB, team) else { return };
        let s = shot(&mut h, &at, on, NORMAL, false);
        step(&mut h);
        assert!(!gone(&h, id), "team {team}, its hit box {on}");
        assert!(!shot_gone(&h, s));
        assert!(!bomb(&h, id).clanking && !bomb(&h, id).queue_destroy);
    }
}

/// A call with HitBoxOn? off and no DestroyProjectiles: no clank, so @19122 and no damage; with it, damage alone.
#[test]
fn a_shot_that_cannot_clank_needs_destroy_projectiles_on_the_bomb() {
    for destroys in [false, true] {
        let Some((mut h, id, at)) = harley(BOMB, 1) else { return };
        let s = shot(&mut h, &at, false, NORMAL, destroys);
        let hit = h.w.actors.projectiles.get(s).expect("it lives").hit.clone();
        let call = DamageCall { hit_box: false, comp: None, clank: false, rows: None };
        let got = do_damage(&mut h.w, ActorRef::Projectile(s), ActorRef::Actor(id), &hit, &call);
        assert_eq!((got, gone(&h, id)), (destroys, destroys));
    }
}

/// Handle Projectile Clank's types: a Light shot deals a Normal bomb nothing, so the bomb stays with its flags down;
/// the bomb's hit back destroys the shot.
#[test]
fn a_light_shot_breaks_on_the_bomb() {
    let Some((mut h, id, at)) = harley(BOMB, 1) else { return };
    let s = shot(&mut h, &at, true, LIGHT, false);
    step(&mut h);
    assert!(!gone(&h, id), "Light against Normal: Damage 0");
    assert!(!bomb(&h, id).clanking && !bomb(&h, id).queue_destroy);
    assert!(shot_gone(&h, s));
}

/// Detonate's pfgDoDamage @3879 as the dealer of the clank: the shot's hit back is dealt on the bomb, which lives
/// through its blast, so the shot's DestroyOnHitProjectile takes it even where its type takes no Normal damage.
#[test]
fn the_bombs_blast_clanks_with_an_enemy_shot() {
    for ty in [NORMAL, HEAVY] {
        let Some((mut h, id, at)) = harley(BOMB, 1) else { return };
        let s = shot(&mut h, &V2 { x: at.x + 100.0, y: at.y }, true, ty, false);
        let mvs_sim::registry::ActorHooks::World(k) =
            mvs_sim::actors::world_actor::actor_entry(&h.w, ActorRef::Actor(id)).expect("the bomb's entry").hooks
        else {
            panic!("a world actor kind")
        };
        (k.activate.expect("Detonate Server"))(&mut h.w, id);
        assert!(gone(&h, id));
        assert!(bomb(&h, id).queue_destroy, "the hit back while IsProjectileClanking: type {ty}");
        assert!(!bomb(&h, id).clanking);
        assert!(shot_gone(&h, s), "type {ty}");
    }
}

/// Ticks until IsActive, with no shot near.
fn arm(h: &mut Harness, id: ActorId) {
    let mut n = 0;
    while !jack(h, id).active {
        step(h);
        n += 1;
        assert!(n < 240, "ActivateHitbox");
    }
}

/// Before ActivateHitbox IsActive is false: no clank, so DamageAndLaunch needs DestroyProjectiles.
#[test]
fn an_unarmed_box_is_set_off_only_with_destroy_projectiles() {
    for destroys in [false, true] {
        let Some((mut h, id, at)) = harley(JACK, 1) else { return };
        let s = shot(&mut h, &at, true, NORMAL, destroys);
        step(&mut h);
        assert_eq!(jack(&h, id).exploded, destroys, "DestroyProjectiles {destroys}");
        // (no hit back; a Hit on a Normal SpawnedActorParent is DestroyOnHitProjectile's)
        assert_eq!(shot_gone(&h, s), destroys);
    }
}

#[test]
fn an_armed_box_clanks_with_an_enemy_shot() {
    let Some((mut h, id, at)) = harley(JACK, 1) else { return };
    arm(&mut h, id);
    let s = shot(&mut h, &at, true, NORMAL, false);
    step(&mut h);
    assert!(jack(&h, id).exploded);
    assert!(jack(&h, id).over.is_empty(), "its detection shape is off");
    assert!(shot_gone(&h, s));
}

#[test]
fn a_team_mates_shot_leaves_an_armed_box() {
    let Some((mut h, id, at)) = harley(JACK, 0) else { return };
    arm(&mut h, id);
    let s = shot(&mut h, &at, true, NORMAL, false);
    step(&mut h);
    assert!(!jack(&h, id).exploded);
    assert!(!shot_gone(&h, s));
}

/// The armed box as the dealer (its handler's hit on a shot): the shot's hit back sets it off inside the clank.
#[test]
fn a_clank_an_armed_box_deals_sets_it_off() {
    let Some((mut h, id, at)) = harley(JACK, 1) else { return };
    arm(&mut h, id);
    let s = shot(&mut h, &V2 { x: at.x, y: at.y + 2000.0 }, true, NORMAL, false);
    let hit = jack(&h, id).hit.clone();
    let call = DamageCall { hit_box: true, comp: None, clank: false, rows: None };
    do_damage(&mut h.w, ActorRef::Actor(id), ActorRef::Projectile(s), &hit, &call);
    assert!(jack(&h, id).exploded);
    assert!(h.w.actors.projectiles.get(s).is_none_or(|p| !p.clanking));
}

/// Blocked @5114: an enemy shield's block saves its owner as BlockingActor and detonates the bomb; Detonate's trace
/// ignores BlockingActor (@546), so the blast hits the other enemy beside him and not the blocker.
#[test]
fn a_blocked_bomb_spares_the_blocker() {
    let Some((mut h, id, at)) = harley(BOMB, 1) else { return };
    let (blocker, other) = (h.fighter(1), h.fighter(2));
    for (f, dx) in [(blocker, -60.0), (other, 60.0)] {
        let b = &mut h.w.fighter_mut(f).body;
        (b.x, b.y) = (at.x + dx, at.y);
    }
    mvs_sim::combat::hits::blocked(&mut h.w, ActorRef::Actor(id), ActorRef::Fighter(blocker));
    assert!(gone(&h, id), "Blocked: Detonate Server");
    assert_eq!(bomb(&h, id).blocking, Some(ActorRef::Fighter(blocker)));
    assert_eq!(h.w.fighter(blocker).stats.damage, 0.0, "the blocker is not in the blast");
    assert!(h.w.fighter(other).stats.damage > 0.0, "the other enemy is");
}

/// Sky Arena from the first playable tick. Watermelon uses the match's own behaviour tree.
fn bomb_duel(opponent: &str, harley_slot: usize) -> Option<Harness> {
    let player = |c: &str, team| MatchPlayer { character: Some(c.to_owned()), team: Some(team), ..Default::default() };
    let [a, b] = if harley_slot == 0 { ["harley", opponent] } else { [opponent, "harley"] };
    let setup = MatchSetup {
        players: vec![player(a, 0), player(b, 1)],
        rules: Some(Rules { knockouts_to_win: 3.0, duration: 420.0, stocks: false }),
        flow: true,
        local_play: true,
        allow_hazards: true,
        ..Default::default()
    };
    let mut h = harness::fresh_on(&setup, 28505, "m011")?;
    h.w.bot_trees = Some(Arc::new(h.w.data.bot_trees.clone()));
    for _ in 1..INPUT_OPEN_TICKS {
        h.step(&[NO_INPUT; 2]);
    }
    Some(h)
}

fn thrown_bomb(h: &Harness) -> ActorId {
    h.w.actors
        .actors
        .iter()
        .find(|(_, a)| !a.dead && matches!(a.state, WorldActorState::HarleyBomb(_)))
        .map(|(id, _)| id)
        .expect("Harley threw the bomb")
}

/// Rewind across the attempted attachment and replay through detonation.
fn replay(h: &mut Harness, run: impl Fn(&mut Harness)) {
    let mut ring = SnapshotRing::new(1, &h.w);
    ring.save(0, &h.w);
    // These are confirmed steps. The Watermelon's controller advances outside the snapshot.
    let controllers = h.w.pawn_ctl.clone();
    let result = |h: &mut Harness| {
        h.w.events.clear();
        run(h);
        let blast = h.w.events.iter().find_map(|e| match e {
            Event::ProjectileDeath { cls, fighter, x, y, .. } if h.w.names.str(*cls) == BOMB => {
                Some((*fighter, *x, *y))
            }
            _ => None,
        });
        (hash_of(&h.w), blast.expect("bomb explosion"))
    };
    let first = result(h);
    assert!(ring.load(0, &mut h.w));
    h.w.pawn_ctl = controllers;
    assert_eq!(result(h), first);
}

#[test]
fn a_bomb_above_finn_ignores_his_movement_capsule() {
    for (opponent, jump, attaches) in
        [("finn", 15, false), ("finn", 19, false), ("finn", -1, true), ("steven", 35, true)]
    {
        let Some(mut h) = bomb_duel(opponent, 0) else { return };
        let target = h.fighter(1);
        for t in 0..50 {
            let mut input = [NO_INPUT; 2];
            input[0].special = matches!(t, 0 | 41);
            input[1].jump = t == jump;
            if t <= 43 {
                input[1].x = -1.0;
            }
            h.step(&input);
        }
        let id = thrown_bomb(&h);
        replay(&mut h, |h| {
            for t in 50..=115 {
                let mut input = [NO_INPUT; 2];
                input[0].special = t == 107;
                h.step(&input);
                if t == 60 && jump == 15 {
                    let b = bomb(h, id);
                    assert!(!capsules_in_sphere(&h.w, &[target], b.x, b.y, b.attach_r).is_empty());
                }
                if t == 114 {
                    assert_eq!(bomb(h, id).carrier, attaches.then_some(target), "{opponent}, jump {jump}");
                }
            }
            assert!(gone(h, id));
            assert_eq!(h.w.fighter(target).stats.damage > 0.0, attaches, "{opponent}, jump {jump}");
        });
    }
}

#[test]
fn a_thrown_bomb_sticks_to_watermelon_and_follows_it_until_detonation() {
    for owner in [0, 1] {
        let Some(mut h) = bomb_duel("steven", owner) else { return };
        let steven = h.fighter(1 - owner);
        for t in 0..230 {
            let mut input = [NO_INPUT; 2];
            if t == 0 {
                input[1 - owner].special = true;
                input[1 - owner].y = -1.0;
            }
            input[owner].special = matches!(t, 149 | 190);
            h.step(&input);
        }
        let id = thrown_bomb(&h);
        let melon = steven_of(&h.w, steven).unwrap().pawn.watermelon_steven.expect("the summon");
        let before = h.w.clone();
        for remote in [251, 230] {
            h.w = before.clone();
            replay(&mut h, |h| {
                for t in 230..=remote + 8 {
                    let mut input = [NO_INPUT; 2];
                    input[owner].special = t == remote;
                    h.step(&input);
                    if (236..remote + 8).contains(&t) {
                        assert_eq!(bomb(h, id).carrier, Some(melon));
                    }
                }
                assert!(gone(h, id));
                assert!(h.w.fighter(melon).stats.damage > 0.0);
                assert_eq!(h.w.fighter(steven).stats.damage, 0.0);
                assert_eq!(h.w.fighter(h.fighter(owner)).stats.damage, 0.0);
            });
        }

        h.w = before;
        replay(&mut h, |h| {
            for _ in 230..=236 {
                h.step(&[NO_INPUT; 2]);
            }
            assert_eq!(bomb(h, id).carrier, Some(melon));
            watermelon::reset(&mut h.w, steven);
            h.step(&[NO_INPUT; 2]);
            assert!(!h.w.all_ids().contains(&melon));
            h.step(&[NO_INPUT; 2]);
            assert!(gone(h, id), "the carrier disappeared before the fuse");
        });
    }
}
