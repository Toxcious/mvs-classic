//! Taz's chomp on Jerry_SpawnedActor, which no trace match runs (`combat/melee_actors.rs`'s `hurt_capsules`, the carry
//! hooks of `chars/tom_and_jerry/jerry.rs`, `chars/taz/projectile_eat.rs`): the eat montage's detector Hitframe meets
//! ProjectileHurtBox and Buff_C015HitProjectile shrinks him away; the other users of both hooks (Jake's EatProjectile
//! Hitframe, Rick's portals). On fresh Worlds; without a store they check nothing.
//! Unverified: no oracle probe exists; the asserts are the build's graph and data.

use mvs_anim::montage::PROXY_NONE;
use mvs_sim::Real;
use mvs_sim::actors::world_actor::WorldActorState;
use mvs_sim::actors::{ActorId, ActorRef};
use mvs_sim::chars::rick::portal_comp::{get_allied_portals, spawn_object};
use mvs_sim::chars::rick::teleport::portal_loc;
use mvs_sim::chars::taz::state::taz_of;
use mvs_sim::chars::tom_and_jerry::jerry::{attach_to, jerry_mut, jerry_of, spawn_jerry};
use mvs_sim::chars::tom_and_jerry::state::tj_of;
use mvs_sim::combat::elem::ElemExt;
use mvs_sim::events::Event;
use mvs_sim::fighter::anim::montages::start_montage;
use mvs_sim::fighter::{FighterId, actor_y};
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::names::Name;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::snapshot::SnapshotRing;
use mvs_sim::state::hash_of;
use mvs_sim_trace::harness::{self, Harness};

const GROUND: &str = "C015_Eat_Ground_Montage2";
const AIR: &str = "C015_Eat_Air_Montage2";

/// `players` (character, team), landed, 500 apart from x = -800.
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
        place(&mut h, f, x);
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

fn place(h: &mut Harness, f: FighterId, x: Real) {
    let b = &mut h.w.fighter_mut(f).body;
    b.x = x;
    b.prev_x = x;
}

fn play(h: &mut Harness, f: FighterId, montage: &str) {
    let m = h.w.lit(montage);
    start_montage(&mut h.w, f, m, &PROXY_NONE, None);
}

fn live(h: &Harness, j: ActorId) -> bool {
    h.w.actors.actors.get(j).is_some_and(|a| !a.dead)
}

/// The eat buff is on him and active.
fn eaten(h: &Harness, j: ActorId) -> bool {
    let elem = h.w.actors.actors.get(j).and_then(|a| a.elem.as_ref());
    elem.is_some_and(|e| e.buffs.iter().any(|b| matches!(b.ext, ElemExt::C015HitProjectile(x) if x.act == Some(true))))
}

/// `owner`'s Jerry held still `dx` in front of `f`'s place, level with him, his own hit box off (as at rest: on, it
/// would hit `f` out of the move).
fn jerry_before(h: &mut Harness, owner: FighterId, f: FighterId, dx: Real, temp: bool) -> ActorId {
    let (x, y) = (h.w.fighter(f).body.x + dx, actor_y(&h.w, f));
    let j = spawn_jerry(&mut h.w, owner, x, y, 0.0, 0.0, temp, 0.0).expect("Jerry spawns");
    let s = jerry_mut(&mut h.w, j).expect("a Jerry");
    (s.moving, s.hit_on) = (false, false);
    j
}

/// ShrinkDownProjectileTimeline's position.
fn shrink(h: &Harness, j: ActorId) -> Option<Real> {
    let elem = h.w.actors.actors.get(j)?.elem.as_ref()?;
    elem.buffs.iter().find_map(|b| match b.ext {
        ElemExt::C015HitProjectile(x) => x.t,
        _ => None,
    })
}

/// Whether Taz's open Hitframe is not the first his montage opened (`first`, kept by the caller): the detectors' (C_1)
/// is the first, the mouth's (C_0) opens after it ends and meets the Capsule too.
fn mouth_open(h: &Harness, first: &mut Option<i32>) -> bool {
    let mut open = h.w.fighter(h.fighter(0)).montages.active_hits.keys().copied();
    open.any(|k| *first.get_or_insert(k) != k)
}

