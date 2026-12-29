//! Comp_Actor_Destructible.GetAllies is built from GetAllPlayers. A team bot is a player,
//! Watermelon Steven is a separate pawn on that team.

use mvs_sim::World;
use mvs_sim::chars::steven::state::PendingSpawn;
use mvs_sim::chars::steven::{steven_of, steven_w};
use mvs_sim::combat::buffs::{buff_signal, has_buff};
use mvs_sim::combat::phases::{PendingHit, run_pending_hits};
use mvs_sim::fighter::FighterId;
use mvs_sim::fighter::control::set_ability_cooldown;
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::registry::signals::{BuffSignal, BuffSignalArg};
use mvs_sim::setup::{INPUT_OPEN_TICKS, MatchPlayer, MatchSetup, Rules, TeamStyle};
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
fn aryas_neutral_dodge_grants_turn_attack_to_steven_but_skips_his_watermelon() {
    let players = ["marvin", "arya", "superman", "steven"]
        .into_iter()
        .zip([0, 1, 0, 1])
        .map(|(name, team)| MatchPlayer { character: Some(name.into()), team: Some(team), ..MatchPlayer::default() })
        .collect();
    let setup = MatchSetup {
        players,
        team_style: TeamStyle::TwoVsTwo,
        rules: Some(Rules { knockouts_to_win: 4.0, duration: 420.0, stocks: false }),
        flow: true,
        local_play: true,
        allow_hazards: true,
        ..MatchSetup::default()
    };
    let Some(mut h) = harness::fresh_on(&setup, 2_804_560, "m011") else { return };
    h.w.bot_trees = Some(std::sync::Arc::new(h.w.data.bot_trees.clone()));
    let (marvin, arya, steven) = (h.fighter(0), h.fighter(1), h.fighter(3));
    for _ in 1..INPUT_OPEN_TICKS {
        h.step(&[NO_INPUT; 4]);
    }
    for t in 0..=211 {
        let mut input = [NO_INPUT; 4];
        if t == 0 {
            input[3] = InputState { special: true, y: -1.0, ..NO_INPUT };
        }
        if (5..=94).contains(&t) || t == 204 {
            input[2].x = 1.0;
        }
        input[2].attack = t == 204;
        input[1].dodge = t == 209;
        h.step(&input);
    }
    let melon = steven_of(&h.w, steven).unwrap().pawn.watermelon_steven.expect("Watermelon spawned");
    let turn = h.w.lit("Buff_TurnEnemyAwayOnHit_C");
    assert_eq!([arya, steven, melon].map(|f| has_buff(&h.w, f, turn)), [true, true, false]);
    for _ in 212..=385 {
        h.step(&[NO_INPUT; 4]);
    }
    let target = h.w.fighter(marvin);
    assert_eq!(target.stats.damage, 5.0, "the Watermelon's punch still hits");
    assert_eq!(target.body.facing_dir, 1.0, "the punch leaves Marvin facing right");
}

#[test]
fn projectile_knockback_refund_skips_the_watermelon() {
    refund(true);
}

