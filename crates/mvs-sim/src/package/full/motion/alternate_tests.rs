//! Binding and switching a second locomotion set on submesh visibility.
use super::*;

const ID: &str = "mod.test.motion";
const HIDDEN: &str = "unloaded";
const MESH: &str = "satchel";

fn alternate(mut m: Motion) -> Motion {
    m.sub_meshes.push(MESH.into());
    m.alternate = Some(Alternate { visible_tag: MESH.into(), hidden_set: HIDDEN.into() });
    let mut anim = m.anim.clone();
    anim.idle = m.anim.run.clone();
    anim.fall = m.anim.run.clone();
    m.anim_sets = Some([(HIDDEN.into(), anim)].into());
    m.timings = Some([(HIDDEN.into(), m.timing.clone())].into());
    m.blend = Some(AnimSetBlend {
        on_true: "base".into(),
        on_false: HIDDEN.into(),
        blend_time: [("base".into(), 0.25), (HIDDEN.into(), 0.125)].into(),
        blend_type: "Linear".into(),
        reset_child_on_activation: false,
    });
    m
}

#[test]
fn installs_only_the_declared_alternate_and_its_timing() {
    let mut d = crate::package::body(ID, Default::default());
    let mut m = alternate(Motion::project(&d));
    m.timings.as_mut().unwrap().get_mut(HIDDEN).unwrap().run_rate_land = !m.timing.run_rate_land;
    let json = serde_json::to_vec(&m).unwrap();
    let m: Motion = serde_json::from_slice(&json).unwrap();
    m.install(&mut d).unwrap();
    assert_eq!(d.fighter.pawn[TAG].as_str(), Some(MESH));
    let timing = &d.def_extra.anim_sets.as_ref().unwrap()[HIDDEN];
    assert_ne!(timing.run_rate_land, d.def_extra.anim.run_rate_land);
    assert_eq!(d.def.anim_sets.as_ref().unwrap()[HIDDEN].idle, d.def.anim.run);
    assert_eq!(d.def.anim_set_blend.as_ref().unwrap().blend_time[HIDDEN], 0.125);
}

#[test]
fn rejects_unknown_or_unreachable_alternates_and_bad_blends() {
    let check = |edit: fn(&mut Motion), expected: &str| {
        let mut d = crate::package::body(ID, Default::default());
        let mut m = alternate(Motion::project(&d));
        edit(&mut m);
        let why = m.install(&mut d).unwrap_err();
        assert!(why.contains(expected), "{why}");
    };
    check(|m| m.alternate.as_mut().unwrap().visible_tag = "unknown".into(), "visible_tag");
    check(|m| m.alternate.as_mut().unwrap().hidden_set = "base".into(), "hidden_set");
    check(|m| m.anim_sets = None, "anim_sets");
    check(
        |m| {
            m.anim_sets.as_mut().unwrap().insert("extra".into(), m.anim.clone());
        },
        "anim_sets",
    );
    check(|m| m.timings = None, "timings");
    check(|m| m.timings.as_mut().unwrap().get_mut(HIDDEN).unwrap().alt_idle_delay = Some(-1.), "alt_idle_delay");
    check(|m| m.anim_sets.as_mut().unwrap().get_mut(HIDDEN).unwrap().idle = Some("missing".into()), "idle");
    check(|m| m.blend = None, "blend");
    check(|m| m.blend.as_mut().unwrap().on_true = HIDDEN.into(), "onTrue");
    check(|m| m.blend.as_mut().unwrap().on_false = "base".into(), "onFalse");
    check(|m| m.blend.as_mut().unwrap().blend_type = "Cubic".into(), "blendType");
    check(|m| m.blend.as_mut().unwrap().reset_child_on_activation = true, "resetChildOnActivation");
    check(
        |m| {
            m.blend.as_mut().unwrap().blend_time.insert("extra".into(), 0.1);
        },
        "blendTime",
    );
    check(
        |m| {
            m.blend.as_mut().unwrap().blend_time.insert("base".into(), -1.);
        },
        "blendTime.base",
    );
    check(
        |m| {
            m.blend.as_mut().unwrap().blend_time.insert(HIDDEN.into(), f64::INFINITY);
        },
        "blendTime.unloaded",
    );
    check(
        |m| {
            m.nav_sets.insert(HIDDEN.into(), m.nav.clone());
        },
        "nav_sets",
    );
}

