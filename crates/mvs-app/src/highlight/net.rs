//! (the port's own) The KO cam's keep online: fed by the session's confirmed line (the same on every game of the
//! match, a watcher's too), never by the predicted line the game shows. The session hands its confirmed World and
//! bots every CHECKSUM_EVERY confirmed ticks and at the tick that ended the match (`Session::on_kept`), and each
//! confirmed tick's events once, in order (`Session::on_confirmed_events`); the keep saves from the first, notes the
//! win at the second, and takes the events as a local match's steps give them.

use std::cell::RefCell;
use std::rc::Rc;

use mvs_net::session::{CHECKSUM_EVERY, Session};

use super::keep::Keep;

/// A keep the session's hooks share with the match.
pub type SharedKeep = Rc<RefCell<Keep>>;

/// The keep of `session`'s confirmed line, its hooks set (before its first advance); `play` the play of the
/// match's too (`Keep::play`).
pub fn feed(session: &mut Session, play: bool, mut extra: Option<mvs_net::session::EventsHook>) -> SharedKeep {
    // (the default keep: `Keep::with_least` is `--play-shot`'s, offline only)
    let keep = SharedKeep::default();
    keep.borrow_mut().play = play;
    let k = keep.clone();
    // (every CHECKSUM_EVERY: the keep saves at the first of them past its due tick)
    session.on_kept(
        CHECKSUM_EVERY,
        Box::new(move |ticks, w, bots| {
            let mut k = k.borrow_mut();
            if w.flow.match_over {
                k.won(ticks, w);
            } else {
                k.save_due(ticks, w, bots);
            }
        }),
    );
    let k = keep.clone();
    // The session has one confirmed event sink. Share it with the duel report.
    session.on_confirmed_events(Box::new(move |tick, events| {
        k.borrow_mut().note_events(tick + 1, events);
        if let Some(note) = &mut extra {
            note(tick, events);
        }
    }));
    keep
}

/// The keep as it stands, out of its hooks (the session's later calls go to an empty one that is never read).
pub fn take(keep: &SharedKeep) -> Keep {
    keep.take()
}
