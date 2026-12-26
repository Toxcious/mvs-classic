//! The bookkeeping of a match this process referees: its Referee with its
//! humans' ids and slots, and what one of its steps put out. A hosting's referee and a path's in-app referee share it.

use indexmap::IndexMap;

use mvs_protocol::referee::{Referee, RefereeOut, SlotNews};

/// A match this process referees: its Referee, its humans' ids by slot and their slots by id (a leaver out of both),
/// its watchers' (spectators') indexes by id (one dropped or gone out).
pub(crate) struct Refereed {
    pub(crate) referee: Referee,
    pub(crate) ids: IndexMap<u32, String>,
    pub(crate) slots: IndexMap<String, u32>,
    pub(crate) watchers: IndexMap<String, usize>,
    /// (the port's own) Over for its humans, it goes on for its watchers until this clock (ms) at the latest
    /// ([`Refereed::finish`]).
    pub(crate) closing: Option<f64>,
}

#[cfg(test)]
mod tests {
    use mvs_protocol::match_wire::{NO_END, WatchAck, runs};

    use super::{Outs, RefOut, Refereed};

    #[test]
    fn an_empty_watcher_id_watches_not_and_keeps_the_others_indexes() {
        let humans = [(0u32, "a".to_string()), (1, "b".to_string())];
        let ids = ["".to_string(), "w1".to_string(), "".to_string(), "w3".to_string()];
        let r = Refereed::new(2, &humans, &ids, 0.0, 0.0, true);
        assert_eq!(r.watchers.iter().map(|(k, v)| (k.as_str(), *v)).collect::<Vec<_>>(), [("w1", 1), ("w3", 3)]);
        assert!(r.referee.watching(1) && r.referee.watching(3) && !r.referee.watching(0));
    }

    #[test]
    fn a_spectator_that_joins_takes_its_index_and_never_a_humans_id() {
        let humans = [(0u32, "a".to_string()), (1, "b".to_string())];
        let mut r = Refereed::new(2, &humans, &["w0".to_string()], 0.0, 0.0, true);
        assert!(!r.watch(1, "a", 10.0), "a human");
        // (one that watches already moves to the index given)
        assert!(r.watch(2, "w0", 10.0));
        assert!(!r.referee.watching(0) && r.referee.watching(2));
        assert!(r.watch(0, "w0", 10.0));
        assert!(r.watch(1, "w1", 10.0));
        // (index 0 taken again: the one there before is out)
        assert!(r.watch(0, "w2", 20.0));
        assert_eq!(r.watchers.iter().map(|(k, v)| (k.as_str(), *v)).collect::<Vec<_>>(), [("w1", 1), ("w2", 0)]);
        assert!(r.referee.watching(0) && r.referee.watching(1));
    }

    /// A spectator that lacks ticks when the match is over is sent them with the streams' ends, then the referee is
    /// done. One that has every tick gets no end mark: the core's word that the match is over stands for it.
    #[test]
    fn a_match_over_goes_on_only_for_a_spectator_that_lacks_ticks() {
        /// What the packets to the spectator leave it with: its acknowledgement, and the streams' ends.
        fn read(outs: &Outs, ack: &mut WatchAck) -> [u32; 2] {
            let mut end = [NO_END; 2];
            for o in &outs.0 {
                let RefOut::Watch(0, bytes) = o else { continue };
                for run in runs(bytes) {
                    let s = usize::from(run.head.slot);
                    ack.acks[s] = ack.acks[s].max(run.head.first + u32::from(run.head.count));
                    end[s] = run.head.end;
                }
            }
            end
        }
        let humans = [(0u32, "a".to_string()), (1, "b".to_string())];
        // (every time within one tick: a tick ruled between the acknowledgement and the end would be lacking)
        for caught_up in [true, false] {
            let mut r = Refereed::new(2, &humans, &["w0".to_string()], 0.0, 0.0, true);
            let (mut outs, mut ack) = (Outs::default(), WatchAck::default());
            r.referee.pump(1005.0, &mut outs);
            assert_eq!(read(&outs, &mut ack), [NO_END; 2]);
            if caught_up {
                r.referee.receive_watcher(0, &ack.bytes(2), 1006.0, &mut outs);
            }
            assert_eq!(r.finish(1006.0), caught_up, "acknowledged: {:?}", &ack.acks[..2]);
            if caught_up {
                continue;
            }
            assert!(!r.closed(1007.0));
            let mut outs = Outs::default();
            r.referee.pump(1007.0, &mut outs);
            assert_eq!(read(&outs, &mut ack), ack.acks[..2], "the ends");
            r.referee.receive_watcher(0, &ack.bytes(2), 1010.0, &mut outs);
            assert!(r.closed(1010.0));
        }
    }
}

