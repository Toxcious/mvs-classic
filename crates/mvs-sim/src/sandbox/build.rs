//! Solid Lab pieces share the stage's runtime Floor collision. The edit list and
//! its stable spec IDs travel with the detached world and each of its snapshots.
use crate::fighter::{self, traces::solids};
use crate::world::stage;
use crate::{Real, World, math};
use indexmap::IndexMap;
use mvs_collision::{
    Ground,
    capsule::capsule_gap,
    solids::{poly_bounds, poly_floor},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

pub const UNIT: Real = 100.0;
pub const MIN: Real = UNIT * 0.5;
// A decoded piece uses less space than its saved JSON object. Bound
// deserialization to the Lab preset byte budget without limiting live builds.
const FILE_BLOCKS: usize = 4 * 1024 * 1024 / size_of::<Block>();
// Allow float round-off when centres and half extents are reconstructed from snapped edges.
const CONTACT: Real = 0.01;
// Tutorial specs start at zero. The enclosure uses 1000..1004 and fighter helpers use negative IDs.
const FIRST: i32 = 10_000;

mod interactions;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Kind {
    #[default]
    Block,
    Portal,
    Accelerator,
    BouncePad,
    Ship,
    ShieldWall,
    ShieldPlatform,
    Trap,
    Jack,
    Ice,
    Electric,
    Tunnel,
}

impl Kind {
    pub const ALL: [Self; 12] = [
        Self::Block,
        Self::Portal,
        Self::Accelerator,
        Self::BouncePad,
        Self::Ship,
        Self::ShieldWall,
        Self::ShieldPlatform,
        Self::Trap,
        Self::Jack,
        Self::Ice,
        Self::Electric,
        Self::Tunnel,
    ];

    pub fn size(self) -> [Real; 2] {
        match self {
            Self::Block => [UNIT, UNIT],
            Self::Portal => [195., 292.],
            Self::Accelerator => [90., 480.],
            Self::BouncePad => [410., 150.],
            Self::Ship => [864., 330.],
            Self::ShieldWall => [100., 325.],
            Self::ShieldPlatform => [400., 60.],
            Self::Trap => [260., 80.],
            Self::Jack => [100., 100.],
            Self::Ice => [470., 50.],
            Self::Electric => [430., 215.],
            Self::Tunnel => [300., 60.],
        }
    }

    pub fn paired(self) -> bool {
        matches!(self, Self::Portal | Self::Tunnel)
    }

    pub fn solid(self) -> bool {
        matches!(self, Self::Block | Self::Ship | Self::ShieldWall | Self::ShieldPlatform)
    }
}

pub fn peer(layout: &[Block], index: usize) -> Option<usize> {
    let kind = layout.get(index)?.kind;
    if !kind.paired() {
        return None;
    }
    let preceding = layout[..index].iter().rev().take_while(|b| b.kind == kind).count();
    let other = if preceding.is_multiple_of(2) { index + 1 } else { index - 1 };
    layout.get(other).filter(|b| b.kind == kind).map(|_| other)
}

pub fn overlaps(a: Block, b: Block) -> bool {
    overlap(a.ground(), b.ground())
}

/// Centre and full dimensions in the same centimetres as fighter positions.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Block {
    #[serde(default)]
    pub kind: Kind,
    #[serde(default)]
    pub turns: u8,
    pub x: Real,
    pub y: Real,
    pub w: Real,
    pub h: Real,
}

impl Block {
    /// Clockwise quarter turns in the fighting plane. Keep square blocks canonical.
    pub fn turned(mut self) -> Self {
        std::mem::swap(&mut self.w, &mut self.h);
        if self.kind != Kind::Block {
            self.turns = (self.turns + 1) & 3;
        }
        self
    }

    pub fn rotate_vector(self, [x, y]: [Real; 2]) -> [Real; 2] {
        match self.turns {
            1 => [y, -x],
            2 => [-x, -y],
            3 => [-y, x],
            _ => [x, y],
        }
    }

    pub fn local_vector(self, [x, y]: [Real; 2]) -> [Real; 2] {
        let [v, u] = self.rotate_vector([y, x]);
        [u, v]
    }

    fn ground(self) -> Ground {
        Ground {
            left: f64::from(self.x - self.w * 0.5),
            right: f64::from(self.x + self.w * 0.5),
            bottom: f64::from(self.y - self.h * 0.5),
            top: f64::from(self.y + self.h * 0.5),
        }
    }

