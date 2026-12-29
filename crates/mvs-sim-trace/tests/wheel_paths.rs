//! The port's own Chaos Wheel rule (`mvs_sim::world::wheel`) where the trace match `wheel-combat` cannot show it:
//! each pool mutator on then off leaves a fighter as it found it, the reworks (Air Show, Freeze Touch, Shields Up), two at once late in a match, a Giant grown against a wall and under a ceiling,
//! the clock's start with and without a flow, a stage with no item area, and the rule on four fighters (2v2 and
//! Free For All).

use mvs_sim::fighter::FighterId;
use mvs_sim::registry::signals::{BuffSignal, BuffSignalArg};
use mvs_sim::setup::{MatchPlayer, MatchSetup, Rules, TeamStyle, Wheel};
use mvs_sim::world::stage::{RuntimeSolidSpec, add_runtime_solid};
use mvs_sim::world::wheel::{change_to, status};
use mvs_sim::{Event, InputState, Real, World};
use mvs_sim_trace::harness::{self, Harness};

/// `mvs_mutators::ALL`, the pool the app passes.
const POOL: [&str; 13] = [
    "Mutator_Giant",
    "Mutator_Miniature",
    "Mutator_BigHeadAbilityBoost",
    "Mutator_LowGravity",
    "Mutator_Boost_UnlimitedJumps",
    "Mutator_Boost_CooldownReductionLarge",
    "Mutator_Boost_AttacksBreakArmor",
    "Mutator_Boost_WeakenOnHit",
    "Mutator_Boost_ChargeFreeze",
    "Mutator_Boost_IceGauntlets",
    "Mutator_Boost_AdditionalAirSpecial",
    "Mutator_GreyHealth",
    "Mutator_RandomItemSpawns",
];

fn player(ch: &str) -> MatchPlayer {
    MatchPlayer { bot: false, character: Some(ch.to_owned()), ..MatchPlayer::default() }
}

fn setup(pool: &[&str], seconds: Real, flow: bool) -> MatchSetup {
    MatchSetup {
        team_style: TeamStyle::OneVsOne,
        players: vec![player("superman"), player("shaggy")],
        rules: Some(Rules { knockouts_to_win: 99.0, duration: 420.0, stocks: false }),
        flow,
        wheel: Some(Wheel { seconds, warn: 1.0, ..Wheel::of(pool.iter().map(|&s| s.to_owned()).collect()) }),
        ..MatchSetup::default()
    }
}

/// A World of the whole pool whose clock never changes by itself, its fighters landed.
fn landed() -> Option<Harness> {
    let mut h = harness::fresh(&setup(&POOL, 10_000.0, false), 11)?;
    for _ in 0..120 {
        h.step_recorded();
    }
    Some(h)
}

fn idle(h: &mut Harness, n: usize) {
    for _ in 0..n {
        h.step_recorded();
    }
}

/// What a mutator may change on a fighter, as text: size and capsule, head size, gravity, the move folds (jump
/// count and heights, falling acceleration, air control), cooldown and ability mods, air special max, its live buff
/// list (the armor-break flag, the on-hit hooks and the gauntlet are buffs).
fn snapshot(w: &World, f: FighterId) -> String {
    format!("{} cooldowns {:?}", but_cooldowns(w, f), w.fighter(f).abilities)
}

/// `snapshot` without the abilities.
fn but_cooldowns(w: &World, f: FighterId) -> String {
    let fr = w.fighter(f);
    let buffs: Vec<&str> = fr.buffs.buffs.iter().filter(|b| b.frames > 0.0).map(|b| w.names.str(b.cls)).collect();
    format!(
        "size {:?} scaled {:?} head {:?} gravity {:?}/{:?} folds {:?} speed {:?} jumps {:?} air special {:?} \
         buffs {buffs:?}",
        fr.body.size_scale,
        fr.scaled,
        fr.pose.head_scale.unwrap_or(1.0),
        fr.moves.gravity_override,
        fr.moves.gravity_scale,
        fr.moves.folds,
        fr.buffs.speed_mod,
        mvs_sim::fighter::moves::max_jumps(w, f),
        fr.air.air_special_max_set,
    )
}

