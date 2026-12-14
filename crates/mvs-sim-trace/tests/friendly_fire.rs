//! The Friendly Fire rule (`MatchSetup::friendly_fire`, the build's PandaGameMode FriendlyFire on every fighter's
//! Comp_Actor_Destructible): a team mate's hit deals damage and knockback as an enemy's at the same place, the ally
//! rows and the char's HitAlly hook still run, the enemy rows do not, and the hit gives no attacker credit
//! (SetMostRecentAttacker refuses a team mate). A jab, a fighter's projectile, a spawned actor's box and a thrown item;
//! the ring-out's score; with no team mate (1v1, FreeForAll) and with the rule off nothing changes. On fresh Worlds;
//! without a store they check nothing.

use mvs_sim::actors::ActorRef;
use mvs_sim::actors::world_actor::{WorldActorState, actor_entry};
use mvs_sim::chars::superman::laser::spawn_damage;
use mvs_sim::chars::taz::dogpile::dogpile_of;
use mvs_sim::events::NotifyRef;
use mvs_sim::fighter::FighterId;
use mvs_sim::fighter::anim::montages::notify_of;
use mvs_sim::fighter::match_side::{Foreign, SpawnRequest};
use mvs_sim::input::NO_INPUT;
use mvs_sim::registry::entries::ActorHooks;
use mvs_sim::setup::{MatchPlayer, MatchSetup, TeamStyle};
use mvs_sim::{InputState, Real, World};
use mvs_sim_trace::harness::{self, Harness};

fn player(c: &str, team: u8) -> MatchPlayer {
    MatchPlayer { character: Some(c.to_owned()), team: Some(team), bot: false, ..MatchPlayer::default() }
}

fn setup(players: &[(&str, u8)], rule: bool) -> MatchSetup {
    let style = match players.len() {
        2 => TeamStyle::OneVsOne,
        4 if players.iter().filter(|p| p.1 == 0).count() == 2 => TeamStyle::TwoVsTwo,
        _ => TeamStyle::FreeForAll,
    };
    MatchSetup {
        players: players.iter().map(|&(c, t)| player(c, t)).collect(),
        team_style: style,
        friendly_fire: rule,
        ..MatchSetup::default()
    }
}

/// A fresh World of these players, landed.
fn fresh(players: &[(&str, u8)], rule: bool) -> Option<Harness> {
    landed(setup(players, rule))
}

/// [`fresh`] with the items on (the Random Items mutator: the World has the items' data; no flow, so no drop).
fn fresh_items(players: &[(&str, u8)], rule: bool) -> Option<Harness> {
    let mut s = setup(players, rule);
    s.mutators.push("Mutator_RandomItemSpawns".to_owned());
    landed(s)
}

fn landed(s: MatchSetup) -> Option<Harness> {
    let mut h = harness::fresh(&s, 1)?;
    let none = vec![NO_INPUT; s.players.len()];
    for _ in 0..90 {
        h.step(&none);
    }
    Some(h)
}

/// Puts the fighter `f` at `(x, y)`, at rest.
fn put(w: &mut World, f: FighterId, x: Real, y: Real) {
    let b = &mut w.fighter_mut(f).body;
    (b.x, b.prev_x, b.y, b.prev_y) = (x, x, y, y);
}

/// Each fighter `n` of `place` put `d` in front of fighter 0 (a negative `d`: behind him), then 20 still ticks.
fn arrange(h: &mut Harness, place: &[(usize, Real)]) {
    let a = h.fighter(0);
    let side = h.w.fighter(a).body.facing_dir;
    let (ax, ay) = (h.w.fighter(a).body.x, h.w.fighter(a).body.y);
    for &(n, d) in place {
        let f = h.fighter(n);
        put(&mut h.w, f, ax + side * d, ay);
    }
    let none = vec![NO_INPUT; h.w.players.len()];
    for _ in 0..20 {
        h.step(&none);
    }
}

