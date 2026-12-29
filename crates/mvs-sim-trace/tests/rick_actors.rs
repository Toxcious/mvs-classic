//! Rick's actor bindings and the golfer's sphere and box triggers against both grenade classes.

use mvs_sim::actors::projectile::ProjectileExt;
use mvs_sim::chars::rick::meeseeks::MeeseeksSummon;
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::setup::{INPUT_OPEN_TICKS, MatchPlayer, MatchSetup, Rules, TeamStyle};
use mvs_sim_trace::harness;

fn player(c: &str, bot: bool) -> MatchPlayer {
    MatchPlayer { character: Some(c.to_owned()), bot, ..MatchPlayer::default() }
}

#[test]
fn a_rick_match_binds_and_idles() {
    let setup = MatchSetup { players: vec![player("rick", false), player("shaggy", true)], ..MatchSetup::default() };
    let Some(mut h) = harness::fresh(&setup, 1) else { return };
    for n in [
        "Meeseeks_SpawnedActor_C",
        "MeeSeeks_AirFlap_C",
        "FartBomb_SpawnedActor_C",
        "PolymorphGrenade_C",
        "Buff_MeeseeksDamageWithHitstun_C",
    ] {
        let _ = h.w.lit(n);
    }
    for _ in 0..30 {
        h.step(&[NO_INPUT, NO_INPUT]);
    }
}

/// Rick summons the golfer. His opponent approaches for `walk` ticks, then throws a grenade two ticks later.
fn golf_duel(opponent: &str, walk: i32, throw: bool, until: i32) -> Option<harness::Harness> {
    let setup = MatchSetup {
        players: vec![
            MatchPlayer { team: Some(0), ..player("rick", false) },
            MatchPlayer { team: Some(1), ..player(opponent, false) },
        ],
        team_style: TeamStyle::OneVsOne,
        rules: Some(Rules { knockouts_to_win: 3.0, duration: 420.0, stocks: false }),
        flow: true,
        local_play: true,
        allow_hazards: true,
        ..MatchSetup::default()
    };
    let mut h = harness::fresh_on(&setup, 2_803_930, "m011")?;
    for _ in 1..INPUT_OPEN_TICKS {
        h.step(&[NO_INPUT; 2]);
    }
    for t in 0..=until {
        let grenade = throw && t == walk + 2;
        h.step(&[
            InputState { special: t == 0, y: if (12..=35).contains(&t) { -1.0 } else { 0.0 }, ..NO_INPUT },
            InputState {
                x: if t < walk { -1.0 } else { 0.0 },
                special: grenade,
                y: if grenade && opponent == "rick" { -1.0 } else { 0.0 },
                ..NO_INPUT
            },
        ]);
    }
    Some(h)
}

fn golfer(h: &harness::Harness) -> Option<&MeeseeksSummon> {
    h.w.actors.projectiles.iter().find_map(|(_, p)| match &p.ext {
        ProjectileExt::MeeseeksSummon(s) if s.golfing && !p.dead => Some(s),
        _ => None,
    })
}

#[test]
fn mortys_first_grenade_has_no_overlap_events_for_the_golfer() {
    // Both sensors at 35 ticks of approach, the sphere alone at 40. An early swing can hit Morty himself.
    for walk in [35, 40] {
        let Some(h) = golf_duel("morty", walk, true, 120) else { return };
        assert!(h.w.actors.projectiles.iter().any(|(_, p)| p.grenade && !p.dead && p.owner == Some(h.fighter(1))));
        let s = golfer(&h).expect("the golfer should still be waiting");
        assert!(s.frame_idx < 0 && s.over_a.is_empty() && s.box_a.is_empty());
        assert_eq!(h.w.fighter(h.fighter(1)).stats.damage, 0.0);
    }
}

#[test]
fn either_golf_sensor_can_start_the_swing_on_a_polymorph_grenade() {
    // At these spacings one component has begun overlapping and the other has yet to meet the grenade.
    for (walk, sphere) in [(24, false), (36, true)] {
        let Some(mut h) = golf_duel("rick", walk, true, 55) else { return };
        for _ in 56..=100 {
            h.step(&[NO_INPUT; 2]);
            if golfer(&h).is_some_and(|s| s.frame_on) {
                break;
            }
        }
        let s = golfer(&h).expect("active golfer");
        let (_, g) = h.w.actors.actors.iter().find(|(_, a)| a.cls == h.w.lit("PolymorphGrenade_C")).unwrap();
        assert_eq!(g.owner, h.fighter(1));
        assert_eq!(s.over_a.contains(&g.seq), sphere);
        assert_eq!(s.box_a.contains(&g.seq), !sphere);
        assert!(s.frame_on);
    }
}

#[test]
fn only_a_golfer_still_waiting_returns_the_later_laser() {
    for throw in [false, true] {
        let Some(mut h) = golf_duel("rick", 36, throw, 126) else { return };
        assert_eq!(golfer(&h).is_none(), throw);
        for t in 127..=180 {
            h.step(&[NO_INPUT, InputState { attack: t == 127, ..NO_INPUT }]);
        }
        let summoner = h.w.fighter(h.fighter(0)).stats.damage;
        let shooter = h.w.fighter(h.fighter(1)).stats.damage;
        assert_eq!((summoner, shooter), if throw { (3.8, 0.0) } else { (0.0, 0.8) });
    }
}
