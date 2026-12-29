//! Bugs Bunny's tunnel paths that no match runs (`chars/bugs/tunnel.rs`, `actors/tunnel_carry.rs`), on a fresh World of
//! Bugs Bunny and a team mate: the dig (Buff_Tunneling) spawning its tunnel from the pawn's world tick, the jump that
//! ends it early spawning the second, and a crouching team mate teleported from one to the other (Buff_TunnelTeleport).
//! Without a store the tests check nothing and say so.
//! A target in a tunnel is not carried and a falling safe is. A tunnel goes with the floor it was dug on (a Mansion
//! trapdoor), stays on a still one and where it is once its floor is gone, and reads its attachment back from the
//! record. Not reached: the carry of an item through the tunnel (`overlap_began`), the Escapist perk, and the glide's
//! slow fall on the stage's floor.

use mvs_sim::actors::{ActorId, ActorRef, WorldActorState};
use mvs_sim::chars::bugs::floor_attach::FloorAttach;
use mvs_sim::chars::bugs::tunnel::{TeleportExt, tunnels_of};
use mvs_sim::combat::buffs::{BuffExt, buff_of, spawn_buff};
use mvs_sim::events::NotifyRef;
use mvs_sim::fighter::body::floor_anchor;
use mvs_sim::fighter::match_side::{Foreign, SpawnRequest};
use mvs_sim::fighter::traces::{
    OBJ_DAMAGE_DESTRUCTIBLE, OBJ_ITEM_DESTRUCTIBLE, OBJ_PROJECTILE_DESTRUCTIBLE, capsule_x_overlap_actors,
};
use mvs_sim::fighter::{FighterId, PlatformRef};
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::names::Name;
use mvs_sim::registry::CharHooks;
use mvs_sim::setup::{INPUT_OPEN_TICKS, MatchPlayer, MatchSetup, TeamStyle};
use mvs_sim::world::spawning::{comp_spawn_projectile, spawn_world_actor};
use mvs_sim::world::stage_actors::{StageActor, StageActorOwn};
use mvs_sim::{Real, World};
use mvs_sim_trace::harness::{self, Harness};

const NONE: [InputState; 2] = [NO_INPUT, NO_INPUT];

fn player(c: &str, team: u8, bot: bool) -> MatchPlayer {
    MatchPlayer { character: Some(c.to_owned()), team: Some(team), bot, ..MatchPlayer::default() }
}

fn pair() -> Option<(Harness, FighterId, FighterId)> {
    let setup =
        MatchSetup { players: vec![player("bugs", 0, false), player("shaggy", 0, false)], ..MatchSetup::default() };
    let mut h = harness::fresh(&setup, 1)?;
    for _ in 0..10 {
        h.step(&NONE);
    }
    let (b, s) = (h.fighter(0), h.fighter(1));
    Some((h, b, s))
}

/// The dig spawns the first tunnel in the pawn's world tick; the jump handler (the OnJumpPressed binding, a char hook)
/// ends the dig and spawns the second, 12 s long. The first one lives 13.5 s.
fn dig(h: &mut Harness, b: FighterId) {
    let cls = h.w.lit("Buff_Tunneling_C");
    spawn_buff(&mut h.w, b, cls, 2.0, Some(0), Some(b), true, Some(b));
    for _ in 0..3 {
        h.step(&NONE);
    }
}

#[test]
fn the_dig_spawns_a_tunnel_and_the_jump_ends_it_with_a_second() {
    let Some((mut h, b, _)) = pair() else { return };
    dig(&mut h, b);
    let tunnels = tunnels_of(&h.w, b);
    assert_eq!(tunnels.len(), 1, "the dig's tunnel");
    let cls = h.w.lit("Buff_Tunneling_C");
    let buff = buff_of(&h.w, b, cls).expect("the dig is on");
    let BuffExt::Tunneling(e) = &h.w.fighter(b).buffs.buffs.iter().find(|x| x.serial == buff.serial).unwrap().ext
    else {
        panic!("the dig's extension");
    };
    assert_eq!(e.listener, Some(b), "the jump binding is made");
    // the OnJumpPressed handler
    let mut hooks = CharHooks::default();
    mvs_sim::chars::bugs::tunnel::hooks(&mut hooks);
    (hooks.jump_pressed.expect("the pawn's jump hook"))(&mut h.w, b);
    assert!(buff_of(&h.w, b, cls).is_none(), "the dig ends");
    assert_eq!(tunnels_of(&h.w, b).len(), 2, "the second tunnel");
}

