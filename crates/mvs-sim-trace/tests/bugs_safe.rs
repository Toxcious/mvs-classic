//! Bugs Bunny's safe, the paths no trace match runs (`chars/bugs/safe.rs`): a safe dropped on the stage floor lands and
//! comes to rest on its body and its hitbox goes off; the same on every solid floor beside the stage block; a side
//! wall it touches as it starts is its landing in the air; its hitbox damages what is no fighter; its target goes
//! with the floor it landed on.

use mvs_anim::montage::PROXY_NONE;
use mvs_sim::Real;
use mvs_sim::World;
use mvs_sim::actors::projectile::ProjectileExt;
use mvs_sim::actors::world_actor::WorldActorState;
use mvs_sim::actors::{ActorRef, ProjectileId};
use mvs_sim::chars::bugs::floor_attach::FloorAttach;
use mvs_sim::chars::bugs::safe::BugsBunnySafe;
use mvs_sim::combat::boxes::obj;
use mvs_sim::events::NotifyRef;
use mvs_sim::fighter::PlatformRef;
use mvs_sim::fighter::anim::montages::start_montage;
use mvs_sim::fighter::body::{floor_anchor, plat};
use mvs_sim::fighter::match_side::{Foreign, SpawnRequest, throw_item};
use mvs_sim::fighter::moves::V2;
use mvs_sim::fighter::traces::box_overlap_actors;
use mvs_sim::input::NO_INPUT;
use mvs_sim::name;
use mvs_sim::names::Name;
use mvs_sim::setup::{MatchPlayer, MatchSetup, Rules, TeamStyle};
use mvs_sim::snapshot::SnapshotRing;
use mvs_sim::state::hash_of;
use mvs_sim::world::items::spawn_and_equip_item;
use mvs_sim::world::spawning::{comp_spawn_projectile, spawn_world_actor};
use mvs_sim::world::stage::{StagePiece, stage_move_to, stage_solid_enable};
use mvs_sim::world::stage_actors::{StageActor, StageActorOwn};
use mvs_sim_trace::harness;

const NONE: [mvs_sim::input::InputState; 2] = [NO_INPUT, NO_INPUT];

fn player(c: &str, bot: bool) -> MatchPlayer {
    MatchPlayer { character: Some(c.to_owned()), bot, ..MatchPlayer::default() }
}

fn state(
    h: &harness::Harness,
    id: ProjectileId,
) -> Option<(mvs_sim::Real, mvs_sim::Real, bool, bool, bool, mvs_sim::Real)> {
    let p = h.w.actors.projectiles.get(id)?;
    let ProjectileExt::BugsBunnySafe(s): &ProjectileExt = &p.ext else { panic!("a safe: {:?}", p.ext) };
    let s: &BugsBunnySafe = s;
    Some((p.x, p.y, s.landed, s.sim, s.box_on, s.hp))
}

/// Bugs spawns the safe high above the floor, straight down at 5000: it lands, simulates, turns its hitbox off and
/// stays at rest on the floor.
#[test]
fn the_safe_lands_and_rests() {
    let setup = MatchSetup { players: vec![player("bugs", false), player("shaggy", true)], ..MatchSetup::default() };
    let Some(mut h) = harness::fresh(&setup, 1) else { return };
    for _ in 0..13 {
        h.step(&NONE);
    }
    let bugs = h.fighter(0);
    let id = comp_spawn_projectile(
        &mut h.w,
        bugs,
        name!("BugsBunnySafe_C"),
        0.0,
        1500.0,
        [Some(0.0), Some(0.0), Some(-1.0)],
        5000.0,
        5000.0,
        None,
    )
    .expect("the safe");
    let (_, _, landed, sim, on, hp) = state(&h, id).expect("alive");
    assert!(!landed && !sim && on);
    assert_eq!(hp, 13.5, "MaxHP 14, less its hit on itself (OnHitByAlly @9613)");
    for _ in 0..90 {
        h.step(&NONE);
    }
    let (_, y, landed, sim, on, _) = state(&h, id).expect("alive");
    assert!(landed && sim, "landed {landed}, simulating {sim}");
    assert!(!on, "the hitbox is off at rest");
    for _ in 0..30 {
        h.step(&NONE);
    }
    let (_, y2, ..) = state(&h, id).expect("alive");
    assert_eq!(y, y2, "at rest");
    assert!(y < 1500.0);
}

// ---------------------------------------------------------------- the stage's solids

/// A World of Bugs against Shaggy on `stage`, 13 ticks in.
fn on_stage(stage: &str, hazards: bool) -> Option<harness::Harness> {
    let setup = MatchSetup {
        players: vec![player("bugs", false), player("shaggy", false)],
        allow_hazards: hazards,
        ..MatchSetup::default()
    };
    let mut h = harness::fresh_on(&setup, 1, stage)?;
    for _ in 0..13 {
        h.step(&NONE);
    }
    // Out of every safe's way.
    for (n, x) in [(0, -600.0), (1, 600.0)] {
        let f = h.fighter(n);
        h.w.fighter_mut(f).body.x = x;
    }
    Some(h)
}

/// A safe of Bugs's at (x, y), straight down at 5000, as his target spawns it (its push-out included).
fn spawn(h: &mut harness::Harness, x: mvs_sim::Real, y: mvs_sim::Real) -> ProjectileId {
    let bugs = h.fighter(0);
    let down = [Some(0.0), Some(0.0), Some(-1.0)];
    comp_spawn_projectile(&mut h.w, bugs, name!("BugsBunnySafe_C"), x, y, down, 5000.0, 5000.0, None).expect("the safe")
}

/// A safe dropped at `x` from 1400 over the floor's `top` lands on it: the Capsule (radius 170) on the top, the
/// hitbox on until it has landed and off at rest.
fn lands_on(stage: &str, hazards: bool, x: mvs_sim::Real, top: mvs_sim::Real) {
    let Some(mut h) = on_stage(stage, hazards) else { return };
    let id = spawn(&mut h, x, top + 1400.0);
    let at = format!("{stage} (hazards {hazards}) x {x}");
    for t in 0..120 {
        let (_, _, landed, _, on, _) = state(&h, id).unwrap_or_else(|| panic!("{at}: gone at tick {t}"));
        assert!(landed || on, "{at}: in flight its hitbox is on");
        h.step(&NONE);
    }
    let (sx, y, landed, sim, on, hp) = state(&h, id).unwrap_or_else(|| panic!("{at}: gone"));
    assert!(landed && sim && !on, "{at}: landed {landed}, simulating {sim}, hitbox {on}");
    assert!((y - (top + 170.0)).abs() < 0.1 && (sx - x).abs() < 0.1, "{at}: rests at ({sx}, {y}), the top {top}");
    assert_eq!(hp, 13.5, "{at}: nothing hit it but itself as it spawned");
    h.step(&NONE);
    assert_eq!(state(&h, id).map(|s| s.1), Some(y), "{at}: at rest");
}

/// Every floor piece of both Haunted Mansions (profile Floor, WorldStatic, top -9): the left outer floor (the stage
/// block), the left trapdoor, the centre, the right trapdoor and the right outer floor.
#[test]
fn the_safe_lands_on_every_mansion_floor() {
    for stage in ["scoobydoo", "scoobydoo_noroof"] {
        for x in [-1966.0, -967.0, 0.0, 974.0, 1966.0] {
            lands_on(stage, false, x, -9.0);
        }
        lands_on(stage, true, -967.0, -9.0);
        lands_on(stage, true, 967.0, -9.0);
    }
}

/// The floors beside the block elsewhere: the split EDGE's right half and the Throne Room's right side.
#[test]
fn the_safe_lands_beside_the_block_of_other_stages() {
    lands_on("trophyroom_2platforms", false, 1300.0, -196.0);
    lands_on("m008", false, 2000.0, 16.0);
}

