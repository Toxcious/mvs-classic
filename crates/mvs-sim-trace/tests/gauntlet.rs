//! The port's own Gauntlet mode on a World of the dev store (`mvs_sim::modes::gauntlet`): a run's World starts on Sky
//! Arena as a crowd World and holds nothing while no draft is open; the same seed and choices give the same drafts;
//! a card climbs to its max level and leaves the draws; the enemies carry their tier; a run with its player kept at 0
//! damage reaches the first Hard wave. A bot holds the player's seat. With no store the tests pass with a note.

use mvs_sim::fighter::FighterId;
use mvs_sim::modes::crowd;
use mvs_sim::modes::gauntlet::{self, CardId, Choice, Phase, apply, catalogue};
use mvs_sim::world::World;
use mvs_sim_trace::waves as run;

const CAST: [&str; 5] = ["shaggy", "batman", "superman", "wonderwoman", "taz"];

fn world(seed: i32) -> Option<World> {
    world_of(seed, &CAST)
}

fn world_of(seed: i32, cast: &[&str]) -> Option<World> {
    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else {
        eprintln!("note: no store at {}; nothing checked", mvs_store::dev_store_dir().display());
        return None;
    };
    let setup = mvs_sim_trace::gauntlet::bot_setup("superman", 3, cast.iter().map(|s| (*s).to_owned()).collect());
    let data = run::data_for(&store, &setup, gauntlet::STAGE).expect("the data");
    Some(run::world(&data, &setup, seed).expect("the World"))
}

fn player(w: &World) -> FighterId {
    w.gauntlet.as_ref().and_then(|r| r.player).expect("the player")
}

/// The World stepped past the first countdown, then `picks` picks banked and the clear's beat over: the next step
/// opens a draft.
fn with_picks(w: &mut World, picks: i32) {
    for _ in 0..200 {
        run::step(w);
    }
    let tick = w.flow.tick;
    let r = w.gauntlet.as_deref_mut().expect("the run");
    r.picks = picks;
    r.phase = Phase::Clear;
    r.phase_at = tick - gauntlet::director::CLEAR_TICKS;
    run::step(w);
    assert_eq!(gauntlet::status(w).expect("the status").phase, Phase::Draft);
}

fn cards(w: &World) -> [Option<CardId>; 3] {
    gauntlet::status(w).and_then(|s| s.draft).expect("a draft").cards.map(|c| c.map(|c| c.id))
}

#[test]
fn a_run_starts_as_a_crowd_world_and_holds_nothing_without_a_draft() {
    let Some(mut w) = world(7) else { return };
    assert!(crowd::on(&w) && gauntlet::on(&w));
    assert_eq!(gauntlet::status(&w).expect("the status").phase, Phase::Countdown);
    for _ in 0..600 {
        run::step(&mut w);
    }
    let s = gauntlet::status(&w).expect("the status");
    assert_eq!((s.wave, s.waves, s.phase, s.quota), (1, 20, Phase::Fight, 5));
    assert!(s.draft.is_none() && s.build.is_empty());
    assert!(!gauntlet::holds(&w), "no draft is open");
    assert!(!gauntlet::choose(&mut w, Choice::Pick(0)), "a choice with no draft open is ignored");
    assert!(!gauntlet::choose(&mut w, Choice::Skip), "a choice with no draft open is ignored");
    assert_eq!(w.fighter(player(&w)).life.slot, Some(0));
}

#[test]
fn the_same_seed_and_choices_give_the_same_drafts() {
    let choices = [Choice::Reroll, Choice::Banish(1), Choice::Pick(0), Choice::Reroll, Choice::Skip, Choice::Pick(2)];
    let drafts = |seed: i32| {
        let mut w = world(seed)?;
        with_picks(&mut w, 3);
        let mut seen = vec![cards(&w)];
        for c in choices {
            let applied = gauntlet::choose(&mut w, c);
            seen.push(if gauntlet::status(&w).and_then(|s| s.draft).is_some() { cards(&w) } else { [None; 3] });
            assert!(applied, "{c:?}");
            if gauntlet::status(&w).expect("the status").phase != Phase::Draft {
                break;
            }
        }
        let r = w.gauntlet.as_deref().expect("the run");
        Some((seen, r.build.clone(), r.banished.clone(), r.gold))
    };
    let Some(a) = drafts(11) else { return };
    let b = drafts(11).expect("the store");
    assert_eq!(a, b);
    let (seen, build, banished, gold) = a;
    assert_eq!(banished.len(), 1);
    assert_eq!(build.len(), 2, "two picks and a skip: {build:?}");
    assert_eq!(gold, gauntlet::SKIP_GOLD);
    // (a banished card is never drawn again)
    assert!(seen[2..].iter().flatten().flatten().all(|c| !banished.contains(c)));
    // (a draft never holds a card twice)
    for d in &seen {
        let ids: Vec<CardId> = d.iter().flatten().copied().collect();
        assert!(ids.iter().enumerate().all(|(i, c)| !ids[i + 1..].contains(c)), "{d:?}");
    }
}

