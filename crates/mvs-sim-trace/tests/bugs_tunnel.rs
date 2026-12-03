//! Bugs Bunny's tunnel paths that no match runs (`chars/bugs/tunnel.rs`, `actors/tunnel_carry.rs`), on a fresh World of
//! Bugs Bunny and a team mate: the dig (Buff_Tunneling) spawning its tunnel from the pawn's world tick, the jump that
//! ends it early spawning the second, and a crouching team mate teleported from one to the other (Buff_TunnelTeleport).
//! Without a store the tests check nothing and say so.
//! A target in a tunnel is not carried and a falling safe is. Not reached: the carry of an item through the tunnel
//! (`overlap_began`), the Escapist perk, and the glide's slow fall on the stage's floor.

use mvs_sim::actors::{ActorId, ActorRef, WorldActorState};
use mvs_sim::chars::bugs::tunnel::{TeleportExt, tunnels_of};
use mvs_sim::combat::buffs::{BuffExt, buff_of, spawn_buff};
use mvs_sim::fighter::FighterId;
use mvs_sim::fighter::traces::{
    OBJ_DAMAGE_DESTRUCTIBLE, OBJ_ITEM_DESTRUCTIBLE, OBJ_PROJECTILE_DESTRUCTIBLE, capsule_x_overlap_actors,
};
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::registry::CharHooks;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::world::spawning::comp_spawn_projectile;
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