/// Steps until the detectors' Hitframe eats him, up to `n` ticks: whether it did. An eat by the mouth's fails.
fn until_eaten(h: &mut Harness, j: ActorId, n: usize) -> Option<()> {
    let mut first = None;
    for _ in 0..n {
        step(h);
        let mouth = mouth_open(h, &mut first);
        if eaten(h, j) {
            assert!(first.is_some() && !mouth, "eaten by the detectors' Hitframe");
            return Some(());
        }
    }
    None
}

/// Steps until he is gone, his scale falling each tick and his collision off: the ticks it took.
fn until_gone(h: &mut Harness, j: ActorId) -> usize {
    let mut scale = h.w.actors.actors.get(j).and_then(|a| a.size_scale).unwrap_or(1.0);
    for n in 1..=20 {
        step(h);
        let Some(a) = h.w.actors.actors.get(j).filter(|a| !a.dead) else { return n };
        let now = a.size_scale.unwrap_or(1.0);
        assert!(now < scale, "tick {n}: {now} after {scale}");
        scale = now;
        assert!(jerry_of(&h.w, j).is_some_and(|s| s.no_collision));
    }
    panic!("he is still there after 20 ticks");
}

fn hp(h: &Harness, j: ActorId) -> Real {
    jerry_of(&h.w, j).expect("a Jerry").hp
}

/// A free Jerry's eat from the tick it began; what Taz has stored behind it.
fn check_eaten(h: &mut Harness, j: ActorId, ammo: Real) -> Name {
    let (taz, tom) = (h.fighter(0), h.fighter(1));
    assert_eq!(hp(h, j), 10.0);
    assert_eq!(h.w.fighter(taz).abilities.abilities[3].ammo, ammo + 1.0);
    let ts = taz_of(&h.w, taz).expect("Taz's state");
    assert_eq!(ts.projectiles_being_eaten, 1.0);
    let stored = ts.stored_projectile;
    assert!(!h.w.fighter(tom).abilities.abilities[4].cooldown);
    h.w.events.clear();
    // the hit comes ahead of his own tick and his buffs': the timeline's first advance of twelve is the hit's tick's
    let t = shrink(h, j).expect("the timeline");
    assert!((t - 1.0 / 12.0).abs() < 0.001, "the timeline at {t}");
    assert_eq!(until_gone(h, j), 11);
    let ghost = h.w.lit("sfx_cha_tomandjerry_ghost");
    assert!(!h.w.events.iter().any(|e| matches!(e, Event::Sound { ev, .. } if *ev == ghost)), "no ghost");
    let a = &h.w.fighter(tom).abilities.abilities[4];
    assert!(a.cooldown && (a.cd_frames - 840.0).abs() <= 2.0, "Tom's ability 4: {} ticks", a.cd_frames);
    let ts = taz_of(&h.w, taz).expect("Taz's state");
    assert_eq!((ts.projectiles_being_eaten, ts.stored_projectile), (0.0, stored));
    stored
}

fn free_enemy(montage: &str) {
    let Some(mut h) = world(&[("taz", 0), ("tomandjerry", 1)]) else { return };
    let (taz, tom) = (h.fighter(0), h.fighter(1));
    h.w.fighter_mut(taz).abilities.abilities[3].ammo = 0.0;
    let stored = taz_of(&h.w, taz).expect("Taz's state").stored_projectile;
    let j = jerry_before(&mut h, tom, taz, 150.0, false);
    play(&mut h, taz, montage);
    until_eaten(&mut h, j, 70).expect("he is eaten");
    assert_eq!(check_eaten(&mut h, j, 0.0), stored, "nothing is stored");
}

#[test]
fn the_ground_chomp_eats_a_free_enemy_jerry() {
    free_enemy(GROUND);
}

#[test]
fn the_air_chomp_eats_a_free_enemy_jerry() {
    free_enemy(AIR);
}

