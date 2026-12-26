//! The queue ("the queue"). queue.join puts a player's ticket at the end of each of its modes' queues
//! (the multiqueue: a ticket waits in all it asked for, and the first match found takes it out of every one). A queue
//! makes a match once tickets with the same build and gameplay mods have enough players (the oldest one
//! with those it meets best); a smaller group waits for more humans, never filled with bots. A found match
//! runs its pre-match on the games from queue.found and starts when every human has sent pm.perks, or queueStartMs
//! after queue.found.
//! The session is its host's queue lobby: the others who join it are its guests. A guest waits only while the host
//! does, in the modes the host's join asks for and with the host's compatibility id, so every match the core finds
//! holds the host (the first one in). The relay's open queue has no host: every join is a ticket of its own, and its
//! matches are many at once.
//! (the port's own) Pairing by ping (`mvs_protocol::pairing`): a group's players share a way of playing their match (a
//! match server, or Epic) and its expected ping is within what its first ticket's wait allows, the best partner taken
//! first; a ticket whose own players share none is told so. While the referee has no room for one more match (MatchReferee::room) no group is matched: the tickets
//! wait on.

use indexmap::{IndexMap, IndexSet};
use mvs_protocol::fighters::{admission, same_gameplay};
use mvs_protocol::loadout::{cosmetics_of, read_loadout};
use mvs_protocol::lobby_rules::LobbyRules;
use mvs_protocol::messages::{QueueWhy, ServerMessage};
use mvs_protocol::online::{PARTY_MAX, PmKind, PmPick, QueueFoundMsg, QueueMode, QueuePlayer, compat_of};
use mvs_protocol::pairing::{Meet, NO_WAY_AFTER_MS, Reach, Seen, meet, pair_limit};
use mvs_protocol::queue_rules::{
    PARTY_WAIT_MS, QUEUE_MODES, queue_setup, queue_size, queue_slots, queue_team, queue_team_style, ticket_max,
};
use mvs_protocol::roster::{CHARACTERS, DEFAULT_CHARACTER};
use serde_json::{Map, Value};

use crate::HostEvent;
use crate::core::{Core, Due, PmDue, PmPhase, Queued, SlotLoadout, Ticket, TicketId, asset_name, mode_index};
use crate::draws::{CombinedDraws, DRAW_LIMIT, draw_of};
use crate::link::ConnKey;
use crate::lobby::js_len;

/// A mode's complete waiting tickets of one compatibility id, in the queue's order, each with what its members can
/// play on.
type Waiting = Vec<(TicketId, Vec<Reach>)>;

/// The build and the complete gameplay roster. Admission sorted the rows by id.
/// Names, release labels and creator links need not match.
type Pool<'a> = (&'a str, Vec<(&'a str, &'a str)>);

/// With this many tickets waiting in a mode, a join is matched at the next beat with all others, not at once: every
/// look goes over all pairs of them.
const AT_ONCE_MAX: usize = 64;

/// How many picks a group gives back at the most for another (`fill_up`).
const AGAIN_MAX: u32 = 8;

/// queue.join `party` (QueueParty): its members, the sender's id among them, each an id of 1 to 64 characters, none
/// twice, at most PARTY_MAX; [id] for a join with none; None when it is not one (partyOf).
fn party_of(v: Option<&Value>, id: &str) -> Option<Vec<String>> {
    let Some(v) = v else { return Some(vec![id.to_string()]) };
    let members = v.as_object().and_then(|o| o.get("members")).and_then(Value::as_array)?;
    if members.is_empty() || members.len() > PARTY_MAX {
        return None;
    }
    let mut out: Vec<String> = Vec::new();
    for x in members {
        let s = x.as_str().filter(|s| !s.is_empty() && js_len(s) <= 64)?;
        if out.iter().any(|o| o == s) {
            return None;
        }
        out.push(s.to_string());
    }
    out.iter().any(|x| x == id).then_some(out)
}

impl Core {
    fn ticket(&self, t: TicketId) -> &Ticket {
        self.ticket_list.get(&t).unwrap_or_else(|| panic!("host core: no ticket {t}"))
    }

