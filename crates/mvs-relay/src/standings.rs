//! Dedicated queue standings. A single worker owns the journal, ratings and
//! ordered reads. No disk access or rating lookups on the relay's match loop.
use crate::core::Session;
use mvs_protocol::{profile::MatchRecord, relay_wire::ServerMessage, roster::CHARACTERS, standings::*};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet, VecDeque},
    fs::{File, OpenOptions},
    io::{self, BufRead, BufReader, Seek, Write},
    path::PathBuf,
    sync::mpsc::{self, Receiver, SyncSender},
    thread,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Game {
    pub record: MatchRecord,
    pub doubles: Vec<u32>,
    pub icons: Vec<String>,
}
impl Game {
    fn valid(&self) -> bool {
        let r = &self.record;
        let size = match r.mode.0 {
            0 => 2,
            1 => 4,
            _ => return false,
        };
        !r.custom
            && r.checked
            && !r.id.is_empty()
            && (0..=1).contains(&r.winning_team)
            && r.players.len() == size
            && self.icons.len() == size
            && self.doubles.len() == size
            && r.players.iter().filter(|p| p.team == 0).count() == size / 2
            && r.players.iter().enumerate().all(|(i, p)| {
                p.slot == i as i32
                    && !p.bot
                    && !p.id.is_empty()
                    && (0..=1).contains(&p.team)
                    && p.winner == (p.team == r.winning_team)
                    && CHARACTERS.contains(&p.character.as_str())
                    && !r.players[..i].iter().any(|q| q.id == p.id)
            })
    }
}

