//! One timed pair per script. Travel is a swept actor-center test after
//! movement. The exit is exact and never carries an overshoot through a wall.
use super::{Commands, FighterId, Refusal, State, World, bodies, fighter, instance, links, state};
use crate::{
    combat::{hits, phases},
    real,
    world::items,
};

const LAST: i32 = (1 << 24) - 1;

#[derive(Debug, State, Default)]
pub(super) struct Pair {
    generation: i32,
    left: u16,
    a: [f32; 2],
    b: [f32; 2],
    radius: f32,
    mask: i32,
    // At most one entry per player or live authored pawn. An arena id
    // alone would also block the next stock after a quick respawn.
    arrivals: Vec<Arrival>,
}

#[derive(Debug, State)]
struct Arrival {
    pawn: FighterId,
    stock: i32,
}

pub fn view(w: &World, f: FighterId) -> [f32; 8] {
    let Some(s) = instance(w, f) else { return [0.; 8] };
    let p = &s.portal;
    [real(p.generation), real(p.left), p.a[0], p.a[1], p.b[0], p.b[1], p.radius, real(p.mask)]
}

fn inside(w: &World, [x, y]: [f32; 2]) -> bool {
    let b = &w.stage.blast;
    (b.left..=b.right).contains(&x) && (b.bottom..=b.top).contains(&y)
}

fn distance_sq(a: [f32; 2], b: [f32; 2]) -> f32 {
    let x = a[0] - b[0];
    let y = a[1] - b[1];
    x * x + y * y
}

pub(super) fn validate(w: &World, f: FighterId, cmd: &Commands) -> Result<(), Refusal> {
    let Some(o) = &cmd.portal else { return Ok(()) };
    let Some(s) = instance(w, f) else { return Err(Refusal::Invalid) };
    if s.disabled || w.fighter(f).life.dead != 0. || !w.players.contains(&f) {
        return Err(Refusal::Busy("portal controller unavailable"));
    }
    let p = &s.portal;
    if o.generation != p.generation {
        return Err(Refusal::Busy("stale portal generation"));
    }
    match o.op {
        -1 if p.left > 0 => Ok(()),
        1 if p.left == 0 && p.generation < LAST => {
            if !inside(w, o.a) || !inside(w, o.b) || distance_sq(o.a, o.b) <= 4. * o.radius * o.radius {
                return Err(Refusal::Busy("portal outside arena or ends overlap"));
            }
            Ok(())
        }
        _ => Err(Refusal::Busy("portal unavailable")),
    }
}

pub(super) fn commit(w: &mut World, f: FighterId, cmd: &Commands) {
    let Some(o) = &cmd.portal else { return };
    if o.op == -1 {
        clear(w, f);
    } else {
        state(w, f).portal = Pair {
            generation: o.generation,
            left: o.ticks,
            a: o.a,
            b: o.b,
            radius: o.radius,
            mask: o.mask,
            arrivals: Vec::new(),
        };
    }
}

pub(crate) fn clear(w: &mut World, f: FighterId) {
    if let Some(s) = instance(w, f)
        && s.portal.left != 0
    {
        state(w, f).portal = Pair { generation: s.portal.generation + 1, ..Pair::default() };
    }
}

pub(crate) fn advance(w: &mut World) {
    for i in 0..w.players.len() {
        let f = w.players[i];
        let Some(s) = instance(w, f) else { continue };
        if s.portal.left != 0 {
            if s.portal.left == 1
                || s.disabled
                || w.fighter(f).life.dead != 0.
                || !inside(w, s.portal.a)
                || !inside(w, s.portal.b)
            {
                clear(w, f);
            } else {
                state(w, f).portal.left -= 1;
            }
        }
    }
}

// Solve for first contact, including stationary spawns and segments with
// both ends outside. Equal times keep player order, then endpoint A.
fn entry(start: [f32; 2], end: [f32; 2], center: [f32; 2], r: f32) -> Option<f32> {
    if distance_sq(start, center) <= r * r {
        return Some(0.);
    }
    let [x, y] = [center[0] - start[0], center[1] - start[1]];
    let [dx, dy] = [end[0] - start[0], end[1] - start[1]];
    let dot = x * dx + y * dy;
    if dot <= 0. {
        return None;
    }
    let len = dx * dx + dy * dy;
    let cross = x * dy - y * dx;
    let disc = r * r * len - cross * cross;
    if disc < 0. {
        return None;
    }
    let t = (dot - disc.sqrt()) / len;
    (t <= 1.).then_some(t)
}