#[test]
fn a_crouching_team_mate_in_a_tunnel_is_teleported_to_the_other() {
    let Some((mut h, b, s)) = pair() else { return };
    dig(&mut h, b);
    let mut hooks = CharHooks::default();
    mvs_sim::chars::bugs::tunnel::hooks(&mut hooks);
    // the jump ends the dig where he stands; the first tunnel is where the dig began
    let (bx, _) = (h.w.fighter(b).body.x, ());
    (hooks.jump_pressed.expect("the pawn's jump hook"))(&mut h.w, b);
    h.step(&NONE);
    let ids = tunnels_of(&h.w, b);
    assert_eq!(ids.len(), 2);
    let places: Vec<(mvs_sim::Real, mvs_sim::Real)> = ids
        .iter()
        .map(|&i| match &h.w.actors.actors.get(i).unwrap().state {
            WorldActorState::Tunnel(t) => (t.x, t.y),
            _ => unreachable!(),
        })
        .collect();
    // the team mate crouches on the first tunnel
    let tel = h.w.lit("Buff_TunnelTeleport_C");
    let mut teleported = None;
    for _ in 0..90 {
        let f = h.w.fighter_mut(s);
        f.body.x = places[0].0;
        f.body.prev_x = places[0].0;
        f.body.vx = 0.0;
        h.step(&[NO_INPUT, InputState { y: -1.0, down_btn: true, ..NO_INPUT }]);
        if let Some(r) = buff_of(&h.w, s, tel) {
            teleported = Some(r);
            break;
        }
    }
    let _ = bx;
    let r = teleported.expect("the crouching team mate is teleported");
    let BuffExt::TunnelTeleport(TeleportExt { dx, by, .. }) =
        &h.w.fighter(s).buffs.buffs.iter().find(|x| x.serial == r.serial).unwrap().ext
    else {
        panic!("the teleport's extension");
    };
    assert_eq!(*by, Some(b), "the instigator");
    assert_eq!(*dx, places[1].0, "the destination is the other tunnel");
}

/// The tunnel's begin overlaps of its ProjectileOverlap (`ActorStamp`s of TunneledProjectiles) name `a`.
fn stamped(h: &Harness, ids: &[ActorId], a: ActorRef) -> bool {
    ids.iter().any(|&i| match &h.w.actors.actors.get(i).unwrap().state {
        WorldActorState::Tunnel(t) => t.tunneled.iter().any(|s| s.a == a),
        _ => unreachable!(),
    })
}

