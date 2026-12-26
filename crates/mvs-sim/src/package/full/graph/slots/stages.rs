//! Validate the graph before the recursive update and pose walks. As in the
//! importer's anim_graph::cuts, a stage is a minimal set of slots that cuts
//! every path from a pose to a linked locomotion source.
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy)]
pub(super) enum Branch {
    Source,
    Sequence,
    Slot(usize, u128),
    Blend(usize, usize),
    // The chosen child comes first. Both still contribute structural cuts.
    Fixed(usize, usize),
    Base(usize, usize),
}

#[derive(Clone, Copy)]
enum Path {
    Live,
    Unselected,
    // Only the skipped layer of a layered blend can hold an unbound sequence.
    Overlay,
}

// Each slot name has one bit. None means this path has no linked source,
// Some([]) means it reaches a source and no slot can block the whole path.
type Cuts = Option<Vec<u128>>;

fn join(a: Cuts, b: Cuts) -> Result<Cuts, String> {
    let (a, b) = match (a, b) {
        (None, other) | (other, None) => return Ok(other),
        (Some(a), Some(b)) => (a, b),
    };
    if a.len() * b.len() > 1024 {
        return Err("graph.slots exceeds 1024 stage combinations".into());
    }
    let mut sets: Vec<_> = a.iter().flat_map(|x| b.iter().map(move |y| x | y)).collect();
    sets.sort_unstable_by_key(|s| s.count_ones());
    let mut keep = Vec::new();
    for s in sets {
        if !keep.iter().any(|&k| k & !s == 0) {
            keep.push(s);
            if keep.len() > 64 {
                return Err("graph.slots exceeds 64 stages at one node".into());
            }
        }
    }
    Ok(Some(keep))
}

struct Walk<'a> {
    tree: &'a [Branch],
    visiting: u128,
    visited: u128,
    active: u128,
    visits: usize,
}

impl Walk<'_> {
    fn cuts(&mut self, i: usize, path: Path) -> Result<Cuts, String> {
        let bit = 1u128 << i;
        if self.visiting & bit != 0 {
            return Err(format!("graph.slots cycle at node {i}"));
        }
        // The runtime revisits shared branches. Bound the expanded tree too.
        self.visits += 1;
        if self.visits > 1024 || self.visiting.count_ones() >= 32 {
            return Err("graph.slots exceeds 1024 visits or 32 levels".into());
        }
        self.visiting |= bit;
        self.visited |= bit;
        if matches!(path, Path::Live) {
            self.active |= bit;
        }
        let result = match self.tree[i] {
            Branch::Source => Some(Vec::new()),
            Branch::Sequence if matches!(path, Path::Overlay) => None,
            Branch::Sequence => return Err(format!("graph.slots unbound sequence on active path at {i}")),
            Branch::Slot(src, mask) => {
                let mut sets = self.cuts(src, path)?;
                if mask != 0
                    && let Some(s) = &mut sets
                {
                    s.retain(|c| c & mask == 0);
                    s.push(mask);
                }
                sets
            }
            Branch::Blend(a, b) => join(self.cuts(a, path)?, self.cuts(b, path)?)?,
            Branch::Fixed(a, b) => {
                let off = if matches!(path, Path::Overlay) { Path::Overlay } else { Path::Unselected };
                join(self.cuts(a, path)?, self.cuts(b, off)?)?
            }
            Branch::Base(a, b) => join(self.cuts(a, path)?, self.cuts(b, Path::Overlay)?)?,
        };
        self.visiting ^= bit;
        Ok(result)
    }
}

pub(super) fn check(
    tree: &[Branch],
    root: usize,
    stages: &[Vec<String>],
    bits: &BTreeMap<&str, u128>,
) -> Result<u128, String> {
    let mut walk = Walk { tree, visiting: 0, visited: 0, active: 0, visits: 0 };
    let expected = walk.cuts(root, Path::Live)?.unwrap_or_default();
    if walk.visited.count_ones() as usize != tree.len() {
        return Err("graph.slots has unreachable nodes".into());
    }
    let mut provided = BTreeSet::new();
    for stage in stages {
        let mut mask = 0;
        for slot in stage {
            mask |= *bits.get(slot.as_str()).ok_or_else(|| format!("graph.hold_stages unknown slot {slot}"))?;
        }
        provided.insert(mask);
    }
    if provided.len() != stages.len()
        || provided.len() != expected.len()
        || expected.iter().any(|s| !provided.contains(s))
    {
        return Err("graph.hold_stages does not match the slot tree and its always-update flags".into());
    }
    Ok(walk.active)
}
