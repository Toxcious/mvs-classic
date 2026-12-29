//! The Lab's training config as its menu reads and writes it: Struct_TrainingConfig
//! on TrainingModePlayerState, sent with RequestConfigUpdate and echoed back by
//! TrainingGameState.BroadcastAuthorityConfig. The match owns the session; the menu's widgets see only `LabSession`.

/// Struct_TrainingPlayerConfig. An empty account id is an empty slot; a `None` character is a Random pick.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LabPlayerConfig {
    pub account_id: String,
    pub player_name: String,
    pub character: Option<String>,
    pub skin: String,
    pub starting_damage: f64,
    /// EBotBehavior; 0 = a human, [`LAB_EXPERT`] the port's Expert bot.
    pub bot_difficulty: u8,
    pub team_index: i32,
    /// Perks: PerkData asset names; the panel's row sends its four slots in order, an empty one None
    /// (UI_LAB_PlayerPanel BuildPlayerTrainingConfig @102 / @610).
    pub perks: Vec<Option<String>>,
}

/// A guest keeps their device when a different Lab slot is cleared.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LabGuest {
    Pad(usize),
    KeyboardMouse,
}

impl LabGuest {
    pub fn account_id(self) -> String {
        match self {
            Self::Pad(pad) => format!("LabPad{pad}"),
            Self::KeyboardMouse => "LabKeyboardMouse".into(),
        }
    }
}

impl LabPlayerConfig {
    pub fn guest_device(&self) -> Option<LabGuest> {
        if self.bot_difficulty != 0 {
            return None;
        }
        match self.account_id.as_str() {
            "LabKeyboardMouse" => Some(LabGuest::KeyboardMouse),
            id => id.strip_prefix("LabPad")?.parse().ok().map(LabGuest::Pad),
        }
    }
}

/// (the port's own) The Lab's Expert entry (the fight menu's choice after Hard): an EBotBehavior value past the
/// build's last (28, Patrolling), so the build's values keep their entries. Its bot is the Hard entry's with the
/// Expert layer (`BtBot::match_bot` at the Expert level).
pub const LAB_EXPERT: u8 = 29;

/// Struct_TrainingConfig.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LabConfig {
    pub players: Vec<LabPlayerConfig>,
    pub leader_account_id: String,
    /// SelectedMap: a MapData's asset name.
    pub selected_map: String,
    /// The active match's AllowHazards. Keep it with the map so a stage loaded ahead uses the same choice.
    pub allow_hazards: bool,
    pub instant_cooldowns: bool,
    pub same_attack_penalty: bool,
    /// (the port's own) The match's mutators (the Lab's Experimental Settings): a change restarts the match at the
    /// unpause.
    pub mutators: mvs_protocol::lobby_rules::MutatorSet,
    /// (the port's own) The Chaos Wheel's choices (the Lab's Experimental Settings): a change restarts the match at
    /// the unpause.
    pub wheel: mvs_protocol::lobby_rules::WheelOptions,
    /// (the port's own) The Parry rule (the Lab's Experimental Settings): a change restarts the match at the unpause.
    pub parry: bool,
    /// (the port's own) KO Zoom on every predicted ring-out (the Lab's Experimental Settings): a change restarts
    /// the match at the unpause.
    pub ko_zoom: bool,
    /// (the port's own) The dodge meter's rules (the Lab's Experimental Settings): a change restarts the match at
    /// the unpause.
    pub dodge: mvs_protocol::lobby_rules::DodgeOptions,
}

/// The Lab's display toggles a restart carries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LabToggles {
    /// TrainingGameState bDisplayHitstunComboDamage.
    pub hitstun_combo: bool,
    /// bDisplayJuggleComboDamage.
    pub juggle_combo: bool,
}

/// Why the current Lab cannot open Lab Tools.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SandboxBlock {
    Queue,
    Depth3d,
}

