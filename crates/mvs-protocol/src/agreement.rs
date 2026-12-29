//! A custom lobby's ordered map rotation and active rules. The host sees references only.

use serde::{Deserialize, Serialize};

use crate::lobby_rules::MatchShape;
use crate::names::name_showable;
use crate::weather::Weather;

pub const MAX_STAGES: usize = 64;
pub const MAX_RULES: usize = 4;
/// The longest messages have every name JSON-escaped or every reply naming a different revision.
pub const PROPOSAL_BYTES: usize = 32 * 1024;
pub const CHECK_BYTES: usize = 8 * 1024;

/// Reserved names, even on a case-insensitive lookup. Only their canonical spelling can be proposed.
pub fn package_map(map: &str) -> bool {
    map.eq_ignore_ascii_case("map_custom_moonbridge") || external_map(map)
}

pub fn external_map(map: &str) -> bool {
    map.get(..10).is_some_and(|s| s.eq_ignore_ascii_case("map_stage_"))
}

pub(crate) fn package_id(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b'-'))
}

pub(crate) fn digest(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

pub(crate) fn external_revision(map: &str, hash: &str) -> bool {
    map.strip_prefix("map_stage_").is_some_and(package_id) && digest(hash)
}

/// A package (including Moonbridge) requires its combined play and presentation digest.
/// A map from the build has no digest. The display name is never used for lookup.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageRef {
    pub map: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default, skip_serializing_if = "Weather::is_default")]
    pub weather: Weather,
}

impl StageRef {
    pub fn valid(&self) -> bool {
        if self.name.len() > 96 || !name_showable(&self.name) {
            return false;
        }
        match &self.revision {
            Some(hash) => external_revision(&self.map, hash) || (self.map == "map_custom_moonbridge" && digest(hash)),
            None => {
                !package_map(&self.map)
                    && (5..=96).contains(&self.map.len())
                    && self.map.get(..4).is_some_and(|s| s.eq_ignore_ascii_case("map_"))
                    && self.map.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
            }
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleRef {
    pub id: String,
    pub revision: String,
    pub settings: Vec<i32>,
}

pub fn valid_rules(rules: &[RuleRef]) -> bool {
    rules.len() <= MAX_RULES
        && rules.iter().all(|r| package_id(&r.id) && digest(&r.revision) && r.settings.len() <= 8)
        && rules.windows(2).all(|pair| pair[0].id < pair[1].id)
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proposal {
    pub stages: Vec<StageRef>,
    pub rules: Vec<RuleRef>,
}

impl Proposal {
    pub fn valid(&self) -> bool {
        self.stages.len() <= MAX_STAGES
            && self
                .stages
                .iter()
                .enumerate()
                .all(|(i, s)| s.valid() && !self.stages[..i].iter().any(|other| s.map.eq_ignore_ascii_case(&other.map)))
            && valid_rules(&self.rules)
    }

    /// Only completed replies decide which rules to retain. Stages are checked again against
    /// that subset because a dropped rule can make another stage playable.
    pub fn shared_rules<'a>(&self, replies: impl IntoIterator<Item = Option<&'a Reply>>) -> Option<Vec<&RuleRef>> {
        let mut shared = vec![true; self.rules.len()];
        for reply in replies {
            let r = reply?;
            if !r.valid(self) || r.rules.contains(&Check::Checking) {
                return None;
            }
            for (keep, status) in shared.iter_mut().zip(&r.rules) {
                *keep &= *status == Check::Available;
            }
        }
        Some(self.rules.iter().zip(shared).filter_map(|(row, keep)| keep.then_some(row)).collect())
    }

    /// Call with the current generation's reply for each seated human, including missing replies.
    /// Pending checks or an unavailable rule block the draw. A completed check can leave no stages.
    pub fn shared_stages<'a>(&self, replies: impl IntoIterator<Item = Option<&'a Reply>>) -> Option<Vec<&StageRef>> {
        let mut shared = vec![true; self.stages.len()];
        for reply in replies {
            let r = reply?;
            if !r.valid(self) || r.rules.iter().any(|c| *c != Check::Available) || r.stages.contains(&Check::Checking) {
                return None;
            }
            for (keep, status) in shared.iter_mut().zip(&r.stages) {
                *keep &= *status == Check::Available;
            }
        }
        Some(self.stages.iter().zip(shared).filter_map(|(row, keep)| keep.then_some(row)).collect())
    }
}

/// Players (including bots) and their teams are in the exact order of the match's slots.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Agreement {
    pub generation: u64,
    pub proposal: Proposal,
    /// Present only when the seated players cannot play every rule the leader selected.
    #[serde(default, rename = "selectedRules", skip_serializing_if = "Option::is_none")]
    pub selected_rules: Option<Vec<RuleRef>>,
    pub players: Vec<String>,
    pub teams: Vec<u32>,
    pub shape: MatchShape,
}

impl Agreement {
    pub fn selected_rules(&self) -> &[RuleRef] {
        self.selected_rules.as_deref().unwrap_or(&self.proposal.rules)
    }

