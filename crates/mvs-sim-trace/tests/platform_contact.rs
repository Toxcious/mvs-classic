//! BaseFighter's capsule hit @128863 asks Steven's up shield for the bounce multiplier before BFBounce.

use mvs_sim::actors::world_actor::WorldActorState;
use mvs_sim::actors::{ActorId, ActorRef};
use mvs_sim::combat::hit::Launch;
use mvs_sim::fighter::{PlatformRef, cap_half, set_grounded};
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness::{self, Harness};

fn land_on_shield(perk: bool, edge: bool, vy: f32) -> Option<(Harness, ActorId)> {
    let mut owner = MatchPlayer { character: Some("steven".to_owned()), team: Some(0), ..MatchPlayer::default() };
    if perk {
        owner.perks.push("Perk_Steven_ShieldBounce".to_owned());
    }
    let enemy = MatchPlayer { character: Some("shaggy".to_owned()), team: Some(1), ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![owner, enemy], ..MatchSetup::default() };
    let mut h = harness::fresh(&setup, 1)?;
    for _ in 0..60 {
        h.step(&[NO_INPUT; 2]);
    }
    h.step(&[InputState { special: true, y: 1.0, ..NO_INPUT }, NO_INPUT]);
    for _ in 0..100 {
        h.step(&[NO_INPUT; 2]);
    }
    let (owner, enemy) = (h.fighter(0), h.fighter(1));
    let cls = h.w.lit("Steven_ShieldActor_Up_C");
    let (id, actor) = h.w.actors.actors.iter().find(|(_, a)| a.cls == cls && !a.dead).expect("up shield");
    let plat = actor.plat.as_ref().expect("platform");
    let part = &plat.parts[usize::from(plat.collision.expect("Collision"))];
    assert!(part.on);

    // The incoming launch starts above the face, or just beyond it where the lower hemisphere catches the corner.
    let x = if edge { part.right + 15.0 } else { part.x };
    let y = part.top + cap_half(&h.w, enemy) + 5.0;
    set_grounded(&mut h.w, enemy, false);
    let f = h.w.fighter_mut(enemy);
    (f.body.x, f.body.y) = (x, y);
    f.attackers.most_recent_attacker = Some(owner);
    f.hit.hitstun = 30.0;
    f.hit.true_hitstun = 18.0;
    f.hit.launch = Some(Launch { vy, kbi: 1.0, ..Launch::default() });
    h.step(&[NO_INPUT; 2]);

    check_contact(&h, id, perk);
    Some((h, id))
}

fn check_contact(h: &Harness, id: ActorId, perk: bool) {
    let f = h.w.fighter(h.fighter(1));
    assert!(f.body.on_floor && f.hit.hitstun > 0.0);
    assert!(matches!(f.platforms.base, Some(PlatformRef::Spawned(ActorRef::Actor(a), _)) if a == id));
    let WorldActorState::StevenShield(shield) = &h.w.actors.actors.get(id).expect("the shield").state else {
        panic!("expected Steven's shield")
    };
    assert_eq!(shield.bounce_perk, perk);
    assert_eq!(shield.bounce_counter, 1, "one contact, even where the two boxes coincide");
}

fn spike(perk: bool, edge: bool) -> Option<f32> {
    let (h, _) = land_on_shield(perk, edge, -2000.0)?;
    let f = h.w.fighter(h.fighter(1));
    assert!(f.hit.floor_bounce_hurt && f.hit.hitpause > 0.0, "floor bounce");
    Some(f.hit.launch.as_ref().expect("rebound").vy)
}

#[test]
fn the_up_shield_counts_the_landing_and_boosts_the_rebound_only_with_the_perk() {
    for edge in [false, true] {
        let Some(plain) = spike(false, edge) else { return };
        let boosted = spike(true, edge).expect("same store");
        assert!(plain > 0.0);
        assert!((boosted - plain * 1.3).abs() < 0.001, "plain {plain}, boosted {boosted}");
    }
}

#[test]
fn a_slow_hitstun_landing_counts_once_without_rebounding() {
    // ApplyKnockback scales this to 525 down. BFBounce @1642 needs more than 700 on a floor.
    let Some((mut h, id)) = land_on_shield(false, false, -600.0) else { return };
    let f = h.w.fighter(h.fighter(1));
    assert_eq!(f.hit.base_vy, -525.0);
    assert_eq!(f.hit.hitpause, 0.0);
    assert!(!f.hit.floor_bounce_hurt && !f.hit.bouncing);
    assert_eq!(f.body.vy, 0.0);

    h.step(&[NO_INPUT; 2]);
    check_contact(&h, id, false);
}
