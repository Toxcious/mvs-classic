//! A long montage can use the second half of a notify key if its active
//! contacts cannot be mistaken for sweet spots. Keep dispatch work bounded.
use super::{Montage, Notify, NotifyTick};

const STRIDE: usize = crate::fighter::anim::KEY_STRIDE as usize;
const ORDINARY: usize = 256;
const EXTENDED: usize = 128;

pub(super) fn check(key: &str, entries: &[Notify], montage: Option<&Montage>) -> Result<(), String> {
    if entries.len() <= ORDINARY {
        return Ok(());
    }
    let extended = entries.len() >= STRIDE / 2;
    if entries.len() >= STRIDE || (extended && montage.is_none()) {
        return Err(format!("{key}.notifies exceeds the key space"));
    }
    let rate = montage.map_or(1., |m| m.rate_scale);
    if extended && rate > 2.0 {
        return Err(format!("{key}.rateScale: at most 2 with {} or more notifies", STRIDE / 2));
    }

    // The sink walks the list again at each branching point. Extended
    // timelines use the queue only. Count overlapping states and instants
    // over 100 ms of animation time or one nominal step, whichever is longer.
    let span = if rate > 6. { rate / 60. } else { 0.1 };
    let limit = if extended { EXTENDED } else { ORDINARY };
    let mut ends = Vec::new();
    for (i, n) in entries.iter().enumerate() {
        if extended && n.tick != NotifyTick::Queued {
            return Err(format!("{key}.notifies[{i}]: extended timelines require queued notifies"));
        }
        let start = if n.t < 0. { 0. } else { n.t };
        ends.retain(|&t| t >= start);
        if ends.len() >= limit {
            return Err(format!("{key}.notifies[{i}]: over {limit} events in a {span} second interval"));
        }
        ends.push(start + n.dur + span);

        // combat/phases.rs shares a hit set whenever both keys are live,
        // even if neither notify asked for a sweet spot.
        if i >= STRIDE / 2 && n.p.contains_key("HitBoxTags") && entries[i - STRIDE / 2].p.contains_key("HitBoxTags") {
            return Err(format!("{key}.notifies[{i}]: contact key conflicts with notify {}", i - STRIDE / 2));
        }
    }
    Ok(())
}
