//! JakeAimer's right stick aim and JakeEatAlly_Aim's launch presses and automatic aim.

use mvs_anim::montage::PROXY_NONE;
use mvs_sim::actors::WorldActorState;
use mvs_sim::chars::jake::ally_spit::JakeEatAllyAim;
use mvs_sim::chars::steven::steven_of;
use mvs_sim::fighter::FighterId;
use mvs_sim::fighter::anim::montages::start_montage;
use mvs_sim::input::{AttackBtn, Btn, InputState, NO_INPUT, Order};
use mvs_sim::setup::{INPUT_OPEN_TICKS, MatchPlayer, MatchSetup, Rules, TeamStyle};
use mvs_sim::snapshot::SnapshotRing;
use mvs_sim::state::hash_of;
use mvs_sim_trace::harness::{self, Harness};

fn player(c: &str, bot: bool) -> MatchPlayer {
    MatchPlayer { character: Some(c.to_owned()), bot, ..MatchPlayer::default() }
}

fn pair() -> Option<(Harness, FighterId)> {
    let setup = MatchSetup { players: vec![player("jake", false), player("shaggy", true)], ..MatchSetup::default() };
    let mut h = harness::fresh(&setup, 1)?;
    for _ in 0..10 {
        h.step(&[NO_INPUT, NO_INPUT]);
    }
    let f = h.fighter(0);
    Some((h, f))
}

/// The arrow (UE Y, Z) of the live aimer.
fn arrow(h: &Harness) -> Option<(f32, f32)> {
    h.w.actors.actors.iter().find_map(|(_, a)| match &a.state {
        WorldActorState::JakeAimer(s) if !a.dead => Some((s.ay, s.az)),
        _ => None,
    })
}

/// The arrow after `ticks` ticks of the aim punch with the right stick `(rsx, rsy)` held.
fn aimed(rsx: Option<f32>, rsy: Option<f32>, ticks: usize) -> Option<(f32, f32)> {
    let (mut h, f) = pair()?;
    let m = h.w.lit("Jake_Air_Aim_Punch_F_Montage");
    start_montage(&mut h.w, f, m, &PROXY_NONE, None);
    let held = InputState { rsx, rsy, ..NO_INPUT };
    let mut last = None;
    for _ in 0..ticks {
        h.step(&[held, NO_INPUT]);
        last = arrow(&h).or(last);
    }
    Some(last.expect("the montage's spawner notify made the aimer"))
}

/// StickAttackY alone (rsx 0, rsy up or down) turns the arrow, and the two directions turn it apart; no stick and no
/// move axes hold it where it began.
#[test]
fn the_aimer_reads_the_right_sticks_y() {
    let Some(up) = aimed(Some(0.0), Some(1.0), 20) else { return };
    let down = aimed(Some(0.0), Some(-1.0), 20).expect("the store is there");
    let none = aimed(None, None, 20).expect("the store is there");
    assert_ne!(up, none, "the stick's Y moved the arrow");
    assert_ne!(down, none, "the stick's Y moved the arrow");
    assert_ne!(up, down, "up and down turn it apart: up {up:?}, down {down:?}");
}

/// A montage with tracks in only part of a cutting slot set (Jake_Air_Aim_Punch_F_Montage has no "2" slots):
/// the layer is held under it at full weight, so the locomotion's clock stops; a trace match moves for Finn, Tom and
/// Jerry, Velma, Morty and Black Adam but none runs Jake's.
#[test]
fn a_partial_slot_set_holds_the_layer() {
    let Some((mut h, f)) = pair() else { return };
    let m = h.w.lit("Jake_Air_Aim_Punch_F_Montage");
    assert!(!mvs_sim::fighter::anim::update::source_held(&h.w, f), "no montage, no hold");
    start_montage(&mut h.w, f, m, &PROXY_NONE, None);
    let mut held = false;
    for _ in 0..20 {
        h.step(&[NO_INPUT, NO_INPUT]);
        held |= mvs_sim::fighter::anim::update::source_held(&h.w, f);
    }
    assert!(held, "the aim punch holds the layer once its weight is full");
}

/// Jake and Finn against Steven and Batman. All timings below start on the first playable tick.
fn ally_match() -> Option<Harness> {
    let setup = MatchSetup {
        players: [("jake", 0), ("steven", 1), ("finn", 0), ("batman", 1)]
            .into_iter()
            .map(|(key, team)| MatchPlayer { team: Some(team), ..player(key, false) })
            .collect(),
        team_style: TeamStyle::TwoVsTwo,
        rules: Some(Rules { knockouts_to_win: 4.0, duration: 420.0, stocks: false }),
        flow: true,
        local_play: true,
        allow_hazards: true,
        ..MatchSetup::default()
    };
    let mut h = harness::fresh_on(&setup, 2_800_180, "m011")?;
    h.w.bot_trees = Some(std::sync::Arc::new(h.w.data.bot_trees.clone()));
    for _ in 1..INPUT_OPEN_TICKS {
        h.step(&[NO_INPUT; 4]);
    }
    Some(h)
}

