//! Mesh names are local to the rig. All objects share the bind skeleton.
use super::*;
use std::ops::Range;

// Fail during parsing. A small JSON value such as a null UV entry can
// otherwise allocate many times the rig's size before validation.
pub(super) fn bounded<'de, D, T, const N: usize>(de: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    struct Items<T, const LIMIT: usize>(std::marker::PhantomData<T>);
    impl<'de, T: Deserialize<'de>, const LIMIT: usize> serde::de::Visitor<'de> for Items<T, LIMIT> {
        type Value = Vec<T>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            write!(f, "at most {LIMIT} entries")
        }
        fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Vec<T>, A::Error> {
            let mut list = Vec::new();
            while let Some(item) = seq.next_element()? {
                if list.len() == LIMIT {
                    return Err(serde::de::Error::invalid_length(LIMIT + 1, &self));
                }
                list.push(item);
            }
            Ok(list)
        }
    }
    de.deserialize_seq(Items::<T, N>(std::marker::PhantomData))
}

#[derive(Clone, Debug, Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Mesh {
    pub(super) name: String,
    pub(super) first: usize,
    pub(super) count: usize,
}

/// An exclusion on the same zero-based output clock as the clip's poses.
/// Resolve names when loading so a seek needs only the new frame number.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct HideWindow {
    pub(super) mesh: String,
    start: usize,
    end: usize,
    #[serde(skip)]
    triangles: (usize, usize),
}

impl Clip {
    pub(super) fn visibility_rules(&self) -> usize {
        self.hide_meshes.len() + self.hide_windows.len()
    }
}

impl Rig {
    pub(super) fn validate_library(&mut self) -> Result<(), String> {
        let mut meshes = BTreeMap::new();
        let mut next = 0;
        for m in &self.meshes {
            if !(1..=128).contains(&m.name.len())
                || m.first != next
                || m.count == 0
                || m.count > self.triangle_count() - next
            {
                return Err("expected unique mesh names and contiguous triangle ranges".into());
            }
            next += m.count;
            if meshes.insert(&m.name, (m.first, next)).is_some() {
                return Err(format!("duplicate mesh name {}", m.name));
            }
        }
        if !self.meshes.is_empty() && next != self.triangle_count() {
            return Err("mesh ranges must cover the entire rig".into());
        }
        for (name, c) in &mut self.clips {
            if let Some(key) = c.hide_meshes.iter().find(|key| !meshes.contains_key(key)) {
                return Err(format!("clip {name} hides unknown mesh {key}"));
            }
            let mut ends = BTreeMap::new();
            for w in &mut c.hide_windows {
                let Some(&range) = meshes.get(&w.mesh) else {
                    return Err(format!("clip {name} hides unknown mesh {}", w.mesh));
                };
                if c.hide_meshes.contains(&w.mesh)
                    || w.start >= w.end
                    || w.end > c.frames
                    || ends.insert(&w.mesh, w.end).is_some_and(|end| w.start < end)
                {
                    return Err(format!("clip {name} has invalid or conflicting hide windows for {}", w.mesh));
                }
                w.triangles = range;
            }
        }
        Ok(())
    }

    pub(super) fn visible(&self, p: &Pose<'_>) -> impl Iterator<Item = Range<usize>> {
        let mut hidden: Vec<_> = self
            .parts
            .iter()
            .filter(|part| self.hidden(part, p))
            .map(|part| (part.first, part.first + part.count))
            .collect();
        if !p.clip.hide_meshes.is_empty() {
            hidden.extend(
                self.meshes
                    .iter()
                    .filter(|m| p.clip.hide_meshes.contains(&m.name))
                    .map(|m| (m.first, m.first + m.count)),
            );
        }
        if p.clip.visibility_rules() != 0 {
            hidden.extend(
                p.clip.hide_windows.iter().filter(|w| w.start <= p.frame && p.frame < w.end).map(|w| w.triangles),
            );
            hidden.sort_unstable();
        }
        let length = self.triangle_count();
        let mut start = 0;
        hidden.into_iter().chain([(length, length)]).filter_map(move |(a, b)| {
            let range = start..a;
            start = start.max(b);
            (!range.is_empty()).then_some(range)
        })
    }
}