/// A target (BugsBunny_SafeDrop_C) put down inside a tunnel's ProjectileOverlap is not carried: its DamageCollision
/// generates no overlap events (bGenerateOverlapEvents false), so the begin overlap @10766 never runs for it. A safe
/// falling into the same tunnel is carried (the control).
#[test]
fn a_target_in_a_tunnel_is_not_carried_and_a_falling_safe_is() {
    let Some((mut h, b, _)) = pair() else { return };
    dig(&mut h, b);
    let mut hooks = CharHooks::default();
    mvs_sim::chars::bugs::tunnel::hooks(&mut hooks);
    (hooks.jump_pressed.expect("the pawn's jump hook"))(&mut h.w, b);
    h.step(&NONE);
    let ids = tunnels_of(&h.w, b);
    assert_eq!(ids.len(), 2);
    let WorldActorState::Tunnel(t) = &h.w.actors.actors.get(ids[0]).unwrap().state else { unreachable!() };
    let (tx, ty) = (t.x, t.y);
    // The target, put down under Bugs's hand as he stands on the first tunnel.
    let old = (h.w.fighter(b).body.x, h.w.fighter(b).body.y);
    (h.w.fighter_mut(b).body.x, h.w.fighter_mut(b).body.y) = (tx, ty);
    let cls = h.w.lit("BugsBunny_SafeDrop_C");
    let target = comp_spawn_projectile(&mut h.w, b, cls, tx, ty, [Some(0.0); 3], 0.0, 0.0, None).expect("the target");
    (h.w.fighter_mut(b).body.x, h.w.fighter_mut(b).body.y) = old;
    let tr = ActorRef::Projectile(target);
    let at = |h: &Harness| h.w.actors.projectiles.get(target).map(|p| (p.x, p.y));
    let put = at(&h).expect("the target");
    // ProjectileOverlap (scale 1.25: half 25, radius 150) holds the target's DamageCollision.
    let types = [OBJ_DAMAGE_DESTRUCTIBLE, OBJ_ITEM_DESTRUCTIBLE, OBJ_PROJECTILE_DESTRUCTIBLE].map(mvs_sim::real);
    let inside = capsule_x_overlap_actors(&mut h.w, tx, ty, 25.0, 150.0, &types, &[]);
    assert!(inside.contains(&tr), "the target at {put:?} is inside the tunnel at ({tx}, {ty})");
    for _ in 0..30 {
        h.step(&NONE);
        assert!(!stamped(&h, &ids, tr), "the target is not met");
        assert_eq!(at(&h), Some(put), "the target stays where it was put");
    }
    // The control: a safe falling onto the same tunnel.
    let safe = h.w.lit("BugsBunnySafe_C");
    let down = [Some(0.0), Some(0.0), Some(-1.0)];
    let id = comp_spawn_projectile(&mut h.w, b, safe, tx, ty + 600.0, down, 1000.0, 1000.0, None).expect("the safe");
    let mut met = false;
    for _ in 0..30 {
        h.step(&NONE);
        met |= stamped(&h, &ids, ActorRef::Projectile(id));
    }
    assert!(met, "the falling safe is carried");
}