impl Refereed {
    /// The referee of a match of `slots` slots, its `humans` (slot, id), its `watchers` by index (each added to the
    /// referee at `now`; one that is a human, or named twice, watches not) and its tick 0; `watchable`: a spectator
    /// can join it under way (`Referee::keep_streams`; none watches one that is not).
    pub(crate) fn new(
        slots: usize,
        humans: &[(u32, String)],
        watchers: &[String],
        tick0: f64,
        now: f64,
        watchable: bool,
    ) -> Refereed {
        let by_slot: Vec<usize> = humans.iter().map(|h| h.0 as usize).collect();
        let mut referee = Referee::new(slots, &by_slot, tick0);
        if watchable {
            referee.keep_streams();
        }
        let ids: IndexMap<u32, String> = humans.iter().cloned().collect();
        let slots: IndexMap<String, u32> = humans.iter().map(|(s, id)| (id.clone(), *s)).collect();
        let mut by_id = IndexMap::new();
        for (w, id) in watchers.iter().enumerate() {
            if !id.is_empty() && !slots.contains_key(id) && !by_id.contains_key(id) && referee.add_watcher(w, now) {
                by_id.insert(id.clone(), w);
            }
        }
        Refereed { referee, ids, slots, watchers: by_id, closing: None }
    }

    /// (the port's own) The match is over for its humans: their streams end at their ruled lines
    /// (`Referee::close`), and they are out of the maps. True when the referee can end now: no watcher lacks any of
    /// the streams; else it goes on for them until they have them or RESUME_MS passes ([`Refereed::closed`]).
    pub(crate) fn finish(&mut self, now: f64) -> bool {
        if self.closing.is_some() {
            return false;
        }
        self.referee.close(now);
        self.ids.clear();
        self.slots.clear();
        if self.watchers.is_empty() || self.referee.watched_out() {
            return true;
        }
        self.closing = Some(now + mvs_protocol::match_wire::RESUME_MS);
        false
    }

    /// (the port's own) A closing referee (`finish`) is done: its watchers have the streams or its time is up.
    pub(crate) fn closed(&self, now: f64) -> bool {
        self.closing.is_some_and(|until| now >= until || self.watchers.is_empty() || self.referee.watched_out())
    }

    /// The id of watcher `w`.
    pub(crate) fn watcher_id(&self, w: usize) -> Option<&String> {
        self.watchers.iter().find(|x| *x.1 == w).map(|x| x.0)
    }

    /// The watcher dropped or gone: out of the map (its id, if it was in).
    pub(crate) fn unwatch(&mut self, w: usize) -> Option<String> {
        let i = self.watchers.values().position(|&x| x == w)?;
        self.watchers.shift_remove_index(i).map(|x| x.0)
    }

    /// A spectator joins the match under way at watcher index `w` (the one there before out of the referee and the
    /// map): the referee sends it the streams from their start. False (it watches not) for an id that is a human's,
    /// or an index past the referee's; one that watches at another index moves to `w`.
    /// Deviation: the port's own; the build's spectators joined at the match's start.
    pub(crate) fn watch(&mut self, w: usize, id: &str, now: f64) -> bool {
        if id.is_empty() || self.slots.contains_key(id) {
            return false;
        }
        // (an id that watches already, at another index: out of that one first)
        if let Some(&old) = self.watchers.get(id) {
            self.unwatch(old);
            self.referee.remove_watcher(old);
        }
        self.unwatch(w);
        self.referee.remove_watcher(w);
        if !self.referee.add_watcher(w, now) {
            return false;
        }
        self.watchers.insert(id.to_string(), w);
        true
    }
}

/// What a Referee's step put out, in order.
#[derive(Default)]
pub(crate) struct Outs(pub(crate) Vec<RefOut>);

pub(crate) enum RefOut {
    Send(usize, Vec<u8>),
    News(usize, SlotNews),
    /// A packet to a watcher, by index.
    Watch(usize, Vec<u8>),
    /// The referee dropped a watcher.
    WatcherGone(usize),
}

impl RefereeOut for Outs {
    fn send(&mut self, slot: usize, bytes: &[u8]) {
        self.0.push(RefOut::Send(slot, bytes.to_vec()));
    }
    fn news(&mut self, slot: usize, n: SlotNews) {
        self.0.push(RefOut::News(slot, n));
    }
    fn send_watcher(&mut self, watcher: usize, bytes: &[u8]) {
        self.0.push(RefOut::Watch(watcher, bytes.to_vec()));
    }
    fn watcher_gone(&mut self, watcher: usize) {
        self.0.push(RefOut::WatcherGone(watcher));
    }
}
