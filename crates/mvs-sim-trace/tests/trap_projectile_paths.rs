//! Items, projectiles and World.actors of another team on Tom and Jerry's mouse trap: its TriggerVolume (r 200, once
//! TriggerGate is up) and its ProjectileCollision (r 32, IsProjectile: damage only from a hit with
//! DestroyProjectiles). The oracle has neither the items in the volume, nor the world actors' WorldDynamic bodies in
//! it, nor the hit boxes over the collision. On fresh Worlds; without a store they check nothing.
//! Unverified: no oracle probe exists; the asserts are the build's graphs (MouseTrap_SpawnedActor @3894-4568 and
//! @5410-5424, HitBoxHandler @15084-15630, ItemActorParent's HitNonPlayer @9018-9354).

use std::sync::Arc;

use mvs_data::value::Props;
use mvs_sim::Real;
use mvs_sim::actors::item::ItemExt;
use mvs_sim::actors::world_actor::WorldActorState;
use mvs_sim::actors::{ActorId, ActorRef, ItemId, ProjectileId};
use mvs_sim::chars::tom_and_jerry::trap::MouseTrap;
use mvs_sim::events::NotifyRef;
use mvs_sim::fighter::match_side::{Foreign, SpawnRequest};
use mvs_sim::fighter::moves::V2;
use mvs_sim::input::NO_INPUT;
use mvs_sim::names::Name;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::world::items::spawn_item;
use mvs_sim::world::spawning::{comp_spawn_projectile, spawn_world_actor};
use mvs_sim_trace::harness::{self, Harness};

const BATARANG: &str = "Item_BatarangV2_C";
const GEM: &str = "FinnDashThrownTarget_C";

/// The thrown items: the thrower, the item's class, whether it is Finn's apple.
const THROWN: [(&str, &str, bool); 3] = [("batman", BATARANG, false), ("finn", GEM, false), ("finn", GEM, true)];

fn player(c: &str, team: u8) -> MatchPlayer {
    MatchPlayer { character: Some(c.to_owned()), team: Some(team), ..MatchPlayer::default() }
}

fn step(h: &mut Harness) {
    h.step(&[NO_INPUT; 3]);
}

/// Tom (fighter 0, team 0), `thrower` (fighter 1, `team`) and a Shaggy of team 1, ten ticks in, with a trap of Tom's
/// high above them; and the trap's place. `armed`: 40 ticks more, so its SetDelay (0.5 s) has run.
fn trap_match(thrower: &str, team: u8, armed: bool) -> Option<(Harness, ActorId, V2)> {
    let players = vec![player("tomandjerry", 0), player(thrower, team), player("shaggy", 1)];
    let setup = MatchSetup { players, ..MatchSetup::default() };
    let mut h = harness::fresh(&setup, 1)?;
    for _ in 0..10 {
        step(&mut h);
    }
    let tom = h.fighter(0);
    let at = V2 { x: h.w.fighter(tom).body.x, y: h.w.fighter(tom).body.y + 800.0 };
    let r = SpawnRequest {
        cls: h.w.lit("MouseTrap_SpawnedActor_C"),
        n: NotifyRef { montage: Name::NONE, index: 0 },
        attack_id: h.w.fighter(tom).decay.attack_count,
        foreign: Foreign::None,
        copy: None,
        charge: None,
        aim: None,
        props: Some(Arc::new(Props::new())),
        instigator: None,
        origin: Some(at),
    };
    let t = spawn_world_actor(&mut h.w, tom, &r).expect("the trap spawns");
    let s = trap_mut(&mut h, t);
    (s.x, s.y) = (at.x, at.y);
    for _ in 0..if armed { 40 } else { 2 } {
        step(&mut h);
    }
    let s = trap(&h, t);
    assert_eq!(s.trigger_gate, armed, "the trap's TriggerGate");
    assert!(!s.sprung && !s.hit_on, "the trap rests before anything meets it");
    Some((h, t, at))
}

