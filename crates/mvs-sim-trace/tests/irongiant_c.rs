//! Paths of Iron Giant's actors no trace match runs (`chars::iron_giant::actors`): the bomb's explosion, the thrown
//! scrap and what it leaves, the bolts of the eye laser and the protection they give a teammate's summon.

use mvs_data::value::{Props, Value};
use mvs_sim::InputState;
use mvs_sim::actors::projectile::{MakeOpts, ProjectileExt, make_projectile};
use mvs_sim::actors::{ActorRef, ProjectileClass};
use mvs_sim::chars::iron_giant::actors::{eye_laser, scrap_condition};
use mvs_sim::chars::steven::steven_of;
use mvs_sim::fighter::FighterId;
use mvs_sim::fighter::moves::V2;
use mvs_sim::input::NO_INPUT;
use mvs_sim::world::spawning::{add_projectile, comp_spawn_projectile};
use mvs_sim_trace::harness::{self, Harness};

const TRACE: &str = "irongiant-combat";

fn start() -> Option<(Harness, FighterId)> {
    let h = harness::at_baseline(TRACE, 20)?;
    let f = h.fighter(0);
    Some((h, f))
}

fn idle(h: &mut Harness) {
    let inputs = vec![InputState::default(); h.w.players.len()];
    h.step(&inputs);
}

#[test]
fn the_bomb_explodes_where_it_lands_and_ends() {
    let Some((mut h, f)) = start() else { return };
    let (x, y) = (h.w.fighter(f).body.x, h.w.fighter(f).body.y + 150.0);
    let bomb = h.w.names.get("C017_Bomb_C").expect("bomb name");
    let dir = [Some(0.0), Some(0.0), Some(-1.0)];
    let Some(id) = comp_spawn_projectile(&mut h.w, f, bomb, x, y, dir, 400.0, 400.0, None) else {
        panic!("the bomb is not made");
    };
    let mut exploded = false;
    for _ in 0..400 {
        idle(&mut h);
        let Some(p) = h.w.actors.projectiles.get(id) else { break };
        if let ProjectileExt::Bomb(b) = &p.ext
            && b.exploding
        {
            exploded = true;
            assert_eq!(p.vx, 0.0);
            assert_eq!(p.vy, 0.0);
        }
    }
    assert!(exploded, "the bomb never exploded");
    // EndExpantion destroys it after ExpansionTime
    assert!(h.w.actors.projectiles.get(id).is_none_or(|p| p.dead), "the bomb outlived its explosion");
}

#[test]
fn a_thrown_scrap_leaves_a_scrap_item_the_condition_sees() {
    let Some((mut h, f)) = start() else { return };
    assert!(scrap_condition(&mut h.w, f) || !h.w.fighter(f).items.spawned_actors.is_empty());
    let (x, y) = (h.w.fighter(f).body.x, h.w.fighter(f).body.y + 150.0);
    let scrap = h.w.names.get("C017_ThrownScrap_C").expect("scrap name");
    let mut np = Props::new();
    let mut d = Props::new();
    for (k, v) in [("X", 0.0), ("Y", 0.0), ("Z", -1.0)] {
        d.insert(k.to_owned(), Value::Num(v));
    }
    np.insert("InitialMovementDirection".to_owned(), Value::Obj(d));
    np.insert("InitialSpeed".to_owned(), Value::Num(400.0));
    np.insert("MaxSpeed".to_owned(), Value::Num(400.0));
    let attack = h.w.fighter(f).decay.attack_count;
    let mut pr = make_projectile(
        &mut h.w,
        scrap,
        ProjectileClass::C017ThrownScrap,
        Some(f),
        attack,
        &np,
        Some(V2 { x, y }),
        MakeOpts::default(),
    );
    pr.ext = ProjectileExt::ThrownScrap(Default::default());
    let pid = h.w.actors.projectiles.insert(pr);
    add_projectile(&mut h.w, pid, None);
    let scrap_item = h.w.names.get("Item_C017_Scrap_C").expect("item name");
    let mut found = false;
    for _ in 0..600 {
        idle(&mut h);
        found = h.w.actors.items.iter().any(|(_, it)| it.cls == scrap_item && !it.dead);
        if found {
            break;
        }
    }
    if !found {
        match h.w.actors.projectiles.get(pid) {
            Some(p) => panic!(
                "scrap at {} {} v {} {} dead {} spent {:?}",
                p.x,
                p.y,
                p.vx,
                p.vy,
                p.dead,
                matches!(&p.ext, ProjectileExt::ThrownScrap(s) if s.spent)
            ),
            None => panic!("scrap gone, items {}", h.w.actors.items.iter().count()),
        }
    }
    // the last spawned actor is the scrap: the condition is false
    let last = h.w.fighter(f).items.spawned_actors.last().copied();
    assert!(matches!(last, Some(ActorRef::Item(_))));
    assert!(!scrap_condition(&mut h.w, f));
}

#[test]
fn the_eye_laser_makes_bolts_that_end() {
    let Some((mut h, f)) = start() else { return };
    assert!(eye_laser(&mut h.w, f), "the eye laser is not asked for");
    let mut seen = false;
    for _ in 0..600 {
        idle(&mut h);
        let n =
            h.w.actors.actors.iter().filter(|(_, a)| h.w.names.str(a.cls) == "C017_AntenaBolts_C" && !a.dead).count();
        seen |= n > 0;
    }
    assert!(seen, "no C017_AntenaBolts_C");
    let n = h.w.actors.actors.iter().filter(|(_, a)| h.w.names.str(a.cls) == "C017_AntenaBolts_C" && !a.dead).count();
    assert_eq!(n, 0, "the bolts outlived their 5.25 s");
}