    fn ticket_mut(&mut self, t: TicketId) -> &mut Ticket {
        self.ticket_list.get_mut(&t).unwrap_or_else(|| panic!("host core: no ticket {t}"))
    }

    fn complete(&self, t: TicketId) -> bool {
        let t = self.ticket(t);
        t.joined.len() == t.members.len()
    }

    fn host_queued(&self) -> bool {
        self.host_client().is_some_and(|h| self.c(h).queued.is_some())
    }

    fn queue_off(&mut self, k: ConnKey, why: QueueWhy) {
        self.send(k, &ServerMessage::QueueState { on: false, why: Some(why), name: None });
    }

    /// Out of the queue (a cancel, pm.leave, a lost link): the player's whole ticket. Its other members are told
    /// queue.state off Party (their party is not whole: their net processes take it from there); while the host waits
    /// on, its modes' queues are looked at again (with the host out, release_guests lets every guest go).
    pub(crate) fn leave_queue(&mut self, k: ConnKey) {
        let Some(t) = self.c(k).queued.as_ref().map(|q| q.ticket) else { return };
        self.drop_ticket(t);
        for x in self.ticket(t).joined.clone() {
            if x != k {
                self.queue_off(x, QueueWhy::Party);
            }
        }
        if self.open || self.host_queued() {
            for mode in self.ticket(t).modes.clone() {
                self.match_soon(mode);
            }
        }
    }

    /// A ticket out of every queue, its members no longer queued: nobody is told.
    fn drop_ticket(&mut self, t: TicketId) {
        if let Some(late) = self.ticket_mut(t).late.take() {
            self.cancel(late);
        }
        let members = &self.ticket_list[&t].members;
        if self.tickets.get(members) == Some(&t) {
            self.tickets.shift_remove(members);
        }
        for mode in self.ticket(t).modes.clone() {
            self.waiting[mode_index(mode)].retain(|&x| x != t);
        }
        for x in self.ticket(t).joined.clone() {
            if let Some(c) = self.clients.get_mut(&x) {
                c.queued = None;
            }
        }
    }

    /// Every ticket out of the queues, each member told queue.state off with `why`.
    pub(crate) fn drop_all(&mut self, why: QueueWhy) {
        let mut all: Vec<TicketId> = Vec::new();
        for mode in QUEUE_MODES {
            for &t in &self.waiting[mode_index(mode)] {
                if !all.contains(&t) {
                    all.push(t);
                }
            }
        }
        for t in all {
            self.drop_ticket(t);
            for c in self.ticket(t).joined.clone() {
                self.queue_off(c, why);
            }
        }
    }

    /// (the port's rule) The host waits no more (a cancel, pm.leave, a found match): every guest still waiting is
    /// taken out and told queue.state off, 'error', which sends its net process on to search again.
    pub(crate) fn release_guests(&mut self) {
        if self.open || self.host_queued() {
            return;
        }
        self.drop_all(QueueWhy::Error);
    }

    /// A ticket whose members' joins did not all come within PARTY_WAIT_MS: out, those in told PartyLate; its modes'
    /// queues are looked at again.
    pub(crate) fn party_late(&mut self, t: TicketId) {
        let Some(ticket) = self.ticket_list.get_mut(&t) else { return };
        ticket.late = None;
        if self.complete(t) {
            return;
        }
        let modes = self.ticket(t).modes.clone();
        self.drop_ticket(t);
        for c in self.ticket(t).joined.clone() {
            self.queue_off(c, QueueWhy::PartyLate);
        }
        self.release_guests();
        for mode in modes {
            self.match_soon(mode);
        }
    }

