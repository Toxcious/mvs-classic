//! LeBron's ball return, projectile perks, passes between teammates and wall interactions.

use mvs_sim::fighter::set_grounded;
use mvs_sim::input::NO_INPUT;
use mvs_sim_trace::harness;

// The wall tests use only the two pawns and their defaults.
const MATCH: &str = "lebron-shaggy";
const FRAME: usize = 1295;
const COMBAT: &str = "lebron-combat";

fn montage_of(h: &harness::Harness, f: mvs_sim::fighter::FighterId) -> String {
    h.w.fighter(f).montages.montage.as_ref().map_or_else(String::new, |m| h.w.names.str(m.montage.name).to_owned())
}

/// A regular team match at the first playable frame.
fn team_match(characters: [&str; 4], perks: [&[&str]; 4]) -> Option<harness::Harness> {
    use mvs_sim::setup::{INPUT_OPEN_TICKS, MatchPlayer, MatchSetup, Rules, TeamStyle};
    let players = characters
        .into_iter()
        .zip([0, 1, 0, 1])
        .zip(perks)
        .map(|((character, team), perks)| MatchPlayer {
            character: Some(character.into()),
            team: Some(team),
            perks: perks.iter().map(|&s| s.into()).collect(),
            ..Default::default()
        })
        .collect();
    let setup = MatchSetup {
        players,
        team_style: TeamStyle::TwoVsTwo,
        rules: Some(Rules { knockouts_to_win: 4.0, duration: 420.0, stocks: false }),
        flow: true,
        local_play: true,
        allow_hazards: true,
        ..Default::default()
    };
    let mut h = harness::fresh_on(&setup, 2_800_707, "m011")?;
    h.w.bot_trees = Some(std::sync::Arc::new(h.w.data.bot_trees.clone()));
    for _ in 1..INPUT_OPEN_TICKS {
        h.step(&[NO_INPUT; 4]);
    }
    Some(h)
}

const TEAM: [&str; 4] = ["shaggy", "tomandjerry", "lebron", "steven"];

/// Shaggy throws the pass back below LeBron's body. A jump one tick earlier clears even the barrier.
#[test]
fn box_out_blocks_a_return_pass_and_restores_the_ball() {
    use mvs_sim::actors::world_actor::WorldActorState;
    use mvs_sim::chars::lebron::state::has_ball_buff;
    use mvs_sim::events::Event;
    let Some(mut h) = team_match(TEAM, [&[]; 4]) else { return };
    let lebron = h.fighter(2);
    let ball = h.w.lit("BasketBallProjectile_AllyPass_C");
    let fence = h.w.lit("C016ProjectileBarrier_C");
    let start = h.w.clone();
    for (jump, catches, attack) in
        [(70, false, "C016_NoBall_Attack_Normal_Neutral_Montage"), (71, true, "C016_Attack_Normal_Neutral_Montage")]
    {
        h.w.clone_from(&start);
        let mut blocks = 0;
        for t in 0..=152 {
            let mut input = [NO_INPUT; 4];
            input[2].special = t == 10 || t == 77;
            input[2].jump = t == jump;
            input[2].attack = t == 152;
            if (65..69).contains(&t) {
                input[0].x = -1.0;
            }
            if t == 77 {
                input[0].attack = true;
                input[2].y = -1.0;
            }
            h.w.events.clear();
            h.step(&input);
            let w = &h.w;
            blocks +=
                w.events.iter().filter(|e| matches!(e, Event::ProjectileDeath { cls, .. } if *cls == fence)).count();
            if t == 78 || t == 79 && !catches {
                let barrier = w
                    .actors
                    .actors
                    .iter()
                    .find_map(|(_, a)| match &a.state {
                        WorldActorState::ProjectileBarrier(b) => Some(b),
                        _ => None,
                    })
                    .expect("active barrier");
                let (_, p) = w.actors.projectiles.iter().find(|(_, p)| p.cls == ball && !p.dead).expect("live return");
                assert!(!barrier.inside.contains(&p.seq));
                assert_eq!(barrier.blocked, 0);
                assert!(!has_ball_buff(w, lebron));
            }
            if t == 79 && catches {
                assert_eq!(blocks, 1);
                assert!(!w.actors.projectiles.iter().any(|(_, p)| p.cls == ball && !p.dead));
                assert!(has_ball_buff(w, lebron));
            }
        }
        assert_eq!(blocks, usize::from(catches));
        assert_eq!(montage_of(&h, lebron), attack);
    }
}

