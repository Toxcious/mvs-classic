//! The matches this relay referees for another server's core (`mvs_protocol::match_server`): a game asks for a match by
//! its ticket (`match.join`), which holds a place for it here; the first player's `match.begin` with the ticket's
//! secret starts its referee, the same one a match of the relay's own cores gets. What that referee says of a slot
//! goes to the match's players signed, for their core. The match ends with its last player's seat.
//!
//! The other server is never asked or known: who plays is what the ticket's first asker said, and every other one has
//! to say the same.

use std::sync::atomic::Ordering;

use ed25519_dalek::SigningKey;
use indexmap::{IndexMap, IndexSet};
use mvs_host::{RefereeHuman, RefereeStart};
use mvs_protocol::match_server::{SignedNews, TicketMatch, UNBEGUN_MS, ticket_of};
use mvs_protocol::match_wire::{MAX_MATCH_TICKS, MAX_SLOTS, START_AHEAD_MS, TICK_MS};
use mvs_protocol::messages::RefNewsWire;
use mvs_protocol::referee::{MAX_WATCHERS, SlotNews};
use mvs_protocol::relay_wire::{ServerMessage, key_id};
use serde_json::{Map, Value, json};

use super::{BAD, Core, FULL, NOT_FOUND, TOO_MANY};
use crate::limits::address_group;

/// The number of a ticket's one match (`TicketMatch::referee`).
const MATCH: u32 = 1;

/// A started match ends after this (ms) whatever its players send: past the end its own core puts to it.
const BEGUN_MS: f64 = START_AHEAD_MS + MAX_MATCH_TICKS as f64 * TICK_MS + 60_000.0;

/// A match of another server's core.
pub(super) struct Ticketed {
    game: TicketMatch,
    /// The address group of the game that asked first (matchesPerAddress).
    group: String,
    /// When it was asked for, then when it started (ms).
    at: f64,
    begun: bool,
    /// The players that have their seat, by id; from the start those the referee has say it (`Refereed`).
    seats: IndexSet<String>,
    /// The spectators, by watcher index ('' a free one).
    watchers: Vec<String>,
    /// The news signed so far, and the last of each slot: told again to a player who comes back.
    n: u32,
    news: IndexMap<u32, SignedNews>,
}

impl Core {
    /// The key the relay proves itself with: with it the relay referees other servers' matches too, and its own cores
    /// know the id a game's list of servers names it by.
    pub fn with_key(&mut self, key: SigningKey) {
        self.key = Some(key);
    }

    /// The relay's id, '' with no key given.
    pub(super) fn own_id(&self) -> String {
        self.key.as_ref().map(|k| key_id(k.verifying_key().as_bytes())).unwrap_or_default()
    }

    /// (tests, the log) The matches of other servers' cores held, started or not.
    pub fn tickets(&self) -> usize {
        self.tickets.len()
    }

    /// Whether the player has a seat in a match that has not started: its own is kept while its connection is away.
    pub(super) fn ticketed(&self, id: &str) -> bool {
        self.tickets.values().any(|t| !t.begun && (t.seats.contains(id) || t.watchers.iter().any(|w| w == id)))
    }

