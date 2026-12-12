//! WW_ShieldActor's BlockCollision against what is not a projectile of the World (`actors/shield_actor.rs`
//! `other_overlaps`, `shield_moved`, `shield_begin`): its begin overlap @2157 takes any SpawnedActorParent whose
//! HitBox-type component overlaps it, so an enemy's thrown item and an enemy's world actor with hit shapes are
//! Blocked (DestroyOnBlocked: destroyed), an ally's item is not (the team test @2232). Finn's shoulder bash
//! (Finn_Shoulder_Bash_Montage) spawns the shield. No trace match has a shield meet an item or a world actor. On fresh
//! Worlds; without a store they check nothing.

use mvs_anim::montage::PROXY_NONE;
use mvs_sim::actors::shield_actor::{ShieldActor, shield_of};
use mvs_sim::actors::world_actor::WorldActorState;
use mvs_sim::actors::{ActorId, ItemId};
use mvs_sim::events::Event;
use mvs_sim::fighter::FighterId;
use mvs_sim::fighter::anim::montages::start_montage;
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness::{self, Harness};

const NONE: [InputState; 2] = [NO_INPUT, NO_INPUT];

/// Finn (the first) at x = -300 facing +x and the other at `ox` facing him, both landed, with the teams given.
fn world(other: &str, teams: [u8; 2], ox: mvs_sim::Real) -> Option<Harness> {
    let players = [("finn", teams[0]), (other, teams[1])]
        .iter()
        .map(|&(c, team)| MatchPlayer { character: Some(c.to_owned()), team: Some(team), ..MatchPlayer::default() })
        .collect();
    let mut h = harness::fresh(&MatchSetup { players, ..MatchSetup::default() }, 1)?;
    for _ in 0..40 {
        h.step(&NONE);
    }
    for (n, x, fc) in [(0, -300.0, 1.0), (1, ox, -1.0)] {
        let f = h.fighter(n);
        let b = &mut h.w.fighter_mut(f).body;
        b.x = x;
        b.prev_x = x;
        b.facing_dir = fc;
    }
    h.step(&NONE);
    Some(h)
}

fn play(h: &mut Harness, f: FighterId, montage: &str) {
    let m = h.w.lit(montage);
    start_montage(&mut h.w, f, m, &PROXY_NONE, None);
}

/// The live shield of the shoulder bash.
fn shield_id(h: &Harness) -> Option<ActorId> {
    let cls = h.w.lit("WW_ShieldActor_C");
    h.w.actors.actors.iter().find(|(_, a)| a.cls == cls && !a.dead).map(|(id, _)| id)
}

fn shield(h: &Harness, id: ActorId) -> &ShieldActor {
    shield_of(h.w.actors.actors.get(id).expect("the shield")).expect("a shield actor")
}

/// Finn's shoulder bash, stepped until its shield stands.
fn bash(h: &mut Harness) -> ActorId {
    let finn = h.fighter(0);
    play(h, finn, "Finn_Shoulder_Bash_Montage");
    for _ in 0..30 {
        h.step(&NONE);
        if let Some(id) = shield_id(h) {
            return id;
        }
    }
    panic!("no WW_ShieldActor_C from Finn_Shoulder_Bash_Montage");
}

fn blocks(h: &Harness) -> usize {
    let ev = h.w.lit("sfx_cha_wonderwoman_bracerblock");
    h.w.events.iter().filter(|e| matches!(e, Event::Sound { ev: x, .. } if *x == ev)).count()
}