/// Fighter `by` presses `press` for 4 ticks; then `ticks` ticks in all.
fn press(h: &mut Harness, by: usize, press: InputState, ticks: usize) {
    for t in 0..ticks {
        let mut i = vec![NO_INPUT; h.w.players.len()];
        if t < 4 {
            i[by] = press;
        }
        h.step(&i);
    }
}

fn jab() -> InputState {
    InputState { attack: true, ..NO_INPUT }
}

/// The fighter `n`'s damage, place and buffs.
fn state_of(h: &Harness, n: usize) -> (Real, Real, Real, Vec<String>) {
    let f = h.w.fighter(h.fighter(n));
    let bs = f.buffs.buffs.iter().map(|b| h.w.names.str(b.cls).to_owned()).collect();
    (f.stats.damage, f.body.x, f.body.y, bs)
}

/// A 2v2 (`who` and a Shaggy against two Shaggys) with fighter 1 `dist` in front of `who` (the team mate, or with
/// `swap` an opponent: the teams of fighters 1 and 2 swapped), the others far behind; `who` presses `p`.
fn hit_run(who: &str, p: InputState, dist: Real, swap: bool, rule: bool, ticks: usize) -> Option<Harness> {
    let (t1, t2) = if swap { (1, 0) } else { (0, 1) };
    let mut h = fresh(&[(who, 0), ("shaggy", t1), ("shaggy", t2), ("shaggy", 1)], rule)?;
    arrange(&mut h, &[(1, dist), (2, -900.0), (3, -1100.0)]);
    press(&mut h, 0, p, ticks);
    Some(h)
}

/// A jab on a team mate under the rule: the damage and the launch of a jab on an opponent at the same place; no
/// attacker credit (no most recent attacker, no assist); without the rule no damage.
#[test]
fn a_jab_hits_a_team_mate_as_an_opponent() {
    let Some(mate) = hit_run("shaggy", jab(), 150.0, false, true, 40) else { return };
    let Some(foe) = hit_run("shaggy", jab(), 150.0, true, true, 40) else { return };
    let Some(off) = hit_run("shaggy", jab(), 150.0, false, false, 40) else { return };
    let (md, mx, my, _) = state_of(&mate, 1);
    let (fd, fx, fy, _) = state_of(&foe, 1);
    assert!(fd > 0.0, "the jab hits the opponent");
    assert_eq!((md, mx, my), (fd, fx, fy), "the team mate's damage and place as the opponent's");
    let m = mate.w.fighter(mate.fighter(1));
    assert_eq!(m.attackers.most_recent_attacker, None, "no attacker credit for a team mate's hit");
    assert_eq!(m.attackers.assist_attacker, None, "no assist for a team mate's hit");
    let f = foe.w.fighter(foe.fighter(1));
    assert_eq!(f.attackers.most_recent_attacker, Some(foe.fighter(0)), "the opponent's credit");
    assert_eq!(state_of(&off, 1).0, 0.0, "without the rule the team mate takes no damage");
}

/// Fighter 0's press `p` on a team mate `dist` in front, under the rule, and on an opponent there: the damage each
/// took.
fn mate_and_foe(who: &str, p: InputState, dist: Real, ticks: usize) -> Option<(Real, Real, Real)> {
    let on = hit_run(who, p, dist, false, true, ticks)?;
    let foe = hit_run(who, p, dist, true, true, ticks)?;
    let off = hit_run(who, p, dist, false, false, ticks)?;
    Some((state_of(&on, 1).0, state_of(&foe, 1).0, state_of(&off, 1).0))
}

/// A fighter's projectile (Stripe's neutral special) hits a team mate under the rule as the opponent at the same
/// place; without the rule it passes him.
#[test]
fn a_projectile_hits_a_team_mate() {
    let special = InputState { special: true, ..NO_INPUT };
    let Some((mate, foe, off)) = mate_and_foe("stripe", special, 450.0, 120) else { return };
    assert!(foe > 0.0, "the shot hits the opponent");
    assert_eq!(mate, foe, "the team mate's damage as the opponent's");
    assert_eq!(off, 0.0, "without the rule the shot passes the team mate");
}