fn active(w: &World, f: FighterId) -> Option<&Pair> {
    let s = instance(w, f)?;
    (s.portal.left > 0 && !s.disabled && w.fighter(f).life.dead == 0.).then_some(&s.portal)
}

fn destination(w: &World, pawn: FighterId) -> Option<[f32; 2]> {
    let v = w.fighter(pawn);
    let player = if bodies::authored(w, pawn) {
        let owner = v.life.minion_creator?;
        bodies::input(w, pawn)?;
        owner
    } else if w.players.contains(&pawn) {
        pawn
    } else {
        return None;
    };
    if super::history::moved(w, pawn)
        || !links::available(w, pawn)
        || links::kind(w, pawn) != 0
        || links::claimed(w, pawn)
        || fighter::mode(w, pawn) != fighter::tick::FrameMode::Normal
    {
        return None;
    }
    let end = links::position(w, pawn);
    let start = [v.body.prev_x, v.body.prev_y - (fighter::cap_half(w, pawn) - fighter::capsule_half(w, pawn))];
    let mut best = None;
    let mut first = 2.;
    for &f in &w.players {
        let Some(p) = active(w, f) else { continue };
        if p.arrivals.iter().any(|a| a.pawn == pawn && a.stock == v.stats.kos) {
            return None;
        }
        let relation = if f == player {
            1
        } else if w.fighter(f).team.team == v.team.team {
            2
        } else {
            4
        };
        if p.mask & relation == 0 || (player != pawn && p.mask & 8 == 0) || (relation == 4 && hits::invulnerable(v)) {
            continue;
        }
        for (from, to) in [(p.a, p.b), (p.b, p.a)] {
            if let Some(t) = entry(start, end, from, p.radius)
                && t < first
            {
                best = Some(to);
                first = t;
            }
        }
    }
    best
}

fn contains(p: &Pair, at: [f32; 2]) -> bool {
    [p.a, p.b].into_iter().any(|c| distance_sq(at, c) <= p.radius * p.radius)
}

pub(crate) fn traverse(w: &mut World) {
    if w.scratch.closed || !w.players.iter().any(|&f| active(w, f).is_some()) {
        return;
    }
    for i in 0..w.scratch.fs.len() {
        let pawn = w.scratch.fs[i];
        let Some(to) = destination(w, pawn) else { continue };
        if !inside(w, to) || !links::place(w, pawn, to) {
            continue;
        }
        let v = w.fighter_mut(pawn);
        let stock = v.stats.kos;
        // A later sweep must never test the intervening stage.
        v.body.prev_x = v.body.x;
        v.body.prev_y = v.body.y;
        // Mark every pair covering the exit. Removing the source pair
        // cannot cause an immediate return through another owner's gate.
        for j in 0..w.players.len() {
            let f = w.players[j];
            if active(w, f).is_some_and(|p| contains(p, to)) {
                state(w, f).portal.arrivals.push(Arrival { pawn, stock });
            }
        }
        phases::root_moved(w, pawn);
        items::update_item_reach(w, Some(pawn));
    }
    // Release only after the outward sweep, even if the pawn was held
    // this frame. Despawned summons must not accumulate in the latch.
    for i in 0..w.players.len() {
        let f = w.players[i];
        if active(w, f).is_some_and(|p| !p.arrivals.is_empty()) {
            let mut list = std::mem::take(&mut state(w, f).portal.arrivals);
            list.retain(|a| {
                w.scratch.fs.contains(&a.pawn)
                    && w.fighters.get(a.pawn).is_some_and(|v| v.life.dead == 0. && v.stats.kos == a.stock)
                    && w.players
                        .iter()
                        .any(|&owner| active(w, owner).is_some_and(|p| contains(p, links::position(w, a.pawn))))
            });
            state(w, f).portal.arrivals = list;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::entry;

    #[test]
    fn sweeps_the_actor_center_in_both_directions() {
        let c = [0., 0.];
        assert_eq!(entry(c, c, c, 2.), Some(0.));
        assert_eq!(entry([6., 0.], [-10., 0.], c, 2.), Some(0.25));
        assert_eq!(entry([-6., 0.], [10., 0.], c, 2.), Some(0.25));
        assert_eq!(entry([-6., 2.], [6., 2.], c, 2.), Some(0.5));
        assert_eq!(entry([-6., 3.], [6., 3.], c, 2.), None);
        assert_eq!(entry([3., 0.], [4., 0.], c, 2.), None);
        assert_eq!(entry([4., 0.], [3., 0.], c, 2.), None);
    }
}
