//! A lobby or matchmaking ticket pins the sender's full set of enabled fighters at admission.
//! Only ids and gameplay digests determine compatibility. Names, links and versions are for display.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::names::name_showable;

/// The most fighters a game tells of, and the most the core keeps of a member.
pub const MAX_FIGHTERS: usize = 64;
/// The longest page link told (bytes); a longer one is told as none.
pub const MAX_PAGE: usize = 200;
/// The longest lobby entry or queue join (UTF-8 bytes): [`MAX_FIGHTERS`] of the longest rows come to about 44 KB.
pub const FIGHTERS_BYTES: usize = 48 * 1024;
const MAX_NAME: usize = 24;

/// A custom fighter as a game tells of it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FighterRow {
    pub id: String,
    pub name: String,
    pub version: u32,
    /// The creator's page, an https link ('' none).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub page: String,
    /// The SHA-256 of what decides how it plays, in lower-case hex: two games whose digests differ do not play it
    /// together.
    pub play: String,
}

/// Whether `id` is a custom fighter's key: `mod.<creator>.<fighter>`.
pub fn is_fighter_key(id: &str) -> bool {
    id.len() <= 64
        && id.strip_prefix("mod.").is_some_and(|s| {
            s.split('.').count() >= 2
                && s.split('.').all(|part| {
                    part.starts_with(|c: char| c.is_ascii_lowercase())
                        && part.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
                })
        })
}

impl FighterRow {
    /// Whether the row may be kept and passed on.
    pub fn valid(&self) -> bool {
        is_fighter_key(&self.id)
            && self.version > 0
            && !self.name.is_empty()
            && self.name.trim() == self.name
            && self.name.chars().count() <= MAX_NAME
            && name_showable(&self.name)
            && self.page.len() <= MAX_PAGE
            && (self.page.is_empty() || self.page.starts_with("https://"))
            && !self.page.chars().any(|c| c.is_control() || c.is_whitespace())
            && self.play.len() == 64
            && self.play.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    }
}

/// A fighter of the lobby's list, and the members (account ids) who cannot play it as told.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LobbyFighter {
    pub fighter: FighterRow,
    /// Those who do not have it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lacks: Vec<String>,
    /// Those whose files play differently (another version, or changed files).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub differs: Vec<String>,
}

impl LobbyFighter {
    /// Whether every member has the same one: it can be picked.
    pub fn ready(&self) -> bool {
        self.lacks.is_empty() && self.differs.is_empty()
    }
}

/// The host reads individual fields. Only absence and an empty array mean vanilla.
/// Reject a malformed list as a whole so it cannot shrink to an apparently compatible set.
pub fn admission(value: Option<&Value>) -> Option<Vec<FighterRow>> {
    let Some(value) = value else { return Some(Vec::new()) };
    let list = value.as_array()?;
    if list.len() > MAX_FIGHTERS || !list.iter().all(Value::is_object) {
        return None;
    }
    let mut rows = Vec::<FighterRow>::deserialize(value).ok()?;
    if !rows.iter().all(FighterRow::valid) {
        return None;
    }
    rows.sort_unstable_by(|a, b| a.id.cmp(&b.id));
    (!rows.windows(2).any(|p| p[0].id == p[1].id)).then_some(rows)
}

/// Typed joins and pre-match reads enforce the same rule as the host.
pub(crate) fn read_rows<'de, D: serde::Deserializer<'de>>(de: D) -> Result<Vec<FighterRow>, D::Error> {
    let value = Value::deserialize(de)?;
    admission(Some(&value)).ok_or_else(|| serde::de::Error::custom("invalid or duplicate fighter"))
}