/// Jerry dropped beside Taz and at rest on the floor, as a player meets him.
#[test]
fn the_chomp_eats_a_grounded_enemy_jerry() {
    let Some(mut h) = world(&[("taz", 0), ("tomandjerry", 1)]) else { return };
    let (taz, tom) = (h.fighter(0), h.fighter(1));
    let (x, y) = (h.w.fighter(taz).body.x + 150.0, actor_y(&h.w, taz) + 200.0);
    let j = spawn_jerry(&mut h.w, tom, x, y, 0.0, 0.0, false, 0.0).expect("Jerry spawns");
    for _ in 0..150 {
        step(&mut h);
    }
    let s = jerry_of(&h.w, j).expect("he lies there");
    assert!(s.floor_attached && !s.hit_on && s.vy.abs() < 1.0, "at rest: {} {}", s.vx, s.vy);
    h.w.fighter_mut(taz).abilities.abilities[3].ammo = 0.0;
    let stored = taz_of(&h.w, taz).expect("Taz's state").stored_projectile;
    play(&mut h, taz, GROUND);
    until_eaten(&mut h, j, 70).expect("he is eaten");
    assert_eq!(check_eaten(&mut h, j, 0.0), stored, "nothing is stored");
}

/// A teammate of Taz's attack that would meet him in the fifth tick of the shrink deals nothing. The control is the
/// same attack on a Jerry nobody eats.
#[test]
fn an_attack_over_him_while_he_shrinks_deals_nothing() {
    // Shaggy kept 100 from him, his attack begun at tick `attack` and the chomp at `chomp`: the first eaten tick, the
    // first tick his HP fell, the tick he was gone
    let run = |attack: Option<usize>, chomp: Option<usize>| -> Option<[Option<usize>; 3]> {
        let mut h = world(&[("taz", 0), ("tomandjerry", 1), ("shaggy", 0)])?;
        let (taz, tom, shaggy) = (h.fighter(0), h.fighter(1), h.fighter(2));
        let j = jerry_before(&mut h, tom, taz, 150.0, false);
        let mut out = [None; 3];
        for n in 0..80 {
            if attack == Some(n) {
                play(&mut h, shaggy, "Shaggy_NeutralAttack1_Montage");
            }
            if chomp == Some(n) {
                play(&mut h, taz, GROUND);
            }
            let x = jerry_of(&h.w, j).map_or(0.0, |s| s.x);
            place(&mut h, shaggy, x - 100.0);
            h.w.fighter_mut(shaggy).body.facing_dir = 1.0;
            step(&mut h);
            if !live(&h, j) {
                out[2] = Some(n);
                break;
            }
            if out[0].is_none() && eaten(&h, j) {
                out[0] = Some(n);
            }
            if out[1].is_none() && hp(&h, j) < 10.0 {
                out[1] = Some(n);
            }
        }
        Some(out)
    };
    let Some([_, hit, _]) = run(Some(0), None) else { return };
    let hit = hit.expect("the attack meets a Jerry nobody eats");
    let [eat, _, _] = run(None, Some(0)).expect("the store is there");
    let eat = eat.expect("he is eaten");
    let (attack, chomp) = ((eat + 5).saturating_sub(hit), hit.saturating_sub(eat + 5));
    assert_eq!(run(Some(attack), Some(chomp)), Some([Some(chomp + eat), None, Some(chomp + eat + 11)]));
}

