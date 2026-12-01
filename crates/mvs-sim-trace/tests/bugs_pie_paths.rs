//! A fighter's hit on a projectile, on fresh Worlds of a team against Shaggy: Bugs's pie turned by a hit of his own
//! or of a team mate (`combat::hits::ally_deflect`: SpawnedActorParent OnHitByAlly), the direction steps of any hit
//! (`combat::hits::fighter_base_dir`) and Marvin's swap shot reflected. Without a store they check nothing.

use mvs_anim::montage::PROXY_NONE;
use mvs_sim::Real;
use mvs_sim::actors::{ActorRef, Projectile, ProjectileId};
use mvs_sim::combat::buffs::has_buff;
use mvs_sim::combat::elem::spawn_actor_buff;
use mvs_sim::combat::hits::fighter_base_dir;
use mvs_sim::combat::phases::fighter_hits_projectile;
use mvs_sim::combat::reflect::reflect_projectile;
use mvs_sim::combat::{DataVec, HitPacket};
use mvs_sim::fighter::FighterId;
use mvs_sim::fighter::anim::montages::start_montage;
use mvs_sim::fighter::common::latent_frames;
use mvs_sim::fighter::moves::V2;
use mvs_sim::input::NO_INPUT;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::snapshot::SnapshotRing;
use mvs_sim::state::hash_of;
use mvs_sim::world::items::spawn_item;
use mvs_sim::world::spawning::comp_spawn_projectile;
use mvs_sim_trace::harness::{self, Harness};

/// The projectiles' speed in these tests.
const SPEED: Real = 1000.0;

const PIE: &str = "PieProjectile_C";

/// `cast` (team 0) against Shaggy, landed.
fn fresh(cast: &[&str]) -> Option<Harness> {
    let player =
        |c: &str, team| MatchPlayer { character: Some(c.to_owned()), team: Some(team), ..MatchPlayer::default() };
    let mut players: Vec<MatchPlayer> = cast.iter().map(|c| player(c, 0)).collect();
    players.push(player("shaggy", 1));
    let setup = MatchSetup { players, ..MatchSetup::default() };
    let mut h = harness::fresh(&setup, 1)?;
    for _ in 0..10 {
        step(&mut h);
    }
    Some(h)
}

fn step(h: &mut Harness) {
    h.step(&vec![NO_INPUT; h.w.players.len()]);
}

/// A projectile `f` throws straight up, high over the stage.
fn throw(h: &mut Harness, f: FighterId, cls: &str) -> ProjectileId {
    let cls = h.w.lit(cls);
    let y = h.w.fighter(f).body.y + 1500.0;
    let up = [Some(0.0), Some(0.0), Some(1.0)];
    let id = comp_spawn_projectile(&mut h.w, f, cls, 0.0, y, up, SPEED, 3250.0, None).expect("it spawns");
    put(h, id, 0.0, y);
    id
}

/// Moves a projectile to (x, y), flying straight up at `SPEED`.
fn put(h: &mut Harness, id: ProjectileId, x: Real, y: Real) {
    let p = h.w.actors.projectiles.get_mut(id).expect("in the list");
    (p.x, p.prev_x, p.y, p.prev_y) = (x, x, y, y);
    (p.vx, p.vy) = (0.0, SPEED);
}

fn at(h: &Harness, id: ProjectileId) -> &Projectile {
    h.w.actors.projectiles.get(id).expect("in the list")
}

/// `f`'s hit on the projectile, from pfgDoDamage @15084 on.
fn hit(h: &mut Harness, f: FighterId, id: ProjectileId, p: &HitPacket, dx: Real, dy: Real) {
    fighter_hits_projectile(&mut h.w, f, id, p, dx, dy, true, 0.0);
}

fn packet() -> HitPacket {
    HitPacket { damage: Some(5.0), base_knock_back: Some(1000.0), ..HitPacket::default() }
}

/// The velocity is along (dx, dy) at `SPEED`, each part within `off`.
fn flies_within(p: &Projectile, dx: Real, dy: Real, off: Real) -> bool {
    let n = mvs_sim::math::ue::size2d([dx, dy]);
    (p.vx - dx / n * SPEED).abs() <= off && (p.vy - dy / n * SPEED).abs() <= off
}

fn flies(p: &Projectile, dx: Real, dy: Real) -> bool {
    flies_within(p, dx, dy, 0.01)
}