/// The two ScoobyWall_C's slots.
fn walls(w: &World) -> Vec<u32> {
    let run = w.stage_run.as_ref().expect("the stage's actors");
    (0..).zip(&run.actors).filter(|(_, a)| matches!(a.own, StageActorOwn::ScoobyWall(_))).map(|(i, _)| i).collect()
}

/// A wall's HP and whether it is broken.
fn wall(w: &World, slot: u32) -> (Real, bool) {
    let a = &w.stage_run.as_ref().expect("the stage's actors").actors[slot as usize];
    let StageActorOwn::ScoobyWall(s) = &a.own else { panic!("a wall") };
    (s.hp, a.dead)
}

fn set_wall_hp(h: &mut harness::Harness, slot: u32, hp: Real) {
    assert!(!wall(&h.w, slot).1, "wall {slot} is broken");
    let a = &mut h.w.stage_run.as_mut().expect("the stage's actors").actors[slot as usize];
    let StageActorOwn::ScoobyWall(s) = &mut a.own else { panic!("a wall") };
    s.hp = hp;
}

/// Both walls back to their 10 HP; none may be broken.
fn heal_walls(h: &mut harness::Harness) {
    for slot in walls(&h.w) {
        set_wall_hp(h, slot, 10.0);
    }
}

/// The Mansion's side walls (inner faces x -2300 and 2300): the spawn push-out adds no gap, so the Capsule's first
/// pass starts in exact contact (an overlap under p.EncroachEpsilon 0.15 is not pushed out and starts in contact
/// too): a hit at time 0, although the safe moves along the wall. Clear of the wall it is not hit. The heights are
/// those where the wall is all it touches: higher up (from about y 1495) the roof map's ceiling moves the spawn place
/// too, which is not checked here.
#[test]
fn a_safe_touching_a_mansion_wall_is_hit_as_it_starts() {
    for stage in ["scoobydoo", "scoobydoo_noroof"] {
        let Some(mut h) = on_stage(stage, false) else { return };
        for side in [-1.0, 1.0] {
            for i in 0..80 {
                let x = side * (2130.0 + mvs_sim::math::narrow(f64::from(i) * 2.1107));
                let y = 1300.0 + mvs_sim::math::narrow(f64::from(i) * 2.31);
                heal_walls(&mut h); // (each safe's hitbox takes 6 HP of its 10)
                let id = spawn(&mut h, x, y);
                h.step(&NONE);
                let (sx, sy, landed, ..) = state(&h, id).expect("alive");
                assert!(landed && sy == y, "{stage} x {x}: at ({sx}, {sy}) from {y}, landed {landed}");
                assert!((sx.abs() - 2130.0).abs() <= 0.15, "{stage} x {x}: beside the wall, at {sx}");
            }
            for over in [0.05, 0.1] {
                heal_walls(&mut h);
                let id = spawn(&mut h, side * (2130.0 + over), 1400.0);
                h.step(&NONE);
                let (_, y, landed, ..) = state(&h, id).expect("alive");
                assert!(landed && y == 1400.0, "{stage} side {side}: {over} into the wall is a hit");
            }
            heal_walls(&mut h);
            let id = spawn(&mut h, side * 2129.5, 1400.0);
            h.step(&NONE);
            let (_, y, landed, ..) = state(&h, id).expect("alive");
            assert!(!landed && y < 1400.0, "{stage} side {side}: clear of the wall it flies on");
        }
    }
}

/// What a safe beside a Mansion wall does after that hit: its place stays for the Delay(0.02) (@2200), then (@168-646)
/// the hitbox is off (ReceiveTick @5376 may turn it off first: stopped, and BufferForHitboxActivate since its last
/// hit), the Capsule simulates from velocity 0 and it falls along the wall, bounces and comes to rest on the floor,
/// where it works as a safe on the stage block does ([`works`]).
#[test]
fn a_safe_beside_a_mansion_wall_falls_to_rest_and_works_on() {
    for stage in ["scoobydoo", "scoobydoo_noroof"] {
        for x in [-2200.0, 2200.0] {
            let Some(mut h) = on_stage(stage, false) else { return };
            let id = spawn(&mut h, x, 1300.0);
            h.step(&NONE);
            let (wx, y, landed, sim, ..) = state(&h, id).expect("alive");
            assert!(y == 1300.0 && landed && !sim, "{stage} {x}: the hit, ({wx}, {y}) {landed} {sim}");
            let mut n = 0;
            while !state(&h, id).expect("alive").3 {
                n += 1;
                assert!(n <= 3, "{stage} {x}: the Delay(0.02) is over");
                h.step(&NONE);
            }
            let (_, mut last, _, _, on, _) = state(&h, id).expect("alive");
            assert!(!on && (1299.0..=1300.0).contains(&last), "{stage} {x}: from rest, at {last}, hitbox {on}");
            let mut fell = false;
            for t in 0..300 {
                h.step(&NONE);
                let (sx, sy, _, _, on, _) = state(&h, id).unwrap_or_else(|| panic!("{stage} {x}: gone at {t}"));
                assert!(!on, "{stage} {x} tick {t}: its hitbox is off");
                fell |= sy < 200.0;
                assert!(fell || sy < last, "{stage} {x} tick {t}: it falls to the floor ({last} to {sy})");
                assert!((sx - wx).abs() < 0.1, "{stage} {x} tick {t}: along the wall ({wx}), at {sx}");
                last = sy;
            }
            assert!((last - 161.0).abs() < 0.1, "{stage} {x}: rests on the floor, at {last}");
            works(&mut h, id, wx.signum());
        }
        // The same on the block, away from the walls.
        let Some(mut h) = on_stage(stage, false) else { return };
        let id = spawn(&mut h, -1966.0, 1300.0);
        for _ in 0..150 {
            h.step(&NONE);
        }
        works(&mut h, id, 0.0);
    }
}

/// The safe `id` at rest takes damage, is a body of the traces and is knocked by Bugs away from the wall on side
/// `wall` (0: none), then back, where the wall holds it. The knocks are short: it does not reach a fighter. Beside a
/// wall each of its hits costs it 3 HP: the one as it spawned, one as the first knock turns its hitbox on there, and
/// one as it comes back (the wall, of 1000 HP here so that it holds, takes 6 of the last two each). Each time its
/// hitbox turns on (the spawn, each knock) it hits itself for 0.5.
fn works(h: &mut harness::Harness, id: ProjectileId, wall: mvs_sim::Real) {
    let hooks = mvs_sim::actors::projectile::hooks_of(&h.w, id).expect("the safe's hooks");
    let (a, bugs, shaggy) = (ActorRef::Projectile(id), h.fighter(0), h.fighter(1));
    let (x0, y0, ..) = state(h, id).expect("alive");
    let mut bodies = Vec::new();
    hooks.bodies.expect("bodies")(&h.w, a, &mut bodies);
    assert!(bodies.len() == 1 && (bodies[0].ax, bodies[0].ay) == (x0, y0), "its DamageCollision is a body of traces");
    assert!(hooks.damage_box.expect("a damage box")(&h.w, id).is_some(), "a hit can reach it");
    let cost = if wall == 0.0 { 0.0 } else { 3.0 };
    assert_eq!(state(h, id).expect("alive").5, 13.5 - cost, "what it spawned with, less its own hit and the wall's");
    (hooks.any_damage.expect("any damage"))(&mut h.w, id, 1.0, ActorRef::Fighter(shaggy));
    assert_eq!(state(h, id).expect("alive").5, 12.5 - cost, "ReceiveAnyDamage @6603");
    let slot = (wall != 0.0).then(|| wall_at(&h.w, wall));
    let mut wall_hp = 1000.0;
    if let Some(slot) = slot {
        set_wall_hp(h, slot, wall_hp);
    }
    let out = if wall == 0.0 { 1.0 } else { -wall };
    let (mut from, mut hp) = (x0, 12.5 - cost);
    for dir in [out, -out] {
        (hooks.hit_by.expect("hit by"))(&mut h.w, id, true, dir, 0.0, 400.0, 0, Some(ActorRef::Fighter(bugs)));
        hp -= 1.0 + cost; // OnHitByAlly @9355 for the knock and for its own hit, and the wall's hit
        wall_hp -= 2.0 * cost;
        assert!(state(h, id).expect("alive").4, "KnockbackSafe @9697 turns its hitbox on");
        for _ in 0..200 {
            h.step(&NONE);
            let x = state(h, id).expect("alive").0;
            assert!(wall == 0.0 || x * wall <= 2130.1, "the wall holds it, at {x}");
        }
        let (x, y, _, sim, on, left) = state(h, id).expect("alive");
        assert!((x - from) * dir > 50.0, "knocked from {from} to {x} (side {dir})");
        assert!(sim && !on && left == hp, "simulating {sim}, hitbox {on} (slow again), HP {left}");
        assert!((y - y0).abs() < 0.1, "on the floor, at {y}");
        if let Some(slot) = slot {
            assert_eq!(self::wall(&h.w, slot), (wall_hp, false), "6 a hit, one a knock (side {dir})");
        }
        from = x;
    }
}