#[cfg(feature = "package-parity")]
#[test]
#[ignore = "needs MVS_STORE"]
fn alternate_preserves_both_imported_sets() {
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &["tomandjerry"], "trainingroomsmall").unwrap();
    let source = &data.chars["tomandjerry"];
    let mut d = crate::package::body(ID, Default::default());
    d.boxes = source.boxes.clone();
    let motion = Motion::project_with_alternate(source, "jerrymesh", "noJerry");
    let json = serde_json::to_vec(&motion).unwrap();
    let motion: Motion = serde_json::from_slice(&json).unwrap();
    motion.install(&mut d).unwrap();
    let sets = |d: &CharData| {
        serde_json::to_value((&d.def.anim, &d.def.anim_sets, &d.def.anim_set_blend, &d.def_extra.anim_sets)).unwrap()
    };
    assert_eq!(sets(&d), sets(source));
}

#[cfg(feature = "package-parity")]
#[test]
#[ignore = "needs MVS_STORE"]
fn alternate_switches_only_on_preupdate_and_rewinds() {
    use crate::{
        MatchSetup, fighter,
        package::{Definition, lab_world, reference_source},
        setup::MatchPlayer,
        snapshot::SnapshotRing,
        state::hash_of,
    };
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").unwrap();
    let (json, samples) = reference_source(&data.chars["shaggy"]);
    let mut doc: serde_json::Value = serde_json::from_slice(&json).unwrap();
    let m = serde_json::from_value(doc["motion"].take()).unwrap();
    doc["motion"] = serde_json::to_value(alternate(m)).unwrap();
    let def = Definition::new(ID, Default::default())
        .unwrap()
        .with_simulation(&serde_json::to_vec(&doc).unwrap(), &samples)
        .unwrap();
    let setup = MatchSetup {
        players: [ID, "shaggy"].map(|key| MatchPlayer { character: Some(key.into()), ..Default::default() }).into(),
        ..Default::default()
    };
    let mut w = lab_world(data, 7, &setup, &[def]).unwrap();
    let f = w.players[0];
    let tag = w.lit(MESH);
    let alt = SetRef::Named(w.lit(HIDDEN));
    let update = w.fighter(f).hooks.char.anim_update.unwrap();
    assert_eq!(fighter::anim_set(&w, f), SetRef::Base);
    w.fighter_mut(f).pose.sub_hidden.insert(tag);
    update(&mut w, f, 1., false);
    assert!(visible(&w, f, MESH));
    assert_eq!(fighter::anim_set(&w, f), SetRef::Base);
    update(&mut w, f, 1., true);
    assert!(!visible(&w, f, MESH));
    assert_eq!(fighter::anim_set(&w, f), alt);
    let a = &w.fighter(f).anim;
    assert_eq!(a.loco_anim, w.lit(w.char_data(f).def.anim.run.as_ref().unwrap()));
    assert_eq!(a.loco_blend, (0.125, false));
    let generation = a.loco_gen;
    update(&mut w, f, 1., true);
    assert_eq!(w.fighter(f).anim.loco_gen, generation);
    w.fighter_mut(f).pose.sub_hidden.shift_remove(&tag);
    w.fighter_mut(f).vis.invisible = true;
    update(&mut w, f, 1., true);
    assert_eq!(fighter::anim_set(&w, f), alt);
    let mut ring = SnapshotRing::new(1, &w);
    ring.save(0, &w);
    let replay = |w: &mut World| {
        w.fighter_mut(f).vis.invis_shown = Some([tag].into());
        assert!(!visible(w, f, MESH));
        update(w, f, 1., true);
        assert_eq!(fighter::anim_set(w, f), SetRef::Base);
        assert!(visible(w, f, MESH));
        assert_eq!(w.fighter(f).anim.loco_blend, (0.25, false));
        hash_of(w)
    };
    let hash = replay(&mut w);
    assert!(ring.load(0, &mut w));
    assert_eq!(fighter::anim_set(&w, f), alt);
    assert_eq!(hash, replay(&mut w));
}
