//! Wonder Woman's returning lasso can free a teammate from Steven's bubble.

use mvs_anim::montage::PROXY_NONE;
use mvs_sim::actors::ProjectileClass;
use mvs_sim::combat::buffs::{buff, buff_of, spawn_buff};
use mvs_sim::fighter::anim::montages::start_montage;
use mvs_sim::input::NO_INPUT;
use mvs_sim::setup::{MatchPlayer, MatchSetup, TeamStyle};
use mvs_sim_trace::harness;

#[test]
fn returning_lasso_pops_the_bubble_only_after_it_binds_hit_by_ally() {
    let player = |c: &str, team| MatchPlayer { character: Some(c.into()), team: Some(team), ..MatchPlayer::default() };
    let players = vec![player("wonderwoman", 0), player("steven", 1), player("shaggy", 0), player("shaggy", 1)];
    let mut setup = MatchSetup { players, team_style: TeamStyle::TwoVsTwo, ..MatchSetup::default() };
    // Aim higher for the bubble that has been floating longer.
    for (wait, aim, friendly_fire) in [(0, 0.0, false), (48, 1.0, false), (48, 1.0, true)] {
        setup.friendly_fire = friendly_fire;
        let mature = wait > 0;
        let Some(mut h) = harness::fresh(&setup, 1) else { return };
        for _ in 0..45 {
            h.step(&[NO_INPUT; 4]);
        }
        let (ww, steven, ally, other) = (h.fighter(0), h.fighter(1), h.fighter(2), h.fighter(3));
        let facing = h.w.fighter(ww).body.facing_dir;
        for (f, x) in [(ww, -500.0), (ally, 350.0), (steven, 1500.0), (other, -1500.0)] {
            h.w.fighter_mut(f).body.x = x * facing;
        }
        let bubble = h.w.lit("Buff_StevenBubbleEnemy_C");
        let pull = h.w.lit("Buff_MoveCompTo_WithStun_C");
        let armor = h.w.lit("Buff_ArmorPack_C");
        let cast = h.w.lit("WonderWoman_LassoThrowFast");
        let b = spawn_buff(&mut h.w, ally, bubble, 5.0, Some(1), Some(steven), true, None).expect("bubble");
        for _ in 0..wait {
            h.step(&[NO_INPUT; 4]);
        }
        // A refresh returns no new armor buff. Only the move buff's cast gates the notification.
        if friendly_fire {
            spawn_buff(&mut h.w, ally, armor, 2.25, Some(1), Some(ww), true, None).expect("existing armor");
        }
        start_montage(&mut h.w, ww, cast, &PROXY_NONE, None);
        let mut inputs = [NO_INPUT; 4];
        inputs[0].y = aim;
        let bound = (0..60)
            .find_map(|_| {
                let bound = buff(&h.w, b).expect("still bubbled before contact").ally_hit;
                h.step(&inputs);
                buff_of(&h.w, ally, pull).is_some().then_some(bound)
            })
            .expect("lasso pulled the ally");
        assert_eq!(bound, mature);
        assert!(buff_of(&h.w, ally, armor).is_some());
        assert_eq!(h.w.fighter(ally).stats.damage, 0.0);
        assert_eq!(buff_of(&h.w, ally, bubble).is_none(), mature, "bubble popped with HitByAlly bound={bound}");
        let id = h.w.fighter(ally).id;
        let (_, lasso) =
            h.w.actors
                .projectiles
                .iter()
                .find(|(_, p)| p.class == ProjectileClass::LassoProjectileFastV3)
                .expect("lasso still returning");
        assert!(lasso.hit_set.contains(&id), "the lasso tracks the teammate it pulled");
        let landed = h.w.fighter(ww).decay.landed_attack_ids.contains(&lasso.attack_id);
        assert_eq!(landed, friendly_fire, "only Friendly Fire registers the zero-damage hit as landed");
    }
}
