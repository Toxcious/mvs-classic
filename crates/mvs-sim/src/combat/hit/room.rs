//! Room Settings apply to each fighter's own timers. Keep seconds and their rounded timer ticks together.
use super::{KnockResult, timer_count};
use crate::Real;
use crate::consts::ATTACK_DECAY_VALUES;
use crate::fighter::FighterId;
use crate::world::World;
use crate::world::physics::{scale, settings};

pub(crate) fn room_stun(w: &World, victim: FighterId, hit: &mut KnockResult) {
    let rules = settings(w, victim);
    scale_hit(hit, rules.hitstun, rules.hitstop);
}

fn scale_hit(hit: &mut KnockResult, stun: u16, stop: u16) {
    if stun != 100 {
        hit.hitstun = scale(hit.hitstun, stun);
        hit.hitstun_frames = timer_count(hit.hitstun);
        hit.kb_stun_sec = scale(hit.kb_stun_sec, stun);
        hit.kb_stun_frames = timer_count(hit.kb_stun_sec);
    }
    if stop != 100 {
        hit.hitpause_sec = scale(hit.hitpause_sec, stop);
        hit.hitpause_frames = timer_count(hit.hitpause_sec);
    }
}

/// A queued pause keeps the owner's duration even if its pose window begins on a later tick.
pub(super) fn dealer_pause(w: &World, f: FighterId, frames: Real, sec: Real, raw: Real) -> (Real, Real, Real) {
    let stop = settings(w, f).hitstop;
    if stop == 100 {
        return (frames, sec, raw);
    }
    let duration = scale(sec, stop);
    (crate::real(timer_count(duration)), duration, scale(raw, stop))
}

/// Strong decay counts each repeat twice, leaving the first use at one stack.
pub(super) fn stacks(count: usize, rule: u8) -> usize {
    let n = match rule {
        1 => 0,
        2 => count + count.saturating_sub(1),
        _ => count,
    };
    n.min(ATTACK_DECAY_VALUES.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn room_hit_timers_do_not_rescale_the_launch() {
        let mut hit =
            KnockResult { speed: 500.0, hitstun: 0.6, kb_stun_sec: 0.4, hitpause_sec: 0.08, ..Default::default() };
        let original = hit;
        scale_hit(&mut hit, 100, 100);
        assert_eq!(hit, original);
        scale_hit(&mut hit, 50, 200);
        assert_eq!(hit.speed, original.speed);
        assert_eq!((hit.hitstun, hit.hitstun_frames), (0.3, timer_count(0.3)));
        assert_eq!((hit.kb_stun_sec, hit.kb_stun_frames), (0.2, timer_count(0.2)));
        assert_eq!((hit.hitpause_sec, hit.hitpause_frames), (0.16, timer_count(0.16)));
    }

    #[test]
    fn room_decay_counts_repeats_and_caps_at_the_last_penalty() {
        let max = ATTACK_DECAY_VALUES.len();
        assert_eq!(stacks(3, 0), 3);
        assert_eq!(stacks(max, 1), 0);
        assert_eq!(stacks(1, 2), 1);
        assert_eq!(stacks(3, 2), 5);
        assert_eq!(stacks(max, 2), max);
    }
}