#[test]
fn the_owner_and_a_team_mate_turn_the_pie() {
    let Some(mut h) = fresh(&["bugs", "shaggy"]) else { return };
    let (bugs, ally) = (h.fighter(0), h.fighter(1));
    for f in [bugs, ally] {
        for destroy in [None, Some(true)] {
            let id = throw(&mut h, bugs, PIE);
            let before = at(&h, id).clone();
            let p = HitPacket { destroy_projectiles: destroy, ..packet() };
            hit(&mut h, f, id, &p, 0.5, -0.25);
            let pie = at(&h, id);
            assert!(!pie.dead, "the pie lives");
            assert!(flies(pie, 0.5, -0.25), "turned to ({}, {})", pie.vx, pie.vy);
            assert_eq!(pie.owner, Some(bugs));
            assert_eq!(pie.max_speed, before.max_speed);
            assert_eq!(pie.age, before.age);
            assert_eq!(pie.hit.damage, before.hit.damage);
            assert_eq!(pie.hit_set, before.hit_set);
            assert!(pie.healed_allies.is_empty());
        }
    }
    // A hit with no direction stops it.
    let id = throw(&mut h, bugs, PIE);
    hit(&mut h, bugs, id, &packet(), 0.0, 0.0);
    assert_eq!((at(&h, id).vx, at(&h, id).vy), (0.0, 0.0));
}

#[test]
fn an_enemy_does_not_turn_the_pie() {
    let Some(mut h) = fresh(&["bugs", "shaggy"]) else { return };
    let (bugs, enemy) = (h.fighter(0), h.fighter(2));
    let id = throw(&mut h, bugs, PIE);
    hit(&mut h, enemy, id, &packet(), 0.5, -0.25);
    assert!(!at(&h, id).dead && flies(at(&h, id), 0.0, 1.0), "without DestroyProjectiles it flies on");
    hit(&mut h, bugs, id, &packet(), 0.5, -0.25);
    assert!(flies(at(&h, id), 0.5, -0.25), "the enemy's hit left the gate open");
    let id = throw(&mut h, bugs, PIE);
    hit(&mut h, enemy, id, &HitPacket { destroy_projectiles: Some(true), ..packet() }, 0.5, -0.25);
    assert!(h.w.actors.projectiles.get(id).is_none_or(|p| p.dead), "with DestroyProjectiles it dies");
}

/// The DoOnce: a second hit inside AllyDeflectBufferDuration (0.25 s) does nothing, one after it turns the pie again.
#[test]
fn the_gate_opens_after_a_quarter_second() {
    let Some(mut h) = fresh(&["bugs", "shaggy"]) else { return };
    let (bugs, ally) = (h.fighter(0), h.fighter(1));
    let id = throw(&mut h, bugs, PIE);
    let y = at(&h, id).y;
    hit(&mut h, bugs, id, &packet(), 1.0, 0.0);
    assert!(flies(at(&h, id), 1.0, 0.0));
    let mut closed: Real = 0.0;
    loop {
        put(&mut h, id, 0.0, y);
        hit(&mut h, ally, id, &packet(), 1.0, 0.0);
        if flies(at(&h, id), 1.0, 0.0) {
            break;
        }
        assert!(flies(at(&h, id), 0.0, 1.0));
        step(&mut h);
        closed += 1.0;
        assert!(closed < 60.0, "the gate never opened");
    }
    assert_eq!(closed, latent_frames(0.25));
}

/// The gate is saved, loaded and hashed with the World: stepped past its end and loaded back, it is closed again.
#[test]
fn the_gate_is_in_the_snapshot_and_the_hash() {
    let Some(mut h) = fresh(&["bugs", "shaggy"]) else { return };
    let (bugs, ally) = (h.fighter(0), h.fighter(1));
    let id = throw(&mut h, bugs, PIE);
    let y = at(&h, id).y;
    hit(&mut h, bugs, id, &packet(), 1.0, 0.0);
    for _ in 0..5 {
        step(&mut h);
    }
    put(&mut h, id, 0.0, y);
    let mut ring = SnapshotRing::new(1, &h.w);
    ring.save(5, &h.w);
    let saved = hash_of(&h.w);
    let run = |h: &mut Harness| {
        (0..30)
            .map(|_| {
                step(h);
                h.w.events.clear();
                hash_of(&h.w)
            })
            .collect::<Vec<_>>()
    };
    let first = run(&mut h);
    put(&mut h, id, 0.0, y);
    hit(&mut h, ally, id, &packet(), 1.0, 0.0);
    assert!(flies(at(&h, id), 1.0, 0.0), "30 ticks on the gate is open");
    assert!(ring.load(5, &mut h.w));
    assert_eq!(hash_of(&h.w), saved);
    let mut open = h.w.clone();
    open.actors.projectiles.get_mut(id).expect("the pie").deflect_left = 0;
    assert_ne!(hash_of(&open), saved, "the hash tells an open gate from a closed one");
    hit(&mut h, ally, id, &packet(), 1.0, 0.0);
    assert!(flies(at(&h, id), 0.0, 1.0), "loaded back, the gate is closed");
    assert!(ring.load(5, &mut h.w));
    assert_eq!(run(&mut h), first, "the same 30 ticks again");
}