/// Sniper measures from LeBron even though Shaggy owns the return. Retaliation Ready protects Shaggy.
#[test]
fn return_pass_perks_read_the_projectile_instigator_at_impact() {
    use mvs_sim::actors::projectile::instigator;
    let perks: &[&str] = &["Perk_General_Sniper", "Perk_General_ProjectileGrayHealth"];
    for (stacked, hit, damage, amount) in [(false, 120, 3.5 * 1.07, 1.0), (true, 158, 3.5, 2.0)] {
        let ally = if stacked { perks } else { &[] };
        let Some(mut h) = team_match(TEAM, [ally, &[], perks, &[]]) else { return };
        let [shaggy, tom, lebron] = [h.fighter(0), h.fighter(1), h.fighter(2)];
        for t in 0..=hit {
            let mut input = [NO_INPUT; 4];
            input[2].special = t == 10;
            input[0].attack = t == 112;
            if stacked && (30..116).contains(&t) {
                input[2].x = 1.0;
            } else if !stacked && (28..67).contains(&t) {
                input[0].x = 1.0;
            }
            h.step(&input);
            if t == 112 {
                let w = &h.w;
                let (_, p) = w
                    .actors
                    .projectiles
                    .iter()
                    .find(|(_, p)| w.names.str(p.cls) == "BasketBallProjectile_AllyPass_C")
                    .expect("return pass");
                assert_eq!((p.owner, instigator(p)), (Some(shaggy), Some(lebron)));
            }
        }
        let w = &h.w;
        assert_eq!(w.fighter(tom).stats.damage, damage);
        assert_eq!(w.fighter(tom).attackers.most_recent_attacker, Some(lebron));
        assert!(w.fighter(lebron).stats.temp_health.is_empty());
        let [pack] = w.fighter(shaggy).stats.temp_health.as_slice() else { panic!("Shaggy gets one pack") };
        assert_eq!(w.names.str(pack.kind), "ProjectileAlly");
        assert_eq!((pack.amount, pack.time), (amount, 3.0));
        for _ in 0..200 {
            h.step(&[NO_INPUT; 4]);
        }
        assert!(h.w.fighter(shaggy).stats.temp_health.is_empty());
    }
}

/// Start inside the forward attack's window with a hit and no stored press, then step without input.
fn run(lift: bool, n: usize) -> Option<Vec<String>> {
    let mut h = harness::at_baseline_where(COMBAT, 0, |w| {
        let lebron = w.fighter(w.players[0]);
        lebron.body.on_floor
            && lebron.hit.hitpause == 0.0
            && lebron.montages.montage.as_ref().is_some_and(|m| {
                w.names.str(m.montage.name) == "C016_NoBall_Attack_Normal_Forward_Montage"
                    && (0.21..0.23).contains(&m.pos)
            })
    })?;
    let f = h.fighter(0);
    assert_eq!(montage_of(&h, f), "C016_NoBall_Attack_Normal_Forward_Montage");
    let d = &mut h.w.fighter_mut(f).decay;
    d.landed_attack_ids.insert(d.attack_count);
    h.w.fighter_mut(f).branching.queued = None;
    if lift {
        // off the floor, above it: Falling from the next CMC on, so the montage's OffGroundStopAnim stops it
        h.w.fighter_mut(f).body.y += 300.0;
        set_grounded(&mut h.w, f, false);
    }
    let mut seen = Vec::new();
    for _ in 0..n {
        h.step(&[NO_INPUT, NO_INPUT]);
        seen.push(montage_of(&h, f));
    }
    Some(seen)
}

#[test]
fn the_window_end_starts_the_ball_return() {
    let Some(seen) = run(false, 14) else { return };
    assert!(seen.iter().any(|m| m == "C016_NoBall_BallReturn_Montage"), "the ball return starts: {seen:?}");
}

#[test]
fn a_stop_off_the_ground_in_the_window_starts_the_ball_return() {
    let Some(seen) = run(true, 6) else { return };
    assert!(seen.iter().any(|m| m == "C016_NoBall_BallReturn_Montage"), "the ball return starts: {seen:?}");
}

// ---- Buff_C016_DistanceShot's explosion (no trace match has a ball's hit with the perk at its distance)

/// lebron-combat frame 220: LeBron's shot ball in flight, carrying Buff_C016_DistanceShot.
const SHOT_FRAME: usize = 220;

