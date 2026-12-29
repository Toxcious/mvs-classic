//! The queue ("the queue"). queue.join puts a player's ticket at the end of each of its modes' queues
//! (the multiqueue: a ticket waits in all it asked for, and the first match found takes it out of every one). A queue
//! pairs the oldest ticket with the best eligible partners. Selected custom fighters get a short head start.
//! A smaller group waits for more humans, never filled with bots. A found match
//! runs its pre-match on the games from queue.found and starts when every human has sent pm.perks, or queueStartMs
//! after queue.found. An unavailable fighter uses its owner's chosen backup. Only an older ticket missing
//! that choice needs pm.begin to pick from the shared fighters.
//! The session is its host's queue lobby: the others who join it are its guests. A guest waits only while the host
//! does, in the modes the host's join asks for and with the host's compatibility id, so every match the core finds
//! holds the host (the first one in). The relay's open queue has no host: every join is a ticket of its own, and its
//! matches are many at once.
//! (the port's own) Pairing by ping (`mvs_protocol::pairing`): a group's players share a way of playing their match (a
//! match server, or Epic) and its expected ping is within what its first ticket's wait allows, the best partner taken
//! first; a ticket whose own players share none is told so. While the referee has no room for one more match (MatchReferee::room) no group is matched: the tickets
//! wait on.