#[test]
fn a_socket_or_vacuum_hit_and_a_class_without_the_flag_do_not_turn() {
    let Some(mut h) = fresh(&["bugs", "shaggy"]) else { return };
    let (bugs, ally) = (h.fighter(0), h.fighter(1));
    let pie = throw(&mut h, bugs, PIE);
    for p in [
        HitPacket { direct_knockback_toward_socket: Some(true), ..packet() },
        HitPacket { direct_knockback_towards_socket: Some(true), ..packet() },
        HitPacket { vacuum_knockback: Some(true), ..packet() },
    ] {
        hit(&mut h, bugs, pie, &p, 1.0, 0.0);
        assert!(flies(at(&h, pie), 0.0, 1.0));
    }
    hit(&mut h, bugs, pie, &packet(), 1.0, 0.0);
    assert!(flies(at(&h, pie), 1.0, 0.0), "those hits left the gate open");
    let sandwich = throw(&mut h, ally, "ShaggySandwichProjectile_C");
    hit(&mut h, ally, sandwich, &packet(), 1.0, 0.0);
    assert!(flies(at(&h, sandwich), 0.0, 1.0));
}

/// `f`, in the air at x 0 and facing right, swings `montage` with the projectile held at (`ox`, `oy`) from him, until
/// `met` holds after a tick. Panics when 60 ticks pass without it.
fn swing(
    h: &mut Harness,
    f: FighterId,
    montage: &str,
    id: ProjectileId,
    (ox, oy): (Real, Real),
    met: impl Fn(&Projectile) -> bool,
) {
    let place = |h: &mut Harness, y: Real| put(h, id, ox, y + oy);
    assert!(swing_over(h, f, montage, place, |h| met(at(h, id))), "{montage} never met it at ({ox}, {oy})");
}

/// The swing, `place` setting the target with the attacker's height ahead of each tick: whether `met` held.
fn swing_over(
    h: &mut Harness,
    f: FighterId,
    montage: &str,
    place: impl Fn(&mut Harness, Real),
    met: impl Fn(&Harness) -> bool,
) -> bool {
    let m = h.w.lit(montage);
    let y = h.w.fighter(f).body.y + 600.0;
    let others: Vec<FighterId> = h.w.players.iter().copied().filter(|&o| o != f).collect();
    for tick in 0..60 {
        let b = &mut h.w.fighter_mut(f).body;
        (b.x, b.prev_x, b.y, b.vx, b.vy, b.facing_dir) = (0.0, 0.0, y, 0.0, 0.0, 1.0);
        for (&o, x) in others.iter().zip([1200.0, -1200.0]) {
            let b = &mut h.w.fighter_mut(o).body;
            (b.x, b.prev_x) = (x, x);
        }
        if tick == 0 {
            start_montage(&mut h.w, f, m, &PROXY_NONE, None);
        }
        place(h, y);
        step(h);
        if met(h) {
            return true;
        }
    }
    false
}

/// A pie turned by a fighter's swing has moved once since: its gravity's share of a tick is in the speed.
const MOVED: Real = 10.0;

/// The whole path, from the Hitframe's box over the pie to the turn: Bugs's bat and a team mate's knee.
#[test]
fn a_swing_of_bugs_and_one_of_a_team_mate_turn_the_pie() {
    for (n, montage, from, kx, ky) in [
        (0, "BugsBunny_Attack_Air_BatSwing_Montage", (150.0, 150.0), 0.2, 0.5),
        (1, "Shaggy_AirAttack_Knee_Montage", (100.0, 0.0), 0.5, 0.2),
    ] {
        let Some(mut h) = fresh(&["bugs", "shaggy"]) else { return };
        let (bugs, f) = (h.fighter(0), h.fighter(n));
        let id = throw(&mut h, bugs, PIE);
        swing(&mut h, f, montage, id, from, |p| p.deflect_left > 0);
        let p = at(&h, id);
        assert!(!p.dead && flies_within(p, kx, ky, MOVED), "{montage}: turned to ({}, {})", p.vx, p.vy);
    }
}

