//! Buff_C016_DistanceShot @1895 gathers BP_FighterCharacter pawns, including Watermelon Steven.

use mvs_sim::World;
use mvs_sim::chars::steven::state::PendingSpawn;
use mvs_sim::chars::steven::{steven_of, steven_w};
use mvs_sim::combat::phases::{PendingHit, run_pending_hits};
use mvs_sim::events::Event;
use mvs_sim::fighter::FighterId;
use mvs_sim::input::NO_INPUT;
use mvs_sim::setup::{MatchPlayer, MatchSetup, TeamStyle};
use mvs_sim::world::spawning::comp_spawn_projectile;
use mvs_sim_trace::harness;

fn summon(w: &mut World, owner: FighterId, at: PendingSpawn) -> FighterId {
    steven_w(w, owner).watermelon.pending_spawn = Some(at);
    (w.fighter(owner).hooks.char.timer_tick.expect("Steven's timer"))(w, owner);
    steven_of(w, owner).unwrap().pawn.watermelon_steven.expect("Watermelon Steven")
}

#[test]
fn distance_shot_hits_nearby_watermelons_but_skips_the_allied_player() {
    let player = |character: &str, team| MatchPlayer {
        character: Some(character.into()),
        team: Some(team),
        ..MatchPlayer::default()
    };
    let mut lebron = player("lebron", 0);
    lebron.perks.push("Perk_C016_DistanceShot".into());
    let players = vec![lebron, player("steven", 0), player("steven", 1), player("shaggy", 1)];
    let setup = MatchSetup { players, team_style: TeamStyle::TwoVsTwo, ..MatchSetup::default() };
    for (offset, in_range) in [(200.0, true), (900.0, false)] {
        let Some(mut h) = harness::fresh(&setup, 5) else { return };
        for _ in 0..10 {
            h.step(&[NO_INPUT; 4]);
        }
        let w = &mut h.w;
        let [shooter, ally, foe, target] = [w.players[0], w.players[1], w.players[2], w.players[3]];
        let (x, y) = (600.0, w.fighter(target).body.y + 800.0);
        w.fighter_mut(shooter).body.x = x - 2000.0;
        let cls = w.lit("BasketBallProjectile_Shot_C");
        let dir = [Some(0.0), Some(-1.0), Some(0.0)];
        let pr = comp_spawn_projectile(w, shooter, cls, x, y, dir, 1500.0, 3000.0, None).expect("a shot ball");
        w.fighter_mut(target).body.x = x;
        w.fighter_mut(target).body.y = y;
        w.fighter_mut(ally).body.x = x - 200.0;
        w.fighter_mut(ally).body.y = y;
        let friendly = summon(w, ally, PendingSpawn { x: x - 200.0, y });
        let enemy = summon(w, foe, PendingSpawn { x: x + offset, y });

        // Only Shaggy takes the direct hit. The summons can only be hit by the perk's explosion.
        let hit = PendingHit::Projectile { pr, vic: target, mid_frame: false, destroy: false, bx: None };
        run_pending_hits(w, vec![hit]);
        let blast = w.lit("Buff_C016_DistanceShot_C");
        assert!(w.events.iter().any(|e| matches!(e, Event::ProjectileDeath { cls, .. } if *cls == blast)));
        assert_eq!(w.fighter(ally).stats.damage, 0.0, "the blast ignores players in GetAllies");
        assert_eq!(w.fighter(enemy).stats.damage > 0.0, in_range, "enemy Watermelon at offset {offset}");
        assert!(w.fighter(friendly).stats.damage > 0.0, "the buff deals as team -1");
    }
}