/// A hit on a team mate makes him no attacker's: a bounce (BFBounce's gate @303-656 needs MostRecentAttackerActor or
/// MostRecentFriendlyFire, and SetMostRecentAttacker refuses a team mate @1208) does not happen. Marvin's neutral
/// special at 300 bounces the opponent (1 damage) and not the team mate.
#[test]
fn a_team_mates_hit_does_not_bounce() {
    let special = InputState { special: true, ..NO_INPUT };
    let Some((mate, foe, _)) = mate_and_foe("marvin", special, 300.0, 120) else { return };
    assert!(mate > 0.0, "the special hits the team mate");
    assert_eq!(foe, mate + 1.0, "the opponent takes the bounce's damage too");
}

/// The spawn of a world actor class by `f` from `montage`'s notify whose props name the class.
fn world_actor(w: &mut World, f: FighterId, cls: &str, montage: &str) -> mvs_sim::actors::ActorId {
    let m = w.lit(montage);
    let short = cls.trim_end_matches("_C");
    let n = (0..64)
        .map(|index| NotifyRef { montage: m, index })
        .find(|&n| notify_of(w, f, n).is_some_and(|x| format!("{:?}", x.p).contains(short)))
        .unwrap_or_else(|| panic!("{montage} has a notify that spawns {cls}"));
    let r = SpawnRequest {
        cls: w.lit(cls),
        n,
        attack_id: w.fighter(f).decay.attack_count,
        foreign: Foreign::None,
        copy: None,
        charge: None,
        aim: None,
        props: None,
        instigator: None,
        origin: None,
    };
    mvs_sim::world::spawning::spawn_world_actor(w, f, &r).unwrap_or_else(|| panic!("{cls} spawns"))
}

/// The kind's `hits` pass of the world actor `id`.
fn run_hits(w: &mut World, id: mvs_sim::actors::ActorId) {
    let e = actor_entry(w, ActorRef::Actor(id)).expect("the actor's entry");
    let ActorHooks::World(k) = &e.hooks else { panic!("a world actor kind") };
    (k.hits.expect("a hits hook"))(w, id);
}

/// A spawned actor's box (Superman's ground laser, Taz's dogpile) on a team mate under the rule: he takes the damage
/// the opponent on the same spot takes; the owner on the spot takes none; without the rule the mate takes none.
#[test]
fn a_spawned_actors_box_hits_a_team_mate() {
    for (who, cls, montage) in [
        ("superman", "SupermanGroundLazer_C", "Superman_GroundLazer_Montage"),
        ("taz", "C015Dogpile_C", "C015_Up_Special_Ground_Montage2"),
    ] {
        let mut off_foe = 0.0;
        for rule in [false, true] {
            let Some(mut h) = fresh(&[(who, 0), ("shaggy", 0), ("shaggy", 1)], rule) else { return };
            let (s, mate, foe) = (h.fighter(0), h.fighter(1), h.fighter(2));
            let w = &mut h.w;
            let id = if who == "superman" {
                let sweep = world_actor(w, s, cls, montage);
                let (x, y) = (w.fighter(s).body.x, w.fighter(s).body.y);
                spawn_damage(w, sweep, x, y).expect("the damage actor spawns")
            } else {
                world_actor(w, s, cls, montage)
            };
            let (x, y) = (w.fighter(mate).body.x, w.fighter(mate).body.y);
            put(w, foe, x, y);
            put(w, s, x, y);
            match &mut w.actors.actors.get_mut(id).expect("the actor").state {
                WorldActorState::LaserDamage(d) => (d.x, d.y, d.hit_on) = (x, y + 100.0, true),
                WorldActorState::Dogpile(d) => (d.x, d.y, d.hit_on) = (x, y + 100.0, true),
                _ => unreachable!("a laser or a cloud"),
            }
            let dmg = |w: &World| [s, mate, foe].map(|f| w.fighter(f).stats.damage);
            let d0 = dmg(w);
            run_hits(w, id);
            let d1 = dmg(w);
            let [own, m, e] = [0, 1, 2].map(|i| d1[i] - d0[i]);
            assert!(e > 0.0, "{cls}: the opponent on the spot is hit");
            assert_eq!(own, 0.0, "{cls}: the owner is never hit by his own box");
            if rule {
                // the team mate's hit comes first: the opponent's is the second of the attack (its decay), so the
                // team mate's damage is the opponent's without the rule
                assert_eq!(m, off_foe, "{cls}: the team mate takes the opponent's damage");
            } else {
                assert_eq!(m, 0.0, "{cls}: without the rule the team mate takes none");
                off_foe = e;
            }
            if who == "taz" {
                let listed = dogpile_of(w, id).expect("the cloud").hit_set.contains(&w.fighter(mate).id);
                assert!(listed, "{cls}: the team mate in the HitEachActorOnlyOnce set");
            }
        }
    }
}