/// BugsBunnyTunnelParent @10913-11310 accepts a loose allied HarleyBomb by its simulating root.
#[test]
fn a_tunnel_carries_an_allied_harley_bomb_and_leaves_an_enemy_bomb_alone() {
    for team in [0, 1] {
        let players = vec![player("bugs", 0, false), player("harley", team, false)];
        let Some(mut h) = harness::fresh(&MatchSetup { players, ..MatchSetup::default() }, 1) else { return };
        for _ in 0..15 {
            h.step(&NONE);
        }
        let (bugs, harley) = (h.fighter(0), h.fighter(1));
        let place = |w: &mut World, f, x| {
            let body = &mut w.fighter_mut(f).body;
            (body.x, body.prev_x) = (x, x);
        };
        place(&mut h.w, harley, -1100.0);
        place(&mut h.w, bugs, -400.0);
        dig(&mut h, bugs);
        place(&mut h.w, bugs, 400.0);
        let mut hooks = CharHooks::default();
        mvs_sim::chars::bugs::tunnel::hooks(&mut hooks);
        (hooks.jump_pressed.unwrap())(&mut h.w, bugs);
        h.step(&NONE);
        let ids = tunnels_of(&h.w, bugs);
        let (x, y, _) = tunnel(&h.w, ids[0]).unwrap();
        let (exit_x, exit_y, _) = tunnel(&h.w, ids[1]).unwrap();
        place(&mut h.w, bugs, 1100.0);

        let request = SpawnRequest {
            cls: h.w.lit("HarleyBomb_C"),
            n: NotifyRef { montage: Name::NONE, index: 0 },
            attack_id: h.w.fighter(harley).decay.attack_count,
            foreign: Foreign::None,
            copy: None,
            charge: None,
            aim: None,
            props: Some(Default::default()),
            instigator: None,
            origin: None,
        };
        let id = spawn_world_actor(&mut h.w, harley, &request).expect("a bomb");
        let WorldActorState::HarleyBomb(b) = &mut h.w.actors.actors.get_mut(id).unwrap().state else { unreachable!() };
        // The down throw, already clear of Harley.
        (b.x, b.y, b.vy, b.pvx, b.pvy) = (x, y + 310.0, -1025.0, 0.0, 0.0);
        let bomb = |w: &World| {
            let actor = w.actors.actors.get(id).expect("the bomb survives");
            assert_eq!(actor.owner, harley);
            let WorldActorState::HarleyBomb(b) = &actor.state else { unreachable!() };
            (b.x, b.y, b.vx, b.vy, b.no_collision)
        };
        for _ in 0..10 {
            h.step(&NONE);
        }
        for &entrance in &ids {
            assert_eq!(stamped(&h, &[entrance], ActorRef::Actor(id)), team == 0);
        }
        assert_eq!(bomb(&h.w).4, team == 0);
        if team == 0 {
            // A bomb destroyed in transit leaves the live list. The record still needs it for both stamps.
            let mut interrupted = h.w.clone();
            interrupted.actors.actors.get_mut(id).unwrap().dead = true;
            interrupted.step(&NONE);
            assert!(interrupted.actors.actors.get(id).is_none());
            assert!(interrupted.actors.gone_actors.iter().any(|(i, _)| *i == id));
            for &entrance in &ids {
                interrupted.actors.actors.get_mut(entrance).unwrap().dead = true;
            }
            interrupted.step(&NONE);
            assert!(!interrupted.actors.gone_actors.iter().any(|(i, _)| *i == id));
        }
        let mut replay = h.w.clone();
        for _ in 0..20 {
            h.step(&NONE);
            replay.step(&NONE);
            assert_eq!(bomb(&h.w), bomb(&replay));
        }
        let (bx, by, vx, vy, hidden) = bomb(&h.w);
        assert!(!hidden);
        if team == 0 {
            assert!(bx >= exit_x && by > exit_y && vx > 0.0 && vy > 0.0, "the bomb exits upward and right");
        } else {
            assert_eq!(bx, x);
        }
    }
}

