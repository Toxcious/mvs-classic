//! Bugs Bunny's safe, the paths no trace match runs (`chars/bugs/safe.rs`): a safe dropped on the stage floor lands and
//! comes to rest on its body and its hitbox goes off; the same on every solid floor beside the stage block; a side
//! wall it touches as it starts is its landing in the air.

use mvs_sim::actors::projectile::ProjectileExt;
use mvs_sim::actors::{ActorRef, ProjectileId};
use mvs_sim::chars::bugs::safe::BugsBunnySafe;
use mvs_sim::input::NO_INPUT;
use mvs_sim::name;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::world::spawning::comp_spawn_projectile;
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
    assert_eq!(hp, 14.0);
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
    assert_eq!(hp, 14.0, "{at}: nothing hit it");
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
                let id = spawn(&mut h, x, y);
                h.step(&NONE);
                let (sx, sy, landed, ..) = state(&h, id).expect("alive");
                assert!(landed && sy == y, "{stage} x {x}: at ({sx}, {sy}) from {y}, landed {landed}");
                assert!((sx.abs() - 2130.0).abs() <= 0.15, "{stage} x {x}: beside the wall, at {sx}");
            }
            for over in [0.05, 0.1] {
                let id = spawn(&mut h, side * (2130.0 + over), 1400.0);
                h.step(&NONE);
                let (_, y, landed, ..) = state(&h, id).expect("alive");
                assert!(landed && y == 1400.0, "{stage} side {side}: {over} into the wall is a hit");
            }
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
/// `wall` (0: none), then back, where the wall holds it. The knocks are short: it does not reach a fighter.
fn works(h: &mut harness::Harness, id: ProjectileId, wall: mvs_sim::Real) {
    let hooks = mvs_sim::actors::projectile::hooks_of(&h.w, id).expect("the safe's hooks");
    let (a, bugs, shaggy) = (ActorRef::Projectile(id), h.fighter(0), h.fighter(1));
    let (x0, y0, ..) = state(h, id).expect("alive");
    let mut bodies = Vec::new();
    hooks.bodies.expect("bodies")(&h.w, a, &mut bodies);
    assert!(bodies.len() == 1 && (bodies[0].ax, bodies[0].ay) == (x0, y0), "its DamageCollision is a body of traces");
    assert!(hooks.damage_box.expect("a damage box")(&h.w, id).is_some(), "a hit can reach it");
    (hooks.any_damage.expect("any damage"))(&mut h.w, id, 3.0, ActorRef::Fighter(shaggy));
    assert_eq!(state(h, id).expect("alive").5, 11.0, "ReceiveAnyDamage @6603");
    let out = if wall == 0.0 { 1.0 } else { -wall };
    let (mut from, mut hp) = (x0, 11.0);
    for dir in [out, -out] {
        (hooks.hit_by.expect("hit by"))(&mut h.w, id, true, dir, 0.0, 400.0, 0, Some(ActorRef::Fighter(bugs)));
        hp -= 0.5; // OnHitByAlly @9355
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
        from = x;
    }
}

/// The safe's x, y and HP, and the damage Shaggy has.
type Knocked = ((mvs_sim::Real, mvs_sim::Real, mvs_sim::Real), mvs_sim::Real);

/// The safe's places and HP of the 40 ticks behind a knock of 2000 toward Shaggy's side, and the damage Shaggy has at
/// each one's end, with Shaggy at `shaggy_x` (all the two runs below differ in).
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
    for _ in 0..40 {
        h.step(&NONE);
        let (x, y, _, _, _, hp) = state(&h, id).expect("alive");
        log.push(((x, y, hp), h.w.fighter(shaggy).stats.damage));
    }
    Some(log)
}

/// The Hitbox's begin overlap @4248 costs the safe 3 HP. Two runs that differ only in where Shaggy stands: in his way
/// the safe is the control's, tick for tick, up to the tick its hitbox first damages him, and loses exactly 3 HP on
/// that tick and no other; out of its way Shaggy is never damaged and only the knock's own 0.5 (@9355) is lost.
#[test]
fn a_knocked_safe_loses_3_hp_on_the_fighter_it_hits() {
    let (Some(met), Some(clear)) = (knocked(600.0), knocked(-1500.0)) else { return };
    assert!(clear.iter().all(|&((_, _, hp), dmg)| hp == 13.5 && dmg == 0.0), "the control: {clear:?}");
    let hit = met.iter().position(|&(_, dmg)| dmg > 0.0).expect("it meets Shaggy");
    assert!(hit > 0, "it reaches him after the knock");
    for (t, (m, c)) in met.iter().zip(&clear).enumerate() {
        if t < hit {
            assert_eq!(m, c, "tick {t}: the same as the control up to the contact");
        } else {
            assert_eq!(m.0.2, 10.5, "tick {t}: 3 HP lost at the contact (tick {hit}), no more");
        }
    }
}
