//! A match's path (`mvs_protocol::path`): on a core that measures (`HostOptions::paths`), each pre-match of 2+ humans
//! asks whether to measure, sends the humans each other's Epic ids (path.peers), takes their reports (path.report)
//! and puts the ways the match can be played in order: this server, another server every one of its games allows, or
//! one human's app. The first way is taken at once and told to every human (pm.path); a way that fails is followed by
//! the next (`ways.rs`). At the go a chosen human still in the match referees it (ref.go, play.rs), and each of its
//! spectators is told where its streams come from (`path_watch`). A spectator takes no part in the measure; a way it
//! cannot be sent a lobby's match on (`watch_on_epic`, `takes_server`) is left out, and it does not join a match
//! under way on one.
//!
//! Deviation: the port's own rule (the build's matches go through its own servers).

use mvs_protocol::match_server::SERVERS_MAX;
use mvs_protocol::messages::{PathPeer, ServerMessage};
use mvs_protocol::path::{PATH_WAIT_MS, PathChoice, PathInput, choose, should_measure};
use mvs_protocol::relay_wire::is_key_id;
use serde_json::{Map, Value};

use crate::core::{Core, Due, PmId};
use crate::link::ConnKey;
use crate::timers::TimerId;
use crate::ways::{At, Way};

/// The most characters of an Epic id a hello may carry (a product user id is 32).
const EPIC_MAX: usize = 64;
/// The most links a path.report is read for (a match has at most 8 humans, each with a link to the 7 others).
const REPORT_LINKS: usize = 8;

/// A pre-match's path: the humans measured, by human index (their slot's order), and what they reported.
pub(crate) struct PathState {
    pub keys: Vec<ConnKey>,
    pub slots: Vec<i32>,
    pub epic: Vec<Option<String>>,
    /// the servers every human and spectator allows, by id (this one's own first when it is one), and each human's
    /// round trip to each (ms): its hello's or queue.join's, to this one then its report's
    pub names: Vec<String>,
    pub servers: Vec<Vec<Option<f64>>>,
    /// `links[i][j]`: the round trip human i reported to human j (ms)
    pub links: Vec<Vec<Option<f64>>>,
    pub reported: Vec<bool>,
    /// the wait for the reports (PATH_WAIT_MS), while it runs
    pub wait: Option<TimerId>,
    /// the choice is made (pm.path sent)
    pub decided: bool,
    /// the way taken and those left, until its match takes them along (`start_pre_match`)
    pub way: Option<Way>,
}

/// A human chosen to referee a match: its link and Epic id, and every measured human's Epic id by link (ref.go's
/// humans: the ids the links were measured on, not a later hello's).
#[derive(Clone, Debug)]
pub(crate) struct Chosen {
    pub key: ConnKey,
    pub slot: i32,
    pub epic: String,
    pub epics: Vec<(ConnKey, String)>,
}

/// A hello's Epic id: printable ASCII of 1..=EPIC_MAX characters; anything else none.
fn epic_of(v: Option<&Value>) -> Option<String> {
    let s = v?.as_str()?;
    let ok = !s.is_empty() && s.len() <= EPIC_MAX && s.bytes().all(|b| b.is_ascii_graphic());
    ok.then(|| s.to_string())
}

/// A round trip as a game sends it (ms): a finite number, 0 or more.
pub(crate) fn rtt_of(v: Option<&Value>) -> Option<f64> {
    v.and_then(Value::as_f64).filter(|r| r.is_finite() && *r >= 0.0)
}

/// A round trip as pm.path carries it: whole ms.
pub(crate) fn whole_ms(ms: f64) -> u32 {
    // (a finite round trip of 0 or more, clamped before the cast)
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let n = ms.round().clamp(0.0, f64::from(u32::MAX)) as u32;
    n
}

