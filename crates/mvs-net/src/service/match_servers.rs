//! The servers a match may be played on beside the one its session's core runs on (`mvs_protocol::match_server`): the
//! player's list of them (`ServiceConfig::match_servers`), each looked at for its id and its round trip
//! (`link::relay::begin_probe`; the config's relay, which the player is signed in to, says its own), which the core is
//! told (the hello's `servers`, srv.list after it); and the places held
//! on them for the pages' matches.
//!
//! srv.open names a server and a match: this side links to that server (a link of its own, or the relay signed in when
//! it is that one), asks for its place (`match.join`) and says srv.ready, or srv.failed with why. match.go's secret
//! starts the match there (`match.begin`); the page's packets then go on that link (`MatchRoute::on`). The server's
//! signed news of a slot are passed on (srv.news), and a link lost for good said (srv.lost). The place is given up
//! (`match.quit`) at srv.end, or when the page is through with the match: a match over on the core is still shown to
//! its end.
//!
//! A session that ends with its own server (the main one gone for good) ends its match on another server too: playing
//! it on is step 5 of `docs/one-server-plan.md`.
//!
//! Deviation: the port's own (the build's matches go through its own servers).

use mvs_protocol::match_server::{SERVERS_MAX, ServerMs, SignedNews, TicketMatch, is_ticket, ticket_of};
use mvs_protocol::messages::{ClientMessage, ServerMessage};
use mvs_protocol::version::MATCH_FORMAT;

use crate::backend::{Ask, BackendKind};
use crate::link::relay::key::RelayKey;
use crate::link::relay::{ClientOptions, RelayClient, RelayProbe, StartWith, begin_probe};
use crate::pending::Pending;
use crate::service::custom::app_of;
use crate::service::page::PageId;
use crate::service::session::{SessionBase, Via};
use crate::service::{NetService, RELEASE_MS, SvcAsk, lock, normal_relay};

/// A server's round trip is measured again when a session opens and the last measure is this old (ms); a server that
/// did not answer is asked again after the shorter one.
/// Unverified: the port's own numbers.
const PROBE_AGAIN_MS: f64 = 60_000.0;
const PROBE_FAILED_MS: f64 = 10_000.0;

/// The way of a match whose link does not stand (yet): no link has this number.
const NO_LINK: Via = Via::Own(0);

/// A server of the player's list.
struct Listed {
    address: String,
    /// It is the config's relay: the link signed in says what it is, no probe takes a second place there.
    main: bool,
    probe: Option<Pending<RelayProbe>>,
    /// What the last probe found (None: no answer, or a server that takes no other's matches).
    found: Option<ServerMs>,
    tried: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    /// The link under way (`relay_connect_poll`'s ticket).
    Linking(u32),
    /// `match.join` out on it.
    Asked(Via),
    In(Via),
    /// Over: let go at the end of the step.
    Done(Option<Via>),
}

/// A page's place in a match on another server.
struct Place {
    page: PageId,
    server: String,
    game: TicketMatch,
    watcher: bool,
    stage: Stage,
    /// The link of its own it uses.
    own: Option<u32>,
    /// The core let the match go, and the page still shows it.
    ended: bool,
}

impl Place {
    fn via(&self) -> Option<Via> {
        match self.stage {
            Stage::Asked(v) | Stage::In(v) => Some(v),
            Stage::Linking(_) | Stage::Done(_) => None,
        }
    }
}

/// The service's part of it.
#[derive(Default)]
pub(crate) struct MatchServers {
    list: Vec<Listed>,
    places: Vec<Place>,
    /// The list and the Epic id each page's core was last told.
    told: Vec<(PageId, Vec<ServerMs>, Option<String>)>,
    /// The texts for the pages' cores, sent by their sessions (`path::said`).
    said: Vec<(PageId, String)>,
}

/// The ticket a referee's id names ("" when it is another's).
fn ticket_in(referee: &str) -> &str {
    referee.rsplit_once(".m").map(|(owner, _)| owner).filter(|t| is_ticket(t)).unwrap_or("")
}

impl NetService {
    // ---------- the list ----------

