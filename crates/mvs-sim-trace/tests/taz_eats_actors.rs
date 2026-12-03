//! Taz's chomp on the world actors no trace match lets him meet (`chars/taz/projectile_eat.rs` with the carry hooks of
//! `chars/harley/actors.rs` and `chars/steven/barrier.rs`): Harley's jack-in-the-box, Steven's barrier and his up
//! special's shield shrink toward Taz with their collision off and leave with no death effect (the eat's
//! BPI_SetDestroyEffectsBlocked), the barrier into Steven's pool. On fresh Worlds; without a store they check nothing.
//! Unverified: no oracle probe exists; the asserts are the build's graph and data.

use std::sync::Arc;

use mvs_anim::montage::PROXY_NONE;
use mvs_data::value::Props;
use mvs_sim::Real;
use mvs_sim::actors::tunnel_carry::carry_hooks;
use mvs_sim::actors::world_actor::WorldActorState;
use mvs_sim::actors::{ActorId, ActorRef};
use mvs_sim::chars::harley::actors::JackBox;
use mvs_sim::chars::steven::barrier::StevenShield;
use mvs_sim::chars::steven::steven_of;
use mvs_sim::chars::taz::state::taz_of;
use mvs_sim::combat::elem::{ElemExt, spawn_actor_buff};
use mvs_sim::events::{Event, NotifyRef};
use mvs_sim::fighter::anim::montages::start_montage;
use mvs_sim::fighter::match_side::{Foreign, SpawnRequest};
use mvs_sim::fighter::moves::V2;
use mvs_sim::fighter::{FighterId, actor_y};
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::names::Name;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::world::spawning::{comp_spawn_projectile, destroy_projectile, spawn_world_actor};
use mvs_sim_trace::harness::{self, Harness};

const GROUND: &str = "C015_Eat_Ground_Montage2";

/// `players` (character, team), landed, 500 apart from x = -800, Taz (the first) facing +x.
fn world(players: &[(&str, u8)]) -> Option<Harness> {
    let players = players
        .iter()
        .map(|&(c, team)| MatchPlayer { character: Some(c.to_owned()), team: Some(team), ..MatchPlayer::default() })
        .collect();
    let mut h = harness::fresh(&MatchSetup { players, ..MatchSetup::default() }, 1)?;
    for _ in 0..40 {
        step(&mut h);
    }
    for (n, x) in (0..h.w.players.len()).zip([-800.0, -300.0, 200.0]) {
        let f = h.fighter(n);
        let b = &mut h.w.fighter_mut(f).body;
        b.x = x;
        b.prev_x = x;
    }
    let f = h.fighter(0);
    h.w.fighter_mut(f).body.facing_dir = 1.0;
    step(&mut h);
    step(&mut h);
    Some(h)
}

fn step(h: &mut Harness) {
    let none: Vec<InputState> = vec![NO_INPUT; h.w.players.len()];
    h.step(&none);
}

fn play(h: &mut Harness, f: FighterId, montage: &str) {
    let m = h.w.lit(montage);
    start_montage(&mut h.w, f, m, &PROXY_NONE, None);
}

fn live(h: &Harness, id: ActorId) -> bool {
    h.w.actors.actors.get(id).is_some_and(|a| !a.dead)
}

/// The eat buff is on it and active.
fn eaten(h: &Harness, id: ActorId) -> bool {
    let elem = h.w.actors.actors.get(id).and_then(|a| a.elem.as_ref());
    elem.is_some_and(|e| e.buffs.iter().any(|b| matches!(b.ext, ElemExt::C015HitProjectile(x) if x.act == Some(true))))
}

fn until_eaten(h: &mut Harness, id: ActorId, n: usize) -> Option<usize> {
    (1..=n).find(|_| {
        step(h);
        eaten(h, id)
    })
}

/// The actor's place by its carry hooks.
fn at(h: &Harness, id: ActorId) -> V2 {
    let k = carry_hooks(&h.w, ActorRef::Actor(id)).expect("its carry hooks");
    (k.at)(&h.w, ActorRef::Actor(id))
}

/// `id` placed `dx` in front of `f`, `dy` over his actor location, by its carry hooks.
fn put(h: &mut Harness, id: ActorId, f: FighterId, dx: Real, dy: Real) {
    let (x, y) = (h.w.fighter(f).body.x + dx, actor_y(&h.w, f) + dy);
    let k = carry_hooks(&h.w, ActorRef::Actor(id)).expect("its carry hooks");
    (k.place)(&mut h.w, ActorRef::Actor(id), x, y);
}

