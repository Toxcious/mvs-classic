//! Garnet's ground down shockwaves (`chars/garnet/shockwave.rs`, GarnetShockwaveHitBox and its Left / Right trails) on
//! a deployed Jerry, which no trace match runs: the HitBox answers Pawn and ProjectileDestructible at Overlap, so its
//! sweep meets Jerry's Capsule and ProjectileHurtBox and its pfgDoDamage takes his health (`combat::hits`
//! `hit_box_actor_hits`). On a fresh World of Garnet against Tom and Jerry; without a store the test checks nothing.

use mvs_anim::montage::PROXY_NONE;
use mvs_sim::actors::ActorId;
use mvs_sim::chars::tom_and_jerry::jerry::{jerry_of, spawn_jerry};
use mvs_sim::fighter::anim::montages::start_montage;
use mvs_sim::fighter::{FighterId, actor_y};
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness::{self, Harness};

const NONE: [InputState; 2] = [NO_INPUT, NO_INPUT];

fn player(c: &str, team: u8) -> MatchPlayer {
    MatchPlayer { character: Some(c.to_owned()), team: Some(team), ..MatchPlayer::default() }
}

fn place(h: &mut Harness, f: FighterId, x: mvs_sim::Real) {
    let b = &mut h.w.fighter_mut(f).body;
    b.x = x;
    b.prev_x = x;
}

/// Garnet at x 0, Tom at x -1200 (she turns to him: the base trail runs that way), and his Jerry dropped `dx` from her
/// and left to come to rest on the floor, his own hit box off, as a player meets him.
fn world(dx: mvs_sim::Real) -> Option<(Harness, FighterId, ActorId)> {
    let setup = MatchSetup { players: vec![player("garnet", 0), player("tomandjerry", 1)], ..MatchSetup::default() };
    let mut h = harness::fresh(&setup, 1)?;
    for _ in 0..40 {
        h.step(&NONE);
    }
    let (g, tom) = (h.fighter(0), h.fighter(1));
    place(&mut h, g, 0.0);
    place(&mut h, tom, -1200.0);
    let (x, y) = (dx, actor_y(&h.w, g) + 200.0);
    let j = spawn_jerry(&mut h.w, tom, x, y, 0.0, 0.0, false, 0.0).expect("Jerry spawns");
    for _ in 0..150 {
        h.step(&NONE);
    }
    let s = jerry_of(&h.w, j).expect("he lies there");
    assert!(s.floor_attached && !s.hit_on, "at rest");
    assert_eq!(s.hp, 10.0);
    Some((h, g, j))
}

/// The ticks from the montage's start until his health fell (or he was gone), up to 120.
fn first_hit(h: &mut Harness, g: FighterId, j: ActorId) -> Option<usize> {
    let m = h.w.lit("Garnet_Attack_Ground_D_Montage");
    start_montage(&mut h.w, g, m, &PROXY_NONE, None);
    for n in 1..=120 {
        h.step(&NONE);
        let hp = jerry_of(&h.w, j).filter(|_| h.w.actors.actors.get(j).is_some_and(|a| !a.dead)).map(|s| s.hp);
        if hp.is_none_or(|hp| hp < 10.0) {
            return Some(n);
        }
    }
    None
}

#[test]
fn the_shockwave_hits_a_deployed_jerry_in_its_way() {
    let Some((mut h, g, j)) = world(-300.0) else { return };
    assert!(first_hit(&mut h, g, j).is_some(), "Jerry takes the shockwave's hit");
}