    pub fn valid(&self) -> bool {
        self.proposal.valid()
            && self.selected_rules.as_ref().is_none_or(|selected| {
                valid_rules(selected) && self.proposal.rules.iter().all(|rule| selected.contains(rule))
            })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Check {
    Available,
    Checking,
    Missing,
    Disabled,
    Different(String),
    Invalid,
    Unsupported,
}

/// Replies have exactly one status for each proposed stage and each rule, in proposal order.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reply {
    pub generation: u64,
    pub stages: Vec<Check>,
    pub rules: Vec<Check>,
    /// An installed mode takes over scoring. The host cannot infer this from a rule ID.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mode: bool,
}

impl Reply {
    pub fn valid(&self, proposal: &Proposal) -> bool {
        self.stages.len() == proposal.stages.len()
            && self.rules.len() == proposal.rules.len()
            && (!self.mode || !self.rules.is_empty())
            && self.stages.iter().chain(&self.rules).all(|c| !matches!(c, Check::Different(d) if !digest(d)))
    }
}

/// The exact draw, revealed to the watchers at pm.begin and players at pm.all.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatchContent {
    pub stage: StageRef,
    pub rules: Vec<RuleRef>,
}

impl MatchContent {
    pub fn valid(&self) -> bool {
        self.stage.valid() && valid_rules(&self.rules)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::messages::{ClientMessage, ServerMessage};
    use crate::p2p_frame::{MAX_JOINED, MAX_PIECES, split_message};

    #[test]
    fn a_package_cannot_pass_as_a_plain_map_or_another_origin() {
        let revision = Some("a".repeat(64));
        for map in ["map_stage_landing", "map_custom_moonbridge"] {
            let mut stage = StageRef { map: map.into(), ..Default::default() };
            assert!(!stage.valid());
            stage.revision = revision.clone();
            assert!(stage.valid());
            stage.map = map.to_ascii_uppercase();
            assert!(!stage.valid());
            stage.revision = None;
            assert!(!stage.valid());
        }
        for map in ["map_stage_", "map_stage_..", "map_stage_Foo", "map_stock"] {
            assert!(!StageRef { map: map.into(), revision: revision.clone(), ..Default::default() }.valid());
        }
        let one = RuleRef { id: "one".into(), revision: "b".repeat(64), settings: vec![0] };
        let two = RuleRef { id: "two".into(), ..one.clone() };
        assert!(valid_rules(&[one.clone(), two.clone()]));
        assert!(!valid_rules(&[two, one.clone()]));
        assert!(!valid_rules(&[one.clone(), one]));
    }

    #[test]
    fn a_full_rotation_and_all_different_revisions_fit_the_links() {
        let proposal = Proposal {
            stages: (0..MAX_STAGES)
                .map(|i| StageRef {
                    map: format!("map_stage_{i:064}"),
                    revision: Some("a".repeat(64)),
                    name: "\"".repeat(96),
                    weather: Weather::new(crate::weather::TimePick::Random, crate::weather::SkyPick::Thunder),
                })
                .collect(),
            rules: (0..MAX_RULES)
                .map(|i| RuleRef { id: format!("{i:064}"), revision: "a".repeat(64), settings: vec![i32::MIN; 8] })
                .collect(),
        };
        assert!(proposal.valid());
        let check = Check::Different("b".repeat(64));
        let reply = Reply {
            generation: u64::MAX,
            stages: vec![check.clone(); MAX_STAGES],
            rules: vec![check; MAX_RULES],
            mode: true,
        };
        assert!(reply.valid(&proposal));
        for (msg, prefix, limit) in [
            (ClientMessage::LobbyPropose(proposal.clone()), r#"{"t":"lobby.propose""#, PROPOSAL_BYTES),
            (ClientMessage::LobbyCheck(reply.clone()), r#"{"t":"lobby.check""#, CHECK_BYTES),
        ] {
            let text = msg.text();
            assert!(text.starts_with(prefix) && text.len() <= limit);
            assert_eq!(serde_json::from_str::<ClientMessage>(&text).unwrap(), msg);
        }
        let mut too_many = proposal.clone();
        too_many.stages.push(StageRef { map: "map_a".into(), ..Default::default() });
        assert!(!too_many.valid());
        for message in [
            ServerMessage::LobbyAgreement(Agreement {
                generation: reply.generation,
                selected_rules: None,
                proposal,
                players: vec!["x".repeat(96); 8],
                teams: vec![7; 8],
                shape: MatchShape { team_style: crate::setup::FREE_FOR_ALL, big: true },
            }),
            ServerMessage::LobbyChecked { id: "x".repeat(96), reply },
        ] {
            let text = message.text();
            assert!(text.len() <= MAX_JOINED);
            assert!(split_message(text.as_bytes(), 1169).len() <= MAX_PIECES);
            assert_eq!(serde_json::from_str::<ServerMessage>(&text).unwrap(), message);
        }
    }
}