/// An item of `cls` the stage dropped at the feet of fighter 0, thrown by him at a team mate 450 in front: the team
/// mate's damage and most recent attacker.
fn thrown_at_mate(cls: &str, rule: bool) -> Option<(Real, Option<FighterId>, bool)> {
    let mut h = fresh_items(&[("superman", 0), ("shaggy", 0), ("shaggy", 1)], rule)?;
    arrange(&mut h, &[(1, 450.0), (2, -1000.0)]);
    let a = h.fighter(0);
    let (ax, ay) = (h.w.fighter(a).body.x, h.w.fighter(a).body.y);
    let side = h.w.fighter(a).body.facing_dir;
    let name = h.w.names.get(cls).unwrap_or_else(|| panic!("{cls}'s name"));
    let src = mvs_sim::world::items::resolve_def(&h.w, None, cls).unwrap_or_else(|| panic!("{cls}'s data"));
    let it = mvs_sim::world::items::spawn_world_item(&mut h.w, name, src, ax, ay + 20.0).expect("the item spawns");
    press(&mut h, 0, NO_INPUT, 20);
    let mut held = false;
    for t in 0..60 {
        let i = if t < 2 { jab() } else { NO_INPUT };
        h.step(&[i, NO_INPUT, NO_INPUT]);
        held |= h.w.fighter(a).items.held_item == Some(it);
    }
    press(&mut h, 0, InputState { attack: true, x: side, ..NO_INPUT }, 120);
    let m = h.w.fighter(h.fighter(1));
    Some((m.stats.damage, m.attackers.most_recent_attacker, held))
}

/// A thrown item hits a team mate under the rule (the flag is the victim fighter's), with no attacker credit;
/// without the rule it passes him.
#[test]
fn a_thrown_item_hits_a_team_mate() {
    let Some((on, by, held)) = thrown_at_mate("Item_Rock_C", true) else { return };
    assert!(held, "the rock picked up");
    assert!(on > 0.0, "the rock hits the team mate under the rule");
    assert_eq!(by, None, "no attacker credit");
    let Some((off, _, _)) = thrown_at_mate("Item_Rock_C", false) else { return };
    assert_eq!(off, 0.0, "without the rule the rock passes the team mate");
}

/// Every move of `who` on a team mate 150 in front: the buffs the team mate gained, per move.
fn gained(who: &str, rule: bool) -> Option<Vec<Vec<String>>> {
    let i = || NO_INPUT;
    let mut out = Vec::new();
    for p in [
        InputState { attack: true, ..i() },
        InputState { attack: true, x: 1.0, ..i() },
        InputState { attack: true, y: 1.0, ..i() },
        InputState { attack: true, y: -1.0, ..i() },
        InputState { special: true, ..i() },
        InputState { special: true, x: 1.0, ..i() },
        InputState { special: true, y: 1.0, ..i() },
        InputState { special: true, y: -1.0, ..i() },
    ] {
        let mut h = fresh(&[(who, 0), ("shaggy", 0), ("shaggy", 1), ("shaggy", 1)], rule)?;
        arrange(&mut h, &[(1, 150.0), (2, -900.0), (3, -1100.0)]);
        let had = state_of(&h, 1).3;
        let side = h.w.fighter(h.fighter(0)).body.facing_dir;
        let p = InputState { x: p.x * side, ..p };
        let mut got: Vec<String> = Vec::new();
        for t in 0..120 {
            let mut inp = [NO_INPUT; 4];
            if t < 4 {
                inp[0] = p;
            }
            h.step(&inp);
            for b in state_of(&h, 1).3 {
                if !had.contains(&b) && !got.contains(&b) {
                    got.push(b);
                }
            }
        }
        out.push(got);
    }
    Some(out)
}

