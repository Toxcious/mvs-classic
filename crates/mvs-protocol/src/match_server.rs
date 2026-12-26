//! A match on a server other than its host core's (docs/one-server-plan.md): the core of the main server's lobbies and
//! queue keeps the players, and any server the players allow can referee their match.
//!
//! The core makes a secret and names the match by its ticket, the secret's hash ([`ticket_of`]). It tells each of the
//! match's games the server and the ticket (`srv.open`); each game asks the server for the match
//! (`relay_wire::Request::MatchJoin`) with the same words, and tells the core that it is in (`srv.ready`). With all of
//! them in, the core's match.go carries the secret, and the first player's game to hand it to the server
//! (`relay_wire::Request::MatchBegin`) starts the match there: nobody can start it before the core does, and the two
//! servers never speak to each other. A server that cannot be reached, is full or does not answer in [`OPEN_WAIT_MS`]
//! is given up for the next way of the path (`crate::path::choose`).
//!
//! What the server's referee says of a slot (away, back, gone) comes to the core through the players' games, signed by
//! the server ([`SignedNews`]): a game can hold news back but not make them up, and every player's game passes them on.
//!
//! Deviation: the port's own design (the build's matches go through its own servers).

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::messages::RefNewsWire;
use crate::relay_wire::{bad_public_key, key_id, referee_id};

/// The most servers a hello's list is read for.
pub const SERVERS_MAX: usize = 16;
/// The core gives a server this long (ms) to take every game of a match, from its srv.open; then it takes the next way.
pub const OPEN_WAIT_MS: f64 = 9000.0;
/// A server keeps a match that no game started this long (ms): past the longest a core waits for its go (the pick, the
/// perks and the load gate, 400 s together).
pub const UNBEGUN_MS: f64 = 420_000.0;

/// The first bytes of what a server signs for its news: no other signature of its key can pass for one.
const NEWS_CONTEXT: &[u8] = b"mvs match news 1\0";

/// A match server as a game's hello names it: the id of its key (`relay_wire::key_id`) and the game's smallest round
/// trip to it (ms).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerMs {
    pub id: String,
    pub ms: u32,
}

/// A human of a ticket's match: its slot and its player id (its key's, the same on every server).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TicketHuman {
    pub slot: u32,
    pub id: String,
}

/// A match on another server, in the words every one of its games gives that server: any other words under the same
/// ticket are refused.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TicketMatch {
    pub ticket: String,
    /// its slots, bots among them
    pub slots: u32,
    /// by slot
    pub humans: Vec<TicketHuman>,
    /// a spectator can join it under way: its streams are kept whole
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub watchable: bool,
}

impl TicketMatch {
    /// The id its referee has on the server: what match.go names, and where the games send their packets.
    pub fn referee(&self) -> String {
        referee_id(&self.ticket, 1)
    }

    /// Whether the words can be a match's: a ticket, 1 to `most` slots, and at least one human, each with a slot and an
    /// id of its own.
    pub fn valid(&self, most: u32) -> bool {
        let apart = |i: usize, h: &TicketHuman| self.humans[..i].iter().all(|o| o.slot < h.slot && o.id != h.id);
        is_ticket(&self.ticket)
            && (1..=most).contains(&self.slots)
            && !self.humans.is_empty()
            && self
                .humans
                .iter()
                .enumerate()
                .all(|(i, h)| h.slot < self.slots && crate::relay_wire::is_key_id(&h.id) && apart(i, h))
    }
}

/// The lowercase hex of some bytes.
fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

/// Exactly `N` bytes of lowercase hex, else None.
fn unhex<const N: usize>(s: &str) -> Option<[u8; N]> {
    let digit = |c: u8| match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    };
    let b = s.as_bytes();
    if b.len() != 2 * N {
        return None;
    }
    let mut out = [0; N];
    for (o, &[high, low]) in out.iter_mut().zip(b.as_chunks().0) {
        *o = digit(high)? << 4 | digit(low)?;
    }
    Some(out)
}

/// A secret as match.go and `MatchBegin` carry it.
pub fn secret_text(secret: &[u8; 16]) -> String {
    hex(secret)
}

/// The ticket of a secret ([`secret_text`]): `t` and the first 32 hex digits of its SHA-256. None: no secret.
pub fn ticket_of(secret: &str) -> Option<String> {
    let raw: [u8; 16] = unhex(secret)?;
    Some(format!("t{}", hex(&Sha256::digest(raw)[..16])))
}

/// Whether a text is a [`ticket_of`]: `t` and 32 lowercase hex digits.
pub fn is_ticket(s: &str) -> bool {
    s.strip_prefix('t').is_some_and(|h| unhex::<16>(h).is_some())
}

