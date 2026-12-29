//! Morty's splitter and mortar call the fighter's Comp_Spawner for both children.

use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::math::ue::size2d;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::world::spawning::comp_spawn_projectile;
use mvs_sim_trace::harness::{self, Harness};

fn pair(perk: bool) -> Option<Harness> {
    let perks = if perk { vec!["Perk_General_ProjectileSpeed_Small".into()] } else { vec![] };
    let players = vec![
        MatchPlayer { character: Some("morty".into()), team: Some(0), perks, ..MatchPlayer::default() },
        MatchPlayer { character: Some("morty".into()), team: Some(1), ..MatchPlayer::default() },
    ];
    let mut h = harness::fresh(&MatchSetup { players, ..MatchSetup::default() }, 1)?;
    for _ in 0..90 {
        h.step(&[NO_INPUT; 2]);
    }
    Some(h)
}

fn check_pair(h: &mut Harness, name: &str, speed: f32, cap: f32) {
    let cls = h.w.lit(name);
    for _ in 0..45 {
        h.step(&[NO_INPUT; 2]);
        let mut count = 0;
        for (_, p) in h.w.actors.projectiles.iter().filter(|(_, p)| p.cls == cls && !p.dead) {
            assert_eq!(p.owner, Some(h.fighter(0)));
            // The snakes have already moved under gravity. Check their launch speed.
            assert_eq!((p.init_speed, p.max_speed), (Some(speed), cap));
            count += 1;
        }
        if count > 0 {
            assert_eq!(count, 2);
            return;
        }
    }
    panic!("{name} did not spawn");
}

#[test]
fn mortys_splitter_applies_the_speed_perk_once_to_each_snake() {
    for (perk, parent_cap, speed) in [(false, 3500.0, 3000.0), (true, 3850.0, 3300.0)] {
        let Some(mut h) = pair(perk) else { return };
        let parent = h.w.lit("C019_SplitterProjectile_C");
        let id = (0..60)
            .find_map(|tick| {
                h.step(&[InputState { attack: tick == 0, ..NO_INPUT }, NO_INPUT]);
                h.w.actors.projectiles.iter().find(|(_, p)| !p.dead && p.cls == parent).map(|(id, _)| id)
            })
            .expect("ready neutral shot");
        // Leave the velocity and split timer intact while moving the shot clear of fighters and platforms.
        let y = h.w.fighter(h.fighter(0)).body.y + 800.0;
        let p = h.w.actors.projectiles.get_mut(id).unwrap();
        assert_eq!(p.max_speed, parent_cap);
        let x = if p.vx > 0.0 { -800.0 } else { 800.0 };
        (p.x, p.prev_x, p.y, p.prev_y) = (x, x, y, y);
        check_pair(&mut h, "C019_SplitterFollowup_C", speed, speed);
    }
}

#[test]
fn split_grenades_use_the_speed_perk_of_the_mortar_owner() {
    for (perk, speed, cap) in [(false, 1200.0, 3000.0), (true, 1320.0, 3300.0)] {
        let Some(mut h) = pair(perk) else { return };
        let (x, y) = (0..90)
            .find_map(|tick| {
                let input = if tick == 0 { InputState { special: true, x: 1.0, ..NO_INPUT } } else { NO_INPUT };
                h.step(&[input, NO_INPUT]);
                h.w.actors.mortars.iter().find(|(_, m)| m.boom_in == 1).map(|(_, m)| (m.boom_x, m.boom_y))
            })
            .expect("ground side special about to erupt");
        // The other Morty's grenade is in the column when the mortar erupts.
        let other = h.fighter(1);
        let cls = h.w.lit("C019_CookGrenade_C");
        comp_spawn_projectile(&mut h.w, other, cls, x, y + 250.0, [Some(0.0); 3], 0.0, 0.0, None).expect("grenade");
        check_pair(&mut h, "c019_CookGrenade_Split_C", size2d([speed * 0.5, speed]), cap);
    }
}
