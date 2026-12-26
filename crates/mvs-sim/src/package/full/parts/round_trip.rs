//! Read just the shared components and voice table. This exercises no fighter-specific hooks.
use super::super::{keys, voice::Voice};
use super::*;
use crate::{
    MatchSetup,
    fighter::match_side::{hold_slots, play_vo, skin_vo_data, vo_rows},
    names::Name,
    package::{Definition, lab_world},
    setup::MatchPlayer,
};
use std::sync::Arc;

const ID: &str = "mod.test.components";
const SOURCE: &str = "tomandjerry";

#[test]
#[ignore = "needs MVS_STORE"]
fn shared_components_keep_the_pawn_overrides_and_base_defaults() {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let source = mvs_data::char_data(&store, SOURCE).unwrap();
    let raw = serde_json::to_vec(&(Parts::project(&source), Voice::project(&source))).unwrap();
    keys::check(&raw).unwrap();
    let (parts, voice): (Parts, Voice) = serde_json::from_slice(&raw).unwrap();
    let mut d = crate::package::body(ID, Default::default());
    // Supply only the external links the component compiler resolves.
    d.fighter.skeleton = source.fighter.skeleton.clone();
    d.def.nav = source.def.nav.clone();
    let emote = parts.emote.as_ref().unwrap();
    d.fighter.montages.insert(emote.clone(), source.fighter.montages[emote].clone());
    parts.install(&mut d).unwrap();
    voice.install(&mut d).unwrap();
    assert_eq!(hold_slots(&d), hold_slots(&source));
    let c = &d.fighter.components;
    for (name, component) in [(REFLECT, &c.base[REFLECT]), (DAMAGE, &c.pawn[DAMAGE]), (HIT, &c.pawn[HIT])] {
        let native = source.fighter.components.pawn[name].p.as_obj().unwrap();
        for (field, value) in component.p.as_obj().unwrap() {
            assert_eq!(value, &native[field], "{name}.{field}");
        }
    }
    for key in [RAGE, ALLY, PASSIVE, FIREWALL] {
        assert!(!c.pawn.contains_key(key), "unexpected component {key}");
    }
    let key = "EvadeInvulnerabilityRechargeTime";
    assert_eq!(d.fighter.pawn[key], source.fighter.base[key]);
    assert_eq!(serde_json::to_vec(&Voice::project(&d)).unwrap(), serde_json::to_vec(&Voice::project(&source)).unwrap());
}

#[test]
#[ignore = "needs MVS_STORE"]
fn imported_silent_lines_consume_the_same_fighter_draws() {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &[SOURCE], "trainingroomsmall").unwrap();
    let native = &data.chars[SOURCE];
    let mut def = Definition::new(ID, Default::default()).unwrap();
    let raw = serde_json::to_vec(&Voice::project(native)).unwrap();
    let voice: Voice = serde_json::from_slice(&raw).unwrap();
    voice.install(Arc::make_mut(&mut def.0)).unwrap();
    let expected = skin_vo_data(def.data(), def.data(), None);
    for skin in native.skin_audio.as_ref().unwrap().skins.keys() {
        let actual = skin_vo_data(native, native, Some(skin));
        assert_eq!((actual.ally, actual.enemy, actual.rows), (expected.ally, expected.enemy, expected.rows), "{skin}");
    }
    let setup = MatchSetup {
        players: [ID, SOURCE].map(|key| MatchPlayer { character: Some(key.into()), ..Default::default() }).into(),
        ..Default::default()
    };
    let mut w = lab_world(data, 7, &setup, &[def]).unwrap();
    let (package, native) = (w.players[0], w.players[1]);
    let rows = vo_rows(&w, package).unwrap();
    assert_eq!(rows.len(), 52);
    assert!(rows.iter().all(|row| row.0.is_empty() && row.3.is_none() && row.4.is_none()));
    assert_eq!(Some(rows), vo_rows(&w, native));
    let events = w.events.len();
    for f in [package, native] {
        w.fighter_mut(f).rng.s = 7;
    }
    for _ in 0..64 {
        let before = w.fighter(package).rng.s;
        for f in [package, native] {
            assert!(!play_vo(&mut w, f, Name::NONE, &[], true));
        }
        assert_ne!(before, w.fighter(package).rng.s);
        assert_eq!(w.fighter(package).rng, w.fighter(native).rng);
    }
    assert_eq!(w.events.len(), events);
}