/// While he shrinks: his own hit box meets no one, neither Tom nor an ally over him picks him up, and he does not move
/// of his own: the velocity he was eaten with is stopped, and gravity adds none (the port's; the build's is not read).
#[test]
fn nothing_meets_him_while_he_shrinks() {
    let Some(mut h) = world(&[("taz", 0), ("tomandjerry", 1), ("shaggy", 1)]) else { return };
    let (taz, tom, ally) = (h.fighter(0), h.fighter(1), h.fighter(2));
    let j = jerry_before(&mut h, tom, taz, 150.0, false);
    jerry_mut(&mut h.w, j).expect("a Jerry").vx = 200.0;
    play(&mut h, taz, GROUND);
    until_eaten(&mut h, j, 70).expect("he is eaten");
    {
        let s = jerry_mut(&mut h.w, j).expect("a Jerry");
        assert_eq!((s.vx, s.vy), (0.0, 0.0));
        (s.pick_up_gate, s.ally_pick_up_gate, s.hit_on, s.moving) = (true, true, true, true);
    }
    for n in 0..20 {
        for f in [tom, ally] {
            let x = jerry_of(&h.w, j).map_or(0.0, |s| s.x);
            place(&mut h, f, x);
        }
        step(&mut h);
        if !live(&h, j) {
            assert_eq!(n + 1, 11, "gone with the timeline's end");
            return;
        }
        let s = jerry_of(&h.w, j).expect("a Jerry");
        assert!(s.following.is_none() && s.inside.is_empty() && s.over.is_empty() && !s.reset_jerry);
        assert_eq!((s.hp, s.vx, s.vy), (10.0, 0.0, 0.0));
        let id = h.w.fighter(taz).id;
        assert!(!s.hit_set.contains(&id), "his own hit box met Taz");
    }
    panic!("he is still there");
}

/// The TempInvincibility child inside its 0.2 s (held there): DamageDisabled refuses the detectors' hit. The control is
/// the same child with its 0.2 s over.
#[test]
fn the_detectors_do_not_eat_a_damage_disabled_jerry() {
    let run = |disabled: bool| -> Option<bool> {
        let mut h = world(&[("taz", 0), ("tomandjerry", 1)])?;
        let (taz, tom) = (h.fighter(0), h.fighter(1));
        let j = jerry_before(&mut h, tom, taz, 150.0, true);
        play(&mut h, taz, GROUND);
        let mut first = None;
        for _ in 0..70 {
            let s = jerry_mut(&mut h.w, j).expect("a Jerry");
            (s.damage_disabled, s.dmg_wait) = (disabled, 0);
            step(&mut h);
            if mouth_open(&h, &mut first) {
                return Some(false);
            }
            if eaten(&h, j) {
                return Some(true);
            }
        }
        panic!("the mouth's Hitframe opens");
    };
    let (Some(on), Some(off)) = (run(true), run(false)) else { return };
    assert_eq!((on, off), (false, true));
}

/// Riding an ally (his end gives him back to Tom without the cooldown), and free with the Lab's instant cooldowns.
#[test]
fn a_riding_jerry_and_one_without_cooldowns_go_back_to_tom() {
    for riding in [true, false] {
        let Some(mut h) = world(&[("taz", 0), ("tomandjerry", 1), ("shaggy", 1)]) else { return };
        let (taz, tom, ally) = (h.fighter(0), h.fighter(1), h.fighter(2));
        let j = jerry_before(&mut h, tom, taz, 150.0, false);
        mvs_sim::chars::tom_and_jerry::pawn::set_is_jerry_attached(&mut h.w, tom, false);
        if riding {
            let x = h.w.fighter(taz).body.x + 150.0;
            place(&mut h, ally, x);
            attach_to(&mut h.w, j, ally);
            assert_eq!(jerry_of(&h.w, j).expect("a Jerry").following, Some(ally));
        } else {
            h.w.fighter_mut(tom).abilities.instant_cooldowns = true;
        }
        play(&mut h, taz, GROUND);
        until_eaten(&mut h, j, 70).expect("he is eaten");
        let s = jerry_of(&h.w, j).expect("a Jerry");
        // the eat's place, not the ally's
        let (tx, ty) = (h.w.fighter(taz).body.x, actor_y(&h.w, taz));
        assert!(s.y == ty && s.x > tx + 300.0 && s.x <= tx + 350.0, "at {} {}, Taz at {tx} {ty}", s.x, s.y);
        until_gone(&mut h, j);
        assert!(tj_of(&h.w, tom).expect("Tom's state").jerry_attached, "back on Tom (riding {riding})");
        assert!(!h.w.fighter(tom).abilities.abilities[4].cooldown, "no cooldown (riding {riding})");
    }
}