fn trap(h: &Harness, id: ActorId) -> &MouseTrap {
    match &h.w.actors.actors.get(id).expect("the trap lives").state {
        WorldActorState::MouseTrap(t) => t,
        _ => panic!("no trap"),
    }
}

fn trap_mut(h: &mut Harness, id: ActorId) -> &mut MouseTrap {
    match &mut h.w.actors.actors.get_mut(id).expect("the trap lives").state {
        WorldActorState::MouseTrap(t) => t,
        _ => panic!("no trap"),
    }
}

/// An item of fighter 1's at rest at (x, y), its hit box on or off.
fn item(h: &mut Harness, cls: &str, apple: bool, x: Real, y: Real, hit_on: bool) -> ItemId {
    let (f, cls) = (h.fighter(1), h.w.lit(cls));
    let id = spawn_item(&mut h.w, cls, f, x, y, 0.0, 0.0, false, None).expect("the item spawns");
    if let ItemExt::Gem(g) = &mut h.w.actors.items.get_mut(id).expect("it lives").ext {
        g.weak_throw = apple;
    }
    hold(h, id, x, y);
    h.w.actors.items.get_mut(id).expect("it lives").hit_on = hit_on;
    id
}

/// The item kept at (x, y), standing still.
fn hold(h: &mut Harness, id: ItemId, x: Real, y: Real) {
    if let Some(i) = h.w.actors.items.get_mut(id) {
        (i.x, i.y, i.vx, i.vy) = (x, y, 0.0, 0.0);
    }
}

/// Fighter 1's sandwich projectile at rest at (x, y) with its hit box as given. It spawns far off: its hit box deals at
/// the spawn place inside the spawn, with the class's own DestroyProjectiles (true).
fn projectile(h: &mut Harness, x: Real, y: Real, hit_on: bool, destroys: bool) -> ProjectileId {
    let (f, cls) = (h.fighter(1), h.w.lit("ShaggySandwichProjectile_C"));
    let id = comp_spawn_projectile(&mut h.w, f, cls, x + 1500.0, y, [Some(0.0), Some(0.0), Some(0.0)], 0.0, 0.0, None)
        .expect("the projectile spawns");
    let p = h.w.actors.projectiles.get_mut(id).expect("it lives");
    (p.x, p.y) = (x, y);
    p.hit_on = hit_on;
    p.hit.destroy_projectiles = Some(destroys);
    p.hit.damage = Some(5.0);
    id
}

/// The store's merged class: IsProjectile, and CanProjectileClank unset, so it never clanks.
#[test]
fn the_trap_is_a_projectile_that_never_clanks() {
    let Some((h, t, _)) = trap_match("shaggy", 1, false) else { return };
    let cls = h.w.actors.actors.get(t).expect("the trap lives").cls;
    let def = mvs_sim::fighter::common::actor_def(&h.w, ActorRef::Fighter(h.fighter(0)), cls).expect("its class data");
    let on = |p: &Props, k: &str| p.get(k).and_then(mvs_data::value::Value::as_bool).unwrap_or(false);
    assert!(!on(&def.p, "CanProjectileClank"), "CanProjectileClank");
    let d = def.components["Comp_Actor_Destructible"].as_obj().expect("the component's properties");
    assert!(on(d, "IsProjectile"), "IsProjectile");
}

/// An item with its hit box off, 160 from the armed trap: in the volume, out of reach of ProjectileCollision. Another
/// team's springs it and it detonates TriggerTime (0.05 s) later; one of Tom's team does not.
#[test]
fn an_enemy_item_in_the_volume_springs_the_trap() {
    for (thrower, cls, apple) in THROWN {
        for team in [1, 0] {
            let Some((mut h, t, at)) = trap_match(thrower, team, true) else { return };
            let (x, y) = (at.x + 160.0, at.y);
            let it = item(&mut h, cls, apple, x, y, false);
            let (mut sprung, mut on) = (None, None);
            for n in 0..10 {
                step(&mut h);
                hold(&mut h, it, x, y);
                let s = trap(&h, t);
                if s.sprung && sprung.is_none() {
                    sprung = Some(n);
                }
                if s.hit_on && on.is_none() {
                    on = Some(n);
                }
            }
            let what = format!("{cls} (apple {apple}) of team {team}");
            if team == 1 {
                let (a, b) = (sprung.expect(&what), on.expect(&what));
                assert_eq!(b - a, 3, "{what}: the ticks from the snap to Detonate");
            } else {
                assert_eq!((sprung, on), (None, None), "{what}");
            }
        }
    }
}

