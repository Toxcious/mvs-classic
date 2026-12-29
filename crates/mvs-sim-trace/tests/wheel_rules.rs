//! The Chaos Wheel's own rules (`mvs_sim::world::own_rules`) and the build's mutators that joined its pool (Grow,
//! Sudden Death, Shrinking Arena), each turned on by the wheel and off again: what it changes while on, and that its
//! end puts back what the wheel says it does.

use mvs_sim::fighter::FighterId;
use mvs_sim::setup::{MatchPlayer, MatchSetup, Rules, TeamStyle, Wheel};
use mvs_sim::world::own_rules::{self, Rule};
use mvs_sim::world::wheel::change_to;
use mvs_sim::{Event, InputState, Real, World};
use mvs_sim_trace::harness::{self, Harness};

/// The wheel's own rules and the pool's joins, in `mvs_mutators::ALL`'s order.
const POOL: [&str; 25] = [
    "Mutator_GrowWithDamage",
    "Mutator_InstantKill",
    "Mutator_ShrinkBlastBoxLastPoint",
    "Chaos_MoonJump",
    "Chaos_Featherweight",
    "Chaos_Heavyweight",
    "Chaos_Vampire",
    "Chaos_DodgeFrenzy",
    "Chaos_BombRain",
    "Chaos_ProjectileParty",
    "Chaos_LavaFloor",
    "Chaos_Ghosts",
    "Chaos_Flood",
    "Chaos_StormFlood",
    "Chaos_Blackout",
    "Chaos_Revenge",
    "Chaos_Overload",
    "Chaos_ComboBreaker",
    "Chaos_Pickpocket",
    "Chaos_SeventhHeaven",
    "Chaos_Showoff",
    "Chaos_PressureCooker",
    "Chaos_HighRoller",
    "Chaos_BuyNowPayLater",
    "Chaos_TrickShot",
];

fn at(key: &str) -> usize {
    POOL.iter().position(|&k| k == key).expect("in the pool")
}

fn player(ch: &str) -> MatchPlayer {
    MatchPlayer { bot: false, character: Some(ch.to_owned()), ..MatchPlayer::default() }
}

/// A 1v1 with the pool, its clock too long to change by itself, its fighters landed.
fn landed() -> Option<Harness> {
    let s = MatchSetup {
        team_style: TeamStyle::OneVsOne,
        players: vec![player("superman"), player("shaggy")],
        rules: Some(Rules { knockouts_to_win: 99.0, duration: 420.0, stocks: false }),
        wheel: Some(Wheel { seconds: 10_000.0, warn: 1.0, ..Wheel::of(POOL.iter().map(|&s| s.to_owned()).collect()) }),
        ..MatchSetup::default()
    };
    let mut h = harness::fresh(&s, 11)?;
    idle(&mut h, 120);
    Some(h)
}

fn idle(h: &mut Harness, n: usize) {
    for _ in 0..n {
        h.step_recorded();
    }
}

fn damage(w: &World, f: FighterId) -> Real {
    w.fighter(f).stats.damage
}

/// The highest the first fighter rises over a held jump.
fn jump_rise(h: &mut Harness) -> Real {
    let f = h.fighter(0);
    let y0 = h.w.fighter(f).body.y;
    let mut i = vec![InputState::default(); h.w.players.len()];
    i[0].jump = true;
    let mut top = y0;
    for _ in 0..90 {
        h.step(&i);
        top = top.max(h.w.fighter(f).body.y);
    }
    top - y0
}

#[test]
fn moon_jump_jumps_about_twice_as_high() {
    let Some(mut plain) = landed() else { return };
    let Some(mut moon) = landed() else { return };
    change_to(&mut moon.w, Some(at("Chaos_MoonJump")));
    let (a, b) = (jump_rise(&mut plain), jump_rise(&mut moon));
    assert!(a > 50.0, "a plain jump rises {a}");
    assert!((1.6..2.4).contains(&(b / a)), "plain {a}, moon {b}");
}

#[test]
fn featherweight_and_heavyweight_scale_the_knockback_taken() {
    let Some(mut h) = landed() else { return };
    let f = h.fighter(0);
    let kb = |w: &World| mvs_sim::combat::buffs::apply_knock_back_multipliers(w, f, 100.0, 100.0, true);
    let plain = kb(&h.w);
    change_to(&mut h.w, Some(at("Chaos_Featherweight")));
    assert_eq!(kb(&h.w), (plain.0 * 1.5, plain.1 * 1.5));
    change_to(&mut h.w, Some(at("Chaos_Heavyweight")));
    assert_eq!(kb(&h.w), (plain.0 * 0.6, plain.1 * 0.6));
    change_to(&mut h.w, None);
    assert_eq!(kb(&h.w), plain);
}