/// `snapshot` with each cooldown's length to a thousandth of a second: a cooldown multiplier's end multiplies the
/// length by new / old (ApplyAbilityBuffs), and 14 x 0.6 x (1 / 0.6) is 14.000001 in float32, as at the end of any
/// buff with a multiplier in the build.
fn near(w: &World, f: FighterId) -> String {
    let a = &w.fighter(f).abilities;
    let slots: Vec<String> = a
        .abilities
        .iter()
        .map(|s| {
            format!(
                "{} {} {} {} {} {:.3} {:.3} {}",
                s.cooldown, s.cd_frames, s.ammo, s.ammo_cooldown, s.ammo_frames, s.default_cd, s.active_cd, s.ammo_max
            )
        })
        .collect();
    format!("{} cooldowns {slots:?} x{}", but_cooldowns(w, f), a.cooldown_multiplier)
}

#[test]
fn each_pool_mutator_on_then_off_leaves_a_fighter_as_it_found_it() {
    let mut bad = Vec::new();
    for (i, key) in POOL.iter().enumerate() {
        let Some(mut h) = landed() else { return };
        let fs = [h.fighter(0), h.fighter(1)];
        let before: Vec<String> = fs.iter().map(|&f| snapshot(&h.w, f)).collect();
        change_to(&mut h.w, Some(i));
        idle(&mut h, 20);
        let on: Vec<String> = fs.iter().map(|&f| snapshot(&h.w, f)).collect();
        if on == before && *key != "Mutator_RandomItemSpawns" {
            bad.push(format!("{key}: nothing changed while on"));
        }
        change_to(&mut h.w, None);
        idle(&mut h, 20);
        for (n, &f) in fs.iter().enumerate() {
            let after = snapshot(&h.w, f);
            if after != before[n] {
                bad.push(format!("{key} fighter {n}:\n  before {}\n  after  {after}", before[n]));
            }
        }
        if *key == "Mutator_RandomItemSpawns" {
            let ar = h.w.item_area.as_ref().expect("the wheel's items give the match an item area");
            assert!(ar.timer_at < 0 && ar.pending_at < 0, "the spawner stops with its window");
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn air_show_comes_back_after_a_respawn_inside_its_window() {
    let Some(mut h) = landed() else { return };
    let f = h.fighter(0);
    let air = POOL.iter().position(|&k| k == "Mutator_Boost_AdditionalAirSpecial").expect("in the pool");
    let before = h.w.fighter(f).air.air_special_max_set;
    change_to(&mut h.w, Some(air));
    assert_eq!(mvs_sim::fighter::control::air_special_max(&h.w, f), 99.0);
    // a ring-out and the respawn inside the window: the new life's mutator sets it again
    mvs_sim::combat::buffs::defeat_buffs(&mut h.w, f);
    mvs_sim::world::flow::respawn(&mut h.w, f);
    assert_eq!(mvs_sim::fighter::control::air_special_max(&h.w, f), 99.0);
    change_to(&mut h.w, None);
    assert_eq!(h.w.fighter(f).air.air_special_max_set, before);
}

#[test]
fn freeze_touch_ices_every_third_hit() {
    let Some(mut h) = landed() else { return };
    let (sup, sh) = (h.fighter(0), h.fighter(1));
    let ice = POOL.iter().position(|&k| k == "Mutator_Boost_IceGauntlets").expect("in the pool");
    let cls = h.w.lit("Buff_Ice_C");
    change_to(&mut h.w, Some(ice));
    let iced = |w: &World, f: FighterId| w.fighter(f).buffs.buffs.iter().any(|b| b.cls == cls && b.frames > 0.0);
    let hit = |w: &mut World| {
        let arg = BuffSignalArg { victim: Some(sh), ..BuffSignalArg::default() };
        mvs_sim::combat::buffs::buff_signal(w, sup, BuffSignal::HitEnemy, arg);
    };
    hit(&mut h.w);
    hit(&mut h.w);
    assert!(!iced(&h.w, sh), "two hits give no Ice");
    hit(&mut h.w);
    assert!(iced(&h.w, sh), "the third hit gives Ice");
}

#[test]
fn shields_up_refills_after_a_quiet_spell() {
    let Some(mut h) = landed() else { return };
    let f = h.fighter(0);
    let grey = POOL.iter().position(|&k| k == "Mutator_GreyHealth").expect("in the pool");
    change_to(&mut h.w, Some(grey));
    let shield = |w: &World| w.fighter(f).stats.temp_health.iter().map(|p| p.amount).sum::<Real>();
    assert_eq!(shield(&h.w), 50.0);
    h.w.fighter_mut(f).stats.temp_health.iter_mut().for_each(|p| p.amount = 10.0);
    idle(&mut h, 120);
    assert_eq!(shield(&h.w), 10.0, "no refill within the quiet spell");
    idle(&mut h, 130);
    assert_eq!(shield(&h.w), 50.0, "given again whole after 4 s");
}

/// A Floor box of the play plane with its sim left, right, bottom and top (sim x = -UE Y, sim y = UE Z).
fn wall(w: &mut World, spec: i32, l: Real, r: Real, b: Real, t: Real) {
    let d = RuntimeSolidSpec {
        cls: "TutorialWall_C".to_owned(),
        floor: true,
        center: [0.0, -(l + r) / 2.0, (b + t) / 2.0],
        half_extent: [500.0, (r - l) / 2.0, (t - b) / 2.0],
        rot: None,
        component: mvs_sim::names::Name::NONE,
        flags: None,
    };
    assert!(add_runtime_solid(w, spec, &d), "the box is made");
}

/// How far the fighter's capsule box reaches into the box (l, r, b, t), 0 when it does not.
fn depth(w: &World, f: FighterId, bx: [Real; 4]) -> Real {
    let fr = w.fighter(f);
    let (x, y, rad, half) = (fr.body.x, fr.body.y, fr.scaled.cap_radius, fr.scaled.cap_half);
    let dx = (x + rad).min(bx[1]) - (x - rad).max(bx[0]);
    let dy = (y + half).min(bx[3]) - (y - half).max(bx[2]);
    if dx > 0.0 && dy > 0.0 { dx.min(dy) } else { 0.0 }
}

fn press(h: &mut Harness, x: Real, n: usize) {
    let mut i = vec![InputState::default(); h.w.players.len()];
    i[0].x = x;
    for _ in 0..n {
        h.step(&i);
    }
}

/// Giant on a fighter standing against a wall, then under a low ceiling: grown in place, the capsule overlaps the
/// box for as long as the fighter stands still (nothing pushes it out at the size change); the first ticks of
/// movement free it (into the wall: pushed out; under the ceiling: it walks out from under it). The test asks only
/// that a few ticks of movement leave it outside and free to move.
#[test]
fn a_giant_against_a_wall_and_under_a_ceiling_is_not_left_inside() {
    let Some(mut h) = landed() else { return };
    let f = h.fighter(0);
    assert!(h.w.fighter(f).body.on_floor, "landed");
    let (x, y) = (h.w.fighter(f).body.x, h.w.fighter(f).body.y);
    let (rad, half) = (h.w.fighter(f).scaled.cap_radius, h.w.fighter(f).scaled.cap_half);
    // a wall to the right, its face 2 units from the capsule, from the floor up
    let wbox = [x + rad + 2.0, x + rad + 400.0, y - half + 1.0, y + half + 800.0];
    wall(&mut h.w, 9001, wbox[0], wbox[1], wbox[2], wbox[3]);
    idle(&mut h, 5);
    assert_eq!(depth(&h.w, f, wbox), 0.0, "not inside before");
    change_to(&mut h.w, Some(0));
    let grown = h.w.fighter(f).body.size_scale;
    let mut log = vec![format!("wall: grown {grown}, depth at once {}", depth(&h.w, f, wbox))];
    idle(&mut h, 10);
    log.push(format!("wall: depth after 10 ticks {} (x {} -> {})", depth(&h.w, f, wbox), x, h.w.fighter(f).body.x));
    press(&mut h, 1.0, 30);
    log.push(format!("wall: depth after 30 ticks of right {}", depth(&h.w, f, wbox)));
    press(&mut h, -1.0, 30);
    let moved_left = h.w.fighter(f).body.x < x - 50.0;
    log.push(format!("wall: depth after 30 ticks of left {} (moved left: {moved_left})", depth(&h.w, f, wbox)));
    let wall_ok = depth(&h.w, f, wbox) == 0.0 && moved_left;
    change_to(&mut h.w, None);
    idle(&mut h, 10);

    // a ceiling over a fresh fighter: its bottom 2 units over the head
    let Some(mut h) = landed() else { return };
    let f = h.fighter(0);
    let (x, y) = (h.w.fighter(f).body.x, h.w.fighter(f).body.y);
    let cbox = [x - 600.0, x + 600.0, y + half + 2.0, y + half + 300.0];
    wall(&mut h.w, 9002, cbox[0], cbox[1], cbox[2], cbox[3]);
    idle(&mut h, 5);
    assert_eq!(depth(&h.w, f, cbox), 0.0, "not inside before");
    change_to(&mut h.w, Some(0));
    log.push(format!("ceiling: depth at once {}", depth(&h.w, f, cbox)));
    idle(&mut h, 10);
    log.push(format!("ceiling: depth after 10 ticks {} (y {} -> {})", depth(&h.w, f, cbox), y, h.w.fighter(f).body.y));
    press(&mut h, -1.0, 40);
    let moved = (h.w.fighter(f).body.x - x).abs() > 50.0;
    let fr = h.w.fighter(f);
    log.push(format!(
        "ceiling: depth after 40 ticks of left {} (moved: {moved}, at {} {}, on floor {}, box {cbox:?})",
        depth(&h.w, f, cbox),
        fr.body.x,
        fr.body.y,
        fr.body.on_floor
    ));
    let ceiling_ok = depth(&h.w, f, cbox) == 0.0 && moved;
    println!("{}", log.join("\n"));
    assert!(wall_ok && ceiling_ok, "a Giant left inside geometry or stuck:\n{}", log.join("\n"));
}

/// The draws over many windows of `w`: the pool indexes that came on, in order.
fn changes(h: &mut Harness, ticks: usize) -> Vec<i32> {
    let mut out = Vec::new();
    for _ in 0..ticks {
        h.w.events.clear();
        h.step_recorded();
        out.extend(h.w.events.iter().filter_map(|e| match e {
            Event::WheelChange { index } => Some(*index),
            _ => None,
        }));
    }
    out
}

/// The steps until the first change, and the clock's start tick then.
fn first_change(h: &mut Harness) -> (usize, i32) {
    for n in 1..2000 {
        if !changes(h, 1).is_empty() {
            return (n, h.w.wheel.as_ref().expect("a wheel").from);
        }
    }
    panic!("no change");
}

#[test]
fn the_clock_counts_from_the_match_start_or_the_first_step() {
    // no flow (the Lab, TrainGameMode): from the first step, the plain window a whole window long
    let Some(mut h) = harness::fresh(&setup(&POOL, 1.0, false), 3) else { return };
    let tick0 = h.w.flow.tick;
    assert_eq!(status(&h.w).and_then(|s| s.ticks_left), None, "not started before the first step");
    let (n, from) = first_change(&mut h);
    assert_eq!((n, from), (61, tick0 + 1), "the plain window from the first step");
    // with its flow: nothing before BPI_SetMatchStarted, then a plain window from it
    let Some(mut h) = harness::fresh(&setup(&POOL, 1.0, true), 3) else { return };
    let tick0 = h.w.flow.tick;
    let (n, from) = first_change(&mut h);
    assert_eq!(from, h.w.flow.match_start_tick);
    assert_eq!(i32::try_from(n).expect("short") + tick0, from + 60, "the plain window from the match start");
    assert_eq!(status(&h.w).and_then(|s| s.ticks_left), Some(60));
}

#[test]
fn time_up_neither_opens_a_loan_nor_collects_one_before_the_tiebreak() {
    use mvs_sim::events::Tiebreak;
    use mvs_sim::setup::MATCH_START_TICKS;

    for (duration, loan) in [(1.0, false), (2.0, true)] {
        let mut s = setup(&["Chaos_BuyNowPayLater"], 1.0, true);
        s.rules.as_mut().unwrap().duration = duration;
        let Some(mut h) = harness::fresh(&s, 11) else { return };
        for _ in 0..MATCH_START_TICKS {
            h.step_recorded();
        }
        assert!(h.w.flow.match_started);
        let (a, b) = (h.fighter(0), h.fighter(1));
        h.w.fighter_mut(a).stats.damage = 60.0;
        h.w.fighter_mut(b).stats.damage = 10.0;
        // The intro starts the match before advancing the tick, using one tick of the first window.
        let first = usize::try_from(status(&h.w).unwrap().ticks_left.unwrap()).unwrap();
        if loan {
            assert_eq!(changes(&mut h, first), [0]);
            mvs_sim::combat::hit::apply_direct_damage(&mut h.w, b, 10.0, Some(a));
            let players = &h.w.wheel.as_ref().unwrap().risk.players;
            assert_eq!((players[0].timed.debt, players[1].timed.debt), (50.0, 10.0));
        }
        assert!(changes(&mut h, if loan { 60 } else { first }).is_empty());
        assert!(h.w.events.iter().any(|e| matches!(e, Event::TimeUp { tiebreak: Some(Tiebreak::LowerDamage) })));
        assert_eq!(h.w.flow.winning_team, h.w.fighter(if loan { a } else { b }).team.team);
        h.step_recorded();
        assert!(h.w.wheel.as_ref().unwrap().risk.players.is_empty());
        assert_eq!(h.w.fighter(a).stats.damage, if loan { 0.0 } else { 60.0 });
        assert_eq!(h.w.fighter(b).stats.damage, 10.0);
    }
}

#[test]
fn a_plain_window_keeps_lab_pins_running() {
    use mvs_sim::sandbox::{self, mutators};
    use mvs_sim::world::wheel_combat;

    let Some(mut h) = harness::fresh(&setup(&["Chaos_MoonJump"], 10.0, false), 11) else { return };
    idle(&mut h, 120);
    sandbox::enable(&mut h.w);
    mutators::spin(&mut h.w, "Chaos_MoonJump").unwrap();
    idle(&mut h, 599);
    for key in ["Chaos_PressureCooker", "Chaos_Overload"] {
        mutators::set(&mut h.w, key, true).unwrap();
    }
    assert!(changes(&mut h, 1).is_empty());
    assert_eq!(status(&h.w).unwrap().current, None);
    let (a, b) = (h.fighter(0), h.fighter(1));
    mvs_sim::combat::hit::apply_direct_damage(&mut h.w, b, 10.0, Some(a));
    assert_eq!(wheel_combat::gauges(&h.w, a).charge, 0.25);
    idle(&mut h, 300);
    assert_eq!(h.w.fighter(a).stats.damage, 40.0);
}

#[test]
fn hot_potato_blasts_on_time_without_a_replacement() {
    let Some(mut h) = harness::fresh(&setup(&["Chaos_HotPotato"], 3.0, false), 11) else { return };
    first_change(&mut h);
    let holder = |w: &World| w.wheel.as_ref().expect("a wheel").potato;
    let first = usize::try_from(holder(&h.w)).expect("a holder");
    let (from, to) = (h.fighter(first), h.fighter(1 - first));
    mvs_sim::combat::hit::apply_direct_damage(&mut h.w, to, 5.0, Some(from));
    idle(&mut h, 179);
    let before = h.w.fighter(to).stats.damage;
    assert_eq!(usize::try_from(holder(&h.w)).expect("still held"), 1 - first);
    assert!(changes(&mut h, 1).is_empty(), "no change card for a plain window");
    assert_eq!(holder(&h.w), -1);
    assert!(h.w.fighter(to).stats.damage > before, "the last holder takes the blast");
    assert_eq!(status(&h.w).expect("a wheel").current, None);
}

#[test]
fn body_swap_returns_control_when_the_wheel_exhausts_the_pool() {
    use mvs_sim::world::wheel_events::controlled;
    for two in [false, true] {
        let mut s = setup(&["Chaos_BodySwap", "Mutator_Boost_WeakenOnHit"], 3.0, true);
        s.rules.as_mut().expect("timed").duration = 50.0;
        s.wheel.as_mut().expect("a wheel").two = two;
        if !two {
            // The permanent mutator leaves only Body Swap available.
            s.mutators.push("Mutator_Boost_WeakenOnHit".to_owned());
        }
        let Some(mut h) = harness::fresh(&s, 11) else { return };
        first_change(&mut h);
        let (a, b) = (h.fighter(0), h.fighter(1));
        assert_eq!(controlled(&h.w, 0), b);
        assert_eq!(status(&h.w).expect("a wheel").also.is_some(), two);
        idle(&mut h, 180);
        let plain = status(&h.w).expect("a wheel");
        assert_eq!((plain.current, plain.also), (None, None));
        assert_eq!((controlled(&h.w, 0), controlled(&h.w, 1)), (a, b));
        idle(&mut h, 179);
        assert_eq!(controlled(&h.w, 0), a, "plain for a full window");
        h.step_recorded();
        assert_eq!(controlled(&h.w, 0), b, "the wheel can draw the swap again");
    }
}

#[test]
fn a_stage_with_no_item_area_never_rolls_random_items() {
    let Some(mut h) = harness::fresh(&setup(&POOL, 0.5, false), 5) else { return };
    std::sync::Arc::make_mut(&mut h.w.data).spawn_areas.clear();
    let c = changes(&mut h, 30 * 120);
    let items = POOL.iter().position(|&k| k == "Mutator_RandomItemSpawns").expect("in the pool") as i32;
    assert!(c.len() > 100, "{} changes", c.len());
    assert!(!c.contains(&items), "Random Items rolled on a stage with no item area");
    assert!(c.windows(2).all(|p| p[0] != p[1]), "the one on is never drawn again");
}

#[test]
fn the_draw_goes_through_the_whole_pool_before_a_mutator_comes_back() {
    let Some(mut h) = harness::fresh(&setup(&POOL, 0.5, false), 5) else { return };
    let c = changes(&mut h, 30 * 120);
    assert!(c.len() > 100, "{} changes", c.len());
    // each round of the bag is the whole pool once
    for round in c.as_chunks::<{ POOL.len() }>().0 {
        let mut r = round.to_vec();
        r.sort_unstable();
        assert_eq!(r, (0..13).collect::<Vec<i32>>(), "{c:?}");
    }
    // and across a refill the last three are held back: no mutator within four changes of its last
    assert!(c.windows(4).all(|p| (1..4).all(|i| p[i] != p[0])), "{c:?}");
}

#[test]
fn the_draw_never_gives_a_mutator_the_set_up_lists() {
    let mut s = setup(&POOL, 0.5, false);
    s.mutators = vec!["Mutator_Giant".to_owned(), "Mutator_RandomItemSpawns".to_owned()];
    let Some(mut h) = harness::fresh(&s, 5) else { return };
    let c = changes(&mut h, 30 * 120);
    assert!(!c.contains(&0) && !c.contains(&12), "{c:?}");
}

/// Four fighters of `style` with rules and the whole pool, no flow.
fn four(style: TeamStyle, seconds: Real) -> MatchSetup {
    MatchSetup {
        team_style: style,
        players: vec![player("superman"), player("shaggy"), player("batman"), player("wonderwoman")],
        ..setup(&POOL, seconds, false)
    }
}

const ITEMS: usize = 12;

#[test]
fn each_pool_mutator_reaches_all_four_of_a_2v2_and_a_free_for_all_and_leaves_them_as_found() {
    let mut bad = Vec::new();
    for style in [TeamStyle::TwoVsTwo, TeamStyle::FreeForAll] {
        for (i, key) in POOL.iter().enumerate() {
            // (Free For All's own spawner runs all match: the rule never gives Random Items there)
            if i == ITEMS {
                continue;
            }
            let Some(mut h) = harness::fresh(&four(style, 10_000.0), 11) else { return };
            idle(&mut h, 120);
            let fs: Vec<FighterId> = (0..4).map(|n| h.fighter(n)).collect();
            let before: Vec<String> = fs.iter().map(|&f| near(&h.w, f)).collect();
            change_to(&mut h.w, Some(i));
            idle(&mut h, 20);
            for (n, &f) in fs.iter().enumerate() {
                if near(&h.w, f) == before[n] {
                    bad.push(format!("{style:?} {key} fighter {n}: nothing changed while on"));
                }
            }
            change_to(&mut h.w, None);
            idle(&mut h, 20);
            for (n, &f) in fs.iter().enumerate() {
                let after = near(&h.w, f);
                if after != before[n] {
                    bad.push(format!("{style:?} {key} fighter {n}:\n  before {}\n  after  {after}", before[n]));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Over many windows a 2v2 rolls every mutator of the pool; a Free For All with rules (FFAGameMode's own item
/// spawner) rolls every one but Random Items, and its own spawner runs on.
#[test]
fn a_2v2_rolls_the_whole_pool_and_a_free_for_all_all_but_random_items() {
    let items = i32::try_from(ITEMS).expect("short");
    let seen = |c: &[i32]| -> Vec<bool> { (0..13).map(|i| c.contains(&i)).collect() };
    let Some(mut h) = harness::fresh(&four(TeamStyle::TwoVsTwo, 0.5), 5) else { return };
    let c = changes(&mut h, 30 * 240);
    assert!(seen(&c).iter().all(|&s| s), "a 2v2's draws: {c:?}");
    assert!(c.windows(2).all(|p| p[0] != p[1]), "the one on is never drawn again");

    let Some(mut h) = harness::fresh(&four(TeamStyle::FreeForAll, 0.5), 5) else { return };
    let c = changes(&mut h, 30 * 240);
    let s = seen(&c);
    assert!(!s[ITEMS], "Random Items rolled beside Free For All's own items");
    assert!(s.iter().enumerate().all(|(i, &on)| on || i == ITEMS), "a Free For All's draws: {c:?}");
    assert!(!c.contains(&items));
    let ar = h.w.item_area.as_ref().expect("Free For All's item area");
    assert!(ar.timer_at >= 0 || ar.pending_at >= 0, "the mode's own spawner runs on");
}

/// A fighter out of play at the change gets the window's mutator at its respawn, and the window's end takes it
/// back like the others'.
#[test]
fn a_fighter_rung_out_before_the_change_has_the_mutator_from_its_respawn() {
    let Some(mut h) = harness::fresh(&four(TeamStyle::TwoVsTwo, 10_000.0), 11) else { return };
    idle(&mut h, 120);
    let (out, mate) = (h.fighter(1), h.fighter(0));
    let plain = h.w.fighter(out).body.size_scale;
    // (far under the stage: the blast box rings it out)
    h.w.fighter_mut(out).body.y -= 100_000.0;
    idle(&mut h, 5);
    assert!(h.w.fighter(out).life.dead > 0.0, "out of play");
    change_to(&mut h.w, Some(0));
    let grown = h.w.fighter(mate).body.size_scale;
    assert!(grown > plain, "Giant on the one in play");
    let mut back = None;
    for n in 0..1200 {
        idle(&mut h, 1);
        if h.w.fighter(out).life.dead <= 0.0 {
            back = Some(n);
            break;
        }
    }
    assert!(back.is_some(), "no respawn in 20 s");
    idle(&mut h, 5);
    assert_eq!(h.w.fighter(out).body.size_scale, grown, "Giant from the respawn");
    change_to(&mut h.w, None);
    idle(&mut h, 5);
    assert_eq!(h.w.fighter(out).body.size_scale, plain);
    assert_eq!(h.w.fighter(mate).body.size_scale, plain);
}

#[test]
fn two_at_once_adds_a_second_mutator_only_late_in_the_match() {
    // a match under a minute long is late from its start: each change gives two, never the same one
    let mut s = setup(&POOL, 0.5, true);
    s.rules = Some(Rules { knockouts_to_win: 99.0, duration: 50.0, stocks: false });
    s.wheel.as_mut().expect("a wheel").two = true;
    let Some(mut h) = harness::fresh(&s, 5) else { return };
    let mut seen = 0;
    for _ in 0..30 * 60 {
        if !changes(&mut h, 1).is_empty() {
            let st = status(&h.w).expect("a status");
            let (Some(a), Some(b)) = (st.current, st.also) else { panic!("one mutator late: {st:?}") };
            assert_ne!(a, b);
            seen += 1;
        }
    }
    assert!(seen > 10, "{seen} changes");
    // a long match is not late: one at a time
    let mut s = setup(&POOL, 0.5, true);
    s.wheel.as_mut().expect("a wheel").two = true;
    let Some(mut h) = harness::fresh(&s, 5) else { return };
    for _ in 0..30 * 60 {
        h.step_recorded();
        assert_eq!(status(&h.w).and_then(|s| s.also), None);
    }
}