/// BugsBunnyTunnelParent @10766 takes the moving slingshot shot. The carry disables
/// Jerry's hit box on the way past Rick, even if the exit expires during transit.
#[test]
fn a_tunnel_carries_allied_jerry_past_an_enemy_without_hitting() {
    use mvs_sim::actors::tunnel_carry::carry_hidden;

    for (slot, fire, aim, contact) in [(2, 151, 7, 171), (2, 670, 7, 690), (3, 175, 8, 197)] {
        let ally = slot == 2;
        let (left, right) = if ally { ("tomandjerry", "finn") } else { ("finn", "tomandjerry") };
        let setup = MatchSetup {
            players: vec![
                player("bugs", 0, false),
                player("rick", 1, false),
                player(left, 0, false),
                player(right, 1, false),
            ],
            team_style: TeamStyle::TwoVsTwo,
            flow: true,
            local_play: true,
            ..Default::default()
        };
        let Some(mut h) = harness::fresh_on(&setup, 2812120, "m011") else { return };
        for _ in 1..INPUT_OPEN_TICKS {
            h.step(&[NO_INPUT; 4]);
        }
        for t in 0..=contact {
            let mut input = [NO_INPUT; 4];
            input[0] = match t {
                0 => InputState { y: -1.0, special: true, ..NO_INPUT },
                46..=77 => InputState { x: 1.0, ..NO_INPUT },
                78 => InputState { jump: true, ..NO_INPUT },
                _ => NO_INPUT,
            };
            if ally && (102..158).contains(&t) {
                input[1].x = -1.0;
            } else if !ally && (102..138).contains(&t) {
                input[slot].x = -1.0;
            }
            input[slot].special = (fire..fire + 16).contains(&t);
            if (fire + 1..=fire + aim).contains(&t) {
                input[slot].y = -1.0;
            }
            h.step(&input);
        }
        let ids = tunnels_of(&h.w, h.fighter(0));
        assert_eq!(ids.len(), 2);
        let (exit_x, exit_y, _) = tunnel(&h.w, ids[1]).unwrap();
        let shot = |w: &World| {
            let (id, actor) = w
                .actors
                .actors
                .iter()
                .find(|(_, a)| matches!(a.state, WorldActorState::JerryActor(_)))
                .expect("Jerry in flight");
            let WorldActorState::JerryActor(j) = &actor.state else { unreachable!() };
            (id, (actor.owner, j.x, j.y, j.vx, j.vy, j.no_collision, carry_hidden(w, ActorRef::Actor(id))))
        };
        let (id, (owner, x, _, _, _, off, hidden)) = shot(&h.w);
        assert_eq!(owner, h.fighter(slot));
        assert_eq!((off, hidden), (ally, ally));
        for &mouth in &ids {
            assert_eq!(stamped(&h, &[mouth], ActorRef::Actor(id)), ally);
        }
        if !ally {
            assert!((x - exit_x).abs() < 220.0, "the opposing shot passes the second mouth");
            continue;
        }
        let rick = h.fighter(1);
        for _ in 0..5 {
            h.step(&[NO_INPUT; 4]);
        }
        assert_eq!(h.w.fighter(rick).stats.damage, 0.0, "no hit during the carry");
        assert_eq!(tunnels_of(&h.w, h.fighter(0)).len(), if fire == 670 { 1 } else { 2 });
        let Some(mut restored) = harness::fresh_on(&setup, 2812120, "m011") else { return };
        mvs_sim_trace::load_frame(&mut restored.w, &restored.book, &h.record());
        for _ in 0..13 {
            assert_eq!(shot(&restored.w).1, shot(&h.w).1, "carry restored at tick {contact} + 5");
            h.step(&[NO_INPUT; 4]);
            restored.step(&[NO_INPUT; 4]);
        }
        let (owner, x, y, vx, vy, off, hidden) = shot(&h.w).1;
        assert_eq!(owner, h.fighter(slot));
        assert!(!off && !hidden);
        assert!(x > exit_x && y > exit_y + 350.0 && vx > 0.0 && vy > 0.0, "up and right after the exit");
    }
}

// ---------------------------------------------------------------- the tunnel and its floor

/// Bugs against Shaggy on the Mansion with its hazards, 13 ticks in, Bugs standing at `x`.
fn mansion(x: Real) -> Option<(Harness, FighterId)> {
    let setup = MatchSetup {
        players: vec![player("bugs", 0, false), player("shaggy", 1, false)],
        allow_hazards: true,
        ..MatchSetup::default()
    };
    let mut h = harness::fresh_on(&setup, 1, "scoobydoo")?;
    for _ in 0..13 {
        h.step(&NONE);
    }
    let (b, s) = (h.fighter(0), h.fighter(1));
    h.w.fighter_mut(s).body.x = 600.0;
    let body = &mut h.w.fighter_mut(b).body;
    (body.x, body.prev_x) = (x, x);
    for _ in 0..5 {
        h.step(&NONE);
    }
    Some((h, b))
}

/// A tunnel's place and its attachment, `None` once it is gone.
fn tunnel(w: &World, id: ActorId) -> Option<(Real, Real, Option<FloorAttach>)> {
    let a = w.actors.actors.get(id).filter(|a| !a.dead)?;
    let WorldActorState::Tunnel(t) = &a.state else { panic!("a tunnel") };
    Some((t.x, t.y, t.attached))
}

