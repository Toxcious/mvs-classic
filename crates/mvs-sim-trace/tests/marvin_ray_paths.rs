//! Marvin's disintegration rays on the actors that are no fighter (`chars/marvin/ray.rs` `actor_hits`): projectiles,
//! items, another Marvin's UFO, a placed stage actor, each dealt to once at most, also by the sweep of the ray's
//! capsule alone. The oracle has none of it. On fresh Worlds; without a store they check nothing.
//! Unverified: no oracle probe exists; the asserts are the build's graphs and class defaults (C018DisintegrationRay
//! @42-1179, HitBoxHandler @2883-5290 and @15084-15630, SpawnedActorParent's HitEachActorOnlyOnce).

use std::sync::Arc;

use mvs_data::value::Props;
use mvs_sim::Real;
use mvs_sim::actors::world_actor::WorldActorState;
use mvs_sim::actors::{ActorId, ActorRef, ItemId, ProjectileExt, ProjectileId};
use mvs_sim::chars::marvin::ray::{RAY, RAY_DOWN, Ray};
use mvs_sim::combat::hits::{HitShape, hit_box_actor_hits};
use mvs_sim::combat::spawned_hits::actor_body_types;
use mvs_sim::events::NotifyRef;
use mvs_sim::fighter::match_side::{Foreign, SpawnRequest};
use mvs_sim::fighter::moves::V2;
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::names::Name;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::stages::the_court::wall::wall;
use mvs_sim::world::items::spawn_item;
use mvs_sim::world::spawning::{comp_spawn_projectile, spawn_world_actor};
use mvs_sim::world::stage_actors::{StageHurt, stage_hurt};
use mvs_sim_trace::harness::{self, Harness};

/// Ticks for the fighters to come down at the match's start.
const LANDED: usize = 120;

const SANDWICH: &str = "ShaggySandwichProjectile_C";

/// A class whose ReceiveAnyDamage is its destroy.
const GEM: &str = "FinnDashThrownTarget_C";

fn player(c: &str, team: u8) -> MatchPlayer {
    MatchPlayer { character: Some(c.to_owned()), team: Some(team), ..MatchPlayer::default() }
}

fn step(h: &mut Harness) {
    let none = vec![NO_INPUT; h.w.players.len()];
    h.step(&none);
}

/// A step with Marvin held in the air where he is.
fn step_held(h: &mut Harness) {
    let m = h.fighter(0);
    let (x, y) = (h.w.fighter(m).body.x, h.w.fighter(m).body.y);
    step(h);
    let b = &mut h.w.fighter_mut(m).body;
    (b.x, b.y, b.vx, b.vy) = (x, y, 0.0, 0.0);
}

/// A step of [`match_for`]'s match.
fn step_for(h: &mut Harness, cls: &str) {
    if cls == RAY_DOWN { step_held(h) } else { step(h) }
}

/// [`match_of`]'s match for a ray of `cls`: a Down ray's Marvin is in the air, so that its beam is above the floor.
fn match_for(cls: &str, team: u8) -> Option<Harness> {
    let mut h = match_of(team)?;
    if cls == RAY_DOWN {
        let m = h.fighter(0);
        mvs_sim::fighter::body::set_grounded(&mut h.w, m, false);
        h.w.fighter_mut(m).body.y += 900.0;
        for _ in 0..60 {
            step_held(&mut h);
        }
        assert!(!mvs_sim::fighter::grounded(&h.w, m), "Marvin is in the air");
    }
    Some(h)
}

/// Marvin (fighter 0, team 0), Shaggy and Finn (1 and 2, team `team`), and a Shaggy of a third team, all landed (the
/// ray rides Marvin's socket) and all but Marvin out of the rays' reach.
fn match_of(team: u8) -> Option<Harness> {
    let players = vec![player("marvin", 0), player("shaggy", team), player("finn", team), player("shaggy", 2)];
    let mut h = harness::fresh(&MatchSetup { players, ..MatchSetup::default() }, 1)?;
    for _ in 0..LANDED {
        step(&mut h);
    }
    let m = h.fighter(0);
    let (x, facing) = (h.w.fighter(m).body.x, h.w.fighter(m).body.facing_dir);
    assert!(mvs_sim::fighter::grounded(&h.w, m), "Marvin stands");
    for n in 1..4 {
        let f = h.fighter(n);
        h.w.fighter_mut(f).body.x = x + 1200.0 * facing;
    }
    Some(h)
}

