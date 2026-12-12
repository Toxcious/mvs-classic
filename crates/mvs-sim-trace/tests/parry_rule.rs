//! The port's own Parry (`mvs_sim::combat::parry`), on all match from the set-up's `parry` (the Parry row): a
//! neutral dodge early enough parries a jab, which stuns the attacker, or sends back a projectile reflects may take;
//! without the rule the same dodge only dodges.

use mvs_sim::fighter::{FighterId, in_hitstun};
use mvs_sim::setup::{MatchPlayer, MatchSetup, Rules};
use mvs_sim::{InputState, Real};
use mvs_sim_trace::harness::{self, Harness};

fn player(ch: &str) -> MatchPlayer {
    MatchPlayer { bot: false, character: Some(ch.to_owned()), ..MatchPlayer::default() }
}

/// A 1v1 with Parry on (or off), its fighters landed and face to face, the second `gap` to the first's right.
fn facing(parry: bool, gap: Real) -> Option<Harness> {
    facing_vs(parry, gap, "shaggy")
}

/// `facing` with `thrower` as the second fighter.
fn facing_vs(parry: bool, gap: Real, thrower: &str) -> Option<Harness> {
    let s = MatchSetup {
        players: vec![player("superman"), player(thrower)],
        rules: Some(Rules { knockouts_to_win: 99.0, duration: 420.0, stocks: false }),
        parry,
        ..MatchSetup::default()
    };
    let mut h = harness::fresh(&s, 11)?;
    idle(&mut h, 120);
    let (a, b) = (h.fighter(0), h.fighter(1));
    let x = h.w.fighter(a).body.x;
    h.w.fighter_mut(b).body.x = x + gap;
    h.w.fighter_mut(a).body.facing_dir = 1.0;
    h.w.fighter_mut(b).body.facing_dir = -1.0;
    idle(&mut h, 30);
    Some(h)
}

fn idle(h: &mut Harness, n: usize) {
    for _ in 0..n {
        h.step(&[InputState::default(); 2]);
    }
}

/// What a jab of the second fighter at the first, who dodges `lead` ticks after the press, comes to.
struct Exchange {
    parried: bool,
    stunned: bool,
    dodged: bool,
    damage: [Real; 2],
    /// The parrier's events seen: a PARRIED, a DODGED, its flash; the attacker's: a stun bar, then its hide.
    seen: [bool; 5],
}

/// Which of the parrier's PARRIED, DODGED and flash and the attacker's stun bar and its hide `w`'s events hold.
fn seen(w: &mvs_sim::World, a: FighterId, b: FighterId) -> [bool; 5] {
    use mvs_sim::Event;
    use mvs_sim::events::PopKind;
    let (ia, ib) = (w.fighter(a).id, w.fighter(b).id);
    let all = || w.events.iter().chain(w.fighters.iter().flat_map(|(_, f)| f.events.iter()));
    [
        all().any(|e| matches!(e, Event::PopText { fighter, kind: PopKind::Parried, .. } if *fighter == ia)),
        all().any(|e| matches!(e, Event::PopText { fighter, kind: PopKind::Dodged, .. } if *fighter == ia)),
        all().any(|e| matches!(e, Event::ParryFx { fighter } if *fighter == ia)),
        all().any(|e| matches!(e, Event::StruggleUi { fighter, time_left, .. } if *fighter == ib && *time_left > 0.5)),
        all().any(|e| matches!(e, Event::StruggleUi { fighter, time_left, .. } if *fighter == ib && *time_left == 0.0)),
    ]
}

fn exchange(parry: bool, lead: usize) -> Option<Exchange> {
    let mut h = facing(parry, 110.0)?;
    let (a, b): (FighterId, FighterId) = (h.fighter(0), h.fighter(1));
    let d0 = [h.w.fighter(a).stats.damage, h.w.fighter(b).stats.damage];
    let (mut parried, mut stunned, mut dodged) = (false, false, false);
    let mut seen_any = [false; 5];
    for t in 0..90 {
        let mut i = [InputState::default(); 2];
        i[1].attack = t == 0;
        i[0].dodge = t == lead;
        h.step(&i);
        let p = &h.w.fighter(a).evade.parry;
        parried |= p.free_tick.is_some();
        stunned |= in_hitstun(&h.w, b);
        dodged |= h.w.fighter(a).evade.dodged_successfully;
        for (k, v) in seen(&h.w, a, b).into_iter().enumerate() {
            seen_any[k] |= v;
        }
    }
    let damage = [h.w.fighter(a).stats.damage - d0[0], h.w.fighter(b).stats.damage - d0[1]];
    Some(Exchange { parried, stunned, dodged, damage, seen: seen_any })
}