fn ally_aim(h: &Harness) -> Option<&JakeEatAllyAim> {
    h.w.actors.actors.iter().find_map(|(_, a)| match &a.state {
        WorldActorState::JakeEatAllyAim(aim) if !a.dead => Some(aim),
        _ => None,
    })
}

fn ally_shot(h: &Harness) -> bool {
    h.w.actors.actors.iter().any(|(_, a)| !a.dead && matches!(a.state, WorldActorState::JakeSpitAllyHitBox(_)))
}

#[test]
fn a_second_attack_binding_launches_the_swallowed_ally() {
    let Some(mut h) = ally_match() else { return };
    let held = InputState { attack: true, ..NO_INPUT };
    let attack = InputState {
        order: Some(Order { btns: [Some(Btn::Attack), None, None, None, None], len: 1, ..Order::default() }),
        ..held
    };
    for t in 0..75 {
        let mut p = [NO_INPUT; 4];
        p[0].special = t == 32;
        p[2] = match t {
            0..20 => InputState { x: 1.0, ..NO_INPUT },
            52 => InputState { force_dir: Some(4), force_press: Some(AttackBtn::Attack), ..attack },
            // A second binding on the bind tick arrives before the delay ends. Keep the first held.
            66 => attack,
            67 => InputState { force_release: Some(AttackBtn::Attack), ..held },
            53..=65 | 68.. => held,
            _ => NO_INPUT,
        };
        h.step(&p);
    }
    assert!(ally_aim(&h).is_some_and(|a| a.bound));
    let mut ring = SnapshotRing::new(1, &h.w);
    ring.save(75, &h.w);
    h.step(&[NO_INPUT, NO_INPUT, InputState { jump: true, ..held }, NO_INPUT]);
    assert!(ally_aim(&h).is_none() && !ally_shot(&h), "jump escapes without firing");
    assert!(ring.load(75, &mut h.w));
    h.step(&[NO_INPUT, NO_INPUT, attack, NO_INPUT]);
    assert!(ally_aim(&h).is_none() && ally_shot(&h), "a new Attack fires while Neutral Attack stays held");
}

#[test]
fn neutral_ally_launch_targets_the_closer_enemy_watermelon() {
    let Some(mut h) = ally_match() else { return };
    for t in 0..209 {
        let mut p = [NO_INPUT; 4];
        if t < 38 {
            p[0].x = 1.0;
        }
        p[0].special = t == 175;
        if t == 0 {
            p[1] = InputState { y: -1.0, special: true, ..NO_INPUT };
        }
        if (66..=138).contains(&t) {
            p[1].x = -1.0;
        }
        if t < 59 {
            p[2].x = 1.0;
        }
        if t <= 84 {
            p[3].x = -1.0;
        }
        h.step(&p);
    }
    assert!(ally_aim(&h).is_some_and(|a| !a.bound));
    let mut ring = SnapshotRing::new(1, &h.w);
    ring.save(209, &h.w);
    // Replaying confirmed ticks also needs the summon's controller, outside the snapshot.
    let controllers = h.w.pawn_ctl.clone();
    let fire = |h: &mut Harness| {
        h.step(&[NO_INPUT; 4]);
        let a = ally_aim(h).expect("Finn swallowed");
        let melon = steven_of(&h.w, h.fighter(1)).and_then(|s| s.pawn.watermelon_steven).expect("Watermelon spawned");
        let x = a.x;
        let dx = h.w.fighter(melon).body.x - x;
        let dy = mvs_sim::fighter::actor_y(&h.w, melon) - a.y;
        assert!(dx > 0.0);
        for i in [1, 3] {
            let left = x - h.w.fighter(h.fighter(i)).body.x;
            assert!(left > 0.0 && left * left > dx * dx + dy * dy, "both opponents are farther away on the left");
        }
        assert!(a.bound && a.aim_y < 0.0, "aim right at Watermelon");
        for t in 210..=223 {
            h.step(&[NO_INPUT, NO_INPUT, InputState { attack: t == 214, ..NO_INPUT }, NO_INPUT]);
            if t == 214 {
                assert!(ally_shot(h));
            }
        }
        assert!(h.w.fighter(h.fighter(2)).body.x > x, "Finn flew right");
        hash_of(&h.w)
    };
    let straight = fire(&mut h);
    assert!(ring.load(209, &mut h.w));
    h.w.pawn_ctl = controllers;
    assert_eq!(fire(&mut h), straight);
}