#[test]
fn an_allied_jerry_is_not_eaten() {
    let Some(mut h) = world(&[("taz", 0), ("tomandjerry", 0), ("shaggy", 1)]) else { return };
    let (taz, tom) = (h.fighter(0), h.fighter(1));
    let j = jerry_before(&mut h, tom, taz, 150.0, false);
    play(&mut h, taz, GROUND);
    assert_eq!(until_eaten(&mut h, j, 90), None);
    assert!(live(&h, j));
}

/// Jake_Eat_Attack_Montage's EatProjectile Hitframe (C_1, from 0.1917 s, Damage 1) meets ProjectileHurtBox, then its
/// Head Hitframe (C_0, from 0.2751 s, Damage 5) the Capsule: each hits once.
#[test]
fn jakes_eat_projectile_hitframe_deals_one_damage() {
    let Some(mut h) = world(&[("jake", 0), ("tomandjerry", 1)]) else { return };
    let (jake, tom) = (h.fighter(0), h.fighter(1));
    let j = jerry_before(&mut h, tom, jake, 250.0, false);
    play(&mut h, jake, "Jake_Eat_Attack_Montage");
    let mut seen = Vec::new();
    for n in 1..=40 {
        step(&mut h);
        if seen.last().is_none_or(|&(_, v)| v != hp(&h, j)) {
            seen.push((n, hp(&h, j)));
        }
    }
    let hps: Vec<Real> = seen.iter().map(|s| s.1).collect();
    assert_eq!(hps, [10.0, 9.0, 4.0], "{seen:?}");
    assert!((11..=13).contains(&seen[1].0) && seen[2].0 >= 16, "{seen:?}");
}

/// An ordinary Hitframe over both of his bodies (the Capsule's 45 / 80 lies inside ProjectileHurtBox's 48 / 90) hits
/// once: one hurt sound.
#[test]
fn a_shape_over_both_bodies_hits_once() {
    let Some(mut h) = world(&[("shaggy", 0), ("tomandjerry", 1)]) else { return };
    let (shaggy, tom) = (h.fighter(0), h.fighter(1));
    let j = jerry_before(&mut h, tom, shaggy, 100.0, false);
    jerry_mut(&mut h.w, j).expect("a Jerry").hp = 100.0;
    h.w.events.clear();
    play(&mut h, shaggy, "Shaggy_NeutralAttack1_Montage");
    for _ in 0..40 {
        step(&mut h);
    }
    assert!(hp(&h, j) < 100.0, "the attack met him");
    let pain = h.w.lit("vo_tomandjerry_eff_pain_jerry");
    let n = h.w.events.iter().filter(|e| matches!(e, Event::Sound { ev, .. } if *ev == pain)).count();
    assert_eq!(n, 1);
}

/// HarleyBomb's eat as before: its velocity is not stopped and it is released at the end.
#[test]
fn a_harley_bomb_keeps_its_velocity_while_eaten() {
    let Some(mut h) = world(&[("taz", 0), ("harley", 1)]) else { return };
    let (taz, harley) = (h.fighter(0), h.fighter(1));
    play(&mut h, harley, "HarleyQuinn_Bomb_ThrowU_Montage");
    let bomb = |h: &Harness| {
        let mut l = h.w.actors.actors.iter();
        l.find(|(_, a)| matches!(a.state, WorldActorState::HarleyBomb(_)) && !a.dead).map(|(id, _)| id)
    };
    let id = (0..30).find_map(|_| {
        step(&mut h);
        bomb(&h)
    });
    let id = id.expect("Harley's throw spawns a HarleyBomb");
    let v = |h: &Harness| match &h.w.actors.actors.get(id).expect("the bomb").state {
        WorldActorState::HarleyBomb(b) => (b.vx, b.vy, b.no_collision),
        _ => unreachable!(),
    };
    let before = v(&h);
    assert!(before.1 != 0.0 && !before.2);
    let cls = h.w.lit("Buff_C015HitProjectile_C");
    mvs_sim::combat::elem::spawn_actor_buff(&mut h.w, ActorRef::Actor(id), cls, 0, 0.0, true, Some(taz));
    assert_eq!(v(&h), (before.0, before.1, true));
    let gone = (1..=13).find(|_| {
        step(&mut h);
        h.w.actors.actors.get(id).is_none()
    });
    assert!(gone.is_some_and(|n| n >= 12), "{gone:?}");
}