/// The ally rows still apply under the rule: each buff a move of these fighters gives the team mate without the rule
/// it gives him under it too (the hit's own rows: ApplyBuffAlly @5931-6835 reads the raw team).
#[test]
fn the_ally_rows_still_apply() {
    for who in ["steven", "wonderwoman", "velma", "bugs"] {
        let Some(off) = gained(who, false) else { return };
        let Some(on) = gained(who, true) else { return };
        let (all_off, all_on): (Vec<&String>, Vec<&String>) =
            (off.iter().flatten().collect(), on.iter().flatten().collect());
        assert!(!all_off.is_empty(), "{who}: a move buffs the team mate");
        let lost: Vec<&&String> = all_off.iter().filter(|b| !all_on.contains(b)).collect();
        assert!(lost.is_empty(), "{who}: ally buffs lost under the rule: {lost:?}");
    }
}

/// The enemy rows do not apply to a team mate: Taz's side attack gives the opponent buffs and the team mate hit under
/// the rule none of them; Taz's HitAlly hook (OnAllyHit) fires. (His tornado takes a team mate in front along, the
/// class's own raw team test, CheckForAllyInFront: no hit.)
#[test]
fn the_enemy_rows_spare_a_team_mate() {
    {
        let p = InputState { attack: true, x: 1.0, ..NO_INPUT };
        let run = |swap: bool| -> Option<(Harness, Vec<String>, bool)> {
            let mut h = fresh(&[("taz", 0), ("shaggy", if swap { 1 } else { 0 }), ("shaggy", 0), ("shaggy", 1)], true)?;
            arrange(&mut h, &[(1, 450.0), (2, -900.0), (3, -1100.0)]);
            let had = state_of(&h, 1).3;
            let side = h.w.fighter(h.fighter(0)).body.facing_dir;
            let p = InputState { x: p.x * side, ..p };
            let mut got = Vec::new();
            let mut hook = false;
            for t in 0..150 {
                let mut inp = [NO_INPUT; 4];
                if t < 4 {
                    inp[0] = p;
                }
                h.step(&inp);
                for b in state_of(&h, 1).3 {
                    if !had.contains(&b) && !got.contains(&b) {
                        got.push(b);
                    }
                }
                hook |= mvs_sim::chars::taz::taz(&h.w, h.fighter(0)).hit_ally;
            }
            Some((h, got, hook))
        };
        let Some((foe_h, foe, _)) = run(true) else { return };
        let Some((mate_h, mate, hook)) = run(false) else { return };
        assert!(state_of(&foe_h, 1).0 > 0.0, "{p:?}: the move hits the opponent");
        assert!(state_of(&mate_h, 1).0 > 0.0, "{p:?}: the move hits the team mate under the rule");
        assert!(!foe.is_empty(), "{p:?}: the opponent gained a buff");
        let leaked: Vec<&String> = mate.iter().filter(|b| foe.contains(b)).collect();
        assert!(leaked.is_empty(), "{p:?}: enemy rows on the team mate: {leaked:?}");
        assert!(hook, "{p:?}: Taz's HitAlly hook fired");
    }
}