/// Steps until it is gone, its scale falling and its place nearing Taz each tick: the ticks it took. `check` runs on
/// each tick it lives.
fn until_gone(h: &mut Harness, id: ActorId, check: &mut dyn FnMut(&Harness)) -> usize {
    let taz = h.fighter(0);
    let mut scale = h.w.actors.actors.get(id).and_then(|a| a.size_scale).unwrap_or(1.0);
    let mut d = (at(h, id).x - h.w.fighter(taz).body.x).abs();
    for n in 1..=20 {
        step(h);
        if !live(h, id) {
            return n;
        }
        let now = h.w.actors.actors.get(id).and_then(|a| a.size_scale).unwrap_or(1.0);
        assert!(now < scale, "tick {n}: {now} after {scale}");
        scale = now;
        let dn = (at(h, id).x - h.w.fighter(taz).body.x).abs();
        assert!(dn < d, "tick {n}: {dn} from Taz after {d}");
        d = dn;
        check(h);
    }
    panic!("still there after 20 ticks");
}

fn sounds(h: &Harness, ev: &str) -> usize {
    let ev = h.w.lit(ev);
    h.w.events.iter().filter(|e| matches!(e, Event::Sound { ev: x, .. } if *x == ev)).count()
}

fn emitters(h: &Harness, vfx: &str) -> usize {
    let vfx = h.w.lit(vfx);
    h.w.events.iter().filter(|e| matches!(e, Event::ProjectileDeath { vfx: Some(x), .. } if *x == vfx)).count()
}

// ---- HarleyJackInTheBox

fn jack(h: &Harness, id: ActorId) -> &JackBox {
    match &h.w.actors.actors.get(id).expect("the box").state {
        WorldActorState::JackBox(j) => j,
        _ => panic!("not a jack-in-the-box"),
    }
}

fn jack_mut(h: &mut Harness, id: ActorId) -> &mut JackBox {
    match &mut h.w.actors.actors.get_mut(id).expect("the box").state {
        WorldActorState::JackBox(j) => j,
        _ => panic!("not a jack-in-the-box"),
    }
}

/// A world actor of `cls` spawned by `f` at his place (its kind's spawn).
fn spawn(h: &mut Harness, f: FighterId, cls: &str) -> ActorId {
    let b = &h.w.fighter(f).body;
    let origin = V2 { x: b.x, y: b.y };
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
        origin: Some(origin),
    };
    spawn_world_actor(&mut h.w, f, &r).expect("the actor spawns")
}

/// Harley's box 150 in front of Taz, not yet armed: the detectors' Hitframe eats it, its ability refills Taz's ammo,
/// it shrinks toward him with every shape off and leaves with neither its death sound nor its DeathVFX.
#[test]
fn the_chomp_eats_an_enemy_jack_in_the_box() {
    let Some(mut h) = world(&[("taz", 0), ("harley", 1)]) else { return };
    let (taz, harley) = (h.fighter(0), h.fighter(1));
    h.w.fighter_mut(taz).abilities.abilities[3].ammo = 0.0;
    let id = spawn(&mut h, harley, "HarleyJackInTheBox_C");
    put(&mut h, id, taz, 150.0, 0.0);
    play(&mut h, taz, GROUND);
    until_eaten(&mut h, id, 40).expect("the box is eaten");
    assert!(!jack(&h, id).exploded && jack(&h, id).no_collision);
    assert_eq!(h.w.fighter(taz).abilities.abilities[3].ammo, 1.0, "UpdateAbilityAmmo(3, 1)");
    assert_eq!(taz_of(&h.w, taz).expect("Taz's state").projectiles_being_eaten, 1.0);
    assert_eq!(h.w.actors.actors.get(id).expect("the box").destroy_fx_blocked, Some(true));
    h.w.events.clear();
    // armed and with Taz inside its detection shape while it shrinks: no scan, no explosion
    jack_mut(&mut h, id).active = true;
    let n = until_gone(&mut h, id, &mut |h| {
        let j = jack(h, id);
        assert!(!j.exploded && j.inside.is_empty() && j.over.is_empty(), "a shape of the box met someone");
    });
    assert!((10..=13).contains(&n), "gone after {n} ticks");
    assert_eq!(sounds(&h, "sfx_cha_harley_bomb_explode"), 0, "'Ak Death Location' blocked");
    assert_eq!(sounds(&h, "sfx_cha_harley_jester_activate"), 0, "no explosion");
    assert_eq!(emitters(&h, "PS_HarleySPD_ConfettiMine"), 0, "DeathVFX blocked");
    assert_eq!(taz_of(&h.w, taz).expect("Taz's state").projectiles_being_eaten, 0.0);
}

