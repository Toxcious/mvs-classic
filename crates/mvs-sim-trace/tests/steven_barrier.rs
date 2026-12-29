//! Steven_ShieldActor's BlockBox meets the ThrowHitBox of Batman's neutral attack.
//! The begin overlap calls BPI_Blocked on an enemy Batarang (@1617-2051).

use mvs_sim::World;
use mvs_sim::actors::ItemId;
use mvs_sim::actors::item::item_hit_radius;
use mvs_sim::actors::world_actor::WorldActorState;
use mvs_sim::chars::steven::barrier::StevenShield;
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::snapshot::SnapshotRing;
use mvs_sim::world::spawning::{comp_spawn_projectile, destroy_projectile};
use mvs_sim_trace::harness::{self, Harness};

const NONE: [InputState; 2] = [NO_INPUT; 2];

fn barrier(w: &World) -> &StevenShield {
    w.actors
        .actors
        .iter()
        .find_map(|(_, a)| match &a.state {
            WorldActorState::StevenShield(s) if !a.dead => Some(s),
            _ => None,
        })
        .expect("the disc left a barrier")
}

/// Start the throw just outside BlockBox so it first overlaps during the item's move.
fn setup(team: u8) -> Option<(Harness, ItemId)> {
    let player =
        |c: &str, team| MatchPlayer { character: Some(c.to_owned()), team: Some(team), ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player("steven", 0), player("batman", team)], ..MatchSetup::default() };
    let mut h = harness::fresh(&setup, 1)?;
    for _ in 0..60 {
        h.step(&NONE);
    }
    let steven = h.fighter(0);
    for (f, x, facing) in [(steven, -800.0, 1.0), (h.fighter(1), 800.0, -1.0)] {
        let b = &mut h.w.fighter_mut(f).body;
        (b.x, b.prev_x, b.facing_dir) = (x, x, facing);
    }
    let cls = h.w.lit("Item_BatarangV2_C");
    let it = (0..60)
        .find_map(|tick| {
            h.step(&[NO_INPUT, InputState { attack: tick < 4, ..NO_INPUT }]);
            h.w.actors
                .items
                .iter()
                .find(|(_, i)| i.cls == cls && !i.dead && i.box_on() && i.holder < 0)
                .map(|(id, _)| id)
        })
        .expect("Batman threw his Batarang");

    let disc = h.w.lit("StevenShieldProjectile_C");
    let y = h.w.fighter(steven).body.y + 400.0;
    let id = comp_spawn_projectile(&mut h.w, steven, disc, 0.0, y, [None; 3], 0.0, 0.0, None).expect("the disc");
    destroy_projectile(&mut h.w, id, false);
    let s = barrier(&h.w);
    let x = s.x + s.block.expect("BlockBox").hx + item_hit_radius(&h.w, it) + 2.0;
    let y = s.y;
    let i = h.w.actors.items.get_mut(it).unwrap();
    (i.x, i.prev_x, i.y, i.prev_y) = (x, x, y, y);
    assert!(i.vx < 0.0, "flying toward the shield");
    Some((h, it))
}

#[test]
fn the_barrier_blocks_an_enemy_batarang_as_it_enters() {
    let Some((mut h, it)) = setup(1) else { return };
    h.step(&NONE);
    assert_eq!(barrier(&h.w).hit_tick, Some(h.w.flow.tick));
    assert_eq!(barrier(&h.w).hit_heavy, Some(false), "OnHitVisuals(false)");
    h.step(&NONE);
    assert!(h.w.actors.items.get(it).is_none_or(|i| i.dead), "Destroyed after Blocked's delay");
}

#[test]
fn an_allied_batarang_overlaps_but_flies_on() {
    let Some((mut h, it)) = setup(0) else { return };
    let mut ring = SnapshotRing::new(1, &h.w);
    h.step(&NONE);
    let seq = h.w.actors.items.get(it).unwrap().seq;
    assert!(barrier(&h.w).inside.contains(&!seq), "the throw entered BlockBox");
    let frame = h.record();
    ring.save(1, &h.w);
    h.step(&NONE);
    assert!(h.w.actors.items.get(it).is_some_and(|i| !i.dead && i.box_on()));
    assert_eq!(barrier(&h.w).hit_tick, None);

    h.w.actors.items.get_mut(it).unwrap().no_collision = Some(true);
    h.step(&NONE);
    assert!(!barrier(&h.w).inside.contains(&!seq), "the overlap ended");

    let mut restored = h.w.clone();
    mvs_sim_trace::load_frame(&mut restored, &h.book, &frame);
    assert!(barrier(&restored).inside.contains(&!seq), "record kept the overlap");
    assert!(ring.load(1, &mut h.w));
    assert_eq!(barrier(&h.w).inside, barrier(&restored).inside);
}