#[test]
fn vampire_heals_half_the_damage_dealt() {
    let Some(mut h) = landed() else { return };
    let (a, b) = (h.fighter(0), h.fighter(1));
    h.w.fighter_mut(a).stats.damage = 50.0;
    change_to(&mut h.w, Some(at("Chaos_Vampire")));
    mvs_sim::combat::hit::apply_direct_damage(&mut h.w, b, 20.0, Some(a));
    assert_eq!((damage(&h.w, a), damage(&h.w, b)), (40.0, 20.0));
    change_to(&mut h.w, None);
    mvs_sim::combat::hit::apply_direct_damage(&mut h.w, b, 20.0, Some(a));
    assert_eq!((damage(&h.w, a), damage(&h.w, b)), (40.0, 40.0));
}

#[test]
fn dodge_frenzy_spends_no_meter_and_never_runs_out_of_air_dodges() {
    let Some(mut h) = landed() else { return };
    let f = h.fighter(0);
    change_to(&mut h.w, Some(at("Chaos_DodgeFrenzy")));
    assert_eq!(own_rules::air_evade_max(&h.w, f), Real::MAX);
    let before = h.w.fighter(f).evade.evade_count;
    mvs_sim::fighter::control::update_evade_values(&mut h.w, f);
    assert_eq!(h.w.fighter(f).evade.evade_count, before);
    change_to(&mut h.w, None);
    assert_eq!(own_rules::air_evade_max(&h.w, f), 2.0);
    mvs_sim::fighter::control::update_evade_values(&mut h.w, f);
    assert!(h.w.fighter(f).evade.evade_count > before);
}

#[test]
fn rising_lava_floods_the_floor_and_bounces_those_it_touches() {
    let Some(mut h) = landed() else { return };
    let fs = [h.fighter(0), h.fighter(1)];
    let before: Vec<Real> = fs.iter().map(|&f| damage(&h.w, f)).collect();
    assert_eq!(own_rules::lava_level(&h.w), None);
    change_to(&mut h.w, Some(at("Chaos_LavaFloor")));
    let low = own_rules::lava_level(&h.w).expect("on");
    let floor = h.w.fighter(fs[0]).body.y;
    let mut top = floor;
    let mut hiss = 0;
    for _ in 0..own_rules::LAVA_RISE_TICKS + 120 {
        h.step_recorded();
        top = top.max(h.w.fighter(fs[0]).body.y);
        let names = &h.w.names;
        hiss +=
            h.w.events
                .iter()
                .filter(|e| matches!(e, Event::Sound { ev, .. } if names.str(*ev) == own_rules::LAVA_HIT_SOUND))
                .count();
    }
    let high = own_rules::lava_level(&h.w).expect("on");
    assert!(high > low + 500.0, "the lava rises from {low} to {high}");
    for (n, &f) in fs.iter().enumerate() {
        let d = damage(&h.w, f) - before[n];
        assert!(d >= own_rules::LAVA_DAMAGE, "fighter {n} took {d}");
        assert_eq!(d % own_rules::LAVA_DAMAGE, 0.0, "fighter {n} took {d}");
    }
    assert!(top - floor > 200.0, "a bounce rises {}", top - floor);
    assert!(hiss >= 2, "a sound per touch: {hiss}");
    change_to(&mut h.w, None);
    assert_eq!(own_rules::lava_level(&h.w), None);
}

#[test]
fn bomb_rain_and_projectile_party_run_the_spawner_with_their_share_of_the_list() {
    for (key, keep) in [
        ("Chaos_BombRain", Rule::BombRain.items().expect("a list")),
        ("Chaos_ProjectileParty", Rule::ProjectileParty.items().expect("a list")),
    ] {
        let Some(mut h) = landed() else { return };
        if h.w.item_area.is_none() {
            panic!("no item area");
        }
        change_to(&mut h.w, Some(at(key)));
        let ar = h.w.item_area.as_ref().expect("an item area");
        let items: Vec<&str> = ar.items.iter().map(|&n| h.w.names.str(n)).collect();
        assert!(!items.is_empty(), "{key}: no item");
        assert!(items.iter().all(|i| keep.contains(i)), "{key}: {items:?}");
        assert!(ar.timer_at >= 0, "{key}: the spawner runs");
        assert_eq!(mvs_sim::world::wheel::item_rate(&h.w), Some(own_rules::ITEMS_EVERY));
        change_to(&mut h.w, None);
        let ar = h.w.item_area.as_ref().expect("an item area");
        assert!(ar.timer_at < 0 && ar.pending_at < 0, "{key}: the spawner stops with its window");
    }
}

#[test]
fn sudden_death_gives_200_and_takes_it_back() {
    let Some(mut h) = landed() else { return };
    let f = h.fighter(0);
    let before = damage(&h.w, f);
    change_to(&mut h.w, Some(at("Mutator_InstantKill")));
    idle(&mut h, 30);
    assert_eq!(damage(&h.w, f), before + 200.0);
    change_to(&mut h.w, None);
    idle(&mut h, 5);
    assert_eq!(damage(&h.w, f), before);
}