#[test]
fn a_neutral_dodge_early_in_its_window_parries_a_jab_and_stuns_the_attacker() {
    if facing(true, 110.0).is_none() {
        return;
    }
    let mut leads = Vec::new();
    for lead in 0..20 {
        let e = exchange(true, lead).expect("a match");
        if e.parried {
            assert!(e.stunned, "the attacker is stunned (dodge {lead} ticks after the jab)");
            assert_eq!(e.damage, [0.0, 0.0], "a parry deals no damage");
            assert_eq!(
                e.seen,
                [true, false, true, true, true],
                "PARRIED, no DODGED, the flash, the stun bar and its hide ({lead})"
            );
            leads.push(lead);
        }
    }
    assert!(!leads.is_empty(), "some dodge parries the jab");
    // The window is six ticks long: a few leads parry, not all of them.
    assert!(leads.len() <= 6, "parried at leads {leads:?}");
    // Without the rule the same dodges only dodge.
    for &lead in &leads {
        let e = exchange(false, lead).expect("a match");
        assert!(e.dodged && !e.parried && !e.stunned, "rule off, lead {lead}: a plain dodge");
        assert_eq!(e.seen, [false, true, false, false, false], "rule off, lead {lead}: DODGED alone");
    }
}

/// A jab parried at the dodge `lead`, the parrier turned to `facing` through the attacker's freeze and, with `hit`,
/// an enemy's hit of no knockback landed on the attacker in the freeze: the attacker's first speed along x after the
/// freeze and its ticks in hitstun.
fn popped(lead: usize, facing: Real, hit: bool) -> Option<(Real, usize)> {
    use mvs_sim::actors::ActorRef;
    use mvs_sim::combat::HitPacket;
    use mvs_sim::fighter::moves::V2;
    let mut h = facing_pair()?;
    let (a, b): (FighterId, FighterId) = (h.fighter(0), h.fighter(1));
    let (mut vx, mut stun, mut hit_done) = (0.0, 0, false);
    for t in 0..120 {
        let mut i = [InputState::default(); 2];
        i[1].attack = t == 0;
        i[0].dodge = t == lead;
        h.step(&i);
        if h.w.fighter(b).evade.parry.pop.is_some() {
            h.w.fighter_mut(a).body.facing_dir = facing;
            if hit && !hit_done {
                hit_done = true;
                let p = HitPacket { damage: Some(1.0), base_knock_back: Some(0.0), ..HitPacket::default() };
                let at = V2 { x: h.w.fighter(b).body.x, y: h.w.fighter(b).body.y };
                let dir = V2 { x: 1.0, y: 0.0 };
                mvs_sim::combat::hits::apply_level_hit(
                    &mut h.w,
                    ActorRef::Fighter(a),
                    mvs_sim::name!("Parry"),
                    b,
                    &p,
                    at,
                    dir,
                    &[],
                );
                assert!(h.w.fighter(b).evade.parry.pop.is_none(), "an enemy's hit in the freeze calls the pop off");
            }
        } else if vx == 0.0 && h.w.fighter(b).hit.hitpause <= 0.0 {
            vx = h.w.fighter(b).body.vx;
        }
        if in_hitstun(&h.w, b) {
            stun += 1;
        }
    }
    Some((vx, stun))
}

fn facing_pair() -> Option<Harness> {
    facing(true, 110.0)
}

#[test]
fn the_pop_goes_the_way_the_parrier_faces_and_an_enemys_hit_in_the_freeze_calls_it_off() {
    if facing_pair().is_none() {
        return;
    }
    let lead = (0..20).find(|&l| exchange(true, l).is_some_and(|e| e.parried)).expect("a lead that parries");
    let (ahead, stun) = popped(lead, 1.0, false).expect("a match");
    assert!(ahead > 0.0 && stun >= 33, "facing the attacker: popped away ({ahead}), stunned {stun} ticks");
    let (behind, _) = popped(lead, -1.0, false).expect("a match");
    assert!(behind < 0.0, "turned away: popped the way the parrier faces ({behind})");
    let (_, stun) = popped(lead, 1.0, true).expect("a match");
    assert!(stun < 33, "the parry's stun called off ({stun} ticks)");
}

/// A projectile of the second fighter's (`class`), set off at `speed` toward the first 400 away; the first dodges at
/// `dodge_at` (None: no dodge). The tick it hit the first, whether the first parried, the projectile's speed along x
/// once it was the first's, and whether the second took damage.
struct Throw {
    hit_at: Option<usize>,
    parried: bool,
    back: Option<Real>,
    thrower_hit: bool,
    dodged: bool,
}