/// The World at SHOT_FRAME with Shaggy (fighter 1) at the ball and LeBron 3000 away, then the ball's
/// 'HitEnemyPlayerFirst' with Shaggy; `invulnerable` makes Shaggy invulnerable first.
fn explode(invulnerable: bool) -> Option<(harness::Harness, mvs_sim::Real, i32)> {
    use mvs_sim::actors::ActorRef;
    use mvs_sim::registry::signals::{ActorBuffArg, ActorBuffSignal};
    let mut h = harness::at_baseline(COMBAT, SHOT_FRAME)?;
    let (lebron, vic) = (h.fighter(0), h.fighter(1));
    let (ball, bx, by) = {
        let (id, p) = h.w.actors.projectiles.iter().next().expect("the shot ball");
        (id, p.x, p.y)
    };
    let cls = h.w.names.str(h.w.actors.projectiles.get(ball).unwrap().cls).to_owned();
    assert_eq!(cls, "BasketBallProjectile_Shot_C");
    h.w.fighter_mut(vic).body.x = bx;
    h.w.fighter_mut(vic).body.y = by;
    h.w.fighter_mut(lebron).body.x = bx + 3000.0;
    if invulnerable {
        h.w.fighter_mut(vic).invuln.invuln_count = 1;
    }
    let before = (h.w.fighter(vic).stats.damage, h.w.fighter(vic).stats.attacks_dodged);
    h.w.events.clear();
    h.w.fighter_mut(vic).events.clear();
    let arg = ActorBuffArg { by: vic, kx: 0.0, ky: 0.0 };
    mvs_sim::combat::elem::actor_buff_signal(
        &mut h.w,
        ActorRef::Projectile(ball),
        ActorBuffSignal::HitEnemyPlayerFirst,
        Some(&arg),
    );
    assert!(h.w.actors.projectiles.get(ball).is_none_or(|p| p.dead), "the explosion destroys the ball");
    Some((h, before.0, before.1))
}

#[test]
fn the_distance_shot_explosion_hits_the_victim() {
    let Some((h, damage, _)) = explode(false) else { return };
    let vic = h.fighter(1);
    let id = h.w.fighter(vic).id;
    let hit = h.w.events.iter().any(|e| matches!(e, mvs_sim::events::Event::Hit { victim, .. } if *victim == id));
    assert!(hit, "a hit event on the victim");
    assert!(h.w.fighter(vic).stats.damage > damage, "the victim takes damage");
    assert!(h.w.fighter(vic).hit.hitstun > 0.0 || h.w.fighter(vic).hit.hitpause > 0.0, "the victim is launched");
}

#[test]
fn the_distance_shot_explosion_over_an_invulnerable_victim_is_a_dodge() {
    let Some((h, damage, dodged)) = explode(true) else { return };
    let vic = h.fighter(1);
    let id = h.w.fighter(vic).id;
    assert!(!h.w.events.iter().any(|e| matches!(e, mvs_sim::events::Event::Hit { .. })), "no hit");
    assert_eq!(h.w.fighter(vic).stats.damage, damage);
    assert_eq!(h.w.fighter(vic).stats.attacks_dodged, dodged + 1, "the dodge counts");
    assert!(h.w.fighter(vic).evade.dodged_successfully);
    let fx =
        h.w.fighter(vic)
            .events
            .iter()
            .any(|e| matches!(e, mvs_sim::events::Event::EvadeFx { fighter } if *fighter == id));
    assert!(fx, "the dodge burst");
}

// ---- CanStickToWall (Pawn_c016's default): the wall slide's cap, BaseFighter @132073-132367

#[test]
fn a_pawn_that_sticks_hangs_on_the_wall_until_the_penalty_passes_1() {
    use mvs_sim::fighter::moves::{can_stick_to_wall, set_wall_slide_velocity};
    let Some(mut h) = harness::at_baseline(MATCH, FRAME) else { return };
    let (lebron, shaggy) = (h.fighter(0), h.fighter(1));
    assert!(can_stick_to_wall(&h.w, lebron), "Pawn_c016 sets CanStickToWall");
    assert!(!can_stick_to_wall(&h.w, shaggy), "BaseFighter's default is false");
    for (f, up, mult, cap) in [
        (lebron, 0.0, 1.0, 230.0 * 0.0001),
        (lebron, 1.0, 1.0, 230.0 * 0.0001),
        (lebron, 0.0, 2.0, 460.0),
        (shaggy, 0.0, 1.0, 230.0),
        (shaggy, 1.0, 1.0, 57.5),
    ] {
        let fi = h.w.fighter_mut(f);
        fi.wall.wall_capped = true; // the multiplier as set, not lerped from the timers
        fi.wall.wall_mult = mult;
        fi.controls.inp.y = up;
        set_wall_slide_velocity(&mut h.w, f);
        assert_eq!(h.w.fighter(f).hit.terminal_v, cap, "fighter {f:?} MoveY {up} multiplier {mult}");
    }
}