use indexmap::{IndexMap, IndexSet};
use mvs_protocol::agreement::{MatchContent, StageRef};
use mvs_protocol::fighters::{FighterRow, admission, is_fighter_key, same_gameplay};
use mvs_protocol::loadout::{cosmetics_of, read_loadout};
use mvs_protocol::lobby_rules::LobbyRules;
use mvs_protocol::messages::{QueueWhy, ServerMessage};
use mvs_protocol::online::{PARTY_MAX, PmKind, PmPick, QueueFoundMsg, QueueMode, QueuePlayer, compat_of};
use mvs_protocol::pairing::{Meet, NO_WAY_AFTER_MS, Reach, Seen, meet, pair_limit};
use mvs_protocol::queue_rules::{
    PARTY_WAIT_MS, QUEUE_MODES, QueueStage, map_index, queue_setup, queue_size, queue_slots, queue_team,
    queue_team_style, stage_admission, ticket_max,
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
type Waiting = Vec<Candidate>;

struct Candidate {
    id: TicketId,
    reach: Vec<Reach>,
    priority: Option<Priority>,
}

/// Only picks usable within this ticket can hold it back. The limit is relative to a
/// measured fallback group, if one exists. The normal connection limit always applies.
struct Priority {
    picks: Vec<FighterRow>,
    limit: Option<f64>,
}

/// Stored per human, including every member of a party. Creator links aren't needed for a shared pick.
pub(crate) struct Library {
    fighters: Vec<FighterRow>,
    stages: Vec<QueueStage>,
    stock: [u16; 4],
}

impl Library {
    fn read(m: &Map<String, Value>) -> Result<Self, QueueWhy> {
        let mut fighters = admission(m.get("fighters")).ok_or(QueueWhy::Fighters)?;
        for fighter in &mut fighters {
            fighter.page.clear();
        }
        let stages = stage_admission(m.get("stages")).ok_or(QueueWhy::Error)?;
        let stock = match m.get("stock") {
            Some(counts) => serde_json::from_value(counts.clone()).map_err(|_| QueueWhy::Error)?,
            None if stages.is_empty() => [0; 4],
            None => return Err(QueueWhy::Error),
        };
        Ok(Self { fighters, stages, stock })
    }

    /// Read both choices together. Only the original pick understands the legacy empty-string default.
    fn picks(&self, m: &Map<String, Value>) -> Option<(PmPick, Option<Box<mvs_protocol::online::QueueBackup>>)> {
        let asked = match m.get("character") {
            Some(v) => v.as_str()?,
            None => "",
        };
        let package = self.fighters.iter().any(|r| r.id == asked);
        let character = match asked {
            "" => DEFAULT_CHARACTER,
            a if package || CHARACTERS.contains(&a) => a,
            _ => return None,
        };
        let skin = if package { crate::core::package_skin(m.get("skin")) } else { asset_name(m.get("skin")) }?;
        let primary = PmPick { character: character.to_owned(), skin };
        let Some(backup) = m.get("backup") else { return Some((primary, None)) };
        let backup = backup.as_object()?;
        let character = backup.get("character")?.as_str()?;
        if !package || !CHARACTERS.contains(&character) || !backup.get("skin")?.is_string() {
            return None;
        }
        let skin = asset_name(backup.get("skin"))?;
        let loadout = match backup.get("loadout") {
            None | Some(Value::Null) => None,
            Some(v) => Some(read_loadout(v)?),
        };
        let backup = mvs_protocol::online::QueueBackup { character: character.to_owned(), skin, loadout };
        Some((primary, Some(Box::new(backup))))
    }
}

impl Queued {
    fn retry(&self, m: &Map<String, Value>) -> Result<(), QueueWhy> {
        let next = Library::read(m)?;
        if !same_gameplay(&self.library.fighters, &next.fighters) {
            return Err(QueueWhy::Fighters);
        }
        if self.library.stages != next.stages || self.library.stock != next.stock {
            return Err(QueueWhy::Error);
        }
        // A bare library status check carries no new selection. A repeated search must keep both picks.
        if ["character", "skin", "loadout", "backup", "mode", "modes", "draw"].iter().all(|k| !m.contains_key(*k)) {
            return Ok(());
        }
        let (pick, backup) = next.picks(m).ok_or(QueueWhy::Error)?;
        if self.character != pick.character
            || self.skin != pick.skin
            || self.backup != backup
            || self.loadout != m.get("loadout").and_then(read_loadout)
        {
            return Err(QueueWhy::Error);
        }
        Ok(())
    }
}

/// A set's extension to the base pool. Each peer can verify the draw against its own maps.
#[derive(Default)]
pub(crate) struct QueuePool {
    stock: usize,
    stages: Vec<StageRef>,
}

impl QueuePool {
    pub fn draw(&self, pick: u32, game: u32) -> String {
        map_index(self.stock + self.stages.len(), pick, game)
            .and_then(|i| i.checked_sub(self.stock))
            .and_then(|i| self.stages.get(i))
            .map(|s| s.map.clone())
            .unwrap_or_default()
    }

    pub fn content(&self, map: &str) -> Option<MatchContent> {
        let stage = self.stages.iter().find(|s| s.map == map)?.clone();
        Some(MatchContent { stage, rules: Vec::new() })
    }
}

/// With this many tickets waiting in a mode, a join is matched at the next beat with all others, not at once: every
/// look goes over all pairs of them.
const AT_ONCE_MAX: usize = 64;

/// How many picks a group gives back at the most for another (`fill_up`).
const AGAIN_MAX: u32 = 8;

const PICK_WINDOW_MS: f64 = 10_000.0;

/// One allowance for the entire match, growing from 10 to 15 ms over the priority window.
fn pick_allowance(wait_ms: f64) -> f64 {
    10.0 + 5.0 * (wait_ms / PICK_WINDOW_MS).clamp(0.0, 1.0)
}

struct Search<'a> {
    limit: f64,
    again: u32,
    /// When trying an alternative, every additional ticket has to support these picks.
    keep: &'a [&'a FighterRow],
    /// The fixed tickets in an alternative. New arrivals have to keep their own picks too.
    held: usize,
}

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

    /// A mode's complete tickets by build. Each pool matches separately. A ticket still waiting for
    /// a member is in none.
    fn waiting_of(&self, mode: QueueMode) -> Vec<Waiting> {
        let mut ids = IndexSet::new();
        let mut out: IndexMap<&str, Waiting> = IndexMap::new();
        for &t in self.waiting[mode_index(mode)].iter().filter(|&&t| self.complete(t)) {
            let ticket = self.ticket(t);
            let compat = self.c(ticket.joined[0]).compat.as_str();
            out.entry(compat).or_default().push(Candidate { id: t, reach: self.reach_of(t, &mut ids), priority: None });
        }
        out.into_values().collect()
    }

    /// Measure each protected ticket once against the ordinary draw before filtering any
    /// candidates. Otherwise the first unrelated opponent could take it early, or a search
    /// starting from the other end of the pair could bypass its latency allowance.
    fn priorities(&self, mode: QueueMode, list: &mut Waiting) {
        let mut active = Vec::new();
        for (first, candidate) in list.iter().enumerate() {
            let wait = self.now - self.ticket(candidate.id).whole;
            if wait >= PICK_WINDOW_MS {
                continue;
            }
            let picks: Vec<_> =
                self.selected(candidate.id).filter(|p| self.supports_pick(candidate.id, p)).cloned().collect();
            if picks.is_empty() {
                continue;
            }
            // In a hosted queue, two guests alone are never a possible fallback.
            let anchor = if self.open { first } else { 0 };
            let limit = self.draw_group(mode, list, anchor).and_then(|(group, players)| {
                let Meet::Ms(base) = meet(&players) else { return None };
                let loses_pick = group.iter().any(|&i| picks.iter().any(|p| !self.supports_pick(list[i].id, p)));
                loses_pick.then(|| base + pick_allowance(wait))
            });
            active.push((first, Priority { picks, limit }));
        }
        for (i, priority) in active {
            list[i].priority = Some(priority);
        }
    }

    /// Check both sides as each ticket joins, including when trying a different group.
    fn fits_priority(&self, list: &Waiting, taken: &[usize], next: usize, cost: Meet) -> bool {
        let accepts = |a: usize, b: usize| {
            list[a].priority.as_ref().is_none_or(|priority| {
                priority.limit.is_none_or(|max| matches!(cost, Meet::Ms(ms) if ms <= max))
                    && priority.picks.iter().all(|p| self.supports_pick(list[b].id, p))
            })
        };
        taken.iter().all(|&i| accepts(i, next) && accepts(next, i))
    }

    /// Take the best connection first, the older of two alike, within the first ticket's limit.
    fn draw_group<'a>(&self, mode: QueueMode, list: &'a Waiting, first: usize) -> Option<(Vec<usize>, Vec<&'a Reach>)> {
        let limit = pair_limit(self.now - self.ticket(list[first].id).since);
        let mut taken = vec![first];
        let mut players: Vec<&Reach> = list[first].reach.iter().collect();
        let mut search = Search { limit, again: AGAIN_MAX, keep: &[], held: 0 };
        self.fill_up(mode, list, &mut search, &mut taken, &mut players).then_some((taken, players))
    }

    fn group_of(&self, mode: QueueMode, list: &Waiting, first: usize) -> Option<Vec<usize>> {
        let (mut taken, players) = self.draw_group(mode, list, first)?;
        taken.sort_unstable();
        // After the window, prefer a group that saves a pick but never delay a backup match.
        if list.len() > taken.len()
            && let Some(preferred) = self.keep_selected(mode, list, first, &taken, &players)
        {
            return Some(preferred);
        }
        Some(taken)
    }

    fn queued_members(&self, id: TicketId) -> impl Iterator<Item = &Queued> {
        self.ticket(id).joined.iter().map(|&k| self.c(k).queued.as_ref().expect("a waiting ticket is queued"))
    }

    fn selected(&self, ticket: TicketId) -> impl Iterator<Item = &FighterRow> {
        self.queued_members(ticket).filter_map(|q| {
            let rows = &q.library.fighters;
            rows.binary_search_by(|r| r.id.cmp(&q.character)).ok().map(|i| &rows[i])
        })
    }

    fn supports_pick(&self, ticket: TicketId, pick: &FighterRow) -> bool {
        self.queued_members(ticket).all(|q| {
            let rows = &q.library.fighters;
            rows.binary_search_by(|r| r.id.cmp(&pick.id)).is_ok_and(|i| rows[i].play == pick.play)
        })
    }

    /// Try each ticket's missing picks in queue order. In the open queue only, a picker can
    /// take the first ticket's place if that ticket lacks the pick.
    fn keep_selected(
        &self,
        mode: QueueMode,
        list: &Waiting,
        first: usize,
        group: &[usize],
        players: &[&Reach],
    ) -> Option<Vec<usize>> {
        let supports = |i: usize, pick: &FighterRow| self.supports_pick(list[i].id, pick);
        let mut keep = Vec::new();
        let mut missing = Vec::new();
        for &owner in group {
            for p in self.selected(list[owner].id) {
                if group.iter().all(|&j| supports(j, p)) {
                    keep.push(p);
                } else if supports(owner, p) {
                    // A pick missing within its own party cannot be saved by changing opponents.
                    missing.push((owner, p));
                }
            }
        }
        if missing.is_empty() {
            return None;
        }
        let Meet::Ms(base) = meet(players) else { return None };
        let protected = keep.len();
        for &owner in group {
            let picks = missing.iter().filter_map(|&(i, p)| (i == owner).then_some(p));
            let (together, apart): (Vec<_>, Vec<_>) = picks.partition(|p| supports(first, p));
            for (anchor, wanted) in [(first, together), (owner, apart)] {
                if wanted.is_empty() || (anchor != first && !self.open) {
                    continue;
                }
                let mut held = vec![anchor];
                if anchor != owner {
                    held.push(owner);
                }
                let mut peers = held.iter().flat_map(|&i| list[i].reach.iter()).collect();
                let limit = pair_limit(self.now - self.ticket(list[anchor].id).since);
                let limit = limit.min(base + pick_allowance(self.now - self.ticket(list[owner].id).whole));

                // Try to save both partners' picks before spending either backup.
                let singles = wanted.chunks(1).filter(|_| wanted.len() > 1);
                for choices in std::iter::once(wanted.as_slice()).chain(singles) {
                    keep.truncate(protected);
                    keep.extend_from_slice(choices);
                    let mut search = Search { limit, again: AGAIN_MAX, keep: &keep, held: held.len() };
                    if self.fill_up(mode, list, &mut search, &mut held, &mut peers) {
                        held.sort_unstable();
                        return Some(held);
                    }
                }
            }
        }
        None
    }

    /// Avoid trading one player's backup for another's. The fixed tickets have their own keep list.
    fn fits_picks(&self, list: &Waiting, search: &Search<'_>, taken: &[usize], next: usize) -> bool {
        let added = list[next].id;
        search.keep.iter().all(|p| self.supports_pick(added, p))
            && taken[search.held..].iter().all(|&i| self.selected(list[i].id).all(|p| self.supports_pick(added, p)))
            && self
                .selected(added)
                .all(|p| self.supports_pick(added, p) && taken.iter().all(|&i| self.supports_pick(list[i].id, p)))
    }

    /// Adds tickets to `taken` (and their players) until they fill the mode. One the rest cannot be filled up with (a
    /// solo between two parties) is given back for the next best, `again` times over the whole group.
    fn fill_up<'a>(
        &self,
        mode: QueueMode,
        list: &'a Waiting,
        search: &mut Search<'_>,
        taken: &mut Vec<usize>,
        players: &mut Vec<&'a Reach>,
    ) -> bool {
        let (size, n) = (queue_size(mode), players.len());
        if n == size {
            return true;
        }
        let mut tried: Vec<usize> = Vec::new();
        loop {
            let mut best: Option<(usize, Meet)> = None;
            for (i, candidate) in list.iter().enumerate() {
                let reach = &candidate.reach;
                if taken.contains(&i) || tried.contains(&i) || n + reach.len() > size {
                    continue;
                }
                players.extend(reach);
                let m = meet(players);
                players.truncate(n);
                if m.fits(search.limit)
                    && best.is_none_or(|(_, b)| m.better(b))
                    && self.fits_priority(list, taken, i, m)
                    && (search.keep.is_empty() || (m != Meet::Unknown && self.fits_picks(list, search, taken, i)))
                    && self.slots_fit(mode, list, taken, i)
                {
                    best = Some((i, m));
                }
            }
            let Some((i, _)) = best else { return false };
            taken.push(i);
            players.extend(&list[i].reach);
            if self.fill_up(mode, list, search, taken, players) {
                return true;
            }
            taken.pop();
            players.truncate(n);
            tried.push(i);
            if search.again == 0 {
                return false;
            }
            search.again -= 1;
        }
    }

    /// Whether the tickets at `taken` and one more have room in the mode's teams (queue_slots).
    fn slots_fit(&self, mode: QueueMode, list: &Waiting, taken: &[usize], more: usize) -> bool {
        let sizes: Vec<u32> = (taken.iter().chain([&more]))
            .map(|&i| u32::try_from(list[i].reach.len()).expect("a party's size"))
            .collect();
        queue_slots(mode, &sizes).is_some()
    }

    /// Every match the queue holds the humans for (none while the referee has no room).
    fn match_queue(&mut self, mode: QueueMode) {
        for mut list in self.waiting_of(mode) {
            if !self.room() {
                return;
            }
            self.priorities(mode, &mut list);
            let mut i = 0;
            while i < list.len() && self.room() {
                // In a player-hosted queue the guests cannot start a match without their host.
                if !self.open && !self.ticket(list[i].id).members.contains(&self.host) {
                    break;
                }
                let Some(group) = self.group_of(mode, &list, i) else {
                    i += 1;
                    continue;
                };
                let tickets: Vec<TicketId> = group.iter().map(|&g| list[g].id).collect();
                self.found(mode, &tickets);
                // (a hosted queue's guests are let go with its host's match: `release_guests`)
                let left = &self.waiting[mode_index(mode)];
                i = list[..i].iter().filter(|c| left.contains(&c.id)).count();
                list.retain(|c| left.contains(&c.id));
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

    /// Intersect *after* pairing. Fighter names and release labels need not match. A shared stage also has to fit
    /// the chosen mode for every player, with an agreed offset after the stock maps.
    fn shared(&self, joined: &[ConnKey], mode: QueueMode) -> (Vec<FighterRow>, QueuePool) {
        let library = |&k: &ConnKey| &self.c(k).queued.as_ref().expect("a found human is queued").library;
        let mut libraries = joined.iter().map(library);
        let first = libraries.next().expect("a filled queue");
        let mut fighters = first.fighters.clone();
        let index = mode_index(mode);
        let stock = first.stock[index];
        let mut stages: Vec<_> = first.stages.iter().filter(|s| s.modes.contains(&mode)).collect();
        for other in libraries {
            fighters.retain(|f| other.fighters.iter().any(|r| r.id == f.id && r.play == f.play));
            if other.stock[index] != stock {
                stages.clear();
            }
            stages.retain(|s| {
                other.stages.iter().any(|r| r.map == s.map && r.revision == s.revision && r.modes.contains(&mode))
            });
        }
        let pool = if stock == 0 || stages.is_empty() {
            QueuePool::default()
        } else {
            let stages = stages
                .into_iter()
                .map(|s| StageRef { map: s.map.clone(), revision: Some(s.revision.clone()), ..StageRef::default() })
                .collect();
            QueuePool { stock: usize::from(stock), stages }
        };
        (fighters, pool)
    }

    /// A match is found for these tickets (in the order they joined, humans to the match's size): their humans take
    /// the slots queue_slots gives them. Go straight to perks when everyone has a playable pick.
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
        let (fighters, pool) = self.shared(&joined, mode);
        let mut repick = false;
        let mut players: Vec<Option<QueuePlayer>> = vec![None; size];
        let mut loadouts: Vec<Option<SlotLoadout>> = vec![None; size];
        for &k in &humans {
            let (c, s) = (self.c(k), slot(k));
            let q = c.queued.as_ref().expect("a found human is queued");
            let missing = is_fighter_key(&q.character) && !fighters.iter().any(|f| f.id == q.character);
            // Resolve once, before the reveal, perk filtering, match setup and record all use this selection.
            let (character, skin, loadout) = if !missing {
                (q.character.as_str(), q.skin.as_str(), q.loadout.as_ref())
            } else if let Some(b) = &q.backup {
                (b.character.as_str(), b.skin.as_str(), b.loadout.as_ref())
            } else {
                repick = true;
                ("", "", q.loadout.as_ref())
            };
            players[s] = Some(QueuePlayer {
                id: c.id.clone(),
                name: c.name.clone(),
                team: u32::try_from(queue_team(mode, s)).expect("a team"),
                character: character.to_owned(),
                skin: skin.to_owned(),
                bot: false,
                cosmetics: loadout.map(cosmetics_of),
                ..QueuePlayer::default()
            });
            loadouts[s] = loadout.cloned().map(|loadout| SlotLoadout { character: character.to_owned(), loadout });
        }
        // (the port's rule) every random choice of the match and its set from every human's draw (in the order they
        // joined), in this order: the map pick, then each game's match seed
        // (start_match)
        let draws: Vec<u32> = joined.iter().map(|&c| self.c(c).queued.as_ref().expect("queued").draw).collect();
        let rand = CombinedDraws::new(&draws);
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
        p.fighters = fighters.clone();
        let stages = pool.stages.clone();
        p.queue_pool = pool;
        p.loadouts = loadouts;
        let (id, map_pick) = (p.id.clone(), p.map_pick);
        if !repick {
            p.map = p.queue_pool.draw(p.map_pick, p.game);
            p.phase = PmPhase::Perks;
            p.picks =
                all.iter().map(|x| Some(PmPick { character: x.character.clone(), skin: x.skin.clone() })).collect();
            self.pm_later(pm, self.times.queue_start_ms, PmDue::Start);
        }
        for &c in &humans {
            let s = slot(c);
            let cl = self.cm(c);
            cl.pm = Some(pm);
            cl.slot = i32::try_from(s).expect("a slot");
            let msg = QueueFoundMsg {
                match_id: id.clone(),
                mode,
                map_pick,
                fighters: fighters.clone(),
                stages: stages.clone(),
                repick,
                players: all.clone(),
                me: u32::try_from(s).expect("a slot"),
                draw: self.c(c).found_draw,
            };
            self.send(c, &ServerMessage::QueueFound(msg));
        }
        let names: Vec<&str> = all.iter().map(|p| p.name.as_str()).collect();
        let line = format!("queue found {} {}", mode.id(), names.join(" / "));
        self.log(&line);
        if repick {
            self.begin_pre_match(pm);
        } else {
            self.path_begin(pm);
        }
        self.release_guests();
        let ids = humans.iter().map(|&c| self.c(c).id.clone()).collect();
        self.event(HostEvent::Found(ids));
    }

    // ---------- the handlers ----------

    /// queue.join { modes (or mode), character, skin, backup?, draw?, party?, fighters?, stages?, stock? }
    /// (a botAfter or waited an old game sends is ignored): answered queue.state { on: true } (searching),
    /// or off with 'error' when it is refused: not a queue
    /// session, no name yet, in a match,
    /// no mode, an invalid name, a character outside the admitted roster ('' is the default
    /// one, so that no bot plays the fighter the human plays), past the join budget, or a guest's with no mode left
    /// once cut to the host's (the host not queued among them). A party list that is not one, or one too large for a
    /// mode it names (1v1), is answered off Party; so is a member's join with no mode in common with its ticket's (the
    /// ticket waits on). A queued player gets its state again unless the build, picks or roster changed, which cancels
    /// the ticket. One in a found match is answered off, 'error', and the found match stands, unless its `draw` is
    /// another than that of the join the match answered: it has left that match and searches again.
    pub(crate) fn on_queue_join(&mut self, k: ConnKey, m: &Map<String, Value>) {
        let compat = compat_of(m.get("compat").unwrap_or(&Value::Null));
        let draw = draw_of(m.get("draw").unwrap_or(&Value::Null));
        if let Some(q) = &self.c(k).queued {
            // An idempotent retry may not keep a stale ticket alive after a change.
            let why = if compat != self.c(k).compat {
                QueueWhy::Compat
            } else if let Err(why) = q.retry(m) {
                why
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
            && self.c(k).pm.and_then(|p| self.pms.get(&p)).is_some_and(|p| {
                p.kind == PmKind::Queue && p.game == 1 && matches!(p.phase, PmPhase::Pick | PmPhase::Perks)
            })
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
        let library = match Library::read(m) {
            Ok(library) => library,
            Err(why) => return self.queue_off(k, why),
        };
        // (the port's own) no compatibility id: the core cannot tell whom this game may meet, and says so
        if compat.is_empty() {
            return self.queue_off(k, QueueWhy::Compat);
        }
        if modes.is_empty() || modes.len() != asks.len() {
            return self.queue_off(k, QueueWhy::Error);
        }
        let Some((PmPick { character, skin }, backup)) = library.picks(m) else {
            return self.queue_off(k, QueueWhy::Error);
        };
        self.cm(k).compat.clone_from(&compat);
        let id = self.c(k).id.clone();
        let Some(members) = party_of(m.get("party"), &id).filter(|ms| modes.iter().all(|&x| ms.len() <= ticket_max(x)))
        else {
            return self.queue_off(k, QueueWhy::Party);
        };
        // Every member still needs the same build. Keep each member's own packages until a match is found.
        if let Some(&held) = self.tickets.get(&members)
            && self.c(self.ticket(held).joined[0]).compat != compat
        {
            self.drop_ticket(held);
            for member in self.ticket(held).joined.clone() {
                self.queue_off(member, QueueWhy::Compat);
            }
            self.release_guests();
            return self.queue_off(k, QueueWhy::Compat);
        }
        // a guest's modes are cut to the host's own join's; with none left (the host not queued, no mode in common, or
        // another compatibility id than the host's) it is refused, and its net process searches again
        if !self.open && id != self.host {
            let host = self.host_client().map(|h| self.c(h));
            let hq = host.and_then(|h| h.queued.as_ref().filter(|_| h.compat == compat).map(|q| q.ticket));
            modes = match hq {
                Some(t) => {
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
        let loadout = m.get("loadout").and_then(read_loadout);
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
            self.cm(k).queued = Some(Queued { ticket: held, library, character, skin, loadout, backup, draw });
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
        self.cm(k).queued = Some(Queued { ticket: t, library, character, skin, loadout, backup, draw });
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