#[test]
fn shrinking_arena_closes_the_blast_box_and_opens_it_at_the_end() {
    let Some(mut h) = landed() else { return };
    assert!(h.w.stage.shrunk.is_some(), "the stage has a shrunk box");
    let whole = h.w.stage.ko_box;
    change_to(&mut h.w, Some(at("Mutator_ShrinkBlastBoxLastPoint")));
    idle(&mut h, 600);
    assert!(h.w.flow.blast_shrink > 0.0, "shrinking");
    assert_ne!(h.w.stage.ko_box, whole);
    change_to(&mut h.w, None);
    idle(&mut h, 2);
    assert_eq!(h.w.flow.blast_shrink, 0.0);
    assert_eq!(h.w.stage.ko_box, whole);
}

#[test]
fn ghosts_hide_a_fighter_but_for_a_flash_each_second() {
    let Some(mut h) = landed() else { return };
    let f = h.fighter(0);
    change_to(&mut h.w, Some(at("Chaos_Ghosts")));
    let mut shown = 0;
    for _ in 0..60 {
        idle(&mut h, 1);
        shown += usize::from(!own_rules::ghost_hidden(&h.w, f));
    }
    assert_eq!(shown, 8, "shown 8 ticks of 60");
    change_to(&mut h.w, None);
    assert!(!own_rules::ghost_hidden(&h.w, f));
}

#[test]
fn grow_joins_the_pool_and_leaves_a_fighter_as_found() {
    let Some(mut h) = landed() else { return };
    let f = h.fighter(0);
    let size = h.w.fighter(f).body.size_scale;
    change_to(&mut h.w, Some(at("Mutator_GrowWithDamage")));
    idle(&mut h, 10);
    let on = h.w.fighter(f).buffs.buffs.iter().any(|b| h.w.names.str(b.cls) == "Mutator_GrowWithDamage_C");
    assert!(on, "the buff is on");
    change_to(&mut h.w, None);
    idle(&mut h, 10);
    assert_eq!(h.w.fighter(f).body.size_scale, size);
}

#[test]
fn flood_and_storm_flood_raise_their_water_and_drain_it_with_the_window() {
    use own_rules::WaterStyle;
    for (key, style) in [("Chaos_Flood", WaterStyle::Tropical), ("Chaos_StormFlood", WaterStyle::Storm)] {
        let Some(mut h) = landed() else { return };
        let f = h.fighter(0);
        assert_eq!(own_rules::water_at(&h.w, 0.0), None);
        change_to(&mut h.w, Some(at(key)));
        idle(&mut h, usize::try_from(own_rules::WATER_RISE_TICKS).expect("ticks") + 10);
        let wa = own_rules::water(&h.w).expect("on");
        assert_eq!(wa.style, style, "{key}");
        assert_eq!(wa.risen, 1.0, "{key}: settled");
        assert!(own_rules::water_depth(&h.w, f) > 0.0, "{key}: a standing fighter is in it");
        assert!(own_rules::water_speed(&h.w, f) < 1.0, "{key}: and slowed");
        change_to(&mut h.w, None);
        idle(&mut h, 2);
        assert_eq!(own_rules::water_at(&h.w, 0.0), None, "{key}: gone with its window");
        assert_eq!(own_rules::water_speed(&h.w, f), 1.0, "{key}");
    }
}

#[test]
fn blackout_fades_in_and_changes_nothing_a_fighter_does() {
    use own_rules::blackout_at;
    let Some(mut plain) = landed() else { return };
    let Some(mut dark) = landed() else { return };
    assert_eq!(blackout_at(&dark.w, 0.0), None);
    change_to(&mut dark.w, Some(at("Chaos_Blackout")));
    // (both jump and walk the same, one in the dark)
    let mut fades = Vec::new();
    for k in 0..90 {
        let mut i = vec![InputState::default(); plain.w.players.len()];
        i[0].jump = k < 20;
        i[1].x = if k < 45 { 1.0 } else { -1.0 };
        plain.step(&i);
        dark.step(&i);
        fades.push(blackout_at(&dark.w, 0.0).expect("on"));
    }
    // (`change_to` keeps the window's clock: the fall is the next test's)
    assert!(fades.iter().all(|&f| f == 1.0));
    let diffs: Vec<_> = mvs_trace::diff_frames(&plain.record(), &dark.record())
        .into_iter()
        .filter(|d| !d.path.contains("wheel"))
        .map(|d| format!("{}: {} | {}", d.path, d.expected, d.actual))
        .collect();
    assert!(diffs.is_empty(), "the fighters move the same: {diffs:?}");
    change_to(&mut dark.w, None);
    assert_eq!(blackout_at(&dark.w, 0.0), None, "gone with its window");
}