/// The safe's x, y and HP, and the damage Shaggy has.
type Knocked = ((mvs_sim::Real, mvs_sim::Real, mvs_sim::Real), mvs_sim::Real);

/// The safe's places and HP of the 30 ticks behind a knock of 2000 toward Shaggy's side (it is at the wall, which costs
/// it HP too, on the 34th), and the damage Shaggy has at each one's end, with Shaggy at `shaggy_x` (all the two runs
/// below differ in).
fn knocked(shaggy_x: mvs_sim::Real) -> Option<Vec<Knocked>> {
    let mut h = on_stage("scoobydoo", false)?;
    let (bugs, shaggy) = (h.fighter(0), h.fighter(1));
    h.w.fighter_mut(shaggy).body.x = shaggy_x;
    let id = spawn(&mut h, 0.0, 1000.0);
    for _ in 0..200 {
        h.step(&NONE);
    }
    let hooks = mvs_sim::actors::projectile::hooks_of(&h.w, id).expect("the safe's hooks");
    (hooks.hit_by.expect("hit by"))(&mut h.w, id, true, 1.0, 0.0, 2000.0, 0, Some(ActorRef::Fighter(bugs)));
    let mut log = Vec::new();
    for _ in 0..30 {
        h.step(&NONE);
        let (x, y, _, _, _, hp) = state(&h, id).expect("alive");
        log.push(((x, y, hp), h.w.fighter(shaggy).stats.damage));
    }
    Some(log)
}

/// The Hitbox's begin overlap @4248 costs the safe 3 HP. Two runs that differ only in where Shaggy stands: in his way
/// the safe is the control's, tick for tick, up to the tick its hitbox first damages him, and loses exactly 3 HP on
/// that tick and no other; out of its way Shaggy is never damaged and the safe only loses 0.5 for its own hit as it spawned, 0.5 for
/// the knock (@9355) and 0.5 for its own hit as the knock turns its hitbox on.
#[test]
fn a_knocked_safe_loses_3_hp_on_the_fighter_it_hits() {
    let (Some(met), Some(clear)) = (knocked(600.0), knocked(-1500.0)) else { return };
    assert!(clear.iter().all(|&((_, _, hp), dmg)| hp == 12.5 && dmg == 0.0), "the control: {clear:?}");
    let hit = met.iter().position(|&(_, dmg)| dmg > 0.0).expect("it meets Shaggy");
    assert!(hit > 0, "it reaches him after the knock");
    for (t, (m, c)) in met.iter().zip(&clear).enumerate() {
        if t < hit {
            assert_eq!(m, c, "tick {t}: the same as the control up to the contact");
        } else {
            assert_eq!(m.0.2, 9.5, "tick {t}: 3 HP lost at the contact (tick {hit}), no more");
        }
    }
}

// ---------------------------------------------------------------- what is no fighter

/// What the Hitbox has hit and overlaps that is no fighter.
fn actor_sets(w: &World, id: ProjectileId) -> (Vec<ActorRef>, Vec<ActorRef>) {
    let ProjectileExt::BugsBunnySafe(s) = &w.actors.projectiles.get(id).expect("alive").ext else { panic!("a safe") };
    (s.actor_hits.iter().copied().collect(), s.actors_inside.iter().copied().collect())
}

/// The wall on side `side` of x.
fn wall_at(w: &World, side: Real) -> u32 {
    let placed = w.data.stage.placed.as_deref().expect("the placed actors");
    // (sim x is -UE Y)
    let x = |slot: &u32| {
        let a = &w.stage_run.as_ref().expect("the stage's actors").actors[*slot as usize];
        mvs_sim::math::narrow(-placed[a.index as usize].loc[1])
    };
    walls(w).into_iter().find(|s| x(s) * side > 0.0).expect("a wall on the side")
}

/// A safe spawned beside a Mansion wall takes 6 of its 10 HP and loses 3 of its own, once (and 0.5 as it hits itself). It stops on the wall, so its first Tick (@5376, BufferForHitboxActivate into the match and later) turns
/// the hitbox off before the move's end is tested; the sets go with it. The second safe breaks the wall, whose
/// collision is off then, and is let go: it falls on.
#[test]
fn a_safe_takes_six_hp_from_a_mansion_wall_and_two_break_it() {
    for side in [-1.0, 1.0] {
        let Some(mut h) = on_stage("scoobydoo", false) else { return };
        let slot = wall_at(&h.w, side);
        let wref = ActorRef::Stage(slot);
        for _ in 0..30 {
            h.step(&NONE); // (past the 0.35 s)
        }
        assert_eq!(wall(&h.w, slot), (10.0, false), "side {side}: nothing has hit it yet");
        let id = spawn(&mut h, side * 2200.0, 1300.0);
        assert_eq!(wall(&h.w, slot), (4.0, false), "side {side}: HitBoxDamage's 6 inside the spawn");
        assert_eq!(state(&h, id).expect("alive").5, 10.5, "side {side}: @4591 takes 3, its own hit 0.5");
        let sets = (vec![wref], vec![ActorRef::Projectile(id), wref]);
        assert_eq!(actor_sets(&h.w, id), sets, "side {side}: the wall in HitActors, both overlapped");
        for t in 0..300 {
            h.step(&NONE);
            assert_eq!(wall(&h.w, slot), (4.0, false), "side {side} tick {t}: no second hit");
            let (.., on, hp) = state(&h, id).expect("alive");
            assert!(!on && hp == 10.5, "side {side} tick {t}: hitbox {on}, HP {hp}");
            assert_eq!(actor_sets(&h.w, id), (vec![], vec![]), "side {side} tick {t}: SetHitbox(false) clears them");
        }
        // (NumberOfActorsAllowed 1: this one destroys the first)
        let id = spawn(&mut h, side * 2200.0, 1300.0);
        assert_eq!(wall(&h.w, slot), (-2.0, true), "side {side}: the second breaks it");
        assert_eq!(state(&h, id).expect("alive").5, 10.5, "side {side}");
        h.step(&NONE);
        let (_, y, landed, ..) = state(&h, id).expect("alive");
        assert!(!landed && y < 1300.0, "side {side}: no wall is left to land on, at {y}");
    }
}

/// A safe with no owner is of team -1, the wall's own with no FriendlyFire: CanBeHitBy refuses it, so neither loses HP
/// by it (the safe's 0.5 is its hit on itself as it spawned) and the wall is not in HitActors.
#[test]
fn a_safe_with_no_owner_leaves_the_mansion_wall() {
    let Some(mut h) = on_stage("scoobydoo", false) else { return };
    let slot = wall_at(&h.w, 1.0);
    // Clear of the wall (its sets and the wall are as at the start), then put beside it with no owner.
    let id = spawn(&mut h, 0.0, 1300.0);
    let look = h.fighter(0);
    let p = h.w.actors.projectiles.get_mut(id).expect("alive");
    (p.owner, p.lookup_fighter) = (None, Some(look));
    (p.x, p.prev_x) = (2130.0, 2130.0);
    h.step(&NONE);
    assert_eq!(wall(&h.w, slot), (10.0, false), "refused");
    assert_eq!(state(&h, id).expect("alive").5, 13.5, "@4493: no success, no cost");
    let inside = vec![ActorRef::Projectile(id), ActorRef::Stage(slot)];
    assert_eq!(actor_sets(&h.w, id), (vec![], inside), "overlapped, not in HitActors");
}