/// The ring-out's score in a 2v2 (fighters 0 and 1 against 2 and 3): fighter 2 hit by the opponent 0, then by his team
/// mate 3, rings out: 0 has the ring-out and 3 neither it nor an assist; hit by his team mate alone, rings out: the
/// other team scores and nobody has the ring-out.
#[test]
fn a_team_mates_hit_gives_no_ring_out_credit() {
    for by_foe in [true, false] {
        let Some(mut h) = fresh(&[("shaggy", 0), ("shaggy", 0), ("shaggy", 1), ("shaggy", 1)], true) else { return };
        let (p1, p3, p4) = (h.fighter(0), h.fighter(2), h.fighter(3));
        // fighter 2 in front of fighter 0, his team mate 3 behind him
        arrange(&mut h, &[(1, -1100.0), (2, 150.0), (3, 300.0)]);
        if by_foe {
            press(&mut h, 0, jab(), 40);
            assert_eq!(h.w.fighter(p3).attackers.most_recent_attacker, Some(p1), "the opponent's jab");
            press(&mut h, 0, NO_INPUT, 40);
        }
        // a side attack of 3's toward 2
        let d0 = h.w.fighter(p3).stats.damage;
        let toward = if h.w.fighter(p3).body.x < h.w.fighter(p4).body.x { -1.0 } else { 1.0 };
        press(&mut h, 3, InputState { attack: true, x: toward, ..NO_INPUT }, 40);
        assert!(h.w.fighter(p3).stats.damage > d0, "the team mate's side attack hits");
        let by = h.w.fighter(p3).attackers.most_recent_attacker;
        assert_eq!(by, if by_foe { Some(p1) } else { None }, "the team mate's hit is no attacker");
        let k0 = h.w.flow.team_knockouts.clone();
        mvs_sim::world::flow::score_ring_out(&mut h.w, p3);
        let k1 = h.w.flow.team_knockouts.clone();
        let (s1, s4) = (&h.w.fighter(p1).stats, &h.w.fighter(p4).stats);
        assert_eq!((s4.ring_outs, s4.assists), (0, 0), "the team mate has no ring-out and no assist");
        assert_eq!(s1.ring_outs, i32::from(by_foe), "the opponent's ring-out");
        if h.w.flow.stocks.is_none() {
            assert!(k1[0] > k0[0] && k1[1] == k0[1], "fighter 0's team scores ({k0:?} -> {k1:?})");
        }
    }
}

/// Fields of a record that are the setup's own and not the fighters' play.
fn first_diff(a: &[mvs_trace::Frame], b: &[mvs_trace::Frame]) -> Option<String> {
    for (t, (x, y)) in a.iter().zip(b).enumerate() {
        let d = mvs_trace::diff_frames(x, y);
        if let Some(d) = d.first() {
            return Some(format!("tick {t} {}: {} -> {}", d.path, d.expected, d.actual));
        }
    }
    None
}

/// With no team mate (a 1v1, a FreeForAll of three) the rule changes nothing: a jab and a special, near, the same
/// record every tick on and off.
#[test]
fn with_no_team_mate_the_rule_changes_nothing() {
    for players in [&[("shaggy", 0u8), ("superman", 1)][..], &[("shaggy", 0), ("superman", 1), ("marvin", 2)][..]] {
        for p in [jab(), InputState { special: true, ..NO_INPUT }] {
            let run = |rule: bool| -> Option<Vec<mvs_trace::Frame>> {
                let mut h = fresh(players, rule)?;
                let place: Vec<(usize, Real)> = (1..players.len()).map(|n| (n, 150.0 * n as Real)).collect();
                arrange(&mut h, &place);
                let mut out = Vec::new();
                for t in 0..120 {
                    let mut i = vec![NO_INPUT; players.len()];
                    if t < 4 {
                        i[0] = p;
                    }
                    h.step(&i);
                    out.push(h.record());
                }
                Some(out)
            };
            let Some(off) = run(false) else { return };
            let Some(on) = run(true) else { return };
            assert_eq!(first_diff(&off, &on), None, "{} players, {p:?}: the rule changed the record", players.len());
        }
    }
}