    /// `match.join { match, watcher }`.
    pub(super) fn ticket_join(&mut self, me: &str, r: &Map<String, Value>) -> Result<Value, &'static str> {
        if self.key.is_none() {
            return Err(BAD);
        }
        let game: TicketMatch = r.get("match").and_then(|m| serde_json::from_value(m.clone()).ok()).ok_or(BAD)?;
        let watcher = r.get("watcher") == Some(&Value::Bool(true));
        // (MAX_SLOTS is 8)
        if !game.valid(MAX_SLOTS as u32) || game.humans.iter().any(|h| h.id == me) == watcher {
            return Err(BAD);
        }
        let ticket = game.ticket.clone();
        match self.tickets.get(&ticket) {
            Some(t) if t.game != game => return Err(BAD),
            Some(_) => {}
            None => self.ticket_new(me, game)?,
        }
        let rid = self.tickets[&ticket].game.referee();
        let t = &mut self.tickets[&ticket];
        if watcher {
            if t.watchers.iter().any(|w| w == me) {
                return Ok(json!({}));
            }
            if t.begun && !t.game.watchable {
                return Err(NOT_FOUND);
            }
            let at = match t.watchers.iter().position(String::is_empty) {
                Some(at) => at,
                None if t.watchers.len() < MAX_WATCHERS => {
                    t.watchers.push(String::new());
                    t.watchers.len() - 1
                }
                None => return Err(FULL),
            };
            t.watchers[at] = me.to_string();
            if t.begun {
                self.watch(&rid, at, me);
            }
            return Ok(json!({}));
        }
        // (a player whose seat is gone has no way back into the match)
        if t.begun && !self.refereed.get(&rid).is_some_and(|x| x.slots.contains_key(me)) {
            return Err(NOT_FOUND);
        }
        self.tickets[&ticket].seats.insert(me.to_string());
        Ok(json!({}))
    }

    /// A place held for a match: counted as one of the relay's `matches` from here, as one of its cores' is from its
    /// go.
    fn ticket_new(&mut self, me: &str, game: TicketMatch) -> Result<(), &'static str> {
        let group = address_group(&self.players[me].address);
        let of_group = self.tickets.values().filter(|t| t.group == group).count();
        let running = self.running.load(Ordering::Relaxed);
        if of_group as f64 >= self.limits.matches_per_address || running as f64 >= self.limits.matches {
            return Err(TOO_MANY);
        }
        self.running.fetch_add(1, Ordering::Relaxed);
        let t = Ticketed {
            group,
            at: self.now,
            begun: false,
            seats: IndexSet::new(),
            watchers: Vec::new(),
            n: 0,
            news: IndexMap::new(),
            game,
        };
        let line = format!("{} held for {me}", t.game.ticket);
        self.tickets.insert(t.game.ticket.clone(), t);
        self.log(&line);
        Ok(())
    }

    /// `match.begin { ticket, secret }`: tick 0 is START_AHEAD_MS from now, as for a match of the relay's own cores.
    /// Each game has the go from its own core a trip earlier than this comes: they start that much ahead of the
    /// referee, never behind it.
    pub(super) fn ticket_begin(&mut self, me: &str, r: &Map<String, Value>) -> Result<Value, &'static str> {
        let ticket = r.get("ticket").and_then(Value::as_str).ok_or(BAD)?;
        let secret = r.get("secret").and_then(Value::as_str).ok_or(BAD)?;
        if ticket_of(secret).as_deref() != Some(ticket) {
            return Err(BAD);
        }
        let t = self.tickets.get_mut(ticket).filter(|t| t.seats.contains(me)).ok_or(NOT_FOUND)?;
        if t.begun {
            return Ok(json!({}));
        }
        (t.begun, t.at) = (true, self.now);
        let start = RefereeStart {
            match_id: MATCH,
            slots: t.game.slots,
            humans: t.game.humans.iter().map(|h| RefereeHuman { slot: h.slot, id: h.id.clone() }).collect(),
            watchers: t.watchers.clone(),
            tick0: self.now + START_AHEAD_MS,
            watchable: t.game.watchable,
        };
        let rid = t.game.referee();
        // (a player who gave the seat up before the start is out of the match from its first tick)
        let out: Vec<String> =
            t.game.humans.iter().filter(|h| !t.seats.contains(&h.id)).map(|h| h.id.clone()).collect();
        self.open_hosted(ticket, &start);
        for id in out {
            self.take_out(&rid, &id, false);
        }
        self.log(&format!("{ticket} started"));
        Ok(json!({}))
    }

    /// `match.quit { ticket }`.
    pub(super) fn ticket_quit(&mut self, me: &str, r: &Map<String, Value>) -> Result<Value, &'static str> {
        let ticket = r.get("ticket").and_then(Value::as_str).ok_or(BAD)?;
        self.ticket_leave(me, ticket);
        Ok(json!({}))
    }

    fn ticket_leave(&mut self, me: &str, ticket: &str) {
        let Some(t) = self.tickets.get_mut(ticket) else { return };
        let (begun, rid) = (t.begun, t.game.referee());
        let seat = t.seats.shift_remove(me);
        let watched = t.watchers.iter().position(|w| w == me);
        if let Some(w) = watched {
            t.watchers[w].clear();
        }
        if begun {
            if seat {
                self.take_out(&rid, me, false);
            } else if let Some(w) = watched {
                self.unwatch(&rid, w);
            }
        } else if t.seats.is_empty() && t.watchers.iter().all(String::is_empty) {
            self.ticket_drop(ticket);
        }
    }

    /// A match that never started is let go.
    fn ticket_drop(&mut self, ticket: &str) {
        if self.tickets.shift_remove(ticket).is_some() {
            self.running.fetch_sub(1, Ordering::Relaxed);
            self.log(&format!("{ticket} let go"));
        }
    }

    /// A player gone from the relay leaves the matches that have not started. (One that has started rules its silent
    /// player out itself.)
    pub(super) fn ticket_gone(&mut self, me: &str) {
        let of_me: Vec<String> = (self.tickets.iter())
            .filter(|(_, t)| !t.begun && (t.seats.contains(me) || t.watchers.iter().any(|w| w == me)))
            .map(|(id, _)| id.clone())
            .collect();
        for ticket in of_me {
            self.ticket_leave(me, &ticket);
        }
    }

    /// Lets go of the matches nobody started in UNBEGUN_MS, and ends those that run past BEGUN_MS.
    pub(super) fn tickets_expire(&mut self) {
        let now = self.now;
        let old: Vec<String> = (self.tickets.iter())
            .filter(|(_, t)| !t.begun && now - t.at >= UNBEGUN_MS)
            .map(|(id, _)| id.clone())
            .collect();
        for ticket in old {
            self.ticket_drop(&ticket);
        }
        let long: Vec<String> = (self.tickets.iter())
            .filter(|(_, t)| t.begun && now - t.at >= BEGUN_MS)
            .map(|(id, _)| id.clone())
            .collect();
        for ticket in long {
            self.finish_match(&ticket, MATCH);
        }
    }

    /// The referee's news of a slot, when the match is a ticket's: signed and told to its players, one gone taken out.
    /// False: a match of one of the relay's own cores.
    pub(super) fn ticket_news(&mut self, owner: &str, slot: u32, news: SlotNews) -> bool {
        let Some(t) = self.tickets.get_mut(owner) else { return false };
        let Some(key) = self.key.as_ref() else { return true };
        let what = match news {
            SlotNews::Away => RefNewsWire::Away,
            SlotNews::Back => RefNewsWire::Back,
            SlotNews::Gone => RefNewsWire::Gone,
        };
        t.n += 1;
        let signed = SignedNews::sign(key, owner, t.n, slot, what);
        t.news.insert(slot, signed.clone());
        let gone = t.game.humans.iter().find(|h| h.slot == slot).filter(|_| what == RefNewsWire::Gone);
        let gone = gone.map(|h| (h.id.clone(), t.game.referee()));
        let to: Vec<String> = t.seats.iter().cloned().collect();
        for id in to {
            self.tell(&id, &ServerMessage::MatchNews { news: signed.clone() });
        }
        if let Some((id, rid)) = gone {
            self.tickets[owner].seats.shift_remove(&id);
            self.take_out(&rid, &id, true);
        }
        true
    }

    /// A player's connection is back: the last news of each slot of its matches, which it may have missed.
    pub(super) fn tickets_tell(&mut self, me: &str) {
        let news: Vec<SignedNews> = (self.tickets.values())
            .filter(|t| t.begun && t.seats.contains(me))
            .flat_map(|t| t.news.values().cloned())
            .collect();
        for news in news {
            self.tell(me, &ServerMessage::MatchNews { news });
        }
    }
}
