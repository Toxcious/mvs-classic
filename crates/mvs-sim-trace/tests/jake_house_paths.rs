//! Jake's house and stretch paths that no match runs (`chars/jake/house.rs`, `stretch.rs`), on the World of the
//! baseline trace at a frame with the actor live: the house's InputTriggered jump and its stop, the stretch's bounce of
//! an enemy standing on the spline; and, on a fresh World, an enemy Batarang thrown into the house and The Court's
//! ball, which no one owns, falling into it. Without a store or a trace the tests check nothing and say so.

use mvs_anim::montage::PROXY_NONE;
use mvs_sim::actors::item::ItemExt;
use mvs_sim::actors::{ActorRef, WorldActorState};
use mvs_sim::events::Event;
use mvs_sim::fighter::anim::montages::start_montage;
use mvs_sim::fighter::set_grounded;
use mvs_sim::fighter::signal_bound;
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::names::Name;
use mvs_sim::registry::signals::FighterSignal;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::world::World;
use mvs_sim_trace::harness;

const NONE: [InputState; 2] = [NO_INPUT, NO_INPUT];

fn house_of(h: &harness::Harness) -> Option<&mvs_sim::chars::jake::house::JakeHouse> {
    house_in(&h.w)
}

fn house_in(w: &World) -> Option<&mvs_sim::chars::jake::house::JakeHouse> {
    w.actors.actors.iter().find_map(|(_, a)| match &a.state {
        WorldActorState::JakeHouse(s) if !a.dead => Some(s),
        _ => None,
    })
}

/// InputeTriggered @14109: a Jump press (input 2) with Jake grounded and the gate open launches him by NetImpulse and
/// shuts the gate until the stop impulse's Delay.
#[test]
fn the_houses_jump_press_launches_and_reopens_its_gate() {
    let Some(mut h) = harness::at_baseline_where("jake-jake", 0, |w| house_in(w).is_some_and(|s| s.jump_gate)) else {
        return;
    };
    let owner = |a: &mvs_sim::actors::WorldActor| matches!(a.state, WorldActorState::JakeHouse(_)).then_some(a.owner);
    let f = h.w.actors.actors.iter().find_map(|(_, a)| owner(a)).expect("the house's Jake");
    // (on the floor, where the press is taken)
    set_grounded(&mut h.w, f, true);
    h.w.fighter_mut(f).moves.net = None;
    signal_bound(&mut h.w, f, FighterSignal::InputTriggered, false, 2.0, Name::NONE, None);
    let net = h.w.fighter(f).moves.net.as_ref().expect("the jump's NetImpulse");
    assert!(net.vy > 2000.0, "the impulse carries JumpVelocity: {}", net.vy);
    let s = house_of(&h).expect("the house");
    assert!(!s.jump_gate, "the gate shut");
    assert!(s.jump_stop_at > 0.0, "the stop's Delay is pending");
    // A second press while the gate is shut does nothing.
    h.w.fighter_mut(f).moves.net = None;
    signal_bound(&mut h.w, f, FighterSignal::InputTriggered, false, 2.0, Name::NONE, None);
    assert!(h.w.fighter(f).moves.net.is_none());
    for _ in 0..40 {
        h.step(&NONE);
        if house_of(&h).is_none() {
            return; // the house's timer ended it first
        }
    }
    assert!(house_of(&h).is_none_or(|s| s.jump_gate), "the gate reopened with the stop impulse");
}

/// The stretch's bounce: an enemy placed on the spline is bounced once (BouncedFighters) and launched.
#[test]
fn the_stretch_bounces_an_enemy_on_its_spline_once() {
    // a stretch out, nothing bounced on it yet
    let stretch = |w: &World| {
        w.actors.actors.iter().find_map(|(id, a)| match &a.state {
            WorldActorState::Stretch(s) if !a.dead && !s.retracting && s.points.len() > 2 && s.bounced.is_empty() => {
                Some(id)
            }
            _ => None,
        })
    };
    let Some(mut h) = harness::at_baseline_where("jake-shaggy", 0, |w| stretch(w).is_some()) else { return };
    let enemy = h.fighter(1);
    let id = stretch(&h.w).expect("the stretch of the frame");
    let (px, py) = match &h.w.actors.actors.get(id).expect("the stretch").state {
        WorldActorState::Stretch(s) => (s.points[s.points.len() - 2], s.points[s.points.len() - 1]),
        _ => unreachable!(),
    };
    let b = &mut h.w.fighter_mut(enemy).body;
    b.x = px;
    b.prev_x = px;
    b.y = py;
    b.prev_y = py;
    h.step(&NONE);
    let vid = h.w.fighter(enemy).id;
    match &h.w.actors.actors.get(id).expect("the stretch").state {
        WorldActorState::Stretch(s) => assert!(s.bounced.contains(&vid), "the enemy was bounced"),
        _ => unreachable!(),
    }
}