/// The dig's tunnel under Bugs at `x`.
fn dug(x: Real) -> Option<(Harness, ActorId)> {
    let (mut h, b) = mansion(x)?;
    dig(&mut h, b);
    let ids = tunnels_of(&h.w, b);
    assert_eq!(ids.len(), 1, "the dig's tunnel");
    Some((h, ids[0]))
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

/// A tunnel on the left trapdoor, with its attachment.
fn on_trapdoor() -> Option<(Harness, ActorId, FloorAttach)> {
    let (h, id) = dug(-1000.0)?;
    let (_, _, at) = tunnel(&h.w, id).expect("alive");
    let at = at.expect("attached to the trapdoor");
    assert!(matches!(at.floor, PlatformRef::Solid(_)), "{at:?}");
    Some((h, id, at))
}

/// One step over a floor that moves behind the world actors (a stage's): the tunnel is where the floor was as the step
/// began, as far from it as at the attach. False once it is gone.
fn follows(h: &mut Harness, id: ActorId, at: FloorAttach) -> bool {
    let (fx, fy) = floor_anchor(&h.w, at.floor).expect("the floor");
    h.step(&NONE);
    let Some((x, y, _)) = tunnel(&h.w, id) else { return false };
    assert_eq!((x, y), (at.x + (fx - at.floor_x), at.y + (fy - at.floor_y)));
    true
}

/// The trapdoor goes down under the tunnel and takes it along; CheckForGround (every 6 ticks) still finds its floor
/// under it, so it lives on far down.
#[test]
fn a_tunnel_goes_down_with_a_mansion_trapdoor() {
    let Some((mut h, id, at)) = on_trapdoor() else { return };
    flip(&mut h.w);
    let mut last = at.y;
    for t in 0..60 {
        assert!(follows(&mut h, id, at), "gone at tick {t}");
        let (_, y, _) = tunnel(&h.w, id).expect("alive");
        assert!(y <= last, "only down");
        last = y;
    }
    assert!(last < at.y - 800.0, "it went down with the trapdoor ({last} from {})", at.y);
}

/// A floor that does not move leaves the tunnel's place as it was set, to the bit: the Mansion's centre floor (it is
/// attached) and the stage block (nothing to attach to).
#[test]
fn a_tunnel_stays_on_a_still_floor() {
    for (x, attached) in [(0.0, true), (-1966.0, false)] {
        let Some((mut h, id)) = dug(x) else { return };
        let (tx, ty, at) = tunnel(&h.w, id).expect("alive");
        assert_eq!(at.is_some(), attached, "x {x}: {at:?}");
        for _ in 0..60 {
            h.step(&NONE);
            let (nx, ny, _) = tunnel(&h.w, id).expect("alive");
            assert_eq!((nx.to_bits(), ny.to_bits()), (tx.to_bits(), ty.to_bits()), "x {x}");
        }
    }
}

/// A floor destroyed leaves the tunnel where it is and drops the attachment.
#[test]
fn a_floor_gone_leaves_the_tunnel_where_it_is() {
    let Some((mut h, id, at)) = on_trapdoor() else { return };
    let PlatformRef::Solid(b) = at.floor else { unreachable!() };
    flip(&mut h.w);
    for _ in 0..10 {
        assert!(follows(&mut h, id, at), "alive");
    }
    let (x, y, _) = tunnel(&h.w, id).expect("alive");
    h.w.stage_run.as_mut().expect("the stage's run").boxes[b as usize].dead = true;
    // (CheckForGround, which would find no floor there, held off)
    let WorldActorState::Tunnel(t) = &mut h.w.actors.actors.get_mut(id).expect("alive").state else { unreachable!() };
    t.ground_left = 100.0;
    for _ in 0..10 {
        h.step(&NONE);
        assert_eq!(tunnel(&h.w, id), Some((x, y, None)), "left where it was");
    }
}

/// The record of a World into a fresh one: the same attachment, and the same record again; loaded, it follows on.
#[test]
fn the_attached_tunnel_reads_back_from_the_record() {
    let Some((mut h, id, at)) = on_trapdoor() else { return };
    let Some((mut fresh, _)) = mansion(-1000.0) else { return };
    flip(&mut h.w);
    for _ in 0..10 {
        h.step(&NONE);
    }
    let frame = mvs_sim_trace::frame_of(&h.w, &fresh.book, &NONE, &[]).frame;
    let loaded = mvs_sim_trace::load_frame(&mut fresh.w, &fresh.book, &frame);
    assert!(!loaded.misses.iter().any(|m| m.contains("floorAttach")), "{:?}", loaded.misses);
    let (x, y, a) = tunnel(&h.w, id).expect("alive");
    let at_place = |s: &WorldActorState| matches!(s, WorldActorState::Tunnel(t) if (t.x, t.y) == (x, y));
    let new = fresh.w.actors.actors.iter().find(|(_, a)| !a.dead && at_place(&a.state));
    let new = new.expect("the tunnel, loaded").0;
    let b = tunnel(&fresh.w, new).expect("alive").2;
    assert_eq!(a, b, "the same attachment");
    let again = mvs_sim_trace::frame_of(&fresh.w, &fresh.book, &NONE, &[]).frame;
    let diffs = mvs_trace::diff_frames(&frame, &again);
    assert!(!diffs.iter().any(|d| d.path.contains("floorAttach")), "the attachment is written as it was read");
    for _ in 0..20 {
        assert!(follows(&mut fresh, new, at), "loaded, it follows on");
        h.step(&NONE);
        assert_eq!(tunnel(&fresh.w, new).map(|s| s.1), tunnel(&h.w, id).map(|s| s.1));
    }
}

// ---------------------------------------------------------------- the tunnel on a sideways rocket

/// BugsBunnyRocketF's Collision (object type Platform, ProjectileGroundTrace Block from @516) is a floor of the
/// traces: Bugs standing on a live rocket digs a tunnel on it, attached to its box, and it moves with the rocket.
#[test]
fn a_tunnel_dug_on_a_sideways_rocket_rides_it() {
    let Some((mut h, b, _)) = pair() else { return };
    let cls = h.w.lit("BugsBunnyRocketFProjectile_C");
    let (rx, ry) = (-300.0, 400.0);
    let east = [Some(0.0), Some(1.0), Some(0.0)];
    let id = comp_spawn_projectile(&mut h.w, b, cls, rx, ry, east, 1200.0, 1200.0, None).expect("the rocket");
    // the box is on after 0.067 s; Bugs is put above it and falls onto it
    for _ in 0..6 {
        h.step(&NONE);
    }
    let top = {
        let p = h.w.actors.projectiles.get(id).expect("the rocket");
        let s = p.solids.as_ref().and_then(|v| v.first()).expect("its box");
        assert!(s.on, "the box is on");
        (p.x, s.top)
    };
    {
        let body = &mut h.w.fighter_mut(b).body;
        (body.x, body.prev_x, body.y, body.prev_y) = (top.0, top.0, top.1 + 60.0, top.1 + 60.0);
        body.vx = 0.0;
        body.vy = 0.0;
    }
    let mut rode = false;
    for _ in 0..30 {
        h.step(&NONE);
        let f = h.w.fighter(b);
        if f.body.on_floor
            && matches!(f.platforms.base, Some(PlatformRef::Spawned(ActorRef::Projectile(p), _)) if p == id)
        {
            rode = true;
            break;
        }
    }
    assert!(rode, "Bugs stands on the rocket");
    dig(&mut h, b);
    let ids = tunnels_of(&h.w, b);
    assert_eq!(ids.len(), 1, "the dig's tunnel");
    let (x0, y0, at) = tunnel(&h.w, ids[0]).expect("alive");
    let at = at.expect("attached to the rocket");
    assert!(matches!(at.floor, PlatformRef::Spawned(ActorRef::Projectile(p), _) if p == id), "{at:?}");
    let rocket_top = h.w.actors.projectiles.get(id).and_then(|p| p.solids.as_ref()?.first().map(|s| s.top)).unwrap();
    assert!((y0 - rocket_top).abs() < 200.0, "the tunnel (y {y0}) sits on the rocket (top {rocket_top})");
    for _ in 0..10 {
        h.step(&NONE);
    }
    let (x1, y1, _) = tunnel(&h.w, ids[0]).expect("alive");
    let (fx, fy) = floor_anchor(&h.w, at.floor).expect("the rocket's box");
    assert_eq!((x1, y1), (at.x + (fx - at.floor_x), at.y + (fy - at.floor_y)), "it follows the box");
    assert!(x1 > x0 + 100.0, "it moved with the rocket ({x0} to {x1})");
}
