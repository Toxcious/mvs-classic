//! Black Adam's chain meets the safe at its damage box. Direct hit events isolate the remaining
//! IsActorChainable checks from the order in which the collision pass visits the bodies.

use mvs_sim::Real;
use mvs_sim::actors::projectile::ProjectileExt;
use mvs_sim::actors::{ActorRef, ItemId, ProjectileId};
use mvs_sim::chars::tom_and_jerry::jerry::spawn_jerry;
use mvs_sim::combat::elem::ElemExt;
use mvs_sim::combat::hits::{hit_anything, hit_by};
use mvs_sim::input::NO_INPUT;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::world::items::{item_throw_hits, spawn_item};
use mvs_sim::world::spawning::comp_spawn_projectile;
use mvs_sim_trace::harness::{self, Harness};

fn fresh(opponent: &str) -> Option<Harness> {
    let player =
        |c: &str, team| MatchPlayer { character: Some(c.to_owned()), team: Some(team), ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player("blackadam", 0), player(opponent, 1)], ..MatchSetup::default() };
    let mut h = harness::fresh(&setup, 1)?;
    for _ in 0..13 {
        h.step(&[NO_INPUT; 2]);
    }
    Some(h)
}

fn projectile(h: &mut Harness, owner: usize, class: &str, x: Real) -> ProjectileId {
    let fighter = h.fighter(owner);
    let cls = h.w.lit(class);
    comp_spawn_projectile(
        &mut h.w,
        fighter,
        cls,
        x,
        1200.0,
        [Some(0.0), Some(1.0), Some(0.0)],
        6000.0,
        6000.0,
        Some(17),
    )
    .expect("projectile spawns")
}

fn caught(h: &Harness, link: ProjectileId) -> Option<ActorRef> {
    let ProjectileExt::Chain(c) = &h.w.actors.projectiles.get(link).expect("live link").ext else {
        panic!("expected an electric chain")
    };
    c.caught
}

fn safe_state(h: &Harness, id: ProjectileId) -> &mvs_sim::chars::bugs::safe::BugsBunnySafe {
    let ProjectileExt::BugsBunnySafe(s) = &h.w.actors.projectiles.get(id).expect("live safe").ext else {
        panic!("expected a safe")
    };
    s
}

#[test]
fn a_link_overlapping_the_safe_catches_it_on_impact() {
    let Some(mut h) = fresh("bugs") else { return };
    let id = projectile(&mut h, 1, "BugsBunnySafe_C", 0.0);
    let hp = safe_state(&h, id).hp;
    let link = projectile(&mut h, 0, "C021_ElectricChain_C", 0.0);
    mvs_sim::combat::spawned_hits::projectile_spawned_hits(&mut h.w);
    assert_eq!(caught(&h, link), Some(ActorRef::Projectile(id)));
    assert_eq!(safe_state(&h, id).hp, hp - 1.0, "the link's hit box overlapped DamageCollision");
    // On the safe's own overlap pass the reciprocal hit costs it 3 HP (@4591-4660).
    h.step(&[NO_INPUT; 2]);
    let safe = safe_state(&h, id);
    assert!(safe.actor_hits.contains(&ActorRef::Projectile(link)));
    assert_eq!(safe.hp, hp - 4.0);
}

#[test]
fn the_pie_is_excluded_but_the_safe_can_be_caught_once_per_attack() {
    let Some(mut h) = fresh("bugs") else { return };
    let pie = ActorRef::Projectile(projectile(&mut h, 1, "PieProjectile_C", -750.0));
    let id = projectile(&mut h, 1, "BugsBunnySafe_C", 750.0);
    let safe = ActorRef::Projectile(id);
    let hp = safe_state(&h, id).hp;
    let link = projectile(&mut h, 0, "C021_ElectricChain_C", -300.0);
    hit_anything(&mut h.w, ActorRef::Projectile(link), pie);
    assert_eq!(caught(&h, link), None, "attack type 0 is excluded");
    hit_anything(&mut h.w, ActorRef::Projectile(link), safe);
    assert_eq!(caught(&h, link), Some(safe), "the safe implements BPI_Projectiles and has type 1");
    // Keep the link outside the safe's own hit box to isolate DamageTick.
    for _ in 0..3 {
        h.step(&[NO_INPUT; 2]);
    }
    assert_eq!(safe_state(&h, id).hp, hp);
    for _ in 0..5 {
        h.step(&[NO_INPUT; 2]);
    }
    assert_eq!(safe_state(&h, id).hp, hp - 1.0, "the victim buff dealt its first tick");
    let other = projectile(&mut h, 0, "C021_ElectricChain_C", 300.0);
    hit_anything(&mut h.w, ActorRef::Projectile(other), safe);
    assert_eq!(caught(&h, other), None, "another link of the same attack cannot catch it again");
}

