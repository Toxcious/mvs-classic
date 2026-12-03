//! The Skeletons' translation retargeting on the dev store (`anim.rs` Retarget): the two Skeletons of the build with
//! bones in mode AnimationRelative, Jake's house and Tree Fort's 1v1 deck, played on meshes whose rest differs from
//! the Skeleton's reference pose. Without the dev store each test says so and passes.

use mvs_view::anim::{Clips, Pose, Rig, sample_clip};
use mvs_view::mesh::MeshInfo;

fn store() -> Option<mvs_store::Store> {
    match mvs_store::Store::open(mvs_store::dev_store_dir()) {
        Ok(s) => Some(s),
        Err(_) => {
            eprintln!("no dev store: skipped");
            None
        }
    }
}

/// The animation entry whose object is `name`.
fn clip_path(store: &mvs_store::Store, name: &str) -> String {
    let pack = store.kind("animation").expect("the animation kind");
    let end = format!(".{name}");
    pack.paths().find(|p| p.ends_with(&end)).unwrap_or_else(|| panic!("no animation {name}")).to_owned()
}

/// Clip `c` sampled over mesh `m`'s rig at `time`.
fn sample(clips: &mut Clips, c: usize, m: &MeshInfo, time: f64) -> (Rig, Pose) {
    let rig = Rig::bind(clips, m.bones().to_vec());
    let mut out = Pose::new(m.bones().len());
    sample_clip(clips, c, &rig, &m.rest, time, &mut out, -1);
    (rig, out)
}

/// Jake_House_Skeleton (its root Animation, the other bones AnimationRelative): the Car and the Boat play the House's
/// keys moved by their rest's difference from the House's (what jake.rs added by hand before the rule was shared),
/// and the House plays its keys as they are.
#[test]
fn the_jake_house_meshes_play_the_house_keys_by_their_rest() {
    let Some(store) = store() else { return };
    let dir = "/Game/Panda_Main/Characters/Jake/SubMeshes/JakeHouse";
    let mesh = |n: &str| MeshInfo::load(&store, &format!("{dir}/{n}.{n}")).expect("the house mesh");
    let house = mesh("Jake_House");
    let names = ["JakeHouse_Intro", "JakeHouse_Idle"];
    let paths: Vec<String> = names.iter().map(|n| clip_path(&store, n)).collect();
    let mut clips =
        Clips::load(&store, names.iter().zip(&paths).map(|(n, p)| (*n, p.as_str()))).expect("the house clips");
    let hs = house.skeleton.as_ref().expect("a skeletal mesh");
    let root = hs.parents.iter().position(|&p| p < 0).unwrap();
    // the House's rest is the Skeleton's reference pose: it plays its keys as they are
    let sk = &clips.skeletons[clips.clips[0].skel].entry;
    for (i, n) in hs.bones.iter().enumerate() {
        let s = sk.bone_index(n).expect("a Skeleton bone");
        for k in 0..10 {
            let d = (hs.pose[i * 10 + k] - sk.pose[s * 10 + k]).abs();
            assert!(d < 1e-3, "Jake_House {n}: its rest is off the Skeleton's by {d} (value {k})");
        }
    }
    for other in ["Jake_Car", "Jake_Boat"] {
        let m = mesh(other);
        for (c, clip) in names.iter().enumerate() {
            let len = clips.clips[c].anim.length;
            for k in 0..=8 {
                let t = len * f64::from(k) / 8.0;
                let (_, h) = sample(&mut clips, c, &house, t);
                let (_, o) = sample(&mut clips, c, &m, t);
                let mut worst = 0.0f32;
                for (i, n) in m.bones().iter().enumerate() {
                    let Some(hi) = house.bones().iter().position(|b| b == n) else { continue };
                    for a in 0..3 {
                        let d = if hi == root { 0.0 } else { m.rest.t[i * 3 + a] - house.rest.t[hi * 3 + a] };
                        worst = worst.max((o.t[i * 3 + a] - (h.t[hi * 3 + a] + d)).abs());
                        worst = worst.max((o.s[i * 3 + a] - h.s[hi * 3 + a]).abs());
                    }
                    let dot: f32 = (0..4).map(|a| o.r[i * 4 + a] * h.r[hi * 4 + a]).sum();
                    worst = worst.max(1.0 - dot.abs());
                }
                assert!(worst < 1e-5, "{other} {clip} at {t}: off the hand-made retarget by {worst}");
            }
        }
    }
}

/// Treehouse_TopPlatformSkelMesh_Skeleton (every bone AnimationRelative): its idle's planks are keyed at the
/// Skeleton's (2v2) reference pose, so on the 1v1 mesh each plank rests where the 1v1 mesh has it.
#[test]
fn the_1v1_tree_fort_deck_rests_at_its_own_mesh() {
    let Some(store) = store() else { return };
    let n = "Treehouse_TopPlatform_1v1_SkelMesh";
    let m = MeshInfo::load(&store, &format!("/Game/Panda_Main/Maps/Map_TreeHouse/TreeFortGeo/Version2/{n}.{n}"))
        .expect("the 1v1 deck mesh");
    let path = clip_path(&store, "Treehouse_TopPlatform_Idle");
    let mut clips = Clips::load(&store, [("Idle", path.as_str())]).expect("the deck idle");
    let (_, p) = sample(&mut clips, 0, &m, 0.0);
    let mut worst = 0.0f32;
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    let sk = &clips.skeletons[0].entry;
    for i in 0..m.bones().len() {
        let s = sk.bone_index(&m.bones()[i]).expect("a Skeleton bone");
        eprintln!(
            "{}: the Skeleton's X {} cm, the 1v1 mesh's {} cm",
            m.bones()[i],
            sk.pose[s * 10],
            m.skeleton.as_ref().unwrap().pose[i * 10]
        );
        for a in 0..3 {
            worst = worst.max((p.t[i * 3 + a] - m.rest.t[i * 3 + a]).abs());
        }
        lo = lo.min(p.t[i * 3]);
        hi = hi.max(p.t[i * 3]);
    }
    eprintln!("1v1 deck: bone X {lo}..{hi} m (local), largest move from the mesh's rest {worst} m");
    assert!(worst < 1e-4, "the 1v1 deck's planks are off its rest by {worst} m");
}
