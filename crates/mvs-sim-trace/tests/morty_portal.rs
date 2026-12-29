//! Morty's ProjectileAccelerator checks the ItemDestructible sphere of a teammate's thrown item.

use mvs_sim::actors::lists::Accelerator;
use mvs_sim::actors::{ActorRef, ItemClass};
use mvs_sim::chars::morty::accelerator_tick;
use mvs_sim::combat::hits::hit_anything;
use mvs_sim::events::Event;
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::setup::{MatchPlayer, MatchSetup, TeamStyle};
use mvs_sim_trace::harness;

#[test]
fn a_friendly_batarang_speeds_up_once_until_it_hits() {
    let player = |c: &str, team| MatchPlayer { character: Some(c.into()), team: Some(team), ..MatchPlayer::default() };
    let setup = MatchSetup {
        team_style: TeamStyle::TwoVsTwo,
        players: vec![player("batman", 0), player("morty", 1), player("morty", 0), player("shaggy", 1)],
        ..MatchSetup::default()
    };
    let Some(mut h) = harness::fresh(&setup, 1) else { return };
    for _ in 0..60 {
        h.step(&[NO_INPUT; 4]);
    }
    let (enemy, ally) = (h.fighter(1), h.fighter(2));
    // Spawn through Batman_Attack_N_Montage so the item's own sphere, speed and team are in effect.
    let it = (0..60)
        .find_map(|tick| {
            let mut input = [NO_INPUT; 4];
            input[0] = InputState { attack: tick < 4, ..NO_INPUT };
            h.step(&input);
            h.w.actors.items.iter().find(|(_, i)| i.class == ItemClass::ItemBatarangV2 && !i.dead).map(|(id, _)| id)
        })
        .expect("Batman threw his Batarang");
    let w = &mut h.w;
    let item = w.actors.items.get(it).unwrap();
    let (x, y, radius) = (item.x, item.y, item.hurt_radius());
    assert!(radius > 0.0 && item.movement_active());
    let motion = |w: &mvs_sim::World| {
        let i = w.actors.items.get(it).unwrap();
        (i.vx, i.vy, i.max_speed)
    };
    let initial = motion(w);
    assert!(initial.0 != 0.0 && initial.2 > 0.0);

    // Advance the portal alone to isolate its begin overlap from the Batarang's steering and return.
    let cls = w.lit("ProjectileAccelerator_C");
    let portal = |owner, seq| Accelerator {
        cls,
        seq,
        owner,
        x,
        y,
        facing: 1.0,
        age: 0,
        dead: false,
        blast_at: 0.1,
        blast_bounds: Default::default(),
        inside: Default::default(),
        doom: None,
        end_tick: 0,
    };
    let other = w.actors.accelerators.insert(portal(enemy, 1));
    let own = w.actors.accelerators.insert(portal(ally, 2));
    let count = |w: &mvs_sim::World| w.events.iter().filter(|e| matches!(e, Event::AcceleratorBuff { .. })).count();
    accelerator_tick(w, other);
    // BoxExtent.X is 75. A near miss must not use the wider pickup area.
    w.actors.accelerators.get_mut(own).unwrap().x = x + radius + 76.0;
    accelerator_tick(w, own);
    assert_eq!(motion(w), initial);
    assert_eq!(count(w), 0);

    w.actors.accelerators.get_mut(own).unwrap().x = x;
    accelerator_tick(w, own);
    accelerator_tick(w, own);
    assert_eq!(motion(w), (initial.0 * 2.0, initial.1 * 2.0, initial.2 * 2.0));
    assert_eq!(count(w), 1);

    // Starting another overlap replays the cue but cannot apply a second speed multiplier.
    w.actors.accelerators.get_mut(own).unwrap().x = x + radius + 76.0;
    accelerator_tick(w, own);
    w.actors.accelerators.get_mut(own).unwrap().x = x;
    accelerator_tick(w, own);
    assert_eq!(motion(w), (initial.0 * 2.0, initial.1 * 2.0, initial.2 * 2.0));
    assert_eq!(count(w), 2);

    hit_anything(w, ActorRef::Item(it), ActorRef::Fighter(enemy));
    assert_eq!(motion(w), initial, "the hit removes the modifier");
    accelerator_tick(w, own);
    assert_eq!(motion(w), initial, "remaining inside cannot start a second buff");
    assert_eq!(count(w), 2);
}