    fn spec(self) -> stage::RuntimeSolidSpec {
        stage::RuntimeSolidSpec {
            cls: "LabBlock".into(),
            floor: true,
            center: [0.0, -self.x, self.y],
            half_extent: [UNIT * 0.5, self.w * 0.5, self.h * 0.5],
            rot: None,
            component: crate::name!("Floor"),
            flags: None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct State {
    contacts: interactions::Contacts,
    lifts: Vec<Lift>,
    blocks: Arc<[Block]>,
    ids: Arc<[i32]>,
    next: i32,
    // Spec to runtime array index. Movement resolves every fighter's list
    // of platforms many times per step. A linear search here costs n².
    slots: Arc<IndexMap<i32, usize>>,
}

pub(crate) fn slot(w: &World, id: i32) -> Option<usize> {
    w.sandbox.as_ref()?.build.slots.get(&id).copied()
}

/// Removing an enclosure floor or a fighter helper shifts the rest of the
/// runtime array. Build edits update the entire lookup at the end of the batch.
pub(crate) fn shifted(w: &mut World, index: usize) {
    let Some(s) = &mut w.sandbox else { return };
    if s.build.slots.last().is_some_and(|(_, &last)| last > index) {
        for slot in Arc::make_mut(&mut s.build.slots).values_mut() {
            if *slot > index {
                *slot -= 1;
            }
        }
    }
}

pub fn blocks(w: &World) -> &[Block] {
    w.sandbox.as_ref().map_or(&[], |s| s.build.blocks.as_ref())
}

pub(super) fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Block>, D::Error> {
    struct Layout;
    impl<'de> serde::de::Visitor<'de> for Layout {
        type Value = Vec<Block>;
        fn expecting(&self, out: &mut std::fmt::Formatter) -> std::fmt::Result {
            write!(out, "a Lab block layout")
        }
        fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Vec<Block>, A::Error> {
            if seq.size_hint().is_some_and(|n| n > FILE_BLOCKS) {
                return Err(serde::de::Error::custom("Block layout exceeds the preset budget"));
            }
            let mut pieces = Vec::new();
            while let Some(b) = seq.next_element()? {
                if pieces.len() == FILE_BLOCKS {
                    return Err(serde::de::Error::custom("Block layout exceeds the preset budget"));
                }
                pieces.push(b);
            }
            Ok(pieces)
        }
    }
    d.deserialize_seq(Layout)
}

fn overlap(a: Ground, b: Ground) -> bool {
    math::narrow(a.left) + CONTACT < math::narrow(b.right)
        && math::narrow(b.left) + CONTACT < math::narrow(a.right)
        && math::narrow(a.bottom) + CONTACT < math::narrow(b.top)
        && math::narrow(b.bottom) + CONTACT < math::narrow(a.top)
}

fn check_size(b: Block) -> Result<(), String> {
    if b.turns > 3 || (b.kind == Kind::Block && b.turns != 0) {
        return Err("Choose a valid rotation".into());
    }
    let size = if b.turns & 1 == 0 { [b.w, b.h] } else { [b.h, b.w] };
    if b.kind != Kind::Block && size != b.kind.size() {
        return Err("Use the original object size".into());
    }
    if !(-100_000.0..=100_000.0).contains(&b.x)
        || !(-100_000.0..=100_000.0).contains(&b.y)
        || !(MIN..=100_000.0).contains(&b.w)
        || !(MIN..=100_000.0).contains(&b.h)
    {
        return Err("Choose a valid block at least half a square wide and tall".into());
    }
    Ok(())
}

// Finite coordinates in numerical order, including one key for both zeros.
fn key(v: Real) -> u32 {
    if v < 0.0 { !v.to_bits() } else { v.to_bits() | (1 << 31) }
}

pub(super) fn check(layout: &[Block]) -> Result<(), String> {
    let mut pending = None;
    let mut edges = Vec::with_capacity(layout.len() * 2);
    for (i, &b) in layout.iter().enumerate() {
        check_size(b)?;
        if let Some(kind) = pending.take() {
            if kind != b.kind {
                return Err("Place both ends together".into());
            }
        } else if b.kind.paired() {
            pending = Some(b.kind);
        }
        let g = b.ground();
        edges.push((key(math::narrow(g.left) + CONTACT), true, i));
        edges.push((key(math::narrow(g.right)), false, i));
    }
    if pending.is_some() {
        return Err("Place the other end".into());
    }
    // Sweep from left to right, ending a rectangle before entering another
    // at a shared edge. Active vertical intervals are disjoint up to CONTACT,
    // so only the neighbours of a new interval can be its first overlap.
    edges.sort_unstable();
    let mut active = BTreeSet::<(u32, usize)>::new();
    for (_, start, i) in edges {
        let g = layout[i].ground();
        let k = (key(math::narrow(g.bottom)), i);
        if !start {
            active.remove(&k);
            continue;
        }
        let touches = |&(_, j): &(u32, usize)| overlap(g, layout[j].ground());
        if active.range(..k).next_back().is_some_and(touches) || active.range(k..).next().is_some_and(touches) {
            return Err("Objects cannot overlap".into());
        }
        active.insert(k);
    }
    Ok(())
}

fn stage_boxes(w: &World, mut visit: impl FnMut(Ground)) {
    visit(w.stage.ground);
    for p in &w.stage.stage_platforms {
        visit(Ground {
            left: f64::from(p.left),
            right: f64::from(p.right),
            top: f64::from(p.top),
            bottom: f64::from(p.bottom),
        });
    }
    if let Some(run) = &w.stage_run {
        for b in &run.boxes {
            if !b.dead && b.on(run) && b.flags & stage::SOLID_FLOOR != 0 {
                visit(b.ground(run));
            }
        }
    }
}

/// Nearest native floor height. Other Build pieces are snapped separately by the editor.
pub fn floor_y(w: &World, x: Real, y: Real) -> Option<Real> {
    let mut best = None;
    let mut consider = |top: Real| {
        if top.is_finite() && best.is_none_or(|t: Real| (top - y).abs() < (t - y).abs()) {
            best = Some(top);
        }
    };
    stage_boxes(w, |g| {
        if (g.left..=g.right).contains(&f64::from(x)) {
            consider(math::narrow(g.top));
        }
    });
    if let Some(run) = &w.stage_run {
        solids::with_solids(w, |all| {
            for p in &all.fighters {
                let s = &run.solids[p.solid as usize];
                if s.enabled && p.flags & stage::SOLID_FLOOR != 0 {
                    let (walk, top) = poly_floor(&p.poly, s.m.dx, s.m.dy, x, 0.0);
                    if walk {
                        consider(math::narrow(top));
                    }
                }
            }
        });
    }
    best
}

fn terrain(w: &World, old: &State) -> Vec<Ground> {
    let mut floors = Vec::new();
    stage_boxes(w, |g| floors.push(g));
    floors.extend(
        stage::runtime_floor_boxes(w)
            .filter(|s| s.state.enabled && !old.slots.contains_key(&s.spec))
            .map(|s| s.ground()),
    );
    floors
}

fn stage_overlap(w: &World, terrain: &[Ground], g: Ground) -> bool {
    if terrain.iter().any(|&other| overlap(g, other)) {
        return true;
    }
    let Some(run) = &w.stage_run else { return false };
    solids::with_solids(w, |all| {
        all.fighters.iter().any(|p| {
            let s = &run.solids[p.solid as usize];
            if !s.enabled || !overlap(g, poly_bounds(&p.poly, s.m.dx, s.m.dy)) {
                return false;
            }
            // The broad box supplied the two axis tests. Each remaining separating
            // axis is a normal of the convex, counter-clockwise stage polygon.
            let (xs, ys) = (&p.poly.xs, &p.poly.ys);
            (0..xs.len()).all(|i| {
                let j = (i + 1) % xs.len();
                let (x, y) = (math::narrow(xs[i]), math::narrow(ys[i]));
                let (nx, ny) = (y - math::narrow(ys[j]), math::narrow(xs[j]) - x);
                let px = math::narrow(if nx > 0.0 { g.right } else { g.left }) - s.m.dx;
                let py = math::narrow(if ny > 0.0 { g.top } else { g.bottom }) - s.m.dy;
                (px - x) * nx + (py - y) * ny > CONTACT * (nx.abs() + ny.abs())
            })
        })
    })
}

fn occupied(g: Ground, x: Real, y: Real, r: Real, half: Real) -> bool {
    math::narrow(capsule_gap(x, y, r, half, &g)) + CONTACT < r
}

pub(super) fn spawn_blocked(w: &World, x: Real, y: Real, r: Real, half: Real) -> bool {
    blocks(w).iter().enumerate().any(|(i, b)| b.kind.solid() && occupied(visible(w, i).ground(), x, y, r, half))
}

fn place(w: &World, terrain: &[Ground], b: Block) -> Result<(), String> {
    let bounds = w.stage.blast;
    let g = b.ground();
    if math::narrow(g.left) < bounds.left - CONTACT
        || math::narrow(g.right) > bounds.right + CONTACT
        || math::narrow(g.bottom) < bounds.bottom - CONTACT
        || math::narrow(g.top) > bounds.top + CONTACT
    {
        return Err("Keep the object inside the blast zones".into());
    }
    if stage_overlap(w, terrain, g) {
        return Err("Move the object clear of the stage".into());
    }
    if !b.kind.solid() {
        return Ok(());
    }
    // Only current bodies occupy space. A layout may deliberately cover a future spawn.
    for &f in w.pawns.as_ref().unwrap_or(&w.players) {
        let fi = w.fighter(f);
        let r = fighter::cap_radius(w, f);
        if fi.life.dead == 0.0 && occupied(g, fi.body.x, fighter::actor_y(w, f), r, fighter::capsule_half(w, f)) {
            return Err("Move the object clear of the fighter".into());
        }
    }

    Ok(())
}

/// Check a live preview against an already valid layout in one scan. When
/// moving a piece, the old footprint at its index no longer blocks placement.
pub fn validate_piece(w: &World, index: Option<usize>, piece: Block) -> Result<(), String> {
    check_size(piece)?;
    let old = &w.sandbox.as_ref().ok_or("Lab Tools are off")?.build;
    if let Some(i) = index
        && *old.blocks.get(i).ok_or("Choose an object")? == piece
    {
        return Ok(());
    }
    let g = piece.ground();
    if old.blocks.iter().enumerate().any(|(i, b)| Some(i) != index && overlap(b.ground(), g)) {
        return Err("Objects cannot overlap".into());
    }
    place(w, &terrain(w, old), piece)
}

struct Edit {
    ids: Vec<i32>,
    next: i32,
    removed: Vec<i32>,
}

fn plan(w: &World, layout: &[Block]) -> Result<Edit, String> {
    let old = &w.sandbox.as_ref().ok_or("Lab Tools are off")?.build;
    let shape = |b: &Block| (b.kind, b.turns, [b.x, b.y, b.w, b.h].map(key));
    let mut previous: BTreeMap<_, _> = old.blocks.iter().map(shape).zip(old.ids.iter().copied()).collect();
    let mut next = old.next.max(FIRST);
    let mut ids = Vec::with_capacity(layout.len());
    let mut floors: Option<Vec<Ground>> = None;
    for b in layout {
        // Checking only changed pieces keeps a rider or moving stage from
        // preventing unrelated edits. Reordering cannot detach a survivor.
        if let Some(id) = previous.remove(&shape(b)) {
            ids.push(id);
        } else {
            place(w, floors.get_or_insert_with(|| terrain(w, old)), *b)?;
            ids.push(next);
            next = next.checked_add(1).ok_or("Reset Lab Tools to place more objects")?;
        }
    }
    let mut removed: Vec<_> = previous.into_values().collect();
    removed.sort_unstable();
    Ok(Edit { ids, next, removed })
}

pub fn validate(w: &World, layout: &[Block]) -> Result<(), String> {
    check(layout)?;
    plan(w, layout).map(drop)
}

/// The command dispatcher already checked sizes and pairwise overlaps.
pub(super) fn replace(w: &mut World, layout: &[Block]) -> Result<(), String> {
    let Edit { ids, next, removed } = plan(w, layout)?;
    let first_new = w.sandbox.as_ref().expect("active Sandbox").build.next.max(FIRST);
    let mut added = Vec::new();
    // Floor additions append only. Stage them before detaching a single rider.
    let before = w.runtime_solids.as_ref().map(Vec::len);
    for (&id, &b) in ids.iter().zip(layout) {
        if id < first_new || !b.kind.solid() {
            continue;
        }
        if !stage::add_runtime_solid(w, id, &b.spec()) {
            if let Some(len) = before {
                w.runtime_solids.as_mut().expect("original floors").truncate(len);
            } else {
                w.runtime_solids = None;
            }
            return Err("That object could not be placed".into());
        }
        added.push(id);
    }
    if !removed.is_empty() {
        stage::remove_lab_floors(w, &removed);
    }
    super::physics::refresh_floors(w, &removed, &added);
    let slots: IndexMap<_, _> = w
        .runtime_solids
        .iter()
        .flatten()
        .enumerate()
        .filter_map(|(i, s)| (s.spec >= FIRST).then_some((s.spec, i)))
        .collect();
    let mut lifts = lifts(w, layout, &ids);
    let state = &mut w.sandbox.as_mut().expect("active Sandbox").build;
    for lift in &mut lifts {
        if let Some(old) = state.lifts.iter().find(|old| old.id == lift.id) {
            if old.travel == lift.travel {
                lift.phase = old.phase;
            } else if let Some(solid) = w.runtime_solids.as_mut().and_then(|l| l.get_mut(*slots.get(&lift.id)?)) {
                // A new obstruction changed this route. Dock only that ship before starting its new trip.
                let m = &mut solid.state.m;
                [m.dx, m.mx, m.vx, m.dy, m.my, m.vy] = [0.; 6];
            }
        }
    }
    state.contacts.edited(&removed);
    state.lifts = lifts;
    state.blocks = layout.into();
    state.ids = ids.into();
    state.next = next;
    state.slots = Arc::new(slots);
    Ok(())
}

/// Last successful activation of a spring or trap, for its reaction animation.
pub fn triggered_at(w: &World, index: usize) -> Option<i32> {
    let state = &w.sandbox.as_ref()?.build;
    state.contacts.activated.get(state.ids.get(index)?).copied()
}

/// Keep the saved anchor independent of the platform's travel and of undo history.
pub fn visible(w: &World, i: usize) -> Block {
    let state = &w.sandbox.as_ref().expect("active Lab Tools").build;
    let mut b = state.blocks[i];
    if b.kind == Kind::Ship
        && let Some(s) = w.runtime_solids.as_ref().and_then(|list| list.get(*state.slots.get(&state.ids[i])?))
    {
        b.x += s.state.m.dx;
        b.y += s.state.m.dy;
    }
    b
}

#[derive(Clone, Debug)]
struct Lift {
    id: i32,
    travel: [Real; 2],
    phase: u16,
}

fn lifts(w: &World, layout: &[Block], ids: &[i32]) -> Vec<Lift> {
    const HEADROOM: Real = 330.;
    const TRAVEL: Real = 650.;
    let mut result = Vec::new();
    for (&b, &id) in layout.iter().zip(ids).filter(|(b, _)| b.kind == Kind::Ship) {
        // Test the lift's path in its local frame. Opposite corners still
        // describe an axis-aligned rectangle after a quarter turn.
        let local = |x, y| b.local_vector([x - b.x, y - b.y]);
        let blast = w.stage.blast;
        let mut ceiling = math::max(local(blast.left, blast.bottom)[1], local(blast.right, blast.top)[1]);
        let [width, height] = b.kind.size();
        let top = height * 0.5;
        let mut limit = |g: Ground, motion: [Real; 2]| {
            let [x, y] = local(math::narrow(g.left), math::narrow(g.bottom));
            let [u, v] = local(math::narrow(g.right), math::narrow(g.top));
            let bottom = math::min(y, v);
            // Reserve the swept width of a crossing ship. Two opposing ships
            // split the available travel and leave a single gap between them.
            let left = math::min(x, u) + math::min(motion[0], 0.);
            let right = math::max(x, u) + math::max(motion[0], 0.);
            if bottom >= top - CONTACT && right > -width * 0.5 && left < width * 0.5 {
                let approach = if motion[1] < 0. { math::max(0., bottom - top - HEADROOM) * 0.5 } else { 0. };
                ceiling = math::min(ceiling, bottom - approach);
            }
        };
        stage_boxes(w, |g| limit(g, [0.; 2]));
        for other in layout.iter().filter(|o| o.kind.solid()) {
            let motion =
                if other.kind == Kind::Ship { b.local_vector(other.rotate_vector([0., TRAVEL])) } else { [0.; 2] };
            limit(other.ground(), motion);
        }
        let distance = math::max(0., math::min(ceiling - top - HEADROOM, TRAVEL));
        result.push(Lift { id, travel: b.rotate_vector([0., distance]), phase: 0 });
    }
    result
}

pub(super) fn before(w: &mut World) {
    let Some(s) = &mut w.sandbox else { return };
    let state = &mut s.build;
    // A six second round trip with eased turns. New ships start at their own anchors.
    for lift in &mut state.lifts {
        lift.phase = (lift.phase + 1) % 360;
        let t = Real::from(lift.phase.min(360 - lift.phase)) / 180.;
        let progress = t * t * (3. - 2. * t);
        if let Some(solid) = w.runtime_solids.as_mut().and_then(|l| l.get_mut(*state.slots.get(&lift.id)?)) {
            let m = &mut solid.state.m;
            let [x, y] = lift.travel.map(|v| v * progress);
            m.vx = m.mx * 60.;
            m.mx = x - m.dx;
            m.dx = x;
            m.vy = m.my * 60.;
            m.my = y - m.dy;
            m.dy = y;
        }
    }
}

pub(crate) fn step(w: &mut World) {
    if !blocks(w).is_empty() {
        interactions::step(w);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fighter::{PlatformRef, body, moves};
    use crate::input::{InputState, NO_INPUT};
    use crate::sandbox::{self, Boundary, Command, Spawn, SpawnKind, crowd, physics::launch};
    use crate::setup::{MatchPlayer, MatchSetup};

    #[test]
    fn build_rejects_bad_shapes_before_loading_the_stage() {
        let old: Block = serde_json::from_str(r#"{"x":0,"y":0,"w":100,"h":100}"#).unwrap();
        assert_eq!(old.kind, Kind::Block);
        let mut objects = Vec::new();
        for kind in Kind::ALL {
            let [w, h] = kind.size();
            let b = Block { turns: 0, kind, x: Real::from(u16::try_from(objects.len()).unwrap()) * 1000., y: 0., w, h };
            let mut rotated = b;
            for _ in 0..4 {
                rotated = rotated.turned();
                check_size(rotated).unwrap();
                assert_eq!(rotated.local_vector(rotated.rotate_vector([2., -1.])), [2., -1.]);
            }
            assert_eq!(rotated, b);
            assert!(check_size(Block { turns: 4, ..b }).is_err());
            let b = b.turned();
            objects.push(b);
            if kind.paired() {
                assert!(check(&objects).is_err());
                objects.push(Block { x: b.x + 500., ..b });
                assert_eq!(peer(&objects, objects.len() - 1), Some(objects.len() - 2));
            }
        }
        check(&objects).unwrap();
        let data = serde_json::to_string(&Command::Build(objects.clone())).unwrap();
        assert_eq!(serde_json::from_str::<Command>(&data).unwrap(), Command::Build(objects));
        let block = Block { turns: 0, kind: Kind::Block, x: 0., y: 0., w: UNIT, h: UNIT };
        for bad in [Block { w: 0., ..block }, Block { y: Real::NAN, ..block }, Block { h: Real::INFINITY, ..block }] {
            assert!(sandbox::validate(&Command::Build(vec![bad])).is_err());
        }
        assert!(sandbox::validate(&Command::Build(vec![block, block])).is_err());
        let next = Block { x: UNIT, ..block };
        let pair = Command::Build(vec![block, next]);
        sandbox::validate(&pair).unwrap();
        let data = serde_json::to_string(&pair).unwrap();
        assert_eq!(serde_json::from_str::<Command>(&data).unwrap(), pair);
        // A declared length alone must never allocate an oversized layout.
        let too_many = std::iter::repeat_n(serde_json::to_value(block).unwrap(), FILE_BLOCKS + 1);
        let seq = serde::de::value::SeqDeserializer::<_, serde_json::Error>::new(too_many);
        assert!(deserialize(seq).is_err());
    }

    #[test]
    fn build_sweep_allows_dense_tiling_and_finds_an_overlap_across_rows() {
        let mut tiles: Vec<_> = (0_i16..2400)
            .map(|i| Block {
                turns: 0,
                kind: Kind::Block,
                x: Real::from(i / 40 - 30) * MIN,
                y: Real::from(i % 40 - 20) * MIN,
                w: MIN,
                h: MIN,
            })
            .collect();
        check(&tiles).unwrap();
        let data = serde_json::to_string(&Command::Build(tiles.clone())).unwrap();
        assert_eq!(serde_json::from_str::<Command>(&data).unwrap(), Command::Build(tiles.clone()));
        tiles.swap(1, 2399);
        tiles[1].y -= 1.0;
        assert!(check(&tiles).is_err());
    }

    #[test]
    fn build_keeps_riders_on_surviving_blocks_and_removes_only_its_own_geometry() {
        let dir = mvs_store::dev_store_dir();
        let Ok(store) = mvs_store::Store::open(&dir) else {
            eprintln!("no store at {}: skipped", dir.display());
            return;
        };
        let data = mvs_data::GameData::load(&store, &["shaggy"], "trainingroomsmall").expect("data");
        let p = MatchPlayer { character: Some("shaggy".into()), ..Default::default() };
        let setup = MatchSetup { players: vec![p.clone(), p], ..Default::default() };
        let parked = World::new(data.into(), 7, &setup).unwrap();
        let mut w = sandbox::fork(&parked);
        sandbox::enable(&mut w);
        let mut env = w.sandbox.as_ref().unwrap().environment;
        env.boundary = Boundary::Disabled;
        sandbox::apply(&mut w, &Command::World(env)).unwrap();
        let b = w.stage.blast;
        let ledge = Block { turns: 0, kind: Kind::Block, x: b.left + 300., y: b.bottom + 300., w: 400., h: UNIT };
        let wall = Block { turns: 0, kind: Kind::Block, x: ledge.x - 150., y: ledge.y + 250., w: UNIT, h: 400. };
        let spare = Block { turns: 0, kind: Kind::Block, x: b.right - 150., y: b.top - 150., w: UNIT, h: UNIT };
        let edit = |w: &mut World, v| sandbox::apply(w, &Command::Build(v));
        let floor = w.stage.ground;
        let x = (math::narrow(floor.left) + math::narrow(floor.right)) * 0.5;
        let y = math::narrow(floor.top);
        assert_eq!(floor_y(&w, x, y), Some(y));
        let flush = Block { turns: 0, kind: Kind::Block, x, y: y + MIN, w: UNIT, h: UNIT };
        assert!(!overlap(flush.ground(), floor));
        assert!(validate(&w, &[Block { y, ..flush }]).is_err());
        // These are solid floors. The ignored one-way platform mask must not limit the count.
        let tiles: Vec<_> = (0_i16..64)
            .map(|i| Block {
                turns: 0,
                kind: Kind::Block,
                x: b.left + 125.0 + Real::from(i / 8) * MIN,
                y: b.bottom + 125.0 + Real::from(i % 8) * MIN,
                w: MIN,
                h: MIN,
            })
            .collect();
        edit(&mut w, tiles.clone()).unwrap();
        assert_eq!(blocks(&w), &tiles);
        assert_eq!(stage::runtime_floor_boxes(&w).count(), 68);
        validate_piece(&w, Some(40), tiles[40]).unwrap();
        assert!(validate_piece(&w, Some(40), tiles[41]).is_err());
        assert!(validate_piece(&w, None, tiles[40]).is_err());
        validate_piece(&w, None, spare).unwrap();
        let mut open = sandbox::fork(&w);
        env.boundary = Boundary::Normal;
        sandbox::apply(&mut open, &Command::World(env)).unwrap();
        for (&id, b) in open.sandbox.as_ref().unwrap().build.ids.iter().zip(&tiles) {
            assert_eq!(body::runtime_solid(&open, id).unwrap().ground(), b.ground());
        }
        edit(&mut open, vec![]).unwrap();
        assert!(open.runtime_solids.is_none());
        edit(&mut w, vec![wall, spare, ledge]).unwrap();
        let me = w.players[0];
        let blocked_spawn =
            Spawn { kind: SpawnKind::Bot("shaggy".into()), position: Some([wall.x, wall.y]), ..Default::default() };
        assert!(sandbox::apply(&mut w, &Command::Spawn(blocked_spawn)).is_err());
        assert!(crowd::extras(&w).is_empty());
        let half = fighter::cap_half(&w, me);
        let mut ceiling = sandbox::fork(&w);
        let bottom = spare.y - spare.h * 0.5;
        launch(&mut ceiling, me, Some([spare.x, bottom - half - 40.0]), Some([0.0, 5000.0])).unwrap();
        ceiling.step(&[NO_INPUT; 2]);
        assert!(fighter::actor_y(&ceiling, me) + half <= bottom + 1.0);
        let top = ledge.y + ledge.h / 2.;
        launch(&mut w, me, Some([ledge.x, top + half + 120.]), Some([0., -6000.])).unwrap();
        w.fighter_mut(me).jump.jumps = 2;
        for _ in 0..15 {
            w.step(&[NO_INPUT; 2]);
        }
        let base = w.fighter(me).platforms.base;
        assert!(w.fighter(me).body.on_floor && matches!(base, Some(PlatformRef::Runtime(_))));
        assert_eq!(body::floor_top(&w, me), top);
        assert_eq!(w.fighter(me).jump.jumps, 0);
        let paused = sandbox::fork(&w);
        let blocked = Block { turns: 0, kind: Kind::Block, x: ledge.x, y: top + 50., w: UNIT, h: UNIT };
        assert!(edit(&mut w, vec![blocked, ledge]).is_err());
        for point in [w.stage.spawns[0], w.stage.respawns[0]] {
            let piece = Block { x: point.x, y: point.y + half, ..spare };
            validate_piece(&w, None, piece).unwrap();
            let mut covered = sandbox::fork(&w);
            edit(&mut covered, vec![piece]).unwrap();
        }
        assert_eq!(blocks(&w), &[wall, spare, ledge]);
        edit(&mut w, vec![wall, ledge]).unwrap();
        assert_eq!(w.fighter(me).platforms.base, base);
        assert!(w.fighter(me).body.on_floor);
        let mut jumped = sandbox::fork(&w);
        for _ in 0..6 {
            jumped.step(&[InputState { jump: true, ..NO_INPUT }, NO_INPUT]);
        }
        assert!(!jumped.fighter(me).body.on_floor && jumped.fighter(me).body.y > w.fighter(me).body.y);
        let x = ledge.x - 100. + fighter::cap_radius(&w, me) + 2.;
        launch(&mut jumped, me, Some([x, top + 200.]), None).unwrap();
        fighter::set_facing(&mut jumped, me, -1.);
        assert!(moves::wall_trace(&jumped, me));
        assert!(moves::try_wall_jump(&mut jumped, me));
        edit(&mut w, vec![]).unwrap();
        assert!(blocks(&w).is_empty() && w.fighter(me).platforms.base.is_none());
        assert!(!w.fighter(me).body.on_floor);
        assert_eq!(stage::runtime_floor_boxes(&w).count(), 4);
        assert_eq!(stage::runtime_floor_boxes(&paused).count(), 7);
        assert!(parked.runtime_solids.is_none());
        assert_eq!(blocks(&paused), &[wall, spare, ledge]);
        assert_eq!(paused.fighter(me).platforms.base, base);
        // A lift must move its rider while the preset keeps its original anchor.
        let mut lift = sandbox::fork(&parked);
        sandbox::enable(&mut lift);
        let [width, height] = Kind::Ship.size();
        let x = flush.x;
        let ship = Block { turns: 0, kind: Kind::Ship, x, y: y + 180., w: width, h: height };
        edit(&mut lift, vec![ship]).unwrap();
        launch(&mut lift, me, Some([x, ship.y + height * 0.5 + half + 30.]), Some([0., -2000.])).unwrap();
        for _ in 0..90 {
            lift.step(&[NO_INPUT; 2]);
        }
        assert_eq!(blocks(&lift), &[ship]);
        let raised = visible(&lift, 0);
        assert!(raised.y > ship.y + 100.);
        assert!(lift.fighter(me).body.on_floor);
        assert!((body::floor_top(&lift, me) - raised.y - height * 0.5).abs() < 1.);
        // Inserting an unrelated piece changes the index, but neither the phase nor the rider's base.
        let mut unchanged = sandbox::fork(&lift);
        edit(&mut lift, vec![spare, ship]).unwrap();
        assert_eq!(visible(&lift, 1), raised);
        for _ in 0..10 {
            lift.step(&[NO_INPUT; 2]);
            unchanged.step(&[NO_INPUT; 2]);
            assert_eq!(visible(&lift, 1), visible(&unchanged, 0));
            assert_eq!(body::floor_top(&lift, me), body::floor_top(&unchanged, me));
        }
        edit(&mut lift, vec![]).unwrap();
        assert!(lift.runtime_solids.is_none());
        let mut horizontal = sandbox::fork(&parked);
        sandbox::enable(&mut horizontal);
        let sideways = Block { y: y + 500., ..ship.turned() };
        edit(&mut horizontal, vec![sideways]).unwrap();
        for _ in 0..90 {
            horizontal.step(&[NO_INPUT; 2]);
        }
        let moved = visible(&horizontal, 0);
        assert_eq!(moved.y, sideways.y);
        assert!(moved.x > sideways.x + 100.);
        let opposite = Block { x: sideways.x + 1325., ..sideways.turned().turned() };
        edit(&mut horizontal, vec![sideways, opposite]).unwrap();
        for _ in 0..360 {
            before(&mut horizontal);
            let (left, right) = (visible(&horizontal, 0), visible(&horizontal, 1));
            assert!(right.x - left.x >= sideways.w + 330. - CONTACT);
        }
    }
}
