//! A lobby or matchmaking ticket pins the sender's full set of enabled fighters at admission.
//! Only ids and gameplay digests determine compatibility. Names, links and versions are for display.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::names::name_showable;

/// The most fighters a game tells of, and the most the core keeps of a member.
pub const MAX_FIGHTERS: usize = 64;
/// The longest page link told (bytes); a longer one is told as none.
pub const MAX_PAGE: usize = 200;
/// The fighter portion of a lobby entry, including optional creator links. The lobby sends no links.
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

mod mods;
pub(crate) use mods::read_mods;
pub use mods::{
    LOBBY_BYTES, LobbyMod, LobbyMods, MAX_DISABLED_MODS, MAX_MOD_ROWS, ModKey, ModKind, ModRow, lobby_mod_rows,
    mod_disabled, mods_admission,
};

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
        use crate::agreement::{MAX_STAGES, StageRef};
        use crate::loadout::{BADGE_SLOTS, NetLoadout, TAUNT_SLOTS, read_loadout};
        use crate::online::{BadgeRef, CosmeticRef, QueueBackup, QueueFoundMsg, QueueMode, QueuePlayer};
        use crate::queue_rules::{QUEUE_MODES, QueueStage};
        use crate::setup::InputPrefsWire;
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
        let join = ClientMessage::LobbyJoin {
            lobby: "a".repeat(64),
            compat: compat.clone(),
            fighters: rows.clone(),
            mods: LobbyMods::default(),
        };
        let stages: Vec<_> = (0..MAX_STAGES)
            .map(|n| QueueStage {
                map: format!("map_stage_{}{n:02}", "x".repeat(62)),
                revision: "f".repeat(64),
                modes: QUEUE_MODES.to_vec(),
            })
            .collect();
        let mut advertised = rows.clone();
        for r in &mut advertised {
            r.page.clear();
        }
        let cosmetic = CosmeticRef { slug: "s".repeat(64), asset: "a".repeat(96) };
        let badge = BadgeRef { slug: cosmetic.slug.clone(), asset: cosmetic.asset.clone(), count: 0x7fff_ffff };
        let loadout = NetLoadout {
            taunts: vec![cosmetic.asset.clone(); TAUNT_SLOTS],
            ring_out: cosmetic.asset.clone(),
            banner: cosmetic.clone(),
            badges: vec![badge; BADGE_SLOTS],
            icon: cosmetic,
            input: Some(InputPrefsWire {
                fastfall: Some(1),
                double_crouch_jump_down: Some(false),
                ignore_right_stick_diagonals: Some(true),
                swapped_ground: Some(true),
                swapped_air: Some(true),
                input_buffer_cap: Some(30),
                input_buffer_hold: Some(true),
                attack_picks_up_items: Some(false),
            }),
        };
        assert_eq!(read_loadout(&serde_json::to_value(&loadout).unwrap()).as_ref(), Some(&loadout));
        let queue = ClientMessage::QueueJoin {
            modes: QUEUE_MODES.to_vec(),
            character: rows[0].id.clone(),
            skin: "x".repeat(80),
            compat,
            fighters: advertised.clone(),
            stages: stages.clone(),
            stock: [u16::MAX; 4],
            loadout: Some(loadout.clone()),
            backup: Some(Box::new(QueueBackup {
                character: "wonderwoman".into(),
                skin: "x".repeat(96),
                loadout: Some(loadout),
            })),
            draw: Some(u32::MAX),
            party: Some(crate::online::QueueParty { members: vec!["a".repeat(64), "b".repeat(64)] }),
            rtt: Some(u32::MAX),
        };
        for (msg, prefix, limit) in
            [(join, r#"{"t":"lobby.join""#, FIGHTERS_BYTES), (queue, r#"{"t":"queue.join""#, MAX_JOINED)]
        {
            let text = msg.text();
            assert!(text.starts_with(prefix) && text.len() <= limit, "{}", text.len());
            assert_eq!(serde_json::from_str::<ClientMessage>(&text).unwrap(), msg);
        }
        let found = ServerMessage::QueueFound(QueueFoundMsg {
            match_id: "p".into(),
            mode: QueueMode::TwoVTwo,
            map_pick: u32::MAX,
            players: vec![QueuePlayer::default(); 4],
            me: 0,
            draw: Some(u32::MAX),
            fighters: advertised,
            stages: stages
                .into_iter()
                .map(|s| StageRef { map: s.map, revision: Some(s.revision), ..StageRef::default() })
                .collect(),
            repick: true,
        });
        let text = found.text();
        assert!(text.len() < MAX_JOINED, "{}", text.len());
        assert_eq!(serde_json::from_str::<ServerMessage>(&text).unwrap(), found);
        assert_eq!(admission(Some(&serde_json::to_value(&rows).unwrap())).unwrap(), rows);
        let list = |prefix: &str| {
            (0..MAX_MOD_ROWS)
                .map(|i| ModRow::new(&format!("{prefix}{}{i:02}", "a".repeat(62)), &rows[0].name, &"a".repeat(64)))
                .collect()
        };
        let mods = LobbyMods { stages: list("map_stage_"), rules: list(""), more: true };
        let fighters = rows
            .iter()
            .cloned()
            .map(|mut f| {
                f.page.clear();
                f
            })
            .collect::<Vec<_>>();
        let down = ServerMessage::LobbyMods {
            id: "a".repeat(64),
            fighters: fighters.iter().map(|f| ModRow::new(&f.id, &f.name, &f.play)).collect(),
            mods: mods.clone(),
        };
        let entry = ClientMessage::LobbyJoin { lobby: "a".repeat(64), compat: "a".repeat(64), fighters, mods };
        assert!(entry.text().len() < LOBBY_BYTES);
        assert_eq!(serde_json::from_str::<ClientMessage>(&entry.text()).unwrap(), entry);
        assert!(down.text().len() < MAX_JOINED);
        assert_eq!(serde_json::from_str::<ServerMessage>(&down.text()).unwrap(), down);
        let begin = ServerMessage::PmBegin(crate::online::PmBegin {
            id: "p".into(),
            kind: crate::online::PmKind::Queue,
            mode: Some(crate::online::QueueMode::TwoVTwo),
            team_style: 1,
            map: String::new(),
            content: None,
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
