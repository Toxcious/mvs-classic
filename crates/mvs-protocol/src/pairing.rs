//! Who meets whom in the queue: players who can play a match on one same way (a match server all of them have on, or
//! Epic, which every one of them is on), the lowest expected ping first. What is allowed rises with the wait, and from
//! [`PAIR_ANY_AFTER_MS`] on anyone who shares a way will do.
//!
//! What a match will cost is known for a server: each player's round trip to it is measured. Epic's way is measured
//! only once the match is found (`path.rs`), so before that it is guessed from the round trips both players have to the
//! same servers ([`guess`]).
//!
//! Unverified: the port's own rule and numbers (the build's queue is the backend's), tried on made-up players in
//! twenty cities (`mvs-host/tests/pairing_cities.rs`), not on real ones.

/// The largest one-way time (ms) between two players that is taken at once.
pub const PAIR_MS: f64 = 25.0;
/// What is allowed grows by this (ms) for each second the group's first ticket has waited.
pub const PAIR_WIDEN_MS_PER_S: f64 = 1.5;
/// From this wait of the first ticket on (ms), any time will do.
pub const PAIR_ANY_AFTER_MS: f64 = 20000.0;
/// A ticket whose players share no way of playing is out after this wait (ms): their servers' round trips and their
/// sign-in to Epic have come in by then.
pub const NO_WAY_AFTER_MS: f64 = 15000.0;
/// Where between the shortest and the longest round trip two players can have the guess for Epic lies.
const GUESS_AT: f64 = 0.25;

/// The largest one-way time (ms) a group may have once its first ticket has waited `waited_ms` (infinite: any).
pub fn pair_limit(waited_ms: f64) -> f64 {
    if waited_ms >= PAIR_ANY_AFTER_MS {
        return f64::INFINITY;
    }
    PAIR_MS + PAIR_WIDEN_MS_PER_S * waited_ms.max(0.0) / 1000.0
}

/// A server as one player knows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seen {
    /// The server, by a number of the caller's.
    pub server: usize,
    /// The round trip to it (ms), None when it is not known.
    pub ms: Option<f64>,
    /// The player's matches can go on it.
    pub on: bool,
}

/// The ways one player's match can be played.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reach {
    pub epic: bool,
    /// Each server once.
    pub servers: Vec<Seen>,
}

impl Reach {
    fn seen(&self, server: usize) -> Option<&Seen> {
        self.servers.iter().find(|s| s.server == server)
    }
}

/// What a match of some players would be.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Meet {
    /// They share no way.
    No,
    /// Its worst pair's one-way time (ms) on the best way.
    Ms(f64),
    /// They share a way whose time is not known.
    Unknown,
}

impl Meet {
    /// Whether a group may be a match under `limit` ([`pair_limit`]). A time not known holds nobody back.
    pub fn fits(self, limit: f64) -> bool {
        match self {
            Meet::No => false,
            Meet::Ms(ms) => ms <= limit,
            Meet::Unknown => true,
        }
    }

    /// Whether this one is better than `than`: a known time before one not known.
    pub fn better(self, than: Meet) -> bool {
        match (self, than) {
            (Meet::Ms(a), Meet::Ms(b)) => a < b,
            (Meet::Ms(_), _) | (Meet::Unknown, Meet::No) => true,
            _ => false,
        }
    }
}

/// The round trip (ms) two players are taken to have over Epic. Over a server both have measured, it is at least the
/// difference of their round trips and at most the sum; players in one city have the same round trips everywhere, so
/// alike ones are taken to be near each other. The more servers both know, the closer the bounds. None: no server
/// both have measured.
pub fn guess(a: &Reach, b: &Reach) -> Option<f64> {
    let mut bounds: Option<(f64, f64)> = None;
    for x in &a.servers {
        let (Some(p), Some(q)) = (x.ms, b.seen(x.server).and_then(|y| y.ms)) else { continue };
        let (low, high) = bounds.unwrap_or((0.0, f64::INFINITY));
        bounds = Some((low.max((p - q).abs()), high.min(p + q)));
    }
    bounds.map(|(low, high)| low + (high - low).max(0.0) * GUESS_AT)
}

/// The worst pair's one-way time (ms) on a server all of them have on: half its two longest round trips.
fn on_server(players: &[&Reach], server: usize) -> Meet {
    let (mut first, mut second, mut known) = (0.0_f64, 0.0_f64, true);
    for p in players {
        match p.seen(server) {
            Some(Seen { on: true, ms: Some(ms), .. }) => {
                if *ms > first {
                    (first, second) = (*ms, first);
                } else {
                    second = second.max(*ms);
                }
            }
            Some(Seen { on: true, ms: None, .. }) => known = false,
            _ => return Meet::No,
        }
    }
    if known { Meet::Ms((first + second) / 2.0) } else { Meet::Unknown }
}

