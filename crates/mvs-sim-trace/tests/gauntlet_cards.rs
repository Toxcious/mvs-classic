//! The Gauntlet's cards on Worlds of the dev store (`mvs_sim::modes::gauntlet`): every card of the pool at its max
//! level on every fighter of the roster plays a stretch of a wave without a panic, a card's level is its class's
//! stacks; the kinds against the fighters' data; a draft's eligibility by kind; the cursed rule; the relics' item
//! spawner. A bot holds the player's seat. With no store the tests pass with a note.

use mvs_sim::fighter::FighterId;
use mvs_sim::modes::gauntlet::{self, CardId, Choice, Phase, Rarity, apply, catalogue, draft, kinds, relics};
use mvs_sim::world::World;
use mvs_sim_trace::waves as run;

fn store() -> Option<mvs_store::Store> {
    let s = mvs_store::Store::open(mvs_store::dev_store_dir()).ok();
    if s.is_none() {
        eprintln!("note: no store at {}; nothing checked", mvs_store::dev_store_dir().display());
    }
    s
}

fn world_in(store: &mvs_store::Store, player: &str, cast: &[&str], seed: i32) -> World {
    let setup = mvs_sim_trace::gauntlet::bot_setup(player, 3, cast.iter().map(|s| (*s).to_owned()).collect());
    let data = run::data_for(store, &setup, gauntlet::STAGE).expect("the data");
    run::world(&data, &setup, seed).expect("the World")
}

fn player(w: &World) -> FighterId {
    w.gauntlet.as_ref().and_then(|r| r.player).expect("the player")
}

/// Stepped into the first wave's fight.
fn to_fight(w: &mut World) {
    for _ in 0..400 {
        run::step(w);
        if gauntlet::status(w).expect("the status").phase == Phase::Fight {
            return;
        }
    }
    panic!("no fight");
}

/// Card `id` taken up to its max level as a pick takes it (the build's level, then its effect).
fn take_all(w: &mut World, id: CardId) {
    let p = player(w);
    let max = catalogue::card_of(id).expect("a card").max_level;
    for _ in 0..max {
        let r = w.gauntlet.as_deref_mut().expect("the run");
        match r.build.iter_mut().find(|(b, _)| *b == id) {
            Some((_, l)) => *l += 1,
            None => r.build.push((id, 1)),
        }
        apply::on_take(w, p, id);
    }
}

#[test]
fn every_card_at_its_max_level_plays_on_every_fighter() {
    let Some(store) = store() else { return };
    for ch in mvs_protocol::roster::CHARACTERS {
        let mut w = world_in(&store, ch, &[ch, "steven"], 3);
        to_fight(&mut w);
        let p = player(&w);
        for id in apply::POOL.map(CardId) {
            take_all(&mut w, id);
            if let Some(cls) = apply::class_of(id) {
                let level = draft::level_of(w.gauntlet.as_deref().expect("the run"), id);
                let stacks = mvs_sim::combat::buffs::buff_stacks(&w, p, w.names.str(cls));
                assert_eq!(stacks, f32::from(level), "{ch}: card {} ({})", id.0, w.names.str(cls));
            }
        }
        for _ in 0..900 {
            run::step(&mut w);
        }
        let s = &w.gauntlet.as_deref().expect("the run").seams;
        assert!(s.moon_jump && s.dodge_frenzy, "{ch}");
        assert!((s.knockback - 0.7 * 1.5).abs() < 1e-6, "{ch}: Anchor at 3 with Featherweight Pact: {}", s.knockback);
    }
}

#[test]
fn the_kinds_match_the_fighters_data() {
    let Some(store) = store() else { return };
    let ammo = [
        "batman",
        "blackadam",
        "bugs",
        "creature",
        "finn",
        "gizmo",
        "harley",
        "irongiant",
        "jake",
        "morty",
        "rick",
        "steven",
        "stripe",
        "superman",
        "taz",
        "tomandjerry",
        "velma",
    ];
    for chunk in mvs_protocol::roster::CHARACTERS.chunks(4) {
        let cast: Vec<String> = chunk.iter().map(|s| (*s).to_owned()).collect();
        let setup = mvs_sim_trace::gauntlet::bot_setup("shaggy", 3, cast.clone());
        let data = run::data_for(&store, &setup, gauntlet::STAGE).expect("the data");
        for k in &cast {
            let c = &data.chars[k.as_str()];
            assert_eq!(kinds::has_ammo(c), ammo.contains(&k.as_str()), "{k}: ammo");
            // (a projectile fighter has a projectile actor of its own)
            let actors: Vec<String> = c
                .fighter
                .actors
                .iter()
                .flatten()
                .map(|(n, a)| format!("{n} {}", a.supers.as_deref().unwrap_or("")))
                .collect();
            if kinds::PROJECTILE.contains(&k.as_str()) {
                assert!(actors.iter().any(|s| s.contains("Projectile")), "{k}: no projectile actor");
            }
            // (a grab fighter has a grab listener actor or a held buff of its own)
            if kinds::GRAB.contains(&k.as_str()) {
                let held = c.fighter.buffs.iter().flatten().any(|(n, _)| n.contains("Held") || n.contains("Grab"));
                let listener = c.fighter.actors.iter().flatten().any(|(n, a)| {
                    let s = format!("{n} {} {}", a.supers.as_deref().unwrap_or(""), a.ifaces.as_deref().unwrap_or(""));
                    s.contains("Grab") || s.contains("Listener")
                });
                assert!(held || listener, "{k}: no grab");
            }
        }
    }
}