#[test]
fn a_cards_level_climbs_and_it_leaves_the_draws_at_its_max() {
    let Some(mut w) = world(5) else { return };
    // (the cards the player's fighter may draw now: its kinds, no cursed card before wave 5)
    let drawable = |w: &World| -> u32 {
        let ids = apply::POOL.iter().map(|&id| CardId(id)).filter(|&id| gauntlet::draft::eligible_for(w, id));
        ids.map(|id| u32::from(catalogue::card_of(id).expect("a card").max_level)).sum()
    };
    let total = drawable(&w);
    with_picks(&mut w, i32::try_from(total).expect("a short pool") + 2);
    let p = player(&w);
    for _ in 0..total {
        let s = gauntlet::status(&w).expect("the status");
        let d = s.draft.expect("a draft");
        for c in d.cards.iter().flatten() {
            let max = catalogue::card_of(c.id).expect("a card").max_level;
            assert!(c.level <= max, "card {} drawn at level {} of {max}", c.id.0, c.level);
        }
        let c = d.cards[0].expect("a card while the pool has one");
        assert!(gauntlet::choose(&mut w, Choice::Pick(0)));
        let level = gauntlet::draft::level_of(w.gauntlet.as_deref().expect("the run"), c.id);
        assert_eq!(level, c.level);
        if let Some(cls) = apply::class_of(c.id) {
            let stacks = mvs_sim::combat::buffs::buff_stacks(&w, p, w.names.str(cls));
            assert_eq!(stacks, f32::from(level), "card {}", c.id.0);
        }
    }
    // (every card at its max level: the draft is empty, and a skip ends it)
    assert_eq!(cards(&w), [None; 3]);
    assert!(!gauntlet::choose(&mut w, Choice::Pick(0)), "an empty place");
    let fx = &w.fighter(p).buffs;
    assert!((fx.speed_mod - 1.15).abs() < 1e-6, "Fleet Foot at 3: {}", fx.speed_mod);
    assert_eq!(gauntlet::lifesteal(&w, p), 0.3);
    while gauntlet::status(&w).expect("the status").phase == Phase::Draft {
        assert!(gauntlet::choose(&mut w, Choice::Skip));
    }
    // (Pie Tin: the next wave starts with a pie in hand)
    for _ in 0..=gauntlet::director::COUNTDOWN_TICKS {
        run::step(&mut w);
    }
    assert_eq!(gauntlet::status(&w).expect("the status").phase, Phase::Fight);
    let held = w.fighter(p).items.held_item.expect("Pie Tin's pie");
    assert_eq!(w.actors.items.get(held).map(|i| w.names.str(i.cls)), Some("Item_Pie_C"));
}

#[test]
fn an_enemy_carries_its_waves_tier() {
    let Some(mut w) = world(3) else { return };
    let p = player(&w);
    for _ in 0..400 {
        run::step(&mut w);
    }
    let e = *w.gauntlet.as_deref().expect("the run").enemies.first().expect("an enemy by now");
    assert_eq!(w.fighter(e).team.team, 1);
    assert!(mvs_sim::combat::buffs::has_buff(&w, e, gauntlet::director::curve(1).tier.class));
    let hit = mvs_sim::combat::HitPacket { damage: Some(10.0), ..Default::default() };
    let out =
        mvs_sim::combat::buffs::apply_dealt_damage_mods(&mut w, e, mvs_sim::actors::ActorRef::Fighter(p), &hit, true);
    // (wave 1 deals x0.6)
    assert_eq!(out.damage, Some(10.0 * 0.6_f32));
    assert_eq!(gauntlet::lifesteal(&w, e), 0.0);
}

#[test]
fn an_enemys_projectile_carries_its_waves_tier() {
    let Some(mut w) = world_of(3, &["shaggy"]) else { return };
    let p = player(&w);
    for _ in 0..400 {
        run::step(&mut w);
    }
    let e = *w.gauntlet.as_deref().expect("the run").enemies.first().expect("an enemy by now");
    let (x, y) = (w.fighter(e).body.x, w.fighter(e).body.y + 300.0);
    let cls = w.lit("ShaggySandwichProjectile_C");
    let pr = mvs_sim::world::spawning::comp_spawn_projectile(&mut w, e, cls, x, y, [Some(0.0); 3], 0.0, 0.0, None)
        .expect("Shaggy's sandwich spawns");
    let hit = mvs_sim::combat::HitPacket { damage: Some(10.0), ..Default::default() };
    let out = mvs_sim::combat::elem::actor_dealt_damage_mods_hit(
        &mut w,
        mvs_sim::actors::ActorRef::Projectile(pr),
        mvs_sim::actors::ActorRef::Fighter(p),
        &hit,
        true,
    );
    // (wave 1's tier, x0.6, on the sandwich's own copy)
    assert_eq!(out.damage, Some(10.0 * 0.6_f32));
}

#[test]
fn a_run_kept_at_0_damage_reaches_its_first_hard_wave() {
    let Some(mut w) = world(23761) else { return };
    let p = player(&w);
    // (the player's bot kept at 0 damage: the curve, the beats and the drafts of the waves; a Hard bot alone falls in
    // wave 1 or 2, `gauntlet-arena`, and one kept at 0 still falls off the stage some waves later)
    for _ in 0..30 * 3600 {
        w.fighter_mut(p).stats.damage = 0.0;
        run::step(&mut w);
        if gauntlet::status(&w).is_some_and(|s| matches!(s.phase, Phase::Won | Phase::Fell)) {
            break;
        }
    }
    let s = gauntlet::status(&w).expect("the status");
    eprintln!("{:?} at wave {} in {} ticks, level {}, build {:?}", s.phase, s.wave, s.ticks, s.level, s.build);
    assert!(s.wave >= 5, "{:?} at wave {} after {} ticks", s.phase, s.wave, s.ticks);
    assert!(s.level >= 3 && !s.build.is_empty(), "{s:?}");
}