/// The worst pair's one-way time (ms) through the best player's app over Epic, as guessed.
fn on_epic(players: &[&Reach]) -> Meet {
    if !players.iter().all(|p| p.epic) {
        return Meet::No;
    }
    let mut best = Meet::Unknown;
    for (r, referee) in players.iter().enumerate() {
        let (mut first, mut second, mut known) = (0.0_f64, 0.0_f64, true);
        for (_, p) in players.iter().enumerate().filter(|(i, _)| *i != r) {
            match guess(p, referee) {
                Some(ms) if ms > first => (first, second) = (ms, first),
                Some(ms) => second = second.max(ms),
                None => known = false,
            }
        }
        let through = Meet::Ms((first + second) / 2.0);
        if known && through.better(best) {
            best = through;
        }
    }
    best
}

/// What a match of these players would be on the best way they share.
pub fn meet(players: &[&Reach]) -> Meet {
    let Some(one) = players.first() else { return Meet::No };
    let servers = one.servers.iter().map(|s| on_server(players, s.server));
    servers.fold(on_epic(players), |best, m| if m.better(best) { m } else { best })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reach(epic: bool, servers: &[(usize, f64)]) -> Reach {
        let seen = |&(server, ms)| Seen { server, ms: Some(ms), on: true };
        Reach { epic, servers: servers.iter().map(seen).collect() }
    }

    #[test]
    fn the_limit_rises_with_the_wait() {
        assert_eq!((pair_limit(-5.0), pair_limit(0.0), pair_limit(10_000.0)), (25.0, 25.0, 40.0));
        assert!(pair_limit(PAIR_ANY_AFTER_MS - 1.0).is_finite());
        assert_eq!(pair_limit(PAIR_ANY_AFTER_MS), f64::INFINITY);
    }

    #[test]
    fn a_match_goes_on_the_best_server_all_have_on() {
        let (a, b) = (reach(false, &[(0, 100.0), (1, 20.0)]), reach(false, &[(1, 40.0), (0, 10.0)]));
        assert_eq!(meet(&[&a, &b]), Meet::Ms(30.0));
        // (three: the two longest)
        assert_eq!(meet(&[&a, &b, &reach(false, &[(1, 90.0)])]), Meet::Ms(65.0));
        // (one has the near server off)
        let mut c = b.clone();
        c.servers[0].on = false;
        assert_eq!(meet(&[&a, &c]), Meet::Ms(55.0));
        assert_eq!(meet(&[&a, &reach(true, &[(7, 1.0)])]), Meet::No);
        assert_eq!(meet(&[&a, &Reach::default()]), Meet::No);
        assert_eq!(meet(&[]), Meet::No);
    }

    #[test]
    fn epic_is_guessed_from_how_alike_two_are() {
        let far = |x: f64| reach(true, &[(0, 200.0 + x), (1, 120.0 + x)]);
        // (between 5 and 245 ms apart)
        assert_eq!(guess(&far(0.0), &far(5.0)), Some(65.0));
        assert_eq!(meet(&[&far(0.0), &far(5.0)]), Meet::Ms(32.5));
        // (the servers' round trips count though both are off)
        let mut off = far(0.0);
        off.servers.iter_mut().for_each(|s| s.on = false);
        assert_eq!(meet(&[&off, &far(5.0)]), Meet::Ms(32.5));
        // (not on Epic: the nearer server)
        assert_eq!(meet(&[&far(0.0), &reach(false, &[(0, 200.0), (1, 120.0)])]), Meet::Ms(120.0));
        // (nothing both have measured)
        assert_eq!(meet(&[&reach(true, &[(0, 1.0)]), &reach(true, &[(1, 1.0)])]), Meet::Unknown);
    }

    #[test]
    fn a_time_not_known_holds_nobody_back() {
        let a = Reach { epic: false, servers: vec![Seen { server: 0, ms: None, on: true }] };
        let m = meet(&[&a, &reach(false, &[(0, 10.0)])]);
        assert_eq!(m, Meet::Unknown);
        assert!(m.fits(0.0) && m.better(Meet::No) && !m.better(Meet::Ms(900.0)));
        assert!(!Meet::No.fits(f64::INFINITY) && Meet::Ms(900.0).better(m));
    }
}