/// The type names and move FX kinds of the events a pawn tick's wall slide velocity posts for `f` with MoveY `up`.
fn wall_fx_of(h: &mut harness::Harness, f: mvs_sim::fighter::FighterId, up: f32) -> Vec<String> {
    use mvs_sim::events::Event;
    h.w.fighter_mut(f).events.clear();
    h.w.fighter_mut(f).controls.inp.y = up;
    mvs_sim::fighter::moves::set_wall_slide_velocity(&mut h.w, f);
    h.w.fighter(f)
        .events
        .iter()
        .map(|e| match e {
            Event::MoveFx { kind, .. } => format!("moveFx {kind:?}"),
            e => e.type_name().to_owned(),
        })
        .collect()
}

// ---- SFX_Wall_Disable / SFX_Wall_Enter each pawn tick on the wall, BaseFighter @132392-132521

#[test]
fn a_pawn_that_sticks_holding_up_turns_its_wall_effects_off_and_back_on() {
    let Some(mut h) = harness::at_baseline(MATCH, FRAME) else { return };
    let (lebron, shaggy) = (h.fighter(0), h.fighter(1));
    for f in [lebron, shaggy] {
        let fi = h.w.fighter_mut(f);
        fi.wall.wall_sliding = true;
        fi.wall.wall_capped = true; // no timer lerp
        fi.wall.wall_mult = 1.0;
    }
    let off = wall_fx_of(&mut h, lebron, 1.0);
    assert!(off.contains(&"moveFx WallDisable".to_owned()) && off.contains(&"soundStop".to_owned()), "{off:?}");
    assert!(h.w.fighter(lebron).wall.wall_fx_off);
    assert_eq!(wall_fx_of(&mut h, lebron, 1.0), Vec::<String>::new(), "the next Disable finds nothing");
    let on = wall_fx_of(&mut h, lebron, 0.0);
    assert!(on.contains(&"moveFx WallOn".to_owned()) && on.contains(&"soundStart".to_owned()), "{on:?}");
    assert!(!h.w.fighter(lebron).wall.wall_fx_off);
    assert_eq!(wall_fx_of(&mut h, lebron, 0.0), Vec::<String>::new(), "Enter returns while WallSlideFX is valid");
    // a pawn that does not stick runs SFX_Wall_Enter whatever the stick
    assert_eq!(wall_fx_of(&mut h, shaggy, 1.0), Vec::<String>::new());
    // off the wall SFX_Wall_Exit leaves the effects for the next slide's Enter
    wall_fx_of(&mut h, lebron, 1.0);
    mvs_sim::fighter::moves::wall_slide_off(&mut h.w, lebron);
    assert!(!h.w.fighter(lebron).wall.wall_fx_off);
}

#[test]
fn the_catch_burst_hits_an_enemy_watermelon_in_range() {
    use mvs_sim::chars::{lebron::state::has_ball_buff, steven::steven_of};
    use mvs_sim::combat::buffs::has_buff;

    // Shaggy catches at t261 just after the summon, or Steven catches beside his own summon.
    for (friendly, walk, throw, expected) in
        [(false, 50, true, 4.0), (false, 0, true, 0.0), (false, 50, false, 0.0), (true, 0, true, 0.0)]
    {
        let mut keys = ["shaggy", "steven", "lebron", "tomandjerry"];
        if friendly {
            keys.swap(0, 1);
        }
        let Some(mut h) = team_match(keys, [&[]; 4]) else { return };
        let slot = usize::from(!friendly);
        let (receiver, steven, lebron) = (h.fighter(0), h.fighter(slot), h.fighter(2));
        let pass = h.w.lit("Buff_BasketballPass_C");
        for t in 0..=270 {
            let mut input = [NO_INPUT; 4];
            if t < walk {
                input[slot].x = -1.0;
            }
            if t == 56 {
                input[slot].special = true;
                input[slot].y = -1.0;
            }
            input[2].special = throw && t == 244;
            h.step(&input);
            if has_buff(&h.w, receiver, pass) {
                if !friendly {
                    assert_eq!(t, 261);
                }
                break;
            }
        }
        let w = &h.w;
        let melon = steven_of(w, steven).unwrap().pawn.watermelon_steven.expect("Steven summoned Watermelon");
        let dx = w.fighter(melon).body.x - w.fighter(receiver).body.x;
        assert_eq!(dx.abs() < 300.0, friendly || walk == 50);
        assert_eq!(has_buff(w, receiver, pass), throw);
        assert_eq!(has_ball_buff(w, lebron), !throw);
        assert!(!has_buff(w, melon, pass));
        assert_eq!([steven, melon].map(|f| w.fighter(f).stats.damage), [expected; 2]);
    }
}