    /// The config's list, the servers it keeps as they were found.
    pub(crate) fn servers_set(&mut self, now: f64) {
        let mut old = std::mem::take(&mut self.servers.list);
        let relay = self.config.relay.as_deref().and_then(normal_relay);
        for a in self.config.match_servers.clone().unwrap_or_default() {
            let Some(address) = normal_relay(&a) else { continue };
            if self.servers.list.iter().any(|l| l.address == address) {
                continue;
            }
            let had = old.iter().position(|l| l.address == address).map(|i| old.swap_remove(i));
            let main = relay.as_ref() == Some(&address);
            let new = Listed { address, main, probe: None, found: None, tried: f64::NEG_INFINITY };
            self.servers.list.push(had.filter(|h| h.main == main).unwrap_or(new));
        }
        self.servers_look(now);
        self.servers_changed();
    }

    /// Measures the servers whose last measure is old.
    pub(crate) fn servers_look(&mut self, now: f64) {
        let Some(app) = self.direct.as_ref().map(app_of) else { return };
        let (epoch, wake) = (self.epoch(), self.waker());
        let main = self.main_server();
        for l in &mut self.servers.list {
            let again = if l.found.is_some() { PROBE_AGAIN_MS } else { PROBE_FAILED_MS };
            if l.probe.is_some() || now - l.tried < again {
                continue;
            }
            if l.main {
                (l.found, l.tried) = (main.clone(), now);
                continue;
            }
            let mut c = ClientOptions::new(&app, epoch);
            c.wake = wake.clone();
            l.tried = now;
            l.probe = Some(begin_probe(l.address.clone(), c));
        }
    }

    /// The config's relay as a match server: None while it is not signed in to, or takes no other server's matches.
    fn main_server(&self) -> Option<ServerMs> {
        self.eos_of(BackendKind::Relay).and_then(|b| lock(&b).match_server())
    }

    fn servers_found(&self) -> Vec<ServerMs> {
        self.servers.list.iter().filter_map(|l| l.found.clone()).take(SERVERS_MAX).collect()
    }

    /// The probes and links under way, looked at.
    pub(crate) fn servers_poll(&mut self, now: f64) {
        // (a list set before the service had the player's key)
        if self.servers.list.iter().any(|l| l.tried == f64::NEG_INFINITY) {
            self.servers_look(now);
        }
        // (signed in to, or out of, since)
        let main = self.main_server();
        for l in self.servers.list.iter_mut().filter(|l| l.main && l.found.is_some() != main.is_some()) {
            l.found.clone_from(&main);
        }
        let mut lines = Vec::new();
        for l in &mut self.servers.list {
            let Some(r) = l.probe.as_mut().and_then(Pending::poll) else { continue };
            l.probe = None;
            let was = l.found.take();
            let line = match r {
                RelayProbe::Found { relay, ms, matches, .. } if matches == Some(MATCH_FORMAT) => {
                    let found = ServerMs { id: relay, ms: u32::try_from(ms).unwrap_or(u32::MAX) };
                    let line = was.is_none().then(|| format!("match server {}: {ms} ms", l.address));
                    l.found = Some(found);
                    line
                }
                RelayProbe::Found { .. } => {
                    Some(format!("match server {}: takes no other server's matches", l.address))
                }
                RelayProbe::Failed(why) => Some(format!("match server {}: {why}", l.address)),
            };
            lines.extend(line);
        }
        for l in lines {
            self.log(&l);
        }
        self.servers_changed();
        self.places_link();
        self.servers_said(now);
    }

    /// This player's Epic id while signed in there.
    pub(crate) fn epic_me(&self) -> Option<String> {
        self.eos_of(BackendKind::Epic).map(|e| lock(&e).me().to_string()).filter(|id| !id.is_empty())
    }

    /// The cores told another list or another Epic id ('' once signed out) are told these. What is known now: a server
    /// that takes long to answer holds nobody else's word back.
    fn servers_changed(&mut self) {
        if self.servers.told.is_empty() {
            return;
        }
        let (servers, epic) = (self.servers_found(), self.epic_me());
        let MatchServers { told, said, .. } = &mut self.servers;
        for (page, last, last_epic) in told.iter_mut() {
            if *last == servers && *last_epic == epic {
                continue;
            }
            last.clone_from(&servers);
            last_epic.clone_from(&epic);
            let epic = Some(epic.clone().unwrap_or_default());
            said.push((*page, text(&ClientMessage::SrvList { servers: servers.clone(), epic })));
        }
    }

