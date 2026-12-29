//! Iron Giant's temp health packs, their order in Comp_Armor and the signals to his DamageReflect buff.

use mvs_sim::combat::buffs::{BuffExt, buff_signal};
use mvs_sim::input::NO_INPUT;
use mvs_sim::names::Name;
use mvs_sim::registry::signals::{BuffSignal, BuffSignalArg};
use mvs_sim::setup::{INPUT_OPEN_TICKS, MatchPlayer, MatchSetup, Rules, TeamStyle};
use mvs_sim::snapshot::SnapshotRing;
use mvs_sim::state::hash_of;
use mvs_sim::world::World;
use mvs_sim_trace::harness;

const MATCH: &str = "irongiant-irongiant";

/// The DamageReflect buffs that list `n` temp health types: the fighter's place in the record, the buff's in its list,
/// the types and whether it holds the Thorns.
fn reflects(w: &World, n: usize) -> Vec<(usize, usize, Vec<Name>, bool)> {
    let mut out = Vec::new();
    for (i, &f) in w.pawns.as_ref().unwrap_or(&w.players).iter().enumerate() {
        for (k, b) in w.fighter(f).buffs.buffs.iter().enumerate() {
            if let BuffExt::DamageReflect(e) = &b.ext {
                let types = e.types.clone().unwrap_or_default();
                if types.len() == n {
                    out.push((i, k, types, e.thorns.is_some()));
                }
            }
        }
    }
    out
}

/// The signals of the adds that bring a buff to `n` types, one per type the match adds in that frame, sent on the
/// frame before it: the buff's extension is the trace's next frame's.
fn add_matches(n: usize, thorns: bool) {
    let Some(h) = harness::at_baseline_where(MATCH, 0, |w| !reflects(w, n).is_empty()) else { return };
    let at = h.frame_index();
    let (i, k, types, _) = reflects(&h.w, n).remove(0);
    let packs: Vec<String> = types.iter().map(|&t| h.w.names.str(t).to_owned()).collect();

    let mut h = harness::at_baseline(MATCH, at - 1).expect("the match loaded above");
    let f = h.fighter(i);
    let had = (0..n).find(|&m| reflects(&h.w, m).iter().any(|r| (r.0, r.1) == (i, k))).expect("the buff before");
    for (m, pack) in packs.iter().enumerate().skip(had) {
        let id = h.w.names.get(pack).expect("the pack's name is in the data");
        buff_signal(&mut h.w, f, BuffSignal::TempHealthAdded, BuffSignalArg { pack: Some(id), ..Default::default() });
        let got = reflects(&h.w, m + 1);
        let want = (i, k, m == 0 || thorns);
        assert!(got.iter().any(|r| (r.0, r.1, r.3) == want), "{pack} at {at}: {got:?}");
    }
    let path = format!("world.fighters[{i}].buffs[{k}].ext");
    let d: Vec<String> = mvs_trace::diff_frames(&h.recorded(at), &h.record())
        .into_iter()
        .filter(|d| d.path.starts_with(&path))
        .map(|d| format!("{}: trace {} | test {}", d.path, d.expected, d.actual))
        .collect();
    assert!(d.is_empty(), "{packs:?} at {at}:\n{}", d.join("\n"));
}

/// TempHealthAdded of the first type on a teammate with the marker: Buff_Thorns spawned and kept (`thorns`), the type
/// listed.
#[test]
fn damage_reflect_adds() {
    add_matches(1, true);
}

/// The second type adds a stack and `thorns` goes none (the build's out parameter).
#[test]
fn damage_reflect_stacks() {
    add_matches(2, false);
}

fn bolt_match() -> Option<harness::Harness> {
    let player = |character: &str, team| MatchPlayer {
        character: Some(character.into()),
        team: Some(team),
        ..MatchPlayer::default()
    };
    let mut lebron = player("lebron", 1);
    lebron.perks.push("Perk_C016_KeepPossession".into());
    let setup = MatchSetup {
        players: vec![player("harley", 0), lebron, player("jake", 0), player("irongiant", 1)],
        team_style: TeamStyle::TwoVsTwo,
        rules: Some(Rules { knockouts_to_win: 4.0, duration: 420.0, stocks: false }),
        flow: true,
        local_play: true,
        allow_hazards: true,
        ..MatchSetup::default()
    };
    harness::fresh_on(&setup, 2802160, "m011")
}

