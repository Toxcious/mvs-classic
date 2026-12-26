//! The ways a match can be played, in order (path.rs puts them so): this server's referee, another server's
//! (`mvs_protocol::match_server`), or one human's app. The first is taken when the path is chosen; a server that does
//! not take every game of the match in OPEN_WAIT_MS, or that one of them cannot reach, is given up for the next. This
//! server is always among them, last when a game does not allow it.
//!
//! A match on another server: srv.open gives each game the server and the match's ticket; each says srv.ready once it
//! has its seat there; the go (play.rs `match_go`) waits for every human's, then match.go carries the secret that
//! starts it. The server's news of a slot (srv.news, signed by it) count as this core's own referee's.
//!
//! Deviation: the port's own rule (the build's matches go through its own servers).

use std::collections::VecDeque;

use indexmap::{IndexMap, IndexSet};
use mvs_protocol::match_server::{OPEN_WAIT_MS, SignedNews, TicketHuman, TicketMatch, secret_text, ticket_of};
use mvs_protocol::messages::{LeftWhy, RefNewsWire, ServerMessage};
use mvs_protocol::path::{PathChoice, PathInput, rtt_to};
use serde_json::{Map, Value};

use crate::core::{Core, Due, MatchId, PmId};
use crate::link::ConnKey;
use crate::path::{Chosen, whole_ms};
use crate::timers::TimerId;

/// The record that holds a match's way: its pre-match's, then the match's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum At {
    Pm(PmId),
    Match(MatchId),
}

/// A match's ways: the one taken and those left.
pub(crate) struct Way {
    /// the set-up's slots, bots' among them
    size: usize,
    /// the humans, by human index: their link, slot and Epic id
    keys: Vec<ConnKey>,
    slots: Vec<i32>,
    epic: Vec<Option<String>>,
    /// the servers of `input`, by id
    names: Vec<String>,
    input: PathInput,
    far: Vec<bool>,
    left: VecDeque<PathChoice>,
    /// the human taken to referee it
    pub chosen: Option<Chosen>,
    /// the seats asked of another server
    pub opened: Option<Opened>,
}

/// A match on another server.
pub(crate) struct Opened {
    pub server: String,
    pub game: TicketMatch,
    /// what starts it there
    pub secret: String,
    /// the humans that have their seat
    ready: IndexSet<ConnKey>,
    /// the humans that lost the server in the match
    lost: IndexSet<ConnKey>,
    /// by slot, the last of the server's news taken
    news: IndexMap<u32, u32>,
    /// the wait for the seats, while it runs
    wait: Option<TimerId>,
}

impl Way {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        size: usize,
        keys: Vec<ConnKey>,
        slots: Vec<i32>,
        epic: Vec<Option<String>>,
        names: Vec<String>,
        input: PathInput,
        far: Vec<bool>,
        left: Vec<PathChoice>,
    ) -> Way {
        Way { size, keys, slots, epic, names, input, far, left: left.into(), chosen: None, opened: None }
    }
}

impl Core {
    fn way_at(&mut self, at: At) -> Option<&mut Way> {
        match at {
            At::Pm(pm) => self.pms.get_mut(&pm).filter(|p| p.alive)?.path.as_mut()?.way.as_mut(),
            At::Match(m) => self.matches.get_mut(&m)?.way.as_mut(),
        }
    }

    /// The players still in the record, and its spectators.
    fn who_at(&self, at: At) -> (Vec<ConnKey>, Vec<ConnKey>) {
        match at {
            At::Pm(pm) => (self.pm(pm).humans.clone(), self.pm(pm).watchers.iter().flatten().copied().collect()),
            At::Match(m) => (self.match_ref(m).peers.clone(), self.watchers_of(m)),
        }
    }

