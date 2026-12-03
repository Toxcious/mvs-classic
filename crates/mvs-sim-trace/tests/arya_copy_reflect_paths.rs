//! Arya's copy of Tom and Jerry's neutral (Tom_and_Jerry_Attack_Tennis_Montage: a Hitframe of HitBoxTags Reflect and
//! FullBody, ReflectProjectiles, beside one of RightHand, Prop and RightShoulder at their Specific Scales Per Hit Box)
//! has the Disguise's clones of Pawn_TomAndJerry's FullBodyreflect and PropHit2, tagged Reflect (Buff_Disguise
//! SDM@11433-12604; Arya has no Use 2D Hitboxes, so GetHitBoxes looks the bare tag up), and they reflect a projectile
//! of a third fighter's beyond the other Hitframe's reach. No baseline match has Arya copy Tom and Jerry. On a fresh
//! World; without a store it checks nothing.

use mvs_anim::montage::PROXY_NONE;
use mvs_sim::actors::ProjectileId;
use mvs_sim::combat::boxes::WorldSphere;
use mvs_sim::combat::disguise::{clone_hit_spheres, disguise_as};
use mvs_sim::combat::packet::DataVec;
use mvs_sim::fighter::anim::montages::start_montage;
use mvs_sim::input::NO_INPUT;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::world::spawning::comp_spawn_projectile;
use mvs_sim_trace::harness;

fn player(c: &str, team: u8, bot: bool) -> MatchPlayer {
    MatchPlayer { character: Some(c.to_owned()), team: Some(team), bot, ..MatchPlayer::default() }
}

/// The tick of the copy at which its two Hitframes come on (both at 0.74573 s of the montage).
const SWING: usize = 17;

/// A sandwich of Shaggy's held still far above Arya, then held 480 ahead of her and 105 below her centre at the
/// swing: it is made hers at that swing, and no tag of the copy is reported missing. Without the Reflect clones (the
/// importer wrote none before Pawn_TomAndJerry's detectors were written for a copy: Tom and Jerry himself looks up
/// Reflect2D) the other Hitframe's spheres reach up to 440 ahead here, the sandwich stays Shaggy's and Reflect is
/// reported missing.
#[test]
fn the_copied_racket_reflects_a_projectile_with_its_reflect_clones() {
    let setup = MatchSetup {
        players: vec![player("arya", 0, false), player("tomandjerry", 1, true), player("shaggy", 2, true)],
        ..MatchSetup::default()
    };
    let Some(mut h) = harness::fresh(&setup, 1) else { return };
    let none = [NO_INPUT; 3];
    for _ in 0..10 {
        h.step(&none);
    }
    let (a, tj, s) = (h.fighter(0), h.fighter(1), h.fighter(2));
    disguise_as(&mut h.w, a, tj, false);
    h.step(&none);
    let m = h.w.lit("Arya_CopyCat_Ground_montage");
    start_montage(&mut h.w, a, m, &PROXY_NONE, None);
    let sandwich = h.w.lit("ShaggySandwichProjectile_C");
    let mut p: Option<ProjectileId> = None;
    let mut reflected = None;
    for t in 0..40 {
        let (x, y, fc) = {
            let b = &h.w.fighter(a).body;
            (b.x, b.y, b.facing_dir)
        };
        if t == SWING {
            // the copy's pose is the second mesh's from its start on
            let mut reflect: Vec<WorldSphere> = Vec::new();
            clone_hit_spheres(&h.w, a, "Reflect", false, &DataVec::default(), &|x| x, None, &mut reflect);
            assert_eq!(reflect.len(), 2, "the copy's Reflect clones (FullBodyreflect, PropHit2)");
        }
        let (px, py) = if t < SWING { (x + 1500.0 * fc, y + 2000.0) } else { (x + 480.0 * fc, y - 105.0) };
        match p.and_then(|id| h.w.actors.projectiles.get_mut(id)) {
            Some(pr) => {
                if pr.owner == Some(a) {
                    reflected = Some(t);
                    break;
                }
                // held there: put, not moved (no sweep from where it was)
                (pr.x, pr.y, pr.prev_x, pr.prev_y, pr.vx, pr.vy) = (px, py, px, py, 0.0, 0.0);
            }
            None => p = comp_spawn_projectile(&mut h.w, s, sandwich, px, py, [Some(0.0); 3], 0.0, 0.0, None),
        }
        h.step(&none);
    }
    assert_eq!(reflected, Some(SWING + 1), "the sandwich made Arya's at the swing");
    let warned = h.w.warned.borrow();
    assert!(!warned.iter().any(|m| m.contains("hit shape missing")), "{warned:?}");
}
