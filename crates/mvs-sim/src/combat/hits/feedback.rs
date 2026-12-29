//! Which one-shots a predicted hit caused. The same sound or rumble can also be a move's own in the same tick.

use super::{Event, FighterId, PopKind, World};
use crate::events::Fid;

/// A hit's cue in the step's events. Kept only in scratch so prediction changes neither the events nor the match.
#[derive(Clone, Debug)]
pub struct HitFeedback {
    pub attacker: Option<Fid>,
    pub victim: Fid,
    /// The fighter's queue until flush_events moves the cue to the World's.
    pub queue: Option<FighterId>,
    pub index: usize,
}

/// The queues a hit can post to, just before it lands. A projectile's own HitEnemyPlayer and destruction can post
/// more cues beyond DamageAndLaunch.
#[must_use]
pub(crate) struct HitScope(Option<Queues>);

struct Queues {
    world: usize,
    attacker: Option<(FighterId, usize)>,
    victim: (FighterId, usize),
}

impl HitScope {
    pub(crate) fn begin(w: &World, attacker: Option<FighterId>, victim: FighterId) -> Self {
        Self(w.predicted.then(|| {
            let queue = |f| (f, w.fighter(f).events.len());
            Queues { world: w.events.len(), attacker: attacker.map(queue), victim: queue(victim) }
        }))
    }

    pub(crate) fn finish(self, w: &mut World) {
        let Some(start) = self.0 else { return };
        let attacker = start.attacker.map(|(f, _)| w.fighter(f).id);
        let victim = w.fighter(start.victim.0).id;
        let World { scratch, fighters, events, .. } = w;
        let mut mark = |queue, events: &[Event], start| {
            for (index, e) in events.iter().enumerate().skip(start) {
                // Comp_Actor_VO posts tracked lines under a key. Even a short fragment gives the hit away.
                let voice = matches!(e, Event::SoundStart { key, .. } if key.tag == crate::name!(":vo"));
                if voice
                    || matches!(
                        e,
                        Event::Rumble { looping: false, .. }
                            | Event::Sound { hit: None, key: None, .. }
                            | Event::SpawnedSound { .. }
                            | Event::PopText { kind: PopKind::AttackDecay | PopKind::BuffDecay, .. }
                    )
                {
                    scratch.hit_feedback.push(HitFeedback { attacker, victim, queue, index });
                }
            }
        };
        mark(None, events, start.world);
        for (f, offset) in start.attacker.filter(|a| a.0 != start.victim.0).into_iter().chain([start.victim]) {
            mark(Some(f), &fighters.get(f).expect("a live fighter id").events, offset);
        }
    }
}