/// What a server's referee says of a slot of a ticket's match, signed with the server's key. `n` counts a match's news
/// from 1: the core takes each once, in their order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedNews {
    pub ticket: String,
    pub n: u32,
    pub slot: u32,
    pub news: RefNewsWire,
    /// the server's raw Ed25519 public key, in hex
    pub key: String,
    /// its signature, in hex
    pub sig: String,
}

/// The bytes signed for one piece of news: the ticket has one length, so no two pieces share them.
fn news_bytes(ticket: &str, n: u32, slot: u32, news: RefNewsWire) -> Vec<u8> {
    let mut b = NEWS_CONTEXT.to_vec();
    b.extend_from_slice(ticket.as_bytes());
    b.extend_from_slice(&n.to_be_bytes());
    b.extend_from_slice(&slot.to_be_bytes());
    b.push(match news {
        RefNewsWire::Away => 0,
        RefNewsWire::Back => 1,
        RefNewsWire::Gone => 2,
    });
    b
}

impl SignedNews {
    /// The news signed by the server whose key this is.
    pub fn sign(server: &SigningKey, ticket: &str, n: u32, slot: u32, news: RefNewsWire) -> SignedNews {
        SignedNews {
            ticket: ticket.to_string(),
            n,
            slot,
            news,
            key: hex(server.verifying_key().as_bytes()),
            sig: hex(&server.sign(&news_bytes(ticket, n, slot, news)).to_bytes()),
        }
    }

    /// Whether the server with this id (`relay_wire::key_id`) signed it.
    pub fn from_server(&self, id: &str) -> bool {
        let Some(key) = unhex::<32>(&self.key).filter(|k| key_id(k) == id && !bad_public_key(k)) else { return false };
        let (Ok(key), Some(sig)) = (VerifyingKey::from_bytes(&key), unhex::<64>(&self.sig)) else { return false };
        is_ticket(&self.ticket)
            && key
                .verify_strict(&news_bytes(&self.ticket, self.n, self.slot, self.news), &Signature::from_bytes(&sig))
                .is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(c: char) -> String {
        format!("r{}", c.to_string().repeat(32))
    }

    #[test]
    fn a_ticket_is_its_secrets_hash() {
        let s = secret_text(&[0xab; 16]);
        let t = ticket_of(&s).unwrap();
        assert!(is_ticket(&t));
        assert_ne!(ticket_of(&secret_text(&[8; 16])).unwrap(), t);
        assert_eq!(ticket_of(&s.to_uppercase()), None);
        assert_eq!(ticket_of("07"), None);
        assert!(!is_ticket(&id('a')));
        assert!(!is_ticket(&format!("{t}0")));
    }

    #[test]
    fn a_matchs_words_are_checked() {
        let ticket = ticket_of(&secret_text(&[7; 16])).unwrap();
        let human = |slot, c| TicketHuman { slot, id: id(c) };
        let m = |slots, humans| TicketMatch { ticket: ticket.clone(), slots, humans, watchable: false };
        assert!(m(4, vec![human(0, 'a'), human(2, 'b')]).valid(8));
        assert!(!m(9, vec![human(0, 'a')]).valid(8));
        assert!(!m(2, vec![human(2, 'a')]).valid(8));
        assert!(!m(2, vec![]).valid(8));
        assert!(!m(4, vec![human(1, 'a'), human(1, 'b')]).valid(8));
        assert!(!m(4, vec![human(0, 'a'), human(1, 'a')]).valid(8));
        assert!(!m(4, vec![TicketHuman { slot: 0, id: "queue".into() }]).valid(8));
        assert_eq!(m(2, vec![human(0, 'a')]).referee(), format!("{ticket}.m1"));
    }

    #[test]
    fn only_the_servers_own_news_pass() {
        let server = SigningKey::from_bytes(&[3; 32]);
        let id = key_id(server.verifying_key().as_bytes());
        let ticket = ticket_of(&secret_text(&[7; 16])).unwrap();
        let news = SignedNews::sign(&server, &ticket, 1, 2, RefNewsWire::Gone);
        assert!(news.from_server(&id));
        assert!(!SignedNews { slot: 1, ..news.clone() }.from_server(&id));
        assert!(!SignedNews { n: 2, ..news.clone() }.from_server(&id));
        assert!(!SignedNews { news: RefNewsWire::Away, ..news.clone() }.from_server(&id));
        assert!(!SignedNews { ticket: ticket_of(&secret_text(&[8; 16])).unwrap(), ..news }.from_server(&id));
        // (another key's, true as its own, is not this server's)
        let other = SignedNews::sign(&SigningKey::from_bytes(&[4; 32]), &ticket, 1, 2, RefNewsWire::Gone);
        assert!(!other.from_server(&id));
    }
}
