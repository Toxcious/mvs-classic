//! A recording can request known, approved content by ID and revision only. A replay's
//! location never determines which folders or archives the game trusts.

use std::path::Path;

use mvs_protocol::agreement::{RuleRef, valid_rules};
use mvs_protocol::fighters::is_fighter_key;
use mvs_sim::World;
use mvs_ui::menu::custom_text;
use mvs_ui::menu::replays::ReplayProblem;
use serde::{Deserialize, Serialize};

use super::file::{FORMAT, Header};
use super::record::Begin;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FighterRef {
    pub id: String,
    pub name: String,
    pub version: u32,
    pub play: String,
    pub visual: String,
    pub revision: String,
}

fn digest(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

impl FighterRef {
    pub(crate) fn valid(&self) -> bool {
        is_fighter_key(&self.id)
            && self.version > 0
            && !self.name.is_empty()
            && self.name.trim() == self.name
            && self.name.chars().count() <= 24
            && mvs_protocol::names::name_showable(&self.name)
            && digest(&self.play)
            && digest(&self.visual)
            && digest(&self.revision)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dependencies {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fighters: Vec<FighterRef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<RuleRef>,
}

impl Dependencies {
    pub fn is_empty(&self) -> bool {
        self.fighters.is_empty() && self.rules.is_empty()
    }

    pub(super) fn capture(
        b: &Begin,
        world: &World,
        #[cfg(feature = "custom-fighters")] plan: Option<&crate::packages::Plan>,
    ) -> Result<Self, String> {
        let mut deps = Self::default();
        if world.custom_rules.is_active() {
            deps.rules = crate::rules::replay::capture(&b.data, &world.custom_rules)?;
            if deps.rules.is_empty() {
                return Err(custom_text::REPLAY_RULE_INVALID.into());
            }
        }
        #[cfg(feature = "custom-fighters")]
        if b.setup.players.iter().any(|p| p.character.as_deref().is_some_and(is_fighter_key)) {
            let plan = plan.ok_or(custom_text::REPLAY_FIGHTER_INVALID)?;
            deps.fighters = crate::packages::replay::capture(&b.data, plan, &b.setup)?;
        }
        Ok(deps)
    }
}

/// Check the complete request before doing any library lookups. A fighter that nobody
/// picked must never become a dependency, and an unpinned pick must never be substituted.
pub(super) fn validate(h: &Header) -> Result<(), String> {
    let d = &h.dependencies;
    if (h.format == FORMAT) == d.is_empty() {
        return Err(custom_text::REPLAY_MOD_INVALID.into());
    }
    let picked = || h.setup.players.iter().filter_map(|p| p.character.as_deref()).filter(|k| k.starts_with("mod."));
    if d.fighters.len() > h.setup.players.len()
        || d.fighters.iter().enumerate().any(|(i, f)| {
            !f.valid() || d.fighters[..i].iter().any(|other| other.id == f.id) || !picked().any(|k| k == f.id)
        })
        || picked().any(|k| !d.fighters.iter().any(|f| f.id == k))
    {
        return Err(custom_text::REPLAY_FIGHTER_INVALID.into());
    }
    if !valid_rules(&d.rules) {
        return Err(custom_text::REPLAY_RULE_INVALID.into());
    }
    Ok(())
}

/// One directory read. A hundred recordings of the same rule hash its files once.
/// Each refresh starts fresh, and Watch always verifies the full copy independently.
#[derive(Default)]
pub(super) struct Availability(std::collections::BTreeMap<Vec<u8>, Result<(), ReplayProblem>>);

impl Availability {
    fn once(
        &mut self,
        key: impl Serialize,
        check: impl FnOnce() -> Result<(), ReplayProblem>,
    ) -> Result<(), ReplayProblem> {
        let key = serde_json::to_vec(&key).map_err(|_| custom_text::REPLAY_MOD_INVALID)?;
        self.0.entry(key).or_insert_with(check).clone()
    }

    pub(super) fn available(&mut self, h: &Header, data: &Path) -> Result<(), ReplayProblem> {
        validate(h)?;
        let d = &h.dependencies;
        if !d.fighters.is_empty() {
            #[cfg(feature = "custom-fighters")]
            self.once(("fighters", &d.fighters, &h.setup), || {
                crate::packages::replay::available(data, &d.fighters, &super::file::setup_of(h)?)
            })?;
            #[cfg(not(feature = "custom-fighters"))]
            return Err(custom_text::REPLAY_FIGHTERS_UNSUPPORTED.into());
        }
        if !d.rules.is_empty() {
            self.once(("rules", &d.rules), || crate::rules::replay::available(data, &d.rules))?;
        }
        self.once(("stage", h.format, &h.stage, &h.map, &h.stage_package), || {
            super::stage::check(h, false, Some(data)).map(|_| ()).map_err(ReplayProblem::Stage)
        })
    }
}

#[derive(Debug, Default)]
pub(super) struct Restored {
    #[cfg(feature = "custom-fighters")]
    pub fighters: Option<crate::packages::online::Held>,
    pub rules: mvs_sim::world::custom_rules::ActiveRules,
}

/// Resolve against the player's profile, never against a directory supplied by a recording.
pub(super) fn restore(d: &Dependencies, data: &Path, _setup: &mvs_sim::MatchSetup) -> Result<Restored, String> {
    let mut restored = Restored::default();
    if !d.fighters.is_empty() {
        #[cfg(feature = "custom-fighters")]
        {
            restored.fighters = Some(crate::packages::replay::resolve(data, &d.fighters, _setup)?);
        }
        #[cfg(not(feature = "custom-fighters"))]
        return Err(custom_text::REPLAY_FIGHTERS_UNSUPPORTED.into());
    }
    if !d.rules.is_empty() {
        restored.rules = crate::rules::replay::resolve(data, &d.rules)?;
        if !restored.rules.is_active() {
            return Err(custom_text::REPLAY_RULE_INVALID.into());
        }
    }
    Ok(restored)
}

#[test]
fn a_listing_checks_identical_requirements_once_and_keeps_failures_until_refresh() {
    let mut index = Availability::default();
    let rule = RuleRef { id: "storm".into(), revision: "a".repeat(64), settings: vec![12] };
    let problem = index.once(&rule, || Err("unavailable".into()));
    assert_eq!(index.once(&rule, || panic!("duplicate read")), problem);
    assert!(index.once(RuleRef { settings: vec![13], ..rule.clone() }, || Ok(())).is_ok());
    assert!(Availability::default().once(&rule, || Ok(())).is_ok());
}