/// KnockBackMirror (@11535-12094) with a projectile as HitActor: one behind the attacker goes the other way.
#[test]
fn a_mirrored_swing_sends_a_pie_behind_the_attacker_the_other_way() {
    for (cast, cls, n, montage, from, kx, ky) in [
        (["bugs", "wonderwoman"], PIE, 1, "WonderWoman_Attack_Sweep_Montage", (50.0, -50.0), -0.1, 0.9),
        (["bugs", "wonderwoman"], PIE, 1, "WonderWoman_Attack_Sweep_Montage", (-50.0, -50.0), 0.1, 0.9),
        (["bugs", "morty"], PIE, 1, "C019_Attack_Down_Scrub_Montage", (50.0, -50.0), 1.0, 1.0),
        (["bugs", "morty"], PIE, 1, "C019_Attack_Down_Scrub_Montage", (-50.0, -50.0), -1.0, 1.0),
    ] {
        let Some(mut h) = fresh(&cast) else { return };
        let (owner, f) = (h.fighter(0), h.fighter(n));
        let id = throw(&mut h, owner, cls);
        swing(&mut h, f, montage, id, from, |p| p.deflect_left > 0);
        let p = at(&h, id);
        assert!(flies_within(p, kx, ky, MOVED), "{montage} {from:?}: turned to ({}, {})", p.vx, p.vy);
    }
}

/// The same for a class with its own `hit_by`: Morty's grenade, by his own swing.
#[test]
fn a_mirrored_swing_sends_a_grenade_behind_the_attacker_the_other_way() {
    for (ox, side) in [(50.0, 1.0), (-50.0, -1.0)] {
        let Some(mut h) = fresh(&["morty", "shaggy"]) else { return };
        let morty = h.fighter(0);
        let id = throw(&mut h, morty, "C019_CookGrenade_C");
        swing(&mut h, morty, "C019_Attack_Down_Scrub_Montage", id, (ox, 0.0), |p| p.vx != 0.0);
        let p = at(&h, id);
        assert!(p.vx * side > 1000.0, "the grenade at {ox} goes {}", p.vx);
    }
}

/// DirectionalKnockback with a projectile: not along the Hitframe's (1, 1), but from the box's centre to the pie.
#[test]
fn a_directional_swing_sends_the_pie_away_from_the_box() {
    let Some(mut h) = fresh(&["bugs", "garnet"]) else { return };
    let (bugs, garnet) = (h.fighter(0), h.fighter(1));
    let id = throw(&mut h, bugs, PIE);
    swing(&mut h, garnet, "Garnet_Attack_Air_N_Montage", id, (-150.0, 100.0), |p| p.deflect_left > 0);
    let p = at(&h, id);
    let speed = mvs_sim::math::ue::size2d([p.vx, p.vy]);
    assert!((speed - SPEED).abs() <= MOVED, "it flies on at ({}, {})", p.vx, p.vy);
    assert!(!flies_within(p, 1.0, 1.0, MOVED), "turned to ({}, {})", p.vx, p.vy);
    // The box's centre is 49 to the left of the pie and 144 over it.
    assert!(p.vx > 0.0 && p.vy < 0.0, "away from the box, to ({}, {})", p.vx, p.vy);
}

/// The steps of the direction, one at a time and together, for either facing.
#[test]
fn the_direction_steps_take_the_hit_actor_s_place() {
    let Some(mut h) = fresh(&["bugs", "shaggy"]) else { return };
    let f = h.fighter(0);
    h.w.fighter_mut(f).body.x = 0.0;
    let d = Some(DataVec { x: Some(0.5), y: Some(0.25), ..DataVec::default() });
    let (front, behind) = (V2 { x: 100.0, y: 0.0 }, V2 { x: -100.0, y: 0.0 });
    let hit = Some(V2 { x: 70.0, y: -40.0 });
    for face in [1.0, -1.0] {
        h.w.fighter_mut(f).body.facing_dir = face;
        let dir = |p: &HitPacket, vic, at| {
            let v = fighter_base_dir(&h.w, f, p, d, vic, at);
            (v.x, v.y)
        };
        let ignore = HitPacket { ignore_facing: Some(true), ..packet() };
        let mirror = HitPacket { knock_back_mirror: Some(true), ..packet() };
        let directional = HitPacket { directional_knockback: Some(true), ..packet() };
        let both = HitPacket { knock_back_mirror: Some(true), ..directional.clone() };
        assert_eq!(dir(&packet(), behind, hit), (0.5 * face, 0.25));
        assert_eq!(dir(&ignore, front, hit), (-0.5, 0.25));
        // (front and behind are for the right facing: the mirror sends a HitActor away from the attacker)
        assert_eq!(dir(&mirror, front, hit), (0.5, 0.25));
        assert_eq!(dir(&mirror, behind, hit), (-0.5, 0.25));
        assert_eq!(dir(&mirror, V2 { x: 0.0, y: 0.0 }, hit), (-0.5 * face, 0.25), "equal counts as behind");
        assert_eq!(dir(&directional, front, hit), (30.0, 40.0));
        assert_eq!(dir(&directional, front, None), (0.0, 0.0));
        assert_eq!(dir(&both, front, hit), (30.0 * face, 40.0));
    }
}