/// A ray of Marvin's, as its notify spawns it.
fn ray(h: &mut Harness, cls: &str) -> ActorId {
    let m = h.fighter(0);
    let r = SpawnRequest {
        cls: h.w.lit(cls),
        n: NotifyRef { montage: Name::NONE, index: 0 },
        attack_id: h.w.fighter(m).decay.attack_count,
        foreign: Foreign::None,
        copy: None,
        charge: None,
        aim: None,
        props: Some(Arc::new(Props::new())),
        instigator: None,
        origin: None,
    };
    spawn_world_actor(&mut h.w, m, &r).expect("the ray spawns")
}

fn ray_of(h: &Harness, id: ActorId) -> &Ray {
    match &h.w.actors.actors.get(id).expect("the ray lives").state {
        WorldActorState::Ray(s) => s,
        _ => panic!("no ray"),
    }
}

/// Fighter 1's sandwich at rest at (x, y), its hit box off.
fn projectile(h: &mut Harness, x: Real, y: Real) -> ProjectileId {
    let (f, cls) = (h.fighter(1), h.w.lit(SANDWICH));
    let zero = [Some(0.0), Some(0.0), Some(0.0)];
    let id = comp_spawn_projectile(&mut h.w, f, cls, x, y + 1500.0, zero, 0.0, 0.0, None).expect("it spawns");
    hold_projectile(h, id, x, y);
    id
}

fn hold_projectile(h: &mut Harness, id: ProjectileId, x: Real, y: Real) {
    if let Some(p) = h.w.actors.projectiles.get_mut(id) {
        (p.x, p.y, p.vx, p.vy, p.hit_on) = (x, y, 0.0, 0.0, false);
    }
}

/// Fighter 2's gem at rest at (x, y), its hit box off.
fn item(h: &mut Harness, x: Real, y: Real) -> ItemId {
    let (f, cls) = (h.fighter(2), h.w.lit(GEM));
    let id = spawn_item(&mut h.w, cls, f, x, y, 0.0, 0.0, false, None).expect("it spawns");
    hold_item(h, id, x, y);
    id
}

fn hold_item(h: &mut Harness, id: ItemId, x: Real, y: Real) {
    if let Some(i) = h.w.actors.items.get_mut(id) {
        (i.x, i.y, i.vx, i.vy, i.hit_on) = (x, y, 0.0, 0.0, false);
    }
}

/// Whether a ray of `cls` destroyed a projectile (`an_item`: an item), the one actor held at (along, across) of its socket
/// (along the beam and across it). `team`: the actor's (0: the ray's own).
fn run(cls: &str, team: u8, along: Real, across: Real, an_item: bool) -> Option<bool> {
    let mut h = match_for(cls, team)?;
    let id = ray(&mut h, cls);
    let s = ray_of(&h, id);
    assert!(!s.hit_on, "the HitBox waits for the Delay");
    let (x, y) = if s.down { (s.x + across, s.y - along) } else { (s.x + along * s.facing, s.y + across) };
    let p = (!an_item).then(|| projectile(&mut h, x, y));
    let i = an_item.then(|| item(&mut h, x, y));
    let mut on = 0;
    for _ in 0..12 {
        step_for(&mut h, cls);
        on += i32::from(h.w.actors.actors.contains(id) && ray_of(&h, id).hit_on);
        if let Some(p) = p {
            hold_projectile(&mut h, p, x, y);
        }
        if let Some(i) = i {
            hold_item(&mut h, i, x, y);
        }
    }
    assert!(on > 0, "{cls}: the HitBox was on");
    Some(match (p, i) {
        (Some(p), _) => h.w.actors.projectiles.get(p).is_none_or(|p| p.dead),
        (_, Some(i)) => h.w.actors.items.get(i).is_none_or(|i| i.dead),
        _ => false,
    })
}

/// The store's classes: ProjectileAttackType 4 (the value Enum_ProjectileType's Names give its NewEnumerator5), the
/// Down ray's from its parent, no On Hit Buffs, and a packet that deals once to each actor.
#[test]
fn the_rays_class_data() {
    let Some(mut h) = match_of(1) else { return };
    for cls in [RAY, RAY_DOWN] {
        let name = h.w.lit(cls);
        let def = mvs_sim::fighter::common::actor_def(&h.w, ActorRef::Fighter(h.fighter(0)), name).expect("its data");
        assert_eq!(def.p.get("ProjectileAttackType").and_then(mvs_data::value::Value::as_f64), Some(4.0), "{cls}");
        let rows = def.p.get("On Hit Buffs").and_then(|o| o.as_obj()?.get("OnHitBuffs")?.as_arr().map(<[_]>::len));
        assert_eq!(rows.unwrap_or(0), 0, "{cls}: rows");
        let id = ray(&mut h, cls);
        let hit = &ray_of(&h, id).hit;
        assert_eq!((hit.destroy_projectiles, hit.hit_each_actor_only_once), (Some(true), Some(true)), "{cls}");
        assert_ne!(hit.do_los_check, Some(true), "{cls}: DoLOSCheck");
    }
}

