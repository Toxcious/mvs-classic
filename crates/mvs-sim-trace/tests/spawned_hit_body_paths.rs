//! The projectile classes whose hit body is not named HitBox or HitBox2D (`combat/spawned_hits.rs` `hit_body_name`):
//! over the bodies of an actor with `spawned_meet_bodies` (Marvin's platform, the mouse trap), and still over Jerry's
//! Capsule. LassoProjectileFastV3's HitSphere is the same lookup, but its HitBoxOn? stays false: it deals nothing
//! here. On fresh Worlds; without a store they check nothing.
//! Unverified: no oracle probe exists; the asserts are the build's graphs and data (Comp_Pawn_HitBoxHandler
//! GetHitBoxes @646, pfgDoDamage @15084-15630, C018_Platform ReceiveAnyDamage @18668).

use std::sync::Arc;

use mvs_data::value::Props;
use mvs_sim::Real;
use mvs_sim::actors::world_actor::{WorldActorState, actor_entry};
use mvs_sim::actors::{ActorId, ActorRef, ProjectileId};
use mvs_sim::chars::tom_and_jerry::jerry::{jerry_mut, jerry_of, spawn_jerry};
use mvs_sim::events::NotifyRef;
use mvs_sim::fighter::match_side::{Foreign, SpawnRequest};
use mvs_sim::fighter::moves::V2;
use mvs_sim::input::NO_INPUT;
use mvs_sim::names::Name;
use mvs_sim::registry::entries::ActorHooks;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::world::spawning::{comp_spawn_projectile, spawn_world_actor};
use mvs_sim_trace::harness::{self, Harness};

const GUN_SHOT: (&str, &str) = ("stripe", "C023B_SpawnedGunShot_C");
const FLASH: (&str, &str) = ("velma", "Velma_SPAIR_CameraFlash_C");
const BLAST: (&str, &str) = ("velma", "Velma_AirSideSp_BookBlast_C");
const LOVE: (&str, &str) = ("bugs", "LingeringLoveProjectile_C");
const BALL: (&str, &str) = ("creature", "Creature_WreckingBall_C");
const SHOCKWAVE: (&str, &str) = ("bugs", "TunnelShockwave_C");
const DEALERS: [(&str, &str); 6] = [GUN_SHOT, FLASH, BLAST, LOVE, BALL, SHOCKWAVE];
/// A class whose hit body has the name.
const SANDWICH: (&str, &str) = ("shaggy", "ShaggySandwichProjectile_C");

/// `first` on team 0 and `dealer` on `team`, ten ticks in, and a place high above `first`.
fn pair(first: &str, dealer: &str, team: u8) -> Option<(Harness, V2)> {
    let p = |c: &str, t| MatchPlayer { character: Some(c.to_owned()), team: Some(t), ..MatchPlayer::default() };
    // A third fighter of the other team keeps a match of one team from ending.
    let players = vec![p(first, 0), p(dealer, team), p("shaggy", 1)];
    let mut h = harness::fresh(&MatchSetup { players, ..MatchSetup::default() }, 1)?;
    for _ in 0..10 {
        step(&mut h);
    }
    let b = &h.w.fighter(h.fighter(0)).body;
    let at = V2 { x: b.x, y: b.y + 800.0 };
    Some((h, at))
}

fn step(h: &mut Harness) {
    h.step(&[NO_INPUT; 3]);
}

/// Fighter 1's projectile at rest at (x, y) with 5 damage (no attack's packet sets it), its hit box as its class has
/// it.
fn deal(h: &mut Harness, cls: &str, x: Real, y: Real) -> ProjectileId {
    let (f, cls) = (h.fighter(1), h.w.lit(cls));
    let id = comp_spawn_projectile(&mut h.w, f, cls, x, y, [Some(0.0); 3], 0.0, 0.0, None).expect("it spawns");
    h.w.actors.projectiles.get_mut(id).expect("it lives").hit.damage = Some(5.0);
    id
}

/// Fighter 0's actor of the class `cls`, asked for at `at`.
fn spawn_actor(h: &mut Harness, cls: &str, at: &V2) -> ActorId {
    let f = h.fighter(0);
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
    spawn_world_actor(&mut h.w, f, &r).expect("the actor spawns")
}

/// The platform's CurrentHealth.
fn health(h: &Harness, id: ActorId) -> Real {
    match &h.w.actors.actors.get(id).expect("the platform lives").state {
        WorldActorState::Ufo(u) => u.health,
        _ => panic!("no platform"),
    }
}

/// The middle of the platform's Hurtbox1, none while its collision is off.
fn hurtbox(h: &Harness, id: ActorId) -> Option<V2> {
    let e = actor_entry(&h.w, ActorRef::Actor(id)).expect("the platform's entry");
    let ActorHooks::World(k) = &e.hooks else { panic!("a world actor kind") };
    let mut out = Vec::new();
    (k.bodies.expect("a bodies hook"))(&h.w, id, &mut out);
    let b = out.iter().find(|b| h.w.names.str(b.component) == "Hurtbox1")?;
    Some(V2 { x: (b.ax + b.bx) / 2.0, y: (b.ay + b.by) / 2.0 })
}