#[test]
fn blackout_lifts_over_its_windows_last_ticks() {
    use own_rules::{BLACKOUT_FADE, blackout_at};
    let s = MatchSetup {
        team_style: TeamStyle::OneVsOne,
        players: vec![player("superman"), player("shaggy")],
        rules: Some(Rules { knockouts_to_win: 99.0, duration: 420.0, stocks: false }),
        wheel: Some(Wheel { seconds: 3.0, warn: 1.0, ..Wheel::of(vec!["Chaos_Blackout".to_owned()]) }),
        ..MatchSetup::default()
    };
    let Some(mut h) = harness::fresh(&s, 11) else { return };
    let mut fades = Vec::new();
    for _ in 0..240 {
        h.step_recorded();
        fades.push(blackout_at(&h.w, 0.0));
    }
    let fade = usize::try_from(BLACKOUT_FADE).expect("ticks");
    let first = fades.iter().position(Option::is_some).expect("on");
    let on: Vec<Real> = fades[first..].iter().map_while(|f| *f).collect();
    assert_eq!(on.len(), fades.len() - first, "on to the end of the run");
    assert!(on[0] > 0.0 && on[0] < 0.1, "falls from the window's start: {}", on[0]);
    assert!(on.windows(2).take(fade - 1).all(|p| p[1] > p[0]), "falls steadily");
    assert_eq!(on[fade - 1], 1.0, "dark after {fade} ticks");
    // (the window's end read ahead off the clock: 3 s, of which `on.len()` ticks are gone)
    let left = Real::from(u16::try_from(180 - on.len()).expect("ticks"));
    let half = blackout_at(&h.w, left - 12.0).expect("still on");
    assert!((half - 0.5).abs() < 1e-6, "half lifted 12 ticks before the end: {half}");
    assert!(blackout_at(&h.w, left - 1.0).is_some_and(|f| f < 0.1), "lifted by the end");
    assert_eq!(blackout_at(&h.w, left), None, "gone at the end");
}

/// A light punch with fixed horizontal knockback so both launches can be compared at different damage.
fn wheel_punch(w: &mut World, att: FighterId, vic: FighterId) {
    let id = w.flow.tick;
    punch_with_id(w, att, vic, (id, mvs_sim::names::Name::NONE));
}

fn last_move(w: &World, f: FighterId) -> (i32, mvs_sim::names::Name) {
    let pawn = w.fighter(f);
    (pawn.decay.attack_count, pawn.montages.montage.as_ref().expect("a played attack").montage.name)
}

fn punch_with_id(w: &mut World, att: FighterId, vic: FighterId, (id, name): (i32, mvs_sim::names::Name)) {
    use mvs_sim::combat::{DataEnum, HitPacket, hits};
    use mvs_sim::fighter::moves::V2;
    let p = HitPacket {
        attack_id: Some(id),
        attack_decay_type: Some(DataEnum::Value(5)),
        damage: Some(5.0),
        base_knock_back: Some(100.0),
        knock_back_scaling: Some(0.0),
        ..HitPacket::default()
    };
    hits::apply_hit(w, att, vic, &p, 0.0, id, name, V2::default(), true, None);
}

#[test]
fn revenge_expires_after_three_seconds_and_cannot_pay_twice_during_cooldown() {
    let Some(mut h) = landed() else { return };
    let (a, b) = (h.fighter(0), h.fighter(1));
    change_to(&mut h.w, Some(at("Chaos_Revenge")));
    h.w.fighter_mut(b).stats.damage = 30.0;
    wheel_punch(&mut h.w, b, a);
    idle(&mut h, 181);
    wheel_punch(&mut h.w, a, b);
    assert_eq!((damage(&h.w, a), damage(&h.w, b)), (5.0, 35.0), "too late");
    idle(&mut h, 179);
    wheel_punch(&mut h.w, b, a);
    assert_eq!((damage(&h.w, a), damage(&h.w, b)), (35.0, 20.0), "5 plus 25, heal 15");
    idle(&mut h, 30);
    wheel_punch(&mut h.w, a, b);
    idle(&mut h, 149);
    let (before_a, before_b) = (damage(&h.w, a), damage(&h.w, b));
    wheel_punch(&mut h.w, b, a);
    assert_eq!((damage(&h.w, a), damage(&h.w, b)), (before_a + 5.0, before_b), "still on cooldown");
}

