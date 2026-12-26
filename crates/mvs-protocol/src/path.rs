//! A match's path (online plan v4 section 5, docs/one-server-plan.md): which server referees a match, or whether one
//! human's app does, over Epic's links. The host core knows each game's round trip to every match server it allows
//! (its hello's `servers`); it asks [`should_measure`] at the pre-match's start, and when that says yes each game pings
//! every other human over Epic ([`crate::match_wire::path_ping`]) and reports its smallest round trips
//! (`path.report`). The core's [`choose`] then puts every way the match can be played in order, the best first; a way
//! that fails before the match starts is followed by the next.
//!
//! A server's cost is the worst pair's one-way time through it: half the sum of the two round trips to it. A pair's
//! round trip over Epic is the larger of its two sides' reports (a game that says less cannot shorten a pair), and a
//! missing report is a link that did not stand. A human is a candidate only when its link to every other human stood
//! (the packets go in a star through its app); its cost is the worst pair's through it, its own round trip 0. The
//! best human is put first only when it is at least [`PATH_GAIN_MS`] under the best server.
//!
//! Deviation: the port's own rule and constants (the build's matches go through its own servers).

use crate::match_wire::{DEADLINE, MAX_LOCAL_DELAY, TICK_MS};

/// A match whose humans all have a round trip at or under this (ms) to one server is not measured: a server referees.
pub const NEAR_MS: f64 = 60.0;
/// A human's app is put first only when its worst pair is at least this much (ms) shorter than the best server's.
pub const PATH_GAIN_MS: f64 = 20.0;
/// The answers a game wants from each other human before it reports, of the pings it sent once that human had answered
/// one: a ping sent while Epic still set the link up waited for it, and its round trip holds that wait.
pub const PATH_PONGS: u32 = 3;
/// The gap between two pings to one peer (ms).
pub const PATH_PING_MS: f64 = 250.0;
/// The core waits this long (ms) from the peers' message for the reports; then it chooses with those it has. Two games
/// need 2.5 to 5 s to get a first answer over Epic's relays (measured, the longer the farther apart they are).
pub const PATH_WAIT_MS: f64 = 10000.0;
/// The wait of a core whose peers' message does not say it (ms).
pub const PATH_WAIT_UNSAID_MS: f64 = 5000.0;
/// A game that lacks answers reports what it has this long (ms) and its round trip to the relay before the core's wait
/// ends, so that the report is there in time.
pub const PATH_REPORT_AHEAD_MS: f64 = 250.0;
/// The one-way time (ms) at which a game's local delay reaches [`MAX_LOCAL_DELAY`] (233 ms): a player past it on every
/// way is told before the match.
pub const FAR_ONE_WAY_MS: f64 = (MAX_LOCAL_DELAY + DEADLINE - 2) as f64 * TICK_MS;

/// Whether a match is measured over Epic: 2 humans or more, every one on Epic (`epic`, by human index), and no server
/// that is near all of them. `servers` holds each server they all allow, with each human's round trip to it (ms); a
/// match whose servers all have a round trip not known is not measured, since nothing says Epic's way is shorter.
pub fn should_measure(servers: &[Vec<Option<f64>>], epic: &[bool]) -> bool {
    let known = |s: &&Vec<Option<f64>>| s.len() == epic.len() && s.iter().all(Option::is_some);
    let near = |s: &Vec<Option<f64>>| s.iter().flatten().all(|ms| *ms <= NEAR_MS);
    let mut all = servers.iter().filter(known).peekable();
    epic.len() >= 2 && epic.iter().all(|e| *e) && (servers.is_empty() || all.peek().is_some()) && !all.any(near)
}

/// What the choice is made from: `servers[s][i]` human i's round trip (ms) to server s, of the servers every human
/// allows, and `links[i][j]` the smallest round trip human i reported to human j (None: the link did not stand, or no
/// report; a row or a column past the list is None too).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PathInput {
    pub humans: usize,
    pub servers: Vec<Vec<Option<f64>>>,
    pub links: Vec<Vec<Option<f64>>>,
}

/// Who referees a match: the server at this index of [`PathInput::servers`], or the app of the human at this index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathChoice {
    Server(usize),
    Player(usize),
}

/// The ways a match can be played and what they were ordered by.
#[derive(Clone, Debug, PartialEq)]
pub struct PathOutcome {
    /// Every way, the best first: the servers, those with a round trip not known last, and the best human when one
    /// is a candidate. Empty with no server and no candidate.
    pub order: Vec<PathChoice>,
    /// Each server's worst pair's one-way time (ms); None with a round trip to it not known or under 2 humans.
    pub servers: Vec<Option<f64>>,
    /// Each human's worst pair's one-way time through its app (ms); None where it is no candidate.
    pub worst: Vec<Option<f64>>,
    /// Each human past [`FAR_ONE_WAY_MS`] one way on every way it has: every server and every candidate's app (a way
    /// not known is not counted; a human with none known is not far).
    pub far: Vec<bool>,
}