/// Compare validated lists, including a local library still in menu order.
pub fn same_gameplay(a: &[FighterRow], b: &[FighterRow]) -> bool {
    if a.len() != b.len() || a.len() > MAX_FIGHTERS {
        return false;
    }
    let same = |(x, y): (&FighterRow, &FighterRow)| x.id == y.id && x.play == y.play;
    let sorted = |rows: &[FighterRow]| rows.windows(2).all(|p| p[0].id < p[1].id);
    if sorted(a) && sorted(b) {
        return a.iter().zip(b).all(same);
    }
    fn ordered(rows: &[FighterRow]) -> Vec<&FighterRow> {
        let mut refs: Vec<_> = rows.iter().collect();
        refs.sort_unstable_by(|a, b| a.id.cmp(&b.id));
        refs
    }
    let a = ordered(a);
    !a.windows(2).any(|p| p[0].id == p[1].id) && a.into_iter().zip(ordered(b)).all(same)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::messages::{ClientMessage, ServerMessage};
    use crate::p2p_frame::MAX_JOINED;

    fn row(id: &str, play: char) -> FighterRow {
        FighterRow {
            id: id.into(),
            name: "A".into(),
            version: 1,
            page: String::new(),
            play: play.to_string().repeat(64),
        }
    }

    /// The longest rows a member may send fit its message, and the list and pre-match made of them a P2P message.
    #[test]
    fn full_lists_fit_their_messages() {
        let long = |n: usize, play: char| FighterRow {
            id: format!("mod.{}.f{n:02}", "x".repeat(56)),
            name: "\u{1F600}".repeat(MAX_NAME),
            version: u32::MAX,
            page: format!("https://{}", "\"".repeat(MAX_PAGE - 8)),
            play: play.to_string().repeat(64),
        };
        let rows: Vec<FighterRow> = (0..MAX_FIGHTERS).map(|n| long(n, 'a')).collect();
        assert!(rows.iter().all(|r| r.valid() && r.id.len() == 64));
        let compat = "a".repeat(64);
        let join = ClientMessage::LobbyJoin { lobby: "a".repeat(64), compat: compat.clone(), fighters: rows.clone() };
        let queue = ClientMessage::QueueJoin {
            modes: vec![crate::online::QueueMode::TwoVTwo],
            character: rows[0].id.clone(),
            skin: "x".repeat(64),
            compat,
            fighters: rows.clone(),
            loadout: Some(Default::default()),
            draw: Some(u32::MAX),
            party: Some(crate::online::QueueParty { members: vec!["a".repeat(64), "b".repeat(64)] }),
            rtt: Some(u32::MAX),
        };
        for (msg, prefix) in [(join, r#"{"t":"lobby.join""#), (queue, r#"{"t":"queue.join""#)] {
            let text = msg.text();
            assert!(text.starts_with(prefix) && text.len() <= FIGHTERS_BYTES, "{}", text.len());
            assert_eq!(serde_json::from_str::<ClientMessage>(&text).unwrap(), msg);
        }
        assert_eq!(admission(Some(&serde_json::to_value(&rows).unwrap())).unwrap(), rows);
        let fighters = rows.iter().cloned().map(|fighter| LobbyFighter { fighter, ..Default::default() }).collect();
        let down = ServerMessage::LobbyFighterList { fighters }.text();
        assert!(down.len() < MAX_JOINED, "{}", down.len());
        let begin = ServerMessage::PmBegin(crate::online::PmBegin {
            id: "p".into(),
            kind: crate::online::PmKind::Queue,
            mode: Some(crate::online::QueueMode::TwoVTwo),
            team_style: 1,
            map: String::new(),
            players: vec![crate::online::QueuePlayer::default(); 4],
            me: 0,
            rematch: Some(crate::online::PmRematch { game: 2, wins: vec![1, 0] }),
            watcher: None,
            fighters: rows,
        });
        let text = begin.text();
        assert!(text.len() < MAX_JOINED, "{}", text.len());
        assert_eq!(serde_json::from_str::<ServerMessage>(&text).unwrap(), begin);
    }

    #[test]
    fn admission_never_drops_rows() {
        use serde_json::json;
        let one = row("mod.x.one", 'a');
        let two = FighterRow { version: 2, ..row("mod.x.one", 'b') };
        assert_eq!(admission(None), Some(Vec::new()));
        assert_eq!(admission(Some(&json!([]))), Some(Vec::new()));
        let too_many: Vec<_> = (0..=MAX_FIGHTERS).map(|i| row(&format!("mod.x.f{i}"), 'a')).collect();
        for bad in [
            Value::Null,
            json!({}),
            json!([["mod.x.one", "A", 1, "", "a".repeat(64)]]),
            json!([one, two]),
            json!([one, one]),
            json!([one, row("Shaggy", 'a')]),
            json!([one, {"id": "mod.x.two"}]),
            json!(too_many),
        ] {
            assert!(admission(Some(&bad)).is_none());
            let up = json!({"t":"lobby.enter","compat":"a","fighters":bad});
            assert!(serde_json::from_value::<ClientMessage>(up).is_err());
            let down = json!({
                "t":"pm.begin", "id":"p", "kind":"lobby", "teamStyle":1, "map":"", "players":[], "me":0,
                "fighters":bad,
            });
            assert!(serde_json::from_value::<ServerMessage>(down).is_err());
        }
        assert!(!FighterRow { name: "A\u{202e}B".into(), ..row("mod.x.one", 'a') }.valid());
    }

    #[test]
    fn exact_gameplay_ignores_order_and_display_metadata() {
        let one = row("mod.x.one", 'a');
        let two = row("mod.x.two", 'b');
        let skin = FighterRow { version: 3, name: "Fox".into(), page: "https://x.y".into(), ..one.clone() };
        let a = [one.clone(), two.clone()];
        let b = [two.clone(), skin];
        assert!(same_gameplay(&a, &b));
        assert_eq!(admission(Some(&serde_json::json!(b))).unwrap(), [b[1].clone(), b[0].clone()]);
        assert!(!same_gameplay(&a, &b[..1]));
        assert!(!same_gameplay(&a, &[one.clone(), row("mod.x.two", 'c')]));
        assert!(!same_gameplay(&a, &[one.clone(), row("mod.x.other", 'b')]));
        assert!(!same_gameplay(&[one.clone(), one.clone()], &[one.clone(), one]));
    }

    #[test]
    fn a_row_with_an_unsafe_page_or_key_is_refused() {
        assert!(row("mod.x.one", 'a').valid());
        assert!(!row("Shaggy", 'a').valid() && !row("mod.x", 'a').valid() && !row("mod.x.one", 'A').valid());
        for page in ["http://a.b", "file:///c", "https://a b", "javascript:x"] {
            assert!(!FighterRow { page: page.into(), ..row("mod.x.one", 'a') }.valid(), "{page}");
        }
    }
}