/// At t195, just before Watermelon appears. Walking the Giant left keeps his proximity pack out of the way.
fn with_steven(enemies: [&str; 2], seed: i32, walk: i32) -> Option<Harness> {
    use mvs_sim::setup::{INPUT_OPEN_TICKS, MatchPlayer, MatchSetup, Rules, TeamStyle};
    let players = ["steven", enemies[0], "irongiant", enemies[1]]
        .into_iter()
        .zip([0, 1, 0, 1])
        .map(|(key, team)| MatchPlayer { character: Some(key.into()), team: Some(team), ..Default::default() })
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
    let mut h = harness::fresh_on(&setup, seed, "m011")?;
    h.w.bot_trees = Some(std::sync::Arc::new(h.w.data.bot_trees.clone()));
    for _ in 1..INPUT_OPEN_TICKS {
        h.step(&[NO_INPUT; 4]);
    }
    for t in 0..195 {
        let mut i = [NO_INPUT; 4];
        if t == 0 {
            i[0] = InputState { special: true, y: -1.0, ..NO_INPUT };
        }
        if t < walk {
            i[2].x = -1.0;
        }
        h.step(&i);
    }
    Some(h)
}

fn burst_health(h: &Harness, f: FighterId) -> f32 {
    let pack = h.w.lit("C017_AllyBurst");
    h.w.fighter(f).stats.temp_health.iter().find(|p| p.kind == pack).map_or(0.0, |p| p.amount)
}

#[test]
fn bolts_protect_watermelon_away_from_the_giants_proximity_pack() {
    use mvs_sim::combat::buffs::buff_stacks;

    // Both attackers reach the summon before it returns to the Giant's close-range shield.
    for (enemies, seed, walk, approach, strike, hit, damage) in
        [(["shaggy", "velma"], 1515, 12, 196, 212, 238, 9.0), (["arya", "shaggy"], 2_800_061, 15, 200, 222, 230, 3.0)]
    {
        let Some(mut h) = with_steven(enemies, seed, walk) else { return };
        let enemy = enemies[0];
        let (steven, giant) = (h.fighter(0), h.fighter(2));
        let input = |t| {
            let mut i = [NO_INPUT; 4];
            if (approach..=strike).contains(&t) {
                i[1].x = -1.0;
                i[1].special = t == strike && enemy == "shaggy";
                i[1].attack = t == strike && enemy == "arya";
            }
            i
        };
        for t in 195..220 {
            h.step(&input(t));
        }
        let melon = steven_of(&h.w, steven).unwrap().pawn.watermelon_steven.expect("Watermelon spawned");
        let before = h.w.clone();
        for spend in [false, true] {
            // A full clone restores the summon controller too.
            h.w = before.clone();
            let mut cast = input(220);
            cast[2].special = spend;
            h.step(&cast);
            let hp = if spend { 2.0 } else { 0.0 };
            for f in [steven, melon, giant, h.fighter(1), h.fighter(3)] {
                let granted = spend && (f == steven || f == melon);
                assert_eq!(buff_stacks(&h.w, f, "Buff_C017_AllyBurst_C"), if granted { 3.0 } else { 0.0 });
                assert_eq!(burst_health(&h, f), if granted { 2.0 } else { 0.0 });
            }
            for t in 221..hit {
                h.step(&input(t));
            }
            assert_eq!(h.w.fighter(melon).stats.damage, 0.0);
            assert_eq!(h.w.fighter(melon).stats.temp_health.iter().map(|p| p.amount).sum::<f32>(), hp);
            h.step(&input(hit));
            assert_eq!(h.w.fighter(melon).stats.damage, damage - hp, "{enemy} at {hit}");
            assert_eq!(burst_health(&h, melon), 0.0);
        }
    }
}

#[test]
fn the_summons_delayed_burst_leaves_the_three_second_pack_in_place() {
    use mvs_sim::combat::buffs::has_buff;
    use mvs_sim::events::Event;

    let Some(mut h) = with_steven(["shaggy", "velma"], 1515, 12) else { return };
    let steven = h.fighter(0);
    for t in 195..=220 {
        let mut i = [NO_INPUT; 4];
        i[2].special = t == 220;
        h.step(&i);
    }
    let melon = steven_of(&h.w, steven).unwrap().pawn.watermelon_steven.expect("Watermelon spawned");
    let burst = h.w.lit("Buff_C017_AllyBurst_C");
    for t in 221..=410 {
        h.w.events.clear();
        h.step(&[NO_INPUT; 4]);
        if t == 278 {
            assert!(has_buff(&h.w, melon, burst));
        }
        if t == 279 {
            assert!(!has_buff(&h.w, melon, burst));
            let id = h.w.fighter(melon).id;
            let pulse =
                h.w.events.iter().any(
                    |e| matches!(e, Event::ProjectileDeath { cls, fighter, .. } if *cls == burst && *fighter == id),
                );
            assert!(pulse);
        }
        if t == 390 {
            assert_eq!(burst_health(&h, melon), 2.0);
        }
    }
    assert_eq!(burst_health(&h, melon), 0.0);
}
