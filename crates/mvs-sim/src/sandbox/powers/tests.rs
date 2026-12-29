//! Powers that alter equipment must survive use, cooldown edits and late actor callbacks.
use super::{forget, names, set};
use crate::World;
use crate::actors::{ActorRef, world_actor::actor_dead};
use crate::chars::{shaggy, tom_and_jerry as tom};
use crate::fighter::unequip_object;
use crate::input::NO_INPUT;
use crate::name;
use crate::setup::{MatchPlayer, MatchSetup};
use std::sync::Arc;

#[test]
fn replacing_a_sandwich_and_recalling_jerry_keep_one_owner() {
    let path = mvs_store::dev_store_dir();
    let Ok(store) = mvs_store::Store::open(&path) else {
        eprintln!("no store at {}: skipped", path.display());
        return;
    };
    let cast = [tom::KEY, shaggy::KEY];
    let data = mvs_data::GameData::load(&store, &cast, "trainingroomsmall").unwrap();
    let players =
        cast.into_iter().map(|key| MatchPlayer { character: Some(key.into()), ..MatchPlayer::default() }).collect();
    let mut w = World::new(Arc::new(data), 17, &MatchSetup { players, ..Default::default() }).unwrap();
    crate::sandbox::enable(&mut w);
    let (t, s) = (w.players[0], w.players[1]);
    let sandwich = names(&w, s).iter().position(|&k| k == "sandwich").unwrap();
    set(&mut w, s, sandwich, true).unwrap();
    unequip_object(&mut w, s, name!("RockMesh"));
    assert!(!shaggy::state::rock(&w, s));
    w.step(&[NO_INPUT; 2]);
    assert!(shaggy::state::rock(&w, s));
    forget(&mut w, s);
    forget(&mut w, s);
    assert!(!shaggy::state::rock(&w, s));

    let j = tom::jerry::spawn_jerry(&mut w, t, 500.0, 1200.0, -500.0, 0.0, false, 0.0).unwrap();
    assert!(!tom::tj(&w, t).jerry_attached);
    // A cooldown completion can arrive while a live Jerry is out.
    tom::pawn::set_is_jerry_attached(&mut w, t, true);
    assert!(!tom::tj(&w, t).jerry_attached);
    let recall = names(&w, t).iter().position(|&k| k == "jerry").unwrap();
    set(&mut w, t, recall, true).unwrap();
    assert!(actor_dead(&w, ActorRef::Actor(j)));
    assert!(tom::tj(&w, t).jerry_attached);
    // A rocket that was in flight before recall must not leave a second Jerry.
    assert!(tom::jerry::spawn_jerry(&mut w, t, 500.0, 1200.0, 0.0, 0.0, true, 0.0).is_none());
    w.step(&[NO_INPUT; 2]);
    assert!(tom::tj(&w, t).jerry_attached);
    assert!(tom::tj(&w, t).jerry_actor.is_none());
}