const INITIAL: i32 = 1000;
const DAY: u64 = 86400000;
fn week(ms: u64) -> u64 {
    (ms / DAY + 3) / 7
}
// Gregorian calendar months since March of year zero, in UTC.
fn month(ms: u64) -> u64 {
    let days = ms / DAY + 719468;
    let era = days / 146097;
    let d = days % 146097;
    let y = (d - d / 1460 + d / 36524 - d / 146096) / 365;
    let day = d - (365 * y + y / 4 - y / 100);
    era * 4800 + y * 12 + (5 * day + 2) / 153
}
fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}
fn update(s: &mut Stats, won: bool, ko: u32, doubles: u32, before: i32, delta: i32) {
    if s.games == 0 {
        s.peak = before;
    }
    s.games += 1;
    s.wins += u32::from(won);
    s.kos = s.kos.saturating_add(ko);
    s.doubles = s.doubles.saturating_add(doubles);
    s.streak = if won { s.streak + 1 } else { 0 };
    s.best = s.best.max(s.streak);
    s.elo = before + delta;
    s.gain += delta;
    s.peak = s.peak.max(s.elo);
    if s.recent.len() == 10 {
        s.recent.remove(0);
    }
    s.recent.push(won);
}
#[derive(Clone, Default)]
struct Entry {
    all: Stats,
    month: Stats,
    week: Stats,
}
impl Entry {
    fn stats(&self, p: Period) -> &Stats {
        match p {
            Period::Lifetime => &self.all,
            Period::Month => &self.month,
            Period::Week => &self.week,
        }
    }
}
type Table = BTreeMap<String, Entry>;
type Boards = BTreeMap<(u8, String), Table>;
#[derive(Default)]
struct League {
    seen: HashSet<String>,
    names: BTreeMap<String, (String, String)>,
    boards: Boards,
    previous: Boards,
    at: u64,
    recent: VecDeque<(String, String, [Delta; 2])>,
}
fn qualified(entry: &Entry, f: &Filter) -> bool {
    let s = entry.stats(f.period);
    s.games > 0
        && match f.metric {
            Metric::Elo | Metric::Peak => entry.all.games >= PLACEMENTS,
            Metric::WinRate => s.games >= WIN_RATE_GAMES,
            _ => true,
        }
}
fn order<'a>(all: &'a Boards, f: &Filter) -> Vec<(&'a str, &'a Stats, u32)> {
    let mut list: Vec<_> = all
        .get(&(f.mode, f.fighter.clone()))
        .into_iter()
        .flatten()
        .filter(|(_, e)| qualified(e, f))
        .map(|(id, e)| (id.as_str(), e.stats(f.period), 0))
        .collect();
    list.sort_by_cached_key(|(_, s, _)| std::cmp::Reverse(s.score(f)));
    let mut prev = None;
    let mut rank = 0;
    for (i, (_, s, pos)) in list.iter_mut().enumerate() {
        let score = s.score(f);
        if prev != Some(score) {
            rank = i as u32 + 1;
            prev = Some(score);
        }
        *pos = rank;
    }
    list
}
impl League {
    fn roll(&mut self, ms: u64) {
        if ms <= self.at {
            return;
        }
        let w = week(ms) != week(self.at);
        let m = month(ms) != month(self.at);
        if w {
            self.previous = self.boards.clone();
        }
        if w || m {
            for e in self.boards.values_mut().flat_map(|t| t.values_mut()) {
                if w {
                    e.week = Stats::default();
                }
                if m {
                    e.month = Stats::default();
                }
            }
        }
        self.at = ms;
    }
    fn rank(&self, id: &str, mode: u8, fighter: &str) -> Rank {
        let Some(table) = self.boards.get(&(mode, fighter.to_owned())) else { return Rank::default() };
        let Some(e) = table.get(id) else { return Rank::default() };
        let s = &e.all;
        let rank = if s.games < PLACEMENTS {
            0
        } else {
            1 + table.values().filter(|x| x.all.games >= PLACEMENTS && x.all.elo > s.elo).count() as u32
        };
        Rank { games: s.games, elo: s.elo, rank }
    }
    fn apply(&mut self, g: Game) {
        let r = g.record;
        if !self.seen.insert(r.id.clone()) {
            return;
        }
        self.roll(r.ended_at);
        let mode = r.mode.0;
        let mut results = vec![[Delta::default(); 2]; r.players.len()];
        for (i, p) in r.players.iter().enumerate() {
            self.names.insert(p.id.clone(), (p.name.clone(), g.icons[i].clone()));
        }
        for k in [0, 1] {
            // Rate both full teams from the same pre-game snapshot. For the fighter
            // ladder each player's contribution is the rating for their own pick.
            let fighter = |i: usize| if k == 0 { "" } else { r.players[i].character.as_str() };
            let old: Vec<_> = r.players.iter().enumerate().map(|(i, p)| self.rank(&p.id, mode, fighter(i))).collect();
            let elo = |i: usize| if old[i].games == 0 { INITIAL } else { old[i].elo };
            let diff: f64 = r
                .players
                .iter()
                .enumerate()
                .map(|(i, p)| f64::from(elo(i)) * if p.winner { 1. } else { -1. })
                .sum::<f64>()
                / (r.players.len() / 2) as f64;
            let points = (32. / (1. + 10f64.powf(diff / 400.))).round() as i32;
            for (i, p) in r.players.iter().enumerate() {
                let e = self.boards.entry((mode, fighter(i).to_owned())).or_default().entry(p.id.clone()).or_default();
                let delta = if p.winner { points } else { -points };
                for s in [&mut e.all, &mut e.month, &mut e.week] {
                    update(s, p.winner, p.ringouts, g.doubles[i], elo(i), delta);
                }
            }
            for (i, p) in r.players.iter().enumerate() {
                let new = self.rank(&p.id, mode, fighter(i));
                results[i][k] = Delta {
                    elo: new.elo,
                    change: new.elo - elo(i),
                    rank: new.rank,
                    moved: (old[i].rank > 0).then_some(old[i].rank as i32 - new.rank as i32),
                };
            }
        }
        for (p, d) in r.players.into_iter().zip(results) {
            self.recent.push_back((r.id.clone(), p.id, d));
        }
        while self.recent.len() > 4096 {
            self.recent.pop_front();
        }
    }
    fn page(&self, me: &str, f: &Filter, page: Option<u32>) -> Page {
        let list = order(&self.boards, f);
        let old = if f.period == Period::Lifetime { order(&self.previous, f) } else { Vec::new() };
        let row = |(id, s, rank): &(&str, &Stats, u32)| {
            let (name, icon) = self.names[*id].clone();
            let fighter = if f.fighter.is_empty() {
                self.boards
                    .iter()
                    .filter(|((mode, key), _)| *mode == f.mode && !key.is_empty())
                    .filter_map(|((_, key), table)| table.get(*id).map(|p| (key, &p.all)))
                    .max_by_key(|(_, s)| (s.games >= PLACEMENTS, s.elo, s.games))
                    .map(|(key, _)| key.clone())
                    .unwrap_or_default()
            } else {
                f.fighter.clone()
            };
            Row {
                name,
                icon,
                rank: *rank,
                stats: (*s).clone(),
                fighter,
                change: old.iter().find(|x| x.0 == *id).map(|x| x.2 as i32 - *rank as i32),
            }
        };
        let i = list.iter().position(|v| v.0 == me);
        let n = page.map_or_else(|| i.unwrap_or(0) / PAGE, |p| p as usize).min(list.len().saturating_sub(1) / PAGE);
        let progress = self.boards.get(&(f.mode, f.fighter.clone())).and_then(|t| t.get(me)).map_or(0, |p| {
            if matches!(f.metric, Metric::Elo | Metric::Peak) && p.stats(f.period).games > 0 {
                p.all.games
            } else {
                p.stats(f.period).games
            }
        });
        Page {
            mine_index: i.map(|i| i as u32),
            page: n as u32,
            total: list.len() as u32,
            rows: list.iter().skip(n * PAGE).take(PAGE).map(row).collect(),
            mine: i.map(|i| row(&list[i])),
            progress,
        }
    }
    fn read(&self, me: &str, q: Query) -> Reply {
        match q {
            Query::Page { filter, page } => Reply::Page(Box::new(self.page(me, &filter, page))),
            Query::Cards { mut ids, fighter } => {
                if ids.is_empty() {
                    ids.push(me.to_owned());
                }
                Reply::Cards(
                    ids.into_iter()
                        .map(|id| Card { modes: [self.rank(&id, 0, &fighter), self.rank(&id, 1, &fighter)], id })
                        .collect(),
                )
            }
            Query::Result { game } => {
                Reply::Result(self.recent.iter().rev().find(|(g, id, _)| *g == game && id == me).map(|r| r.2))
            }
        }
    }
}