#[test]
fn pickpocket_needs_an_active_dodge_and_can_steal_again_after_two_seconds() {
    use mvs_sim::actors::ActorRef;
    use mvs_sim::fighter::control::{attack_dodged, enable_invulnerability, try_dodge};
    let Some(mut h) = landed() else { return };
    let (a, b) = (h.fighter(0), h.fighter(1));
    change_to(&mut h.w, Some(at("Chaos_Pickpocket")));
    h.w.fighter_mut(b).stats.damage = 35.0;
    let overlap = |w: &mut World, id| {
        let tick = w.flow.tick;
        assert!(attack_dodged(w, ActorRef::Fighter(a), b, id, 100.0, tick, Some(a), false));
        (damage(w, a), damage(w, b))
    };
    enable_invulnerability(&mut h.w, b, true, false);
    assert_eq!(overlap(&mut h.w, 1), (0.0, 35.0), "passive immunity");
    enable_invulnerability(&mut h.w, b, false, false);
    assert!(try_dodge(&mut h.w, b, true));
    assert_eq!(overlap(&mut h.w, 2), (20.0, 15.0));
    idle(&mut h, 119);
    assert!(try_dodge(&mut h.w, b, true));
    assert_eq!(overlap(&mut h.w, 3), (20.0, 15.0), "still on cooldown");
    idle(&mut h, 1);
    // A dodged stage pickup has no spawner. Steal from the fighter who threw it.
    let name = h.w.lit("Item_Rock_C");
    let def = mvs_sim::world::items::resolve_def(&h.w, None, "Item_Rock_C").unwrap();
    let item = mvs_sim::world::items::spawn_world_item(&mut h.w, name, def, 0.0, 300.0).unwrap();
    h.w.actors.items.get_mut(item).unwrap().owner = Some(a);
    let tick = h.w.flow.tick;
    assert!(attack_dodged(&mut h.w, ActorRef::Item(item), b, 4, 100.0, tick, None, false));
    assert_eq!((damage(&h.w, a), damage(&h.w, b)), (40.0, 0.0), "heal stops at zero");
}

#[test]
fn room_physics_scale_hit_damage_and_the_new_launch_once() {
    fn play(percent: u16) -> Option<(Real, Real)> {
        let setup = MatchSetup {
            players: vec![player("superman"), player("shaggy")],
            physics: mvs_mutators::Physics { damage: percent, knockback: percent, ..Default::default() },
            ..Default::default()
        };
        let mut h = harness::fresh(&setup, 11)?;
        idle(&mut h, 120);
        let (a, b) = (h.fighter(0), h.fighter(1));
        wheel_punch(&mut h.w, a, b);
        let hit = h.w.fighter(b).hit.launch.as_ref().expect("a launch");
        Some((damage(&h.w, b), hit.vx.abs()))
    }
    let (Some((base, speed)), Some((scaled, launch))) = (play(100), play(200)) else { return };
    assert!(base > 0.0 && speed > 0.0);
    assert_eq!(scaled, base * 2.0);
    assert_eq!(launch, speed * 2.0);
}

#[test]
fn seventh_heaven_counts_both_fighters_direct_hits_and_triples_only_the_seventh_launch() {
    let Some(mut h) = landed() else { return };
    let (a, b) = (h.fighter(0), h.fighter(1));
    change_to(&mut h.w, Some(at("Chaos_SeventhHeaven")));
    let speed = |w: &World| w.fighter(b).hit.launch.as_ref().expect("a launch").vx.abs();
    wheel_punch(&mut h.w, a, b);
    let plain = speed(&h.w);
    assert!(plain > 0.0);
    // Damage without an attack must not advance the count.
    mvs_sim::combat::hit::apply_direct_damage(&mut h.w, a, 2.0, Some(b));
    for (att, vic) in [(b, a), (a, b), (b, a), (a, b), (b, a)] {
        idle(&mut h, 30);
        wheel_punch(&mut h.w, att, vic);
    }
    assert_eq!((damage(&h.w, a), damage(&h.w, b)), (17.0, 15.0));
    idle(&mut h, 30);
    wheel_punch(&mut h.w, a, b);
    assert_eq!(damage(&h.w, b), 60.0);
    assert_eq!(mvs_sim::world::wheel_combat::seventh(&h.w), Some((7, 0)));
    assert!((speed(&h.w) / plain - 3.0).abs() < 0.001);
    idle(&mut h, 30);
    wheel_punch(&mut h.w, a, b);
    assert_eq!(damage(&h.w, b), 65.0);
    assert_eq!(speed(&h.w), plain);
    change_to(&mut h.w, None);
    assert!(mvs_sim::world::wheel_combat::seventh(&h.w).is_none());
    change_to(&mut h.w, Some(at("Chaos_SeventhHeaven")));
    assert_eq!(mvs_sim::world::wheel_combat::seventh(&h.w).unwrap().0, 0);
}

