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
}

#[cfg(test)]
mod tests {
    use super::Refereed;

    #[test]
    fn an_empty_watcher_id_watches_not_and_keeps_the_others_indexes() {
        let humans = [(0u32, "a".to_string()), (1, "b".to_string())];
        let ids = ["".to_string(), "w1".to_string(), "".to_string(), "w3".to_string()];
        let r = Refereed::new(2, &humans, &ids, 0.0, 0.0);
        assert_eq!(r.watchers.iter().map(|(k, v)| (k.as_str(), *v)).collect::<Vec<_>>(), [("w1", 1), ("w3", 3)]);
        assert!(r.referee.watching(1) && r.referee.watching(3) && !r.referee.watching(0));
    }
}

impl Refereed {
    /// The referee of a match of `slots` slots, its `humans` (slot, id), its `watchers` by index (each added to the
    /// referee at `now`; one that is a human, or named twice, watches not) and its tick 0.
    pub(crate) fn new(slots: usize, humans: &[(u32, String)], watchers: &[String], tick0: f64, now: f64) -> Refereed {
        let by_slot: Vec<usize> = humans.iter().map(|h| h.0 as usize).collect();
        let mut referee = Referee::new(slots, &by_slot, tick0);
        let ids: IndexMap<u32, String> = humans.iter().cloned().collect();
        let slots: IndexMap<String, u32> = humans.iter().map(|(s, id)| (id.clone(), *s)).collect();
        let mut by_id = IndexMap::new();
        for (w, id) in watchers.iter().enumerate() {
            if !id.is_empty() && !slots.contains_key(id) && !by_id.contains_key(id) && referee.add_watcher(w, now) {
                by_id.insert(id.clone(), w);
            }
        }
        Refereed { referee, ids, slots, watchers: by_id }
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
