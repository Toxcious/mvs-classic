//! A chain held across a trace load must release the buff on the caught actor's restored list.

use mvs_sim::actors::ActorRef;
use mvs_sim::actors::projectile::ProjectileExt;
use mvs_sim::chars::tom_and_jerry::jerry::spawn_jerry;
use mvs_sim::combat::elem::{ElemExt, buff_place};
use mvs_sim::combat::hits::hit_by;
use mvs_sim::input::NO_INPUT;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::world::spawning::{comp_spawn_projectile, destroy_projectile};
use mvs_sim_trace::{frame_of, harness, load_frame};

#[test]
fn the_restored_chain_releases_jerrys_stun() {
    let player = |c: &str, team| MatchPlayer { character: Some(c.into()), team: Some(team), ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player("blackadam", 0), player("tomandjerry", 1)], ..MatchSetup::default() };
    let Some(mut h) = harness::fresh(&setup, 1) else { return };
    for _ in 0..13 {
        h.step(&[NO_INPUT; 2]);
    }
    let (adam, tom) = (h.fighter(0), h.fighter(1));
    let jerry = spawn_jerry(&mut h.w, tom, 500.0, 1200.0, -500.0, 0.0, false, 0.0).expect("Jerry");
    // Simulate prior buffs that have ended. The record keeps list positions, not serials.
    h.w.actors.actors.get_mut(jerry).unwrap().elem.get_or_insert_default().next_serial = 51;
    let cls = h.w.lit("C021_ElectricChain_C");
    let dir = [Some(0.0), Some(1.0), Some(0.0)];
    let link = comp_spawn_projectile(&mut h.w, adam, cls, -300.0, 1200.0, dir, 6000.0, 6000.0, Some(17)).unwrap();
    hit_by(&mut h.w, link, false, -1.0, 0.0, 0.0, 1, Some(ActorRef::Actor(jerry)));
    let ProjectileExt::Chain(chain) = &h.w.actors.projectiles.get(link).unwrap().ext else { panic!("chain") };
    assert_eq!(chain.stun_a, Some(51));

    let record = frame_of(&h.w, &h.book, &[NO_INPUT; 2], &[]);
    assert!(!record.unmapped.iter().any(|m| m.contains("stun")), "{:?}", record.unmapped);
    let mut restored = harness::fresh(&setup, 1).unwrap();
    let loaded = load_frame(&mut restored.w, &restored.book, &record.frame);
    assert!(!loaded.misses.iter().any(|m| m.contains("stun")), "{:?}", loaded.misses);
    let w = &mut restored.w;
    let (link, chain) = w
        .actors
        .projectiles
        .iter()
        .find_map(|(id, p)| match &p.ext {
            ProjectileExt::Chain(c) => Some((id, c)),
            _ => None,
        })
        .expect("restored chain");
    let Some(ActorRef::Actor(jerry)) = chain.caught else { panic!("lost Jerry") };
    let serial = chain.stun_a.expect("restored stun");
    assert_ne!(serial, 51);
    let index = buff_place(w, ActorRef::Actor(jerry), serial).expect("stun on Jerry");
    let target = w.actors.actors.get(jerry).unwrap();
    assert!(matches!(target.elem.as_ref().unwrap().buffs[index as usize].ext, ElemExt::ChainVictim { .. }));
    assert_eq!(target.mobility, Some(1));
    let again = frame_of(w, &restored.book, &[NO_INPUT; 2], &[]);
    let diff = mvs_trace::diff_frames(&record.frame, &again.frame);
    assert!(!diff.iter().any(|d| d.path.contains("stunA")), "{diff:?}");

    destroy_projectile(w, link, false);
    assert_eq!(buff_place(w, ActorRef::Actor(jerry), serial), None);
    assert_eq!(w.actors.actors.get(jerry).unwrap().mobility, None);
}