fn throw(thrower: &str, class: &str, speed: Real, dodge_at: Option<usize>, away: bool) -> Option<Throw> {
    use mvs_sim::world::spawning::comp_spawn_projectile;
    let mut h = facing_vs(true, 600.0, thrower)?;
    let (a, b): (FighterId, FighterId) = (h.fighter(0), h.fighter(1));
    let (ax, ay) = (h.w.fighter(a).body.x, h.w.fighter(a).body.y);
    let cls = h.w.lit(class);
    let id = comp_spawn_projectile(&mut h.w, b, cls, ax + 400.0, ay, [Some(0.0); 3], 0.0, 0.0, None)?;
    let pr = h.w.actors.projectiles.get_mut(id)?;
    (pr.vx, pr.vy) = (-speed, 0.0);
    let (d0, e0) = (h.w.fighter(a).stats.damage, h.w.fighter(b).stats.damage);
    let (mut hit_at, mut parried, mut back, mut dodged) = (None, false, None, false);
    for t in 0..60 {
        let mut i = [InputState::default(); 2];
        i[0].dodge = dodge_at == Some(t);
        if away {
            h.w.fighter_mut(a).body.facing_dir = -1.0;
        }
        h.step(&i);
        parried |= h.w.fighter(a).evade.parry.free_tick.is_some();
        dodged |= h.w.fighter(a).evade.dodged_successfully;
        if hit_at.is_none() && h.w.fighter(a).stats.damage > d0 {
            hit_at = Some(t);
        }
        if back.is_none() {
            back = h.w.actors.projectiles.get_mut(id).filter(|p| p.owner == Some(a)).map(|p| p.vx);
        }
    }
    let thrower_hit = h.w.fighter(b).stats.damage > e0;
    Some(Throw { hit_at, parried, back, thrower_hit, dodged })
}

/// The dodges 2 to 13 ticks ahead of the tick `thrower`'s `class` hits without one, each as it came out.
fn dodges(thrower: &str, class: &str, away: bool) -> Option<Vec<Throw>> {
    let free = throw(thrower, class, 1500.0, None, away)?;
    let hit = free.hit_at.unwrap_or_else(|| panic!("{class} hits without a dodge"));
    Some(
        (2..14)
            .filter_map(|l| hit.checked_sub(l))
            .filter_map(|at| throw(thrower, class, 1500.0, Some(at), away))
            .collect(),
    )
}

/// A parried projectile the beta lets a fighter reflect (Shaggy's sandwich; Bugs's pie, which has a reflect of its
/// own) misses the parrier and goes back toward the thrower, the parrier's own now, and hits it: the sandwich also
/// with the parrier turned away from the thrower.
#[test]
fn a_parried_projectile_is_sent_back() {
    let cases = [
        ("shaggy", "ShaggySandwichProjectile_C", false),
        ("bugs", "PieProjectile_C", false),
        ("shaggy", "ShaggySandwichProjectile_C", true),
    ];
    for (thrower, class, away) in cases {
        let Some(all) = dodges(thrower, class, away) else { return };
        let r = all.iter().find(|r| r.parried).unwrap_or_else(|| panic!("a dodge that parries {class}"));
        assert!(r.hit_at.is_none(), "the parried {class} does not hit the parrier");
        assert!(r.back.is_some_and(|vx| vx > 0.0), "the parrier's {class} flies back ({:?})", r.back);
        assert!(r.thrower_hit, "{class} hits its thrower");
    }
}

/// A projectile the beta does not let a fighter reflect (Garnet's gauntlets) is only dodged: no dodge parries it.
#[test]
fn a_projectile_no_reflect_takes_is_only_dodged() {
    let Some(all) = dodges("garnet", "GarnetGauntletsProjectile_C", false) else { return };
    assert!(all.iter().any(|r| r.dodged), "some dodge dodges the gauntlets");
    assert!(all.iter().all(|r| !r.parried && r.back.is_none()), "none parries them");
}

#[test]
fn a_reset_in_the_freeze_leaves_no_pop_and_no_parry() {
    let Some(mut h) = facing(true, 110.0) else { return };
    let (a, b) = (h.fighter(0), h.fighter(1));
    // the first lead that parries the jab, then a reset (the Lab's) in the freeze
    let lead = (0..20).find(|&l| exchange(true, l).is_some_and(|e| e.parried)).expect("a lead that parries");
    let mut frozen = false;
    for t in 0..40 {
        let mut i = [InputState::default(); 2];
        i[1].attack = t == 0;
        i[0].dodge = t == lead;
        h.step(&i);
        if h.w.fighter(b).evade.parry.pop.is_some() {
            frozen = true;
            break;
        }
    }
    assert!(frozen && h.w.fighter(a).evade.parry.free_tick.is_some(), "a parry, the attacker in its freeze");
    mvs_sim::world::reset::reset(&mut h.w);
    for t in 0..120 {
        idle(&mut h, 1);
        for k in 0..2 {
            let f = h.fighter(k);
            let p = &h.w.fighter(f).evade.parry;
            assert!(p.pop.is_none() && p.free_tick.is_none() && p.invuln_tick.is_none(), "fighter {k}, tick {t}");
            assert!(!in_hitstun(&h.w, f), "no pop after the reset: fighter {k}, tick {t}");
        }
    }
}