/// A snapshot taken while the sets are filled gives the same match again, the state's hash covers them, and they are
/// written to the record and read back. (13 ticks in, the 0.35 s are not over: the hitbox is still on.)
#[test]
fn the_hit_wall_is_kept_by_a_snapshot_and_the_record() {
    let Some(mut h) = on_stage("scoobydoo", false) else { return };
    let id = spawn(&mut h, 2200.0, 1300.0);
    h.step(&NONE);
    let sets = actor_sets(&h.w, id);
    assert!(sets.0.len() == 1 && sets.1.len() == 2, "the wall is in HitActors, it and the safe overlapped: {sets:?}");
    let mut free = h.w.clone();
    let ProjectileExt::BugsBunnySafe(s) = &mut free.actors.projectiles.get_mut(id).expect("alive").ext else {
        panic!()
    };
    s.actor_hits.clear();
    assert_ne!(hash_of(&free), hash_of(&h.w), "the hash tells them");

    let mut fresh = on_stage("scoobydoo", false).expect("as the first");
    let frame = mvs_sim_trace::frame_of(&h.w, &fresh.book, &NONE, &[]).frame;
    let loaded = mvs_sim_trace::load_frame(&mut fresh.w, &fresh.book, &frame);
    assert!(
        !loaded.misses.iter().any(|m| m.contains("actorHits") || m.contains("actorsInside")),
        "{:?}",
        loaded.misses
    );
    let seq = h.w.actors.projectiles.get(id).expect("alive").seq;
    let (new, _) = fresh.w.actors.projectiles.iter().find(|(_, p)| p.seq == seq).expect("the safe");
    assert_eq!(actor_sets(&fresh.w, new), sets, "read back");
    let again = mvs_sim_trace::frame_of(&fresh.w, &fresh.book, &NONE, &[]).frame;
    let diffs = mvs_trace::diff_frames(&frame, &again);
    assert!(!diffs.iter().any(|d| d.path.contains("actorHits") || d.path.contains("actorsInside")), "{diffs:?}");

    let mut ring = SnapshotRing::new(1, &h.w);
    ring.save(5, &h.w);
    let saved = hash_of(&h.w);
    let run = |h: &mut harness::Harness| {
        for _ in 0..60 {
            h.step(&NONE);
        }
        hash_of(&h.w)
    };
    let first = run(&mut h);
    assert!(ring.load(5, &mut h.w));
    assert_eq!(hash_of(&h.w), saved);
    assert_eq!(run(&mut h), first);
}

/// Another Bugs's safe at rest is a ProjectileDestructible body: a safe dropped on it deals it 6 HP, once, and pays 3;
/// one of its own team is refused (CanBeHitBy), so it pays nothing, and the refusal's HitByAlly (DamageAndLaunch
/// @8047) takes 0.5 (OnHitByAlly @9355); a safe with no owner (team -1) is an enemy. Each has lost 0.5 to itself as
/// it spawned.
#[test]
fn a_safe_hits_another_bugs_safe_at_rest() {
    for (by, left) in [(Some(0), (10.5, 7.5)), (Some(1), (13.5, 13.0)), (None, (10.5, 7.5))] {
        let setup = MatchSetup { players: vec![player("bugs", false), player("bugs", false)], ..MatchSetup::default() };
        let Some(mut h) = harness::fresh(&setup, 1) else { return };
        for _ in 0..43 {
            h.step(&NONE);
        }
        for (n, x) in [(0, -900.0), (1, 900.0)] {
            let f = h.fighter(n);
            h.w.fighter_mut(f).body.x = x;
        }
        let drop = |h: &mut harness::Harness, n: usize, y: Real| {
            let f = h.fighter(n);
            let down = [Some(0.0), Some(0.0), Some(-1.0)];
            comp_spawn_projectile(&mut h.w, f, name!("BugsBunnySafe_C"), 0.0, y, down, 5000.0, 5000.0, None)
                .expect("the safe")
        };
        let at_rest = drop(&mut h, 1, 1000.0);
        for _ in 0..120 {
            h.step(&NONE);
        }
        let (_, rest_y, _, _, on, hp) = state(&h, at_rest).expect("alive");
        assert!(!on && hp == 13.5, "at rest: hitbox {on}, HP {hp}");
        // (spawned by the other Bugs, then given its owner: NumberOfActorsAllowed 1 would end the one at rest)
        let id = drop(&mut h, 0, rest_y + 1000.0);
        let look = h.fighter(0);
        let owner = by.map(|n| h.fighter(n));
        let p = h.w.actors.projectiles.get_mut(id).expect("alive");
        (p.owner, p.lookup_fighter) = (owner, Some(look));
        for _ in 0..30 {
            h.step(&NONE);
        }
        let (mine, theirs) = (state(&h, id).expect("alive").5, state(&h, at_rest).expect("alive").5);
        assert_eq!((mine, theirs), left, "by {by:?}");
    }
}

/// A thrown item's hits come ahead of the safe's on it (ItemActorParent: its hit box on @372, at its release place
/// @10092, its Sphere on @10251). Shaggy throws a snowball at Bugs, its Sphere in the safe's Hitbox as it is thrown:
/// on that one tick Bugs (whom his own safe does not hit) takes the ball's damage and the safe hits the ball.
#[test]
fn a_thrown_item_hits_ahead_of_the_safe_it_is_thrown_into() {
    let Some(mut h) = on_stage("scoobydoo", false) else { return };
    let (bugs, shaggy) = (h.fighter(0), h.fighter(1));
    h.w.fighter_mut(bugs).body.x = -260.0;
    h.w.fighter_mut(shaggy).body.x = -600.0;
    // (the items' data is read with random items on)
    std::sync::Arc::make_mut(&mut h.w.setup).mutators.push("Mutator_RandomItemSpawns".to_owned());
    let cls = h.w.lit("Item_Snowball_C");
    let ball = spawn_and_equip_item(&mut h.w, shaggy, cls).expect("a snowball");
    let id = spawn(&mut h, 0.0, 900.0);
    // (still falling, its hitbox on)
    while state(&h, id).expect("alive").1 > 360.0 {
        h.step(&NONE);
    }
    let (x, _, _, _, on, hp) = state(&h, id).expect("alive");
    assert!(on && hp == 13.5, "the hitbox is on: {on}, HP {hp}");
    assert_eq!(h.w.fighter(bugs).stats.damage, 0.0);
    let (bx, by) = (h.w.fighter(shaggy).body.x, h.w.fighter(shaggy).body.y);
    throw_item(&mut h.w, shaggy, 1.0, 0.0, Some(V2 { x: x - 310.0 - bx, y: 150.0 - by }));
    h.step(&NONE);
    let gone = h.w.actors.items.get(ball).is_none_or(|i| i.dead);
    let now = (h.w.fighter(bugs).stats.damage, state(&h, id).expect("alive").5, gone, actor_sets(&h.w, id));
    assert!(now.0 > 0.0, "the ball hits Bugs: {now:?}");
    assert!(now.3.0.contains(&ActorRef::Item(ball)), "the safe hits the ball on the same tick: {now:?}");
}