/// A hello's match servers: the first SERVERS_MAX with a server's id and a round trip; None: not a list.
fn servers_of(v: &Value) -> Option<Vec<(String, f64)>> {
    let one = |s: &Value| {
        let id = s.get("id")?.as_str().filter(|id| is_key_id(id))?;
        Some((id.to_string(), rtt_of(s.get("ms"))?))
    };
    Some(v.as_array()?.iter().take(SERVERS_MAX).filter_map(one).collect())
}

impl Core {
    /// srv.list: a hello's match servers and Epic id again, as they are now.
    pub(crate) fn on_srv_list(&mut self, k: ConnKey, m: &Map<String, Value>) {
        if let Some(s) = m.get("servers").and_then(servers_of) {
            self.cm(k).servers = Some(s);
        }
        if m.contains_key("epic") {
            self.cm(k).epic = epic_of(m.get("epic"));
        }
    }

    /// Whether a player's matches can go on the server with this id. This one takes a game that sent no list (one of
    /// an older version, which knows no other).
    pub(crate) fn takes_server(&self, k: ConnKey, id: &str) -> bool {
        match &self.c(k).servers {
            Some(s) => s.iter().any(|(x, _)| x == id),
            None => id == self.server,
        }
    }

    /// The servers a match of these humans and spectators can go on, by id, this one's own first when it is one. (A
    /// spectator is linked to this one whatever it allows.)
    fn shared_servers(&self, humans: &[ConnKey], watchers: &[ConnKey]) -> Vec<String> {
        let own = self.server.clone();
        let mut names: Vec<String> = Vec::new();
        if humans.iter().all(|&k| self.takes_server(k, &own)) {
            names.push(own.clone());
        }
        for (id, _) in humans.first().and_then(|&k| self.c(k).servers.as_ref()).into_iter().flatten() {
            let all = humans.iter().chain(watchers).all(|&k| self.takes_server(k, id));
            if all && *id != own && !names.contains(id) {
                names.push(id.clone());
            }
        }
        names
    }

    /// Each human's round trip to a server (ms): to this one its hello's own `rtt` first.
    pub(crate) fn rtts_to(&self, humans: &[ConnKey], id: &str) -> Vec<Option<f64>> {
        let one = |&k: &ConnKey| {
            let c = self.c(k);
            let listed = c.servers.iter().flatten().find(|(x, _)| x == id).map(|(_, ms)| *ms);
            if id == self.server { c.relay_rtt.or(listed) } else { listed }
        };
        humans.iter().map(one).collect()
    }

    /// A hello's path fields: the game's Epic id, its round trip to the relay, its Direct setting and its match servers
    /// (each hello's, the latest wins; `on_srv_list` what changed since).
    pub(crate) fn path_hello(&mut self, k: ConnKey, m: &Map<String, Value>) {
        let c = self.cm(k);
        c.epic = epic_of(m.get("epic"));
        c.relay_rtt = rtt_of(m.get("rtt"));
        c.direct = m.get("direct").and_then(Value::as_bool);
        c.servers = m.get("servers").and_then(servers_of);
    }