#[test]
fn a_ray_destroys_the_projectile_and_the_item_it_crosses() {
    // The ray's width is 30 (Down: 15), the sandwich's and the gem's hurt shapes far under 300.
    for (cls, along) in [(RAY, 300.0), (RAY_DOWN, 150.0)] {
        for an_item in [false, true] {
            let what = format!("{cls}, {}", if an_item { "an item" } else { "a projectile" });
            let Some(crossed) = run(cls, 1, along, 0.0, an_item) else { return };
            assert!(crossed, "{what}: crossed");
            assert_eq!(run(cls, 1, along, 300.0, an_item), Some(false), "{what}: beside it");
            assert_eq!(run(cls, 0, along, 0.0, an_item), Some(false), "{what}: its own team's");
        }
    }
}

/// HitEachActorOnlyOnce: a projectile with health left takes one hit, also when it leaves the ray and comes back.
#[test]
fn a_ray_deals_to_each_actor_once() {
    for (cls, along) in [(RAY, 300.0), (RAY_DOWN, 150.0)] {
        let Some(mut h) = match_for(cls, 1) else { return };
        let id = ray(&mut h, cls);
        let s = ray_of(&h, id);
        let (x, y) = if s.down { (s.x, s.y - along) } else { (s.x + along * s.facing, s.y) };
        let p = projectile(&mut h, x, y);
        h.w.actors.projectiles.get_mut(p).expect("it lives").health = 100.0;
        let me = ActorRef::Projectile(p);
        let mut seen = Vec::new();
        for n in 0..14 {
            step_for(&mut h, cls);
            let Some(a) = h.w.actors.actors.get(id) else { break };
            assert!(!a.dead, "{cls}: tick {n}");
            seen.push((ray_of(&h, id).over.contains(&me), h.w.actors.projectiles.get(p).expect("it lives").health));
            // out of the ray for two ticks, then back
            let away = if (6..8).contains(&n) { 1000.0 } else { 0.0 };
            let (px, py) = if cls == RAY_DOWN { (x + away, y) } else { (x, y + away) };
            hold_projectile(&mut h, p, px, py);
        }
        let dealt = seen.windows(2).filter(|v| v[0].1 != v[1].1).count() + usize::from(seen[0].1 != 100.0);
        let begun = seen.windows(2).filter(|v| !v[0].0 && v[1].0).count() + usize::from(seen[0].0);
        assert_eq!((begun, dealt), (2, 1), "{cls}: the overlaps and the hits: {seen:?}");
        assert_eq!(seen.last().expect("ticks").1, 92.0, "{cls}: its Damage 8");
        assert!(ray_of(&h, id).once.contains(&me));
    }
}

/// A moved capsule meets what lies on its way alone, and holds only what it ends over.
#[test]
fn a_swept_capsule_meets_what_it_passes() {
    let Some(mut h) = match_of(1) else { return };
    let id = ray(&mut h, RAY);
    let s = ray_of(&h, id);
    let (x, y, mut hit) = (s.x, s.y + 600.0, s.hit.clone());
    hit.hit_each_actor_only_once = Some(false);
    let types = actor_body_types(
        mvs_sim::fighter::common::actor_def(&h.w, ActorRef::Fighter(h.fighter(0)), h.w.lit(RAY))
            .expect("the ray's class data")
            .components
            .get("HitBox")
            .and_then(mvs_data::value::Value::as_obj),
    );
    assert!(!types.is_empty(), "the HitBox template's responses");
    let passed = projectile(&mut h, x, y);
    let ended = projectile(&mut h, x, y + 500.0);
    for p in [passed, ended] {
        h.w.actors.projectiles.get_mut(p).expect("it lives").health = 100.0;
    }
    let (mut over, mut once) = (indexmap::IndexSet::new(), indexmap::IndexSet::new());
    let health = |h: &Harness, p| h.w.actors.projectiles.get(p).expect("it lives").health;
    let swept = HitShape::Capsule { x0: x, y0: y - 500.0, x, y: y + 500.0, sx: 50.0, sy: 0.0, r: 30.0 };
    hit_box_actor_hits(&mut h.w, ActorRef::Actor(id), &hit, &types, Some(swept), &mut over, &mut once);
    assert_eq!((health(&h, passed), health(&h, ended)), (92.0, 92.0), "the way and its end");
    assert_eq!(over.iter().copied().collect::<Vec<_>>(), [ActorRef::Projectile(ended)]);
    let rests = HitShape::Capsule { x0: x, y0: y + 500.0, x, y: y + 500.0, sx: 50.0, sy: 0.0, r: 30.0 };
    hit_box_actor_hits(&mut h.w, ActorRef::Actor(id), &hit, &types, Some(rests), &mut over, &mut once);
    assert_eq!((health(&h, passed), health(&h, ended)), (92.0, 92.0), "an overlap that goes on deals no more");
}