/// The safe's Hitbox overlaps its own DamageCollision: its own team refuses the hit (no 3 HP, not in HitActors), and
/// OnHitByAlly takes 0.5 at 1 HP or more and moves nothing. Once while the box stays on; with no owner (-1 against -1)
/// the same.
#[test]
fn a_safe_hits_itself_as_its_hitbox_turns_on() {
    for owned in [true, false] {
        for (from, to) in [(14.0, 13.5), (1.0, 0.5), (0.9, 0.9)] {
            let Some(mut h) = on_stage("scoobydoo", false) else { return };
            let id = spawn(&mut h, 0.0, 1500.0);
            let me = ActorRef::Projectile(id);
            assert_eq!(state(&h, id).expect("alive").5, 13.5, "as it spawns");
            assert_eq!(actor_sets(&h.w, id), (vec![], vec![me]), "overlapped, not in HitActors");
            // The overlap begins once more, from `from` HP.
            let look = h.fighter(0);
            let p = h.w.actors.projectiles.get_mut(id).expect("alive");
            if !owned {
                (p.owner, p.lookup_fighter) = (None, Some(look));
            }
            let ProjectileExt::BugsBunnySafe(s) = &mut p.ext else { panic!("a safe") };
            s.hp = from;
            s.actors_inside.clear();
            for t in 0..3 {
                h.step(&NONE);
                let (x, _, landed, sim, on, hp) = state(&h, id).expect("alive");
                assert!(on && !landed && !sim && x == 0.0, "owned {owned}: it falls on, its hitbox on");
                assert_eq!(hp, to, "owned {owned}, from {from}, tick {t}");
                assert_eq!(actor_sets(&h.w, id), (vec![], vec![me]), "owned {owned}, from {from}, tick {t}");
            }
        }
    }
}

/// Bugs (or `first`) against a second Bugs, both out of the way, 13 ticks in.
fn against(first: &str) -> Option<harness::Harness> {
    let setup = MatchSetup { players: vec![player(first, false), player("bugs", false)], ..MatchSetup::default() };
    let mut h = harness::fresh(&setup, 1)?;
    for _ in 0..13 {
        h.step(&NONE);
    }
    for (n, x) in [(0, -900.0), (1, 900.0)] {
        let f = h.fighter(n);
        h.w.fighter_mut(f).body.x = x;
    }
    Some(h)
}

/// Whether a body of `v` of a damage type is in the Hitbox of the safe `id`, its overlap events aside.
fn in_box(w: &mut World, id: ProjectileId, v: ActorRef) -> bool {
    let p = w.actors.projectiles.get(id).expect("alive");
    let ProjectileExt::BugsBunnySafe(s) = &p.ext else { panic!("a safe") };
    let st = s.st.as_ref().expect("its sizes");
    let (x, y, hx, hy, hd) = (p.x, p.y, st.hit_hx, st.hit_hy, st.hit_hd);
    let types = [obj::DAMAGE_DESTRUCTIBLE, obj::PROJECTILE_DESTRUCTIBLE, obj::ITEM_DESTRUCTIBLE].map(mvs_sim::real);
    box_overlap_actors(w, x, y, hx, hy, hd, &types, &[], mvs_sim::real(obj::HIT_BOX)).contains(&v)
}

/// The second Bugs's safe, spawned at (0, 900).
fn second_safe(h: &mut harness::Harness) -> ProjectileId {
    let f = h.fighter(1);
    let down = [Some(0.0), Some(0.0), Some(-1.0)];
    comp_spawn_projectile(&mut h.w, f, name!("BugsBunnySafe_C"), 0.0, 900.0, down, 5000.0, 5000.0, None)
        .expect("the safe")
}

/// A safe the blast-box clamp moves begins its overlaps in that move, ahead of CurrentHP (@3512) and OnHitByAlly's
/// bind: its own costs nothing and does not begin again as it falls (the build's recordings of the ground special have
/// no OnHitByAlly, those of the air one have).
#[test]
fn a_safe_the_clamp_moves_keeps_its_hp() {
    let Some(mut h) = against("bugs") else { return };
    let id = spawn(&mut h, 0.0, 9000.0);
    let (_, y, landed, _, on, hp) = state(&h, id).expect("alive");
    assert!(y < 9000.0 && on && !landed, "the clamp moves it: y {y}, hitbox {on}, landed {landed}");
    let sets = (vec![], vec![ActorRef::Projectile(id)]);
    assert_eq!((hp, actor_sets(&h.w, id)), (14.0, sets.clone()), "as it spawns");
    for t in 0..5 {
        h.step(&NONE);
        let (.., on, hp) = state(&h, id).expect("alive");
        assert!(on, "tick {t}: it falls on");
        assert_eq!((hp, actor_sets(&h.w, id)), (14.0, sets.clone()), "tick {t}");
    }
}

/// The centre safe of a free-for-all spawns at its stage's spawn area. Where that is off X 0, BeginPlay's move to X 0
/// (@3373) begins its overlaps ahead of CurrentHP, and its own costs nothing; else it costs the 0.5.
#[test]
fn the_centre_safe_keeps_its_hp_where_it_spawns_off_the_plane() {
    for (stage, depth, left) in [
        ("m011", -110.0, 32.0),
        ("scoobydoo", -140.0, 32.0),
        ("m010", 0.0, 31.5),
        ("treehouse", 0.0, 31.5),
        ("trophyroom_2platforms", 0.0, 31.5),
    ] {
        let setup = MatchSetup {
            team_style: TeamStyle::FreeForAll,
            players: ["bugs", "shaggy", "bugs", "shaggy"].map(|c| player(c, false)).to_vec(),
            rules: Some(Rules { knockouts_to_win: 2.0, duration: 90.0, stocks: false }),
            ..MatchSetup::default()
        };
        let Some(mut h) = harness::fresh_on(&setup, 1, stage) else { return };
        assert_eq!(h.w.data.spawn_areas[0].root[0], depth, "{stage}: its spawn area's X");
        let safes = |w: &World| -> Vec<ProjectileId> {
            let list = w.actors.projectiles.iter();
            list.filter(|(_, p)| matches!(p.ext, ProjectileExt::BugsBunnySafe(_))).map(|(id, _)| id).collect()
        };
        for _ in 0..60 {
            if safes(&h.w).is_empty() {
                h.step(&[NO_INPUT; 4]);
            }
        }
        let all = safes(&h.w);
        assert_eq!(all.len(), h.w.data.spawn_areas[0].big_object_x.len(), "{stage}: its centre safes");
        for id in all {
            let (_, _, landed, _, on, hp) = state(&h, id).expect("alive");
            assert!(on && !landed, "{stage}: it falls");
            assert_eq!(hp, left, "{stage}");
            assert_eq!(actor_sets(&h.w, id), (vec![], vec![ActorRef::Projectile(id)]), "{stage}");
        }
    }
}

/// What else it overlaps where the clamp puts it is hit there: an enemy's safe takes 6 and is in HitActors, and the 3
/// HP that costs is taken back; an ally's loses its own 0.5 (its handler is bound).
#[test]
fn a_safe_the_clamp_moves_hits_what_is_there() {
    for (ally, left) in [(false, 8.0), (true, 13.5)] {
        let Some(mut h) = against("bugs") else { return };
        let there = second_safe(&mut h);
        let id = spawn(&mut h, 0.0, 9000.0);
        let (_, top, ..) = state(&h, id).expect("alive");
        // (the same spawn once more, with the other safe where the clamp puts it)
        let f = h.fighter(0);
        let p = h.w.actors.projectiles.get_mut(there).expect("alive");
        (p.y, p.prev_y) = (top, top);
        if ally {
            p.owner = Some(f);
        }
        let ProjectileExt::BugsBunnySafe(s) = &mut p.ext else { panic!("a safe") };
        s.hp = 14.0;
        let id = spawn(&mut h, 0.0, 9000.0);
        assert_eq!(state(&h, there).expect("alive").5, left, "ally {ally}: the one there");
        assert_eq!(state(&h, id).expect("alive").5, 14.0, "ally {ally}: @3512 is behind the hit");
        let (hits, inside) = actor_sets(&h.w, id);
        let other = ActorRef::Projectile(there);
        assert_eq!(hits.contains(&other), !ally, "ally {ally}: {hits:?}");
        assert!(inside.contains(&other) && inside.contains(&ActorRef::Projectile(id)), "ally {ally}: {inside:?}");
    }
}

