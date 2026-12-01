//! A rollback gives the ids of the spawns it takes back out again, to other actors: the actors' views are theirs, not
//! the ones made for the spawns taken back. Two Jakes on the dev store (another skin each). Without the dev store each
//! test says so and passes.

use std::sync::Arc;

use mvs_anim::montage::PROXY_NONE;
use mvs_data::GameData;
use mvs_sim::World;
use mvs_sim::actors::ActorRef;
use mvs_sim::fighter::anim::montages::start_montage;
use mvs_sim::input::NO_INPUT;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_view::ViewPoser;

const STRETCH: (&str, &str) = ("Jake_Stretch_Montage", "JakeStretch_C");
const HOUSE: (&str, &str) = ("Jake_House_Montage", "JakeHouse_Actor_C");

fn two_jakes() -> Option<(mvs_store::Store, World)> {
    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else {
        eprintln!("no dev store: skipped");
        return None;
    };
    let data = Arc::new(GameData::load(&store, &["jake"], "trainingroomsmall").expect("the gamedata kind loads"));
    let jake = |skin: Option<&str>| MatchPlayer {
        character: Some("jake".into()),
        skin: skin.map(Into::into),
        ..MatchPlayer::default()
    };
    let setup = MatchSetup { players: vec![jake(None), jake(Some("C005_S03"))], ..MatchSetup::default() };
    let mut w = World::new(data, 1, &setup).expect("binds");
    for _ in 0..60 {
        w.step(&[NO_INPUT, NO_INPUT]);
        w.events.clear();
    }
    Some((store, w))
}

/// The world after Jake `player` played `montage` from `from` until its actor was out, and the actor.
fn spawned(from: &World, player: usize, (montage, cls): (&str, &str)) -> (World, ActorRef, i32) {
    let mut w = from.clone();
    let f = w.players[player];
    let m = w.lit(montage);
    start_montage(&mut w, f, m, &PROXY_NONE, None);
    for _ in 0..60 {
        w.step(&[NO_INPUT, NO_INPUT]);
        w.events.clear();
        let found = w.actors.actors.iter().find(|(_, x)| !x.dead && w.names.str(x.cls) == cls);
        if let Some((id, seq)) = found.map(|(id, x)| (id, x.seq)) {
            return (w, ActorRef::Actor(id), seq);
        }
    }
    panic!("{montage} spawns a {cls}");
}

/// The meshes and materials `a` is drawn with.
fn drawn(poser: &mut ViewPoser, w: &World, a: ActorRef) -> Vec<(Arc<str>, String)> {
    let (mut fighters, mut actors) = (Vec::new(), Vec::new());
    poser.place(w);
    poser.present(w, 1.0, &mut fighters, &mut actors);
    let of = actors.iter().filter(|p| p.actor == Some(a)).flat_map(|p| &p.meshes);
    of.map(|m| (m.mesh.clone(), format!("{:?}", m.materials))).collect()
}

/// Draws `first`'s actor, then (the rollback) `then`'s of the same id, which is drawn as a new poser draws it.
fn check_reused(store: &mvs_store::Store, first: (&World, ActorRef), then: (&World, ActorRef)) {
    assert_eq!(first.1, then.1, "the id is given out again");
    let mut poser = ViewPoser::new(store, first.0).expect("the views");
    let old = drawn(&mut poser, first.0, first.1);
    let now = drawn(&mut poser, then.0, then.1);
    let new = drawn(&mut ViewPoser::new(store, then.0).expect("the views"), then.0, then.1);
    assert!(!old.is_empty() && !new.is_empty(), "both are drawn");
    assert_ne!(old, new, "the two do not look the same");
    assert_eq!(now, new);
}

#[test]
fn a_reused_id_of_another_class_has_its_own_view() {
    let Some((store, w)) = two_jakes() else { return };
    let (house, a, _) = spawned(&w, 0, HOUSE);
    let (stretch, b, _) = spawned(&w, 0, STRETCH);
    check_reused(&store, (&house, a), (&stretch, b));
}

#[test]
fn a_reused_id_of_another_owner_has_its_own_view() {
    let Some((store, w)) = two_jakes() else { return };
    let (first, a, sa) = spawned(&w, 0, STRETCH);
    let (then, b, sb) = spawned(&w, 1, STRETCH);
    assert_eq!(sa, sb, "only the owner tells the two apart");
    check_reused(&store, (&first, a), (&then, b));
}