/// Where Jerry stands before and after an allied Rick's portal pair, and the exit's x.
fn through_portals(setup: fn(&mut Harness, ActorId)) -> Option<(Real, Real, Real)> {
    let mut h = world(&[("rick", 0), ("tomandjerry", 0), ("shaggy", 0)])?;
    let (rick, tom) = (h.fighter(0), h.fighter(1));
    let (x, y) = (-550.0, actor_y(&h.w, rick));
    let j = spawn_jerry(&mut h.w, tom, x, y, 0.0, 0.0, false, 0.0).expect("Jerry spawns");
    jerry_mut(&mut h.w, j).expect("a Jerry").moving = false;
    setup(&mut h, j);
    let cls = h.w.lit("AutoTeleportPortal_C");
    let at = jerry_of(&h.w, j).map(|s| (s.x, s.y)).expect("a Jerry");
    spawn_object(&mut h.w, rick, at.0, at.1, cls);
    spawn_object(&mut h.w, rick, 700.0, at.1, cls);
    let list = get_allied_portals(&mut h.w, rick);
    let exit = portal_loc(&h.w, Some(list[1])).0;
    let before = at.0;
    for _ in 0..20 {
        step(&mut h);
    }
    let s = jerry_of(&h.w, j).expect("he lives on");
    Some((before, s.x, exit))
}

/// PortalParent teleports a free Jerry of its team; TeleportActor @7601 stops at one attached to an ally or to the
/// floor he came to rest on.
#[test]
fn a_portal_teleports_an_allied_jerry_that_is_not_attached() {
    let Some((_, x, exit)) = through_portals(|_, _| {}) else { return };
    assert_eq!(x, exit, "the free Jerry is at the exit");
    let rest = through_portals(|h, j| jerry_mut(&mut h.w, j).expect("a Jerry").floor_attached = true);
    let (before, x, _) = rest.expect("the store is there");
    assert_eq!(x, before, "the Jerry attached to the floor stays");
    let riding = through_portals(|h, j| {
        let ally = h.fighter(2);
        attach_to(&mut h.w, j, ally);
    });
    let (before, x, exit) = riding.expect("the store is there");
    assert!((x - before).abs() < 100.0 && (x - exit).abs() > 200.0, "the riding Jerry stays: {before} {x} {exit}");
}

/// A save in the middle of the eat, other inputs, then a load: the rest of the eat is the straight run's.
#[test]
fn a_rollback_in_the_middle_of_the_eat() {
    let Some(mut h) = world(&[("taz", 0), ("tomandjerry", 1)]) else { return };
    let (taz, tom) = (h.fighter(0), h.fighter(1));
    let j = jerry_before(&mut h, tom, taz, 150.0, false);
    play(&mut h, taz, GROUND);
    until_eaten(&mut h, j, 70).expect("he is eaten");
    for _ in 0..5 {
        step(&mut h);
    }
    h.w.events.clear();
    let mut ring = SnapshotRing::new(1, &h.w);
    ring.save(0, &h.w);
    let saved = hash_of(&h.w);
    let run = |h: &mut Harness| -> Vec<u64> {
        (0..15)
            .map(|_| {
                step(h);
                h.w.events.clear();
                hash_of(&h.w)
            })
            .collect()
    };
    let first = run(&mut h);
    assert!(!live(&h, j));
    assert!(ring.load(0, &mut h.w));
    assert_eq!(hash_of(&h.w), saved);
    let s = jerry_of(&h.w, j).expect("he is back");
    assert!(s.no_collision && eaten(&h, j));
    assert_eq!(run(&mut h), first);
    // the flag is part of the state
    assert!(ring.load(0, &mut h.w));
    jerry_mut(&mut h.w, j).expect("a Jerry").no_collision = false;
    assert_ne!(hash_of(&h.w), saved);
}