/// The same over a damage box, whose hits reach `hit_by` by DamageAndLaunch: Steven's watermelon.
#[test]
fn a_mirrored_swing_sends_a_watermelon_behind_the_attacker_the_other_way() {
    for (ox, side) in [(50.0, 1.0), (-50.0, -1.0)] {
        let Some(mut h) = fresh(&["steven", "morty"]) else { return };
        let (steven, morty) = (h.fighter(0), h.fighter(1));
        let id = throw(&mut h, steven, "HealGrenade_C");
        swing(&mut h, morty, "C019_Attack_Down_Scrub_Montage", id, (ox, 0.0), |p| p.vx != 0.0);
        let p = at(&h, id);
        assert!(p.vx * side > 1000.0, "the watermelon at {ox} goes {}", p.vx);
    }
}

/// A reflected swap shot of Marvin's is the reflector's (`chars::marvin::swap`): its hit pulls Marvin to him.
#[test]
fn a_reflected_swap_shot_pulls_marvin_to_the_reflector() {
    let Some(mut h) = fresh(&["marvin"]) else { return };
    let (marvin, enemy) = (h.fighter(0), h.fighter(1));
    let id = throw(&mut h, marvin, "C018SwapProjectile_C");
    let done = reflect_projectile(&mut h.w, enemy, ActorRef::Projectile(id), V2 { x: 1.0, y: 0.0 }, None);
    assert!(done, "the reflect takes it");
    assert_eq!(at(&h, id).owner, Some(enemy));
    let warp = h.w.lit("Buff_C018ProjectileWarpEnemy_C");
    let y = mvs_sim::fighter::actor_y(&h.w, marvin);
    h.w.fighter_mut(enemy).body.x = 600.0;
    h.w.fighter_mut(marvin).body.x = 0.0;
    let mut pulled = false;
    for _ in 0..60 {
        if !pulled && h.w.actors.projectiles.get(id).is_some_and(|p| !p.dead) {
            put(&mut h, id, 0.0, y);
        }
        step(&mut h);
        pulled |= has_buff(&h.w, marvin, warp);
    }
    let x = h.w.fighter(marvin).body.x;
    assert!(pulled && x > 200.0, "Marvin at {x}, pulled: {pulled}");
}

/// The same over a thrown item: what reads its direction is Black Adam's slow reflect on it (HitByEnemy), which sends
/// the item along the hit. The item's packet has the X of the engine's axes, against the sim's.
#[test]
fn a_mirrored_swing_sends_an_item_behind_the_attacker_the_other_way() {
    for (ox, side) in [(50.0, 1.0), (-50.0, -1.0)] {
        let Some(mut h) = fresh(&["morty", "blackadam"]) else { return };
        let (morty, adam, enemy) = (h.fighter(0), h.fighter(1), h.fighter(2));
        let (cls, buff) = (h.w.lit("Item_Sandwich_C"), h.w.lit("Buff_C021_SlowReflectProjectile_C"));
        let it = spawn_item(&mut h.w, cls, enemy, 0.0, 1500.0, 0.0, 0.0, false, None).expect("the sandwich");
        // As a throw leaves it, without its hit box.
        let i = h.w.actors.items.get_mut(it).expect("in the list");
        (i.flying, i.thrown, i.sphere_on) = (true, true, true);
        spawn_actor_buff(&mut h.w, ActorRef::Item(it), buff, 0, 5.0, true, Some(adam)).expect("the buff");
        let place = |h: &mut Harness, y: Real| {
            let i = h.w.actors.items.get_mut(it).expect("in the list");
            (i.x, i.y, i.vx, i.vy) = (ox, y, 0.0, 0.0);
        };
        let turned = |h: &Harness| h.w.actors.items.get(it).is_some_and(|i| i.owner == Some(morty));
        assert!(swing_over(&mut h, morty, "C019_Attack_Down_Scrub_Montage", place, turned), "no hit at {ox}");
        let i = h.w.actors.items.get(it).expect("in the list");
        assert!(i.vx * side > 100.0, "the item at {ox} goes {}", i.vx);
    }
}