/// An item with its collision off in the volume is not met.
#[test]
fn an_item_without_collision_does_not_spring_the_trap() {
    let Some((mut h, t, at)) = trap_match("batman", 1, true) else { return };
    let (x, y) = (at.x + 160.0, at.y);
    let it = item(&mut h, BATARANG, false, x, y, false);
    h.w.actors.items.get_mut(it).expect("it lives").no_collision = Some(true);
    for _ in 0..5 {
        step(&mut h);
        hold(&mut h, it, x, y);
    }
    assert!(!trap(&h, t).sprung);
}

/// An item's hit box over ProjectileCollision before the gate is up: another team's detonates the trap at once and is
/// stopped by it (its hit box off; the Batarang idle); one with its hit box off, and one of Tom's team, do nothing.
#[test]
fn an_enemy_items_hit_box_detonates_an_unarmed_trap() {
    for (thrower, cls, apple) in THROWN {
        for (team, hit_on) in [(1, true), (1, false), (0, true)] {
            let Some((mut h, t, at)) = trap_match(thrower, team, false) else { return };
            let it = item(&mut h, cls, apple, at.x, at.y, hit_on);
            step(&mut h);
            let what = format!("{cls} (apple {apple}) of team {team}, hit box {hit_on}");
            let s = trap(&h, t);
            let hits = team == 1 && hit_on;
            assert!(!s.trigger_gate && !s.hit_once, "{what}: the volume takes no part");
            assert_eq!((s.sprung, s.hit_on), (hits, hits), "{what}");
            if !hits {
                continue;
            }
            let Some(i) = h.w.actors.items.get(it).filter(|i| !i.dead) else {
                assert!(cls == GEM, "{what}: destroyed");
                continue;
            };
            assert!(!i.hit_on, "{what}: its hit box is off");
            if let ItemExt::Batarang(b) = &i.ext {
                assert!(b.idle, "{what}: StopBatarang");
            }
        }
    }
}

/// A projectile's hit box over ProjectileCollision before the gate is up: only another team's with DestroyProjectiles
/// damages the trap.
#[test]
fn only_a_destroy_projectiles_hit_box_detonates_an_unarmed_trap() {
    for (team, destroys) in [(1, true), (1, false), (0, true)] {
        let Some((mut h, t, at)) = trap_match("shaggy", team, false) else { return };
        projectile(&mut h, at.x, at.y, true, destroys);
        for _ in 0..3 {
            step(&mut h);
        }
        let s = trap(&h, t);
        let hits = team == 1 && destroys;
        assert!(!s.trigger_gate && !s.hit_once, "the volume takes no part");
        assert_eq!((s.sprung, s.hit_on), (hits, hits), "team {team}, DestroyProjectiles {destroys}");
    }
}

/// An ordinary projectile in the armed trap's volume: another team's springs it, one of Tom's team does not.
#[test]
fn an_enemy_projectile_in_the_volume_springs_the_trap() {
    for team in [1, 0] {
        let Some((mut h, t, at)) = trap_match("shaggy", team, true) else { return };
        projectile(&mut h, at.x + 160.0, at.y, false, false);
        for _ in 0..2 {
            step(&mut h);
        }
        assert_eq!(trap(&h, t).sprung, team == 1, "a projectile of team {team}");
    }
}