/// The control: the same box ending by its lifetime plays both death effects.
#[test]
fn a_jack_in_the_box_nobody_eats_ends_with_its_death_effects() {
    let Some(mut h) = world(&[("taz", 0), ("harley", 1)]) else { return };
    let harley = h.fighter(1);
    let id = spawn(&mut h, harley, "HarleyJackInTheBox_C");
    h.w.actors.actors.get_mut(id).expect("the box").dead = true;
    h.w.events.clear();
    step(&mut h);
    assert_eq!(sounds(&h, "sfx_cha_harley_bomb_explode"), 1);
    assert_eq!(emitters(&h, "PS_HarleySPD_ConfettiMine"), 1);
}

/// An ally over the box (Taz out of its reach) has his jump bound to it; the eat's collision off ends the overlap:
/// unbound, so his jump does
/// not set it off.
#[test]
fn the_eat_unbinds_an_ally_over_the_box() {
    let Some(mut h) = world(&[("taz", 0), ("harley", 1), ("shaggy", 1)]) else { return };
    let (taz, harley, ally) = (h.fighter(0), h.fighter(1), h.fighter(2));
    let id = spawn(&mut h, harley, "HarleyJackInTheBox_C");
    put(&mut h, id, taz, 500.0, 0.0);
    let x = at(&h, id).x;
    let b = &mut h.w.fighter_mut(ally).body;
    (b.x, b.prev_x) = (x, x);
    for _ in 0..50 {
        step(&mut h);
    }
    assert!(jack(&h, id).active && jack(&h, id).allies.contains(&ally), "armed, the ally bound");
    let cls = h.w.lit("Buff_C015HitProjectile_C");
    spawn_actor_buff(&mut h.w, ActorRef::Actor(id), cls, 0, 0.0, true, Some(taz));
    assert!(jack(&h, id).allies.is_empty() && jack(&h, id).no_collision);
    let mut jump = vec![NO_INPUT; h.w.players.len()];
    jump[2].jump = true;
    h.step(&jump);
    assert!(!jack(&h, id).exploded, "the ally's jump reached the box");
}

// ---- Steven_ShieldActor and Steven_ShieldActor_Up

fn shield(h: &Harness, id: ActorId) -> &StevenShield {
    match &h.w.actors.actors.get(id).expect("the shield").state {
        WorldActorState::StevenShield(s) => s,
        _ => panic!("not a Steven_ShieldActor"),
    }
}

/// Steven's barrier, left by his disc's end at Taz's front.
fn barrier(h: &mut Harness, steven: FighterId) -> ActorId {
    let cls = h.w.lit("StevenShieldProjectile_C");
    let b = &h.w.fighter(steven).body;
    let (x, y) = (b.x, b.y);
    let pr = comp_spawn_projectile(&mut h.w, steven, cls, x, y, [None; 3], 0.0, 0.0, None).expect("the disc");
    destroy_projectile(&mut h.w, pr, false);
    let id = h.w.actors.actors.iter().find(|(_, a)| !a.dead && a.cls == h.w.lit("Steven_ShieldActor_C"));
    id.map(|(id, _)| id).expect("the disc leaves a barrier")
}

fn pool(h: &Harness, steven: FighterId) -> usize {
    steven_of(&h.w, steven).expect("Steven's state").barrier.pool.len()
}