/// The round trip reported by `i` for `j`.
fn report(i: &PathInput, a: usize, b: usize) -> Option<f64> {
    i.links.get(a).and_then(|row| row.get(b)).copied().flatten()
}

/// A pair's round trip: the larger of the two reports, None if either is missing.
fn pair_rtt(i: &PathInput, a: usize, b: usize) -> Option<f64> {
    if a == b {
        return Some(0.0);
    }
    match (report(i, a, b), report(i, b, a)) {
        (Some(x), Some(y)) => Some(if y > x { y } else { x }),
        _ => None,
    }
}

/// The largest of a list, None when it is empty.
fn largest(v: impl Iterator<Item = f64>) -> Option<f64> {
    v.reduce(|a, b| if b > a { b } else { a })
}

/// Every pair of human indices (a < b) under `n`.
fn pairs(n: usize) -> impl Iterator<Item = (usize, usize)> {
    (0..n).flat_map(move |a| (a + 1..n).map(move |b| (a, b)))
}

/// Each human's round trip to the referee of one way (ms; a human's app its own 0), None where it is not known.
pub fn rtt_to(i: &PathInput, way: PathChoice) -> Vec<Option<f64>> {
    (0..i.humans)
        .map(|j| match way {
            PathChoice::Server(s) => i.servers.get(s).and_then(|r| r.get(j)).copied().flatten(),
            PathChoice::Player(r) => pair_rtt(i, j, r),
        })
        .collect()
}

/// The worst pair's one-way time through one way (ms): half the sum of its two round trips. None under 2 humans or
/// with a round trip not known.
fn worst_of(i: &PathInput, way: PathChoice) -> Option<f64> {
    let to: Vec<f64> = rtt_to(i, way).into_iter().collect::<Option<_>>()?;
    largest(pairs(i.humans).map(|(a, b)| (to[a] + to[b]) / 2.0))
}

/// Whether a one-way time is under another; one not known is over every known one.
fn under(a: Option<f64>, b: Option<f64>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a < b,
        (a, _) => a.is_some(),
    }
}

/// The ways a match can be played, the best first ([`PathInput`]): see the module's rule. Ties go to the lowest
/// index.
pub fn choose(i: &PathInput) -> PathOutcome {
    let n = i.humans;
    let servers: Vec<Option<f64>> = (0..i.servers.len()).map(|s| worst_of(i, PathChoice::Server(s))).collect();
    let worst: Vec<Option<f64>> = (0..n).map(|r| worst_of(i, PathChoice::Player(r))).collect();
    // (an insertion sort by `under`: a few servers, and a server that ties stays behind the earlier one)
    let mut order: Vec<PathChoice> = Vec::new();
    let mut costs: Vec<Option<f64>> = Vec::new();
    for (s, &w) in servers.iter().enumerate() {
        let at = costs.iter().position(|&c| under(w, c)).unwrap_or(costs.len());
        order.insert(at, PathChoice::Server(s));
        costs.insert(at, w);
    }
    let mut best: Option<(usize, f64)> = None;
    for (r, w) in worst.iter().enumerate() {
        if let Some(w) = *w
            && best.is_none_or(|(_, b)| w < b)
        {
            best = Some((r, w));
        }
    }
    if let Some((r, w)) = best {
        let at = match costs.first() {
            None => 0,
            Some(&Some(s)) if w <= s - PATH_GAIN_MS => 0,
            Some(_) => costs.iter().skip(1).position(|&c| under(Some(w), c)).map_or(costs.len(), |at| at + 1),
        };
        order.insert(at, PathChoice::Player(r));
    }
    let ways: Vec<PathChoice> = (0..i.servers.len())
        .map(PathChoice::Server)
        .chain(worst.iter().enumerate().filter(|(_, w)| w.is_some()).map(|(r, _)| PathChoice::Player(r)))
        .collect();
    let rtts: Vec<Vec<Option<f64>>> = ways.iter().map(|&w| rtt_to(i, w)).collect();
    let far = (0..n)
        .map(|j| {
            let mut known = rtts.iter().filter_map(|r| r[j]).peekable();
            known.peek().is_some() && known.all(|rtt| rtt / 2.0 > FAR_ONE_WAY_MS)
        })
        .collect();
    PathOutcome { order, servers, worst, far }
}

#[cfg(test)]
mod tests {
    use super::*;
    use PathChoice::{Player, Server};

    fn input(servers: &[&[Option<f64>]], links: &[&[Option<f64>]]) -> PathInput {
        let rows = |v: &[&[Option<f64>]]| v.iter().map(|r| r.to_vec()).collect::<Vec<_>>();
        PathInput {
            humans: servers.first().map_or(links.len(), |s| s.len()),
            servers: rows(servers),
            links: rows(links),
        }
    }

    #[test]
    fn the_far_limit_is_the_largest_local_delay() {
        assert!((FAR_ONE_WAY_MS - 233.333).abs() < 0.001);
    }