/// The other fighter's batarang (Batman_Attack_N_Montage throws Item_BatarangV2_C), then Finn's shoulder bash, then
/// the batarang put just ahead of the middle of the shield's box (still flying toward Finn).
fn batarang(h: &mut Harness) -> (ActorId, ItemId) {
    let (bm, cls) = (h.fighter(1), h.w.lit("Item_BatarangV2_C"));
    play(h, bm, "Batman_Attack_N_Montage");
    let thrown = |h: &Harness| {
        let ok = |i: &mvs_sim::actors::Item| i.cls == cls && !i.dead && i.owner.is_some() && i.box_on() && i.holder < 0;
        h.w.actors.items.iter().find(|(_, i)| ok(i)).map(|(id, _)| id)
    };
    let mut it = None;
    for _ in 0..60 {
        h.step(&NONE);
        it = thrown(h);
        if it.is_some() {
            break;
        }
    }
    let it = it.expect("Batman_Attack_N_Montage throws its batarang");
    let id = bash(h);
    let (x, y) = (shield(h, id).x, shield(h, id).y);
    let i = h.w.actors.items.get_mut(it).expect("the batarang still flies");
    (i.x, i.prev_x, i.y, i.prev_y) = (x + 20.0, x + 20.0, y, y);
    (id, it)
}

fn item_live(h: &Harness, it: ItemId) -> bool {
    h.w.actors.items.get(it).is_some_and(|i| !i.dead)
}

/// An enemy Batman's batarang in the box: Blocked at its first move (the shield's sound, ProjectileBlocked) and gone
/// by the Delay(0.0)'s DestroySpawnedActor.
#[test]
fn the_shield_blocks_an_enemy_thrown_item() {
    let Some(mut h) = world("batman", [0, 1], 600.0) else { return };
    let (id, it) = batarang(&mut h);
    h.w.events.clear();
    h.step(&NONE);
    assert_eq!(blocks(&h), 1, "the block's sound at the first move");
    assert!(shield(&h, id).projectile_blocked, "ProjectileBlocked");
    h.step(&NONE);
    assert!(!item_live(&h, it), "the batarang destroyed by its Blocked");
}

/// The same batarang of a team mate: inside the box (listed), never Blocked.
#[test]
fn the_shield_lets_an_allys_thrown_item_through() {
    let Some(mut h) = world("batman", [0, 0], 600.0) else { return };
    let (id, it) = batarang(&mut h);
    let seq = h.w.actors.items.get(it).expect("the batarang").seq;
    h.w.events.clear();
    h.step(&NONE);
    assert!(shield(&h, id).inside_items.contains(&seq), "the overlap began");
    h.step(&NONE);
    assert_eq!(blocks(&h), 0, "no block");
    assert!(!shield(&h, id).projectile_blocked, "no ProjectileBlocked");
    assert!(item_live(&h, it), "the batarang flies on");
}

/// An enemy Shaggy's raged down special (ShaggyShockwaveActor_C, its stage spheres of the HitBox type, the last ones
/// reaching Finn's shield as it stands): Blocked and destroyed.
#[test]
fn the_shield_blocks_an_enemy_world_actor() {
    let Some(mut h) = world("shaggy", [0, 1], 1200.0) else { return };
    let shaggy = h.fighter(1);
    play(&mut h, shaggy, "Shaggy_Rage_D_Montage");
    let wave = |h: &Harness| {
        h.w.actors
            .actors
            .iter()
            .find(|(_, a)| matches!(a.state, WorldActorState::Shockwave(_)) && !a.dead)
            .map(|(i, _)| i)
    };
    let mut sw = None;
    for _ in 0..40 {
        h.step(&NONE);
        sw = wave(&h);
        if sw.is_some() {
            break;
        }
    }
    let sw = sw.expect("Shaggy_Rage_D_Montage spawns its shockwave");
    h.w.events.clear();
    let id = bash(&mut h);
    assert_eq!(blocks(&h), 1, "the block's sound as the shield stands in the wave's last spheres");
    assert!(shield(&h, id).projectile_blocked, "ProjectileBlocked");
    assert!(wave(&h) == Some(sw), "the shockwave stands until the Delay(0.0)");
    h.step(&NONE);
    assert!(wave(&h).is_none(), "the shockwave destroyed by its Blocked");
}
