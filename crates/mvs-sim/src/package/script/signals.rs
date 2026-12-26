//! Freeze observations at callback entry. Queue lifecycle changes until the
//! next script pass so a guest cannot reenter an active montage or reset.
use super::{dispatch, instance, state};
use crate::{
    World,
    chars::CharState,
    fighter::{self, FighterId},
    names::Name,
    state::{StateHash, StateHasher},
};
use mvs_script::{Event, Phase, View};

#[derive(Default, Debug, Clone)]
pub(super) struct Pending(Vec<[i32; 2]>);
impl StateHash for Pending {
    fn hash_state(&self, h: &mut StateHasher) {
        if !self.0.is_empty() {
            self.0.hash_state(h);
        }
    }
}

pub(crate) fn key(name: &str) -> i32 {
    name.bytes().fold(0x811c9dc5u32, |h, b| (h ^ u32::from(b)).wrapping_mul(0x01000193)).cast_signed()
}

pub(super) fn index(w: &World, f: FighterId, m: Name) -> Option<i32> {
    let s = instance(w, f)?;
    let name = super::presented_montage(w, f, w.names.str(m));
    let i = s.binding.names.iter().position(|entry| entry == name)?;
    i32::try_from(i).ok()
}

pub(crate) fn move_event(w: &mut World, f: FighterId, m: Name, end: bool) {
    if let Some(i) = index(w, f, m) {
        queue(w, f, i32::from(end), i);
    }
}

pub(crate) fn queue(w: &mut World, f: FighterId, kind: i32, id: i32) {
    let Some(s) = instance(w, f) else { return };
    if s.disabled || !s.binding.program.listens(Phase::Signal { kind, id }) {
        return;
    }
    let now = super::tick(w);
    let s = state(w, f);
    if s.pending.0.len() < 64 {
        s.pending.0.push([kind, id]);
    } else {
        s.diagnostics.notice = Some("64 pending signals, skipped event".into());
        s.diagnostics.notice_tick = now;
    }
}

pub(super) fn drain(w: &mut World, f: FighterId) {
    if instance(w, f).is_none_or(|s| s.pending.0.is_empty()) {
        return;
    }
    for [kind, id] in std::mem::take(&mut state(w, f).pending.0) {
        dispatch(w, f, Phase::Signal { kind, id }, None, None);
    }
}

fn fighter_view(w: &World, f: FighterId) -> [f32; 12] {
    let fi = w.fighter(f);
    let b = &fi.body;
    let m = fi.montages.montage.as_ref();
    let code = if fi.life.dead > 0. {
        4.
    } else if fighter::in_hitstun(w, f) {
        3.
    } else if fi.evade.evading {
        2.
    } else if fighter::has_attack_inst(w, f) {
        1.
    } else {
        0.
    };
    let frame = m.map_or(-1., |m| crate::math::narrow(m.pos * 60.));
    // Other fighters may have no script binding. Return their stable, positive
    // montage key in a disjoint range, exactly representable even in f32.
    let action = m.map_or(-1., |m| {
        let name = m.montage.name;
        if let Some(i) = index(w, f, name) {
            crate::real(i)
        } else if instance(w, f).is_none() {
            crate::real((key(w.names.str(name)) & 0x7fffff) | 0x800000)
        } else {
            -1.
        }
    });
    [
        b.x,
        b.y,
        b.vx,
        b.vy,
        f32::from(u8::from(fighter::in_air(w, f))),
        action,
        fi.stats.damage,
        code,
        frame,
        b.facing_dir,
        crate::real(fi.id),
        crate::real(fi.stats.kos),
    ]
}

pub(super) fn body_views(w: &World, f: FighterId, view: &mut View) {
    for (i, row) in view.bodies.iter_mut().enumerate() {
        let (generation, child, ticks) = super::bodies::view(w, f, i);
        row[12] = crate::real(generation);
        row[13] = f32::from(ticks);
        if let Some(id) = child {
            row[..12].copy_from_slice(&fighter_view(w, id));
            // The body shares the move table, never the owner's VM or words.
            if let Some(m) = &w.fighter(id).montages.montage {
                row[5] = index(w, f, m.montage.name).map_or(-1., crate::real);
            }
        } else {
            row[..12].copy_from_slice(&ABSENT);
        }
    }
}

const ABSENT: [f32; 12] = [0., 0., 0., 0., 0., -1., 0., -1., -1., 0., -1., -1.];

pub(super) fn view(w: &World, f: FighterId, phase: Phase, event: Option<Event>) -> View {
    let fi = w.fighter(f);
    let mut v = View { owner_id: fi.id, ..Default::default() };
    v.fighters[0] = fighter_view(w, f);
    // Keep ties in player order. During a contact only side 1 changes
    // meaning. An attachment remains addressable if a closer ally arrives.
    let mut nearest = [None, None];
    for &o in &w.players {
        let other = w.fighter(o);
        if o == f || other.life.dead > 0. {
            continue;
        }
        let ally = other.team.team == fi.team.team;
        if !ally && event.is_some() {
            continue;
        }
        let best = &mut nearest[usize::from(ally)];
        let dx = other.body.x - fi.body.x;
        let dy = other.body.y - fi.body.y;
        let distance = dx * dx + dy * dy;
        if best.is_none_or(|(d, _)| distance < d) {
            *best = Some((distance, o));
        }
    }
    let other = if let Some(e) = event {
        let attacking = fi.id == e.owner || matches!(phase, Phase::TeamOutcome { defending: false, .. });
        let id = if attacking { e.victim } else { e.owner };
        w.pawns
            .as_deref()
            .unwrap_or(&w.players)
            .iter()
            .copied()
            .find(|&o| w.fighter(o).id == id && (w.players.contains(&o) || super::bodies::authored(w, o)))
    } else {
        nearest[0].map(|(_, o)| o)
    };
    let ally = nearest[1].map(|(_, o)| o);
    let sides = [other, ally, super::links::partner(w, f)];
    if let Some(s) = instance(w, f).filter(|s| s.binding.program.reads_borrow()) {
        for (out, id) in v.donors[1..].iter_mut().zip(sides) {
            if let Some(id) = id {
                super::borrow::describe(w, f, id, &s.binding, out);
            }
        }
    }
    for (out, id) in v.fighters[1..].iter_mut().zip(sides) {
        *out = id.map_or(ABSENT, |o| fighter_view(w, o));
    }
    if let CharState::Package(values) = &fi.cs {
        for (i, s) in super::super::slots::fields(&w.data.chars[w.names.str(fi.ch)]).iter().enumerate() {
            let name = s.as_obj().expect("slot")["name"].as_str().expect("name");
            v.state[i] = (key(name), values[i]);
        }
    }
    if let Some(ids) = usize::try_from(fi.id).ok().and_then(|i| w.fixed.perks.get(i)) {
        for (out, &id) in v.perks.iter_mut().zip(ids) {
            *out = key(super::super::guards::perk_name(w.names.str(fi.ch), w.names.str(id)));
        }
    }
    v
}