/// The Court's walls (hazards on): a ray that crosses one takes its Damage off the wall's HP, once.
#[test]
fn a_ray_damages_a_stage_actor_once() {
    let players = vec![player("marvin", 0), player("shaggy", 1)];
    let setup = MatchSetup { players, allow_hazards: true, ..MatchSetup::default() };
    let Some(mut h) = harness::fresh_on(&setup, 1, "m010") else { return };
    for _ in 0..LANDED {
        step(&mut h);
    }
    let m = h.fighter(0);
    let mut body = Vec::new();
    let (slot, at) = (0..16)
        .find_map(|i| {
            let a = h.w.stage_run.as_ref()?.actors.get(i as usize)?;
            let k = *h.w.registry.stage_actors.get(a.cls.name())?;
            stage_hurt(&mut h.w, &k, ActorRef::Stage(i), &mut body)?;
            match &body[0] {
                StageHurt::Box(b) => Some((i, b.x)),
                _ => None,
            }
        })
        .expect("a wall with its collision on");
    // Marvin's ray reaches the wall from 300 away, whichever way he faces.
    let facing = h.w.fighter(m).body.facing_dir;
    h.w.fighter_mut(m).body.x = at - 300.0 * facing;
    let hp = wall(&h.w, slot).hp;
    let id = ray(&mut h, RAY);
    let mut seen = Vec::new();
    for _ in 0..14 {
        step(&mut h);
        if !h.w.actors.actors.contains(id) {
            break;
        }
        seen.push(wall(&h.w, slot).hp);
    }
    assert_eq!(seen.iter().find(|&&v| v != hp).copied(), Some(hp - 8.0), "{seen:?}");
    assert_eq!(seen.last().copied(), Some(hp - 8.0), "{seen:?}");
}

/// Puts the actor `v`, one of the classes below, at rest at (x, y): the middle of its hurt shape.
fn hold_actor(h: &mut Harness, v: ActorRef, x: Real, y: Real) {
    match v {
        ActorRef::Projectile(p) => hold_projectile(h, p, x, y),
        ActorRef::Actor(a) => match h.w.actors.actors.get_mut(a).map(|a| &mut a.state) {
            Some(WorldActorState::HarleyBomb(b)) => (b.x, b.y, b.state) = (x, y, 1),
            Some(WorldActorState::JackBox(j)) => (j.x, j.y, j.grounded) = (x, y - 60.0, false),
            Some(WorldActorState::MouseTrap(t)) => (t.x, t.y) = (x, y),
            _ => {}
        },
        _ => {}
    }
}

/// Whether `v` took damage: the bomb is gone, the box exploded, the trap sprang, the boombox detonated.
fn set_off(h: &Harness, v: ActorRef) -> bool {
    match v {
        ActorRef::Projectile(p) => h.w.actors.projectiles.get(p).is_none_or(|p| match &p.ext {
            ProjectileExt::BoomBox(b) => b.detonations > 0,
            _ => p.dead,
        }),
        ActorRef::Actor(a) => h.w.actors.actors.get(a).is_none_or(|a| match &a.state {
            WorldActorState::JackBox(j) => j.exploded,
            WorldActorState::MouseTrap(t) => t.sprung,
            _ => a.dead,
        }),
        _ => false,
    }
}

