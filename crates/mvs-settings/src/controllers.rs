//! Device preferences are separate from each player's action bindings.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControllerStyle {
    #[default]
    Auto,
    Xbox,
    Ps4,
    Ps5,
    Nintendo,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ControllerProfile {
    pub style: ControllerStyle,
    pub disabled: bool,
    pub slot: Option<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ControllerSettings {
    /// Nintendo A, B, X and Y press the Xbox button in the same place, instead of the one with the same letter.
    pub by_position: bool,
    /// Device preferences by platform, GUID and unit.
    pub profiles: BTreeMap<String, ControllerProfile>,
    /// SDL mappings are shared by all units with the same platform and GUID.
    pub mappings: BTreeMap<String, String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Settings;

    #[test]
    fn controllers_keep_independent_profiles_and_shared_mapping() {
        let mut settings = Settings::default();
        settings.controllers.by_position = true;
        settings.controllers.profiles.insert(
            "first".into(),
            ControllerProfile { style: ControllerStyle::Nintendo, disabled: false, slot: Some(2) },
        );
        settings
            .controllers
            .profiles
            .insert("second".into(), ControllerProfile { disabled: true, ..Default::default() });
        settings.controllers.mappings.insert("test".into(), "*,Test,a:b2,".into());
        let serialized = serde_json::to_value(&settings).unwrap();
        assert_eq!(Settings::from_value(&serialized), settings);
    }
}
