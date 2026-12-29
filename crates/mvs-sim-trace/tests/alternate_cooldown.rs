//! Marvin's large bubble starts its alternate cooldown on destruction (C018BubbleProj @1133).

use mvs_sim::fighter::control::has_ability_resources;
use mvs_sim::input::NO_INPUT;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::world::spawning::{comp_spawn_projectile, destroy_projectile};
use mvs_sim_trace::harness;

#[test]
fn the_cooldown_perk_scales_the_bubble_timer_before_its_first_tick() {
    let marvin = |team, perks| MatchPlayer {
        character: Some("marvin".into()),
        team: Some(team),
        perks,
        ..MatchPlayer::default()
    };
    let players = vec![marvin(0, vec!["Perk_General_AbilityCooldownReduction_Small".into()]), marvin(1, vec![])];
    let Some(mut h) = harness::fresh(&MatchSetup { players, ..MatchSetup::default() }, 5) else { return };
    for _ in 0..10 {
        h.step(&[NO_INPUT; 2]);
    }
    let bubble = h.w.lit("C018BubbleProj_C");
    let fighters = [h.fighter(0), h.fighter(1)];
    for f in fighters {
        let body = &h.w.fighter(f).body;
        let (x, y) = (body.x, body.y + 700.0);
        let id = comp_spawn_projectile(&mut h.w, f, bubble, x, y, [Some(0.0); 3], 0.0, 0.0, None).expect("bubble");
        assert!(!has_ability_resources(&h.w, f, 0));
        destroy_projectile(&mut h.w, id, false);
    }

    // Comp_Pawn_AbilityManager @13301-13505 reads the freshly set rate. The pending tick counts once for both.
    assert_eq!(fighters.map(|f| h.w.fighter(f).abilities.abilities[0].active_cd), [9.0, 10.0]);
    for tick in 1..=601 {
        h.step(&[NO_INPUT; 2]);
        let ready = fighters.map(|f| has_ability_resources(&h.w, f, 0));
        assert_eq!(ready, [tick > 540, tick > 600], "tick {tick}");
    }
    assert_eq!(fighters.map(|f| h.w.fighter(f).abilities.abilities[0].active_cd), [-1.0; 2]);
}