#[test]
fn jerry_can_be_caught_when_he_hits_the_chain() {
    let Some(mut h) = fresh("tomandjerry") else { return };
    let tom = h.fighter(1);
    let jerry = spawn_jerry(&mut h.w, tom, 500.0, 1200.0, -500.0, 0.0, false, 0.0).expect("Jerry spawns");
    let link = projectile(&mut h, 0, "C021_ElectricChain_C", -300.0);
    hit_by(&mut h.w, link, false, -1.0, 0.0, 0.0, 1, Some(ActorRef::Actor(jerry)));
    assert_eq!(caught(&h, link), Some(ActorRef::Actor(jerry)));
    let mobility = |h: &Harness| h.w.actors.actors.get(jerry).expect("Jerry lives").mobility;
    let x = |h: &Harness| mvs_sim::chars::tom_and_jerry::jerry::jerry_of(&h.w, jerry).expect("Jerry lives").x;
    let health = |h: &Harness| mvs_sim::chars::tom_and_jerry::jerry::jerry_of(&h.w, jerry).expect("Jerry lives").hp;
    let hp = health(&h);
    let start = x(&h);
    assert_eq!(mobility(&h), Some(1), "the victim buff makes the root stationary");
    for _ in 0..3 {
        h.step(&[NO_INPUT; 2]);
    }
    assert_eq!(x(&h), start, "Jerry's flight is suspended");
    assert_eq!(health(&h), hp, "the first damage interval has not elapsed");
    for _ in 0..5 {
        h.step(&[NO_INPUT; 2]);
    }
    assert_eq!(health(&h), hp - 1.0, "the victim buff dealt its first tick");
    for _ in 0..8 {
        h.step(&[NO_INPUT; 2]);
    }
    assert_eq!(mobility(&h), None, "the victim buff restores the movable root");
    assert_ne!(x(&h), start, "Jerry moves again");
}

fn active_anvil(h: &mut Harness) -> ItemId {
    let taz = h.fighter(1);
    let cls = h.w.lit("C015Anvil_C");
    let anvil = spawn_item(&mut h.w, cls, taz, 500.0, 1200.0, -500.0, 0.0, false, None).expect("anvil spawns");
    // Taz's perk activates the anvil at spawn.
    let item = h.w.actors.items.get_mut(anvil).expect("anvil lives");
    item.flying = true;
    item.hit_on = true;
    item.max_speed = 500.0;
    anvil
}

#[test]
fn the_chain_catches_the_anvil_and_releases_its_stun() {
    let Some(mut h) = fresh("taz") else { return };
    let anvil = active_anvil(&mut h);
    let link = projectile(&mut h, 0, "C021_ElectricChain_C", -300.0);
    assert!(mvs_sim::actors::item::item_is_projectile(&h.w, anvil));
    hit_anything(&mut h.w, ActorRef::Projectile(link), ActorRef::Item(anvil));
    assert_eq!(caught(&h, link), Some(ActorRef::Item(anvil)));
    let stunned = |h: &Harness| {
        h.w.actors
            .items
            .get(anvil)
            .expect("anvil lives")
            .elem
            .as_ref()
            .is_some_and(|e| e.buffs.iter().any(|b| matches!(b.ext, ElemExt::ChainVictim { .. })))
    };
    assert!(stunned(&h));
    for _ in 0..16 {
        h.step(&[NO_INPUT; 2]);
    }
    assert!(!stunned(&h), "ThrowActor ends the victim buff after ThrowDelay");
}

/// A spent throw clears IsProjectile while leaving BPI_Projectiles in place. The direct event
/// isolates DamageTick from the damage of the initial contact, which would spend the anvil's one HP.
#[test]
fn the_first_damage_tick_breaks_an_idle_anvil() {
    let Some(mut h) = fresh("taz") else { return };
    let anvil = active_anvil(&mut h);
    assert!(!mvs_sim::actors::item::item_spend(&mut h.w, anvil, false));
    item_throw_hits(&mut h.w);
    assert!(!mvs_sim::actors::item::item_is_projectile(&h.w, anvil));
    let link = projectile(&mut h, 0, "C021_ElectricChain_C", -300.0);
    hit_anything(&mut h.w, ActorRef::Projectile(link), ActorRef::Item(anvil));
    assert_eq!(caught(&h, link), Some(ActorRef::Item(anvil)));
    for _ in 0..3 {
        h.step(&[NO_INPUT; 2]);
    }
    assert_eq!(h.w.actors.items.get(anvil).expect("anvil lives").health, 1.0);
    for _ in 0..5 {
        h.step(&[NO_INPUT; 2]);
    }
    assert!(h.w.actors.items.get(anvil).is_none_or(|i| i.dead));
}