    /// The pre-match's path starts (queue.found, pm.begin, a set's rematch's pm.begin): on a core that measures,
    /// a pre-match of 2+ humans is measured (path.peers to each human, the reports waited for PATH_WAIT_MS) when
    /// `should_measure` says so; else its path is chosen at once and told.
    pub(crate) fn path_begin(&mut self, pm: PmId) {
        if !self.paths {
            return;
        }
        if let Some(w) = self.pm_mut(pm).path.take().and_then(|p| p.wait) {
            self.cancel(w);
        }
        let mut keys = self.pm(pm).humans.clone();
        keys.sort_by_key(|&k| self.c(k).slot);
        let n = keys.len();
        if n < 2 {
            return;
        }
        let slots: Vec<i32> = keys.iter().map(|&k| self.c(k).slot).collect();
        let epic: Vec<Option<String>> = keys.iter().map(|&k| self.c(k).epic.clone()).collect();
        // (two humans that give one Epic id cannot be told apart on Epic: a server referees, unmeasured)
        let twice = epic.iter().enumerate().any(|(i, e)| e.is_some() && epic[..i].contains(e));
        let ids: Vec<&str> = epic.iter().flatten().map(String::as_str).collect();
        let watchers: Vec<ConnKey> = self.pm(pm).watchers.iter().flatten().copied().collect();
        let watched = self.watch_on_epic(&watchers, &ids);
        let names = self.shared_servers(&keys, &watchers);
        let servers: Vec<Vec<Option<f64>>> = names.iter().map(|id| self.rtts_to(&keys, id)).collect();
        let measure =
            !twice && watched && should_measure(&servers, &epic.iter().map(Option::is_some).collect::<Vec<bool>>());
        let direct = self.pm(pm).lobby && keys.iter().all(|&k| self.c(k).direct == Some(true));
        let mut state = PathState {
            keys: keys.clone(),
            slots: slots.clone(),
            epic: epic.clone(),
            names,
            servers,
            links: vec![vec![None; n]; n],
            reported: vec![false; n],
            wait: None,
            decided: false,
            way: None,
        };
        if !measure {
            self.pm_mut(pm).path = Some(state);
            return self.path_decide(pm);
        }
        state.wait = Some(self.later(PATH_WAIT_MS, Due::PathWait(pm), false));
        self.pm_mut(pm).path = Some(state);
        for (i, &k) in keys.iter().enumerate() {
            let peers: Vec<PathPeer> = (0..n)
                .filter(|&j| j != i)
                .map(|j| PathPeer {
                    slot: u32::try_from(slots[j]).expect("a human's slot"),
                    epic: epic[j].clone().expect("measured: every human on Epic"),
                })
                .collect();
            self.send(k, &ServerMessage::PathPeers { peers, direct, wait: Some(whole_ms(PATH_WAIT_MS)) });
        }
        let line = format!("path measure {}", self.pm(pm).id);
        self.log(&line);
    }

    /// path.report { relay, peers: [{ slot, rtt }] }: a measured human's round trips, its first report alone. The
    /// choice is made once every human's is in.
    pub(crate) fn on_path_report(&mut self, k: ConnKey, m: &Map<String, Value>) {
        let Some(pm) = self.c(k).pm else { return };
        let Some(st) = self.pms.get_mut(&pm).filter(|p| p.alive).and_then(|p| p.path.as_mut()) else { return };
        if st.decided || st.wait.is_none() {
            return;
        }
        let Some(i) = st.keys.iter().position(|&x| x == k) else { return };
        if st.reported[i] {
            return;
        }
        st.reported[i] = true;
        if let Some(r) = rtt_of(m.get("relay"))
            && let Some(own) = st.names.iter().position(|id| *id == self.server)
        {
            st.servers[own][i] = Some(r);
        }
        if let Some(Value::Array(peers)) = m.get("peers") {
            for l in peers.iter().take(REPORT_LINKS) {
                let slot = l.get("slot").and_then(Value::as_i64);
                let Some(j) = st.slots.iter().position(|&s| Some(i64::from(s)) == slot) else { continue };
                if j != i {
                    st.links[i][j] = rtt_of(l.get("rtt"));
                }
            }
        }
        if st.reported.iter().all(|r| *r) {
            self.path_decide(pm);
        }
    }

    /// The wait for a pre-match's reports is over: the choice is made with those that came.
    pub(crate) fn path_wait(&mut self, pm: PmId, id: TimerId) {
        let Some(st) = self.pms.get_mut(&pm).filter(|p| p.alive).and_then(|p| p.path.as_mut()) else { return };
        if st.wait != Some(id) || st.decided {
            return;
        }
        st.wait = None;
        self.path_decide(pm);
    }

    /// The match is about to start: a path still waiting for reports is chosen with those it has.
    pub(crate) fn path_settle(&mut self, pm: PmId) {
        if self.pm(pm).path.as_ref().is_some_and(|p| !p.decided) {
            self.path_decide(pm);
        }
    }