/// LeBron catches his ball at 218. If the burst has expired, the ball takes slot zero. Harley's first
/// jab uses up the ball pack and the bolt pack expires before her second jab. A later burst leaves
/// both slots occupied at the catch, so the first jab spends the bolt and the ball covers the second.
#[test]
fn a_catch_after_the_burst_expires_spends_the_ball_before_the_bolt() {
    let Some(mut h) = bolt_match() else { return };
    for _ in 1..INPUT_OPEN_TICKS {
        h.step(&[NO_INPUT; 4]);
    }
    let lb = h.fighter(1);
    let mut ring = SnapshotRing::new(2, &h.w);
    ring.save(0, &h.w);
    for (burst, left, damage) in [(30, "IGBoltTempHealth", 3.0), (45, "BasketBallTempHealth", 0.0)] {
        assert!(ring.load(0, &mut h.w));
        for t in 0..=211 {
            let mut input = [NO_INPUT; 4];
            if t < 15 || (166..176).contains(&t) {
                input[1].x = -1.0;
            }
            if t == 122 {
                input[1].y = -1.0;
                input[1].special = true;
            }
            input[3].special = t == burst;
            if (130..165).contains(&t) {
                input[3].x = -1.0;
            }
            if t >= 190 {
                input[0].x = 1.0;
            }
            h.w.events.clear();
            h.step(&input);
        }
        ring.save(211, &h.w);
        let finish = |w: &mut World| {
            let mut catch = 0;
            for t in 212..=386 {
                let mut input = [NO_INPUT; 4];
                input[0].attack = t == 257 || t == 374;
                if t <= 220 || input[0].attack {
                    input[0].x = 1.0;
                }
                w.events.clear();
                w.step(&input);
                let stats = &w.fighter(lb).stats;
                if t == 218 {
                    catch = hash_of(stats);
                    assert!(stats.temp_health.iter().any(|p| w.names.str(p.kind) == "BasketBallTempHealth"));
                } else if t == 269 {
                    assert_eq!(stats.damage, 0.0);
                    assert_eq!(stats.temp_health.len(), 1);
                    assert_eq!(w.names.str(stats.temp_health[0].kind), left);
                } else if t == 332 {
                    assert_eq!(stats.temp_health.is_empty(), burst == 30);
                }
            }
            assert_eq!(w.fighter(lb).stats.damage, damage);
            (catch, hash_of(w))
        };
        let straight = finish(&mut h.w);
        assert!(ring.load(211, &mut h.w));
        assert_eq!(finish(&mut h.w), straight);
    }
}

#[test]
fn temp_health_free_slots_survive_a_trace_even_after_full_depletion() {
    use mvs_sim::combat::defense::{absorb_temp_health, add_temp_health_pack, remove_temp_health_pack};

    let Some(mut h) = bolt_match() else { return };
    h.step(&[NO_INPUT; 4]);
    let f = h.fighter(1);
    let [a, b, c] =
        [mvs_sim::name!("C017_AllyBurst"), mvs_sim::name!("IGBoltTempHealth"), mvs_sim::name!("BasketBallTempHealth")];
    let add = |w: &mut World, kind| add_temp_health_pack(w, f, kind, 3.0, true, 0.0);
    let order = |w: &World| w.fighter(f).stats.temp_health.iter().map(|p| p.kind).collect::<Vec<_>>();
    let dense = hash_of(&h.w.fighter(f).stats);
    add(&mut h.w, a);
    assert_eq!(absorb_temp_health(&mut h.w, f, 3.0), 0.0);
    assert_eq!(hash_of(&h.w.fighter(f).stats), dense, "a lone spent pack leaves no gap");

    for kind in [a, b, c] {
        add(&mut h.w, kind);
    }
    remove_temp_health_pack(&mut h.w, f, a);
    remove_temp_health_pack(&mut h.w, f, c);
    let added = h.w.fighter(f).stats.temp_health[0].added;
    h.step(&[NO_INPUT; 4]);
    assert_eq!(absorb_temp_health(&mut h.w, f, 1.0), 0.0);
    assert_eq!(h.w.fighter(f).stats.temp_health[0].added, added);
    add_temp_health_pack(&mut h.w, f, b, 1.0, false, 0.0);
    assert_eq!(h.w.fighter(f).stats.temp_health[0].amount, 3.0);
    let saved = hash_of(&h.w.fighter(f).stats);
    let frame = h.record();
    h.w.fighter_mut(f).stats.temp_health_free.clear();
    assert_ne!(hash_of(&h.w.fighter(f).stats), saved);
    let load = mvs_sim_trace::load_frame(&mut h.w, &h.book, &frame);
    assert!(!load.misses.iter().any(|m| m.contains("tempHealth")), "{:?}", load.misses);
    assert_eq!(hash_of(&h.w.fighter(f).stats), saved);
    add(&mut h.w, a);
    add(&mut h.w, c);
    assert_eq!(order(&h.w), [c, b, a]);

    assert_eq!(absorb_temp_health(&mut h.w, f, 10.0), 1.0);
    let empty = h.record();
    h.w.fighter_mut(f).stats.clear_temp_health();
    let load = mvs_sim_trace::load_frame(&mut h.w, &h.book, &empty);
    assert!(!load.misses.iter().any(|m| m.contains("tempHealth")), "{:?}", load.misses);
    for kind in [a, b, c] {
        add(&mut h.w, kind);
    }
    assert_eq!(order(&h.w), [c, b, a]);
    remove_temp_health_pack(&mut h.w, f, b);
    mvs_sim::fighter::match_side::reset_for_respawn(&mut h.w, f);
    assert!(order(&h.w).is_empty());
    assert!(h.w.fighter(f).stats.temp_health_free.is_empty());
}
