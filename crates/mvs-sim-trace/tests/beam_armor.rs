//! VelmaHealBeam implements BPI_Projectiles without Comp_Actor_Destructible.IsProjectile.
//! DamageAndLaunch checks both for projectile armor (@6238-6494) and light projectile armor (@7067-7279).

use mvs_anim::montage::PROXY_NONE;
use mvs_sim::actors::ActorRef;
use mvs_sim::actors::world_actor::WorldActorState;
use mvs_sim::combat::hits::{apply_projectile_hit, dealer};
use mvs_sim::events::NotifyRef;
use mvs_sim::fighter::anim::montages::start_montage;
use mvs_sim::fighter::match_side::{Foreign, SpawnRequest};
use mvs_sim::fighter::moves::V2;
use mvs_sim::input::NO_INPUT;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::world::World;
use mvs_sim::world::spawning::spawn_world_actor;
use mvs_sim_trace::harness;

fn final_blast_against(character: &str, montage: &str, light: bool) {
    let player = |c: &str| MatchPlayer { character: Some(c.to_owned()), ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player("velma"), player(character)], ..MatchSetup::default() };
    let Some(mut h) = harness::fresh(&setup, 1) else { return };
    let (velma, target) = (h.fighter(0), h.fighter(1));
    for _ in 0..60 {
        h.step(&[NO_INPUT; 2]);
    }
    let m = h.w.lit(montage);
    start_montage(&mut h.w, target, m, &PROXY_NONE, None);
    assert!(
        (0..40).any(|_| {
            h.step(&[NO_INPUT; 2]);
            let inv = &h.w.fighter(target).invuln;
            inv.light_projectile_armor == Some(true) || inv.projectile_armor
        }),
        "{montage} must grant armor"
    );

    let w = &mut h.w;
    let inv = &w.fighter(target).invuln;
    assert_eq!((inv.light_projectile_armor == Some(true), inv.projectile_armor), (light, !light));
    let request = SpawnRequest {
        cls: w.lit("VelmaHealBeam_C"),
        n: NotifyRef { montage: w.lit("None"), index: 0 },
        attack_id: w.fighter(velma).decay.attack_count,
        foreign: Foreign::None,
        copy: None,
        charge: None,
        aim: None,
        props: None,
        instigator: None,
        origin: None,
    };
    let id = spawn_world_actor(w, velma, &request).expect("Velma's beam");
    let WorldActorState::Beam(beam) = &mut w.actors.actors.get_mut(id).unwrap().state else { unreachable!() };
    beam.attack_type = 0; // Spawn Final Blast @8582
    let packet = beam.final_hit.clone();
    let shot = dealer(w, ActorRef::Actor(id));
    let at = V2 { x: w.fighter(target).body.x, y: mvs_sim::fighter::actor_y(w, target) };
    let blast = |w: &mut World| apply_projectile_hit(w, &shot, target, &packet, &[], at, None, &[], 0.0);

    let before = w.fighter(target).stats.damage;
    let mut open = w.clone();
    open.fighter_mut(target).invuln.light_projectile_armor = Some(false);
    open.fighter_mut(target).invuln.projectile_armor = false;
    assert!(blast(&mut open));
    assert!(open.fighter(target).stats.damage > before);

    // Only the light armor path sets LocalHitFailed (@7268), so only it reports Hit false (@7956-8023).
    let hit = blast(w);
    assert_eq!(w.fighter(target).stats.damage, before);
    assert_eq!(hit, !light);
}

#[test]
fn tazs_eat_refuses_the_beam() {
    final_blast_against("taz", "C015_Eat_Ground_Montage2", true);
}

#[test]
fn iron_giants_spin_blocks_the_beam() {
    final_blast_against("irongiant", "C017_Spin_Fast_Montage", false);
}