/// HarleyBomb, HarleyJackInTheBox, the mouse trap and the boombox are IsProjectile: the ray has no CanProjectileClank,
/// so it does not clank with the two of Harley's, and its DestroyProjectiles damages each of the four of another team.
#[test]
fn a_ray_sets_off_bombs_boxes_traps_and_boomboxes_without_a_clank() {
    let victims = [
        ("harley", "HarleyBomb_C"),
        ("harley", "HarleyJackInTheBox_C"),
        ("tomandjerry", "MouseTrap_SpawnedActor_C"),
        ("stripe", "BoomBox_SpawnedActor_C"),
    ];
    for (who, cls) in victims {
        for (team, across, want) in [(1, 0.0, true), (1, 300.0, false), (0, 0.0, false)] {
            let players = vec![player("marvin", 0), player(who, team), player("shaggy", 2)];
            let Some(mut h) = harness::fresh(&MatchSetup { players, ..MatchSetup::default() }, 1) else { return };
            for _ in 0..LANDED {
                step(&mut h);
            }
            let (m, f) = (h.fighter(0), h.fighter(1));
            let (x, facing) = (h.w.fighter(m).body.x, h.w.fighter(m).body.facing_dir);
            for n in 1..3 {
                let f = h.fighter(n);
                h.w.fighter_mut(f).body.x = x + 1200.0 * facing;
            }
            let id = ray(&mut h, RAY);
            let s = ray_of(&h, id);
            let (x, y) = (s.x + 300.0 * s.facing, s.y + across);
            let name = h.w.lit(cls);
            let v = if cls.starts_with("BoomBox") {
                let p = comp_spawn_projectile(&mut h.w, f, name, x, y, [Some(0.0); 3], 0.0, 0.0, None);
                ActorRef::Projectile(p.expect("the boombox"))
            } else {
                let r = SpawnRequest {
                    cls: name,
                    n: NotifyRef { montage: Name::NONE, index: 0 },
                    attack_id: h.w.fighter(f).decay.attack_count,
                    foreign: Foreign::None,
                    copy: None,
                    charge: None,
                    aim: None,
                    props: Some(Arc::new(Props::new())),
                    instigator: None,
                    origin: Some(V2 { x, y }),
                };
                ActorRef::Actor(spawn_world_actor(&mut h.w, f, &r).expect("it spawns"))
            };
            let mut on = false;
            for _ in 0..12 {
                hold_actor(&mut h, v, x, y);
                step(&mut h);
                on |= h.w.actors.actors.contains(id) && ray_of(&h, id).hit_on;
            }
            assert!(on, "{cls}: the HitBox was on");
            assert_eq!(set_off(&h, v), want, "{cls}, team {team}, {across} beside");
        }
    }
}

/// A Down ray as play makes it: Marvin jumps and attacks down by input alone, no state written, and his own montage
/// spawns the ray, which destroys an enemy's projectile below his socket.
#[test]
fn a_down_ray_of_marvins_own_attack_destroys_a_projectile() {
    let Some(mut h) = match_of(1) else { return };
    let m = h.fighter(0);
    let play = |h: &mut Harness, i: InputState| h.step(&[i, NO_INPUT, NO_INPUT, NO_INPUT]);
    for _ in 0..12 {
        play(&mut h, InputState { jump: true, ..NO_INPUT });
    }
    assert!(!mvs_sim::fighter::grounded(&h.w, m), "the jump takes him off the floor");
    let down = InputState { y: -1.0, attack: true, ..NO_INPUT };
    play(&mut h, down);
    let mut shot: Option<(ProjectileId, Real, Real)> = None;
    let mut on = false;
    for _ in 0..60 {
        play(&mut h, InputState { y: -1.0, ..NO_INPUT });
        let at = h.w.actors.actors.iter().find_map(|(_, a)| match &a.state {
            WorldActorState::Ray(s) if !a.dead => Some((s.down, s.x, s.y, s.hit_on)),
            _ => None,
        });
        if let Some((is_down, x, y, hit_on)) = at {
            assert!(is_down, "the Down ray");
            assert!(!mvs_sim::fighter::grounded(&h.w, m), "its Marvin is in the air");
            on |= hit_on;
            // kept 60 under the socket, which falls with Marvin
            let p = shot.map_or_else(|| projectile(&mut h, x, y - 60.0), |s| s.0);
            hold_projectile(&mut h, p, x, y - 60.0);
            shot = Some((p, x, y));
        }
    }
    let (p, ..) = shot.expect("his attack spawns the ray");
    assert!(on, "its HitBox was on");
    assert!(h.w.actors.projectiles.get(p).is_none_or(|p| p.dead), "the projectile under him");
}