/// The target's DamageCollision has no overlap events (its template): an enemy safe over it begins no overlap.
#[test]
fn an_enemy_safe_does_not_meet_the_target() {
    let Some(mut h) = against("bugs") else { return };
    let drop = target(&mut h.w, 0.0, 400.0);
    h.w.actors.projectiles.get_mut(drop).expect("alive").y = 900.0;
    let id = second_safe(&mut h);
    assert!(in_box(&mut h.w, id, ActorRef::Projectile(drop)), "its body is in the Hitbox");
    assert_eq!(actor_sets(&h.w, id), (vec![], vec![ActorRef::Projectile(id)]));
    assert_eq!(state(&h, id).expect("alive").5, 13.5);
}

/// A car's HurtCollision has overlap events once a driver has left it (C023A_Car_SpawnedActor @2031; off in its
/// template and from @1447 while it is driven): only then an enemy safe hits it.
#[test]
fn an_enemy_safe_meets_a_car_only_with_its_overlap_events_on() {
    for on in [false, true] {
        let Some(mut h) = against("gizmo") else { return };
        let gizmo = h.fighter(0);
        let cls = h.w.lit(mvs_sim::chars::gizmo::car::CAR);
        let car = comp_spawn_projectile(&mut h.w, gizmo, cls, 0.0, 900.0, [None; 3], 0.0, 0.0, None).expect("the car");
        let p = h.w.actors.projectiles.get_mut(car).expect("alive");
        (p.x, p.y) = (0.0, 900.0);
        let ProjectileExt::GizmoCar(c) = &mut p.ext else { panic!("a car: {:?}", p.ext) };
        assert!(!c.car.hurt_on, "off in the template");
        c.car.hurt_on = on;
        let id = second_safe(&mut h);
        let (me, car) = (ActorRef::Projectile(id), ActorRef::Projectile(car));
        let (hits, inside) = actor_sets(&h.w, id);
        assert!(inside.contains(&me), "on {on}: {inside:?}");
        assert_eq!((hits.contains(&car), inside.contains(&car)), (on, on), "on {on}: {hits:?} {inside:?}");
        assert_eq!(state(&h, id).expect("alive").5, if on { 10.5 } else { 13.5 }, "on {on}");
        if !on {
            assert!(in_box(&mut h.w, id, car), "its body is in the Hitbox");
        }
    }
}

/// Steven's barrier (IsInvulnerableToProjectiles; _Up takes it from its parent) pops the enemy safe's call: it is
/// overlapped, not in HitActors, and neither loses HP by it. The plain barrier, which only his disc leaves, is an _Up
/// given its class.
#[test]
fn an_enemy_safe_does_not_hit_stevens_barrier() {
    for cls in ["Steven_ShieldActor_C", "Steven_ShieldActor_Up_C"] {
        let Some(mut h) = against("steven") else { return };
        let steven = h.fighter(0);
        let r = SpawnRequest {
            cls: h.w.lit("Steven_ShieldActor_Up_C"),
            n: NotifyRef { montage: Name::NONE, index: 0 },
            attack_id: 0,
            foreign: Foreign::None,
            copy: None,
            charge: None,
            aim: None,
            props: Some(std::sync::Arc::default()),
            instigator: None,
            origin: Some(V2 { x: 0.0, y: 900.0 }),
        };
        let shield = spawn_world_actor(&mut h.w, steven, &r).expect("the barrier");
        let cls_name = h.w.lit(cls);
        h.w.actors.actors.get_mut(shield).expect("alive").cls = cls_name;
        let health = |h: &mut harness::Harness| {
            let WorldActorState::StevenShield(s) = &mut h.w.actors.actors.get_mut(shield).expect("alive").state else {
                panic!("a barrier")
            };
            (s.x, s.y) = (0.0, 900.0);
            s.health
        };
        let full = health(&mut h);
        let id = second_safe(&mut h);
        let both = [ActorRef::Projectile(id), ActorRef::Actor(shield)];
        let (hits, inside) = actor_sets(&h.w, id);
        assert!(hits.is_empty() && both.iter().all(|v| inside.contains(v)), "{cls}: {hits:?} {inside:?}");
        assert_eq!((state(&h, id).expect("alive").5, health(&mut h)), (13.5, full), "{cls}");
    }
}

// ---------------------------------------------------------------- the target and its floor

/// Bugs at (`x`, `y`) drops his target: its id, its place set by its BeginPlay. He then stands clear of its strike.
fn target(w: &mut World, x: Real, y: Real) -> ProjectileId {
    let bugs = w.players[0];
    let old = (w.fighter(bugs).body.x, w.fighter(bugs).body.y);
    let b = &mut w.fighter_mut(bugs).body;
    (b.x, b.y) = (x, y);
    let cls = w.lit("BugsBunny_SafeDrop_C");
    let id = comp_spawn_projectile(w, bugs, cls, x, y, [Some(0.0); 3], 0.0, 0.0, None).expect("the target");
    let b = &mut w.fighter_mut(bugs).body;
    (b.x, b.y) = old;
    id
}

/// A target's place and its attachment, `None` once it is gone.
fn drop_state(w: &World, id: ProjectileId) -> Option<(Real, Real, Option<FloorAttach>)> {
    let p = w.actors.projectiles.get(id)?;
    let ProjectileExt::SafeDrop(d) = &p.ext else { panic!("a target: {:?}", p.ext) };
    Some((p.x, p.y, d.attached))
}

fn idle(w: &mut World) {
    w.step(&vec![NO_INPUT; w.players.len()]);
    w.events.clear();
}

/// The safe a target spawned, where it is.
fn spawned_safe(w: &World) -> Option<(Real, Real)> {
    w.actors.projectiles.iter().find(|(_, p)| matches!(p.ext, ProjectileExt::BugsBunnySafe(_))).map(|(_, p)| (p.x, p.y))
}

/// Flips every switch of the Mansion: both trapdoors go down (or up).
fn flip(w: &mut World) {
    let any = w.registry.stage_actors.get("ScoobyElevatorSwitch_C").and_then(|k| k.any_damage).expect("its hook");
    let run = w.stage_run.as_ref().expect("the stage's run");
    let live = |a: &StageActor| matches!(a.own, StageActorOwn::ScoobySwitch(_)) && !a.dead;
    let slots: Vec<usize> = run.actors.iter().enumerate().filter(|(_, a)| live(a)).map(|(i, _)| i).collect();
    assert!(!slots.is_empty(), "the switches are there with hazards on");
    for s in slots {
        let s = u32::try_from(s).expect("a slot");
        any(w, s, 1.0, ActorRef::Stage(s));
    }
}

/// A target on the left trapdoor, with its attachment.
fn on_trapdoor(stage: &str) -> Option<(harness::Harness, ProjectileId, FloorAttach)> {
    let mut h = on_stage(stage, true)?;
    let bugs = h.fighter(0);
    let y = h.w.fighter(bugs).body.y;
    let id = target(&mut h.w, -1000.0, y);
    let (_, ty, at) = drop_state(&h.w, id).expect("alive");
    assert_eq!(ty, -9.0, "{stage}: on the trapdoor's top");
    let at = at.expect("attached to the trapdoor");
    assert!(matches!(at.floor, PlatformRef::Solid(_)), "{stage}: {at:?}");
    Some((h, id, at))
}

/// Steps the target once over a floor that moves behind the projectiles (a stage's): it is where the floor was as the
/// step began, as far from it as at the attach. False once it is gone.
fn follows(w: &mut World, id: ProjectileId, at: FloorAttach) -> bool {
    let (fx, fy) = floor_anchor(w, at.floor).expect("the floor");
    idle(w);
    let Some((x, y, _)) = drop_state(w, id) else { return false };
    assert_eq!((x, y), (at.x + (fx - at.floor_x), at.y + (fy - at.floor_y)));
    true
}