struct Store {
    file: File,
    league: League,
}
impl Store {
    fn open(path: PathBuf) -> io::Result<Self> {
        let mut file = OpenOptions::new().create(true).truncate(false).read(true).write(true).open(path)?;
        file.try_lock().map_err(io::Error::other)?;
        let mut league = League::default();
        let mut reader = BufReader::new(&file);
        let mut line = Vec::new();
        let mut valid_end = 0;
        loop {
            line.clear();
            if reader.read_until(b'\n', &mut line)? == 0 {
                break;
            }
            if !line.ends_with(b"\n") {
                // A power cut during append cannot commit half a game.
                file.set_len(valid_end)?;
                break;
            }
            let g: Game = serde_json::from_slice(&line)?;
            if !g.valid() {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid standings record"));
            }
            league.apply(g);
            valid_end += line.len() as u64;
        }
        file.seek(io::SeekFrom::End(0))?;
        Ok(Self { file, league })
    }
    fn save(&mut self, g: Game) -> io::Result<()> {
        if !g.valid() || self.league.seen.contains(&g.record.id) {
            return Ok(());
        }
        let mut bytes = serde_json::to_vec(&g)?;
        bytes.push(b'\n');
        self.file.write_all(&bytes)?;
        self.file.sync_data()?;
        self.league.apply(g);
        Ok(())
    }
}
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
enum Job {
    Game(Game),
    Read(Session, i64, Query),
}
pub(crate) struct Worker {
    pending: Arc<AtomicUsize>,
    tx: Option<SyncSender<Job>>,
    rx: Receiver<(Session, ServerMessage)>,
    thread: Option<thread::JoinHandle<()>>,
}
impl Worker {
    pub fn start(path: PathBuf) -> io::Result<Self> {
        let pending = Arc::new(AtomicUsize::new(0));
        let reads = pending.clone();
        let (tx, work) = mpsc::sync_channel(512);
        let (out, rx) = mpsc::sync_channel(256);
        let thread = thread::Builder::new().name("standings".into()).spawn(move || {
            let run = || -> io::Result<()> {
                let mut store = Store::open(path)?;
                for job in work {
                    match job {
                        Job::Game(game) => store.save(game)?,
                        Job::Read(session, id, q) => {
                            reads.fetch_sub(1, Ordering::Relaxed);
                            store.league.roll(now());
                            let answer = store.league.read(&session.id, q);
                            let msg = ServerMessage::Res {
                                id,
                                ok: true,
                                value: Some(serde_json::to_value(answer)?),
                                error: None,
                            };
                            let _ = out.try_send((session, msg));
                        }
                    }
                }
                Ok(())
            };
            if let Err(e) = run() {
                eprintln!("standings offline: {e}");
            }
        })?;
        Ok(Self { pending, tx: Some(tx), rx, thread: Some(thread) })
    }
    pub fn game(&self, g: Game) -> bool {
        self.tx.as_ref().is_some_and(|t| t.try_send(Job::Game(g)).is_ok())
    }
    pub fn read(&self, s: Session, id: i64, q: Query) -> bool {
        // Reserve half of the FIFO for results even when reads are saturated.
        if self.pending.fetch_add(1, Ordering::Relaxed) < 256
            && self.tx.as_ref().is_some_and(|t| t.try_send(Job::Read(s, id, q)).is_ok())
        {
            return true;
        }
        self.pending.fetch_sub(1, Ordering::Relaxed);
        false
    }
    pub fn answer(&self) -> Option<(Session, ServerMessage)> {
        self.rx.try_recv().ok()
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        drop(self.tx.take());
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mvs_protocol::profile::{HistoryMode, MatchRecordPlayer};
    fn game(n: u32, teams: bool) -> Game {
        let count = if teams { 4 } else { 2 };
        let players = (0..count)
            .map(|i| {
                let team = i % 2;
                MatchRecordPlayer {
                    id: format!("p{i}"),
                    slot: i,
                    team,
                    winner: team == 0,
                    character: CHARACTERS[i as usize].into(),
                    ringouts: 2,
                    ..Default::default()
                }
            })
            .collect();
        Game {
            record: MatchRecord {
                id: n.to_string(),
                ended_at: DAY * 31 + u64::from(n),
                mode: HistoryMode(u8::from(teams)),
                checked: true,
                winning_team: 0,
                players,
                ..Default::default()
            },
            doubles: vec![1; count as usize],
            icons: vec![String::new(); count as usize],
        }
    }
    #[test]
    fn rematches_placements_and_fighter_switches() {
        let mut l = League::default();
        let f = Filter::default();
        l.apply(game(1, false));
        l.apply(game(1, false));
        assert_eq!(l.rank("p0", 0, ""), Rank { rank: 0, games: 1, elo: 1016 });
        assert_eq!(l.page("p0", &f, None).total, 0);
        for i in 2..=5 {
            l.apply(game(i, false));
        }
        let page = l.page("p0", &f, None);
        assert_eq!(page.total, 2);
        let winner = page.mine.unwrap();
        assert_eq!(winner.rank, 1);
        assert_eq!(winner.stats.wins, 5);
        assert_eq!(winner.stats.kos, 10);
        assert_eq!(winner.stats.doubles, 5);
        assert_eq!(winner.stats.streak, 5);
        assert_eq!(winner.stats.elo + page.rows[1].stats.elo, 2000);
        let mut next = game(6, false);
        next.record.players[0].character = CHARACTERS[2].into();
        l.apply(next);
        assert_eq!(l.rank("p0", 0, CHARACTERS[0]).games, 5);
        assert_eq!(l.rank("p0", 0, CHARACTERS[2]).rank, 0);
        assert_eq!(l.rank("p0", 0, "").games, 6);
        assert_eq!(l.rank("p0", 1, "").games, 0);
        let q = Query::Result { game: "6".into() };
        assert_eq!(l.read("p3", q.clone()), Reply::Result(None));
        let Reply::Result(Some(delta)) = l.read("p0", q) else { panic!() };
        assert_eq!(delta[0].rank, 1);
        assert_eq!(delta[1].rank, 0);
        assert!(delta[1].change > delta[0].change);
    }
    #[test]
    fn teams_ties_and_windows() {
        let mut l = League::default();
        let mut f = Filter { mode: 1, metric: Metric::WinRate, ..Default::default() };
        for i in 0..9 {
            l.apply(game(i, true));
        }
        assert_eq!(l.page("p2", &f, None).total, 0);
        for i in 9..11 {
            l.apply(game(i, true));
        }
        let p = l.page("p2", &f, None);
        assert_eq!(p.rows.iter().map(|r| r.rank).collect::<Vec<_>>(), [1, 1, 3, 3]);
        assert_eq!(p.mine.unwrap().stats.recent, vec![true; 10]);
        assert_eq!(l.rank("p1", 1, "").rank, 3);
        assert_eq!(l.rank("p1", 1, CHARACTERS[1]).rank, 1);
        assert_eq!(l.rank("p1", 0, "").games, 0);
        assert_ne!(week(3 * DAY), week(4 * DAY));
        assert_ne!(month(30 * DAY), month(31 * DAY));
        l.roll(40 * DAY);
        f.period = Period::Week;
        assert_eq!(l.page("p2", &f, None).total, 0);
        f.period = Period::Month;
        assert_eq!(l.page("p2", &f, None).total, 4);
        l.roll(60 * DAY);
        assert_eq!(l.page("p2", &f, None).total, 0);
        assert_eq!(l.rank("p2", 1, "").games, 11);
    }
    #[test]
    fn replay_discards_torn_tail_and_rejects_ineligible_games() {
        let path = std::env::temp_dir().join(format!("standings-{}-{}.jsonl", std::process::id(), now()));
        let mut s = Store::open(path.clone()).unwrap();
        let mut custom = game(0, false);
        custom.record.players[0].character = "mod.test.other".into();
        s.save(custom).unwrap();
        let mut bot = game(1, true);
        bot.record.players[2].bot = true;
        s.save(bot).unwrap();
        assert!(s.league.seen.is_empty());
        s.save(game(2, false)).unwrap();
        s.file.write_all(&[b'{', 0xe2]).unwrap();
        drop(s);
        let mut s = Store::open(path.clone()).unwrap();
        s.save(game(2, false)).unwrap();
        s.save(game(3, false)).unwrap();
        drop(s);
        let s = Store::open(path.clone()).unwrap();
        assert_eq!(s.league.rank("p0", 0, "").games, 2);
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
}
