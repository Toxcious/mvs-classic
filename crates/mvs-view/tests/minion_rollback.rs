//! A rollback can take a minion's spawn back out: the World restored from before it no longer holds the fighter the
//! minion's view drew last. The view hides it and draws the next minion as a new poser draws it. Steven's Watermelon on
//! the dev store; without the dev store each test says so and passes.

use std::sync::Arc;

use mvs_anim::montage::PROXY_NONE;
use mvs_data::GameData;
use mvs_sim::World;
use mvs_sim::fighter::anim::montages::start_montage;
use mvs_sim::input::NO_INPUT;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_view::ViewPoser;

const SPIT_HEAL: &str = "Steven_Special_SpitHeal_Montage";
const GRENADE: &str = "HealGrenade_C";
const WATERMELON_MESH: &str = "WatermelonSteven";

fn steven_and_shaggy() -> Option<(mvs_store::Store, World)> {
    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else {
        eprintln!("no dev store: skipped");
        return None;
    };
    let data =
        Arc::new(GameData::load(&store, &["steven", "shaggy"], "trainingroomsmall").expect("the gamedata kind loads"));
    let player = |c: &str| MatchPlayer { character: Some(c.into()), ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player("steven"), player("shaggy")], ..MatchSetup::default() };
    let mut w = World::new(data, 1, &setup).expect("binds");
    step(&mut w, 60);
    Some((store, w))
}

fn step(w: &mut World, n: usize) {
    for _ in 0..n {
        w.step(&[NO_INPUT, NO_INPUT]);
        w.events.clear();
    }
}

fn pawns(w: &World) -> usize {
    w.pawns.as_ref().map_or(w.players.len(), Vec::len)
}

/// Steven throws his heal grenade: the World each tick until the Watermelon is out, the last one with it.
fn throw_until_spawn(from: &World) -> Vec<World> {
    let mut w = from.clone();
    let f = w.players[0];
    let m = w.lit(SPIT_HEAL);
    start_montage(&mut w, f, m, &PROXY_NONE, None);
    let before = pawns(&w);
    let mut line = Vec::new();
    for _ in 0..600 {
        step(&mut w, 1);
        line.push(w.clone());
        if pawns(&w) > before {
            return line;
        }
    }
    panic!("{SPIT_HEAL} brings out a Watermelon");
}

/// How many Watermelon meshes `w` is drawn with.
fn watermelons(poser: &mut ViewPoser, w: &World) -> usize {
    let (mut fighters, mut actors) = (Vec::new(), Vec::new());
    poser.place(w);
    poser.present(w, 1.0, &mut fighters, &mut actors);
    let fighter_meshes = fighters.iter().filter(|p| !p.hidden).flat_map(|p| &p.meshes);
    let actor_meshes = actors.iter().flat_map(|p| &p.meshes);
    fighter_meshes.chain(actor_meshes).filter(|m| m.mesh.contains(WATERMELON_MESH)).count()
}

#[test]
fn a_spawn_rolled_back_hides_the_watermelon_and_the_next_one_is_drawn() {
    let Some((store, w)) = steven_and_shaggy() else { return };
    let line = throw_until_spawn(&w);
    let (out, before) = (&line[line.len() - 1], &line[line.len() - 5]);
    assert!(pawns(before) < pawns(out), "the snapshot is from before the spawn");
    let mut poser = ViewPoser::new(&store, &w).expect("the views");
    assert!(watermelons(&mut poser, out) > 0, "the predicted line's Watermelon is drawn");

    // The rollback: the World of four ticks before the spawn, presented by the same poser.
    assert_eq!(watermelons(&mut poser, before), 0, "a restored World from before the spawn draws none");

    // The corrected line: the grenade gone before it pops (an attack that destroys projectiles), so no Watermelon.
    let mut corrected = before.clone();
    let grenades: Vec<_> = corrected
        .actors
        .projectiles
        .iter()
        .filter(|(_, p)| corrected.names.str(p.cls) == GRENADE)
        .map(|(id, _)| id)
        .collect();
    assert!(!grenades.is_empty(), "the grenade is out");
    for id in grenades {
        mvs_sim::world::spawning::destroy_projectile(&mut corrected, id, false);
    }
    for _ in 0..30 {
        step(&mut corrected, 1);
        assert_eq!(watermelons(&mut poser, &corrected), 0, "the corrected line has no Watermelon");
    }
    assert_eq!(pawns(&corrected), pawns(before), "no Watermelon spawned");

    // Later, another throw: its Watermelon is drawn as a new poser draws it.
    step(&mut corrected, 120);
    let next = throw_until_spawn(&corrected);
    let next = &next[next.len() - 1];
    let drawn = watermelons(&mut poser, next);
    let fresh = watermelons(&mut ViewPoser::new(&store, next).expect("the views"), next);
    assert!(drawn > 0, "the next Watermelon is drawn");
    assert_eq!(drawn, fresh);
}
