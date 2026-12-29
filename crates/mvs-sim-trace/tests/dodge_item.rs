//! WW_EvadeProjectileBlock meets an incoming Batarang at its root capsule.

use mvs_sim::actors::WorldActorClass;
use mvs_sim::actors::shield_actor::shield_of;
use mvs_sim::chars::wonder_woman::state::wonder_woman;
use mvs_sim::fighter::control::has_ability_resources;
use mvs_sim::input::NO_INPUT;
use mvs_sim::setup::{MatchPlayer, MatchSetup, TeamStyle};
use mvs_sim_trace::harness;

#[test]
fn the_dodge_shield_spends_its_cooldown_only_on_an_enemy_batarang() {
    for (team, through_ally) in [(1, false), (0, false), (1, true)] {
        let players = vec![
            MatchPlayer {
                character: Some("wonderwoman".into()),
                team: Some(0),
                perks: vec!["Perk_WonderWoman_ProjectileBlock".into()],
                ..MatchPlayer::default()
            },
            MatchPlayer { character: Some("batman".into()), team: Some(team), ..MatchPlayer::default() },
        ];
        let mut setup = MatchSetup { players, ..MatchSetup::default() };
        if through_ally {
            setup.team_style = TeamStyle::TwoVsTwo;
            setup.players.extend([0, 1].map(|t| MatchPlayer {
                character: Some("shaggy".into()),
                team: Some(t),
                ..MatchPlayer::default()
            }));
        }
        let mut inputs = vec![NO_INPUT; setup.players.len()];
        let Some(mut h) = harness::fresh(&setup, 1) else { return };
        let (ww, batman) = (h.fighter(0), h.fighter(1));
        for _ in 0..60 {
            if through_ally {
                // Run Batman's teammate into the path of the throw.
                inputs[3].x = if h.w.fighter(h.fighter(3)).body.x > 250.0 { -1.0 } else { 0.0 };
            }
            h.step(&inputs);
        }
        inputs.fill(NO_INPUT);
        for tick in 1..=52 {
            inputs[0].dodge = tick == 41;
            inputs[1].attack = tick <= 4;
            h.step(&inputs);
        }

        // At this distance the larger ThrowHitBox already reaches the shield. The root enters on its next move.
        let (id, actor) =
            h.w.actors
                .actors
                .iter()
                .find(|(_, a)| !a.dead && a.class == WorldActorClass::WWEvadeProjectileBlock)
                .expect("the neutral dodge raised the shield");
        let s = shield_of(actor).unwrap();
        let b = s.box_.unwrap();
        let (it, i) =
            h.w.actors
                .items
                .iter()
                .find(|(_, i)| !i.dead && i.box_on() && i.owner == Some(batman) && i.holder < 0 && i.vx < 0.0)
                .expect("the Batarang is incoming");
        let seq = i.seq;
        if through_ally {
            assert!(i.hit_set.contains(&h.w.fighter(h.fighter(3)).id));
            assert!(!i.thrown, "ItemActorParent @7609 clears IsThrown even on an ally");
        }
        assert_eq!(i.capsule_radius(), 72.0);
        assert!(i.x - s.x > b.hx + i.capsule_radius() && (i.y - s.y).abs() < b.hy);
        assert!(!s.inside_items.contains(&seq) && has_ability_resources(&h.w, ww, 2));

        h.step(&inputs);
        let s = h.w.actors.actors.get(id).and_then(shield_of).expect("the shield is still up");
        assert!(s.inside_items.contains(&seq), "the root entered the shield");
        let enemy = team == 1;
        assert_eq!(s.projectile_blocked, enemy);
        assert_eq!(wonder_woman(&h.w, ww).meter, if enemy { 0.2 } else { 0.0 });
        assert_eq!(has_ability_resources(&h.w, ww, 2), !enemy);
        h.step(&inputs);
        assert_eq!(h.w.actors.items.get(it).is_some_and(|i| !i.dead), !enemy);
    }
}
