//! A montage can change the animation of one of its spawned meshes. The
//! view resolves the mesh's own clips against its own skeleton at match load.
use mvs_data::{
    CharData, Value,
    fighter::{Map, MeshComposite, Montage, Notify, NotifyTick},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[cfg(test)]
mod tests;

const SPAWN: &str = "AnimNotify_SubMeshSpawn_C";
const CHANGE: &str = "AnimNotify_SubMeshAnimChange_C";

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct MeshEvents {
    composites: Map<MeshComposite>,
}

fn name(s: &str) -> bool {
    !s.trim().is_empty()
        && s.len() <= 256
        && !s.eq_ignore_ascii_case("None")
        && s.bytes().all(|b| (32..127).contains(&b))
}

// mesh_montage_at selects the last segment whose start it passed. A gap
// holds the previous key, an overlap hides the previous tail. Accept only
// contiguous cuts, allowing for the imported clocks' float32 precision.
fn composite(key: &str, c: &MeshComposite) -> Result<(), String> {
    if !(0.0001..=600.).contains(&c.length)
        || !(0.0001..=1000.).contains(&c.rate_scale)
        || !(1..=128).contains(&c.segments.len())
    {
        return Err(format!("mesh_events.composites.{key}: invalid length, rateScale or segment count"));
    }
    let mut end = 0.;
    let mut last = -1.;
    let mut loops = 0.;
    for (i, s) in c.segments.iter().enumerate() {
        loops += s.loops;
        if s.anim_type != "AnimSequence"
            || !name(&s.anim)
            || !(0.0..=600.).contains(&s.a0)
            || !(s.a0 < s.a1 && s.a1 <= 600.)
            || !(0.0001..=1000.).contains(&s.rate.abs())
            || !(1.0..=1024.).contains(&s.loops)
            || s.loops.fract() != 0.
            || loops > 1024.
            || !(s.start > last && s.start < c.length)
            || (i == 0 && s.start != 0.)
            || (s.start - end).abs() > 0.0001
        {
            return Err(format!("mesh_events.composites.{key}.segments[{i}]: expected a contiguous timed clip"));
        }
        last = s.start;
        end = s.start + (s.a1 - s.a0) * s.loops / s.rate.abs();
    }
    if (end - c.length).abs() > 0.0001 {
        return Err(format!("mesh_events.composites.{key}: segments must fill length"));
    }
    Ok(())
}

fn windows<'a>(m: &'a Montage, used: &mut BTreeSet<&'a str>, remaining: &mut usize) -> Result<(), String> {
    // Equal-time queued states can put a change before its spawn in the
    // imported array. Check both against the same clock, keep dispatch order.
    let mut spawned = BTreeMap::<&str, Vec<(usize, &Notify)>>::new();
    let mut changes = Vec::new();
    for (i, n) in m.notifies.iter().enumerate() {
        if !matches!(n.cls.as_str(), SPAWN | CHANGE) {
            continue;
        }
        *remaining = remaining.checked_sub(1).ok_or("timeline exceeds 4096 mesh events")?;
        let at = format!("{}.notifies[{i}]", m.name);
        let mesh =
            n.p.get("Mesh")
                .and_then(Value::as_str)
                .filter(|s| name(s))
                .ok_or_else(|| format!("{at}.Mesh: expected a local mesh name"))?;
        if let Some(clip) = n.p.get("Animation").and_then(Value::as_str) {
            if !name(clip) {
                return Err(format!("{at}.Animation: invalid clip name"));
            }
            used.insert(clip);
        }
        if n.cls == CHANGE {
            changes.push((i, mesh, n));
        } else {
            let list = spawned.entry(mesh).or_default();
            if list.last().is_some_and(|(_, prev)| prev.t + prev.dur > n.t) {
                return Err(format!("{at}.Mesh: overlapping spawns of {mesh} on this montage"));
            }
            list.push((i, n));
        }
    }
    for (i, mesh, n) in changes {
        let at = format!("{}.notifies[{i}]", m.name);
        if n.tick != NotifyTick::Queued || n.seq.is_some() {
            return Err(format!("{at}: expected a queued montage mesh animation change"));
        }
        // The timeline has already checked notify order. Resolve a change
        // against the latest spawn, never an actor or a peer's montage.
        let windows = spawned.get(mesh).map_or(&[][..], Vec::as_slice);
        let cut = windows.partition_point(|(_, s)| s.t <= n.t);
        let Some(&(j, spawn)) = windows[..cut].last().filter(|(_, s)| n.t < s.t + s.dur) else {
            return Err(format!("{at}.Mesh: {mesh} needs an active spawn on this montage"));
        };
        // In the imported timelines a change placed before the equal-time
        // spawn restates its starting clip. A different change would be lost.
        let looping = |s: &Notify| s.p.get("LoopAnimation").and_then(Value::as_bool).unwrap_or(false);
        if j > i
            && (n.p.get("Animation").and_then(Value::as_str) != spawn.p.get("Animation").and_then(Value::as_str)
                || looping(n) != looping(spawn))
        {
            return Err(format!("{at}: change the animation after spawning {mesh}"));
        }
    }
    Ok(())
}

impl MeshEvents {
    #[cfg(feature = "package-parity")]
    pub(super) fn project(d: &CharData) -> Self {
        Self { composites: d.fighter.mesh_composites.clone().unwrap_or_default() }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.composites.is_empty()
    }

    pub(super) fn install(self, d: &mut CharData) -> Result<(), String> {
        if self.composites.len() > 128 || self.composites.values().map(|c| c.segments.len()).sum::<usize>() > 1024 {
            return Err("mesh_events exceeds 128 composites or 1024 segments".into());
        }
        let mut used = BTreeSet::new();
        let mut remaining = 4096;
        for m in d.fighter.montages.values() {
            windows(m, &mut used, &mut remaining)?;
        }
        let mut seen = BTreeSet::new();
        for (key, c) in &self.composites {
            if !name(key)
                || !seen.insert(key.to_ascii_lowercase())
                || d.boxes.anims.contains_key(key)
                || d.fighter.montages.contains_key(key)
                || !used.contains(key.as_str())
            {
                return Err(format!("mesh_events.composites.{key}: invalid, ambiguous or unused name"));
            }
            composite(key, c)?;
            for s in &c.segments {
                if self.composites.contains_key(&s.anim) || d.fighter.montages.contains_key(&s.anim) {
                    return Err(format!("mesh_events.composites.{key}: {} must be a clip", s.anim));
                }
            }
        }
        d.fighter.mesh_composites = (!self.is_empty()).then_some(self.composites);
        Ok(())
    }
}
