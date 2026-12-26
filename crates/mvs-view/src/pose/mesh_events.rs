//! Resolve montage mesh changes against this fighter's loaded draws and
//! animation library. Run once before posing, never in the frame loop.
use super::{Clips, FighterDraws, MeshMap};
use mvs_data::{Value, fighter::FighterData};
use std::collections::{BTreeMap, BTreeSet};

#[cfg(test)]
mod tests;

struct Budget {
    links: usize,
    bones: usize,
}

fn check_clip(
    clips: &Clips,
    bones: &BTreeSet<String>,
    name: &str,
    endpoint: f64,
    budget: &mut Budget,
) -> Result<(), String> {
    budget.links = budget.links.checked_sub(1).ok_or("too many mesh animation links")?;
    let c = clips.get(name).ok_or_else(|| format!("unknown model clip {name}"))?;
    let clip = &clips.clips[c];
    if clip.additive || endpoint > clip.anim.length + 0.0001 {
        return Err(format!("expected a non-additive clip {name} covering {endpoint} seconds"));
    }
    // Same name match as Rig::bind, without binding every skeleton and
    // every clip in the library again for every animated prop.
    budget.bones = budget.bones.checked_sub(clip.anim.tracks).ok_or("too many mesh animation tracks")?;
    let names = &clips.skeletons[clip.skel].entry.bones;
    for i in 0..clip.anim.tracks {
        if let Ok(index) = usize::try_from(clip.anim.track_bone(i))
            && let Some(n) = names.get(index)
            && bones.contains(&n.to_ascii_lowercase())
        {
            return Ok(());
        }
    }
    Err(format!("clip {name} tracks no bones of this mesh"))
}

pub(super) fn validate_loaded(
    f: &FighterData,
    draws: &FighterDraws,
    meshes: &MeshMap,
    clips: &Clips,
) -> Result<(), String> {
    let mut bindings = BTreeMap::<&str, BTreeSet<&str>>::new();
    for n in f.montages.values().flat_map(|m| &m.notifies) {
        if !matches!(n.cls.as_str(), "AnimNotify_SubMeshSpawn_C" | "AnimNotify_SubMeshAnimChange_C") {
            continue;
        }
        let Some(anim) = n.p.get("Animation").and_then(Value::as_str) else { continue };
        let mesh = n.p.get("Mesh").and_then(Value::as_str).ok_or("animation without a montage mesh")?;
        bindings.entry(mesh).or_default().insert(anim);
    }
    let mut budget = Budget { links: 4096, bones: 1 << 20 };
    for (mesh, animations) in bindings {
        let (path, slots) = draws.actor(mesh, None).ok_or_else(|| format!("unknown mesh draw {mesh}"))?;
        let info = meshes.get(&path).ok_or_else(|| format!("missing mesh {mesh}"))?;
        if info.bones().is_empty()
            || !info.sections.iter().any(|s| !s.disabled && slots.get(s.slot).is_some_and(Option::is_some))
        {
            return Err(format!("{mesh}: expected a visible skeletal mesh"));
        }
        budget.bones = budget.bones.checked_sub(info.bones().len()).ok_or("too many montage mesh bones")?;
        let bones = info.bones().iter().map(|b| b.to_ascii_lowercase()).collect();
        for anim in animations {
            // Same precedence as montage_mesh::mesh_clip. A plain clip of the
            // same name must not hide a declared composite.
            let composite = f.mesh_composites.as_ref().and_then(|c| c.get(anim));
            if composite.is_some() && clips.get(anim).is_some() {
                return Err(format!("{mesh}: model clip shadows composite {anim}"));
            }
            let mut check = |key: &str, end| {
                check_clip(clips, &bones, key, end, &mut budget).map_err(|why| format!("{mesh}.{anim}: {why}"))
            };
            if let Some(c) = composite {
                for s in &c.segments {
                    check(&s.anim, s.a1)?;
                }
            } else if clips.get(anim).is_none()
                && let Some(m) = f.montages.get(anim)
            {
                let slot = m
                    .slots
                    .first()
                    .filter(|s| !s.segments.is_empty())
                    .ok_or_else(|| format!("{mesh}.{anim}: missing montage track"))?;
                for s in &slot.segments {
                    if s.a1 <= s.a0 {
                        return Err(format!("{mesh}.{anim}: montage meshes need a forward clip span"));
                    }
                    check(&s.anim, s.a0.max(s.a1))?;
                }
            } else {
                check(anim, 0.)?;
            }
        }
    }
    Ok(())
}
