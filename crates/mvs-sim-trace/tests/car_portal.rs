//! PortalParent checks the car's current IgnorePortal tag on a new overlap (@10405).

use mvs_sim::actors::{ActorRef, WorldActorState};
use mvs_sim::chars::gizmo::{car::car_of, gizmo};
use mvs_sim::chars::rick::portal::EXIT_PORTAL;
use mvs_sim::chars::rick::portal_comp::{get_allied_portals, spawn_object};
use mvs_sim::chars::rick::teleport::portal_loc;
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness;

fn player(character: &str, team: u8) -> MatchPlayer {
    MatchPlayer { character: Some(character.to_owned()), team: Some(team), ..MatchPlayer::default() }
}

/// UpdateDriverInfo adds IgnorePortal while driving and removes it on dismount (@4847, @5200).
/// The team check still applies to an empty car (PortalParent @11852).
#[test]
fn only_an_allied_car_without_a_driver_goes_through() {
    for (team, jump) in [(0, false), (1, true), (0, true)] {
        let players = vec![player("gizmo", 0), player("rick", team), player("shaggy", 1)];
        let Some(mut h) = harness::fresh(&MatchSetup { players, ..MatchSetup::default() }, 1) else { return };
        for _ in 0..150 {
            h.step(&[NO_INPUT; 3]);
        }
        let (g, rick) = (h.fighter(0), h.fighter(1));
        for (f, x) in [(g, 0.0), (rick, -1100.0), (h.fighter(2), 1100.0)] {
            let b = &mut h.w.fighter_mut(f).body;
            b.x = x;
            b.prev_x = x;
        }

        // Ground side special spawns the car. Wait for its jump-out gate to open.
        h.step(&[InputState { x: 1.0, special: true, ..NO_INPUT }, NO_INPUT, NO_INPUT]);
        for _ in 0..45 {
            h.step(&[NO_INPUT; 3]);
        }
        let id = gizmo(&h.w, g).drives.expect("Gizmo is driving");
        let p = h.w.actors.projectiles.get(id).expect("car");
        let (x, y) = (p.x, p.y);
        let forward = h.w.fighter(g).body.facing_dir;
        // Put the entrance in the path of the launched car, or over the car still being driven.
        let cls = h.w.lit(EXIT_PORTAL);
        spawn_object(&mut h.w, rick, x + if jump { 500.0 * forward } else { 0.0 }, y, cls);
        spawn_object(&mut h.w, rick, -700.0 * forward, y + 300.0, cls);
        let portals = get_allied_portals(&mut h.w, rick);
        assert_eq!(portals.len(), 2);
        let ActorRef::Actor(enter) = portals[0] else { panic!("portal") };
        let exit = portal_loc(&h.w, Some(portals[1]));
        for _ in 0..15 {
            h.step(&[NO_INPUT; 3]);
        }

        h.step(&[InputState { jump, ..NO_INPUT }, NO_INPUT, NO_INPUT]);
        let car = ActorRef::Projectile(id);
        for tick in 0..=24 {
            let WorldActorState::PortalActor(entrance) = &h.w.actors.actors.get(enter).expect("entrance").state else {
                panic!("portal")
            };
            // A driven car disables its HurtCollision overlap events (@1447).
            assert!(entrance.collision);
            if !jump || entrance.inside.contains(&car) {
                let p = h.w.actors.projectiles.get(id).expect("car");
                assert_eq!(car_of(&p.ext).expect("car state").driven, !jump);
                let through = jump && team == 0;
                assert_eq!(entrance.teleported.contains_key(&car), through, "team {team}, jump {jump}");
                assert_eq!((p.x, p.y) == exit, through, "team {team}, jump {jump}");
                break;
            }
            assert!(tick < 24, "no car overlap for team {team}, jump {jump}");
            h.step(&[NO_INPUT; 3]);
        }
    }
}