#[test]
fn a_card_of_a_kind_is_drawn_only_for_its_fighters() {
    let Some(store) = store() else { return };
    let (deep_pockets, rage_engine, grappler, summoner) = (CardId(41), CardId(67), CardId(68), CardId(69));
    let w = world_in(&store, "superman", &["shaggy"], 1);
    let got = [deep_pockets, rage_engine, grappler, summoner].map(|id| draft::eligible_for(&w, id));
    assert_eq!(got, [true, false, true, false], "superman");
    let w = world_in(&store, "shaggy", &["superman"], 1);
    let got = [deep_pockets, rage_engine, grappler, summoner].map(|id| draft::eligible_for(&w, id));
    assert_eq!(got, [false, true, false, false], "shaggy");
    let w = world_in(&store, "steven", &["superman"], 1);
    assert!(draft::eligible_for(&w, summoner) && draft::eligible_for(&w, deep_pockets), "steven");
    // (Deep Pockets: one more count on the player's ammo rows a level, none on another fighter's)
    let mut w = world_in(&store, "superman", &["superman"], 1);
    to_fight(&mut w);
    let p = player(&w);
    let laser = (0..8).find(|&s| mvs_sim::fighter::control::ability_row(&w, p, s).is_some_and(|a| a.max_count > 1.0));
    let slot = laser.expect("an ammo row");
    let before = mvs_sim::fighter::control::ability_row(&w, p, slot).expect("the row").max_count;
    take_all(&mut w, deep_pockets);
    let after = mvs_sim::fighter::control::ability_row(&w, p, slot).expect("the row").max_count;
    assert_eq!(after, before + 3.0);
}

#[test]
fn a_draft_holds_at_most_one_cursed_card_and_none_before_wave_five() {
    let Some(store) = store() else { return };
    let drafts = |seed: i32, wave: i32| {
        let mut w = world_in(&store, "superman", &["shaggy", "batman"], seed);
        to_fight(&mut w);
        w.gauntlet.as_deref_mut().expect("the run").wave = wave;
        (0..40).map(|_| draft::draw(&mut w)).collect::<Vec<_>>()
    };
    let cursed =
        |c: &Option<CardId>| c.is_some_and(|c| catalogue::card_of(c).expect("a card").rarity == Rarity::Cursed);
    for d in drafts(9, 4) {
        assert!(!d.iter().any(cursed), "{d:?}");
    }
    let late = drafts(9, 5);
    assert_eq!(late, drafts(9, 5), "the same seed draws the same drafts");
    for d in &late {
        assert!(d.iter().filter(|c| cursed(c)).count() <= 1, "{d:?}");
        assert!(!d[..2].iter().any(cursed), "{d:?}");
    }
    assert!(late.iter().any(|d| cursed(&d[2])), "forty drafts and no cursed card");
    // (a floor keeps the draws at or above it)
    let mut w = world_in(&store, "superman", &["shaggy"], 2);
    to_fight(&mut w);
    for _ in 0..20 {
        for c in draft::draw_floor(&mut w, Some(Rarity::Epic)).iter().flatten() {
            let r = catalogue::card_of(*c).expect("a card").rarity;
            assert!(matches!(r, Rarity::Epic | Rarity::Legendary), "card {} of {r:?}", c.0);
        }
    }
}

#[test]
fn a_relics_items_drop_through_the_item_area() {
    let Some(store) = store() else { return };
    let mut w = world_in(&store, "superman", &["shaggy"], 4);
    to_fight(&mut w);
    assert!(relics::draw(&mut w).is_some());
    for id in [60, 61] {
        take_all(&mut w, CardId(id));
    }
    assert_eq!(w.gauntlet.as_deref().expect("the run").relics, [relics::RelicId(60), relics::RelicId(61)]);
    let pool = relics::pool(w.gauntlet.as_deref().expect("the run"));
    let seen = |w: &World| w.actors.items.iter().filter(|(_, i)| pool.contains(&w.names.str(i.cls))).count();
    let before = seen(&w);
    for _ in 0..(60 * 8 + 10) {
        run::step(&mut w);
        if gauntlet::status(&w).expect("the status").phase != Phase::Fight {
            break;
        }
    }
    assert!(seen(&w) > before, "no relic item dropped");
    // (a choice still reads the run after the spawner ran)
    assert!(!gauntlet::choose(&mut w, Choice::Continue));
}