/// The barrier at Taz's front: eaten by the detectors' Hitframe, shrunk toward him with every box off, gone with no
/// end sound, its blast bounds in Steven's pool.
#[test]
fn the_chomp_eats_an_enemy_barrier_into_the_pool() {
    let Some(mut h) = world(&[("taz", 0), ("steven", 1)]) else { return };
    let (taz, steven) = (h.fighter(0), h.fighter(1));
    h.w.fighter_mut(taz).abilities.abilities[3].ammo = 0.0;
    let id = barrier(&mut h, steven);
    put(&mut h, id, taz, 150.0, 0.0);
    assert_eq!(pool(&h, steven), 0);
    play(&mut h, taz, GROUND);
    until_eaten(&mut h, id, 40).expect("the barrier is eaten");
    assert_eq!(h.w.fighter(taz).abilities.abilities[3].ammo, 1.0, "UpdateAbilityAmmo(3, 1)");
    h.w.events.clear();
    let parts_off = |h: &Harness| {
        let pl = h.w.actors.actors.get(id).and_then(|a| a.plat.as_ref()).expect("its platform");
        pl.parts.iter().all(|p| !p.on) && shield(h, id).no_collision && shield(h, id).near.is_empty()
    };
    assert!(parts_off(&h));
    let n = until_gone(&mut h, id, &mut |h| assert!(parts_off(h), "a box of the barrier on"));
    assert!((10..=13).contains(&n), "gone after {n} ticks");
    assert_eq!(sounds(&h, "sfx_cha_steven_barrierthrow_end"), 0, "'Ak Death Location' blocked");
    assert_eq!(pool(&h, steven), 1, "ReleaseToPool");
}

/// The control: a barrier ending by its lifetime plays its end sound.
#[test]
fn a_barrier_nobody_eats_ends_with_its_sound() {
    let Some(mut h) = world(&[("taz", 0), ("steven", 1)]) else { return };
    let steven = h.fighter(1);
    let id = barrier(&mut h, steven);
    h.w.actors.actors.get_mut(id).expect("the barrier").dead = true;
    h.w.events.clear();
    step(&mut h);
    assert_eq!(sounds(&h, "sfx_cha_steven_barrierthrow_end"), 1);
    assert_eq!(pool(&h, steven), 1);
}

/// A fighter standing on the barrier loses his floor at the eat's begin.
#[test]
fn a_fighter_on_the_barrier_drops_at_the_eat() {
    let Some(mut h) = world(&[("taz", 0), ("steven", 1), ("shaggy", 1)]) else { return };
    let (taz, steven, other) = (h.fighter(0), h.fighter(1), h.fighter(2));
    let id = barrier(&mut h, steven);
    put(&mut h, id, taz, 400.0, 400.0);
    let top = {
        let pl = h.w.actors.actors.get(id).and_then(|a| a.plat.as_ref()).expect("its platform");
        let c = pl.collision.expect("its Collision box");
        pl.parts[usize::from(c)].top
    };
    let x = at(&h, id).x;
    {
        let b = &mut h.w.fighter_mut(other).body;
        (b.x, b.prev_x, b.y, b.prev_y) = (x, x, top + 150.0, top + 150.0);
    }
    for _ in 0..40 {
        step(&mut h);
        put(&mut h, id, taz, 400.0, 400.0);
    }
    let y0 = h.w.fighter(other).body.y;
    assert!(y0 > top - 5.0 && (y0 - (top + 150.0)).abs() < 200.0, "stands on it: {y0}, top {top}");
    for _ in 0..10 {
        step(&mut h);
    }
    assert!((h.w.fighter(other).body.y - y0).abs() < 1.0, "still on it");
    let cls = h.w.lit("Buff_C015HitProjectile_C");
    spawn_actor_buff(&mut h.w, ActorRef::Actor(id), cls, 0, 0.0, true, Some(taz));
    for _ in 0..10 {
        step(&mut h);
    }
    assert!(h.w.fighter(other).body.y < y0 - 20.0, "fell: {} from {y0}", h.w.fighter(other).body.y);
}

/// The up special's shield: eaten, gone with no pool entry (CanBePooled false: K2_DestroyActor).
#[test]
fn the_chomp_eats_an_up_shield_with_no_pool_entry() {
    let Some(mut h) = world(&[("taz", 0), ("steven", 1)]) else { return };
    let (taz, steven) = (h.fighter(0), h.fighter(1));
    h.w.fighter_mut(taz).abilities.abilities[3].ammo = 0.0;
    let id = spawn(&mut h, steven, "Steven_ShieldActor_Up_C");
    put(&mut h, id, taz, 150.0, 0.0);
    play(&mut h, taz, GROUND);
    until_eaten(&mut h, id, 40).expect("the shield is eaten");
    assert_eq!(h.w.fighter(taz).abilities.abilities[3].ammo, 1.0, "UpdateAbilityAmmo(3, 1)");
    let n = until_gone(&mut h, id, &mut |_| {});
    assert!((10..=13).contains(&n), "gone after {n} ticks");
    assert_eq!(pool(&h, steven), 0);
}