/// The trapdoor goes down under the target (2850 over 1.65 s) and takes it along. 1.5 s on the target is at the
/// trapdoor's place, far down: it is not destroyed there, it strikes and its safe comes from over that place. The
/// trapdoor goes on down without it and stays there.
#[test]
fn the_target_goes_down_with_a_mansion_trapdoor() {
    for stage in ["scoobydoo", "scoobydoo_noroof"] {
        let Some((mut h, id, at)) = on_trapdoor(stage) else { return };
        flip(&mut h.w);
        let mut last = (at.x, at.y);
        let mut safe = None;
        for _ in 0..120 {
            if !follows(&mut h.w, id, at) {
                break;
            }
            let (x, y, _) = drop_state(&h.w, id).expect("alive");
            assert!(y <= last.1, "{stage}: only down");
            last = (x, y);
            safe = safe.or_else(|| spawned_safe(&h.w));
        }
        assert!(drop_state(&h.w, id).is_none(), "{stage}: it ends behind its strike");
        let safe = safe.expect("its safe");
        assert!(safe.0 == last.0 && safe.1 > last.1 + 1300.0, "{stage}: the safe {safe:?} from over {last:?}");
        assert!(last.1 < -2300.0, "{stage}: it went down with the trapdoor ({last:?})");
        for _ in 0..60 {
            idle(&mut h.w);
        }
        assert_eq!(floor_anchor(&h.w, at.floor), Some((at.floor_x, -2850.0)), "{stage}: the trapdoor stays down");
    }
}

/// A floor that does not move leaves the target's place as it was set, to the bit: the Mansion's centre floor (it is
/// attached) and the stage block (nothing to attach to).
#[test]
fn the_target_stays_on_a_still_floor() {
    for (x, attached) in [(0.0, true), (-1966.0, false)] {
        let Some(mut h) = on_stage("scoobydoo", true) else { return };
        let bugs = h.fighter(0);
        let y = h.w.fighter(bugs).body.y;
        let id = target(&mut h.w, x, y);
        let (tx, ty, at) = drop_state(&h.w, id).expect("alive");
        assert_eq!(at.is_some(), attached, "x {x}: {at:?}");
        assert_eq!(ty, -9.0);
        let mut ticks = 0;
        for _ in 0..120 {
            idle(&mut h.w);
            let Some((nx, ny, _)) = drop_state(&h.w, id) else { break };
            assert_eq!((nx.to_bits(), ny.to_bits()), (tx.to_bits(), ty.to_bits()), "x {x}");
            ticks += 1;
        }
        assert!((85..95).contains(&ticks), "x {x}: it strikes 1.5 s on ({ticks} ticks)");
    }
}

/// A trapdoor that moves while its collision is off still takes the target along.
#[test]
fn a_floor_turned_off_keeps_the_target() {
    let Some((mut h, id, at)) = on_trapdoor("scoobydoo") else { return };
    let PlatformRef::Solid(b) = at.floor else { unreachable!() };
    let solid = h.w.stage_run.as_ref().expect("the stage's run").boxes[b as usize].solid;
    stage_solid_enable(&mut h.w, solid, false);
    flip(&mut h.w);
    for _ in 0..30 {
        assert!(follows(&mut h.w, id, at), "alive");
    }
    assert!(drop_state(&h.w, id).is_some_and(|s| s.1 < -500.0));
}

/// The attachment is in the snapshot and the hash: the same ticks again behind a load.
#[test]
fn the_attached_target_survives_a_rollback() {
    let Some((mut h, id, _)) = on_trapdoor("scoobydoo") else { return };
    flip(&mut h.w);
    for _ in 0..20 {
        idle(&mut h.w);
    }
    let mut ring = SnapshotRing::new(1, &h.w);
    ring.save(5, &h.w);
    let saved = hash_of(&h.w);
    let run = |w: &mut World| {
        let mut out = Vec::new();
        for _ in 0..100 {
            idle(w);
            out.push((hash_of(w), drop_state(w, id).map(|s| (s.0, s.1))));
        }
        out
    };
    let first = run(&mut h.w);
    assert!(ring.load(5, &mut h.w));
    assert_eq!(hash_of(&h.w), saved);
    let mut free = h.w.clone();
    let ProjectileExt::SafeDrop(d) = &mut free.actors.projectiles.get_mut(id).expect("alive").ext else { panic!() };
    d.attached = None;
    assert_ne!(hash_of(&free), saved, "the hash tells an attached target from one that is not");
    assert!(run(&mut h.w) == first, "the same 100 ticks again");
}

/// The record of a World into a fresh one: the same attachment, and the same record again.
fn reloads(w: &World, fresh: &mut harness::Harness, id: ProjectileId) {
    let frame = mvs_sim_trace::frame_of(w, &fresh.book, &NONE, &[]).frame;
    let loaded = mvs_sim_trace::load_frame(&mut fresh.w, &fresh.book, &frame);
    assert!(!loaded.misses.iter().any(|m| m.contains("floorAttach")), "{:?}", loaded.misses);
    let seq = w.actors.projectiles.get(id).expect("alive").seq;
    let (new, _) = fresh.w.actors.projectiles.iter().find(|(_, p)| p.seq == seq).expect("the target");
    let (a, b) = (drop_state(w, id).expect("alive"), drop_state(&fresh.w, new).expect("alive"));
    assert_eq!((a.0, a.1), (b.0, b.1));
    let (a, b) = (a.2.expect("attached"), b.2.expect("attached, loaded"));
    assert_eq!((a.floor_x, a.floor_y, a.x, a.y), (b.floor_x, b.floor_y, b.x, b.y));
    assert_eq!(floor_anchor(w, a.floor), floor_anchor(&fresh.w, b.floor));
    let again = mvs_sim_trace::frame_of(&fresh.w, &fresh.book, &NONE, &[]).frame;
    let diffs = mvs_trace::diff_frames(&frame, &again);
    assert!(!diffs.iter().any(|d| d.path.contains("floorAttach")), "the attachment is written as it was read");
}

#[test]
fn the_attached_target_reads_back_from_the_record() {
    let Some((mut h, id, at)) = on_trapdoor("scoobydoo") else { return };
    let mut fresh = on_stage("scoobydoo", true).expect("as the first");
    flip(&mut h.w);
    for _ in 0..20 {
        idle(&mut h.w);
    }
    reloads(&h.w, &mut fresh, id);
    let new = fresh.w.actors.projectiles.iter().find(|(_, p)| matches!(p.ext, ProjectileExt::SafeDrop(_)));
    let new = new.expect("the target").0;
    for _ in 0..30 {
        assert!(follows(&mut fresh.w, new, at), "loaded, it follows on");
        idle(&mut h.w);
        assert_eq!(drop_state(&fresh.w, new).map(|s| s.1), drop_state(&h.w, id).map(|s| s.1));
    }
}

/// On the Throne Room's side (a solid) it goes where the side goes.
#[test]
fn the_target_goes_with_a_throne_room_side() {
    let Some(mut h) = on_stage("m008", true) else { return };
    let id = target(&mut h.w, -2000.0, 190.0);
    let (_, _, at) = drop_state(&h.w, id).expect("alive");
    let at = at.expect("attached to the side");
    let PlatformRef::Solid(b) = at.floor else { panic!("{at:?}") };
    let solid = h.w.stage_run.as_ref().expect("the stage's run").boxes[b as usize].solid;
    assert_eq!(h.w.data.stage.solids.as_deref().expect("solids")[solid as usize].name, "ThroneRoomLeftElevator_7.Box");
    stage_move_to(&mut h.w, StagePiece::Solid(solid), 0.0, -1800.0, 2.0, 0, -1, 0, false, false);
    for _ in 0..60 {
        assert!(follows(&mut h.w, id, at), "alive");
    }
    assert!(drop_state(&h.w, id).is_some_and(|s| s.1 < at.y - 800.0));
}

