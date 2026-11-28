//! The swim layer (`mvs_view::swim`) finds two legs, two arms and a head on every fighter's rig of the dev store (Tom
//! and Jerry two of each, a four-legged body its front legs as arms), and a prop a hand holds keeps its place in
//! the hand under the layer's sway. Without the dev store it says so and passes.

use std::sync::Arc;

use mvs_data::GameData;
use mvs_store::Store;
use mvs_view::mesh::MeshInfo;
use mvs_view::skins;
use mvs_view::swim::{bone_cs, sculled, swim_bones};

const ROSTER: [&str; 23] = [
    "arya",
    "batman",
    "blackadam",
    "bugs",
    "creature",
    "finn",
    "garnet",
    "gizmo",
    "harley",
    "irongiant",
    "jake",
    "lebron",
    "marvin",
    "morty",
    "rick",
    "shaggy",
    "steven",
    "stripe",
    "superman",
    "taz",
    "tomandjerry",
    "velma",
    "wonderwoman",
];

fn body(store: &Store, key: &str) -> MeshInfo {
    let data = Arc::new(GameData::load(store, &[key], "trainingroomsmall").expect("the gamedata kind loads"));
    let skin =
        skins::skin_of(&data.chars[key].fighter, &skins::FighterDraws::load(store, key).expect("the draws"), None)
            .expect("the default skin");
    MeshInfo::load(store, &skin.mesh).expect("the main mesh")
}

#[test]
fn every_fighter_has_its_swim_bones() {
    let Ok(store) = Store::open(mvs_store::dev_store_dir()) else {
        eprintln!("no dev store: skipped");
        return;
    };
    for key in ROSTER {
        let body = body(&store, key);
        let parents = &body.skeleton.as_ref().expect("a skeletal mesh").parents;
        let bodies = if key == "tomandjerry" { 2 } else { 1 };
        let (legs, arms, heads, _) = swim_bones(body.bones(), parents, &body.rest);
        assert_eq!((legs, arms, heads), (2 * bodies, 2 * bodies, bodies), "{key}");
        let mut p = body.rest.clone();
        sculled(&mut p, body.bones(), parents, &body.rest, 0.7);
        assert!(p.r.iter().chain(&p.t).all(|v| v.is_finite()), "{key}");
    }
}

fn qmul(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

fn rotate(q: [f64; 4], v: [f64; 3]) -> [f64; 3] {
    let r = qmul(qmul(q, [v[0], v[1], v[2], 0.0]), [-q[0], -q[1], -q[2], q[3]]);
    [r[0], r[1], r[2]]
}

fn conj(q: [f64; 4]) -> [f64; 4] {
    [-q[0], -q[1], -q[2], q[3]]
}

#[test]
fn wonder_womans_sword_stays_in_her_hand() {
    let Ok(store) = Store::open(mvs_store::dev_store_dir()) else {
        eprintln!("no dev store: skipped");
        return;
    };
    let body = body(&store, "wonderwoman");
    let names = body.bones();
    let parents = &body.skeleton.as_ref().expect("a skeletal mesh").parents;
    let at = |n: &str| names.iter().position(|b| b == n).unwrap_or_else(|| panic!("{n}"));
    let (prop, wrist, root) = (at("fml_un_C_prop1"), at("fml_un_R_wrist"), at("Root"));
    assert_eq!(parents[prop], i32::try_from(root).expect("an index"));
    // the sword's bone in the right hand, a little off the wrist and turned, as a clip holds it
    let mut p = body.rest.clone();
    let (w, wr) = bone_cs(&p, parents, wrist);
    let (r, rr) = bone_cs(&p, parents, root);
    let want = ([w[0] + 0.03, w[1] - 0.02, w[2] + 0.01], qmul(wr, [0.0, 0.38, 0.0, 0.925]));
    let d = [want.0[0] - r[0], want.0[1] - r[1], want.0[2] - r[2]];
    let (lt, lr) = (rotate(conj(rr), d), qmul(conj(rr), want.1));
    #[allow(clippy::cast_possible_truncation)]
    {
        for (o, v) in p.t[prop * 3..prop * 3 + 3].iter_mut().zip(lt) {
            *o = v as f32;
        }
        for (o, v) in p.r[prop * 4..prop * 4 + 4].iter_mut().zip(lr) {
            *o = v as f32;
        }
    }
    let in_hand = |p: &mvs_view::anim::Pose| {
        let (h, hr) = bone_cs(p, parents, wrist);
        let (s, sr) = bone_cs(p, parents, prop);
        (rotate(conj(hr), [s[0] - h[0], s[1] - h[1], s[2] - h[2]]), qmul(conj(hr), sr))
    };
    let before = in_hand(&p);
    for c in [0.3, 0.9, 1.7] {
        let mut q = p.clone();
        sculled(&mut q, names, parents, &body.rest, c);
        assert!(bone_cs(&q, parents, wrist).0 != bone_cs(&p, parents, wrist).0, "the hand sways");
        let after = in_hand(&q);
        let off = (0..3).map(|k| (after.0[k] - before.0[k]).abs()).fold(0.0, f64::max);
        let turn = (0..4).map(|k| (after.1[k] - before.1[k]).abs()).fold(0.0, f64::max);
        assert!(off < 1e-3 && turn < 1e-3, "at {c}: moved {off}, turned {turn}");
    }
}