    #[test]
    fn near_players_are_not_measured() {
        let m = |s: &[&[Option<f64>]], epic: &[bool]| should_measure(&input(s, &[]).servers, epic);
        assert!(!m(&[&[Some(40.0), Some(60.0)]], &[true, true]));
        assert!(m(&[&[Some(40.0), Some(61.0)]], &[true, true]));
        assert!(!m(&[&[Some(200.0), Some(61.0)]], &[true, false]));
        assert!(!m(&[&[Some(200.0), None]], &[true, true]));
        assert!(!m(&[&[Some(200.0)]], &[true]));
        // (a second server near both: nothing to measure; near one of them alone: measured)
        assert!(!m(&[&[Some(200.0), Some(200.0)], &[Some(20.0), Some(30.0)]], &[true, true]));
        assert!(m(&[&[Some(200.0), Some(20.0)], &[Some(20.0), Some(200.0)]], &[true, true]));
        // (no server they share: Epic is all there is)
        assert!(m(&[], &[true, true]));
    }

    #[test]
    fn a_short_epic_way_takes_the_player() {
        // (both 200 ms from the server, 60 ms from each other: the server's worst pair is 200, player 0's 30)
        let i = input(&[&[Some(200.0), Some(200.0)]], &[&[None, Some(50.0)], &[Some(60.0), None]]);
        let o = choose(&i);
        assert_eq!(o.order, [Player(0), Server(0)]);
        assert_eq!(o.servers, [Some(200.0)]);
        assert_eq!(o.worst, [Some(30.0), Some(30.0)]);
        assert_eq!(rtt_to(&i, o.order[0]), [Some(0.0), Some(60.0)]);
        assert_eq!(o.far, [false, false]);
    }

    #[test]
    fn a_failed_link_or_a_small_gain_keeps_the_server() {
        let i = input(&[&[Some(200.0), Some(200.0)]], &[&[None, Some(50.0)], &[None, None]]);
        let o = choose(&i);
        assert_eq!(o.order, [Server(0)]);
        assert_eq!(o.worst, [None, None]);
        assert_eq!(rtt_to(&i, o.order[0]), [Some(200.0), Some(200.0)]);
        // (gain 19 ms: server 100, the pair 162)
        let o = choose(&input(&[&[Some(100.0), Some(100.0)]], &[&[None, Some(162.0)], &[Some(162.0), None]]));
        assert_eq!(o.order, [Server(0), Player(0)]);
        let i = input(&[&[Some(100.0), None]], &[&[None, Some(10.0)], &[Some(10.0), None]]);
        let o = choose(&i);
        assert_eq!(o.order, [Server(0), Player(0)]);
        assert_eq!(o.servers, [None]);
        assert_eq!(rtt_to(&i, o.order[0]), [Some(100.0), None]);
    }

    #[test]
    fn the_nearest_server_for_the_worst_pair_comes_first() {
        // (near the first server, near the second, and between them the third)
        let o = choose(&input(
            &[&[Some(10.0), Some(200.0)], &[Some(150.0), None], &[Some(80.0), Some(80.0)], &[Some(80.0), Some(80.0)]],
            &[],
        ));
        assert_eq!(o.order, [Server(2), Server(3), Server(0), Server(1)]);
        // (Epic 5 ms better than the best server: behind it, before the others)
        let o = choose(&input(
            &[&[Some(200.0), Some(200.0)], &[Some(80.0), Some(80.0)]],
            &[&[None, Some(150.0)], &[Some(150.0), None]],
        ));
        assert_eq!(o.order, [Server(1), Player(0), Server(0)]);
        // (no server they share)
        let o = choose(&input(&[], &[&[None, Some(150.0)], &[Some(150.0), None]]));
        assert_eq!(o.order, [Player(0)]);
        assert_eq!(choose(&input(&[], &[&[None], &[None]])).order, []);
    }

    #[test]
    fn three_humans_take_the_middle_one() {
        // (0 and 2 are far apart, 1 between them; the server far from all)
        let l: [&[Option<f64>]; 3] =
            [&[None, Some(40.0), Some(300.0)], &[Some(40.0), None, Some(40.0)], &[Some(300.0), Some(40.0), None]];
        let i = input(&[&[Some(250.0), Some(250.0), Some(250.0)]], &l);
        let o = choose(&i);
        assert_eq!(o.order, [Player(1), Server(0)]);
        assert_eq!(o.worst, [Some(170.0), Some(40.0), Some(170.0)]);
        assert_eq!(rtt_to(&i, o.order[0]), [Some(40.0), Some(0.0), Some(40.0)]);
    }

    #[test]
    fn a_player_far_on_every_way_is_told() {
        let o = choose(&input(&[&[Some(600.0), Some(40.0)]], &[]));
        assert_eq!(o.order, [Server(0)]);
        assert_eq!(o.far, [true, false]);
        // (a server near it: not far)
        assert_eq!(choose(&input(&[&[Some(600.0), Some(40.0)], &[Some(90.0), None]], &[])).far, [false, false]);
    }
}