/// On Rising Arena a target goes up with its platform, and down with it where the platform starts again.
#[test]
fn the_target_goes_with_a_rising_platform() {
    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else { return };
    let layout = mvs_stage::Layout::read(include_str!("../../mvs-stage/fixtures/rising.json")).expect("rising");
    let setup = MatchSetup { players: vec![player("bugs", false), player("shaggy", false)], ..MatchSetup::default() };
    let mut data = mvs_data::GameData::load(&store, &["bugs", "shaggy"], &layout.base).expect("the data");
    // (a piece's size does not matter here, only its move)
    let bounds = mvs_stage::MeshBounds { origin: [0.0, 0.0, -150.0], extent: [280.0, 440.0, 150.0] };
    mvs_stage::apply(&mut data, &layout, &|_| Some(bounds)).expect("composes");
    let mut w = World::new(std::sync::Arc::new(data), 1, &setup).expect("binds");
    for _ in 0..13 {
        idle(&mut w);
    }
    let rising = |r: &&mvs_sim::world::stage::PlatformRun| r.m.my > 0.0;
    let i = w.stage_run.as_ref().and_then(|r| r.platforms.iter().find(rising)).expect("a rising platform").index;
    let floor = PlatformRef::Stage(i);
    let p = plat(&w, floor);
    // Clear over its top: the trace's sphere starts outside it.
    let id = target(&mut w, (p.left + p.right) / 2.0, p.top + 400.0);
    let (_, y, at) = drop_state(&w, id).expect("alive");
    let at = at.expect("attached to the platform");
    assert_eq!((at.floor, y), (floor, p.top));
    let ticks = 20;
    for _ in 0..ticks {
        assert!(follows(&mut w, id, at), "alive");
    }
    assert!(drop_state(&w, id).is_some_and(|s| s.1 > y + 80.0), "up with it");
    // The platform at its highest place: its next move starts it again from its lowest.
    let rise = w.data.stage.platforms.as_ref().expect("platforms")[i as usize].rise.as_ref().expect("its rise").top;
    let run = w.stage_run.as_mut().expect("the stage's run").platforms.iter_mut().find(|r| r.index == i);
    let run = run.expect("its run");
    run.m.dy = mvs_sim::math::narrow(rise) - run.cy - 1.0;
    idle(&mut w);
    for _ in 0..5 {
        assert!(follows(&mut w, id, at), "alive");
    }
    let low = drop_state(&w, id).expect("alive").1;
    assert!(low < y, "down with it ({low} from {y})");
}

/// On Morty's ship a target goes with the piece it landed on, reads back from the record, and stays where it is once
/// the ship is gone.
#[test]
fn the_target_goes_with_a_ship_until_it_is_gone() {
    let setup = MatchSetup { players: vec![player("bugs", false), player("morty", false)], ..MatchSetup::default() };
    let Some(mut h) = harness::fresh(&setup, 1) else { return };
    let mut fresh = harness::fresh(&setup, 1).expect("as the first");
    for _ in 0..20 {
        idle(&mut h.w);
        idle(&mut fresh.w);
    }
    let morty = h.fighter(1);
    let m = h.w.lit("C019_Attack_Special_U_Montage");
    start_montage(&mut h.w, morty, m, &PROXY_NONE, None);
    let mut ship = None;
    for _ in 0..120 {
        idle(&mut h.w);
        let over = mvs_sim::math::narrow(h.w.stage.ground.top) + 100.0;
        ship =
            h.w.actors
                .ships
                .iter()
                .find(|(_, s)| !s.dead && s.pieces.iter().all(|p| p.on && s.y + p.dy > over))
                .map(|(id, _)| id);
        if ship.is_some() {
            break;
        }
    }
    let ship = ship.expect("his up special, the ship up over the floor");
    // A piece that is not the first.
    let s = h.w.actors.ships.get(ship).expect("alive");
    let (i, pc) = s.pieces.iter().enumerate().skip(1).find(|(_, p)| p.on && p.trace).expect("a second piece");
    let (x, y) = (s.x + pc.dx, s.y + pc.dy + pc.hh);
    let id = target(&mut h.w, x, y + 400.0);
    let (_, ty, at) = drop_state(&h.w, id).expect("alive");
    let at = at.expect("attached to the ship");
    assert!(matches!(at.floor, PlatformRef::Spawned(ActorRef::Ship(r), _) if r == ship), "{at:?} (piece {i})");
    assert!((ty - y).abs() < 0.01, "on its top ({ty}, {y})");
    // (a ship moves at the frame's head, ahead of the target: no move behind)
    let mut moved = false;
    for _ in 0..5 {
        idle(&mut h.w);
        let (fx, fy) = floor_anchor(&h.w, at.floor).expect("the ship");
        let (x, y, _) = drop_state(&h.w, id).expect("alive");
        assert_eq!((x, y), (at.x + (fx - at.floor_x), at.y + (fy - at.floor_y)));
        moved |= y != at.y;
    }
    assert!(moved, "the ship moves");
    reloads(&h.w, &mut fresh, id);
    h.w.actors.ships.get_mut(ship).expect("alive").dead = true;
    let (x, y, _) = drop_state(&h.w, id).expect("alive");
    for _ in 0..10 {
        idle(&mut h.w);
        assert_eq!(drop_state(&h.w, id), Some((x, y, None)), "left where it was");
    }
}

// ---------------------------------------------------------------- Bugs's hits on his own safe

/// Bugs's neutral air (BugsBunny_Attack_Air_SpinPunch_Montage) on his own safe at rest, moving forward: its first
/// Hitframe (VacuumKnockback, Direct Knockback Toward Socket, Root + (0, 250)) takes pfgDoDamage's legacy vacuum on
/// the safe too (@13721-15048): the direction to his Root socket + the offset + half his velocity, BaseKnockBack
/// FMax(1.5 x the distance, 500). The safe's KnockbackSafe (Normal2D(X, min(Y, 0.25))) sends it ahead, near flat,
/// not straight up as the Hitframe's own (0, 0.5) would.
#[test]
fn a_forward_neutral_air_knocks_the_safe_ahead() {
    let Some(mut h) = on_stage("scoobydoo", false) else { return };
    let bugs = h.fighter(0);
    let id = spawn(&mut h, 0.0, 1000.0);
    for _ in 0..200 {
        h.step(&NONE);
    }
    let (sx, sy, landed, ..) = state(&h, id).expect("alive");
    assert!(landed, "at rest");
    // Bugs held in the air just behind it, facing it, moving toward it.
    let (bx, by, vx) = (sx - 60.0, sy + 40.0, 900.0);
    let hold = |h: &mut harness::Harness| {
        let b = &mut h.w.fighter_mut(bugs).body;
        (b.x, b.prev_x, b.y, b.prev_y, b.vx, b.vy) = (bx, bx, by, by, vx, 0.0);
    };
    hold(&mut h);
    mvs_sim::fighter::set_facing(&mut h.w, bugs, 1.0);
    let m = h.w.lit("BugsBunny_Attack_Air_SpinPunch_Montage");
    start_montage(&mut h.w, bugs, m, &PROXY_NONE, None);
    let mut knocked = None;
    for _ in 0..40 {
        hold(&mut h);
        h.step(&NONE);
        // the root body's velocity (it simulates at rest)
        let ProjectileExt::BugsBunnySafe(s) = &h.w.actors.projectiles.get(id).expect("alive").ext else { panic!() };
        if s.bvx != 0.0 || s.bvy != 0.0 {
            knocked = Some((s.bvx, s.bvy));
            break;
        }
    }
    let (kx, ky) = knocked.expect("the neutral air knocks the safe");
    assert!(kx > 0.0, "ahead, the way Bugs faces: ({kx}, {ky})");
    assert!(ky.abs() < 0.5 * kx, "near flat: ({kx}, {ky})");
}