/// Items have a count of their own: with an item of Tom's team in the armed trap's volume, an enemy projectile of the
/// same number still springs it.
#[test]
fn an_item_and_a_projectile_of_one_number_are_two_actors() {
    let Some((mut h, t, at)) = trap_match("shaggy", 1, true) else { return };
    let (x, y) = (at.x + 160.0, at.y);
    let (tom, cls) = (h.fighter(0), h.w.lit("Item_Sandwich_C"));
    h.w.actors.item_seq = h.w.actors.actor_seq;
    let it = spawn_item(&mut h.w, cls, tom, x, y, 0.0, 0.0, false, None).expect("the item spawns");
    hold(&mut h, it, x, y);
    h.w.actors.items.get_mut(it).expect("it lives").hit_on = false;
    let seq = h.w.actors.items.get(it).expect("it lives").seq;
    step(&mut h);
    hold(&mut h, it, x, y);
    step(&mut h);
    let s = trap(&h, t);
    assert!(!s.inside.is_empty() && !s.sprung, "Tom's item is in the volume: {:?}", s.inside);
    h.w.actors.actor_seq = seq;
    let p = projectile(&mut h, at.x - 160.0, at.y, false, false);
    assert_eq!(h.w.actors.projectiles.get(p).expect("it lives").seq, seq, "one number");
    for _ in 0..2 {
        hold(&mut h, it, x, y);
        step(&mut h);
    }
    let s = trap(&h, t);
    assert!(s.sprung, "the projectile springs it: {:?}", s.inside);
}

/// A World.actors actor of fighter 1's at `at` (its spawn place far off, then put there).
fn world_actor(h: &mut Harness, cls: &str, at: V2) -> ActorId {
    let f = h.fighter(1);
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
        origin: Some(at),
    };
    let id = spawn_world_actor(&mut h.w, f, &r).unwrap_or_else(|| panic!("{cls} spawns"));
    hold_actor(h, id, at);
    id
}

/// The actor kept at `at`, standing still.
fn hold_actor(h: &mut Harness, id: ActorId, at: V2) {
    let Some(a) = h.w.actors.actors.get_mut(id) else { return };
    match &mut a.state {
        WorldActorState::Evidence(s) => (s.x, s.y, s.vx, s.vy) = (at.x, at.y, 0.0, 0.0),
        WorldActorState::SnackBox(s) => (s.x, s.y, s.vx, s.vy) = (at.x, at.y, 0.0, 0.0),
        WorldActorState::JakeHouse(s) => (s.x, s.y) = (at.x, at.y),
        WorldActorState::Bolt(s) => (s.x, s.y) = (at.x, at.y),
        WorldActorState::MouseTrap(s) => (s.x, s.y) = (at.x, at.y),
        _ => panic!("an actor the test does not hold"),
    }
}

/// The World.actors whose WorldDynamic bodies the TriggerVolume answers: the owner, the class, the body.
const BODIES: [(&str, &str, &str); 6] = [
    ("velma", "VelmaEvidence_C", "the Capsule"),
    ("velma", "VelmaEvidenceNoGrav_C", "the Capsule"),
    ("shaggy", "ScoobySnackBox_C", "the Capsule"),
    ("jake", "JakeHouse_Actor_C", "Box"),
    ("blackadam", "C021_Bolt_C", "the root Capsule"),
    ("tomandjerry", "MouseTrap_SpawnedActor_C", "the root Capsule"),
];

/// Each World.actors actor above 160 from the armed trap, standing still: another team's springs it; one of Tom's
/// team does not.
#[test]
fn an_enemy_world_actors_body_in_the_volume_springs_the_trap() {
    for (owner, cls, body) in BODIES {
        for team in [1, 0] {
            let Some((mut h, t, at)) = trap_match(owner, team, true) else { return };
            let p = V2 { x: at.x + 160.0, y: at.y };
            let a = world_actor(&mut h, cls, p);
            let mut sprung = None;
            for n in 0..6 {
                step(&mut h);
                hold_actor(&mut h, a, p);
                if trap(&h, t).sprung && sprung.is_none() {
                    sprung = Some(n);
                }
            }
            let what = format!("{cls} ({body}) of team {team}");
            assert_eq!(sprung.is_some(), team == 1, "{what}");
            if team == 1 {
                assert!(trap(&h, t).inside.iter().any(|&k| k >= 1000), "{what}: an actor in the volume's list");
            }
        }
    }
}
