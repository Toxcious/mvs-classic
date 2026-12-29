//! Iron Giant's Cannonball landing tests the line to the target before it records a hit
//! (Comp_Pawn_HitBoxHandler pfgDoDamage @3298-3778, @6852-7067).

use mvs_anim::montage::PROXY_NONE;
use mvs_sim::chars::tom_and_jerry::jerry::{jerry_mut, jerry_of, spawn_jerry};
use mvs_sim::combat::melee_actors::{melee_actor_test, melee_projectile_test};
use mvs_sim::combat::phases::overlaps;
use mvs_sim::fighter::anim::start_montage;
use mvs_sim::fighter::control::{DodgeEntry, DodgeState};
use mvs_sim::fighter::set_grounded;
use mvs_sim::input::NO_INPUT;
use mvs_sim::math::narrow;
use mvs_sim::registry::props::flag;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::world::spawning::comp_spawn_projectile;
use mvs_sim_trace::harness::{self, Harness};

fn landing(opponent: &str) -> Option<Harness> {
    let player = |c: &str| MatchPlayer { character: Some(c.to_owned()), ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player("irongiant"), player(opponent)], ..MatchSetup::default() };
    let mut h = harness::fresh(&setup, 1)?;
    let giant = h.fighter(0);
    for _ in 0..60 {
        h.step(&[NO_INPUT; 2]);
    }
    let name = "C017_CannonBall_Air_Montage";
    let montage = h.w.lit(name);
    let landing = h.w.data.chars["irongiant"].fighter.montages[name]
        .notifies
        .iter()
        .position(|n| n.cls == "AnimNotify_Hitframe_C" && flag(&n.p, "DoLOSCheck"))
        .expect("the landing Hitframe");
    start_montage(&mut h.w, giant, montage, &PROXY_NONE, None);
    assert!(
        (0..180).any(|_| {
            h.step(&[NO_INPUT; 2]);
            let hits = &h.w.fighter(giant).montages.active_hits;
            hits.len() == 1 && hits.values().any(|a| a.n.montage == montage && a.n.index as usize == landing)
        }),
        "the landing hit box opened"
    );
    Some(h)
}

#[test]
fn cannonball_cannot_hit_through_the_ledge() {
    let Some(mut h) = landing("shaggy") else { return };
    let (giant, target) = (h.fighter(0), h.fighter(1));
    // Shaggy is just outside the right wall. Slide the pair out together for a clear line,
    // keeping the same overlap between CannonBallGround and Shaggy's hurt boxes.
    let w = &mut h.w;
    let edge = narrow(w.stage.ground.right);
    w.fighter_mut(giant).body.x = edge - 180.0;
    set_grounded(w, target, false);
    w.fighter_mut(target).body.x = edge + 80.0;
    w.fighter_mut(target).body.y = narrow(w.stage.ground.top) - 245.0;
    let mut clear = w.clone();
    clear.fighter_mut(giant).body.x += 80.0;
    clear.fighter_mut(target).body.x += 80.0;
    overlaps(&mut clear, giant, false);
    assert_eq!(clear.fighter(target).stats.damage, 7.0, "the landing reaches Shaggy around the ledge");

    overlaps(w, giant, false);
    assert_eq!(w.fighter(target).stats.damage, 0.0, "the ledge blocks the landing");
    assert!(w.fighter(giant).montages.active_hits.values().all(|a| a.hit_set.is_empty()));
    assert!(w.fighter(giant).decay.landed_attack_ids.is_empty());

    // The overlap continues a dodge of the same attack. A new attack or the end of invulnerability
    // removes the old entry even though the ledge still prevents a hit or a fresh dodge.
    let id = w.fighter(giant).montages.active_hits.values().next().unwrap().attack_id;
    let vid = w.fighter(target).id;
    let tick = w.flow.tick;
    for (prior, invulnerable, keep) in [(id, true, true), (id + 1, true, false), (id, false, false)] {
        let mut d = DodgeState::default();
        let mut entry = DodgeEntry { id: Some(prior), at: tick - 1, ..DodgeEntry::default() };
        entry.seen.insert(prior, tick - 1);
        d.fighters.insert(vid, entry);
        w.fighter_mut(giant).evade.dodge = Some(d);
        w.fighter_mut(target).invuln.invuln_count = i32::from(invulnerable);
        overlaps(w, giant, false);
        let entry = w.fighter(giant).evade.dodge.as_ref().unwrap().fighters.get(&vid);
        assert_eq!(entry.map(|e| (e.id, e.at)), keep.then_some((Some(id), tick)));
        assert_eq!(entry.and_then(|e| e.seen.get(&id).copied()), keep.then_some(tick));
        assert!(!w.fighter(target).evade.dodged_successfully);
    }
}

#[test]
fn cannonball_cannot_launch_a_grenade_through_the_ledge() {
    let Some(mut h) = landing("morty") else { return };
    let (giant, morty) = (h.fighter(0), h.fighter(1));
    let w = &mut h.w;
    let edge = narrow(w.stage.ground.right);
    let top = narrow(w.stage.ground.top);
    let cls = w.lit("C019_CookGrenade_C");
    let id = comp_spawn_projectile(w, morty, cls, edge, top + 1500.0, [Some(0.0); 3], 0.0, 0.0, None)
        .expect("the grenade spawns");
    w.fighter_mut(giant).body.x = edge - 195.0;
    let grenade = w.actors.projectiles.get_mut(id).unwrap();
    (grenade.x, grenade.y, grenade.vx, grenade.vy) = (edge + 65.0, top - 180.0, 0.0, 0.0);

    // HitByEnemy launches the grenade even though this attack does not destroy projectiles.
    let mut clear = w.clone();
    clear.fighter_mut(giant).body.x += 80.0;
    clear.actors.projectiles.get_mut(id).unwrap().x += 80.0;
    melee_projectile_test(&mut clear, giant);
    assert!(clear.actors.projectiles.get(id).unwrap().vy > 0.0, "the landing launches the grenade");

    melee_projectile_test(w, giant);
    let grenade = w.actors.projectiles.get(id).unwrap();
    assert_eq!((grenade.vx, grenade.vy), (0.0, 0.0));
    assert!(w.fighter(giant).montages.active_hits.values().all(|a| a.hit_set.is_empty()));
}

#[test]
fn cannonball_cannot_hit_jerry_through_the_ledge() {
    let Some(mut h) = landing("tomandjerry") else { return };
    let (giant, tom) = (h.fighter(0), h.fighter(1));
    let w = &mut h.w;
    let edge = narrow(w.stage.ground.right);
    let top = narrow(w.stage.ground.top);
    let id = spawn_jerry(w, tom, edge, top + 1500.0, 0.0, 0.0, false, 0.0).expect("Jerry spawns");
    w.fighter_mut(giant).body.x = edge - 195.0;
    let jerry = jerry_mut(w, id).unwrap();
    (jerry.x, jerry.y, jerry.moving, jerry.hit_on) = (edge + 65.0, top - 180.0, false, false);
    let hp = jerry.hp;

    let mut clear = w.clone();
    melee_actor_test(w, giant);
    assert_eq!(jerry_of(w, id).unwrap().hp, hp, "the ledge protects Jerry");
    assert!(w.fighter(giant).montages.active_hits.values().all(|a| a.hit_set.is_empty()));

    // Start a separate overlap with a clear line to the same target.
    clear.fighter_mut(giant).body.x += 80.0;
    jerry_mut(&mut clear, id).unwrap().x += 80.0;
    melee_actor_test(&mut clear, giant);
    assert!(jerry_of(&clear, id).unwrap().hp < hp, "the landing reaches Jerry");
}