/// An enemy Batarang (an item, IsProjectile while thrown) flying into the house: the begin overlap reflects it
/// (ReflectedActors, @10535-12078) onto Jake's team; its Reflected leaves no Creator (Jake is neither Batman nor
/// Arya) and its MulticastReflect turns CanControl off and clears the ReturnTimer, so it never comes back to Batman.
#[test]
fn the_house_reflects_an_enemy_batarang_onto_jakes_team() {
    let player =
        |c: &str, team: u8| MatchPlayer { character: Some(c.to_owned()), team: Some(team), ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player("jake", 0), player("batman", 1)], ..MatchSetup::default() };
    let Some(mut h) = harness::fresh(&setup, 1) else { return };
    for _ in 0..10 {
        h.step(&NONE);
    }
    let (jake, batman) = (h.fighter(0), h.fighter(1));
    for (f, x, d) in [(jake, 0.0, -1.0), (batman, -900.0, 1.0)] {
        let b = &mut h.w.fighter_mut(f).body;
        (b.x, b.prev_x, b.facing_dir) = (x, x, d);
    }
    let m = h.w.lit("Jake_House_Montage");
    start_montage(&mut h.w, jake, m, &PROXY_NONE, None);
    for _ in 0..40 {
        h.step(&NONE);
        if house_of(&h).is_some() {
            break;
        }
    }
    assert!(house_of(&h).is_some(), "the house is up");
    let m = h.w.lit("Batman_Attack_N_Montage");
    start_montage(&mut h.w, batman, m, &PROXY_NONE, None);
    let batarang = |h: &harness::Harness| {
        h.w.actors.items.iter().find(|(_, i)| !i.dead && h.w.names.str(i.cls) == "Item_BatarangV2_C").map(|(id, _)| id)
    };
    let mut thrown = false;
    for _ in 0..90 {
        h.step(&NONE);
        thrown |= batarang(&h).is_some();
        if house_of(&h).is_some_and(|s| s.reflected.iter().any(|r| matches!(r.pr, ActorRef::Item(_)))) {
            break;
        }
    }
    assert!(thrown, "Batman threw his Batarang");
    let s = house_of(&h).expect("the house is still up");
    let Some(ActorRef::Item(it)) = s.reflected.iter().map(|r| r.pr).find(|r| matches!(r, ActorRef::Item(_))) else {
        panic!("the house reflected the Batarang");
    };
    let i = h.w.actors.items.get(it).expect("the Batarang lives");
    assert_eq!(i.owner, Some(jake), "Jake owns the reflected Batarang");
    assert!(i.vx < 0.0, "it flies back the way it came: {}", i.vx);
    let ItemExt::Batarang(b) = &i.ext else { panic!("a Batarang's state") };
    let jake_team = h.w.fighter(jake).team.team;
    assert_eq!(b.team, jake_team, "its TeamIndex is Jake's");
    assert_eq!(b.creator_ov, Some(None), "no Creator: Jake is neither Batman nor Arya");
    assert!(!b.can_control, "CanControl off");
    assert!(b.return_left <= 0.0, "the ReturnTimer cleared");
    for _ in 0..120 {
        h.step(&NONE);
        let Some(i) = h.w.actors.items.get(it).filter(|i| !i.dead) else { break };
        let ItemExt::Batarang(b) = &i.ext else { unreachable!() };
        assert!(!b.collected, "the Batarang never returns to Batman");
        assert_eq!(b.team, jake_team, "it stays on Jake's team");
    }
}

/// The Court's ball (a stage item no one has picked up, no owner) falling into the house: Comp_ReflectProjectile has
/// no owner gate (BPI_CanBeReflected @106-152 alone), so the begin overlap reflects it onto Jake's team with the
/// reflect sound, PS_Reflect and the house's Bounce.
#[test]
fn the_house_reflects_the_courts_ball_no_one_owns() {
    let player =
        |c: &str, team: u8| MatchPlayer { character: Some(c.to_owned()), team: Some(team), ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player("jake", 0), player("shaggy", 1)], ..MatchSetup::default() };
    let Some(mut h) = harness::fresh_on(&setup, 1, "m010") else { return };
    for _ in 0..10 {
        h.step(&NONE);
    }
    let (jake, shaggy) = (h.fighter(0), h.fighter(1));
    for (f, x, d) in [(jake, 600.0, -1.0), (shaggy, -1500.0, 1.0)] {
        let b = &mut h.w.fighter_mut(f).body;
        (b.x, b.prev_x, b.facing_dir) = (x, x, d);
    }
    let m = h.w.lit("Jake_House_Montage");
    start_montage(&mut h.w, jake, m, &PROXY_NONE, None);
    for _ in 0..40 {
        h.step(&NONE);
        if house_of(&h).is_some() {
            break;
        }
    }
    let (hx, hy) = {
        let s = house_of(&h).expect("the house is up");
        (s.x, s.y)
    };
    let ball = h.w.lit("Item_Basketball_C");
    let it = mvs_sim::world::items::spawn_stage_item(&mut h.w, ball, hx, hy + 300.0).expect("the ball");
    let seq = h.w.actors.items.get(it).expect("the ball").seq;
    assert_eq!(h.w.actors.items.get(it).expect("the ball").owner, None, "no one owns the ball");
    h.w.events.clear();
    for _ in 0..40 {
        h.step(&NONE);
        if house_of(&h).is_none_or(|s| s.reflected.iter().any(|r| r.pr == ActorRef::Item(it))) {
            break;
        }
    }
    let s = house_of(&h).expect("the house is still up");
    assert!(s.reflected.iter().any(|r| r.pr == ActorRef::Item(it)), "the house reflected the ball");
    let i = h.w.actors.items.get(it).filter(|i| !i.dead).expect("the ball lives");
    assert_eq!(i.owner, Some(jake), "Jake owns the reflected ball");
    let team = h.w.fighter(jake).team.team;
    assert_eq!(mvs_sim::actors::item::item_destructible_team(&h.w, it), team, "its TeamIndex is Jake's");
    let jid = h.w.fighter(jake).id;
    let sfx = h.w.lit("sfx_shared_combat_reflect");
    let ev = &h.w.events;
    assert!(
        ev.iter().any(|e| matches!(e, Event::Sound { fighter, ev, .. } if *fighter == jid && *ev == sfx)),
        "the reflect sound"
    );
    assert!(
        ev.iter().any(|e| matches!(e, Event::ReflectFx { actor, item: true, owner } if *actor == seq && *owner == jid)),
        "PS_Reflect on the ball in Jake's colour"
    );
}