    /// The pre-match's ways put in order (`path::choose`) and the first one taken (`next_way`). This server is the last
    /// way of a match whose games do not all allow it: each of them is linked to it, so it can always take the match.
    fn path_decide(&mut self, pm: PmId) {
        let size = self.pm(pm).players.len();
        let own = self.server.clone();
        let Some(st) = self.pm_mut(pm).path.as_mut() else { return };
        st.decided = true;
        let wait = st.wait.take();
        let mut input = PathInput { humans: st.keys.len(), servers: st.servers.clone(), links: st.links.clone() };
        let o = choose(&input);
        // (what each human reported to each other, by slot: a link that is missing shows in the log)
        let mut links = String::new();
        for (i, row) in st.links.iter().enumerate().filter(|_| st.reported.contains(&true)) {
            for (j, ms) in row.iter().enumerate().filter(|(j, _)| *j != i) {
                let ms = match ms {
                    Some(ms) => whole_ms(*ms).to_string(),
                    None if st.reported[i] => "none".to_string(),
                    None => "unreported".to_string(),
                };
                links.push_str(&format!(" {}>{} {ms}", st.slots[i], st.slots[j]));
            }
        }
        let (keys, slots, epic, mut names) = (st.keys.clone(), st.slots.clone(), st.epic.clone(), st.names.clone());
        if let Some(w) = wait {
            self.cancel(w);
        }
        let worst = |w: Option<f64>| w.map_or("-".to_string(), |w| format!("{}", whole_ms(w)));
        let servers: String =
            names.iter().zip(&o.servers).map(|(id, &w)| format!(" {} {}", self.server_name(id), worst(w))).collect();
        let line = format!(
            "path {} servers{} best {}{links}",
            self.pm(pm).id,
            if servers.is_empty() { " -" } else { &servers },
            worst(o.worst.iter().flatten().copied().reduce(f64::min))
        );
        self.log(&line);
        let mut left = o.order;
        if !names.contains(&own) {
            left.push(PathChoice::Server(names.len()));
            input.servers.push(self.rtts_to(&keys, &own));
            names.push(own);
        }
        let way = Way::new(size, keys, slots, epic, names, input, o.far, left);
        self.pm_mut(pm).path.as_mut().expect("read above").way = Some(way);
        self.next_way(At::Pm(pm));
    }

    /// Whether a human's app can send each of these spectators a match: its hello named an Epic id, which is none of
    /// the match's humans' (`humans`) and no other spectator's (the referee knows its senders by it alone).
    pub(crate) fn watch_on_epic(&self, watchers: &[ConnKey], humans: &[&str]) -> bool {
        let mut ids = humans.to_vec();
        watchers.iter().all(|&w| {
            let Some(e) = self.c(w).epic.as_deref().filter(|e| !ids.contains(e)) else { return false };
            ids.push(e);
            true
        })
    }

    /// A spectator of a match that a human's app referees, before its match.go: path.peers with the referee alone
    /// (the one Epic id it needs, which its match.go names too) and its pm.path at once, so that its game takes that
    /// link and measures nothing (a ping or a report it sends all the same is let be). Its side of the link always
    /// goes through Epic's relays, whatever the lobby's Direct settings: it shows the match behind and needs no
    /// shorter way. It is told no round trip (`ms` and `far` empty).
    pub(crate) fn path_watch(&mut self, k: ConnKey, chosen: &Chosen) {
        let peers =
            vec![PathPeer { slot: u32::try_from(chosen.slot).expect("a human's slot"), epic: chosen.epic.clone() }];
        self.send(k, &ServerMessage::PathPeers { peers, direct: false, wait: None });
        self.send(k, &ServerMessage::PmPath { referee: chosen.slot, ms: Vec::new(), far: Vec::new(), server: None });
    }
}
