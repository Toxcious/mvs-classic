//! What Taz's anvil (C015Anvil_C, `chars/taz/perks.rs`; NeutralAnvil_C is its child) meets before its first
//! ItemThrowHit (`world/items.rs` `nav_static_boxes`): its profile ProjectileNavNoPlatform blocks WorldStatic and
//! ignores Platform, so it lies on a stage's WorldStatic floor piece and falls through a pass-through platform. No
//! trace match drops one there.

use mvs_sim::Real;
use mvs_sim::actors::ItemId;
use mvs_sim::actors::item::ItemExt;
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::world::World;
use mvs_sim::world::items::spawn_item;
use mvs_sim_trace::harness::{self, Harness};

const NONE: [InputState; 2] = [NO_INPUT, NO_INPUT];

/// Taz against Shaggy on `stage`, 13 ticks in, both moved away from x `away`.
fn on_stage(stage: &str, away: Real) -> Option<Harness> {
    let player = |c: &str| MatchPlayer { character: Some(c.to_owned()), bot: false, ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player("taz"), player("shaggy")], ..MatchSetup::default() };
    let mut h = harness::fresh_on(&setup, 1, stage)?;
    step(&mut h, 13);
    for (n, dx) in [(0, -600.0), (1, 600.0)] {
        let f = h.fighter(n);
        h.w.fighter_mut(f).body.x = away + dx;
    }
    Some(h)
}

fn step(h: &mut Harness, n: usize) {
    for _ in 0..n {
        h.step(&NONE);
    }
}

/// Taz's anvil at (x, y), at rest.
fn anvil(h: &mut Harness, x: Real, y: Real) -> ItemId {
    let taz = h.fighter(0);
    let cls = h.w.lit("C015Anvil_C");
    let it = spawn_item(&mut h.w, cls, taz, x, y, 0.0, 0.0, false, None).expect("the anvil");
    h.w.actors.items.get_mut(it).expect("alive").flying = true;
    it
}

fn platforms_on(w: &World, it: ItemId) -> bool {
    match &w.actors.items.get(it).expect("alive").ext {
        ItemExt::Anvil(a) => a.platforms_on,
        _ => panic!("not an anvil"),
    }
}

/// On the Haunted Mansion the centre floor (ScoobyFloor2, x -470 .. 470, top -9) is a stage solid of profile Floor,
/// WorldStatic, not the stage block: dropped over it the anvil comes to rest on it and stays.
#[test]
fn the_anvil_lies_on_a_floor_piece() {
    let Some(mut h) = on_stage("scoobydoo", 0.0) else { return };
    let g = h.w.stage.ground;
    assert!(g.right < -470.0 || g.left > 470.0, "the stage block is not the centre floor: {g:?}");
    let it = anvil(&mut h, 0.0, 600.0);
    step(&mut h, 240);
    let y = h.w.actors.items.get(it).expect("alive").y;
    assert!(y > -9.0 && y < 200.0, "it lies on the floor: at {y}");
    step(&mut h, 10);
    let i = h.w.actors.items.get(it).expect("alive");
    assert_eq!((i.x, i.y), (0.0, y), "it stays");
}

/// On the Sky Arena (m011) the anvil falls through a pass-through platform while its capsule ignores Platform,
/// and lies on it once an ItemThrowHit made it block the channel (@7620).
#[test]
fn the_anvil_meets_a_platform_after_its_first_hit() {
    let Some(h) = on_stage("m011", 0.0) else { return };
    let p = h.w.stage.stage_platforms.iter().find(|p| p.left < 0.0 && p.right > 0.0).expect("the middle platform");
    let (x, top) = ((Real::from(p.left) + Real::from(p.right)) / 2.0, Real::from(p.top));
    assert!(top > mvs_sim::math::narrow(h.w.stage.ground.top) + 300.0, "the platform is over the block");
    for on in [false, true] {
        let Some(mut h) = on_stage("m011", x) else { return };
        let it = anvil(&mut h, x, top + 300.0);
        if let Some(i) = h.w.actors.items.get_mut(it)
            && let ItemExt::Anvil(a) = &mut i.ext
        {
            a.platforms_on = on;
        }
        let mut low = Real::INFINITY;
        for _ in 0..60 {
            h.step(&NONE);
            let Some(i) = h.w.actors.items.get(it) else { break };
            low = low.min(i.y);
            if !on {
                assert!(!platforms_on(&h.w, it) || i.y < top, "no hit before it passed the platform");
            }
        }
        if on {
            assert!(low > top && low < top + 200.0, "it lies on the platform: down to {low}, top {top}");
        } else {
            assert!(low < top, "it falls through the platform: down to {low}, top {top}");
        }
    }
}