    /// The hello's `servers` for a session of a core on a relay, an empty list when the player has them all off: None
    /// when nothing is said of them (the core then takes this game for an older one).
    pub(crate) fn servers_for(&mut self, base: &SessionBase) -> Option<Vec<ServerMs>> {
        if self.config.match_servers.is_none() || base.eos(self).is_none_or(|b| lock(&b).kind() != BackendKind::Relay) {
            return None;
        }
        let (servers, epic) = (self.servers_found(), self.epic_me());
        self.servers.told.retain(|(p, ..)| *p != base.page);
        self.servers.told.push((base.page, servers.clone(), epic));
        Some(servers)
    }

    // ---------- the places ----------

    /// A core's text of a match on another server: srv.open and srv.end (true: not the page's), and match.go's secret.
    pub(crate) fn servers_told(&mut self, base: &SessionBase, m: &ServerMessage) -> bool {
        match m {
            ServerMessage::SrvOpen { server, r#match, watcher } => {
                self.place_open(base.page, server, r#match, *watcher);
                true
            }
            ServerMessage::SrvEnd { ticket } => {
                let shown = base.match_route.as_ref().is_some_and(|r| ticket_in(&r.referee) == ticket);
                if let Some(i) = self.place_of(base.page, ticket) {
                    self.servers.places[i].ended = true;
                    if !shown {
                        self.place_done(i);
                    }
                }
                true
            }
            ServerMessage::MatchGo { secret: Some(secret), .. } => {
                self.place_begin(base.page, secret);
                false
            }
            _ => false,
        }
    }

    fn place_of(&self, page: PageId, ticket: &str) -> Option<usize> {
        let of = |p: &Place| p.page == page && p.game.ticket == ticket && !matches!(p.stage, Stage::Done(_));
        self.servers.places.iter().position(of)
    }

    fn say(&mut self, page: PageId, m: &ClientMessage) {
        self.servers.said.push((page, text(m)));
    }

    fn place_open(&mut self, page: PageId, server: &str, game: &TicketMatch, watcher: bool) {
        let ticket = game.ticket.clone();
        if self.place_of(page, &ticket).is_some() {
            return;
        }
        let known = self.servers.list.iter().find(|l| l.found.as_ref().is_some_and(|f| f.id == server));
        let Some(address) = known.map(|l| l.address.clone()) else {
            return self.say(page, &ClientMessage::SrvFailed { ticket, why: "not in the list".into() });
        };
        let mut place = Place {
            page,
            server: server.to_string(),
            game: game.clone(),
            watcher,
            stage: Stage::Done(None),
            own: None,
            ended: false,
        };
        // (one sign-in a key on each relay: the signed-in one is used where it is that server)
        if known.is_some_and(|l| l.main) && self.eos_of(BackendKind::Relay).is_some() {
            self.servers.places.push(place);
            return self.place_ask(self.servers.places.len() - 1, Via::Backend(BackendKind::Relay));
        }
        if let Some((n, id)) = self.relay_link_in_use(&address) {
            self.servers.places.push(place);
            return self.place_linked(self.servers.places.len() - 1, n, &id);
        }
        let link = match self.relay_connect_join(&address) {
            Some(t) => Ok(t),
            None => self.place_connect(&address),
        };
        match link {
            Ok(t) => {
                place.stage = Stage::Linking(t);
                self.servers.places.push(place);
            }
            Err(why) => self.say(page, &ClientMessage::SrvFailed { ticket, why }),
        }
    }

    /// A link to a match server begun, under this player's own key: its id there is the one the core named.
    fn place_connect(&mut self, address: &str) -> Result<u32, String> {
        let o = self.direct.as_ref().ok_or("no key")?;
        let key = RelayKey::load(&o.key_file).map_err(|e| e.to_string())?;
        let mut c = ClientOptions::new(&app_of(o), self.epoch());
        c.faults = self.config.relay_faults;
        c.wake = self.waker();
        let p = RelayClient::begin_connect(address.to_string(), key, c, StartWith::default());
        Ok(self.relay_connect_begin(address, p))
    }

    fn places_link(&mut self) {
        for i in 0..self.servers.places.len() {
            let Stage::Linking(t) = self.servers.places[i].stage else { continue };
            match self.relay_connect_poll(t) {
                None => {}
                Some(Ok((n, id))) => self.place_linked(i, n, &id),
                Some(Err(why)) => self.place_failed(i, why),
            }
        }
    }

    fn place_linked(&mut self, i: usize, n: u32, id: &str) {
        self.servers.places[i].own = Some(n);
        if self.servers.places[i].server != id {
            return self.place_failed(i, "another server answers there".into());
        }
        self.place_ask(i, Via::Own(n));
    }

    fn place_ask(&mut self, i: usize, via: Via) {
        let p = &mut self.servers.places[i];
        p.stage = Stage::Asked(via);
        let (page, ticket, game, watcher) = (p.page, p.game.ticket.clone(), p.game.clone(), p.watcher);
        match self.backend(via).and_then(|b| lock(&b).match_join(&game, watcher)) {
            Some(ask) => self.place_asked(via, ask, SvcAsk::MatchJoin { page, ticket }),
            None => self.place_failed(i, "it takes no matches".into()),
        }
    }

    fn place_asked(&mut self, via: Via, ask: Ask, a: SvcAsk) {
        self.asks_out.insert((via, ask), a);
    }

    /// `match.join` answered.
    pub(crate) fn place_joined(&mut self, page: PageId, ticket: &str, r: Result<(), String>, now: f64) {
        let Some(i) = self.place_of(page, ticket) else { return };
        let Stage::Asked(via) = self.servers.places[i].stage else { return };
        if let Err(why) = r {
            self.place_failed(i, why);
            return self.servers_said(now);
        }
        self.servers.places[i].stage = Stage::In(via);
        // (a spectator of a match under way has had its match.go before its place)
        self.with_session(page, now, |_, s| {
            if let Some(route) = s.base_mut().match_route.as_mut().filter(|r| ticket_in(&r.referee) == ticket) {
                route.on = Some(via);
            }
        });
        self.say(page, &ClientMessage::SrvReady { ticket: ticket.to_string() });
        self.servers_said(now);
    }

    fn place_begin(&mut self, page: PageId, secret: &str) {
        let Some(ticket) = ticket_of(secret) else { return };
        // (a place lost while the go was on its way: the core has not been told of a match under way)
        let Some(via) = self.place_of(page, &ticket).and_then(|i| self.servers.places[i].via()) else {
            return self.say(page, &ClientMessage::SrvLost { ticket });
        };
        if let Some(ask) = self.backend(via).and_then(|b| lock(&b).match_begin(&ticket, secret)) {
            self.place_asked(via, ask, SvcAsk::MatchBegin { page, ticket });
        }
    }

    /// `match.begin` refused: the match does not start there for this player.
    pub(crate) fn place_unbegun(&mut self, page: PageId, ticket: &str, why: &str, now: f64) {
        let Some(i) = self.place_of(page, ticket) else { return };
        self.log(&format!("match server: not started: {why}"));
        self.place_lost(i);
        self.servers_said(now);
    }

    fn place_failed(&mut self, i: usize, why: String) {
        let (page, ticket) = (self.servers.places[i].page, self.servers.places[i].game.ticket.clone());
        self.log(&format!("match server: no place: {why}"));
        self.say(page, &ClientMessage::SrvFailed { ticket, why });
        self.place_done(i);
    }

    fn place_lost(&mut self, i: usize) {
        let (page, ticket) = (self.servers.places[i].page, self.servers.places[i].game.ticket.clone());
        self.say(page, &ClientMessage::SrvLost { ticket });
        self.place_done(i);
    }

    /// The link of a way is gone for good: its places with it.
    pub(crate) fn servers_lost(&mut self, via: Via, now: f64) {
        self.asks_out
            .retain(|(v, _), a| *v != via || !matches!(a, SvcAsk::MatchJoin { .. } | SvcAsk::MatchBegin { .. }));
        for i in 0..self.servers.places.len() {
            match self.servers.places[i].stage {
                Stage::Asked(v) if v == via => self.place_failed(i, "the link was lost".into()),
                Stage::In(v) if v == via => self.place_lost(i),
                _ => {}
            }
        }
        self.servers_said(now);
    }

    /// A match server's news of a slot, for the cores of its players here.
    pub(crate) fn servers_news(&mut self, via: Via, news: &SignedNews, now: f64) {
        let to: Vec<PageId> = (self.servers.places.iter())
            .filter(|p| p.stage == Stage::In(via) && p.game.ticket == news.ticket && !p.watcher)
            .map(|p| p.page)
            .collect();
        for p in to {
            self.say(p, &ClientMessage::SrvNews { news: news.clone() });
        }
        self.servers_said(now);
    }

    /// The way of a match a ticket's referee runs (None: another's): NO_LINK until the page's place stands.
    pub(crate) fn servers_way(&self, page: PageId, referee: &str) -> Option<Via> {
        let ticket = ticket_in(referee);
        if ticket.is_empty() {
            return None;
        }
        let i = self.place_of(page, ticket);
        Some(match i.map(|i| self.servers.places[i].stage) {
            Some(Stage::In(via)) => via,
            _ => NO_LINK,
        })
    }

    /// The pages whose match goes on `via`, a way not their session's.
    pub(crate) fn servers_pages(&self, via: Via) -> Vec<PageId> {
        let on = |p: &&Place| p.stage == Stage::In(via);
        self.servers.places.iter().filter(on).map(|p| p.page).collect()
    }

    /// The page is through with the match of that referee.
    pub(crate) fn servers_match_over(&mut self, page: PageId, referee: &str) {
        if let Some(i) = self.place_of(page, ticket_in(referee)) {
            self.place_done(i);
        }
    }

    /// The page's session is over.
    pub(crate) fn servers_page_over(&mut self, page: PageId) {
        self.servers.told.retain(|(p, ..)| *p != page);
        self.servers.said.retain(|(p, _)| *p != page);
        for i in 0..self.servers.places.len() {
            if self.servers.places[i].page == page {
                self.place_done(i);
            }
        }
    }

    fn place_done(&mut self, i: usize) {
        let stage = self.servers.places[i].stage;
        self.servers.places[i].stage = match stage {
            Stage::Linking(t) => {
                self.relay_connect_cancel(t);
                Stage::Done(None)
            }
            Stage::Asked(v) | Stage::In(v) => Stage::Done(Some(v)),
            Stage::Done(v) => Stage::Done(v),
        };
    }

    /// The end of a step: the places over are given up on their server, their links let go RELEASE_MS later (the next
    /// match may be there again).
    pub(crate) fn servers_settle(&mut self, now: f64) {
        if !self.servers.places.iter().any(|p| matches!(p.stage, Stage::Done(_))) {
            return;
        }
        for p in std::mem::take(&mut self.servers.places) {
            let Stage::Done(via) = p.stage else {
                self.servers.places.push(p);
                continue;
            };
            if let Some(b) = via.and_then(|v| self.backend(v)) {
                lock(&b).match_quit(&p.game.ticket);
            }
            if let Some(n) = p.own {
                self.release_later(n, RELEASE_MS, now);
            }
        }
    }

    // ---------- the texts for the cores ----------

    /// The texts for the page's core, for its session to send.
    pub(crate) fn servers_take_said(&mut self, page: PageId) -> Vec<String> {
        let (of, rest) = std::mem::take(&mut self.servers.said).into_iter().partition(|(p, _)| *p == page);
        self.servers.said = rest;
        let of: Vec<(PageId, String)> = of;
        of.into_iter().map(|(_, t)| t).collect()
    }

    /// Has the sessions send the texts for their cores (one in the middle of a call sends its own at its end).
    fn servers_said(&mut self, now: f64) {
        let mut pages: Vec<PageId> = self.servers.said.iter().map(|(p, _)| *p).collect();
        pages.dedup();
        for p in pages {
            self.with_session(p, now, |svc, s| s.path_said(svc, now));
        }
    }

    /// (tests) The places held, and the servers found.
    pub fn match_servers(&self) -> (usize, Vec<ServerMs>) {
        (self.servers.places.len(), self.servers_found())
    }
}

fn text(m: &ClientMessage) -> String {
    serde_json::to_string(m).expect("a message's text")
}