#[test]
fn overload_blasts_a_nearby_opponent_at_forty_damage_dealt() {
    use mvs_sim::combat::hit::apply_direct_damage;

    let Some(mut h) = landed() else { return };
    let (a, b) = (h.fighter(0), h.fighter(1));
    change_to(&mut h.w, Some(at("Chaos_Overload")));
    h.w.fighter_mut(a).body.x = -100.0;
    h.w.fighter_mut(b).body.x = 100.0;
    apply_direct_damage(&mut h.w, b, 39.0, Some(a));
    h.step_recorded();
    assert_eq!(damage(&h.w, b), 39.0);
    assert_eq!(mvs_sim::world::wheel_combat::gauges(&h.w, a).charge, 39.0 / 40.0);
    // The blast earns offstage credit even if no earlier hit named the attacker.
    let x = mvs_sim::math::narrow(h.w.stage.ground.right) + 600.0;
    for (f, dx) in [(a, 0.0), (b, 200.0)] {
        mvs_sim::fighter::set_grounded(&mut h.w, f, false);
        h.w.fighter_mut(f).body.x = x + dx;
    }
    apply_direct_damage(&mut h.w, b, 1.0, Some(a));
    h.step_recorded();
    assert_eq!((damage(&h.w, a), damage(&h.w, b)), (0.0, 70.0));
    assert!(h.w.fighter(b).attackers.last_attacker_off_ledge);
    assert_eq!(h.w.fighter(b).attackers.most_recent_attacker, Some(a));
    assert!(h.w.fighter(b).hit.launch.as_ref().is_some_and(|l| l.vx > 0.0), "outward launch");
}

#[test]
fn combo_breaker_counts_only_the_last_two_seconds_and_rearms_after_five() {
    use mvs_sim::combat::hit::apply_direct_damage;
    use mvs_sim::fighter::invulnerable;

    let Some(mut h) = landed() else { return };
    let (a, b) = (h.fighter(0), h.fighter(1));
    change_to(&mut h.w, Some(at("Chaos_ComboBreaker")));
    h.w.fighter_mut(a).body.x = -100.0;
    h.w.fighter_mut(b).body.x = 100.0;
    apply_direct_damage(&mut h.w, b, 5.0, Some(a));
    idle(&mut h, 60);
    apply_direct_damage(&mut h.w, b, 12.0, Some(a));
    idle(&mut h, 60);
    apply_direct_damage(&mut h.w, b, 5.0, Some(a));
    idle(&mut h, 59);
    assert_eq!(damage(&h.w, a), 0.0, "the first five expired");
    apply_direct_damage(&mut h.w, b, 1.0, Some(a));
    h.step_recorded();
    assert_eq!((damage(&h.w, a), damage(&h.w, b)), (25.0, 23.0));
    assert!(h.w.fighter(a).hit.launch.as_ref().is_some_and(|l| l.vx < 0.0));
    idle(&mut h, 43);
    assert!(invulnerable(&h.w, b));
    idle(&mut h, 2);
    assert!(!invulnerable(&h.w, b));
    idle(&mut h, 252);
    apply_direct_damage(&mut h.w, b, 18.0, Some(a));
    h.step_recorded();
    assert!(!invulnerable(&h.w, b), "still on cooldown");
    idle(&mut h, 2);
    apply_direct_damage(&mut h.w, b, 18.0, Some(a));
    h.step_recorded();
    assert!(invulnerable(&h.w, b), "ready again");
    mvs_sim::fighter::control::enable_invulnerability_raw(&mut h.w, b);
    change_to(&mut h.w, None);
    assert_eq!(h.w.fighter(b).invuln.invuln_count, 1, "only the other protection survives");
}

fn pair(w: &mut World, first: &str, second: &str) {
    let wheel = w.wheel.as_mut().expect("a wheel");
    wheel.next = i32::try_from(at(first)).unwrap();
    wheel.also_next = i32::try_from(at(second)).unwrap();
    wheel.change_at = w.flow.tick;
    mvs_sim::world::wheel::wheel_latent(w);
}

#[test]
fn two_at_once_neither_blast_triggers_the_other() {
    use mvs_sim::combat::hit::apply_direct_damage;

    let Some(mut h) = landed() else { return };
    let (a, b) = (h.fighter(0), h.fighter(1));
    pair(&mut h.w, "Chaos_Overload", "Chaos_ComboBreaker");
    h.w.fighter_mut(a).body.x = -100.0;
    h.w.fighter_mut(b).body.x = 100.0;
    apply_direct_damage(&mut h.w, a, 15.0, Some(b));
    for _ in 0..2 {
        apply_direct_damage(&mut h.w, b, 15.0, Some(a));
        idle(&mut h, 121);
    }
    // A seek between charges must restore both players' meters, even after leaving the window.
    let saved = h.record();
    change_to(&mut h.w, None);
    let load = mvs_sim_trace::load_frame(&mut h.w, &h.book, &saved);
    assert!(!load.misses.iter().any(|m| m.contains("wheel")), "{:?}", load.misses);
    // A reaches 40 dealt, but B took only 10 recently. Overload's 30 must not set off Combo Breaker.
    apply_direct_damage(&mut h.w, b, 10.0, Some(a));
    idle(&mut h, 2);
    assert_eq!((damage(&h.w, a), damage(&h.w, b)), (15.0, 70.0));
    assert!(!mvs_sim::fighter::invulnerable(&h.w, b));
    // B now breaks the combo. The 25 from that blast must not top up B's 15 to a second Overload.
    apply_direct_damage(&mut h.w, b, 8.0, Some(a));
    idle(&mut h, 2);
    assert_eq!((damage(&h.w, a), damage(&h.w, b)), (40.0, 78.0));
    assert!(mvs_sim::fighter::invulnerable(&h.w, b));
}

