//! Batman_Attack_N_Montage launches Item_BatarangV2 with Comp_Spawner's projectile speed modifiers.

use mvs_sim::InputState;
use mvs_sim::actors::ActorRef;
use mvs_sim::actors::item::ItemExt;
use mvs_sim::fighter::common::{actor_def, def_is_projectile};
use mvs_sim::input::NO_INPUT;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness;

#[test]
fn the_projectile_speed_perk_scales_the_batarangs_launch_and_limit() {
    let batman = |team, perks| MatchPlayer {
        character: Some("batman".into()),
        team: Some(team),
        perks,
        ..MatchPlayer::default()
    };
    let players = vec![batman(0, vec![]), batman(1, vec!["Perk_General_ProjectileSpeed_Small".into()])];
    let Some(mut h) = harness::fresh(&MatchSetup { players, ..MatchSetup::default() }, 1) else { return };
    for _ in 0..90 {
        h.step(&[NO_INPUT; 2]);
    }
    let cls = h.w.lit("Item_BatarangV2_C");
    assert!(actor_def(&h.w, ActorRef::Fighter(h.fighter(0)), cls).is_some_and(def_is_projectile));

    // Both Batmen tap neutral attack. Only the second owns the perk.
    h.step(&[InputState { attack: true, ..NO_INPUT }; 2]);
    for _ in 0..90 {
        if h.w.actors.items.iter().any(|(_, i)| i.cls == cls) {
            break;
        }
        h.step(&[NO_INPUT; 2]);
    }
    for (n, initial, limit) in [(0, 2100.0, 3000.0), (1, 2310.0, 3300.0)] {
        let owner = h.fighter(n);
        let (_, i) = h.w.actors.items.iter().find(|(_, i)| i.cls == cls && i.owner == Some(owner)).expect("a throw");
        let ItemExt::Batarang(b) = &i.ext else { panic!("a Batarang") };
        assert_eq!((b.initial_speed, i.vx.abs(), i.max_speed), (initial, initial, limit), "player {n}");
    }
}