/// GetAttackDecayFromHitbox takes the fighter dealing the hit, even for a minion. Use the same move
/// and attack IDs on both Stevens. Leave out knockback to keep combo resistance out of the count.
#[test]
fn watermelon_and_steven_decay_their_own_hits() {
    use mvs_sim::combat::HitPacket;
    use mvs_sim::combat::hits::handler_hit;
    use mvs_sim::events::{Event, PopKind};
    use mvs_sim::fighter::moves::V2;

    let Some((mut w, melon)) = team() else { return };
    let (owner, enemy) = (w.players[1], w.players[3]);
    let punch = w.lit("Steven_Attack_Punch_Montage");
    let hit = |w: &mut World, dealer, target, id| {
        let p = HitPacket { damage: Some(1.0), attack_id: Some(id), ..HitPacket::default() };
        let b = &w.fighter(target).body;
        let at = V2 { x: b.x, y: b.y };
        handler_hit(w, dealer, target, &p, punch, at);
    };

    for id in 1..=4 {
        hit(&mut w, melon, enemy, id);
    }
    assert_eq!(w.fighter(melon).decay.attack_decay, [punch; 4]);
    assert!(w.fighter(owner).decay.attack_decay.is_empty());
    assert_eq!(w.fighter(enemy).attackers.last_decay_stacks, 4.0);
    hit(&mut w, owner, enemy, 1);
    assert_eq!(w.fighter(enemy).attackers.last_decay_stacks, 1.0);
    assert_eq!(w.fighter(owner).decay.attack_decay, [punch]);

    // A single swing through the Watermelon and its creator counts once for the opponent.
    hit(&mut w, enemy, melon, 1);
    assert_eq!(w.fighter(enemy).decay.attack_decay, [punch]);
    hit(&mut w, enemy, owner, 1);
    assert_eq!(w.fighter(enemy).decay.attack_decay, [punch]);
    assert_eq!(w.fighter(melon).decay.attack_decay, [punch; 4]);
    let warnings: Vec<_> = w
        .events
        .iter()
        .filter_map(|e| match e {
            Event::PopText { fighter, kind: PopKind::AttackDecay, .. } => Some(*fighter),
            _ => None,
        })
        .collect();
    assert_eq!(warnings, [w.fighter(melon).id]);
}

/// MulticastWatermelonStevenSetUp @4987 sets only the mesh to 0.85. Green Thumb then grows the actor.
#[test]
fn watermelon_punch_tracks_the_smaller_mesh_and_its_growth() {
    use mvs_sim::combat::boxes::sample_of;
    use mvs_sim::combat::buffs::set_actor_scale_outside_manager;
    use mvs_sim::fighter::anim::box_pose::scale_boxes;

    let Some((mut w, melon)) = team() else { return };
    let owner = w.players[1];
    let ch = w.fighter(melon).ch;
    let boxes = &w.char_data(melon).boxes;
    let sampler = &w.fixed.samplers[&ch];
    let hand = *sampler.tagged("LeftHand2D").first().expect("Steven's punch");
    let o = sampler.offsets[hand as usize] as usize;
    let mut baked = vec![0.0; boxes.stride as usize];
    assert!(sample_of(&w, ch, "Steven_Attack_Punch", 0.85, &mut baked));
    let mut regular = baked.clone();
    scale_boxes(&w, owner, &mut regular);
    assert_eq!(regular, baked);
    let mut small = baked.clone();
    scale_boxes(&w, melon, &mut small);
    let k = 0.85 / mvs_sim::math::narrow(boxes.mesh_scale);
    let z = mvs_sim::math::narrow(boxes.mesh_z);
    assert!(baked[o].abs() > 1.0);
    assert!((small[o] - baked[o] * k).abs() < 0.001);
    assert!((small[o + 1] - ((baked[o + 1] - z) * k + z)).abs() < 0.001);
    assert_eq!(mvs_sim::fighter::capsule_half(&w, melon), mvs_sim::fighter::capsule_half(&w, owner));
    for (sh, &offset) in boxes.shapes.iter().zip(&sampler.offsets) {
        if sh.abs_scale != Some(true) {
            continue;
        }
        let i = offset as usize;
        if sh.capsule {
            for j in i..i + 3 {
                assert!(((small[j + 3] - small[j]) - (baked[j + 3] - baked[j])).abs() < 0.001);
            }
            assert_eq!(small[i + 6], baked[i + 6]);
        } else {
            let end = if sh.is_box == Some(true) { i + 12 } else { i + 4 };
            assert_eq!(small[i + 3..end], baked[i + 3..end]);
        }
    }
    w.fighter_mut(melon).body.vx = 4000.0;
    let rate = mvs_sim::fighter::anim::machines::run_play_rate(&w, melon);
    set_actor_scale_outside_manager(&mut w, melon, 1.5);
    let grown_rate = mvs_sim::fighter::anim::machines::run_play_rate(&w, melon);
    assert!((rate - grown_rate * 1.5).abs() < 0.001);
    let mut grown = baked;
    scale_boxes(&w, melon, &mut grown);
    assert!((grown[o] - small[o] * 1.5).abs() < 0.001);
    assert!((grown[o + 1] - small[o + 1] * 1.5).abs() < 0.001);
    assert_eq!(grown[o + 3], small[o + 3]);
}