fn risk(w: &World, slot: usize) -> &mvs_sim::world::wheel_risk::Player {
    &w.wheel.as_ref().unwrap().risk.players[slot]
}

#[test]
fn showoff_pays_at_one_second_or_punishes_the_first_hit_and_buffs_only_one_attack() {
    use mvs_sim::combat::hit::apply_direct_damage;
    use mvs_sim::fighter::control::{bf_taunt, free_action};
    use mvs_sim::input::Btn;

    let Some(mut h) = landed() else { return };
    let (a, b) = (h.fighter(0), h.fighter(1));
    change_to(&mut h.w, Some(at("Chaos_Showoff")));
    h.w.fighter_mut(a).stats.damage = 50.0;
    for (slot, f) in [a, b].into_iter().enumerate() {
        bf_taunt(&mut h.w, f, 0);
        assert_eq!(risk(&h.w, slot).moves.show_ready, h.w.flow.tick + 300);
    }
    idle(&mut h, 59);
    assert_eq!(damage(&h.w, a), 50.0);
    apply_direct_damage(&mut h.w, b, 5.0, Some(a));
    apply_direct_damage(&mut h.w, b, 5.0, Some(a));
    h.step_recorded();
    assert_eq!((damage(&h.w, a), damage(&h.w, b)), (15.0, 35.0));
    assert!(risk(&h.w, 0).moves.doubled);
    assert!(!risk(&h.w, 1).moves.doubled);

    // The same attack after a miss has ordinary knockback.
    let mut missed = h.w.clone();
    assert!(free_action(&mut missed, a, Btn::Special));
    assert!(!risk(&missed, 0).moves.doubled);
    let speed = |w: &mut World| {
        assert!(free_action(w, a, Btn::Attack));
        let attack = last_move(w, a);
        punch_with_id(w, a, b, attack);
        w.fighter(b).hit.launch.as_ref().expect("a launch").vx.abs()
    };
    let plain = speed(&mut missed);
    assert!(plain > 0.0);
    assert!((speed(&mut h.w) / plain - 2.0).abs() < 0.001);
    assert_eq!(damage(&h.w, b), 40.0, "double the launch only");
}

#[test]
fn trick_shot_counts_each_kind_once_by_the_move_that_started_it() {
    use mvs_sim::fighter::{control::free_action, set_grounded};
    use mvs_sim::input::Btn;

    let Some(mut h) = landed() else { return };
    let (a, b) = (h.fighter(0), h.fighter(1));
    change_to(&mut h.w, Some(at("Chaos_TrickShot")));
    h.w.fighter_mut(a).stats.damage = 50.0;
    h.w.fighter_mut(a).body.x = -100.0;
    h.w.fighter_mut(b).body.x = 100.0;
    set_grounded(&mut h.w, a, false);
    assert!(free_action(&mut h.w, a, Btn::Attack));
    // Keep each real move name. A single placeholder name would trigger combo resistance on the third move.
    let air = last_move(&h.w, a);
    set_grounded(&mut h.w, a, true);
    assert!(free_action(&mut h.w, a, Btn::Special));
    let special = last_move(&h.w, a);
    assert_eq!(risk(&h.w, 0).moves.tricks, 0, "starting a move is not a hit");
    punch_with_id(&mut h.w, a, b, special);
    punch_with_id(&mut h.w, a, b, special);
    assert_eq!(risk(&h.w, 0).moves.tricks, 4, "one multi-hit special");
    punch_with_id(&mut h.w, a, b, air);
    assert_eq!(risk(&h.w, 0).moves.tricks, 6, "the aerial connected after landing");
    assert!(free_action(&mut h.w, a, Btn::Attack));
    let ground = last_move(&h.w, a);
    punch_with_id(&mut h.w, a, b, ground);
    h.step_recorded();
    assert_eq!((damage(&h.w, a), damage(&h.w, b)), (20.0, 55.0));
    assert_eq!(risk(&h.w, 0).moves.tricks, 0);
    assert!(h.w.fighter(b).hit.launch.as_ref().is_some_and(|l| l.vx > 0.0));
}

