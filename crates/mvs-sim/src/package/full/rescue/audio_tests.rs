//! A saved ally keeps its own emitter and the original perk owner's audio bank.
use super::*;
use crate::{
    MatchSetup,
    combat::{
        buffs::{buff_mut, buff_of},
        holds::pull_tick,
    },
    package::{Definition, lab_world, reference_source},
    setup::{MatchPlayer, TeamStyle},
};
use serde_json::json;

#[test]
#[ignore = "needs MVS_STORE"]
fn saved_ally_uses_the_perk_bank_for_both_pulls_and_expiry() {
    const A: &str = "mod.test.return";
    const B: &str = "mod.test.other";
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let mut data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
    data.buff_defaults = Some(mvs_data::shared(&store, mvs_data::path::BUFF_DEFAULTS).unwrap());
    let (src, samples) = reference_source(&data.chars["shaggy"]);
    let mut doc: serde_json::Value = serde_json::from_slice(&src).unwrap();
    doc["status"]["perks"] = json!({"return":{"buffs":["@rescue"],"spawnOnAllies":false}});
    doc["status"]["rescue"] = json!({"window":{"duration":2.5,"pull_time":0.2,"team":true,
        "appear_sound":"pkg_in","vanish_sound":"pkg_out","appear_fx":"Arrival","vanish_fx":"Leave"}});
    let source = serde_json::to_vec(&doc).unwrap();
    let defs =
        [A, B].map(|key| Definition::new(key, Default::default()).unwrap().with_simulation(&source, &samples).unwrap());
    let players = [("shaggy", 0), (B, 1), (A, 0), (A, 1)].map(|(key, team)| MatchPlayer {
        character: Some(key.into()),
        team: Some(team),
        perks: if key == A { vec![format!("{A}#return")] } else { vec![] },
        ..Default::default()
    });
    let mut w = lab_world(
        data,
        7,
        &MatchSetup { team_style: TeamStyle::TwoVsTwo, players: players.into(), ..Default::default() },
        &defs,
    )
    .unwrap();
    for (receiver, sender) in [(0, 2), (1, 3)] {
        let ally = w.players[receiver];
        let owner = w.players[sender];
        let emitter = w.fighter(ally).id;
        let bank = w.fighter(owner).id;
        let cls = class(&w, owner, SAVED).unwrap();
        let before = w.clone();
        let replay = |w: &mut World| {
            w.events.clear();
            assert!(save(w, ally));
            for _ in 0..15 {
                if w.fighter(ally).moves.pull.is_some() {
                    pull_tick(w, ally);
                }
            }
            let active = buff_of(w, ally, cls).unwrap();
            buff_mut(w, active).unwrap().frames = 1.;
            assert!(expire(w, ally));
            let posted: Vec<_> = w
                .events
                .iter()
                .filter_map(|e| match e {
                    Event::Sound { fighter, ev, x: Some(_), y: Some(_), .. }
                        if w.names.str(*ev).starts_with("pkg_") =>
                    {
                        Some((*fighter, w.names.str(*ev).to_owned()))
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(posted, ["out", "in", "out"].map(|ev| (emitter, format!("pkg_{bank}#pkg_{ev}"))));
            let fx: Vec<_> = w
                .events
                .iter()
                .filter_map(|e| match e {
                    Event::ItemFx { cls: key, vfx, .. } if *key == cls => Some(w.names.str(*vfx)),
                    _ => None,
                })
                .collect();
            assert_eq!(fx, ["Leave", "Arrival", "Leave"]);
            crate::state::hash_of(w)
        };
        let expected = replay(&mut w);
        w.clone_from(&before);
        assert_eq!(replay(&mut w), expected);
    }
}
