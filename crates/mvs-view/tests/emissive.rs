//! The glow of the skins' materials (pose.rs `add`): Comp_Pawn_Rage's Emissive_Mult 0 at the spawn is on Shaggy's
//! materials alone, the Iron Giant's body keeps the value of his own materials (his eyes glow), and Garnet's intro
//! lights her and leaves her at 0. Without the dev store the tests say so and pass.

use std::sync::Arc;

use mvs_data::GameData;
use mvs_sim::World;
use mvs_sim::input::InputState;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_view::skins::ViewPrefs;
use mvs_view::{FighterPose, ViewPoser};

/// The Emissive_Mult written on each material of the first drawn mesh (the body) of each fighter; None: not written.
fn body_glow(keys: [&str; 2], team_skins: bool) -> Option<Vec<Vec<Option<f32>>>> {
    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else {
        eprintln!("no dev store: skipped");
        return None;
    };
    let data = Arc::new(GameData::load(&store, &keys, "trainingroomsmall").expect("the gamedata kind loads"));
    let players = keys.map(|k| MatchPlayer { character: Some(k.into()), ..MatchPlayer::default() }).to_vec();
    let mut w = World::new(data, 7, &MatchSetup { players, ..MatchSetup::default() }).expect("binds");
    let prefs = ViewPrefs { team_skins, ..ViewPrefs::default() };
    let mut poser = ViewPoser::new_local(&store, &w, 0, false, &prefs).expect("the views");
    let (mut fighters, mut actors) = (Vec::<FighterPose>::new(), Vec::new());
    for _ in 0..30 {
        w.step(&[InputState::default(), InputState::default()]);
        poser.place(&w);
        poser.present(&w, 1.0, &mut fighters, &mut actors);
        w.events.clear();
    }
    let glow = |id: u32| {
        let f = fighters.iter().find(|f| f.fighter == id).expect("the fighter is drawn");
        // Team overrides the Iron Giant's eye colour even when both sets use C017_Base_MIC.
        for mat in &f.meshes[0].materials {
            let tinted = mat.scalars.iter().any(|(name, _)| &**name == "Team");
            assert_eq!(tinted, team_skins, "Team override on {}", mat.path);
        }
        let value = |s: &[(Arc<str>, f32)]| s.iter().find(|(n, _)| &**n == "Emissive_Mult").map(|x| x.1);
        f.meshes[0].materials.iter().map(|m| value(&m.scalars)).collect()
    };
    Some(vec![glow(0), glow(1)])
}

#[test]
fn only_the_rage_component_puts_the_glow_out() {
    for team_skins in [true, false] {
        let Some(glow) = body_glow(["irongiant", "shaggy"], team_skins) else { return };
        assert!(!glow[0].is_empty() && glow[0].iter().all(Option::is_none), "the Iron Giant's body: {:?}", glow[0]);
        assert!(!glow[1].is_empty() && glow[1].iter().all(|v| *v == Some(0.0)), "Shaggy's body: {:?}", glow[1]);
    }
}

#[test]
fn garnets_intro_lights_her_and_leaves_her_out() {
    let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else {
        eprintln!("no dev store: skipped");
        return;
    };
    let keys = ["garnet", "shaggy"];
    let data = Arc::new(GameData::load(&store, &keys, "trainingroomsmall").expect("the gamedata kind loads"));
    let players = keys.map(|k| MatchPlayer { character: Some(k.into()), ..MatchPlayer::default() }).to_vec();
    let mut w = World::new(data, 7, &MatchSetup { players, ..MatchSetup::default() }).expect("binds");
    let mut poser = ViewPoser::new(&store, &w).expect("the views");
    let (mut fighters, mut actors) = (Vec::<FighterPose>::new(), Vec::new());
    let mut seen: Vec<Option<f32>> = Vec::new();
    mvs_sim::world::flow::intro_sequence(&mut w);
    for _ in 0..120 {
        w.step(&[InputState::default(), InputState::default()]);
        poser.place(&w);
        poser.present(&w, 1.0, &mut fighters, &mut actors);
        w.events.clear();
        let f = fighters.iter().find(|f| f.fighter == 0).expect("Garnet is drawn");
        let mut all = f.meshes.iter().flat_map(|m| &m.materials);
        let v = all.next().and_then(|m| m.scalars.iter().find(|(n, _)| &**n == "Emissive_Mult").map(|x| x.1));
        if seen.last() != Some(&v) {
            seen.push(v);
        }
    }
    let lit = seen.iter().position(|v| *v == Some(10.0)).expect("the glow comes on");
    assert!(seen[lit..].windows(2).all(|p| p[1] < p[0]), "it only fades: {seen:?}");
    assert_eq!(seen.last(), Some(&Some(0.0)), "{seen:?}");
}
