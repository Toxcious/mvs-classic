//! BaseFighter OnLanded @110894-110973, @113693-113738 checks the floor actor's class.
//! Steven's neutral dodge blocks enemies, but only his up special makes a SpawnedPlatformParent.

use mvs_sim::actors::ActorRef;
use mvs_sim::chars::steven::{steven, steven_w};
use mvs_sim::fighter::{PlatformRef, cap_half, moves, set_grounded};
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness::{self, Harness};

/// Put the second Steven just above his opponent's shield, with wall fatigue and no up specials left.
fn land_on_shield(press: InputState, class: &str) -> Option<Harness> {
    let player =
        |team| MatchPlayer { character: Some("steven".to_owned()), team: Some(team), ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player(0), player(1)], ..MatchSetup::default() };
    let mut h = harness::fresh(&setup, 1)?;
    for _ in 0..60 {
        h.step(&[NO_INPUT; 2]);
    }
    let rider = h.fighter(1);
    let cls = h.w.lit(class);
    h.step(&[press, NO_INPUT]);
    let (id, x, top) = (0..120)
        .find_map(|_| {
            h.step(&[NO_INPUT; 2]);
            h.w.actors.actors.iter().find_map(|(id, actor)| {
                if actor.dead || actor.cls != cls {
                    return None;
                }
                let plat = actor.plat.as_ref()?;
                let part = &plat.parts[usize::from(plat.collision?)];
                part.on.then_some((id, part.x, part.top))
            })
        })
        .unwrap_or_else(|| panic!("{class} never started blocking"));

    set_grounded(&mut h.w, rider, false);
    let y = top + cap_half(&h.w, rider) + 10.0;
    let fi = h.w.fighter_mut(rider);
    (fi.body.x, fi.body.y, fi.body.vy) = (x, y, -900.0);
    fi.wall.wall_touches = 5;
    fi.jump.jumps = 2;
    moves::set_wall_capped(&mut h.w, rider);
    steven_w(&mut h.w, rider).pawn.up_shield_ammo = 0.0;
    for _ in 0..6 {
        h.step(&[NO_INPUT; 2]);
        if h.w.fighter(rider).body.on_floor {
            break;
        }
    }
    let fi = h.w.fighter(rider);
    assert!(
        fi.body.on_floor && matches!(fi.platforms.base, Some(PlatformRef::Spawned(ActorRef::Actor(a), _)) if a == id),
        "landed on {class}"
    );
    assert_eq!(fi.jump.jumps, 0, "both landings reset jumps");
    Some(h)
}

#[test]
fn the_enemy_dodge_bubble_counts_as_solid_ground() {
    let Some(h) = land_on_shield(InputState { dodge: true, ..NO_INPUT }, "StevenCollisionBlock_C") else { return };
    let rider = h.fighter(1);
    let wall = &h.w.fighter(rider).wall;
    assert!(!wall.wall_capped);
    assert_eq!(wall.wall_touches, 0);
    let pawn = &steven(&h.w, rider).pawn;
    assert_eq!(pawn.up_shield_ammo, pawn.up_shield_ammo_max);
}

#[test]
fn the_enemy_up_special_platform_keeps_wall_fatigue() {
    let Some(h) = land_on_shield(InputState { special: true, y: 1.0, ..NO_INPUT }, "Steven_ShieldActor_Up_C") else {
        return;
    };
    let rider = h.fighter(1);
    let wall = &h.w.fighter(rider).wall;
    assert!(wall.wall_capped);
    assert_eq!(wall.wall_touches, 5);
    assert_eq!(steven(&h.w, rider).pawn.up_shield_ammo, 0.0);
}
