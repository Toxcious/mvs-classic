//! Combat paths no trace match runs: a buff actor's sourceless hit as PreviousAttacker (`combat::electric`), the
//! ShieldBreakHit at Steven's last shield charge (`chars::steven::shield`), Buff_Flatten (`combat::flatten`) and a
//! spawned actor's own hit pause (`combat::spawned_hits`). On fresh Worlds; without a store they check nothing.

use mvs_sim::actors::{ActorRef, ProjectileId};
use mvs_sim::combat::buffs::{buff_of, end_buff, spawn_buff};
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::world::spawning::comp_spawn_projectile;
use mvs_sim_trace::harness::{self, Harness};

const NONE: [InputState; 2] = [NO_INPUT, NO_INPUT];

fn pair(a: &str, b: &str) -> Option<Harness> {
    let player =
        |c: &str, team| MatchPlayer { character: Some(c.to_owned()), team: Some(team), ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player(a, 0), player(b, 1)], ..MatchSetup::default() };
    let mut h = harness::fresh(&setup, 1)?;
    for _ in 0..10 {
        h.step(&NONE);
    }
    Some(h)
}

#[test]
fn a_sourceless_electric_hit_makes_the_buff_actor_previous_attacker() {
    let Some(mut h) = pair("wonderwoman", "shaggy") else { return };
    let (ww, s) = (h.fighter(0), h.fighter(1));
    let cls = h.w.lit("Buff_Low_Damage_Electric_C");
    h.w.fighter_mut(s).attackers.previous_attacker = Some(ActorRef::Fighter(ww));
    let before = h.w.fighter(s).stats.damage;
    let b = spawn_buff(&mut h.w, s, cls, 5.0, Some(0), None, true, None).expect("the buff spawns");
    h.step(&NONE);
    assert!(h.w.fighter(s).stats.damage > before, "the Trigger's pulse hit the wearer");
    assert_eq!(h.w.fighter(s).attackers.previous_attacker, Some(ActorRef::Buff(b)), "the buff actor");
    assert!(h.w.fighter(s).attackers.hit_by_multiple_attackers, "another attacker than the last");
}

#[test]
fn stevens_last_shield_charge_launches_him() {
    let Some(mut h) = pair("steven", "shaggy") else { return };
    let st = h.fighter(0);
    mvs_sim::chars::steven::state::steven_w(&mut h.w, st).shield.charges = 1.0;
    let dmg = h.w.fighter(st).stats.damage;
    mvs_sim::chars::steven::shield::decrement_shield_from_hit(&mut h.w, st);
    let f = h.w.fighter(st);
    assert!(f.hit.hitpause > 0.0, "ShieldBreakHit's HitPauseTime");
    assert!(f.hit.launch.is_some() || f.hit.hitstun > 0.0, "launched by BaseKnockBack 500");
    assert_eq!(f.stats.damage, dmg, "Damage 0");
}

#[test]
fn flatten_sets_the_bounce_and_clears_the_angles() {
    let Some(mut h) = pair("velma", "shaggy") else { return };
    let (v, s) = (h.fighter(0), h.fighter(1));
    let cls = h.w.lit("Buff_Flatten_C");
    {
        let r = &mut h.w.fighter_mut(s).react;
        r.bounce_pitch = 30.0;
        r.knock_back_angle = 45.0;
    }
    let b = spawn_buff(&mut h.w, s, cls, 2.0, Some(0), Some(v), true, Some(v)).expect("the buff spawns");
    let f = h.w.fighter(s);
    assert_eq!(f.hit.anim_bounce, Some(3.0), "OnIsBouncing(3)");
    assert_eq!(f.react.bounce_pitch, 0.0);
    assert_eq!(f.react.knock_back_angle, 0.0);
    assert!(f.hit.hitpause >= 299.0, "a pause of 5 s: {}", f.hit.hitpause);
    end_buff(&mut h.w, s, b);
    h.step(&NONE);
    assert!(buff_of(&h.w, s, cls).is_none(), "ended");
    let f = h.w.fighter(s);
    assert!(f.hit.hitpause <= 1.0, "the pause of 0.01 s: {}", f.hit.hitpause);
}

fn shot_at_shaggy(h: &mut Harness, name: &str) -> ProjectileId {
    let (owner, victim) = (h.fighter(0), h.fighter(1));
    let cls = h.w.lit(name);
    let (x, y) = (h.w.fighter(victim).body.x, h.w.fighter(victim).body.y);
    let before = h.w.fighter(victim).stats.damage;
    let dir = [Some(0.0), Some(1.0), Some(0.0)];
    let id = comp_spawn_projectile(&mut h.w, owner, cls, x, y, dir, 1800.0, 1800.0, None).expect("shot spawns");
    assert!(h.w.fighter(victim).stats.damage > before, "{name} hit Shaggy");
    id
}

#[test]
fn a_spit_hits_both_enemies_and_dies_at_the_pause_end() {
    let player =
        |c: &str, team| MatchPlayer { character: Some(c.to_owned()), team: Some(team), ..MatchPlayer::default() };
    let players = vec![player("creature", 0), player("shaggy", 1), player("shaggy", 1)];
    let Some(mut h) = harness::fresh(&MatchSetup { players, ..Default::default() }, 1) else { return };
    let idle = [NO_INPUT; 3];
    for _ in 0..10 {
        h.step(&idle);
    }
    let victims = [h.fighter(1), h.fighter(2)];
    for f in victims {
        let body = &mut h.w.fighter_mut(f).body;
        body.x = 0.0;
        body.y = 500.0;
    }
    // ParentProjectilePhysics HitEnemyPlayer @243 calls DestroySpawnedActor(false). The spit can still
    // hit another fighter in the same pass, but HitEachActorOnlyOnce keeps each hit unique.
    let id = shot_at_shaggy(&mut h, "CreatureSpit_C");
    let damage = victims.map(|f| h.w.fighter(f).stats.damage);
    assert!(damage[1] > 0.0, "the second opponent also took the hit");
    let p = h.w.actors.projectiles.get(id).expect("spit");
    assert!(!p.dead && p.destroy_after_pause);
    let n = p.hit_pause.expect("paused");
    assert_eq!(n, mvs_sim::combat::hit::timer_count(0.1));
    let pos = (p.x, p.y);
    for left in (1..n).rev() {
        h.step(&idle);
        let p = h.w.actors.projectiles.get(id).expect("held");
        assert!(!p.dead && p.destroy_after_pause);
        assert_eq!(p.hit_pause, Some(left));
        assert_eq!((p.x, p.y), pos);
        assert_eq!(victims.map(|f| h.w.fighter(f).stats.damage), damage);
    }
    h.step(&idle);
    assert!(h.w.actors.projectiles.get(id).is_none_or(|p| p.dead), "destroyed at the pause's end");
}

#[test]
fn mortys_splitter_and_ricks_weak_shot_end_on_contact() {
    // The splitter calls K2_DestroyActor directly at @4888 even in a pause. The weak shot has no pause.
    for (fighter, name) in [("morty", "C019_SplitterProjectile_C"), ("rick", "C020_BlasterProjectileWeak_C")] {
        let Some(mut h) = pair(fighter, "shaggy") else { return };
        let id = shot_at_shaggy(&mut h, name);
        assert!(h.w.actors.projectiles.get(id).is_none_or(|p| p.dead), "{name} ended at contact");
    }
}