    /// A server as the log names it.
    pub(crate) fn server_name<'a>(&self, id: &'a str) -> &'a str {
        if id == self.server { "here" } else { id.get(..9).unwrap_or(id) }
    }

    /// The next way left is taken: told to every human (pm.path { referee (-1 a server), ms, far, server }), and
    /// another server's seats asked for. One that a player or a spectator of now cannot be sent the match on is passed
    /// over.
    pub(crate) fn next_way(&mut self, at: At) {
        let (humans, watchers) = self.who_at(at);
        let own = self.server.clone();
        loop {
            let Some(way) = self.way_at(at) else { return };
            // (this server is always the last at the least)
            let Some(choice) = way.left.pop_front() else { return };
            let server = match choice {
                PathChoice::Server(s) => Some(way.names[s].clone()),
                PathChoice::Player(_) => None,
            };
            let chosen = match choice {
                PathChoice::Server(_) => None,
                PathChoice::Player(i) => Some(Chosen {
                    key: way.keys[i],
                    slot: way.slots[i],
                    epic: way.epic[i].clone().unwrap_or_default(),
                    epics: way.keys.iter().zip(&way.epic).map(|(&k, e)| (k, e.clone().unwrap_or_default())).collect(),
                }),
            };
            let there = match (&server, &chosen) {
                (Some(s), _) => *s == own || watchers.iter().all(|&w| self.takes_server(w, s)),
                (None, Some(c)) => {
                    let ids: Vec<&str> = c.epics.iter().map(|(_, e)| e.as_str()).collect();
                    humans.contains(&c.key) && self.watch_on_epic(&watchers, &ids)
                }
                (None, None) => false,
            };
            if !there {
                continue;
            }
            return self.take_way(at, choice, server.filter(|s| *s != own), chosen, &humans, &watchers);
        }
    }

    /// `next_way`'s way: `server` another server than this one, `chosen` a human's app, neither this server.
    fn take_way(
        &mut self,
        at: At,
        choice: PathChoice,
        server: Option<String>,
        chosen: Option<Chosen>,
        humans: &[ConnKey],
        watchers: &[ConnKey],
    ) {
        let watchable = match at {
            At::Pm(pm) => self.pm(pm).lobby,
            At::Match(m) => self.match_ref(m).lobby,
        };
        let ids: Vec<String> = match self.way_at(at) {
            Some(w) => w.keys.clone().iter().map(|&k| self.id_of(k)).collect(),
            None => return,
        };
        let opened = server.clone().map(|server| {
            let mut raw = [0; 16];
            self.rand.bytes(&mut raw);
            let secret = secret_text(&raw);
            let ticket = ticket_of(&secret).expect("a secret's own text");
            let wait = Some(self.later(OPEN_WAIT_MS, Due::OpenLate(ticket.clone()), false));
            let way = self.way_at(at).expect("read above");
            let humans = way
                .slots
                .iter()
                .zip(&ids)
                .map(|(&s, id)| TicketHuman { slot: u32::try_from(s).expect("a human's slot"), id: id.clone() })
                .collect();
            let slots = u32::try_from(way.size).expect("a match's slot count");
            let game = TicketMatch { ticket, slots, humans, watchable };
            Opened { server, game, secret, ready: IndexSet::new(), lost: IndexSet::new(), news: IndexMap::new(), wait }
        });
        let open = opened.as_ref().map(|o| (o.server.clone(), o.game.clone()));
        let way = self.way_at(at).expect("read above");
        let referee = chosen.as_ref().map_or(-1, |c| c.slot);
        (way.chosen, way.opened) = (chosen, opened);
        let mut ms: Vec<Option<u32>> = vec![None; way.size];
        let mut far = vec![false; way.size];
        for ((&s, rtt), &f) in way.slots.iter().zip(rtt_to(&way.input, choice)).zip(&way.far) {
            let Some(at) = usize::try_from(s).ok().filter(|&s| s < way.size) else { continue };
            ms[at] = rtt.map(whole_ms);
            far[at] = f;
        }
        let line = format!(
            "path {} referee {referee} server {}",
            match at {
                At::Pm(pm) => self.pm(pm).id.clone(),
                At::Match(m) => format!("match {m}"),
            },
            open.as_ref().map_or(if referee < 0 { "here" } else { "-" }, |(s, _)| self.server_name(s)),
        );
        self.log(&line);
        let told = ServerMessage::PmPath { referee, ms, far, server };
        for &k in humans {
            self.send(k, &told);
        }
        if let Some((server, game)) = open {
            for (keys, watcher) in [(humans, false), (watchers, true)] {
                let m = ServerMessage::SrvOpen { server: server.clone(), r#match: game.clone(), watcher };
                for &k in keys {
                    self.send(k, &m);
                }
            }
        }
    }

    fn id_of(&self, k: ConnKey) -> String {
        self.clients.get(&k).map(|c| c.id.clone()).unwrap_or_default()
    }

    /// A match's seats on another server are let go: `keys` are told (srv.end) and nothing of it is waited for.
    pub(crate) fn close_way(&mut self, opened: Option<Opened>, keys: &[ConnKey]) {
        let Some(o) = opened else { return };
        if let Some(w) = o.wait {
            self.cancel(w);
        }
        for &k in keys {
            self.send(k, &ServerMessage::SrvEnd { ticket: o.game.ticket.clone() });
        }
    }

    /// Someone who leaves a match on another server while others stay is told to give its place up there.
    pub(crate) fn leave_way(&mut self, k: ConnKey, at: At) {
        let ticket = self.way_at(at).and_then(|w| w.opened.as_ref()).map(|o| o.game.ticket.clone());
        if let Some(ticket) = ticket {
            self.send(k, &ServerMessage::SrvEnd { ticket });
        }
    }

    /// Whether a match's go can be sent: every human still in it has its seat on the server its way took.
    pub(crate) fn way_ready(&self, m: MatchId) -> bool {
        let mt = self.match_ref(m);
        mt.way.as_ref().and_then(|w| w.opened.as_ref()).is_none_or(|o| mt.peers.iter().all(|p| o.ready.contains(p)))
    }

    /// The record whose way has this ticket.
    fn ticket_at(&self, ticket: &str) -> Option<At> {
        let has = |w: Option<&Way>| w.and_then(|w| w.opened.as_ref()).is_some_and(|o| o.game.ticket == ticket);
        let pm = self.pms.iter().find(|(_, p)| p.alive && has(p.path.as_ref().and_then(|s| s.way.as_ref())));
        if let Some((&pm, _)) = pm {
            return Some(At::Pm(pm));
        }
        self.matches.iter().find(|(_, mt)| has(mt.way.as_ref())).map(|(&m, _)| At::Match(m))
    }

    /// The record whose way has the message's ticket, when its sender plays in it.
    fn ticket_of_player(&self, k: ConnKey, m: &Map<String, Value>) -> Option<At> {
        let at = self.ticket_at(m.get("ticket")?.as_str()?)?;
        self.who_at(at).0.contains(&k).then_some(at)
    }

    /// The seats asked for are not all taken in time.
    pub(crate) fn open_late(&mut self, ticket: &str) {
        let Some(at) = self.ticket_at(ticket) else { return };
        if let Some(o) = self.way_at(at).and_then(|w| w.opened.as_mut()) {
            o.wait = None;
        }
        self.way_failed(at, "late");
    }

    /// srv.ready { ticket }: a human has its seat; with every one's in, a match whose levels are loaded goes.
    pub(crate) fn on_srv_ready(&mut self, k: ConnKey, m: &Map<String, Value>) {
        let Some(at) = self.ticket_of_player(k, m) else { return };
        let humans = self.who_at(at).0;
        let Some(o) = self.way_at(at).and_then(|w| w.opened.as_mut()) else { return };
        o.ready.insert(k);
        if !humans.iter().all(|h| o.ready.contains(h)) {
            return;
        }
        if let Some(w) = o.wait.take() {
            self.cancel(w);
        }
        if let At::Match(m) = at {
            self.match_go(m);
        }
    }

    /// srv.failed { ticket, why }: a human cannot have its seat: the next way is taken.
    pub(crate) fn on_srv_failed(&mut self, k: ConnKey, m: &Map<String, Value>) {
        let Some(at) = self.ticket_of_player(k, m) else { return };
        let why: String =
            m.get("why").and_then(Value::as_str).unwrap_or("").chars().filter(|c| !c.is_control()).take(80).collect();
        let why = format!("{} said {why}", self.c(k).name);
        self.way_failed(at, &why);
    }

    fn way_failed(&mut self, at: At, why: &str) {
        if let At::Match(m) = at
            && self.match_ref(m).going
        {
            return;
        }
        let Some(opened) = self.way_at(at).and_then(|w| w.opened.take()) else { return };
        let line = format!("path server {} failed: {why}", self.server_name(&opened.server));
        self.log(&line);
        let (humans, watchers) = self.who_at(at);
        self.close_way(Some(opened), &[humans, watchers].concat());
        self.next_way(at);
        if let At::Match(m) = at {
            self.match_go(m);
        }
    }

    /// The match a player is in, going, refereed by another server: its ticket's state.
    fn served(&mut self, k: ConnKey) -> Option<(MatchId, &mut Opened)> {
        let m = self.c(k).match_id?;
        let mt = self.matches.get_mut(&m).filter(|mt| mt.going && mt.refereed)?;
        Some((m, mt.way.as_mut()?.opened.as_mut()?))
    }

    /// srv.news: what the match's server says of a slot, passed on by any of its players: taken once, and only as the
    /// server signed it.
    pub(crate) fn on_srv_news(&mut self, k: ConnKey, m: &Map<String, Value>) {
        let Some(news) = m.get("news").and_then(|n| serde_json::from_value::<SignedNews>(n.clone()).ok()) else {
            return;
        };
        let Some((mid, o)) = self.served(k) else { return };
        if news.ticket != o.game.ticket
            || o.news.get(&news.slot).is_some_and(|&n| n >= news.n)
            || !news.from_server(&o.server)
        {
            return;
        }
        o.news.insert(news.slot, news.n);
        match news.news {
            RefNewsWire::Away => self.away_step(mid, news.slot, true),
            RefNewsWire::Back => self.away_step(mid, news.slot, false),
            RefNewsWire::Gone => self.silent_step(mid, news.slot),
        }
    }

    /// srv.lost { ticket }: a player's game cannot reach the match's server any more. Before the go the next way is
    /// taken. After it, one alone is the server's to rule out; when every player left says it, the server is gone and the match ends for them, none charged as a leaver.
    pub(crate) fn on_srv_lost(&mut self, k: ConnKey, m: &Map<String, Value>) {
        let ticket = m.get("ticket").and_then(Value::as_str);
        let going = |m: MatchId| self.match_ref(m).going;
        if let Some(at) = self.ticket_of_player(k, m)
            && !matches!(at, At::Match(m) if going(m))
        {
            let why = format!("{} lost it", self.c(k).name);
            return self.way_failed(at, &why);
        }
        let Some((mid, o)) = self.served(k) else { return };
        if ticket == Some(o.game.ticket.as_str()) {
            o.lost.insert(k);
            self.server_lost(mid);
        }
    }

    /// Ends a match whose every player has lost its server (`on_srv_lost`).
    pub(crate) fn server_lost(&mut self, m: MatchId) {
        let Some(mt) = self.matches.get(&m).filter(|mt| mt.going && mt.refereed && !mt.peers.is_empty()) else {
            return;
        };
        let Some(o) = mt.way.as_ref().and_then(|w| w.opened.as_ref()) else { return };
        if !mt.peers.iter().all(|p| o.lost.contains(p)) {
            return;
        }
        let line = format!("match server {} lost", self.server_name(&o.server));
        self.log(&line);
        if let Some(p) = self.match_ref(m).played.and_then(|pl| self.played.get_mut(&pl)) {
            p.forfeit = true;
        }
        self.end_match_spared(m, LeftWhy::Disconnected, true);
    }
}