    /// What each member of a ticket can play a match on. The servers are numbered in `ids`, this one the first.
    fn reach_of(&self, t: TicketId, ids: &mut IndexSet<String>) -> Vec<Reach> {
        let one = |&k: &ConnKey| {
            let c = self.c(k);
            let own = Seen {
                server: ids.insert_full(self.server.clone()).0,
                ms: self.rtts_to(&[k], &self.server)[0],
                on: self.server.is_empty() || self.takes_server(k, &self.server),
            };
            let others = c.servers.iter().flatten().filter(|(id, _)| *id != self.server);
            let mut servers = vec![own];
            for (id, ms) in others {
                let server = ids.get_index_of(id).unwrap_or_else(|| ids.insert_full(id.clone()).0);
                if servers.iter().all(|s| s.server != server) {
                    servers.push(Seen { server, ms: Some(*ms), on: true });
                }
            }
            Reach { epic: self.paths && c.epic.is_some(), servers }
        };
        self.ticket(t).joined.iter().map(one).collect()
    }

    /// A mode's complete tickets by build and roster. Each pool matches separately. A ticket still waiting for
    /// a member is in none.
    fn waiting_of(&self, mode: QueueMode) -> Vec<Waiting> {
        let mut ids = IndexSet::new();
        let mut out: IndexMap<Pool<'_>, Waiting> = IndexMap::new();
        for &t in self.waiting[mode_index(mode)].iter().filter(|&&t| self.complete(t)) {
            let ticket = self.ticket(t);
            let compat = self.c(ticket.joined[0]).compat.as_str();
            let roster = ticket.fighters.iter().map(|r| (r.id.as_str(), r.play.as_str())).collect();
            out.entry((compat, roster)).or_default().push((t, self.reach_of(t, &mut ids)));
        }
        out.into_values().collect()
    }

    /// A match for the ticket at `first` of the list: those it meets best (`meet`, over all the group's players),
    /// one after another, each within what this one's wait allows (`pair_limit`), the older of two alike, until they
    /// fill the mode. Their places in the list, in its order; None when they do not fill it.
    fn group_of(&self, mode: QueueMode, list: &Waiting, first: usize) -> Option<Vec<usize>> {
        let limit = pair_limit(self.now - self.ticket(list[first].0).since);
        let mut taken = vec![first];
        let mut players: Vec<&Reach> = list[first].1.iter().collect();
        let mut again = AGAIN_MAX;
        self.fill_up(mode, list, limit, &mut taken, &mut players, &mut again).then(|| {
            taken.sort_unstable();
            taken
        })
    }