#[test]
fn pressure_cooker_resets_only_the_dealers_fuse_and_its_blast_cannot_pay_a_debt() {
    use mvs_sim::combat::hit::apply_direct_damage;

    let Some(mut h) = landed() else { return };
    let (a, b) = (h.fighter(0), h.fighter(1));
    h.w.fighter_mut(a).stats.damage = 17.0;
    h.w.fighter_mut(b).stats.damage = 70.0;
    pair(&mut h.w, "Chaos_PressureCooker", "Chaos_BuyNowPayLater");
    assert_eq!((damage(&h.w, a), damage(&h.w, b)), (0.0, 10.0));
    idle(&mut h, 299);
    apply_direct_damage(&mut h.w, b, 10.0, Some(a));
    assert_eq!((damage(&h.w, a), damage(&h.w, b)), (0.0, 20.0));
    h.step_recorded();
    assert_eq!((damage(&h.w, a), damage(&h.w, b)), (0.0, 60.0));
    assert!(h.w.fighter(b).hit.launch.as_ref().is_some_and(|l| l.vy > 0.0));
    assert_eq!(risk(&h.w, 0).timed.fuse_at, h.w.flow.tick + 299);
    assert_eq!(risk(&h.w, 1).timed.fuse_at, h.w.flow.tick + 300);
    change_to(&mut h.w, None);
    assert_eq!((damage(&h.w, a), damage(&h.w, b)), (14.0, 180.0));
}

#[test]
fn buy_now_pay_later_takes_a_last_payment_but_never_bills_a_new_life_or_a_lab_reset() {
    use mvs_sim::combat::hit::apply_direct_damage;
    use mvs_sim::world::{flow::respawn, wheel::wheel_reset};

    let Some(mut h) = landed() else { return };
    let (a, b) = (h.fighter(0), h.fighter(1));
    let loan = Some(at("Chaos_BuyNowPayLater"));
    h.w.fighter_mut(a).stats.damage = 17.0;
    change_to(&mut h.w, loan);
    assert_eq!(risk(&h.w, 1).timed.borrowed, 0.0);
    let saved = h.record();
    wheel_reset(&mut h.w);
    change_to(&mut h.w, None);
    assert_eq!(damage(&h.w, a), 0.0);
    let load = mvs_sim_trace::load_frame(&mut h.w, &h.book, &saved);
    assert!(!load.misses.iter().any(|m| m.contains("wheel")), "{:?}", load.misses);
    assert_eq!(risk(&h.w, 0).timed.debt, 17.0);
    let mut respawned = h.w.clone();
    respawn(&mut respawned, a);
    change_to(&mut respawned, None);
    assert_eq!(damage(&respawned, a), 0.0);
    apply_direct_damage(&mut h.w, b, 20.0, Some(a));
    change_to(&mut h.w, None);
    assert_eq!((damage(&h.w, a), damage(&h.w, b)), (0.0, 20.0));
}

#[test]
fn high_roller_rolls_independently_on_the_same_tick_and_repeats_after_rollback() {
    use mvs_sim::state::hash_of;

    let Some(mut h) = landed() else { return };
    let (a, b) = (h.fighter(0), h.fighter(1));
    // Seeking to before the rule starts must preserve this match's dice.
    let before = h.record();
    let mut straight = h.w.clone();
    change_to(&mut straight, Some(at("Chaos_HighRoller")));
    change_to(&mut h.w, Some(at("Chaos_PressureCooker")));
    let load = mvs_sim_trace::load_frame(&mut h.w, &h.book, &before);
    assert!(!load.misses.iter().any(|m| m.contains("wheel")), "{:?}", load.misses);
    change_to(&mut h.w, Some(at("Chaos_HighRoller")));
    assert_eq!(hash_of(&h.w.wheel), hash_of(&straight.wheel));
    idle(&mut h, 299);
    assert_eq!((risk(&h.w, 0).timed.face, risk(&h.w, 1).timed.face), (0, 0));
    let mut seen = [false; 6];
    let mut different = false;
    for _ in 0..32 {
        for f in [a, b] {
            h.w.fighter_mut(f).stats.damage = 60.0;
            h.w.fighter_mut(f).stats.clear_temp_health();
        }
        let mut replay = h.w.clone();
        h.step_recorded();
        replay.step(&[InputState::default(); 2]);
        assert_eq!(hash_of(&h.w), hash_of(&replay));
        different |= risk(&h.w, 0).timed.face != risk(&h.w, 1).timed.face;
        for (slot, f) in [a, b].into_iter().enumerate() {
            let roll = &risk(&h.w, slot).timed;
            assert_eq!(roll.roll_at, h.w.flow.tick + 300);
            assert!((1..=6).contains(&roll.face));
            let i = usize::try_from(roll.face - 1).unwrap();
            seen[i] = true;
            let grey = h.w.fighter(f).stats.temp_health.iter().map(|p| p.amount).sum::<Real>();
            assert_eq!(damage(&h.w, f), [100.0, 80.0, 70.0, 40.0, 20.0, 10.0][i]);
            assert_eq!(grey, if roll.face == 6 { 30.0 } else { 0.0 });
        }
        if different && seen == [true; 6] {
            return;
        }
        idle(&mut h, 299);
    }
    panic!("expected all faces and independent rolls in the seeded match, got {seen:?}, different {different}");
}
