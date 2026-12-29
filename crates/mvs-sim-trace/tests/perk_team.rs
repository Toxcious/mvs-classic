//! Comp_Actor_Destructible.GetAllies is built from GetAllPlayers. A team bot is a player,
//! Watermelon Steven is a separate pawn on that team.

use mvs_sim::World;
use mvs_sim::chars::steven::state::PendingSpawn;
use mvs_sim::chars::steven::{steven_of, steven_w};
use mvs_sim::combat::buffs::buff_signal;
use mvs_sim::combat::phases::{PendingHit, run_pending_hits};
use mvs_sim::fighter::FighterId;
use mvs_sim::fighter::control::set_ability_cooldown;
use mvs_sim::input::NO_INPUT;
use mvs_sim::registry::signals::{BuffSignal, BuffSignalArg};
use mvs_sim::setup::{MatchPlayer, MatchSetup, TeamStyle};
use mvs_sim::world::spawning::comp_spawn_projectile;
use mvs_sim_trace::harness;

fn team() -> Option<(World, FighterId)> {
    let player = |character: &str, team| MatchPlayer {
        character: Some(character.into()),
        team: Some(team),
        ..MatchPlayer::default()
    };
    let mut shaggy = player("shaggy", 0);
    let mut steven = player("steven", 0);
    steven.bot = true;
    let gray = "Perk_General_ProjectileGrayHealth";
    shaggy.perks = vec![
        gray.into(),
        "Perk_General_AbilityRefundOnDodge".into(),
        "Perk_General_AbilityRefundOnTakeProjectileKB".into(),
    ];
    steven.perks.push(gray.into());
    let players = vec![shaggy, steven, player("shaggy", 1), player("steven", 1)];
    let setup = MatchSetup { players, team_style: TeamStyle::TwoVsTwo, ..MatchSetup::default() };
    let mut h = harness::fresh(&setup, 5)?;
    for _ in 0..10 {
        h.step(&[NO_INPUT; 4]);
    }
    let mut w = h.w;
    let ally = w.players[1];
    let body = &w.fighter(ally).body;
    let at = PendingSpawn { x: body.x, y: body.y };
    steven_w(&mut w, ally).watermelon.pending_spawn = Some(at);
    (w.fighter(ally).hooks.char.timer_tick.expect("Steven's timer"))(&mut w, ally);
    let melon = steven_of(&w, ally).unwrap().pawn.watermelon_steven.expect("Steven summoned his Watermelon");
    assert!(w.fighter(melon).life.is_minion);
    Some((w, melon))
}

/// Start at the queued hit, with the sandwich's own damage packet and the perks copied at spawn.
fn sandwich_hit(w: &mut World, from: FighterId, vic: FighterId) {
    let cls = w.lit("ShaggySandwichProjectile_C");
    let y = w.fighter(from).body.y + 1000.0;
    let pr = comp_spawn_projectile(w, from, cls, 0.0, y, [Some(0.0); 3], 0.0, 0.0, None).expect("a sandwich");
    let hit = PendingHit::Projectile { pr, vic, mid_frame: false, destroy: true, bx: None };
    run_pending_hits(w, vec![hit]);
    assert!(w.fighter(vic).stats.damage > 0.0, "the sandwich hit");
}

#[test]
fn stacked_projectile_gray_health_goes_only_to_the_team_mate() {
    let Some((mut w, melon)) = team() else { return };
    let [owner, ally, foe] = [w.players[0], w.players[1], w.players[2]];
    sandwich_hit(&mut w, owner, foe);
    let gray = |f| w.fighter(f).stats.temp_health.iter().map(|p| p.amount).sum::<f32>();
    assert_eq!([gray(owner), gray(ally), gray(foe), gray(melon)], [0.0, 2.0, 0.0, 0.0]);
}

fn refund(projectile: bool) {
    let Some((mut w, melon)) = team() else { return };
    let [owner, ally, foe] = [w.players[0], w.players[1], w.players[2]];
    let cooldown = |w: &World, f| w.fighter(f).abilities.abilities[0].cd_frames;
    for f in [ally, melon] {
        set_ability_cooldown(&mut w, f, 0, 7.0);
    }
    let before = cooldown(&w, ally);
    assert_eq!(cooldown(&w, melon), before);
    if projectile {
        sandwich_hit(&mut w, foe, owner);
    } else {
        buff_signal(&mut w, owner, BuffSignal::EvadedAttack, BuffSignalArg::default());
    }
    assert!(cooldown(&w, ally) < before, "the team mate's barrier got the refund");
    assert_eq!(cooldown(&w, melon), before, "the Watermelon's cooldown stays put");
}

#[test]
fn dodge_refund_skips_the_watermelon() {
    refund(false);
}

#[test]
fn projectile_knockback_refund_skips_the_watermelon() {
    refund(true);
}
