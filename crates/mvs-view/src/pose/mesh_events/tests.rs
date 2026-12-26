//! Validate the clip the mesh player actually selects before the first pose.
use super::*;

#[test]
fn missing_clip_and_exhausted_budget_are_distinct_errors() {
    let mut budget = Budget { links: 1, bones: 8 };
    let clips = Clips::default();
    let bones = BTreeSet::new();
    assert!(check_clip(&clips, &bones, "Turn", 0., &mut budget).unwrap_err().contains("unknown model clip Turn"));
    assert!(check_clip(&clips, &bones, "Turn", 0., &mut budget).unwrap_err().contains("too many"));
}

#[cfg(feature = "package-parity")]
#[test]
#[ignore = "needs MVS_STORE"]
fn imported_mesh_events_bind_direct_and_composite_clips() {
    use crate::{
        mesh::MeshInfo,
        montage_mesh::{MeshClip, mesh_clip, mesh_montage_at},
    };
    let store = mvs_store::Store::open(std::env::var("MVS_STORE").unwrap()).unwrap();
    let native = mvs_data::char_data(&store, "tomandjerry").unwrap();
    let f = &native.fighter;
    let draws = FighterDraws::load(&store, &native.key).unwrap();
    let mut meshes = MeshMap::default();
    let mut paths = BTreeSet::new();
    let composites = f.mesh_composites.as_ref().unwrap();
    for n in f.montages.values().flat_map(|m| &m.notifies) {
        if !matches!(n.cls.as_str(), "AnimNotify_SubMeshSpawn_C" | "AnimNotify_SubMeshAnimChange_C") {
            continue;
        }
        let Some(anim) = n.p.get("Animation").and_then(Value::as_str) else { continue };
        let (path, _) = draws.actor(n.p["Mesh"].as_str().unwrap(), None).unwrap();
        meshes.insert(path.clone(), MeshInfo::shared(&store, &path).unwrap());
        if let Some(c) = composites.get(anim) {
            paths.extend(c.segments.iter().map(|s| s.anim.as_str()));
        } else {
            paths.insert(anim);
        }
    }
    let mut clips = Clips::load(&store, paths.into_iter().map(|k| (k, f.paths.clips[k].as_str()))).unwrap();
    validate_loaded(f, &draws, &meshes, &clips).unwrap();
    let (key, c) = composites.iter().next().unwrap();
    let Some(MeshClip::Montage(player)) = mesh_clip(&clips, f, Some(key)) else { panic!("no mesh montage") };
    let first = &c.segments[0].anim;
    let index = clips.get(first).unwrap();
    assert_eq!(mesh_montage_at(&player, 0., true).0, index);
    clips.by_name.insert(key.clone(), index);
    assert!(validate_loaded(f, &draws, &meshes, &clips).unwrap_err().contains("shadows composite"));
    clips.by_name.shift_remove(key);
    clips.by_name.shift_remove(first);
    assert!(validate_loaded(f, &draws, &meshes, &clips).unwrap_err().contains(first.as_str()));
    clips.by_name.insert(first.clone(), index);
    clips.clips[index].additive = true;
    assert!(validate_loaded(f, &draws, &meshes, &clips).unwrap_err().contains("non-additive"));
}