/// The running Lab as its menu sees it; the app's Lab match implements it.
pub trait LabSession {
    #[cfg(feature = "custom-fighters")]
    fn packages(&self) -> &[crate::bundle::RosterEntry] {
        &[]
    }
    /// TrainGameMode.AuthorityTrainingConfig.
    fn config(&self) -> &LabConfig;
    /// BPI_GetAccountGUID of the local player.
    fn me(&self) -> &str;
    /// Next device available for another local player, excluding the host.
    fn guest_device(&self) -> Option<LabGuest> {
        None
    }
    fn toggles(&mut self) -> &mut LabToggles;
    /// PS.RequestConfigUpdate(config): the authority takes it and broadcasts it back (`take_config`). Dropped while
    /// the broadcast is being handled (PS.bRespondingToConfigUpdate, TrainingModePlayerState @5113).
    fn request_config_update(&mut self, config: LabConfig);
    /// PS.RequestAuthorityConfig: the authority's config comes back through `take_config`.
    fn request_authority_config(&mut self);
    /// PS.RequestKickPlayer -> TrainGameMode.KickPlayer: the slot emptied and the config broadcast.
    fn request_kick_player(&mut self, account_id: &str);
    /// PlayerController.BPI_Pause.
    fn pause(&mut self, on: bool);
    fn sandbox_block(&self) -> Option<SandboxBlock> {
        self.is_matchmaking().then_some(SandboxBlock::Queue)
    }
    fn sandbox_on(&self) -> bool;
    fn set_sandbox(&mut self, on: bool);
    /// The fork stays active until Resume Training accepts an unchecked switch.
    fn sandbox_running(&self) -> bool {
        false
    }
    fn sandbox_loading(&self) -> bool {
        false
    }
    fn sandbox_waiting(&self) -> bool {
        false
    }
    /// Let the active fork offer to save recordings before leaving the entire Lab.
    fn quit_sandbox(&mut self) -> bool {
        false
    }
    /// TrainingGameState.OnTrainingConfigUpdateFromServer: the config broadcast since the last call.
    fn take_config(&mut self) -> Option<LabConfig>;
    /// MatchmakingHandler.bIsMatchmaking: the online queue searches while the Lab runs (Wait in the Lab).
    fn is_matchmaking(&self) -> bool;
    /// TrainGameMode Back To Matchmaking TGM@4005 (UI_LAB_Panel OnQuitConfirm LP@13490).
    fn back_to_matchmaking(&mut self);
}

/// An empty slot.
pub fn empty_lab_player() -> LabPlayerConfig {
    LabPlayerConfig::default()
}

/// TrainingGameState ArePlayerConfigsEqual(a, b) (function @0-2007): every field, then the perks over a's length,
/// a missing entry of b read as None (Array_Get out of range): [] equals four empty slots.
pub fn lab_players_equal(a: &LabPlayerConfig, b: &LabPlayerConfig) -> bool {
    a.team_index == b.team_index
        && a.bot_difficulty == b.bot_difficulty
        && a.starting_damage == b.starting_damage
        && a.skin == b.skin
        && a.character == b.character
        && a.player_name == b.player_name
        && a.account_id == b.account_id
        && a.perks.iter().enumerate().all(|(i, p)| p.as_deref() == b.perks.get(i).and_then(Option::as_deref))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_local_guest_has_a_device_assignment() {
        let mut a = LabPlayerConfig { account_id: LabGuest::Pad(0).account_id(), ..empty_lab_player() };
        let b = LabPlayerConfig { account_id: LabGuest::Pad(2).account_id(), ..empty_lab_player() };
        assert_eq!(a.guest_device(), Some(LabGuest::Pad(0)));
        assert_eq!(b.guest_device(), Some(LabGuest::Pad(2)));
        assert!(!lab_players_equal(&a, &b));
        a.bot_difficulty = 1;
        assert_eq!(a.guest_device(), None);
        assert_eq!(empty_lab_player().guest_device(), None);
    }

    #[test]
    fn perks_compare_over_the_first_list() {
        let a = LabPlayerConfig { perks: vec![None; 4], ..empty_lab_player() };
        assert!(lab_players_equal(&a, &empty_lab_player()));
        assert!(lab_players_equal(&empty_lab_player(), &a));
        let b = LabPlayerConfig { perks: vec![Some("P".into())], ..empty_lab_player() };
        assert!(!lab_players_equal(&b, &a));
        // (a's list is the one walked: b's extra perk is not seen)
        assert!(lab_players_equal(&empty_lab_player(), &b));
    }
}