    /// Adds tickets to `taken` (and their players) until they fill the mode. One the rest cannot be filled up with (a
    /// solo between two parties) is given back for the next best, `again` times over the whole group.
    fn fill_up<'a>(
        &self,
        mode: QueueMode,
        list: &'a Waiting,
        limit: f64,
        taken: &mut Vec<usize>,
        players: &mut Vec<&'a Reach>,
        again: &mut u32,
    ) -> bool {
        let (size, n) = (queue_size(mode), players.len());
        if n == size {
            return true;
        }
        let mut tried: Vec<usize> = Vec::new();
        loop {
            let mut best: Option<(usize, Meet)> = None;
            for (i, (_, reach)) in list.iter().enumerate() {
                if taken.contains(&i) || tried.contains(&i) || n + reach.len() > size {
                    continue;
                }
                players.extend(reach);
                let m = meet(players);
                players.truncate(n);
                if m.fits(limit) && best.is_none_or(|(_, b)| m.better(b)) && self.slots_fit(mode, list, taken, i) {
                    best = Some((i, m));
                }
            }
            let Some((i, _)) = best else { return false };
            taken.push(i);
            players.extend(&list[i].1);
            if self.fill_up(mode, list, limit, taken, players, again) {
                return true;
            }
            taken.pop();
            players.truncate(n);
            tried.push(i);
            if *again == 0 {
                return false;
            }
            *again -= 1;
        }
    }

    /// Whether the tickets at `taken` and one more have room in the mode's teams (queue_slots).
    fn slots_fit(&self, mode: QueueMode, list: &Waiting, taken: &[usize], more: usize) -> bool {
        let sizes: Vec<u32> =
            (taken.iter().chain([&more])).map(|&i| u32::try_from(list[i].1.len()).expect("a party's size")).collect();
        queue_slots(mode, &sizes).is_some()
    }

    /// Every match the queue holds the humans for (none while the referee has no room).
    fn match_queue(&mut self, mode: QueueMode) {
        for mut list in self.waiting_of(mode) {
            let mut i = 0;
            while i < list.len() && self.room() {
                let Some(group) = self.group_of(mode, &list, i) else {
                    i += 1;
                    continue;
                };
                let tickets: Vec<TicketId> = group.iter().map(|&g| list[g].0).collect();
                self.found(mode, &tickets);
                // (a hosted queue's guests are let go with its host's match: `release_guests`)
                let left = &self.waiting[mode_index(mode)];
                // (the older ones that found no match find none among fewer)
                i = list[..i].iter().filter(|(t, _)| left.contains(t)).count();
                list.retain(|(t, _)| left.contains(t));
            }
        }
    }

    /// A look at a mode's queue on a join or a leave: at once, or left to the beat when many wait (AT_ONCE_MAX).
    fn match_soon(&mut self, mode: QueueMode) {
        if self.waiting[mode_index(mode)].len() <= AT_ONCE_MAX {
            self.match_queue(mode);
        }
    }

    /// The complete tickets whose own players share no way of playing after NO_WAY_AFTER_MS (a party with a server on
    /// each that the other has off, a game with none on): out, each member told NoServer (Party to an older game,
    /// which does not know the word).
    fn drop_wayless(&mut self) {
        if !self.open {
            return;
        }
        let mut all: Vec<TicketId> = self.waiting.iter().flatten().copied().collect();
        all.sort_unstable();
        all.dedup();
        for t in all {
            if !self.complete(t) || self.now - self.ticket(t).whole < NO_WAY_AFTER_MS {
                continue;
            }
            let reach = self.reach_of(t, &mut IndexSet::new());
            if meet(&reach.iter().collect::<Vec<_>>()) != Meet::No {
                continue;
            }
            self.drop_ticket(t);
            for k in self.ticket(t).joined.clone() {
                let knows = self.c(k).servers.is_some();
                self.queue_off(k, if knows { QueueWhy::NoServer } else { QueueWhy::Party });
            }
        }
    }

    /// The queue's beat: every group of a match's worth of humans is matched (the ping allowed rises with the
    /// wait, and the referee's room comes back). A queue never fills with bots: a ticket waits until enough humans
    /// are found, or it is cancelled.
    /// A panic of the core here is a bug and is not caught.
    pub(crate) fn fill_queues(&mut self) {
        self.drop_wayless();
        for mode in QUEUE_MODES {
            self.match_queue(mode);
        }
    }

    /// A match is found for these tickets (in the order they joined, humans to the match's size): their humans take
    /// the slots queue_slots gives them. Its pre-match runs on the games from queue.found (Match Found, VS, perks;
    /// the picks were made before the join), so the record enters at phase perks.
    fn found(&mut self, mode: QueueMode, group: &[TicketId]) {
        let sizes: Vec<u32> =
            group.iter().map(|&t| u32::try_from(self.ticket(t).joined.len()).expect("a party's size")).collect();
        let slots = queue_slots(mode, &sizes).expect("host core: a found group fits its mode");
        let joined: Vec<ConnKey> = group.iter().flat_map(|&t| self.ticket(t).joined.clone()).collect();
        let mut slot_of: Vec<(ConnKey, usize)> = Vec::new();
        for (i, &t) in group.iter().enumerate() {
            for (k, &c) in self.ticket(t).joined.iter().enumerate() {
                slot_of.push((c, slots[i][k]));
            }
        }
        let slot = |c: ConnKey| slot_of.iter().find(|x| x.0 == c).expect("a found human's slot").1;
        let mut humans = joined.clone();
        humans.sort_by_key(|&c| slot(c));
        let size = queue_size(mode);
        let mut players: Vec<Option<QueuePlayer>> = vec![None; size];
        let mut loadouts: Vec<Option<SlotLoadout>> = vec![None; size];
        for &k in &humans {
            let (c, s) = (self.c(k), slot(k));
            let q = c.queued.as_ref().expect("a found human is queued");
            players[s] = Some(QueuePlayer {
                id: c.id.clone(),
                name: c.name.clone(),
                team: u32::try_from(queue_team(mode, s)).expect("a team"),
                character: q.character.clone(),
                skin: q.skin.clone(),
                bot: false,
                cosmetics: q.loadout.as_ref().map(cosmetics_of),
                ..QueuePlayer::default()
            });
            loadouts[s] = q.loadout.clone().map(|loadout| SlotLoadout { character: q.character.clone(), loadout });
        }
        // (the port's rule) every random choice of the match and its set from every human's draw (in the order they
        // joined), in this order: the map pick, then each game's match seed
        // (start_match)
        let draws: Vec<u32> = joined.iter().map(|&c| self.c(c).queued.as_ref().expect("queued").draw).collect();
        let rand = CombinedDraws::new(&draws);
        let fighters = self.ticket(group[0]).fighters.clone();
        for &k in &joined {
            let draw = self.c(k).queued.as_ref().map(|q| q.draw);
            self.cm(k).found_draw = draw;
        }
        for &t in group {
            self.drop_ticket(t);
        }
        let all: Vec<QueuePlayer> =
            players.into_iter().map(|p| p.expect("a group of humans fills every slot")).collect();
        // (the port's rule: one of the mode's unranked rotation maps, each as likely, by a pick each game takes from
        // its pool; the lobby's time, the mode's ring-outs: queue_setup)
        let setup = queue_setup(mode, &all, LobbyRules::new().match_duration);
        let pm = self.new_pre_match(
            PmKind::Queue,
            Some(mode),
            false,
            queue_team_style(mode),
            None,
            all.clone(),
            setup,
            &humans,
            Some(rand),
        );
        let p = self.pms.get_mut(&pm).expect("the new pre-match");
        p.fighters = fighters;
        p.phase = PmPhase::Perks;
        p.picks = all.iter().map(|x| Some(PmPick { character: x.character.clone(), skin: x.skin.clone() })).collect();
        p.loadouts = loadouts;
        let (id, map_pick) = (p.id.clone(), p.map_pick);
        let ms = self.times.queue_start_ms;
        self.pm_later(pm, ms, PmDue::Start);
        for &c in &humans {
            let s = slot(c);
            let cl = self.cm(c);
            cl.pm = Some(pm);
            cl.slot = i32::try_from(s).expect("a slot");
            let msg = QueueFoundMsg {
                match_id: id.clone(),
                mode,
                map_pick,
                players: all.clone(),
                me: u32::try_from(s).expect("a slot"),
                draw: self.c(c).found_draw,
            };
            self.send(c, &ServerMessage::QueueFound(msg));
        }
        let names: Vec<&str> = all.iter().map(|p| p.name.as_str()).collect();
        let line = format!("queue found {} {}", mode.id(), names.join(" / "));
        self.log(&line);
        self.path_begin(pm);
        self.release_guests();
        let ids = humans.iter().map(|&c| self.c(c).id.clone()).collect();
        self.event(HostEvent::Found(ids));
    }

    // ---------- the handlers ----------

    /// queue.join { modes (or mode), character, skin, draw?, party?, fighters? } (a botAfter or waited an old game sends is
    /// ignored): answered queue.state { on: true } (searching), or off with 'error' when it is refused: not a queue
    /// session, no name yet, in a match,
    /// no mode, an invalid name, a character outside the admitted roster ('' is the default
    /// one, so that no bot plays the fighter the human plays), past the join budget, or a guest's with no mode left
    /// once cut to the host's (the host not queued among them). A party list that is not one, or one too large for a
    /// mode it names (1v1), is answered off Party; so is a member's join with no mode in common with its ticket's (the
    /// ticket waits on). A queued player gets its state again unless the build or roster changed, which cancels
    /// the ticket. One in a found match is answered off, 'error', and the found match stands, unless its `draw` is
    /// another than that of the join the match answered: it has left that match and searches again.
    pub(crate) fn on_queue_join(&mut self, k: ConnKey, m: &Map<String, Value>) {
        let compat = compat_of(m.get("compat").unwrap_or(&Value::Null));
        let draw = draw_of(m.get("draw").unwrap_or(&Value::Null));
        if let Some(q) = &self.c(k).queued {
            // An idempotent retry may not keep a stale ticket alive after a change.
            let why = if compat != self.c(k).compat {
                QueueWhy::Compat
            } else if admission(m.get("fighters")).is_none_or(|r| !same_gameplay(&self.ticket(q.ticket).fighters, &r)) {
                QueueWhy::Fighters
            } else {
                // (the match found answers the latest join)
                if let (Some(d), Some(q)) = (draw, &mut self.cm(k).queued) {
                    q.draw = d;
                }
                return self.send(k, &ServerMessage::QueueState { on: true, why: None, name: None });
            };
            self.leave_queue(k);
            self.release_guests();
            return self.queue_off(k, why);
        }
        self.gone_on(k);
        // A join sent before its game saw the match found: it cancelled that search and began another. The game drops
        // that queue.found by its draw, so it is out of the match here too.
        if draw.is_some()
            && self.c(k).found_draw.is_some_and(|d| draw != Some(d))
            && self.c(k).pm.and_then(|p| self.pms.get(&p)).is_some_and(|p| p.phase == PmPhase::Perks && !p.begun)
        {
            self.leave_pre_match(k);
        }
        if self.c(k).pm.is_some() {
            return self.queue_off(k, QueueWhy::Error);
        }
        let asks: Vec<&Value> = match m.get("modes") {
            Some(Value::Array(a)) => a.iter().collect(),
            _ => vec![m.get("mode").unwrap_or(&Value::Null)],
        };
        let mut modes: Vec<QueueMode> =
            QUEUE_MODES.into_iter().filter(|x| asks.iter().any(|a| a.as_str() == Some(x.id()))).collect();
        let now = self.now;
        let c = self.c(k);
        if self.custom || !c.named || c.in_lobby || c.match_id.is_some() || !self.cm(k).join.take(1.0, now) {
            return self.queue_off(k, QueueWhy::Error);
        }
        let Some(fighters) = admission(m.get("fighters")) else {
            return self.queue_off(k, QueueWhy::Fighters);
        };
        let asked = m.get("character").and_then(Value::as_str).unwrap_or_default();
        let package = fighters.iter().any(|r| r.id == asked);
        let skin = if package { crate::core::package_skin(m.get("skin")) } else { asset_name(m.get("skin")) };
        let character = match asked {
            "" => Some(DEFAULT_CHARACTER.to_string()),
            a if package => Some(a.to_string()),
            a => CHARACTERS.iter().find(|&&x| x == a).map(|x| (*x).to_string()),
        };
        // (the port's own) no compatibility id: the core cannot tell whom this game may meet, and says so
        if compat.is_empty() {
            return self.queue_off(k, QueueWhy::Compat);
        }
        if modes.is_empty() || modes.len() != asks.len() {
            return self.queue_off(k, QueueWhy::Error);
        }
        let (Some(character), Some(skin)) = (character, skin) else {
            return self.queue_off(k, QueueWhy::Error);
        };
        self.cm(k).compat.clone_from(&compat);
        let id = self.c(k).id.clone();
        let Some(members) = party_of(m.get("party"), &id).filter(|ms| modes.iter().all(|&x| ms.len() <= ticket_max(x)))
        else {
            return self.queue_off(k, QueueWhy::Party);
        };
        // Never let one compatible party member stand in for incompatible peers.
        // Fail the entire partial ticket immediately instead of waiting for a timeout.
        if let Some(&held) = self.tickets.get(&members) {
            let ticket = self.ticket(held);
            let why = if self.c(ticket.joined[0]).compat != compat {
                Some(QueueWhy::Compat)
            } else if !same_gameplay(&ticket.fighters, &fighters) {
                Some(QueueWhy::Fighters)
            } else {
                None
            };
            if let Some(why) = why {
                self.drop_ticket(held);
                for member in self.ticket(held).joined.clone() {
                    self.queue_off(member, why);
                }
                self.release_guests();
                return self.queue_off(k, why);
            }
        }
        // a guest's modes are cut to the host's own join's; with none left (the host not queued, no mode in common, or
        // another compatibility id than the host's) it is refused, and its net process searches again
        if !self.open && id != self.host {
            let host = self.host_client().map(|h| self.c(h));
            let hq = host.and_then(|h| h.queued.as_ref().filter(|_| h.compat == compat).map(|q| q.ticket));
            modes = match hq {
                Some(t) => {
                    if !same_gameplay(&self.ticket(t).fighters, &fighters) {
                        return self.queue_off(k, QueueWhy::Fighters);
                    }
                    let hm = &self.ticket(t).modes;
                    modes.into_iter().filter(|x| hm.contains(x)).collect()
                }
                None => Vec::new(),
            };
            if modes.is_empty() {
                return self.queue_off(k, QueueWhy::Error);
            }
        }
        // (the join's draw, or the core's for a game that sent none)
        let draw = match draw {
            Some(d) => d,
            None => u32::try_from(self.rand.int(0, DRAW_LIMIT)).expect("below 2^32"),
        };
        let loadout = read_loadout(m.get("loadout").unwrap_or(&Value::Null));
        // (the port's own) the game's smallest round trip to the relay
        let rtt = m.get("rtt").and_then(Value::as_f64).filter(|r| r.is_finite() && *r >= 0.0);
        // (the pairing and a match's path take the latest round trip a game sent: its hello's, then its join's)
        if rtt.is_some() {
            self.cm(k).relay_rtt = rtt;
        }
        // a later member's join: into its ticket, whose modes are cut to this join's; the ticket complete, it is
        // matched
        if let Some(&held) = self.tickets.get(&members) {
            let keep: Vec<QueueMode> = self.ticket(held).modes.iter().copied().filter(|x| modes.contains(x)).collect();
            if keep.is_empty() {
                return self.queue_off(k, QueueWhy::Party);
            }
            let cut: Vec<QueueMode> = self.ticket(held).modes.iter().copied().filter(|x| !keep.contains(x)).collect();
            for &x in &cut {
                self.waiting[mode_index(x)].retain(|&t| t != held);
            }
            self.ticket_mut(held).modes.clone_from(&keep);
            for &mode in &cut {
                self.match_soon(mode);
            }
            self.ticket_mut(held).joined.push(k);
            self.cm(k).queued = Some(Queued { ticket: held, character, skin, loadout, draw });
            self.send(k, &ServerMessage::QueueState { on: true, why: None, name: None });
            if !self.complete(held) {
                return;
            }
            self.ticket_mut(held).whole = now;
            if let Some(late) = self.ticket_mut(held).late.take() {
                self.cancel(late);
            }
            for &mode in &keep {
                if self.c(k).queued.is_some() {
                    self.match_soon(mode);
                }
            }
            return;
        }
        // a first join: a new ticket, its wait for the rest of its members from now
        self.ticket_ids += 1;
        let t = self.ticket_ids;
        let ticket = Ticket {
            fighters,
            members: members.clone(),
            joined: vec![k],
            modes: modes.clone(),
            since: now,
            whole: now,
            late: None,
        };
        self.ticket_list.insert(t, ticket);
        if !self.complete(t) {
            let late = self.later(PARTY_WAIT_MS, Due::PartyLate(t), false);
            self.ticket_mut(t).late = Some(late);
        }
        self.tickets.insert(members, t);
        self.cm(k).queued = Some(Queued { ticket: t, character, skin, loadout, draw });
        for &mode in &modes {
            self.waiting[mode_index(mode)].push(t);
        }
        self.send(k, &ServerMessage::QueueState { on: true, why: None, name: None });
        for &mode in &modes {
            if self.c(k).queued.is_some() {
                self.match_soon(mode);
            }
        }
    }

    /// queue.cancel: out of the queue, answered queue.state off, 'cancel' (the host's lets its waiting guests go,
    /// release_guests). A found match is not cancelled (the build's CanBack is false from Match Found on): a cancel
    /// after queue.found is ignored, without an answer.
    pub(crate) fn on_queue_cancel(&mut self, k: ConnKey) {
        if self.c(k).pm.is_some() {
            return;
        }
        self.leave_queue(k);
        self.queue_off(k, QueueWhy::Cancel);
        self.release_guests();
    }
}