/// What Marvin's platform loses to the projectile, on `team` and held on its Hurtbox1 for 12 ticks. `on`: its hit box
/// is turned on; else its class does that. `two_d`: with its 2D body.
fn platform_loses((ch, cls): (&str, &str), team: u8, on: bool, two_d: bool) -> Option<Real> {
    let (mut h, at) = pair("marvin", ch, team)?;
    let ufo = spawn_actor(&mut h, "C018_Platform_C", &at);
    let mut n = 0;
    while hurtbox(&h, ufo).is_none() {
        step(&mut h);
        n += 1;
        assert!(n < 120, "the platform's collision comes on");
    }
    let before = health(&h, ufo);
    let id = deal(&mut h, cls, at.x + 1500.0, at.y);
    for _ in 0..12 {
        let c = hurtbox(&h, ufo).expect("its collision stays on");
        if let Some(p) = h.w.actors.projectiles.get_mut(id) {
            (p.x, p.y, p.hit_on) = (c.x, c.y, p.hit_on || on);
            if two_d {
                p.sphere_3d = false;
            }
        }
        step(&mut h);
    }
    Some(before - health(&h, ufo))
}

#[test]
fn each_dealer_of_another_name_hits_an_enemys_platform() {
    let mut missed = Vec::new();
    for d in DEALERS {
        let Some(lost) = platform_loses(d, 1, false, false) else { return };
        if lost <= 0.0 {
            missed.push(d.1);
        }
    }
    assert!(missed.is_empty(), "no hit on an enemy's platform: {missed:?}");
}

/// LingeringLoveProjectile's Hitbox2D (tagged Hitbox2D), the one of them with a 2D body.
#[test]
fn the_kiss_hits_an_enemys_platform_in_2d() {
    let Some(lost) = platform_loses(LOVE, 1, false, true) else { return };
    assert!(lost > 0.0, "{}'s 2D body over an enemy's platform", LOVE.1);
}

/// Passes with the name lookup alone too: the team rule (CanBeHitBy).
#[test]
fn a_team_mates_platform_loses_nothing() {
    for d in DEALERS {
        let Some(lost) = platform_loses(d, 0, false, false) else { return };
        assert_eq!(lost, 0.0, "{} over a team mate's platform", d.1);
    }
}

/// Passes with the name lookup alone too: a class whose hit body has the name.
#[test]
fn a_named_hit_body_still_hits_an_enemys_platform() {
    let Some(lost) = platform_loses(SANDWICH, 1, true, false) else { return };
    assert!(lost > 0.0, "{} over an enemy's platform", SANDWICH.1);
}

fn trap(h: &Harness, id: ActorId) -> bool {
    match &h.w.actors.actors.get(id).expect("the trap lives").state {
        WorldActorState::MouseTrap(t) => t.sprung,
        _ => panic!("no trap"),
    }
}

/// The gun shot over an unarmed enemy trap's ProjectileCollision (IsProjectile): only with DestroyProjectiles.
#[test]
fn the_gun_shot_springs_a_trap_only_with_destroy_projectiles() {
    for destroys in [true, false] {
        let Some((mut h, at)) = pair("tomandjerry", GUN_SHOT.0, 1) else { return };
        let t = spawn_actor(&mut h, "MouseTrap_SpawnedActor_C", &at);
        if let WorldActorState::MouseTrap(s) = &mut h.w.actors.actors.get_mut(t).expect("it lives").state {
            (s.x, s.y) = (at.x, at.y);
        }
        let id = deal(&mut h, GUN_SHOT.1, at.x + 1500.0, at.y);
        let p = h.w.actors.projectiles.get_mut(id).expect("it lives");
        (p.x, p.y, p.hit_on) = (at.x, at.y, true);
        p.hit.destroy_projectiles = Some(destroys);
        step(&mut h);
        assert_eq!(trap(&h, t), destroys, "DestroyProjectiles {destroys}");
    }
}

/// Passes with the name lookup alone too: Jerry is met at his Capsule, whose test took a class without the name as a
/// HitBox.
#[test]
fn the_gun_shot_and_velmas_bursts_still_hit_jerry() {
    for (ch, cls) in [GUN_SHOT, FLASH, BLAST] {
        let Some((mut h, at)) = pair("tomandjerry", ch, 1) else { return };
        let tom = h.fighter(0);
        let j = spawn_jerry(&mut h.w, tom, at.x, at.y, 0.0, 0.0, false, 0.0).expect("Jerry spawns");
        let s = jerry_mut(&mut h.w, j).expect("a Jerry");
        (s.moving, s.hit_on) = (false, false);
        assert_eq!(s.hp, 10.0);
        let id = deal(&mut h, cls, at.x + 1500.0, at.y);
        let p = h.w.actors.projectiles.get_mut(id).expect("it lives");
        (p.x, p.y, p.hit_on) = (at.x, at.y, true);
        step(&mut h);
        assert_eq!(jerry_of(&h.w, j).expect("a Jerry").hp, 5.0, "{cls}");
    }
}

/// The packet comparison on an allied projectile must read the shock's own HitBoxDamage.
/// An eight-player fight can reach this branch when two spawned actors meet.
#[test]
fn arya_disguise_shock_recognizes_its_own_hit_on_an_allied_projectile() {
    use mvs_sim::actors::world_actor::actor_hit;
    use mvs_sim::combat::spawned_hits::damage_spawned_actor;
    use mvs_sim::fighter::common::owner_team;

    for sandbox in [false, true] {
        let Some((mut h, at)) = pair("arya", SANDWICH.0, 0) else { return };
        if sandbox {
            mvs_sim::sandbox::enable(&mut h.w);
        }
        let source = ActorRef::Actor(spawn_actor(&mut h, "AryaDisguiseShock_C", &at));
        let target = deal(&mut h, SANDWICH.1, at.x, at.y);
        assert_eq!(owner_team(&h.w, source), owner_team(&h.w, ActorRef::Projectile(target)));
        assert!(!h.w.actors.projectiles.get(target).unwrap().dead);
        let hit = actor_hit(&h.w, source).expect("the shock's packet").clone();
        assert!(!damage_spawned_actor(&mut h.w, source, target, &hit));
    }
}
