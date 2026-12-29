//! UI_PreMatch's controller: the character grid, the
//! players' states, the timer, the confirm, the perk page and the reveal, and the match start.
//!
//! A custom queue pick includes an original fighter as a backup. Older clients without a backup can
//! still trigger a shared pick on the rematch path. The calls made through hooks (the previews, the
//! level's transitions, the voices, the announcer, the end of the screen) go out as scene commands, `PreMatchCall`s
//! and an `Exit` that the screen's glue takes (`take_calls`, `take_exit`).
//!
//! Deviation: the level's world points (CheckMark1..4, PerkInfo1..4) are projected by the program once a frame
//! (`set_projection`); the widget places its plates and cards at the projection it last got where the build projects at
//! the moment of the call.

use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;

use mvs_render::menuscene::{PreMatchSkinData, SeqCmd};
use mvs_settings::Settings;
use serde_json::json;

use super::card_plan::Grouping;
use super::card_row::{CardPlayer, CardRow, card_color};
use super::child_widgets::{
    InputLabelSet, PMConfirm, PMEditEmotes, PMGameplayTips, PMModeLabel, PMPlayerInfo, PMSkinSelector, PMStateInfo,
};
use super::child_widgets::{ROW_DEFAULT, ROW_REMATCH};
use super::setup::{AnnouncerLine, Exit, PreMatchCall, spec_of};
use super::setup::{PreMatchPlayer, PreMatchSetup, SPECTATOR_TEAM, is_big, many_teams};
use crate::bundle::{RosterEntry, SkinInfo};
use crate::menu::arcade::BOT_ID;
use crate::menu::controller::{Controller, Cx, Handler};
use crate::menu::custom_text;
use crate::menu::lobby::PreMatchPick;
use crate::menu::lobby::loadout::{BadgeRef, local_badges, picked_skin, same_skin_name};
use crate::menu::manager::{DialogParams, Manager, TransitionParams};
use crate::menu::map_tag::MapTag;
use crate::menu::online::{NetPick, OnlineCmd, OnlineEvent, PartyRole, PreMatchCmd, PreMatchEvent, Registered};
use crate::menu::online_text::kick_text;
use crate::menu::own_profile::{BannerIconOf, banner_icon_texture};
use crate::menu::scene::SceneCmd;
use crate::menu::screens::lab_selectors::{
    GridItemList, PMCharacterInfo, TileData, TileEvent, run_on, run_tile, selected_skin, set_opacity, set_vis,
};
use crate::menu::screens::move_list::{show_movelist, social_panel_uses_shortcut};
use crate::menu::stat_trackers::stat_tracker_count;
use crate::menu::view::MenuView;
use crate::menu::widgets::common::{apply_founder_name_treatment, fill_page, page_frame_offset};
use crate::menu::widgets::controls::buttons::{ButtonMain, ButtonSecondary};
use crate::menu::widgets::controls::grid_item::GridItemState;
use crate::menu::widgets::controls::input_label::InputLabelParams;
use crate::menu::widgets::controls::interactor::{self, batch_set_context, set_interactable};
use crate::menu::widgets::controls::{bind, find, wd};
use crate::menu::widgets::lobby_fighters;
use crate::menu::widgets::nav::{self, GlobalNav};
use crate::menu::widgets::perks::{
    LoadoutPick, LoadoutSelection, PMEditPerks, Perk, PerksEquipper, PerksLoadout, perk_data, perk_pictures,
    remembered_perks, show_loadout,
};
use crate::menu::widgets::social::SocialPanel;
use crate::slate::{Vis, WidgetId};

mod arcade;
mod face_off;
mod news;
mod perks;
mod queue;

// ---------- the screen's session ----------

thread_local! {
    /// preMatchSession.setup: what the screen is given, set by the flow before UI_PreMatch is created and None at the
    /// end.
    static SESSION: RefCell<Option<PreMatchSetup>> = const { RefCell::new(None) };
}

/// preMatchSession.setup = `setup`.
pub fn set_session(setup: Option<PreMatchSetup>) {
    SESSION.with(|s| *s.borrow_mut() = setup);
}

/// preMatchSession.setup.
pub fn session() -> Option<PreMatchSetup> {
    SESSION.with(|s| s.borrow().clone())
}

/// lastChosen: the SaveGame slot "PreviewCharacter" (Save Chosen Characters PM@113061), a roster slug; None before
/// one is saved.
pub fn last_chosen(prefs: &Settings) -> Option<String> {
    let c = &prefs.profile.last_character;
    (!c.is_empty()).then(|| c.clone())
}

/// lastChosen = `slug`, kept in the settings file with the rest (the build's save slot is the machine's too).
pub fn set_last_chosen(prefs: &mut Settings, slug: String) {
    prefs.profile.last_character = slug;
}

// ---------- the states ----------

/// UI_PM_PlayerInfo's name of a player with none ("BOT", SetUsername @1463).
pub const TEXT_BOT_NAME: &str = "4831DD4241C0B5DE94EED3BE5C00E0CE";

// UI_PreMatchStateEnum byte values (the enum asset's Names map)
/// The queue path's words (Game.locres keys of their text consts): the headers "Waiting for Party Member" PM@44008,
/// "Matchmaking" PM@41000 and "Match Found!" PM@107827, the cancel button's "Preparing Matchmaking" PM@35737 and
/// "Cancel Matchmaking" PM@41802, the wait's "Cancelling Matchmaking" PM@70325.
const TEXT_WAITING_PARTY: &str = "95E574A740310F99692078A3C2453D67";
const TEXT_MATCHMAKING: &str = "B9AC9A8948C3ACDF8B3E5DA5E4A82CAA";
const TEXT_MATCH_FOUND: &str = "5E1C1B8C4D63E7920B6ED3AE10B6606C";
const TEXT_PREPARING_MM: &str = "89F1994547FAFB5E9F1607B86A14C46C";
const TEXT_CANCEL_MM: &str = "0763A83D4677C16C179919B5EC02ADFA";
const TEXT_CANCELLING_MM: &str = "F9C536F345D5FE4C0B530B920032D2AA";
/// The other headers' words: "Select a Fighter" PM@46519, "Waiting for Other Players" PM@44090 (state 4) and
/// PM@39880 (state 7), "Revealing Perks" PM@36602, "Waiting" PM@36020, "Select Perks" PM@64955, "MATCH IS
/// STARTING..." PM@28613; the kick's "A player has disconnected." PM@18238 / PM@84306; the input labels' "Select"
/// PM@94320 and "Back" PM@93734.
const TEXT_SELECT_FIGHTER: &str = "7FE7EADE459F5AA350AB61AD9F9F0BD4";
const TEXT_WAITING_OTHERS: &str = "8DC040ED435F6AF33DC7679AC245E896";
const TEXT_WAITING_OTHERS_PERKS: &str = "8912C0694D4E1C7CDB032BA7F8B781DD";
const TEXT_REVEALING_PERKS: &str = "E5260A5249A0EB1FA2E5DDB74D046BE1";
const TEXT_WAITING: &str = "6A7F5D6044CB93A3FB55D595BE2E0675";
const TEXT_SELECT_PERKS: &str = "1407C68A42494F0E8D45BB8A7C9F24C9";
const TEXT_MATCH_STARTING: &str = "DEAA49E84B73B979A873AC8736B033C5";
const TEXT_DISCONNECTED: &str = "03E841C5447AF60E6ABDEFB32E457A13";
const TEXT_LABEL_SELECT: &str = "708DDA7A452649A6E26B3C9C2A805AF2";
const TEXT_LABEL_BACK: &str = "4F74DBD2421A43C46631479F0400E605";
/// Update Global Nav Exit Button's tooltips by state PM@111915-112769 (0-10; 11 has none): "Return Home" in 0, 1
/// and an arcade rematch's 2 (`NAV_EXIT_ARCADE_REMATCH`), "Back" in the rest, each its own text const.
const NAV_EXIT_TEXT: [&str; 11] = [
    "A6B60EDD44AE542DCC64728BB55E7931",
    "1C96E0A84BB92B173217F580DFE3BFEC",
    "015139DA4F7F1805B8FC0F9120463B49",
    "A9EA7408449015A9A2D24A91F7416B4D",
    "1C706FF14605BE05DD2A818E3B20124D",
    "A375BA6243E52E024D46C9BEEB86C9F7",
    "CACFB2534096B74DCC5881B55F1CCA00",
    "E88AF4E74BA955B79B6DECBC353C0F93",
    "C95D32F5408A75A46E6476819E59FA89",
    "8616455B4A41C530540AA5A64CF5CED3",
    "F27F67974A5C3C682BFFE1BA92C07900",
];
const NAV_EXIT_ARCADE_REMATCH: &str = "C03D7CFA4194807805C1C4911B652D6A";

const LOADING: i32 = 0;
const CHOOSING_CHARACTER: i32 = 1;
const CHOOSING_SKIN: i32 = 2;
const CONFIRMING_CHARACTER: i32 = 3;
const CHARACTER_CONFIRMED: i32 = 4;
const MATCHMAKING: i32 = 5;
const CHOOSING_PERKS: i32 = 6;
const PERKS_CONFIRMED: i32 = 7;
const REVEALING_PERKS: i32 = 8;
const READY: i32 = 9;
const IDLE: i32 = 10;
const STARTING_MATCHMAKING: i32 = 11;

// ShowPerksNow's SetInfo PM@64955, the lock backstop PM@58233, OnAllPlayersLockedPerks' wait PM@78163 and the reveal
// PM@39585 (not the arcade)
const PERK_TIME_S: f64 = 40.0;
const PERK_BACKSTOP_S: f64 = 15.0;
// RematchTimeoutHandle PM@51907: a rematch's wait for every pick after the local timer's lock
const REMATCH_TIMEOUT_S: f64 = 15.0;
const PERKS_LOCKED_WAIT_S: f64 = 2.0;
const ARCADE_REMATCH_PERKS_LOCKED_WAIT_S: f64 = 0.2;
const REVEAL_S: f64 = 7.0;
const ARCADE_REVEAL_S: f64 = 5.0;
// state 0's Delay PM@49770: 0.1 s in arcade, 1.5 s otherwise
const LOADING_S: f64 = 1.5;
const ARCADE_LOADING_S: f64 = 0.1;
/// The solo Leave Arcade? dialog (PM@71585-71996): title, body, Yes, No.
const LEAVE_ARCADE: [&str; 4] = [
    "FBCC9F9342939533CE2551AB7A59CA2B",
    "87D3C6274F15E72F82FD218013075375",
    "3CE05CA54C9809647363DAB7CEDAF071",
    "7CD1B5F2421F206C25899EBC843D938D",
];
// The bots' perk lock: CoopVsAIManager OnPlayersReadyForMatchmaking CO@6475 -> PerkSelectDelay 5.0 s -> ReadyBots
// CO@2827 (AICharacterSelector's OnPerksSelectionNeeded is never raised natively)
const BOT_PERKS_S: f64 = 5.0;

/// The perk loadouts: P{i} is the player of Player Info i (GetWidgetsForIndex PM, the Account IDs it gives them).
const LOADOUTS: [&str; 4] = ["UI_Perks_LoadoutP0", "UI_Perks_LoadoutP1", "UI_Perks_LoadoutP2", "UI_Perks_LoadoutP3"];
const ALLY_PREVIEW: &str = "UI_Perks_LoadoutAllyPreview";
/// The widget each level point places: PerkLocations[i] ("PerkInfo{i+1}") the loadout [P0, P2, P1, P3][i]
/// (ApplyPerkLocations PM@50993), CheckmarkLocations[i] the Player Info of the same index (PM@12511).
const LOCATION_WIDGET: [usize; 4] = [0, 2, 1, 3];

/// The reveal's loadouts by team style PM@38842-38979.
fn revealed(team_style: u8) -> &'static [usize] {
    match team_style {
        0 => &[1],
        1 => &[1, 3],
        _ => &[1, 2, 3],
    }
}

/// The Player Infos (0-3) the match's players fill, read from MapPlayersToWidgets' result: what the screen lays out
/// for a 2v2 match with a side of one (the port's own Versus lobby starts 2 against 1 as ETeamStyle 1 with three
/// players).
/// Deviation: the build never shows a 2v2 screen with fewer than four players; the port leaves out what the missing
/// player would hold (its plate, card, diamond, banner and stand) and places a side of one as the build's 1v1
/// places its player: the local side's at Player Info 0's 1v1 place, the other side's in the fourth preview slot as
/// the 1v1 opponent. A full 2v2, a 1v1 and free for all lay out as before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Layout {
    style: u8,
    filled: [bool; 4],
    /// (the port's own big matches, `is_big`) The others are on the row of cards: no Player Info but the local
    /// player's is filled.
    big: bool,
}

impl Layout {
    /// (before MapPlayersToWidgets, no players: every Player Info taken as filled, the team style's layout)
    fn of(style: u8, sels: &[Sel]) -> Layout {
        if sels.is_empty() {
            return Layout { style, filled: [true; 4], big: false };
        }
        let mut filled = [false; 4];
        for s in sels {
            if let Some(f) = usize::try_from(s.widget).ok().and_then(|w| filled.get_mut(w)) {
                *f = true;
            }
        }
        Layout { style, filled, big: false }
    }

    /// A 2v2 Player Info no player fills (any a big match's others would have).
    fn absent(&self, widget: usize) -> bool {
        (self.style == 1 || self.big) && !self.filled.get(widget).copied().unwrap_or(false)
    }

    /// The local side has one player in a 2v2 match: no ally.
    fn lone_own(&self) -> bool {
        self.absent(2)
    }

    /// The other side has one player in a 2v2 match.
    fn lone_enemy(&self) -> bool {
        self.absent(3)
    }

    /// PlayerIndexToPreviewIndex: the 1v1 opponent uses the fourth preview slot, and so does a 2v2 side of one.
    fn preview_index(&self, widget: i32) -> usize {
        if widget == 1 && (self.style == 0 || self.lone_enemy()) { 3 } else { widget.max(0) as usize }
    }

    /// The reveal's loadouts: the team style's, but a Player Info no player fills.
    fn revealed(&self) -> Vec<usize> {
        revealed(self.style).iter().copied().filter(|&i| !self.absent(i)).collect()
    }

    /// The Player Info a level sequence's event names (BPI_SequenceEvent "1" .. "3": the preview slot ShowPlayer
    /// showed). 1v1: the build's own swap, 1 -> 2 and 2 -> 1 (PM@86534); 2v2: the Player Info whose player stands in
    /// that preview slot (the slot's own index in a full 2v2; none for an empty slot).
    fn event_widget(&self, slot: usize) -> Option<usize> {
        match self.style {
            0 => Some(match slot {
                2 => 1,
                1 => 2,
                n => n,
            }),
            1 => (0..4).find(|&w| self.filled[w] && self.preview_index(w as i32) == slot),
            _ => Some(slot),
        }
    }

    /// The stand-in point of PerkLocations[i] (P0, P2, P1, P3): a 2v2 side of one takes the 1v1 one's.
    fn stand_in(&self, i: usize) -> [f64; 2] {
        let lone = if i < 2 { self.lone_own() } else { self.lone_enemy() };
        let style = if lone { 0 } else { usize::from(self.style).min(2) };
        PERK_STAND_IN[style][i]
    }
}

/// Deviation: the "PerkInfo1..4" points come from the level (BPI_SendWorldLocation PM@100567-100984), whose scene
/// does not send them, so none arrives. The port's stand-in points, in PerkLocations order (P0, P2, P1, P3), canvas
/// units of the 2560 x 1440 box, by team style.
const PERK_STAND_IN: [[[f64; 2]; 4]; 3] = [
    [[640.0, 900.0], [1920.0, 900.0], [1920.0, 900.0], [1920.0, 900.0]],
    [[360.0, 640.0], [920.0, 640.0], [1640.0, 640.0], [2200.0, 640.0]],
    [[360.0, 900.0], [920.0, 900.0], [1640.0, 900.0], [2200.0, 900.0]],
];

/// (the port's own) The solo layout's P0 point (`PreMatchSetup::solo`): the bottom centre, under the fighter,
/// who stays at the middle of the character select (no face-off), as a 1v1 card sits at the bottom of its side.
const PERK_STAND_IN_SOLO: [f64; 2] = [1280.0, 1100.0];

/// HideAllWidgets PM@31892 (the names of the port's bundle).
const HIDE_LIST: [&str; 21] = [
    "CharacterGrid",
    "CancelMM_Ghost",
    "UI_PM_SkinSelectorP0",
    "UI_PM_ConfirmP0",
    "EditPerksP0",
    "ShowMoveListP0",
    "UI_PM_ReadyUp_0",
    "UI_PM_ReadyUp__2",
    "UI_PM_ReadyUp__1",
    "UI_Perks_Equipper_P0",
    "UI_Perks_LoadoutAllyPreview",
    "UI_PM_CharacterInfo_V2_P0",
    "UI_PM_GameplayTips",
    "buttonClaim",
    "UI_PM_Cosmetics",
    "UI_PM_BoostInfo",
    "UI_RestedXPBar",
    "CharGridShadow",
    "DoubleRewardContainer",
    "UI_Perks_AllyUnlockedInfo",
    "perksBGDimmer",
];

/// Each state's exceptions to HideAllWidgets PM@33274-33295.
fn hide_except(state: i32) -> &'static [&'static str] {
    match state {
        1..=3 => &["DoubleRewardContainer"],
        4 | 5 | 11 => &["EditPerksP0", "ShowMoveListP0", "UI_Perks_Equipper_P0", "DoubleRewardContainer"],
        6..=9 => &["UI_Perks_LoadoutAllyPreview"],
        _ => &[],
    }
}

/// A queue bot's profile icon by its account id (bot1..bot3): PGI_CoOpVsAIManager SetBotProfileIcons (@0-694)
/// writes BotProfileIcons[BotAccountIDs[i]] (class defaults) on each bot's Hydra user, which FetchHydraUser keeps
/// for the pre-match's BP_Banner_PM Set Profile Icon @415. Unverified: BotAccountIDs follow GetRandomBotLoadouts'
/// order (@5302), read as the server's bot1..bot3.
fn queue_bot_icon(account_id: &str) -> Option<&'static str> {
    match account_id {
        "bot1" => Some("ProfileIcon_Reindog_1"),
        "bot2" => Some("ProfileIcon_CN_AT_IceKing_1"),
        "bot3" => Some("ProfileIcon_DC_BAT_Batman_1"),
        _ => None,
    }
}

// UpdateInputLabels PM@93665: "Back" on UICancel, "Select" on UISubmit
fn label(action: &str, text: &str) -> InputLabelParams {
    InputLabelParams {
        action: action.to_string(),
        modifier: "None".into(),
        label: text.to_string(),
        player_index: 0,
        automatic_input_type: true,
        fixed_input_type: 0,
        tint: [0.68, 0.8, 0.85, 1.0],
        text_size: 14.0,
        key_size: 16.0,
        icon_size: [32.0, 32.0],
        custom_icon: None,
    }
}

/// The face-off's Seq_AnimInRed / Seq_AnimInFFA_New event times (free for all: the second list).
const FACE_OFF_TIMES: [(&str, f64); 4] = [("2", 0.0), ("3", 1.2167), ("1", 1.3), ("ShowVS", 1.4667)];
const FACE_OFF_TIMES_FFA: [(&str, f64); 4] = [("2", 1.2167), ("3", 1.3167), ("1", 1.3833), ("ShowFFA", 1.4667)];

// The handlers of the events the screen binds (`handle`) and of its delays (`resume`).
const H_TIME_EXPIRED: u32 = 1;
const H_GRID_FOCUSED: u32 = 2;
const H_GRID_SELECTED: u32 = 3;
const H_GRID_POPULATED: u32 = 4;
const H_SKIN_FOCUSED: u32 = 5;
const H_SKIN_SELECTED: u32 = 6;
const H_CONFIRM: u32 = 7;
const H_BACK_TO_LOBBY: u32 = 8;
const H_EDIT_PERKS: u32 = 9;
const H_MOVE_LIST: u32 = 10;
const H_CANCEL_MM: u32 = 11;
const H_CLICKABLE: u32 = 12;
const H_SUBMIT2: u32 = 13;
const H_SUBMIT3: u32 = 14;
const H_CANCEL: u32 = 15;
const H_EQ_SAVED: u32 = 16;
const H_EQ_ENTERED: u32 = 17;
const H_EQ_EXITED: u32 = 18;
const H_NAV_EXIT: u32 = 19;
const H_LEAVE_ARCADE: u32 = 20;
const H_WAIT_LAB: u32 = 21;
const H_MAP_REVEAL: u32 = 22;
const H_CLICKABLE_FOCUS: u32 = 23;
const H_CLICKABLE_UNFOCUS: u32 = 24;
const H_EQ_PERK: u32 = 25;
const H_EQ_CLEARED: u32 = 26;
const H_ALLY_PICK: u32 = 27;
const H_POOL: u32 = 28;

const D_INIT: u32 = 100;
const D_LOADING: u32 = 101;
const D_CLICK_VO: u32 = 102;
const D_NAV: u32 = 103;
const D_GRID_WAIT: u32 = 104;
const D_GRID_FOCUS: u32 = 105;
const D_TO_SKIN: u32 = 106;
const D_CONFIRM_VO: u32 = 107;
const D_REMATCH_TIMEOUT: u32 = 108;
const D_PERKS_FOCUS: u32 = 109;
const D_PLAYERS_FOUND: u32 = 110;
const D_FACE_OFF_DONE: u32 = 111;
const D_TO_PERKS: u32 = 112;
const D_REVEAL: u32 = 113;
const D_ALL_PERKS: u32 = 114;
const D_BACKSTOP: u32 = 115;
const D_READY_1: u32 = 116;
const D_CLASH_IMPACT: u32 = 117;
const D_CLASH_FLASH: u32 = 118;
const D_START: u32 = 119;
const D_PLAYERS_READY: u32 = 120;
const D_START_PERKS: u32 = 121;
const D_REFRESH_STACKS: u32 = 122;
/// The timer's expiry, run on the tick after `H_TIME_EXPIRED`.
const D_TIME_EXPIRED: u32 = 123;
/// (the port's own big matches) The cards' entrance has darkened the fighter select: the scene's cut
/// (`big_face_off_cut`).
const D_CARDS_CUT: u32 = 124;
/// A clicked team-mate perk equips (`H_ALLY_PICK`).
const D_ALLY_PICK: u32 = 125;
/// A delay of a player: the id plus its index in `sels`.
const D_BOT_LOCK_A: u32 = 0x200;
const D_BOT_LOCK_B: u32 = 0x300;
const D_BOT_PERKS: u32 = 0x400;
/// A face-off sequence event: the id plus its index in the times list.
const D_SEQ: u32 = 0x500;
/// The no-response timer of a cancel (the count of the cancel in the low byte).
const D_CANCEL_NR: u32 = 0x600;
/// CancelMatchmakingNoResponse's Delay PM@52622.
const CANCEL_NO_RESPONSE_S: f64 = 80.0;

// ---------- the players ----------

/// A player of RematchPlayerData with the widget index MapPlayersToWidgets gives it and its selections.
#[derive(Clone, Debug)]
struct Sel {
    /// The player's index in the set-up.
    player: usize,
    /// The Player Info it fills (-1 none: a spectator).
    widget: i32,
    character: Option<RosterEntry>,
    skin: String,
    locked: bool,
    /// bPerksLocked and the selection's Perks (the four slots, an empty one None).
    perks_locked: bool,
    perks: Vec<Option<String>>,
}

/// MapPlayersToWidgets(Players): self -> widget 0, a team-mate -> 2, enemies from 1 on (step 2 in 2v2); a bot's
/// selection is its row's fighter, or one of the ported ones for a row whose fighter the port does not have
/// (`random` rolls it).
#[cfg(test)]
fn build_sels(setup: &PreMatchSetup, roster: &[RosterEntry], random: &mut dyn FnMut() -> f64) -> Vec<Sel> {
    build_sels_keep(setup, roster, random, None)
}

/// MapPlayersToWidgets with the local selection to carry over (`keep`: the queue's found players, PM@114147).
/// A queue's found player names its pick; online the server resolved a bot's fighter to a ported one (no roll, which
/// would differ between pages).
fn build_sels_keep(
    setup: &PreMatchSetup,
    roster: &[RosterEntry],
    random: &mut dyn FnMut() -> f64,
    keep: Option<&Sel>,
) -> Vec<Sel> {
    let queue = setup.net.as_ref().is_some_and(|n| n.queue.is_some());
    let online_rematch = setup.net.as_ref().is_some_and(|n| n.queue.is_none());
    let mine = setup.players[setup.me].team;
    let big = is_big(setup);
    let have: Vec<&RosterEntry> = roster.iter().filter(|r| r.fighter.is_some()).collect();
    let mut next = 1;
    let mut out = Vec::new();
    for (i, player) in setup.players.iter().enumerate() {
        if i == setup.me
            && let Some(k) = keep
        {
            out.push(Sel {
                player: i,
                widget: 0,
                character: k.character.clone(),
                skin: k.skin.clone(),
                locked: k.locked,
                perks_locked: false,
                perks: Vec::new(),
            });
            continue;
        }
        let widget = if i == setup.me {
            0
        } else if player.team == SPECTATOR_TEAM || big {
            // (a big match's others: on the row of cards, no Player Info)
            -1
        } else if player.team == mine && setup.team_style != 2 {
            2
        } else {
            let w = next;
            next += if setup.team_style == 1 { 2 } else { 1 };
            w
        };
        // a bot's selection (botSelects): its row's fighter, or one of the ported ones
        let named = player.is_bot || (queue && i != setup.me);
        let roll = player.is_bot && !online_rematch;
        let entry = if named {
            have.iter().find(|r| r.fighter == player.character).map(|r| (*r).clone()).or_else(|| {
                if !roll || have.is_empty() {
                    return None;
                }
                let at = ((random() * have.len() as f64).floor() as usize).min(have.len() - 1);
                Some(have[at].clone())
            })
        } else {
            None
        };
        let skin = match &entry {
            Some(e) if e.fighter == player.character => player.skin.clone(),
            _ => String::new(),
        };
        out.push(Sel {
            player: i,
            widget,
            character: entry,
            skin,
            locked: false,
            perks_locked: false,
            perks: Vec::new(),
        });
    }
    out
}

/// A bot's perks: SimulatePerkUnlockSystem at level 8 over the character's recommended
/// perks (the signature at slot 0, the general ones in order at slots 1-3).
fn unlock_slots(signature: Option<String>, general: &[String]) -> Vec<Option<String>> {
    vec![signature, general.first().cloned(), general.get(1).cloned(), general.get(2).cloned()]
}

/// lobbyBotPerks(RECOMMENDED_PERKS, fighter). Deviation: the build's custom-lobby bots take none; a queue bot's, the
/// full unlock for the character it plays. Unverified: the table's IsEnabledInDevelopmentEnvironment filter
/// (GetRecommendedPerks @336) is not in the bundle: every recommended perk counts; the last signature wins (@427-553).
fn lobby_bot_perks(view: &MenuView, fighter: &str) -> Vec<Option<String>> {
    let rec = view.fighters().get(fighter).and_then(|f| f.perks.as_ref()).map(|p| p.recommended.clone());
    let mut signature = None;
    let mut general = Vec::new();
    for id in rec.unwrap_or_default() {
        if perk_data(view, Some(&id)).is_some_and(|p| p.info.category == 3) {
            signature = Some(id);
        } else {
            general.push(id);
        }
    }
    unlock_slots(signature, &general)
}

/// The dev view's set-up (?menu=UI_PreMatch): a 1v1 against a bot.
fn stand_in(cx: &Cx<'_>) -> PreMatchSetup {
    PreMatchSetup {
        players: vec![
            PreMatchPlayer {
                account_id: "local".into(),
                username: "Player".into(),
                team: 0,
                is_bot: false,
                ..PreMatchPlayer::default()
            },
            PreMatchPlayer {
                account_id: "bot-1".into(),
                username: String::new(),
                team: 1,
                is_bot: true,
                character: cx.view.fighters().keys().next().cloned(),
                ..PreMatchPlayer::default()
            },
        ],
        me: 0,
        team_style: 0,
        leader: true,
        map: cx.view.lab_map().map(|m| m.name),
        level: String::new(),
        set_score: None,
        arcade: None,
        net: None,
        solo: None,
        fighters: Vec::new(),
        repick: false,
    }
}

/// A canvas point's id: (a PerkInfo, its index 0-3). The ids are /^PerkInfo([1-4])$/i and /^CheckMark([1-4])$/.
fn point_id(id: &str) -> Option<(bool, usize)> {
    let (perk, rest) = if id.len() > 8 && id[..8].eq_ignore_ascii_case("PerkInfo") {
        (true, &id[8..])
    } else {
        (false, id.strip_prefix("CheckMark")?)
    };
    let n: usize = rest.parse().ok()?;
    if rest.len() == 1 && (1..=4).contains(&n) { Some((perk, n - 1)) } else { None }
}

fn point_key(perk: bool, i: usize) -> String {
    if perk { format!("PerkInfo{}", i + 1) } else { format!("CheckMark{}", i + 1) }
}

fn set_vis_all(cx: &mut Cx<'_>, names: &[&str], v: Vis) {
    for n in names {
        set_vis(cx, n, v);
    }
}

/// IsVisible(): the widget's own visibility.
fn shown(cx: &mut Cx<'_>, w: WidgetId) -> bool {
    !matches!(wd(cx, w).vis, Vis::Collapsed | Vis::Hidden)
}

/// UI_Interactor of a button child.
fn interactor_of(cx: &Cx<'_>, w: WidgetId) -> WidgetId {
    cx.view.tree().find_in(w, "UI_Interactor")
}

/// UI_PreMatch.
#[derive(Debug)]
pub struct PreMatch {
    pub state: i32,
    setup: PreMatchSetup,
    sels: Vec<Sel>,
    /// CanBack?: true on the custom game path.
    can_back: bool,
    rematch_time: f64,
    /// The confirmed custom pick, only while this queue's backup grid or skin selector is up.
    pending_primary: Option<NetPick>,
    /// If this match uses the backup, leave the primary as the next queue's initial focus.
    used_backup: bool,
    previewed: Option<RosterEntry>,
    /// The selector's last valid previewed character (a fighter the port has).
    last_valid: Option<RosterEntry>,
    previewed_skin: String,
    /// The last valid previewed skin, with `last_valid` (an invalid pick falls back to both).
    last_valid_skin: String,
    all_characters_chosen: bool,
    found_once: bool,
    ready_once: bool,
    kicked: bool,
    /// The Delay(0.25) of VO_Clickable's OnClick PM@114939 is running, and the preview widget it was clicked on.
    click_vo_pending: bool,
    click_vo_widget: i32,
    diamond_once: bool,
    grid_bound: bool,
    /// UI_GridItemList's per-player flags, kept here: the port's list has the Lab's paths only.
    grid_enabled: bool,
    grid_interactable: bool,
    grid_has_focused: bool,
    shadow_start: f64,
    /// The level's world points by id (CheckMark1..4, PerkInfo1..4) and their projections the program last gave.
    points: HashMap<String, [f64; 3]>,
    projection: HashMap<String, Option<[f64; 2]>>,
    /// The banners' nametag widgets (WBP_3dText) by preview slot: the widget and its index among the view's world
    /// widgets.
    plates: Vec<(WidgetId, usize)>,
    /// PlayersFound was sent (the level hides PartnerNameplate_PM there, PreMatch @27058).
    players_found: bool,
    checkmarks_dirty: bool,
    perks_dirty: bool,
    all_perks_selected: bool,
    /// ShowPerksNow's fade in of the header (PM@65284): its start time.
    header_fade_start: f64,
    equipper_bound: bool,
    /// The ally preview's perk clicked, and its tile, until D_ALLY_PICK equips it.
    ally_pick: Option<(Perk, WidgetId)>,
    /// Which of the loadouts (P0-P3, the ally preview) were used.
    loadout_built: [bool; 5],
    backstop_pending: bool,
    nav: Option<WidgetId>,
    social: Option<WidgetId>,
    frame_offset: [f64; 2],
    /// A level is behind the screen (SceneCmds are taken): its sequences time the face-off and the clash. Off, the
    /// screen runs the decoded times itself.
    level: bool,
    exit: Option<Exit>,
    calls: Vec<PreMatchCall>,
    /// The picture owners held for the perk page and the cards.
    held: Vec<String>,
    /// The queue's: MatchFound, RequestedMatchmakingCancel, the matchmaking handler's MatchmakingStartTime (PM@66969)
    /// and CancelMatchmakingTimerHandle (a count: a timer whose count moved is cleared).
    match_found: bool,
    requested_cancel: bool,
    matchmaking_start: f64,
    cancel_timer: u32,
    /// The queue's match.start perks by slot, held until state 6 (PreMatch.allPlayersLockedPerks).
    start_perks: Option<Vec<Vec<String>>>,
    map_reveal_bound: bool,
    /// (the port's own big matches) The row of cards past four players, made at the face-off.
    cards: Option<CardRow>,
    /// (the port's own big matches) The map's reveal under the cards (MatchReady): its start time.
    reveal_start: f64,
    /// (the port's own big matches) The cards' entrance (`CardRow::enter`): its start time.
    enter_start: f64,
}

impl PreMatch {
    /// The controller of UI_PreMatch.
    pub fn make(_cx: &mut Cx<'_>) -> Box<dyn Controller> {
        Box::new(PreMatch {
            state: IDLE,
            setup: PreMatchSetup::default(),
            sels: Vec::new(),
            can_back: true,
            rematch_time: 0.0,
            pending_primary: None,
            used_backup: false,
            previewed: None,
            last_valid: None,
            previewed_skin: String::new(),
            last_valid_skin: String::new(),
            all_characters_chosen: false,
            found_once: false,
            ready_once: false,
            kicked: false,
            click_vo_pending: false,
            click_vo_widget: 0,
            diamond_once: false,
            grid_bound: false,
            grid_enabled: false,
            grid_interactable: true,
            grid_has_focused: false,
            shadow_start: -1.0,
            points: HashMap::new(),
            projection: HashMap::new(),
            plates: Vec::new(),
            players_found: false,
            checkmarks_dirty: false,
            perks_dirty: false,
            all_perks_selected: false,
            header_fade_start: -1.0,
            reveal_start: -1.0,
            enter_start: -1.0,
            equipper_bound: false,
            ally_pick: None,
            loadout_built: [false; 5],
            backstop_pending: false,
            nav: None,
            social: None,
            frame_offset: [0.0, 0.0],
            level: true,
            exit: None,
            calls: Vec::new(),
            held: Vec::new(),
            match_found: false,
            requested_cancel: false,
            matchmaking_start: 0.0,
            cancel_timer: 0,
            start_perks: None,
            map_reveal_bound: false,
            cards: None,
        })
    }

    // ---------- what the screen's glue calls ----------

    /// A level is behind the screen (true: its transition goes out as `SceneCmd::Sequence(SeqCmd::Transition)` and
    /// its sequences call `sequence_event` / `transition_complete`); false: the screen's timed fallback, as when the
    /// level's scene failed.
    pub fn set_level(&mut self, level: bool) {
        self.level = level;
    }

    /// BPI_SendWorldLocation(id, Location) PM@100347 / PM@100567-100984: the world point is kept and projected at
    /// each place the widget uses it (`set_projection`). Unverified: without the scene no location arrives and the
    /// plates keep their tree slots.
    pub fn send_world_location(&mut self, id: &str, at: [f64; 3]) {
        let Some((perk, i)) = point_id(id) else { return };
        self.points.insert(point_key(perk, i), at);
        if perk {
            self.perks_dirty = true;
        } else {
            self.checkmarks_dirty = true;
        }
    }

    /// The point `id` as the program projected it now: canvas units of the 2560 x 1440 box, None off the screen.
    pub fn set_projection(&mut self, id: &str, at: Option<[f64; 2]>) {
        let Some((perk, i)) = point_id(id) else { return };
        self.projection.insert(point_key(perk, i), at);
    }

    /// The nametag widget of each preview slot (BP_Banner_PM NametagWidget, Space Screen, draw size 370 x 100), made
    /// with the level's banners: the player's name (WBP_3dText SetName T3D @15-310: PlayerName, then the founder
    /// treatment) and, on a 1v1 / 2v2 banner of Player3 or Player4 (Set User Data: neither Player1 nor Player2),
    /// FlipIcons. Deviation: FlipIcons (WBP_3dText @524) is not applied: the icons keep their order.
    fn set_plates(&mut self, cx: &mut Cx<'_>, names: &[String]) {
        if self.plates.is_empty() {
            for _ in 0..names.len() {
                let w = MenuView::create(cx, "WBP_3dText");
                let i = MenuView::add_world_widget(cx, w);
                cx.view.world[i].size = Some([370.0, 100.0]);
                self.plates.push((w, i));
            }
        }
        for (slot, name) in names.iter().enumerate() {
            let (w, _) = self.plates[slot];
            let label = cx.view.tree().find_in(w, "PlayerName");
            wd(cx, label).text = name.clone();
            apply_founder_name_treatment(cx, label);
        }
    }

    /// Whether PlayersFound was sent to the level (the partner nameplate hides there, PreMatch @27058).
    pub fn players_found_sent(&self) -> bool {
        self.players_found
    }

    /// The plates' world widget indices by preview slot, for the program to place.
    pub fn plate_widgets(&self) -> Vec<usize> {
        self.plates.iter().map(|p| p.1).collect()
    }

    /// The preview slot (banner) of each player of the set-up by its index there, the found match's on a queue
    /// (None: a spectator), and this player's index; None before MapPlayersToWidgets ran.
    pub fn preview_slots(&self) -> Option<(Vec<Option<usize>>, usize)> {
        if self.sels.is_empty() {
            return None;
        }
        let mut slots = vec![None; self.setup.players.len()];
        for s in self.sels.iter().filter(|s| (0..=3).contains(&s.widget)) {
            if let Some(v) = slots.get_mut(s.player) {
                *v = Some(self.preview_index(s.widget));
            }
        }
        Some((slots, self.setup.me))
    }

    /// The points the level sent, for the program to project.
    pub fn world_points(&self) -> Vec<(String, [f64; 3])> {
        let mut v: Vec<(String, [f64; 3])> = self.points.iter().map(|(k, p)| (k.clone(), *p)).collect();
        v.sort_by(|a, b| a.0.cmp(&b.0));
        v
    }

    /// The screen's end, once it has one (taken).
    pub fn take_exit(&mut self) -> Option<Exit> {
        self.exit.take()
    }

    /// The calls into the voices and the announcer, in order (taken).
    pub fn take_calls(&mut self) -> Vec<PreMatchCall> {
        std::mem::take(&mut self.calls)
    }

    // ---------- the tree ----------

    fn state_info(cx: &Cx<'_>) -> WidgetId {
        find(cx, "UI_PM_StateInfo")
    }
    fn grid(cx: &Cx<'_>) -> WidgetId {
        find(cx, "CharacterGrid")
    }
    fn confirm_w(cx: &Cx<'_>) -> WidgetId {
        find(cx, "UI_PM_ConfirmP0")
    }
    fn skin_selector_w(cx: &Cx<'_>) -> WidgetId {
        find(cx, "UI_PM_SkinSelectorP0")
    }
    fn mode_label_w(cx: &Cx<'_>) -> WidgetId {
        find(cx, "UI_PM_ModeLabel")
    }
    fn back_to_lobby_w(cx: &Cx<'_>) -> WidgetId {
        find(cx, "Btn_BackToCustomLobby")
    }
    fn player_info_w(cx: &Cx<'_>, i: usize) -> WidgetId {
        find(cx, &format!("UI_PM_PlayerInfo_{i}"))
    }
    fn cancel_button_w(cx: &Cx<'_>) -> WidgetId {
        find(cx, "CancelMM_Ghost")
    }
    fn wait_in_lab_w(cx: &Cx<'_>) -> WidgetId {
        find(cx, "Button_WaitInLab")
    }

    fn me(&self) -> &Sel {
        &self.sels[self.setup.me]
    }

    fn me_mut(&mut self) -> &mut Sel {
        let at = self.setup.me;
        &mut self.sels[at]
    }

    /// (the port's own) The solo layout of a single-player mode (`PreMatchSetup::solo`).
    fn solo(&self) -> bool {
        self.setup.solo.is_some()
    }

    fn is_me(&self, i: usize) -> bool {
        i == self.setup.me
    }

    /// a rematch's 45 s formula.
    /// "Is Arcade Rematch?" (fn @46-129): IsArcadeModeActive (PreMatchSetup.arcade) and bIsRematch (its rematch).
    fn arcade_rematch(&self) -> bool {
        self.setup.arcade.as_ref().is_some_and(|r| r.rematch)
    }

    /// A state's time limit: the rematch's 45 s formula, a queue's 0 (PM@46473 / PM@43221 not a rematch).
    fn time_left(&self, cx: &Cx<'_>) -> f64 {
        if self.queue() {
            return 0.0;
        }
        (45.0 - (cx.now() - self.rematch_time)).trunc()
    }

    /// The queue's path (PreMatchSetup.queue).
    fn queue(&self) -> bool {
        self.setup.net.as_ref().is_some_and(|n| n.queue.is_some())
    }

    /// A custom lobby's start, a shared pick or a queue set's rematch.
    fn online_rematch(&self) -> bool {
        self.setup.net.as_ref().is_some_and(|n| n.queue.is_none())
    }

    /// The server rules the locks: the queue's path, or the rematch path online.
    fn server(&self) -> bool {
        self.setup.net.is_some()
    }

    fn party_role(&self) -> Option<PartyRole> {
        self.setup.net.as_ref().and_then(|n| n.queue.as_ref()).and_then(|q| q.party)
    }

    /// A hook of the online paths (the program answers it; an offline screen has none).
    fn hook(&self, cx: &mut Cx<'_>, cmd: PreMatchCmd) {
        if self.server() {
            cx.online(OnlineCmd::PreMatch(cmd));
        }
    }

    /// MatchmakingHandler.bIsMatchmaking (PM@4676, PM@15790, PM@110554).
    fn is_matchmaking(cx: &Cx<'_>) -> bool {
        cx.view.session.online.pre_match.as_ref().is_some_and(|p| p.searching)
    }

    fn net_pick(c: &RosterEntry, skin: &str) -> Option<NetPick> {
        c.fighter.clone().map(|character| NetPick { character, skin: skin.to_string() })
    }

    /// The perk page (UI_Perks_Equipper_P0), its events bound at its first use.
    fn equipper(&mut self, cx: &mut Cx<'_>) -> WidgetId {
        let eq = find(cx, "UI_Perks_Equipper_P0");
        if !self.equipper_bound {
            self.equipper_bound = true;
            let me = cx.w;
            cx.visit::<PerksEquipper, _>(eq, |e, _| {
                // (the port's own) the local player's loadout is kept on this machine (perks.rs remembered_perks)
                e.remember = true;
                // InitEventBindings: PerksSavedEvent -> OnPerksLocked PM@65992
                e.perks_saved_event.add(Handler { owner: me, id: H_EQ_SAVED });
                e.entered_event.add(Handler { owner: me, id: H_EQ_ENTERED });
                e.exited_event.add(Handler { owner: me, id: H_EQ_EXITED });
                e.perk_equipped_event.add(Handler { owner: me, id: H_EQ_PERK });
                e.cleared_event.add(Handler { owner: me, id: H_EQ_CLEARED });
            });
            self.apply_equipper_props(cx);
        }
        eq
    }

    /// Loadout `i` (0-3) or the ally preview (4), used from here on.
    fn loadout(&mut self, cx: &mut Cx<'_>, i: usize) -> WidgetId {
        let lo = find(cx, if i < 4 { LOADOUTS[i] } else { ALLY_PREVIEW });
        if i == 4 && !self.loadout_built[i] {
            let me = cx.w;
            cx.visit::<PerksLoadout, _>(lo, |l, _| {
                l.perk_selected_event.add(Handler { owner: me, id: H_ALLY_PICK });
            });
        }
        self.loadout_built[i] = true;
        if i == 0 {
            cx.visit::<PerksLoadout, _>(lo, |l, _| l.remember = true);
        }
        lo
    }

    /// The used loadouts (P0-P3, the ally preview).
    fn built_loadouts(&self, cx: &Cx<'_>) -> Vec<WidgetId> {
        (0..5)
            .filter(|&i| self.loadout_built[i])
            .map(|i| find(cx, if i < 4 { LOADOUTS[i] } else { ALLY_PREVIEW }))
            .collect()
    }

    /// The ally's Sel in 2v2 (None: a side of one, `Layout`).
    fn ally(&self) -> Option<usize> {
        if self.setup.team_style == 1 { self.sels.iter().position(|s| s.widget == 2) } else { None }
    }

    /// The Player Infos the players fill (a 2v2 side of one, `Layout`).
    fn layout(&self) -> Layout {
        Layout { big: self.big(), ..Layout::of(self.setup.team_style, &self.sels) }
    }

    /// (the port's own) More players than the scene has points: the row of cards (`card_row`).
    fn big(&self) -> bool {
        is_big(&self.setup)
    }

    // ---------- the hooks ----------

    /// game mode BPI_GetPreviewActor(preview).BPI_ChangeFighter(Skin, TeamIndex, false) PM@67281 (UpdateFighterPreview).
    fn change_fighter(&self, cx: &mut Cx<'_>, preview: usize, c: &RosterEntry, skin: &str, team: u8) {
        cx.scene(SceneCmd::Preview { slot: preview, spec: spec_of(c, skin, team) });
    }

    /// BPI_PreMatchTransition(name): the level's, when one is behind the screen.
    fn transition_hook(&self, cx: &mut Cx<'_>, name: &str) {
        if self.level {
            cx.scene(SceneCmd::Sequence(SeqCmd::Transition(name.to_string())));
        }
    }

    fn team_of(&self, s: &Sel) -> u8 {
        self.setup.players[s.player].team
    }

    // ---------- OnInitialized and Construct ----------

    /// OnInitialized PM@57701 -> InitEventBindings PM@59372-60162 (the events the screen binds).
    fn bind_events(&mut self, cx: &mut Cx<'_>) {
        let me = cx.w;
        let h = |id| Handler { owner: me, id };
        let si = Self::state_info(cx);
        cx.visit::<PMStateInfo, _>(si, |s, _| s.on_time_expired.add(h(H_TIME_EXPIRED)));
        if self.queue() {
            let b = cx.view.tree().find_in(si, "Button_ChangeQueue");
            cx.visit::<ButtonSecondary, _>(b, |b, _| b.on_click.add(h(H_POOL)));
        }
        let grid = Self::grid(cx);
        cx.visit::<GridItemList, _>(grid, |g, _| {
            g.focused_event.add(h(H_GRID_FOCUSED));
            g.selected_event.add(h(H_GRID_SELECTED));
            g.populated_event.add(h(H_GRID_POPULATED));
        });
        let ss = Self::skin_selector_w(cx);
        cx.visit::<PMSkinSelector, _>(ss, |s, _| {
            s.skin_focused_event.add(h(H_SKIN_FOCUSED));
            s.skin_selected_event.add(h(H_SKIN_SELECTED));
        });
        let c = Self::confirm_w(cx);
        cx.visit::<PMConfirm, _>(c, |c, _| c.click_event.add(h(H_CONFIRM)));
        let b = Self::back_to_lobby_w(cx);
        cx.visit::<ButtonSecondary, _>(b, |b, _| b.on_click.add(h(H_BACK_TO_LOBBY)));
        // Button_WaitInLab OnClick PM@115633: no state test, no sound
        let wait = Self::wait_in_lab_w(cx);
        cx.visit::<ButtonMain, _>(wait, |b, _| b.on_click.add(h(H_WAIT_LAB)));
        let ep = find(cx, "EditPerksP0");
        cx.visit::<PMEditPerks, _>(ep, |e, _| e.click_event.add(h(H_EDIT_PERKS)));
        let ml = find(cx, "ShowMoveListP0");
        cx.visit::<PMEditEmotes, _>(ml, |e, _| e.click_event.add(h(H_MOVE_LIST)));
        let cm = Self::cancel_button_w(cx);
        cx.visit::<ButtonSecondary, _>(cm, |b, _| b.on_click.add(h(H_CANCEL_MM)));
        // VO_Clickable OnClick PM@114784
        let vo = find(cx, "VO_Clickable");
        bind(cx, vo, |s| &mut s.on_click, H_CLICKABLE);
        // VO_Clickable OnFocus / OnUnfocus PM@117915 / PM@117963
        bind(cx, vo, |s| &mut s.on_focus, H_CLICKABLE_FOCUS);
        bind(cx, vo, |s| &mut s.on_unfocus, H_CLICKABLE_UNFOCUS);
        let m = &mut cx.view.manager;
        m.on_submit2.add(h(H_SUBMIT2));
        m.on_submit3.add(h(H_SUBMIT3));
        m.on_cancel.add(h(H_CANCEL));
    }

    /// Deviation: the screen fills the window at any aspect ratio: the 2560x1440 SizeBox_2 under its ScaleBox.
    fn fill(&mut self, cx: &mut Cx<'_>) {
        let sbox = find(cx, "SizeBox_2");
        fill_page(cx, sbox);
        let [dx, dy] = page_frame_offset(cx);
        // the ally preview is laid out in the tree and moved by ShiftAllyPerkPosition's margin track, which writes its
        // offsets each frame: its render translation carries the band's offset instead
        let ally = find(cx, ALLY_PREVIEW);
        wd(cx, ally).transform.translation = [dx, -dy];
        if dx == self.frame_offset[0] && dy == self.frame_offset[1] {
            return;
        }
        self.frame_offset = [dx, dy];
        self.apply_player_info_locations(cx);
        self.apply_perk_locations(cx);
    }

    /// Init chain PM@9541 after Construct's Delay(0.2) PM@22555.
    fn init(&mut self, cx: &mut Cx<'_>) {
        // FindOrCreateGlobalNavAndSocialPanel(true, not bIsRematch) PM@22652
        let queue = self.queue();
        self.find_or_create_global_nav_and_social_panel(cx, true, queue);
        // PM@13983: bIsCustomGame AND the leader: the leader's early SetState(1) PM@14774 and the Back to Lobby button
        // PM@15010 / PM@15099. The arcade is no custom game (LaunchCoopVsAILobby MH@10780 sets bIsCustomGame false).
        let custom_leader = self.setup.leader && self.setup.arcade.is_none();
        if custom_leader {
            self.find_or_create_global_nav_and_social_panel(cx, true, true);
            self.set_state(cx, CHOOSING_CHARACTER);
        }
        let b = Self::back_to_lobby_w(cx);
        wd(cx, b).vis = if custom_leader { Vis::Visible } else { Vis::Collapsed };
        let bi = interactor_of(cx, b);
        set_interactable(cx, bi, custom_leader);
        // PM@12511 Player Infos reset; PM@11922 MapPlayersToWidgets(RematchPlayerData, false)
        for i in 0..4 {
            let pi = Self::player_info_w(cx, i);
            cx.visit::<PMPlayerInfo, _>(pi, |p, cx| {
                p.set_player_info(cx, "", "");
                p.set_character(cx, None);
            });
            // PM@13217 Overlay_0.SetRenderOpacity(0): a plate shows only when ForceShowDiamond plays ShowAnim
            let ov = cx.view.tree().find_in(pi, "Overlay_0");
            wd(cx, ov).opacity = 0.0;
        }
        self.map_players_to_widgets(cx, false);
        self.update_header_layout(cx);
        // PM@15437, then PM@16104 / PM@16531: the announcer's intro, skipped in the arcade (PM@15790-16090)
        // (the arcade's screens read the run again, not the round the last match played)
        let arcade = self.setup.arcade.is_some();
        if arcade {
            cx.view.session.arcade.drop_round();
        }
        // (the return from the Lab: the count-up goes on from the handler's MatchmakingStartTime, PM@41115)
        if let Some(r) = self.setup.net.as_ref().and_then(|n| n.queue.as_ref()).and_then(|q| q.resume.as_ref()) {
            self.matchmaking_start = r.start;
        }
        self.set_state(cx, LOADING);
        cx.sink.set_state("state_gameflow", "state_gameflow_characterselect");
        if !Self::is_matchmaking(cx) && !arcade {
            self.calls.push(PreMatchCall::Announcer(AnnouncerLine::Intro));
        }
        self.bot_selects(cx);
        // (the port's) the screen has its players: an online session's messages can reach it
        self.hook(cx, PreMatchCmd::ScreenUp);
    }

    /// The level's AICharacterSelector of each bot: the native OnCharacterSelectionNeeded @819 takes Array_Random of
    /// the class's 12 CharacterData and MakeCharacterSelection @997; OnSelectionAILoaded: Delay(0.2) @1017 ->
    /// LockInCharacter @81; OnSkinSelectionNeeded @1072: MakeSkinSelection @285, Delay(0.2) @304 -> LockInSkin @92.
    /// Unverified: when the three native events fire is not decoded: read as at the screen's init, one after the
    /// other with no time between (0.4 s to the locked skin). Whether a lobby row's bot keeps the row's character and
    /// skin or takes the selector's random one is native too: the port keeps the row's (the match plays what the
    /// lobby shows), and rolls among the ported fighters only for a row whose fighter the port does not have.
    fn bot_selects(&mut self, cx: &mut Cx<'_>) {
        // online the server locks the bots (a team-mate's lock comes as pm.locked, the rest with pm.all)
        if self.online_rematch() {
            return;
        }
        let me = cx.w;
        for (i, s) in self.sels.iter().enumerate() {
            let p = &self.setup.players[s.player];
            if !p.is_bot || p.team == SPECTATOR_TEAM || s.character.as_ref().and_then(|c| c.fighter.as_ref()).is_none()
            {
                continue;
            }
            cx.view.delay(0.2, Handler { owner: me, id: D_BOT_LOCK_A + i as u32 });
        }
    }

    /// MapPlayersToWidgets(Players, ShowEnemySelections?): an enemy's character only with ShowEnemySelections.
    fn map_players_to_widgets(&mut self, cx: &mut Cx<'_>, show_enemies: bool) {
        self.map_players_keep(cx, show_enemies, None);
    }

    /// MapPlayersToWidgets with the local selection to carry over (the queue's found players, PM@114147).
    fn map_players_keep(&mut self, cx: &mut Cx<'_>, show_enemies: bool, keep: Option<Sel>) {
        if self.sels.is_empty() {
            // A queue's remote picks may be custom fighters. Keep offline bot rolls on the beta roster.
            let roster = if self.queue() { self.selectable(cx) } else { cx.view.roster().to_vec() };
            let mut random = || cx.view.manager.random();
            self.sels = build_sels_keep(&self.setup, &roster, &mut random, keep.as_ref());
        }
        let style = i32::from(self.setup.team_style);
        for (i, s) in self.sels.clone().into_iter().enumerate() {
            if !(0..=3).contains(&s.widget) {
                continue;
            }
            let pi = Self::player_info_w(cx, s.widget as usize);
            let p = self.setup.players[s.player].clone();
            let enemy = s.widget != 0 && s.widget != 2;
            let badges = self.badges_of(cx, i);
            cx.visit::<PMPlayerInfo, _>(pi, |info, cx| {
                info.team_style = style;
                info.set_player_info(cx, &p.account_id, &p.username);
                if !enemy || show_enemies {
                    info.set_character(cx, s.character.as_ref());
                }
                info.set_stat_badge_info(cx, &badges);
            });
        }
    }

    /// The stat badges MapPlayersToWidgets gives a plate (CharacterSelectPlayerData StatTracker*Slug / Count): a
    /// bot's as its cosmetics were drawn; the local player's own (its preferences and its counts); none for another
    /// player. Deviation (the port's solo layout, `PreMatchSetup::solo`): none at all; the build's 1v1 gives each
    /// plate its badges, which alone, with no banner under them, would float over the fighter.
    fn badges_of(&self, cx: &mut Cx<'_>, at: usize) -> Vec<BadgeRef> {
        if self.solo() {
            return Vec::new();
        }
        let p = &self.setup.players[self.sels[at].player];
        if let Some(c) = &p.net_cosmetics {
            return c.badges.iter().map(|b| BadgeRef { slug: b.slug.clone(), count: f64::from(b.count) }).collect();
        }
        if let Some(c) = &p.cosmetics {
            return c.badges.clone();
        }
        if !self.is_me(at) {
            return Vec::new();
        }
        let bundle = cx.view.bundle.clone();
        let Some(menu) = bundle.menu.as_ref() else { return Vec::new() };
        let hydra = &cx.prefs.hydra;
        // (the stats file is read only for a badge equipped)
        if hydra.stat_trackers.iter().all(|r| r.slug.is_empty()) {
            return local_badges(hydra, &menu.cosmetics, &mut |_| 0.0);
        }
        let stats = &mut cx.view.session.stats;
        let trackers = stats.data().trackers.clone();
        let hard = stats.arcade().hard_completions;
        local_badges(hydra, &menu.cosmetics, &mut |e| stat_tracker_count(e, &menu.cosmetics, &trackers, hard))
    }

    /// UpdateHeaderLayout PM@74964. Deviation (the port's solo layout): Player Info 1, the 1v1 opponent's, is
    /// Collapsed too; the build shows 0 and 1 in every 1v1. Deviation (a 2v2 side of one, `Layout`): the Player Info
    /// no player fills is Collapsed; the build shows all four in every 2v2.
    fn update_header_layout(&self, cx: &mut Cx<'_>) {
        let solo = self.setup.team_style == 0;
        let layout = self.layout();
        for i in 0..2 {
            let pi = Self::player_info_w(cx, i);
            wd(cx, pi).vis = if (i == 1 && self.solo()) || layout.absent(i) { Vis::Collapsed } else { Vis::Visible };
        }
        for i in 2..4 {
            let pi = Self::player_info_w(cx, i);
            wd(cx, pi).vis = if solo || layout.absent(i) { Vis::Collapsed } else { Vis::Visible };
        }
        if solo {
            set_vis(cx, "playerInfoSoloSpacer", Vis::Visible);
        } else {
            set_vis(cx, "playerInfoTeamSpacer", Vis::Visible);
            set_vis(cx, "playerInfoSoloSpacer", Vis::Collapsed);
        }
    }

    /// PlayerIndexToPreviewIndex: the 1v1 opponent uses the fourth preview slot (and a 2v2 side of one, `Layout`).
    fn preview_index(&self, widget: i32) -> usize {
        self.layout().preview_index(widget)
    }

    /// HideAllWidgets PM@61072 -> PM@32932.
    fn hide_all_widgets(&self, cx: &mut Cx<'_>, except: &[&str]) {
        for n in HIDE_LIST {
            if !except.contains(&n) {
                set_vis(cx, n, Vis::Collapsed);
            }
        }
    }

    // ---------- SetState ----------

    /// SetState PM@57128.
    pub fn set_state(&mut self, cx: &mut Cx<'_>, next: i32) {
        if next == self.state {
            return;
        }
        self.show_state(cx, next);
    }

    /// Back from the backup grid returns to a different roster in the same state.
    fn show_state(&mut self, cx: &mut Cx<'_>, next: i32) {
        self.state = next;
        Manager::unfocus_all(cx, 0);
        self.hide_all_widgets(cx, hide_except(next));
        if self.equipper_bound {
            self.apply_equipper_props(cx);
        }
        self.update_global_nav_exit_button(cx);
        self.update_input_labels(cx);
        self.apply_player_info_locations(cx);
        self.hide_wait_in_lab(cx);
        let si = Self::state_info(cx);
        cx.visit::<PMStateInfo, _>(si, |s, cx| {
            s.show_matchmaking_spinner(cx, false);
            s.update_match_info(cx);
        });
        self.enter_state(cx, next);
        self.update_confirm_button_state(cx);
        // PM@57603: a transition still up (the level's fade) goes on to the fade from black
        if cx.view.manager.is_transitioning() {
            Manager::transition(
                cx,
                TransitionParams { kind: 1, force: true, level_options: "Lobby".into(), ..TransitionParams::default() },
            );
        }
        let guid = cx.view.manager.new_guid();
        self.update_context(cx, &guid);
    }

    /// SetState's equipper flags: Cancel Will Confirm in the states before the perks (but 4), Ally Mode Allowed in
    /// 2v2 (Deviation: not for a side of one, `Layout`: there is no ally).
    fn apply_equipper_props(&self, cx: &mut Cx<'_>) {
        let eq = find(cx, "UI_Perks_Equipper_P0");
        let s = self.state;
        let ally = self.setup.team_style == 1 && !self.layout().lone_own();
        let tree = cx.view.tree_mut();
        tree.set_prop(eq, "Cancel Will Confirm", json!(s <= CONFIRMING_CHARACTER || s == MATCHMAKING));
        tree.set_prop(eq, "Ally Mode Allowed", json!(ally));
    }

    /// The state switch PM@34417.
    fn enter_state(&mut self, cx: &mut Cx<'_>, state: i32) {
        let me = cx.w;
        let si = Self::state_info(cx);
        match state {
            LOADING => {
                // PM@49633: Delay(1.5, the arcade's 0.1 PM@49770) -> the arcade's ShowArcadeLabelHeader PM@7105 and its
                // rematch PM@7142 (arcade_rematch_entry), else PM@7478: OnCharacterFocused(previewed or last chosen,
                // 0), SetState(1) PM@7701, and in arcade SetupArcadeRivals PM@7757
                cx.visit::<PMStateInfo, _>(si, |s, cx| s.set_info(cx, "", 0.0, false, 10.0, false, ""));
                let wait = if self.setup.arcade.is_some() { ARCADE_LOADING_S } else { LOADING_S };
                cx.view.delay(wait, Handler { owner: me, id: D_LOADING });
            }
            CHOOSING_CHARACTER => {
                // PM@49543 -> PM@97188 -> PM@79490: the 45 s clock starts at the first entry PM@78057; the next map
                // PM@76314; the header PM@76582; the grid PM@77367 (populated at every entry).
                // Deviation (the port's cut of the home's banners): DoubleRewardContainer Collapsed (HitTestInvisible
                // in the build, PM@49594), its three designer banners drawn over one another as on the home.
                set_vis(cx, "DoubleRewardContainer", Vis::Collapsed);
                if self.rematch_time.abs() < 1e-6 {
                    self.rematch_time = cx.now();
                }
                let map = self.setup.map.as_deref().and_then(|m| cx.view.map(m));
                if let Some(map) = map {
                    let (name, exp) = (map.data.display_name.clone(), MapTag::of(&map.data));
                    cx.visit::<PMStateInfo, _>(si, |s, cx| s.set_map_name(cx, &name, exp));
                    self.transition_hook(cx, &map.data.level);
                }
                // (a queue: the flow row "Default", and no map before the match is found)
                let row = if self.queue() { ROW_DEFAULT } else { ROW_REMATCH };
                cx.visit::<PMStateInfo, _>(si, |s, cx| {
                    s.display_timer = row.display_timer;
                    if self.pending_primary.is_some() {
                        s.set_info(cx, custom_text::CHOOSE_BACKUP, 0.0, false, 10.0, false, custom_text::BACKUP_HINT);
                    } else {
                        s.set_info_struct(cx, &row);
                    }
                });
                self.grid_bound = true;
                let roster: Vec<TileData> = self.selectable(cx).into_iter().map(TileData::Roster).collect();
                let grid = Self::grid(cx);
                cx.visit::<GridItemList, _>(grid, |g, cx| {
                    g.taller = 0.3;
                    g.populate(cx, roster);
                });
                wd(cx, grid).vis = Vis::SelfHitTestInvisible;
                self.set_grid_interactable(cx, true);
            }
            CHOOSING_SKIN => {
                // PM@46473: header PM@47304 ("" in arcade, PM@47175), Wwise PM@47870, the page's widgets
                // PM@48166-48394
                let left = self.time_left(cx);
                let (header, hint) = if self.pending_primary.is_some() {
                    (custom_text::CHOOSE_BACKUP.to_string(), custom_text::BACKUP_HINT)
                } else {
                    let header = if self.setup.arcade.is_some() { "" } else { cx.view.game_text(TEXT_SELECT_FIGHTER) };
                    let custom = self.queue()
                        && self
                            .previewed
                            .as_ref()
                            .and_then(|c| c.fighter.as_deref())
                            .is_some_and(mvs_data::is_package_key);
                    (header.to_string(), if custom { custom_text::SHARED_PICK } else { "" })
                };
                cx.visit::<PMStateInfo, _>(si, |s, cx| s.set_info(cx, &header, left, false, 10.0, false, hint));
                cx.post("ui_characterselect_confirm");
                set_vis_all(
                    cx,
                    &[
                        "UI_PM_ConfirmP0",
                        "UI_PM_SkinSelectorP0",
                        "EditPerksP0",
                        "ShowMoveListP0",
                        "UI_PM_Cosmetics",
                        "UI_PM_BoostInfo",
                    ],
                    Vis::Visible,
                );
                set_vis(cx, "UI_RestedXPBar", Vis::SelfHitTestInvisible);
                // (the claim button's label and visibility follow the unclaimed rewards PM@48826-49453: none offline)
                set_vis(cx, "buttonClaim", Vis::Collapsed);
                self.layout_character_infos(cx);
            }
            // PM@44873: no SetState(3) call exists in the class
            CONFIRMING_CHARACTER => {}
            CHARACTER_CONFIRMED => {
                // PM@43221 (a rematch): the header PM@44389; the arcade's "" (PM@43811), after
                // ArcadeSetLockedCharacter PM@43743 and SetupArcadeRivals PM@43311
                if self.setup.arcade.is_some() {
                    self.arcade_locked(cx);
                    cx.visit::<PMStateInfo, _>(si, |s, cx| s.set_info(cx, "", 0.0, false, 10.0, false, ""));
                } else if self.solo() {
                    // Deviation (the port's solo layout): no "Waiting for Other Players": there are none
                    cx.visit::<PMStateInfo, _>(si, |s, cx| s.set_info(cx, "", 0.0, false, 10.0, false, ""));
                } else if self.queue() {
                    // a queue's: no time, no spinner
                    let t = cx.view.game_text(TEXT_WAITING_PARTY).to_string();
                    cx.visit::<PMStateInfo, _>(si, |s, cx| s.set_info(cx, &t, 0.0, false, 10.0, false, ""));
                } else {
                    let left = self.time_left(cx);
                    let t = cx.view.game_text(TEXT_WAITING_OTHERS).to_string();
                    cx.visit::<PMStateInfo, _>(si, |s, cx| s.set_info(cx, &t, left, false, 10.0, false, ""));
                }
            }
            CHOOSING_PERKS => {
                // PM@40377: DismissModals, the notifications, GN_PerkSpacer Collapsed, the ally preview's Update
                // Character Info PM@40548
                Manager::dismiss_all_modals(cx);
                Manager::dismiss_all_notifications(cx);
                set_vis(cx, "GN_PerkSpacer", Vis::Collapsed);
                if let Some(a) = self.ally() {
                    let lo = self.loadout(cx, 4);
                    let locked = self.sels[a].perks_locked;
                    self.fill_loadout(cx, lo, a, locked);
                    cx.visit::<PerksLoadout, _>(lo, |l, cx| l.update_character_info(cx));
                }
                // a rematch PM@40666: ShowPerksNow at once; a queue PM@40681-40745: the map's reveal first, then ShowPerksNow
                // (MapRevealFinished). (The port's: a queue with no map data shows the perks at once.)
                let map = self.setup.map.as_deref().and_then(|m| cx.view.map(m));
                match map {
                    Some(map) if self.queue() => {
                        let me = cx.w;
                        if !self.map_reveal_bound {
                            self.map_reveal_bound = true;
                            cx.visit::<PMStateInfo, _>(si, |s, _| {
                                s.map_reveal_finished.add(Handler { owner: me, id: H_MAP_REVEAL });
                            });
                        }
                        let (name, exp, level) =
                            (map.data.display_name.clone(), MapTag::of(&map.data), map.data.level.clone());
                        cx.visit::<PMStateInfo, _>(si, |s, cx| s.set_map_name(cx, &name, exp));
                        self.transition_hook(cx, &level);
                    }
                    _ => self.show_perks_now(cx),
                }
                // (the port's: a queue's match.start that came before this state is applied now)
                if self.start_perks.is_some() {
                    let me = cx.w;
                    cx.view.delay(0.0, Handler { owner: me, id: D_START_PERKS });
                }
            }
            PERKS_CONFIRMED => {
                // (a big match: the row over the whole width again)
                if let Some(r) = &mut self.cards {
                    r.beside_page(cx, false);
                }
                // PM@39691: "Waiting for Other Players" (wrapped: not free for all), InputContainer Collapsed, the
                // local loadout's Enter, and in 2v2 the ally preview's Exit Ally Header and ShiftAllyPerkPosition
                let wrap = self.setup.team_style != 2 && !self.queue();
                // Deviation (the port's solo layout): no header: there are no others to wait for
                let t =
                    if self.solo() { String::new() } else { cx.view.game_text(TEXT_WAITING_OTHERS_PERKS).to_string() };
                cx.visit::<PMStateInfo, _>(si, |s, cx| s.set_state(cx, &t, wrap, ""));
                set_vis(cx, "InputContainer", Vis::Collapsed);
                self.refresh_loadout_stacks(cx);
                let lo = self.loadout(cx, 0);
                cx.visit::<PerksLoadout, _>(lo, |l, cx| l.enter(cx));
                // (a 2v2 side of one has no ally preview to move: `Layout`)
                if self.ally().is_some() {
                    let ally = self.loadout(cx, 4);
                    cx.visit::<PerksLoadout, _>(ally, |l, cx| l.exit_ally_header(cx));
                    cx.view.play(me, "ShiftAllyPerkPosition", false, 1.0);
                }
            }
            REVEALING_PERKS => {
                // PM@36437: the notifications, no spinner, "Revealing Perks" with no time, ui_menu_title_dropdown,
                // the others' loadouts' Enter PM@38819-39543, ApplyPerkLocations, then Delay(7.0, the arcade's 5.0)
                // PM@39585 -> SetState(9)
                Manager::dismiss_all_notifications(cx);
                let t = cx.view.game_text(TEXT_REVEALING_PERKS).to_string();
                cx.visit::<PMStateInfo, _>(si, |s, cx| {
                    s.show_matchmaking_spinner(cx, false);
                    s.set_info(cx, &t, 0.0, false, 10.0, false, "");
                });
                cx.post("ui_menu_title_dropdown");
                // Unverified: the others' perks reach their loadouts natively (OnPerksDetermined, not in the
                // pseudo); the port fills every other player's card here from the lock it has (a bot's).
                for i in 0..self.sels.len() {
                    let w = self.sels[i].widget;
                    if !self.is_me(i) && (1..=3).contains(&w) {
                        let lo = self.loadout(cx, w as usize);
                        self.fill_loadout(cx, lo, i, true);
                    }
                }
                // Refresh Loadout Stacks PM@37098 (2v2). Unverified: the build runs it before the reveal's other
                // branches; here after the fill above, which stands for the native OnPerksDetermined.
                self.refresh_loadout_stacks(cx);
                // (a big match: every other card of the row)
                let row: Vec<usize> =
                    self.cards.as_ref().map(|r| r.loadouts().into_iter().map(|x| x.0).collect()).unwrap_or_default();
                for a in row {
                    if !self.is_me(a) {
                        self.reveal_card(cx, a);
                    }
                }
                // (the port's solo layout: no other card to reveal; a 2v2 side of one: none for the missing player)
                let others = if self.solo() { Vec::new() } else { self.layout().revealed() };
                for i in others {
                    let lo = self.loadout(cx, i);
                    cx.visit::<PerksLoadout, _>(lo, |l, cx| l.enter(cx));
                }
                self.apply_perk_locations(cx);
                let wait = if self.setup.arcade.is_some() { ARCADE_REVEAL_S } else { REVEAL_S };
                cx.view.delay(wait, Handler { owner: me, id: D_REVEAL });
            }
            READY => self.ready(cx),
            // PM@36020
            IDLE => {
                let t = cx.view.game_text(TEXT_WAITING).to_string();
                cx.visit::<PMStateInfo, _>(si, |s, cx| s.set_info(cx, &t, 0.0, false, 10.0, false, ""));
            }
            STARTING_MATCHMAKING => {
                // PM@34958 (no header of its own: the last one stays, with the spinner)
                self.match_found = false;
                Manager::dismiss_all_notifications(cx);
                cx.visit::<PMStateInfo, _>(si, |s, cx| s.show_matchmaking_spinner(cx, true));
                self.transition_hook(cx, "Matchmaking");
                let cancel = Self::cancel_button_w(cx);
                wd(cx, cancel).vis = Vis::Visible;
                let t = cx.view.game_text(TEXT_PREPARING_MM).to_string();
                cx.visit::<ButtonSecondary, _>(cancel, |b, cx| b.set_label(cx, &t));
                let ci = interactor_of(cx, cancel);
                set_interactable(cx, ci, false);
                // Save Chosen Characters PM@35893
                if let Some(slug) = self.me().character.as_ref().map(|c| c.slug.clone()) {
                    set_last_chosen(cx.prefs, slug);
                }
                // Button_WaitInLab Visible PM@35907, no shimmer PM@35945
                let wait = Self::wait_in_lab_w(cx);
                wd(cx, wait).vis = Vis::Visible;
                cx.visit::<ButtonMain, _>(wait, |_, cx| ButtonMain::enable_shimmer(cx, false));
            }
            MATCHMAKING => {
                // PM@40809: the count-up from the start of matchmaking PM@41115, the spinner PM@41420, Cancel PM@41764
                let secs = (cx.now() - self.matchmaking_start).trunc();
                let t = cx.view.game_text(TEXT_MATCHMAKING).to_string();
                cx.visit::<PMStateInfo, _>(si, |s, cx| {
                    s.set_info(cx, &t, secs, true, 10.0, false, "");
                    s.show_matchmaking_spinner(cx, true);
                });
                let cancel = Self::cancel_button_w(cx);
                wd(cx, cancel).vis = Vis::Visible;
                let t = cx.view.game_text(TEXT_CANCEL_MM).to_string();
                cx.visit::<ButtonSecondary, _>(cancel, |b, cx| b.set_label(cx, &t));
                let ci = interactor_of(cx, cancel);
                set_interactable(cx, ci, true);
                set_vis(cx, "UI_PM_BoostInfo", Vis::Visible);
                // UI_PM_GameplayTips SelfHitTestInvisible PM@41993 and Show Next Tip PM@42031
                let tips = find(cx, "UI_PM_GameplayTips");
                wd(cx, tips).vis = Vis::SelfHitTestInvisible;
                cx.visit::<PMGameplayTips, _>(tips, |t, cx| t.show_next_tip(cx));
                // Button_WaitInLab PM@42107-42402: Visible, interactable, the shimmer on, TimeBetweenShines 1.5.
                // Not ported: the Player Infos' SetWaiting / SetStatus("Waiting...") (both draw nothing in the
                // build's tree).
                let wait = Self::wait_in_lab_w(cx);
                wd(cx, wait).vis = Vis::Visible;
                let wi = interactor_of(cx, wait);
                set_interactable(cx, wi, true);
                cx.visit::<ButtonMain, _>(wait, |_, cx| {
                    ButtonMain::enable_shimmer(cx, true);
                    let q = find(cx, "WBP_Quadrilateral");
                    let w = wd(cx, q);
                    if let Some(quad) = &mut w.quad {
                        match quad.iter_mut().find(|e| e.0 == "TimeBetweenShines") {
                            Some(e) => e.1 = 1.5,
                            None => quad.push(("TimeBetweenShines".into(), 1.5)),
                        }
                    }
                    if let Some(m) = &mut w.mid {
                        m.set_scalar("TimeBetweenShines", 1.5);
                    }
                });
            }
            _ => {}
        }
    }

    // ---------- UpdateContext, the input labels, the character infos ----------

    /// UpdateContext PM@90124-92210.
    fn update_context(&mut self, cx: &mut Cx<'_>, guid: &str) {
        cx.view.manager.set_root_context_for_level(guid);
        let wait = Self::wait_in_lab_w(cx);
        let si = Self::state_info(cx);
        let change = cx.view.tree().find_in(si, "Button_ChangeQueue");
        let list = [interactor_of(cx, wait), interactor_of(cx, change)];
        batch_set_context(cx, &list, guid);
        let s = self.state;
        if s == CHOOSING_CHARACTER {
            let grid = Self::grid(cx);
            cx.visit::<GridItemList, _>(grid, |g, cx| g.update_context(cx, guid));
        } else if s == CHOOSING_SKIN || s == CONFIRMING_CHARACTER || s == CHARACTER_CONFIRMED {
            let c = Self::confirm_w(cx);
            cx.visit::<PMConfirm, _>(c, |c, cx| c.update_context(cx, guid));
            let ss = Self::skin_selector_w(cx);
            cx.visit::<PMSkinSelector, _>(ss, |c, cx| c.update_context(cx, guid));
            let ml = find(cx, "ShowMoveListP0");
            cx.visit::<PMEditEmotes, _>(ml, |e, cx| e.update_context(cx, guid));
            let ep = find(cx, "EditPerksP0");
            cx.visit::<PMEditPerks, _>(ep, |e, cx| e.update_context(cx, guid, 0));
        } else if s == MATCHMAKING {
            let cm = Self::cancel_button_w(cx);
            let i = interactor_of(cx, cm);
            interactor::set_context(cx, i, guid);
        }
        if self.equipper_bound {
            let eq = self.equipper(cx);
            cx.visit::<PerksEquipper, _>(eq, |e, cx| e.update_context(cx, guid));
        }
        // Deviation (the port's own, a player's request): from the reveal on (states 8 and 9) every loadout's slots,
        // the big match's cards' too, take the local player's cursor and focus (player 0), so hovering anyone's perks
        // shows their tooltips as the local loadout's do. The build gives each loadout its own Player Index, whose
        // cursor is not this machine's.
        // The ally preview's do from the perk page on: a click on one equips it (H_ALLY_PICK).
        let reveal = (REVEALING_PERKS..=READY).contains(&self.state);
        let picking = (CHOOSING_PERKS..=PERKS_CONFIRMED).contains(&self.state);
        let ally = find(cx, ALLY_PREVIEW);
        for lo in self.built_loadouts(cx) {
            let local = reveal || (picking && lo == ally);
            cx.visit::<PerksLoadout, _>(lo, |l, cx| {
                let p = if local { 0 } else { l.player_index };
                l.update_context(cx, guid, p);
            });
        }
        if reveal && let Some(r) = &self.cards {
            for (_, lo) in r.loadouts() {
                cx.visit::<PerksLoadout, _>(lo, |l, cx| l.update_context(cx, guid, 0));
            }
        }
        // PM@92081-92120 and PM@93029-93068: the nav (as its main context) and the social panel
        if let Some(n) = self.nav.filter(|&n| !cx.view.is_destroyed(n)) {
            cx.visit::<GlobalNav, _>(n, |n, cx| n.update_context_global_nav(cx, guid, true, false));
        }
        if let Some(sp) = self.social.filter(|&n| !cx.view.is_destroyed(n)) {
            cx.visit::<SocialPanel, _>(sp, |p, cx| p.update_context(cx, guid));
        }
        let vo = find(cx, "VO_Clickable");
        let b = Self::back_to_lobby_w(cx);
        let bi = interactor_of(cx, b);
        batch_set_context(cx, &[vo, bi], guid);
    }

    /// UpdateInputLabels PM@93665: inputLabels.Params by state PM@95169, Populate PM@95546. inputLabel_MoveList is
    /// collapsed on both branches of its state test PM@95675 (the jump's target is the next instruction).
    fn update_input_labels(&self, cx: &mut Cx<'_>) {
        let set = find(cx, "inputLabels");
        let s = self.state;
        let select = cx.view.game_text(TEXT_LABEL_SELECT).to_string();
        let back = cx.view.game_text(TEXT_LABEL_BACK).to_string();
        let params = if s == CHOOSING_CHARACTER || s == CHOOSING_SKIN || s == CONFIRMING_CHARACTER {
            if self.can_back && (s != CHOOSING_CHARACTER || self.pending_primary.is_some()) {
                vec![label("UISubmit", &select), label("UICancel", &back)]
            } else {
                vec![label("UISubmit", &select)]
            }
        } else if s == MATCHMAKING {
            vec![label("UICancel", &back)]
        } else {
            Vec::new()
        };
        cx.visit::<InputLabelSet, _>(set, |l, cx| {
            l.params = params;
            l.populate(cx);
        });
        set_vis(cx, "inputLabel_MoveList", Vis::Collapsed);
    }

    /// LayoutCharacterInfos PM@78269, and the shadow's ease PM@4061-4448 (Ease(0, 0.9, elapsed / 1.0 s, EaseInOut,
    /// exponent 1.0: linear), stepped by a Delay(0) loop.
    fn layout_character_infos(&mut self, cx: &mut Cx<'_>) {
        let vis = if self.state == CHOOSING_CHARACTER { Vis::HitTestInvisible } else { Vis::Collapsed };
        set_vis(cx, "CharGridShadow", vis);
        set_vis(cx, "UI_PM_CharacterInfo_V2_P0", vis);
        self.shadow_start = cx.now();
    }

    // ---------- name plates at the world anchors ----------

    /// The projection of the stored point `key`: None when no point arrived, Some(None) off the screen or not yet
    /// projected.
    fn projected(&self, key: &str) -> Option<Option<[f64; 2]>> {
        self.points.get(key).map(|_| self.projection.get(key).copied().flatten())
    }

    /// CheckmarkLocations[i] places Player Infos [0, 2, 1, 3][i] (PM@12511); a point off the screen stops the loop
    /// (PM@30621 pop_flow).
    fn apply_player_info_locations(&self, cx: &mut Cx<'_>) {
        for (i, &widget) in LOCATION_WIDGET.iter().enumerate() {
            match self.projected(&point_key(false, i)) {
                None => continue,
                Some(None) => return,
                Some(Some(c)) => {
                    let pi = Self::player_info_w(cx, widget);
                    let slot = &mut wd(cx, pi).offsets;
                    slot.l = c[0] + self.frame_offset[0];
                    slot.t = c[1] + self.frame_offset[1];
                }
            }
        }
    }

    /// ApplyPerkLocations PM@50352: each loadout at its point projected now + (0, 10) PM@50932, the loop stopping at
    /// a point off the screen (PM@50790 pop_flow). (The port's stand-in points where none arrived: PERK_STAND_IN.)
    /// Deviation: a 2v2 rematch's P2 at PerkLocations[1] - (0, 20) PM@51414-51770 (every custom game here) is left
    /// out: it lifts the ally's name and level out of line with the others, under its perk icons.
    fn apply_perk_locations(&self, cx: &mut Cx<'_>) {
        let layout = self.layout();
        for (i, &widget) in LOCATION_WIDGET.iter().enumerate() {
            // (the port's solo layout: the card under the fighter, not at its banner's point: no banner comes up)
            let p = match self.projected(&point_key(true, i)) {
                _ if widget == 0 && self.solo() => PERK_STAND_IN_SOLO,
                None => layout.stand_in(i),
                Some(None) => return,
                Some(Some(p)) => p,
            };
            let w = find(cx, LOADOUTS[widget]);
            let slot = &mut wd(cx, w).offsets;
            slot.l = p[0] + self.frame_offset[0];
            slot.t = p[1] + 10.0 + self.frame_offset[1];
        }
    }

    // ---------- the grid ----------

    /// The beta roster plus the fighters this screen offers, including for previews and the last pick.
    fn selectable(&self, cx: &Cx<'_>) -> Vec<RosterEntry> {
        if self.server() {
            if self.pending_primary.is_some() || self.setup.fighters.is_empty() {
                return cx.view.roster().to_vec();
            }
            let offered = |r: &&RosterEntry| {
                r.fighter.as_ref().is_none_or(|k| !mvs_data::is_package_key(k) || self.setup.fighters.contains(k))
            };
            return cx.view.local_roster().iter().filter(offered).cloned().collect();
        }
        if self.setup.leader && self.setup.solo.is_none() && self.setup.arcade.is_none() {
            cx.view.local_roster().to_vec()
        } else {
            cx.view.roster().to_vec()
        }
    }

    /// The offered fighter with the key `character` (another player's pick).
    fn roster_of(&self, cx: &Cx<'_>, character: &str) -> Option<RosterEntry> {
        self.selectable(cx).into_iter().find(|r| r.fighter.as_deref() == Some(character))
    }

    /// GetLastChosenCharacter(0): the save slot's character, else Get Characters(true, false)[0].
    fn last_chosen_character(&self, cx: &Cx<'_>) -> Option<RosterEntry> {
        let last = last_chosen(cx.prefs);
        let roster = self.selectable(cx);
        roster.iter().find(|r| last.as_deref().is_some_and(|l| r.slug == l)).or_else(|| roster.first()).cloned()
    }

    /// UI_GridItemList.SetInteractable(0, b): each tile's first interactor. (Run, not visit: a click on a tile
    /// calls this while the grid emits its selected event.)
    fn set_grid_interactable(&mut self, cx: &mut Cx<'_>, b: bool) {
        self.grid_interactable = b;
        let grid = Self::grid(cx);
        run_on::<GridItemList>(cx, grid, move |g, cx| {
            for it in g.items() {
                // (the tile the click selected is busy: its own call runs when its event returns)
                run_tile(cx, it, move |t, cx| {
                    if let Some(&i) = t.interactors(cx).first() {
                        set_interactable(cx, i, b);
                    }
                });
            }
        });
    }

    /// Some tile is entering.
    fn grid_entering(cx: &mut Cx<'_>) -> bool {
        let grid = Self::grid(cx);
        let items = cx.visit::<GridItemList, _>(grid, |g, _| g.items()).unwrap_or_default();
        items
            .into_iter()
            .any(|it| cx.visit_dyn(it, |c, _| c.as_grid_item().map(|t| t.state().is_entering)).flatten() == Some(true))
    }

    /// PopulatedEvent PM@111888 -> PM@19570.
    fn on_character_grid_populated(&mut self, cx: &mut Cx<'_>) {
        if !self.grid_bound {
            return;
        }
        self.grid_wait(cx);
    }

    fn grid_wait(&mut self, cx: &mut Cx<'_>) {
        if self.state != CHOOSING_CHARACTER {
            return;
        }
        let me = cx.w;
        if Self::grid_entering(cx) || Manager::is_modal_active(cx.view) {
            cx.view.delay(0.1, Handler { owner: me, id: D_GRID_WAIT });
            return;
        }
        self.layout_character_infos(cx);
        // AddPlayer(0, false) @13789
        self.set_grid_interactable(cx, true);
        self.grid_enabled = true;
        cx.view.delay(0.1, Handler { owner: me, id: D_GRID_FOCUS });
    }

    fn grid_focus(&mut self, cx: &mut Cx<'_>) {
        if self.state != CHOOSING_CHARACTER || cx.view.manager.real_mouse_active(0) || cx.view.manager.cursor_mode[0] {
            return;
        }
        Manager::unfocus_all(cx, 0);
        self.grid_has_focused = false;
        let c = self.previewed.clone().or_else(|| self.last_chosen_character(cx));
        self.set_focused_item(cx, c.as_ref());
    }

    /// UI_GridItemList.SetFocusedItem @15815.
    fn set_focused_item(&mut self, cx: &mut Cx<'_>, c: Option<&RosterEntry>) {
        if self.grid_has_focused {
            return;
        }
        let grid = Self::grid(cx);
        let slug = c.map(|c| c.slug.clone());
        cx.visit::<GridItemList, _>(grid, |g, cx| {
            let at = match &slug {
                Some(s) => g.index_for_data(|d| d.roster().is_some_and(|r| &r.slug == s)),
                None => Some(0),
            };
            if let Some(at) = at {
                g.focus_index(cx, 0, at);
            }
        });
    }

    /// FocusedEvent PM@97068.
    fn on_character_grid_focused(&mut self, cx: &mut Cx<'_>, ev: &TileEvent) {
        if ev.player != 0 {
            return;
        }
        self.grid_has_focused = true;
        let c = ev.data.as_ref().and_then(TileData::roster).cloned();
        self.on_character_focused(cx, c.as_ref());
    }

    /// OnCharacterFocused PM@114230: HandleCharacterFocused, UpdateWidgetsForCharacterSelection PM@61218, the preview
    /// PM@67047. The Random tile has no CharacterData: the info panel's RandomCharacter, the previewed character
    /// stays.
    fn on_character_focused(&mut self, cx: &mut Cx<'_>, c: Option<&RosterEntry>) {
        let Some(c) = c else {
            let panel = find(cx, "UI_PM_CharacterInfo_V2_P0");
            cx.visit::<PMCharacterInfo, _>(panel, |p, cx| p.random_character(cx));
            return;
        };
        // GetSavedSelectedSkin @0-632 (the Hydra preference, else the default), as its name
        let fi = c.fighter.as_deref().and_then(|f| cx.view.fighters().get(f));
        let default = fi.and_then(|f| selected_skin(f, &cx.prefs.hydra)).map(|s| s.name.clone()).unwrap_or_default();
        let skin = picked_skin(fi, &default);
        self.display_pick(cx, c, &skin);
        if let Some(p) = Self::net_pick(c, &skin) {
            self.hook(cx, PreMatchCmd::LocalPreview(p));
        }
    }

    /// Also used to show a confirmed queue pick. It keeps its exact skin and sends no new preview or lock.
    fn display_pick(&mut self, cx: &mut Cx<'_>, c: &RosterEntry, skin: &str) {
        let panel = find(cx, "UI_PM_CharacterInfo_V2_P0");
        self.previewed = Some(c.clone());
        self.previewed_skin = skin.to_owned();
        if c.fighter.is_some() {
            self.last_valid = Some(c.clone());
            self.last_valid_skin = skin.to_owned();
        }
        self.me_mut().character = Some(c.clone());
        let pi = Self::player_info_w(cx, 0);
        cx.visit::<PMPlayerInfo, _>(pi, |p, cx| p.set_character(cx, Some(c)));
        cx.visit::<PMCharacterInfo, _>(panel, |p, cx| p.set_character(cx, c));
        // Deviation: the skin focus's team is the local player's (not team 0)
        let team = self.team_of(self.me());
        self.change_fighter(cx, self.preview_index(0), c, skin, team);
        self.update_confirm_button_state(cx);
    }

    /// SelectedEvent PM@96444 -> OnCharacterSelectedBase PM@60800. The build's IsLocked branch opens the shop's
    /// UI_ContextualUnlockCharacter; the port's lock (a fighter that is not ported) selects nothing.
    fn on_character_grid_selected(&mut self, cx: &mut Cx<'_>, ev: &TileEvent) {
        if ev.player != 0 || Manager::is_modal_active(cx.view) {
            return;
        }
        let Some(c) = ev.data.as_ref().and_then(TileData::roster).cloned() else { return };
        if ev.locked {
            // (run once the tile is free: its click is still on the stack here)
            crate::menu::screens::lab_selectors::run_tile(cx, ev.item, |t, cx| GridItemState::deselect(t, cx));
            return;
        }
        if self.previewed.as_ref().map(|p| &p.slug) != Some(&c.slug) {
            self.on_character_focused(cx, Some(&c));
        }
        let prev = self.previewed.clone();
        let ss = Self::skin_selector_w(cx);
        cx.visit::<PMSkinSelector, _>(ss, |s, cx| s.set_character(cx, prev.as_ref()));
        self.set_grid_interactable(cx, false);
        let me = cx.w;
        cx.view.delay(0.05, Handler { owner: me, id: D_TO_SKIN });
    }

    /// OnSkinFocused(Skin, 0) PM@65615; HandleSkinFocused PM@65963: the previewed skin (the one the timer's lock
    /// takes, native 1410a36e0).
    fn on_skin_focused(&mut self, cx: &mut Cx<'_>, skin: &SkinInfo) {
        let me = cx.w;
        if !cx.view.visible_in_hierarchy(me) {
            return;
        }
        let Some(prev) = self.previewed.clone() else { return };
        let fi = prev.fighter.as_deref().and_then(|f| cx.view.fighters().get(f));
        let name = picked_skin(fi, &skin.name);
        self.previewed_skin = name.clone();
        if self.last_valid.as_ref().map(|l| &l.slug) == Some(&prev.slug) {
            self.last_valid_skin = name.clone();
        }
        // Deviation: the skin focus's team is the local player's (not team 0)
        let team = self.team_of(self.me());
        self.change_fighter(cx, self.preview_index(0), &prev, &name, team);
        if let Some(p) = Self::net_pick(&prev, &name) {
            self.hook(cx, PreMatchCmd::LocalPreview(p));
        }
    }

    // ---------- lock-in ----------

    /// CanLockCharacter(previewed): native. Unverified: the duplicate rule is not decoded; the port reads 0 (can
    /// lock), so ShowDuplicatesNotification PM@129457 never shows.
    fn can_lock_character(&self) -> i32 {
        0
    }

    fn update_confirm_button_state(&self, cx: &mut Cx<'_>) {
        let state = self.can_lock_character();
        let c = Self::confirm_w(cx);
        cx.visit::<PMConfirm, _>(c, |c, cx| c.set_can_confirm_state(cx, state));
    }

    /// OnConfirmP0 PM@89806 -> OnCharacterConfirmed(0) PM@63371.
    fn on_confirm_p0(&mut self, cx: &mut Cx<'_>) {
        set_vis_all(cx, &["UI_PM_ConfirmP0", "UI_PM_SkinSelectorP0", "buttonClaim"], Vis::Collapsed);
        if self.state != CHOOSING_SKIN || self.previewed.as_ref().is_none_or(|p| p.fighter.is_none()) {
            return;
        }
        let ss = Self::skin_selector_w(cx);
        if let Some(Some(skin)) = cx.visit::<PMSkinSelector, _>(ss, |s, _| s.selected_skin.clone()) {
            self.on_skin_focused(cx, &skin);
        }
        let Some(c) = self.previewed.clone() else { return };
        let skin = self.previewed_skin.clone();
        if self.queue() {
            if !self.confirm_queue_pick(cx, &c, &skin) {
                return;
            }
        } else {
            self.lock(cx, self.setup.me, &c, &skin);
        }
        self.set_state(cx, CHARACTER_CONFIRMED);
        // PM@22900, PM@64413. OnCharacterConfirmed PM@63371 has this one caller (PM@89920, PlayerIndex 0) and sets
        // state 4 before its sound: PM@63935 takes the PlayerIndex 0 branch and, the state being 4, PM@64413. The
        // other branch (PM@64469-64688 -> ui_characterselect_select PM@64899) is never reached.
        let me = cx.w;
        cx.view.delay(0.25, Handler { owner: me, id: D_CONFIRM_VO });
        cx.post("ui_characterselect_select_locked");
        self.check_all_locked(cx);
    }

    fn lock(&mut self, cx: &mut Cx<'_>, at: usize, c: &RosterEntry, skin: &str) {
        let s = &mut self.sels[at];
        s.character = Some(c.clone());
        s.skin = skin.to_string();
        s.locked = true;
        if self.is_me(at)
            && let Some(p) = Self::net_pick(c, skin)
        {
            self.hook(cx, PreMatchCmd::LocalLocked(p));
        }
    }

    /// Native OnPlayerLockedCharacter PM@102623 for another account (a bot's selector here): UpdateConfirmButtonState,
    /// and a team-mate's pick shows at once PM@102995 (an opponent's at the face-off). No sound.
    fn player_locked(&mut self, cx: &mut Cx<'_>, at: usize) {
        let (fighter, skin) = match self.sels.get(at) {
            Some(s) if !self.is_me(at) => (s.character.as_ref().and_then(|c| c.fighter.clone()), s.skin.clone()),
            _ => return,
        };
        let Some(fighter) = fighter else { return };
        let Some(c) = self.roster_of(cx, &fighter) else { return };
        self.lock(cx, at, &c, &skin);
        self.update_confirm_button_state(cx);
        if self.sels[at].widget == 2 {
            let pi = Self::player_info_w(cx, 2);
            cx.visit::<PMPlayerInfo, _>(pi, |p, cx| p.set_character(cx, Some(&c)));
            let team = self.team_of(&self.sels[at]);
            self.change_fighter(cx, 2, &c, &skin, team);
        }
        self.check_all_locked(cx);
    }

    /// The character select manager's "everyone has locked" (native): OnPlayersReadyToMatchmake PM@103042.
    fn check_all_locked(&self, cx: &mut Cx<'_>) {
        // online the server says it (online_players_ready)
        if self.online_rematch() {
            return;
        }
        let waiting = self.sels.iter().any(|s| self.setup.players[s.player].team != SPECTATOR_TEAM && !s.locked);
        if self.all_characters_chosen || waiting {
            return;
        }
        let me = cx.w;
        cx.view.delay(0.0, Handler { owner: me, id: D_PLAYERS_READY });
    }

    // ---------- Submit2 / Submit3 / Cancel ----------

    /// OnSubmit2 PM@103427: player 0 only, not while the social panel uses the shortcut binding (PM@103517), then
    /// ShowMoveList's body.
    fn on_submit2(&mut self, cx: &mut Cx<'_>, player: i32) {
        if player != 0 || social_panel_uses_shortcut(cx) {
            return;
        }
        self.show_move_list(cx);
    }

    /// ShowMoveList PM@103532: nothing while a modal is active (PM@103641) or GetPreviewedCharacter(0) is not valid
    /// (PM@103750), else the move list of that character (PM@103760-104051). A roster character the port lacks, or
    /// Random, has no fighter: no move list.
    fn show_move_list(&self, cx: &mut Cx<'_>) {
        if Manager::is_modal_active(cx.view) {
            return;
        }
        let c = match &self.previewed {
            Some(p) if p.fighter.is_some() => Some(p.clone()),
            _ => self.sels.get(self.setup.me).and_then(|s| s.character.clone()),
        };
        if let Some(f) = c.and_then(|c| c.fighter) {
            show_movelist(cx, &f);
        }
    }

    /// OnSubmit3 PM@110314: nothing while the perk page shows (PM@110369) or a modal is active (PM@110493);
    /// otherwise the confirm shortcut.
    fn on_submit3(&mut self, cx: &mut Cx<'_>) {
        if self.equipper_bound {
            let eq = self.equipper(cx);
            if cx.view.visible_in_hierarchy(eq) {
                return;
            }
        }
        if Manager::is_modal_active(cx.view) {
            return;
        }
        // while the matchmaking handler's bIsMatchmaking (PM@110554), Wait in the Lab when its interactor is
        // interactable (PM@110657 -> PM@110788)
        if Self::is_matchmaking(cx) {
            let wait = Self::wait_in_lab_w(cx);
            let wi = interactor_of(cx, wait);
            if cx.view.manager.interactor(wi).is_some_and(|s| s.get_interactable()) {
                self.transition_to_training(cx);
            }
            return;
        }
        if self.state != CHOOSING_SKIN || self.can_lock_character() != 0 {
            return;
        }
        self.on_confirm_p0(cx);
    }

    /// UICancel's step back (PM@68602-69398): the Wwise event, then the StepBack body PM@69718. A dialog or modal
    /// keeps it (PM@68755, PM@68891), and WaitingForPerksPanel? stops it (PM@69043): the perk page takes UICancel
    /// itself, as the open social panel does (IsOpen? PM@69398). (Not ported here: StepBackDelayActive PM@68602.)
    fn on_cancel(&mut self, cx: &mut Cx<'_>, player: i32) {
        let me = cx.w;
        if player != 0
            || Manager::is_modal_active(cx.view)
            || Manager::is_dialog_active(cx.view)
            || !cx.view.visible_in_hierarchy(me)
        {
            return;
        }
        if self.waiting_for_perks_panel(cx) || self.social_open(cx) {
            return;
        }
        cx.post("ui_menu_step_back");
        self.step_back(cx, false);
    }

    /// StepBack(0) PM@69718 (CanBack? false skips UICancel's, PM@69029 -> PM@74837; the nav's exit, PM@108657, goes
    /// straight to the body). The arcade's state 1 PM@72258 and an arcade rematch's state 2 PM@70623: the Leave
    /// Arcade? dialog. (The nav's exit, `from_nav`, skips CanBack for the arcade's dialog alone; its other states
    /// keep the test.)
    fn step_back(&mut self, cx: &mut Cx<'_>, from_nav: bool) {
        if self.kicked {
            return;
        }
        let leave = self.setup.arcade.is_some()
            && (self.state == CHOOSING_CHARACTER || (self.state == CHOOSING_SKIN && self.arcade_rematch()));
        if leave && (from_nav || self.can_back) {
            self.arcade_leave_dialog(cx);
            return;
        }
        if !self.can_back {
            return;
        }
        if self.state == CHOOSING_SKIN {
            self.set_state(cx, CHOOSING_CHARACTER);
        }
        // state 4: nothing in a rematch (a confirmed pick cannot be taken back); state 1 PM@72654:
        // GetHasSelected(0) -> CharacterGrid.StepBack(0, previewed) @15693
        else if self.state == CHOOSING_CHARACTER && self.grid_enabled && !self.grid_interactable {
            let grid = Self::grid(cx);
            let slug = self.previewed.as_ref().map(|p| p.slug.clone());
            cx.visit::<GridItemList, _>(grid, |g, cx| {
                g.deselect_all(cx);
                let at = slug.as_ref().and_then(|s| g.index_for_data(|d| d.roster().is_some_and(|r| &r.slug == s)));
                if let Some(at) = at {
                    g.focus_index(cx, 0, at);
                }
            });
            self.set_grid_interactable(cx, true);
        }
        // Back from the backup picker restores the full grid without ever joining the queue.
        else if self.state == CHOOSING_CHARACTER
            && let Some(primary) = self.pending_primary.take()
        {
            if self.display_primary(cx, &primary, false) {
                self.show_state(cx, CHOOSING_CHARACTER);
            }
        }
        // a queue's state 1 with no selection, alone in the party (PM@74020): the main menu
        else if self.queue() && self.state == CHOOSING_CHARACTER {
            self.kick_back_to_main_menu(cx, "");
        }
        // a queue's state 3 / 4 PM@70560: HandleSelectionsUnlock(OnClearedSkin) -> PM@79445 CanBack true, SetState(1)
        // PM@77690 (the port's unlock answers at once)
        else if self.queue() && (self.state == CONFIRMING_CHARACTER || self.state == CHARACTER_CONFIRMED) {
            self.unlock_mine(cx);
            self.set_state(cx, CHOOSING_CHARACTER);
        }
        // a queue's state 5 PM@70073: Can Cancel Matchmaking? (the handler's, native; Unverified: read as "not
        // found"), SetWaiting(true, "Cancelling Matchmaking"), the 80 s no-response timer PM@52622,
        // HandleSelectionsUnlock PM@52748 -> ClearedForCancel PM@98645: CancelMM_Ghost and UI_PM_BoostInfo Collapsed,
        // Toggle Matchmaking(false) PM@80383 (the party owner). (The port's unlock answers at once.)
        else if self.queue() && self.state == MATCHMAKING && !self.match_found {
            let t = cx.view.game_text(TEXT_CANCELLING_MM).to_string();
            Manager::set_waiting(cx, true, &t, false, 0.0);
            self.can_back = false;
            self.requested_cancel = true;
            self.cancel_timer += 1;
            let me = cx.w;
            cx.view.delay(CANCEL_NO_RESPONSE_S, Handler { owner: me, id: D_CANCEL_NR + (self.cancel_timer & 0xFF) });
            self.unlock_mine(cx);
            let cancel = Self::cancel_button_w(cx);
            wd(cx, cancel).vis = Vis::Collapsed;
            set_vis(cx, "UI_PM_BoostInfo", Vis::Collapsed);
            self.hook(cx, PreMatchCmd::CancelMatchmaking);
        }
    }

    // ---------- the global nav and the social panel ----------

    /// FindOrCreateGlobalNavAndSocialPanel(Global Nav, Social Panel) PM@98764-99778. The nav: UI_Functions
    /// FindOrCreateGlobalNav(true), the newest visible WBP_GlobalNav (the main menu's on the seamless path), else a
    /// new one, added to CanvasPanel_ PM@99181 (AutoSize false, ZOrder 1, anchors (0,0)-(0,1), offsets 0); then
    /// UI_MyProfileIcon.ShowXPBar(true) PM@98943 and Delay(0) PM@99024 -> PM@22696: UpdateGlobalNavExitButton, and
    /// in a rematch ToggleSettingsOnly PM@22788. The social panel: FindOrCreateSocialPanel(true); a new one is added
    /// only when not bIsRematch (a queue's search), to CanvasPanel_ PM@99674 (ZOrder 2, anchors (0,0)-(1,1)); in a
    /// rematch it is never shown.
    /// Unverified: the new nav's slot is 0 wide (Right offset 0 with equal X anchors), read as the data says.
    fn find_or_create_global_nav_and_social_panel(&mut self, cx: &mut Cx<'_>, want_nav: bool, want_social: bool) {
        let me = cx.w;
        if want_nav {
            let g = match nav::find_global_nav(cx) {
                Some(g) => g,
                None => {
                    let w = MenuView::create(cx, "WBP_GlobalNav");
                    self.add_to_canvas(cx, w, 1, [0.0, 0.0, 0.0, 1.0]);
                    w
                }
            };
            self.nav = Some(g);
            // the nav's profile icon shows its XP bar
            let icon = nav::GlobalNav::profile_icon(cx, g);
            cx.visit::<nav::PartyMemberSlot, _>(icon, |s, cx| s.show_xp_bar(cx, true));
            cx.view.delay(0.0, Handler { owner: me, id: D_NAV });
        }
        if want_social {
            let found = nav::live(cx, "UI_SocialPanel").into_iter().rev().find(|&p| cx.view.visible_in_hierarchy(p));
            if found.is_some() {
                self.social = found;
            } else if self.queue() && self.social.is_none_or(|w| cx.view.is_destroyed(w)) {
                let w = MenuView::create(cx, "UI_SocialPanel");
                self.add_to_canvas(cx, w, 2, [0.0, 0.0, 1.0, 1.0]);
                self.social = Some(w);
            }
        }
    }

    /// The social panel's IsOpen? (false with none up).
    fn social_open(&self, cx: &mut Cx<'_>) -> bool {
        let Some(sp) = self.social.filter(|&w| !cx.view.is_destroyed(w)) else { return false };
        cx.visit::<SocialPanel, _>(sp, |p, cx| p.is_open(cx)).unwrap_or(false)
    }

    /// UI_Functions AddWidgetToCanvas(CanvasPanel_, w, AutoSize false, ZOrder, anchors, offsets 0).
    fn add_to_canvas(&self, cx: &mut Cx<'_>, w: WidgetId, z: i32, anchors: [f64; 4]) {
        let canvas = find(cx, "CanvasPanel_");
        MenuView::add_child(cx, canvas, w, None);
        let x = wd(cx, w);
        x.paint_order = z;
        x.auto_size = false;
        x.anchors = anchors;
        x.offsets = crate::slate::Margin::default();
        x.align = [0.0, 0.0];
    }

    /// Update Global Nav Exit Button PM@111915-113056 (from SetState PM@34168 and the find's Delay): the back arrow
    /// with the state's tooltip ("Return Home" in 0 and 1, and an arcade rematch's 2 PM@112727-112769, "Back" in 2 to
    /// 10, "" in 11), ExitEvent cleared and bound to OnGlobalNavExit PM@111391-111446, and the button shown in states
    /// 1 to 5 PM@111646.
    fn update_global_nav_exit_button(&self, cx: &mut Cx<'_>) {
        let Some(n) = self.nav.filter(|&n| !cx.view.is_destroyed(n)) else { return };
        let s = self.state;
        let key = if s == CHOOSING_SKIN && self.arcade_rematch() {
            Some(NAV_EXIT_ARCADE_REMATCH)
        } else if s == CHOOSING_CHARACTER && self.pending_primary.is_some() {
            Some(TEXT_LABEL_BACK)
        } else {
            usize::try_from(s).ok().and_then(|i| NAV_EXIT_TEXT.get(i).copied())
        };
        let tip = key.map(|k| cx.view.game_text(k).to_string()).unwrap_or_default();
        let me = cx.w;
        let on = (CHOOSING_CHARACTER..=MATCHMAKING).contains(&s);
        cx.visit::<GlobalNav, _>(n, |g, cx| {
            g.customize_exit_button(cx, 1, &tip);
            g.exit_event.clear();
            g.exit_event.add(Handler { owner: me, id: H_NAV_EXIT });
            g.toggle_exit_button(cx, on);
        });
    }

    /// OnGlobalNavExit -> BPI_GlobalNavStepBack PM@108657: ui_menu_step_back, the perk page's Exit while
    /// WaitingForPerksPanel? holds (PM@108712), then StepBack PM@69718.
    fn on_global_nav_exit(&mut self, cx: &mut Cx<'_>) {
        cx.post("ui_menu_step_back");
        if self.waiting_for_perks_panel(cx) {
            let eq = self.equipper(cx);
            cx.visit::<PerksEquipper, _>(eq, |e, cx| e.exit(cx));
        }
        self.step_back(cx, true);
    }

    /// WaitingForPerksPanel? (function, @0-534): UI_Perks_Equipper_P0's IsBusy? OR IsVisible() (its own visibility,
    /// not the hierarchy's). A page not built yet is neither.
    fn waiting_for_perks_panel(&mut self, cx: &mut Cx<'_>) -> bool {
        if !self.equipper_bound {
            return false;
        }
        let eq = self.equipper(cx);
        cx.visit::<PerksEquipper, _>(eq, |e, cx| e.is_busy(cx)).unwrap_or(false) || shown(cx, eq)
    }

    /// ExitGlobalNav PM@95829-96443 (MatchFoundState): the nav to the manager's Ignore Context, Collapsed; the social
    /// panel the same PM@96216; UnfocusAll(0..3) PM@96188; UI_PM_StateInfo.HandleGlobalNavVisibility(false) and the
    /// two spacers Collapsed PM@96074. (SetIsEnabled(false): the port has no enabled state on a widget; Collapsed
    /// leaves it no input.)
    fn exit_global_nav(&mut self, cx: &mut Cx<'_>) {
        let ignore = cx.view.manager.ignore_context.clone();
        if let Some(n) = self.nav.filter(|&n| !cx.view.is_destroyed(n)) {
            cx.visit::<GlobalNav, _>(n, |g, cx| g.update_context_global_nav(cx, &ignore, true, false));
            wd(cx, n).vis = Vis::Collapsed;
        }
        if let Some(sp) = self.social.filter(|&n| !cx.view.is_destroyed(n)) {
            cx.visit::<SocialPanel, _>(sp, |p, cx| p.update_context(cx, &ignore));
            wd(cx, sp).vis = Vis::Collapsed;
        }
        for p in 0..=3 {
            Manager::unfocus_all(cx, p);
        }
        let si = Self::state_info(cx);
        cx.visit::<PMStateInfo, _>(si, |s, cx| s.handle_global_nav_visibility(cx, false));
        set_vis(cx, "GlobalNavSpacer", Vis::Collapsed);
        set_vis(cx, "GN_PerkSpacer", Vis::Collapsed);
    }

    /// HideWaitInLab @0 / @38.
    fn hide_wait_in_lab(&self, cx: &mut Cx<'_>) {
        let wait = Self::wait_in_lab_w(cx);
        wd(cx, wait).vis = Vis::Collapsed;
        let i = interactor_of(cx, wait);
        set_interactable(cx, i, false);
    }

    // ---------- the timer ----------

    /// OnTimeExpired PM@57789.
    fn on_time_expired(&mut self, cx: &mut Cx<'_>) {
        Manager::dismiss_all_modals(cx);
        match self.state {
            LOADING => {
                self.set_state(cx, CHOOSING_CHARACTER);
                return;
            }
            // PM@58100-58330: 5 -> SetState(6); 6 -> the equipper's Ready(true), then the backstop; 7 -> the
            // backstop; 8 -> SetState(9)
            MATCHMAKING => {
                self.set_state(cx, CHOOSING_PERKS);
                return;
            }
            CHOOSING_PERKS => {
                let eq = self.equipper(cx);
                cx.visit::<PerksEquipper, _>(eq, |e, cx| e.ready(cx, true));
                self.perk_backstop(cx);
                return;
            }
            PERKS_CONFIRMED => {
                self.perk_backstop(cx);
                return;
            }
            REVEALING_PERKS => {
                self.set_state(cx, READY);
                return;
            }
            _ => {}
        }
        if self.state < CHOOSING_CHARACTER || self.state > CHARACTER_CONFIRMED {
            return;
        }
        // PM@58349: the local bSkinLocked and not AllPerksSelectedNotificationReceived (never set before state 6)
        if self.me().locked {
            return;
        }
        // The queue and a shared pick require explicit confirmation. Neither can choose a backup on a timer.
        if self.queue() || self.setup.repick {
            return;
        }
        self.set_state(cx, IDLE);
        // HandleTimerExpired PM@58501 (native 141220f90 -> 14106e260 -> 1410a36e0): the local player is locked to the
        // focused pick, else to the last valid one (a fighter the port has). The port's own after those: the last
        // chosen one, the first ported fighter. The skin: the previewed one (HandleSkinFocused), the last valid one
        // with the last valid character, else the pick's stored one.
        let last = self.last_chosen_character(cx);
        let roster = self.selectable(cx);
        let pick = [self.previewed.clone(), self.last_valid.clone(), last]
            .into_iter()
            .flatten()
            .chain(roster)
            .find(|r| r.fighter.is_some());
        let Some(pick) = pick else { return };
        let same_previewed = self.previewed.as_ref().map(|p| &p.slug) == Some(&pick.slug);
        let kept = if same_previewed {
            self.previewed_skin.clone()
        } else if self.last_valid.as_ref().map(|p| &p.slug) == Some(&pick.slug) {
            self.last_valid_skin.clone()
        } else {
            String::new()
        };
        if !same_previewed {
            self.on_character_focused(cx, Some(&pick));
        }
        if !kept.is_empty() && kept != self.previewed_skin {
            self.previewed_skin = kept.clone();
            self.last_valid_skin = kept.clone();
            let team = self.team_of(self.me());
            self.change_fighter(cx, self.preview_index(0), &pick, &kept, team);
        }
        let (at, skin) = (self.setup.me, self.previewed_skin.clone());
        self.lock(cx, at, &pick, &skin);
        self.check_all_locked(cx);
        // RematchTimeoutHandle PM@51907: 15 s for every pick, then "A player has disconnected." {03E841C5}
        // (OnPlayersReadyToMatchmake clears it). Not the queue's path (its state 1-4 has no timer).
        let me = cx.w;
        cx.view.delay(REMATCH_TIMEOUT_S, Handler { owner: me, id: D_REMATCH_TIMEOUT });
    }
}

impl Controller for PreMatch {
    fn on_initialized(&mut self, cx: &mut Cx<'_>) {
        self.setup = session().unwrap_or_else(|| stand_in(cx));
        // PM@57701: the mode label's team style, which picks its text and EnterAnim
        let style = i32::from(self.setup.team_style);
        let ml = Self::mode_label_w(cx);
        cx.visit::<PMModeLabel, _>(ml, |m, _| m.team_style = style);
        self.bind_events(cx);
    }

    fn destruct(&mut self, cx: &mut Cx<'_>) {
        let me = cx.w;
        let m = &mut cx.view.manager;
        m.on_submit2.remove_owner(me);
        m.on_submit3.remove_owner(me);
        m.on_cancel.remove_owner(me);
        for owner in std::mem::take(&mut self.held) {
            cx.view.release_pictures(&owner);
        }
    }

    /// Construct PM@61163: Delay(0.2), then the init chain PM@9541.
    fn construct(&mut self, cx: &mut Cx<'_>) {
        self.fill(cx);
        self.hide_all_widgets(cx, &[]);
        // UI_QuestTabs: the build shows it in states 1-5 and 11 (PM@34210 -> @82056-83098). Deviation (no starter
        // missions): Collapsed in every state from the start, as on the home, else its SectionTab's orange Div strip
        // shows with no quest data.
        set_vis(cx, "UI_QuestTabs", Vis::Collapsed);
        let me = cx.w;
        cx.view.delay(0.2, Handler { owner: me, id: D_INIT });
    }

    fn tick(&mut self, cx: &mut Cx<'_>, _dt: f64) {
        self.fill(cx);
        self.take_online(cx);
        if self.queue() {
            let si = Self::state_info(cx);
            let sw = cx.view.tree().find_in(si, "Switcher_ChangeQueue");
            let show = !self.kicked
                && !self.match_found
                && self.pending_primary.is_none()
                && matches!(
                    self.state,
                    CHOOSING_CHARACTER
                        | CHOOSING_SKIN
                        | CONFIRMING_CHARACTER
                        | CHARACTER_CONFIRMED
                        | MATCHMAKING
                        | STARTING_MATCHMAKING
                );
            wd(cx, sw).vis = if show { Vis::SelfHitTestInvisible } else { Vis::Collapsed };
            if show {
                let b = cx.view.tree().find_in(si, "Button_ChangeQueue");
                lobby_fighters::update_pool_button(cx, b);
            }
        }
        // the points the level sent are placed once the program has projected them
        if self.checkmarks_dirty {
            self.apply_player_info_locations(cx);
            self.checkmarks_dirty =
                self.points.keys().any(|k| k.starts_with("CheckMark") && !self.projection.contains_key(k));
        }
        if self.perks_dirty {
            self.apply_perk_locations(cx);
            self.perks_dirty =
                self.points.keys().any(|k| k.starts_with("PerkInfo") && !self.projection.contains_key(k));
        }
    }

    fn timers(&mut self, cx: &mut Cx<'_>, _dt: f64) {
        if self.enter_start >= 0.0 {
            let t = cx.now() - self.enter_start;
            if !self.cards.as_ref().is_some_and(|r| r.enter(cx, t)) {
                self.enter_start = -1.0;
            }
        }
        if self.reveal_start >= 0.0 {
            let t = cx.now() - self.reveal_start;
            if !self.cards.as_ref().is_some_and(|r| r.reveal(cx, t)) {
                self.reveal_start = -1.0;
            }
        }
        if self.header_fade_start >= 0.0 {
            // ShowPerksNow's fade PM@1925-2484: Lerp(0, 1, clamp(elapsed / 0.5)), then the rest of it
            let a = ((cx.now() - self.header_fade_start) / 0.5).clamp(0.0, 1.0);
            let si = Self::state_info(cx);
            let hc = cx.view.tree().find_in(si, "StateInfoHeaderContainer");
            wd(cx, hc).opacity = a;
            if a >= 1.0 {
                self.header_fade_start = -1.0;
                self.after_header_fade(cx);
            }
        }
        if self.shadow_start < 0.0 {
            return;
        }
        let a = (cx.now() - self.shadow_start).min(1.0);
        set_opacity(cx, "CharGridShadow", 0.9 * a);
        if a >= 1.0 {
            self.shadow_start = -1.0;
        }
    }

    fn handle(&mut self, cx: &mut Cx<'_>, id: u32, arg: &dyn Any) {
        match id {
            // Deviation: PMStateInfo fires OnTimeExpired from its own timer, and the build's handler sets PMStateInfo's
            // state at once; here PMStateInfo is busy in that call (a visit of it would be dropped), so the handler
            // runs on the next tick, a frame later than the build.
            H_TIME_EXPIRED => cx.view.delay(0.0, Handler { owner: cx.w, id: D_TIME_EXPIRED }),
            H_GRID_FOCUSED => {
                if let Some(ev) = arg.downcast_ref::<TileEvent>() {
                    self.on_character_grid_focused(cx, ev);
                }
            }
            H_GRID_SELECTED => {
                if let Some((ev, _)) = arg.downcast_ref::<(TileEvent, bool)>() {
                    self.on_character_grid_selected(cx, ev);
                }
            }
            H_GRID_POPULATED => self.on_character_grid_populated(cx),
            H_SKIN_FOCUSED => {
                if let Some(s) = arg.downcast_ref::<SkinInfo>() {
                    self.on_skin_focused(cx, s);
                }
            }
            H_SKIN_SELECTED => {
                if let Some(s) = arg.downcast_ref::<SkinInfo>() {
                    self.previewed_skin = s.name.clone();
                }
            }
            H_CONFIRM => self.on_confirm_p0(cx),
            H_BACK_TO_LOBBY => self.back_to_lobby(cx),
            H_EDIT_PERKS => self.on_perks_button(cx),
            H_MOVE_LIST => self.show_move_list(cx),
            H_POOL if self.queue() && !self.match_found && self.pending_primary.is_none() => {
                lobby_fighters::show_pool(cx)
            }
            H_CANCEL_MM => {
                // CancelMM_Ghost OnClick -> StepBack(0) PM@93374: the step-back sound PM@69663, then its body
                if !self.can_back || self.kicked {
                    return;
                }
                cx.post("ui_menu_step_back");
                self.step_back(cx, false);
            }
            H_CLICKABLE => {
                // BPI_GetPreviewActor(the click's Player Index), Delay(0.25) PM@114939 (a Delay that is running takes
                // no second click), then the actor's click line PM@23826 (Record UI Interact PM@23895 is analytics)
                if self.click_vo_pending {
                    return;
                }
                self.click_vo_pending = true;
                self.click_vo_widget = arg.downcast_ref::<i32>().copied().unwrap_or(0);
                let me = cx.w;
                cx.view.delay(0.25, Handler { owner: me, id: D_CLICK_VO });
            }
            // UI_Functions.CharacterHover(the focus's Player Index, Hovered): the hover light of the actors tagged
            // "Player{index + 1}" (the preview slot of that index), then on a hover ui_menu_character_hover
            H_CLICKABLE_FOCUS | H_CLICKABLE_UNFOCUS => {
                let on = id == H_CLICKABLE_FOCUS;
                if let Some(slot) = arg.downcast_ref::<i32>().and_then(|&p| usize::try_from(p).ok()) {
                    cx.scene(SceneCmd::Hover { slot, on });
                }
                if on {
                    cx.post("ui_menu_character_hover");
                }
            }
            H_SUBMIT2 => self.on_submit2(cx, arg.downcast_ref::<i32>().copied().unwrap_or(0)),
            H_SUBMIT3 => self.on_submit3(cx),
            H_CANCEL => {
                let p = arg.downcast_ref::<(i32, bool)>().map_or(0, |a| a.0);
                self.on_cancel(cx, p);
            }
            // OnPerksSavedP0 PM@115830: OnPerksLocked, then Refresh Loadout Stacks PM@115885
            H_EQ_SAVED => {
                if let Some(a) = arg.downcast_ref::<(i32, Option<String>, Vec<Option<String>>)>() {
                    self.on_perks_locked(cx, a.2.clone());
                }
                self.refresh_loadout_stacks(cx);
            }
            // PerksEquipperEntered PM@116292 -> PM@116090: perksBGDimmer Visible, UI_PM_StateInfo.GameModeInfo
            // Hidden, HandlePerksSelected(the page's loadout) PM@116188, Refresh Loadout Stacks PM@115885.
            // OnPerkEquipped PM@116010 (HandlePerkSelected) and OnPerksCleared PM@117168 (HandlePerksSelected of
            // four nulls) end in the same refresh.
            // HandlePerkSelected / HandlePerksSelected tell the team-mates the perks being chosen
            // (handle_perks_selected).
            H_EQ_ENTERED => {
                set_vis(cx, "perksBGDimmer", Vis::Visible);
                let si = Self::state_info(cx);
                let g = cx.view.tree().find_in(si, "GameModeInfo");
                wd(cx, g).vis = Vis::Hidden;
                self.handle_perks_selected(cx);
                self.refresh_loadout_stacks(cx);
            }
            H_EQ_PERK | H_EQ_CLEARED => {
                self.handle_perks_selected(cx);
                self.refresh_loadout_stacks(cx);
            }
            // (the port's own, a player's request) a team-mate's perk clicked while picking: equipped on the page once
            // the click is over (its loadout is busy until then, and the stacks' refresh reads it)
            H_ALLY_PICK => {
                let Some((Some(perk), _, item)) = arg.downcast_ref::<LoadoutPick>() else { return };
                if self.state == CHOOSING_PERKS && !self.kicked {
                    self.ally_pick = Some((perk.clone(), *item));
                    let me = cx.w;
                    cx.view.delay(0.0, Handler { owner: me, id: D_ALLY_PICK });
                }
            }
            // PerksEquipperExited PM@116354: perksBGDimmer Collapsed, GameModeInfo SelfHitTestInvisible, and
            // UI_Perks_AllyUnlockedInfo's Hide when it is visible PM@116297 -> PM@116053
            H_EQ_EXITED => {
                set_vis(cx, "perksBGDimmer", Vis::Collapsed);
                let si = Self::state_info(cx);
                let g = cx.view.tree().find_in(si, "GameModeInfo");
                wd(cx, g).vis = Vis::SelfHitTestInvisible;
                let info = find(cx, "UI_Perks_AllyUnlockedInfo");
                if cx.view.visible_in_hierarchy(info) {
                    wd(cx, info).vis = Vis::Collapsed;
                }
            }
            H_NAV_EXIT => self.on_global_nav_exit(cx),
            H_WAIT_LAB => self.transition_to_training(cx),
            H_MAP_REVEAL => {
                if self.state == CHOOSING_PERKS {
                    self.show_perks_now(cx);
                }
            }
            H_LEAVE_ARCADE => {
                if self.kicked {
                    return;
                }
                cx.view.session.arcade.leave();
                self.kick_back_to_main_menu(cx, "");
            }
            _ => {}
        }
    }

    fn resume(&mut self, cx: &mut Cx<'_>, id: u32) {
        match id {
            D_INIT => self.init(cx),
            D_LOADING => {
                if self.state != LOADING || self.kicked {
                    return;
                }
                // PM@4610: not the arcade and bIsMatchmaking -> the restore path PM@5079 (a queue's return from the Lab)
                if self.setup.arcade.is_none() && Self::is_matchmaking(cx) {
                    return self.restore_selections(cx);
                }
                if self.setup.arcade.is_some() {
                    let si = Self::state_info(cx);
                    cx.visit::<PMStateInfo, _>(si, |s, cx| s.show_arcade_label_header(cx));
                    if self.arcade_rematch() {
                        self.arcade_rematch_entry(cx);
                        return;
                    }
                }
                let c = self.previewed.clone().or_else(|| self.last_chosen_character(cx));
                self.on_character_focused(cx, c.as_ref());
                self.set_state(cx, CHOOSING_CHARACTER);
                self.setup_arcade_rivals(cx);
            }
            D_ALLY_PICK => {
                let Some((perk, item)) = self.ally_pick.take() else { return };
                if self.state == CHOOSING_PERKS && !self.kicked && !self.me().perks_locked {
                    let eq = self.equipper(cx);
                    cx.visit::<PerksEquipper, _>(eq, |e, cx| e.equip_ally_perk(cx, &perk, item));
                }
            }
            D_CLICK_VO => {
                self.click_vo_pending = false;
                let preview = self.preview_index(self.click_vo_widget);
                self.calls.push(PreMatchCall::PlayVo {
                    preview,
                    alias: "clickable".into(),
                    tags: "affinity_level_01".into(),
                    always: false,
                });
            }
            // Delay(0) PM@99024 -> PM@22696: UpdateGlobalNavExitButton, and in a rematch ToggleSettingsOnly PM@22788
            D_NAV => {
                self.update_global_nav_exit_button(cx);
                if let Some(n) = self.nav {
                    cx.visit::<GlobalNav, _>(n, |g, cx| g.toggle_settings_only(cx));
                }
            }
            // A fast click can already be on its way to the skin strip when the grid finishes entering.
            D_GRID_WAIT if self.grid_interactable => self.grid_wait(cx),
            D_GRID_FOCUS if self.grid_interactable => self.grid_focus(cx),
            D_TO_SKIN if self.state == CHOOSING_CHARACTER && !self.grid_interactable => {
                self.set_state(cx, CHOOSING_SKIN)
            }
            D_CONFIRM_VO => {
                let preview = self.preview_index(0);
                self.calls.push(PreMatchCall::PlayVo {
                    preview,
                    alias: "chaselect".into(),
                    tags: String::new(),
                    always: true,
                });
            }
            D_REMATCH_TIMEOUT => {
                if !self.all_characters_chosen && !self.kicked {
                    let t = cx.view.game_text(TEXT_DISCONNECTED).to_string();
                    self.kick_back_to_main_menu(cx, &t);
                }
            }
            D_PERKS_FOCUS => {
                let ep = find(cx, "EditPerksP0");
                let b = cx.view.tree().find_in(ep, "UI_ButtonSecondary");
                if cx.view.visible_in_hierarchy(b) {
                    let i = interactor_of(cx, b);
                    interactor::set_focused(cx, i, false);
                }
            }
            D_PLAYERS_FOUND => self.opponents_revealed(cx),
            D_FACE_OFF_DONE => self.transition_complete(cx, "FaceOff"),
            D_CARDS_CUT => self.big_face_off_cut(cx),
            D_TO_PERKS => {
                // (from the face-off's states alone: 4 a local game's, 10 its timed-out pick's)
                let s = self.state;
                if !self.kicked && (s == CHARACTER_CONFIRMED || s == IDLE || s == MATCHMAKING || s == LOADING) {
                    self.set_state(cx, CHOOSING_PERKS);
                }
            }
            D_REVEAL => {
                if self.state == REVEALING_PERKS && !self.kicked {
                    self.set_state(cx, READY);
                }
            }
            D_ALL_PERKS => {
                if !self.kicked && self.state == PERKS_CONFIRMED {
                    self.set_state(cx, REVEALING_PERKS);
                }
            }
            D_BACKSTOP => {
                self.backstop_pending = false;
                if self.all_perks_selected || self.kicked {
                    return;
                }
                let t = cx.view.game_text(TEXT_DISCONNECTED).to_string();
                self.kick_back_to_main_menu(cx, &t);
            }
            D_READY_1 => self.ready_after_one_second(cx),
            D_CLASH_IMPACT => cx.post("ui_prematch_clash_impact"),
            D_CLASH_FLASH => cx.post("ui_prematch_clash_flash"),
            D_START => self.start_match(cx),
            D_PLAYERS_READY => self.on_players_ready_to_matchmake(cx),
            D_START_PERKS => self.apply_start_perks(cx),
            D_REFRESH_STACKS => self.refresh_loadout_stacks(cx),
            D_TIME_EXPIRED => self.on_time_expired(cx),
            _ => {
                let at = (id & 0xFF) as usize;
                match id & 0xFF00 {
                    D_CANCEL_NR => self.cancel_no_response(cx, id & 0xFF),
                    D_BOT_LOCK_A => {
                        let w = cx.w;
                        cx.view.delay(0.2, Handler { owner: w, id: D_BOT_LOCK_B + at as u32 });
                    }
                    D_BOT_LOCK_B => self.player_locked(cx, at),
                    D_BOT_PERKS => {
                        if self.kicked || self.ready_once || at >= self.sels.len() {
                            return;
                        }
                        // An arcade round's bot takes the round's perks (GetArcadeBotLoadouts: ArcadeRoundPlan
                        // bot_perks), the ones its match plays.
                        let run = self.setup.arcade.as_ref().and(cx.view.session.arcade.run.as_ref());
                        let plan_perks: Option<Vec<Option<String>>> = run
                            .and_then(|r| r.plan())
                            .map(|p| p.bot_perks.iter().map(|x| Some(x.clone()).filter(|x| !x.is_empty())).collect());
                        let fighter = self.sels[at].character.as_ref().and_then(|c| c.fighter.clone());
                        if let Some(perks) = plan_perks {
                            self.sels[at].perks = perks;
                        } else if let Some(f) = fighter {
                            self.sels[at].perks = lobby_bot_perks(cx.view, &f);
                        }
                        self.hold_perk_pictures(cx, &[at]);
                        self.player_locked_perks(cx, at);
                    }
                    D_SEQ => {
                        let times = if self.setup.team_style == 2 { &FACE_OFF_TIMES_FFA } else { &FACE_OFF_TIMES };
                        if let Some((name, _)) = times.get(at) {
                            self.sequence_event(cx, name);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(slug: &str, fighter: Option<&str>) -> RosterEntry {
        RosterEntry {
            slug: slug.into(),
            display_name: slug.into(),
            fighter: fighter.map(str::to_string),
            ..RosterEntry::default()
        }
    }

    fn player(id: &str, team: u8, bot: bool, character: Option<&str>) -> PreMatchPlayer {
        PreMatchPlayer {
            account_id: id.into(),
            team,
            is_bot: bot,
            character: character.map(str::to_string),
            ..PreMatchPlayer::default()
        }
    }

    fn setup(style: u8, players: Vec<PreMatchPlayer>) -> PreMatchSetup {
        PreMatchSetup { players, me: 0, team_style: style, ..PreMatchSetup::default() }
    }

    #[test]
    fn widgets_1v1_the_opponent_is_widget_one() {
        let s = setup(0, vec![player("me", 0, false, None), player("b", 1, true, Some("shaggy"))]);
        let roster = [entry("shaggy", Some("shaggy")), entry("x", None)];
        let sels = build_sels(&s, &roster, &mut || 0.0);
        assert_eq!(sels.iter().map(|s| s.widget).collect::<Vec<_>>(), vec![0, 1]);
        assert_eq!(sels[1].character.as_ref().map(|c| c.slug.as_str()), Some("shaggy"));
        assert!(sels[0].character.is_none());
    }

    #[test]
    fn widgets_2v2_the_ally_is_two_and_enemies_step_by_two() {
        let s = setup(
            1,
            vec![
                player("me", 0, false, None),
                player("e1", 1, true, None),
                player("ally", 0, true, None),
                player("e2", 1, true, None),
                player("spec", SPECTATOR_TEAM, false, None),
            ],
        );
        let sels = build_sels(&s, &[entry("a", Some("a"))], &mut || 0.5);
        assert_eq!(sels.iter().map(|s| s.widget).collect::<Vec<_>>(), vec![0, 1, 2, 3, -1]);
    }

    /// Past four players (the port's big matches) only the local player has a Player Info; the others are on the
    /// row of cards. A spectator does not count.
    #[test]
    fn widgets_big_only_self_has_a_player_info() {
        let teams = [0, 1, 0, 1, 0, 1];
        let players = teams.iter().enumerate().map(|(i, &t)| player(&format!("p{i}"), t, i != 0, None)).collect();
        let s = setup(1, players);
        assert!(is_big(&s));
        let sels = build_sels(&s, &[entry("a", Some("a"))], &mut || 0.5);
        assert_eq!(sels.iter().map(|s| s.widget).collect::<Vec<_>>(), vec![0, -1, -1, -1, -1, -1]);
        let mut s = setup(2, (0..4).map(|i| player(&format!("p{i}"), i, i != 0, None)).collect());
        s.players.push(player("spec", SPECTATOR_TEAM, false, None));
        assert!(!is_big(&s));
        let l = Layout::of(2, &build_sels(&s, &[entry("a", Some("a"))], &mut || 0.5));
        assert!(!l.big);
    }

    /// A custom Versus lobby's match of 3 or 4 teams (the port's own), of 3 to 8 players: the row of cards whatever
    /// the count (the scene's line-up has two sides), only the local player with a Player Info, the cards grouped by
    /// team in team order (the local player's first) with the end of each team marked. Free For All of four and two
    /// teams of four keep theirs; two teams of four a side are grouped the same way.
    #[test]
    fn more_teams_take_the_row_of_cards_grouped_by_team() {
        let of = |teams: &[u8]| {
            let players = teams.iter().enumerate().map(|(i, &t)| player(&format!("p{i}"), t, i != 0, None)).collect();
            setup(1, players)
        };
        for teams in [&[0, 1, 2][..], &[0, 1, 2, 3], &[0, 1, 2, 0], &[0, 1, 2, 0, 1, 2], &[0, 1, 2, 3, 0, 1, 2, 3]] {
            let s = of(teams);
            assert!(many_teams(&s) && is_big(&s), "{teams:?}");
            let sels = build_sels(&s, &[entry("a", Some("a"))], &mut || 0.5);
            let widgets: Vec<i32> = sels.iter().map(|s| s.widget).collect();
            assert_eq!(widgets[0], 0);
            assert!(widgets[1..].iter().all(|&w| w == -1), "{teams:?}: {widgets:?}");
            let order = face_off::card_order(&s, &sels);
            assert_eq!(order.len(), teams.len(), "a card per player");
            let by_team: Vec<u8> = order.iter().map(|&(a, _)| teams[a]).collect();
            assert!(by_team.windows(2).all(|w| w[0] <= w[1]), "{teams:?}: grouped {by_team:?}");
            let ends: Vec<bool> = order.iter().map(|&(_, e)| e).collect();
            let want: Vec<bool> =
                (0..by_team.len()).map(|i| by_team.get(i + 1).is_some_and(|&n| n != by_team[i])).collect();
            assert_eq!(ends, want);
        }
        assert_eq!(
            face_off::card_order(&of(&[0, 1, 2, 0, 1, 2]), &build_sels(&of(&[0, 1, 2, 0, 1, 2]), &[], &mut || 0.5))
                .iter()
                .map(|&(a, _)| a)
                .collect::<Vec<_>>(),
            vec![0, 3, 1, 4, 2, 5]
        );
        // Two teams and Free For All are not more teams; two teams of four are grouped by side, the local one first.
        assert!(!many_teams(&of(&[0, 1, 0, 1])) && !is_big(&of(&[0, 1, 0, 1])));
        let ffa = setup(2, (0..4).map(|i| player(&format!("p{i}"), i, i != 0, None)).collect());
        assert!(!many_teams(&ffa) && !is_big(&ffa));
        let big = of(&[0, 1, 0, 1, 0, 1, 0, 1]);
        let order = face_off::card_order(&big, &build_sels(&big, &[], &mut || 0.5));
        assert_eq!(
            order.iter().map(|&(a, e)| (a, e)).collect::<Vec<_>>(),
            [0, 2, 4, 6, 1, 3, 5, 7].iter().enumerate().map(|(i, &a)| (a, i == 3)).collect::<Vec<_>>()
        );
        let mut theirs = of(&[0, 1, 0, 1, 0, 1]);
        theirs.me = 1;
        let order = face_off::card_order(&theirs, &build_sels(&theirs, &[], &mut || 0.5));
        assert_eq!(order.iter().map(|&(a, _)| a).collect::<Vec<_>>(), vec![1, 3, 5, 0, 2, 4]);
        // Free for all of eight: player order, no team's end
        let ffa = setup(2, (0..8).map(|i| player(&format!("p{i}"), i, i != 0, None)).collect());
        let order = face_off::card_order(&ffa, &build_sels(&ffa, &[], &mut || 0.5));
        assert_eq!(order, (0..8).map(|a| (a, false)).collect::<Vec<_>>());
    }

    #[test]
    fn three_against_one_shows_four_cards_from_either_side() {
        for teams in [[0, 1, 0, 0], [1, 0, 1, 1]] {
            for me in 0..4 {
                let mut players: Vec<_> =
                    teams.iter().enumerate().map(|(i, &t)| player(&format!("p{i}"), t, i != me, None)).collect();
                players.push(player("spec", SPECTATOR_TEAM, false, None));
                let mut s = setup(1, players);
                s.me = me;
                assert!(is_big(&s) && !many_teams(&s));
                let sels = build_sels(&s, &[entry("a", Some("a"))], &mut || 0.5);
                for (i, sel) in sels.iter().enumerate() {
                    assert_eq!(sel.widget, if i == me { 0 } else { -1 });
                }
                let expected = if me == 1 {
                    [(1, true), (0, false), (2, false), (3, false)]
                } else {
                    [(0, false), (2, false), (3, true), (1, false)]
                };
                assert_eq!(face_off::card_order(&s, &sels), expected);
            }
        }
    }

    /// A custom Versus lobby's 2v1: three players, team = slot % 2.
    fn two_v_one(me: usize) -> (Vec<Sel>, Layout) {
        let mut s =
            setup(1, vec![player("p0", 0, me != 0, None), player("p1", 1, me != 1, None), player("p2", 0, true, None)]);
        s.me = me;
        let sels = build_sels(&s, &[entry("a", Some("a"))], &mut || 0.5);
        let layout = Layout::of(1, &sels);
        (sels, layout)
    }

    #[test]
    fn two_v_one_local_on_the_pair() {
        let (sels, l) = two_v_one(0);
        // Self 0, the lone enemy 1, the ally 2; no fourth player.
        assert_eq!(sels.iter().map(|s| s.widget).collect::<Vec<_>>(), vec![0, 1, 2]);
        assert!(!l.lone_own() && l.lone_enemy());
        assert!(l.absent(3) && !l.absent(0) && !l.absent(1) && !l.absent(2));
        // The lone enemy stands in the 1v1 opponent's preview slot.
        assert_eq!(l.preview_index(1), 3);
        assert_eq!(l.preview_index(2), 2);
        assert_eq!(l.revealed(), vec![1]);
        assert_eq!([0, 1, 2, 3].map(|s| l.event_widget(s)), [Some(0), None, Some(2), Some(1)]);
        // P0 and P2 keep the 2v2 points, P1 and P3 take the 1v1 one's.
        assert_eq!(l.stand_in(0), PERK_STAND_IN[1][0]);
        assert_eq!(l.stand_in(1), PERK_STAND_IN[1][1]);
        assert_eq!(l.stand_in(2), PERK_STAND_IN[0][2]);
    }

    #[test]
    fn two_v_one_local_alone() {
        let (sels, l) = two_v_one(1);
        // Slot 0 and 2 are the enemies (1 and 3), the local player 0; no ally.
        assert_eq!(sels.iter().map(|s| s.widget).collect::<Vec<_>>(), vec![1, 0, 3]);
        assert!(l.lone_own() && !l.lone_enemy());
        assert!(l.absent(2) && !l.absent(3));
        assert_eq!(l.preview_index(1), 1);
        assert_eq!(l.preview_index(3), 3);
        assert_eq!(l.revealed(), vec![1, 3]);
        assert_eq!([0, 1, 2, 3].map(|s| l.event_widget(s)), [Some(0), Some(1), None, Some(3)]);
        assert_eq!(l.stand_in(0), PERK_STAND_IN[0][0]);
        assert_eq!(l.stand_in(2), PERK_STAND_IN[1][2]);
    }

    #[test]
    fn full_and_one_v_one_layouts_as_before() {
        let full = Layout { style: 1, filled: [true; 4], big: false };
        assert_eq!(full.revealed(), vec![1, 3]);
        assert_eq!([0, 1, 2, 3].map(|s| full.event_widget(s)), [Some(0), Some(1), Some(2), Some(3)]);
        assert_eq!((0..4).map(|i| full.stand_in(i)).collect::<Vec<_>>(), PERK_STAND_IN[1].to_vec());
        let duel = Layout { style: 0, filled: [true, true, false, false], big: false };
        assert_eq!(duel.preview_index(1), 3);
        assert_eq!(duel.revealed(), vec![1]);
        assert!(!duel.absent(2) && !duel.lone_own());
        assert_eq!([0, 1, 2, 3].map(|s| duel.event_widget(s)), [Some(0), Some(2), Some(1), Some(3)]);
    }

    #[test]
    fn widgets_ffa_enemies_count_up_from_one() {
        let s = setup(2, vec![player("me", 0, false, None), player("a", 1, true, None), player("b", 2, true, None)]);
        let sels = build_sels(&s, &[entry("a", Some("a"))], &mut || 0.0);
        assert_eq!(sels.iter().map(|s| s.widget).collect::<Vec<_>>(), vec![0, 1, 2]);
    }

    #[test]
    fn a_bot_with_no_ported_fighter_rolls_among_the_ported_ones_and_loses_the_row_skin() {
        let mut p = player("b", 1, true, Some("gone"));
        p.skin = "S02".into();
        let s = setup(0, vec![player("me", 0, false, None), p]);
        let roster = [entry("a", Some("a")), entry("c", Some("c"))];
        let sels = build_sels(&s, &roster, &mut || 0.99);
        assert_eq!(sels[1].character.as_ref().map(|c| c.slug.as_str()), Some("c"));
        assert_eq!(sels[1].skin, "");
        let mut q = player("b", 1, true, Some("a"));
        q.skin = "S02".into();
        let kept = build_sels(&setup(0, vec![player("me", 0, false, None), q]), &roster, &mut || 0.0);
        assert_eq!(kept[1].skin, "S02");
    }

    #[test]
    fn a_world_point_id_reads_like_the_tses_patterns() {
        assert_eq!(point_id("PerkInfo3"), Some((true, 2)));
        assert_eq!(point_id("perkinfo1"), Some((true, 0)));
        assert_eq!(point_id("CheckMark4"), Some((false, 3)));
        assert_eq!(point_id("checkmark4"), None);
        assert_eq!(point_id("CheckMark5"), None);
        assert_eq!(point_id("PerkInfo0"), None);
    }

    #[test]
    fn a_bot_unlocks_the_signature_and_three_general_perks() {
        let slots = unlock_slots(Some("sig".into()), &["a".into(), "b".into(), "c".into(), "d".into()]);
        assert_eq!(slots, vec![Some("sig".into()), Some("a".into()), Some("b".into()), Some("c".into())]);
        assert_eq!(unlock_slots(None, &[]), vec![None, None, None, None]);
    }

    #[test]
    fn each_state_hides_all_but_its_exceptions() {
        assert_eq!(hide_except(1), &["DoubleRewardContainer"]);
        assert_eq!(hide_except(7), &["UI_Perks_LoadoutAllyPreview"]);
        assert!(hide_except(10).is_empty());
        assert_eq!(hide_except(4).len(), 4);
    }

    #[test]
    fn the_ffa_face_off_has_its_own_times() {
        assert_eq!(FACE_OFF_TIMES_FFA[3], ("ShowFFA", 1.4667));
        assert_eq!(FACE_OFF_TIMES[3], ("ShowVS", 1.4667));
    }

    fn names(w: &crate::bundle::WData, out: &mut Vec<String>) {
        out.push(w.n.clone());
        for c in &w.c {
            names(c, out);
        }
        for c in w.ns.values() {
            names(c, out);
        }
    }

    /// Every widget the controller looks up by name is in UI_PreMatch's tree (`find` panics on a missing name).
    /// Needs the dev store; without one it says so and passes.
    #[test]
    fn the_names_the_controller_finds_are_in_the_bundle() {
        let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else {
            eprintln!("no dev store: skipped");
            return;
        };
        let Ok(bundle) = crate::Bundle::load(&store, "menu") else {
            eprintln!("no menu bundle: skipped");
            return;
        };
        let Some(class) = bundle.widgets.get("UI_PreMatch") else {
            eprintln!("no UI_PreMatch in the bundle: skipped");
            return;
        };
        let mut all = Vec::new();
        names(&class.root, &mut all);
        let mut wanted: Vec<String> = HIDE_LIST.iter().map(|s| s.to_string()).collect();
        wanted.extend(LOADOUTS.iter().map(|s| s.to_string()));
        wanted.extend(
            [
                "UI_PM_StateInfo",
                "UI_PM_ModeLabel",
                "Btn_BackToCustomLobby",
                "Button_WaitInLab",
                "SizeBox_2",
                "CanvasPanel_",
                "VO_Clickable",
                "inputLabels",
                "inputLabel_MoveList",
                "InputContainer",
                "GN_PerkSpacer",
                "GlobalNavSpacer",
                "UI_QuestTabs",
                "playerInfoSoloSpacer",
                "playerInfoTeamSpacer",
            ]
            .map(String::from),
        );
        wanted.extend((0..4).map(|i| format!("UI_PM_PlayerInfo_{i}")));
        let missing: Vec<&String> = wanted.iter().filter(|n| !all.contains(n)).collect();
        assert!(missing.is_empty(), "not in UI_PreMatch: {missing:?}");
    }

    /// The screen's words are in the player's Game.locres, the queue bots' icons in the catalogue, and the menu
    /// bundle has the gameplay tips, each in Game.locres (needs the dev store: skipped without it).
    #[test]
    fn the_words_icons_and_tips_are_in_the_store() {
        let Ok(store) = mvs_store::Store::open(mvs_store::dev_store_dir()) else { return };
        let (Ok(text), Ok(bundle)) = (crate::text::GameText::load(&store), crate::Bundle::load(&store, "menu")) else {
            return;
        };
        let mut keys = vec![
            TEXT_WAITING_PARTY,
            TEXT_MATCHMAKING,
            TEXT_MATCH_FOUND,
            TEXT_PREPARING_MM,
            TEXT_CANCEL_MM,
            TEXT_CANCELLING_MM,
            TEXT_SELECT_FIGHTER,
            TEXT_WAITING_OTHERS,
            TEXT_WAITING_OTHERS_PERKS,
            TEXT_REVEALING_PERKS,
            TEXT_WAITING,
            TEXT_SELECT_PERKS,
            TEXT_MATCH_STARTING,
            TEXT_DISCONNECTED,
            TEXT_LABEL_SELECT,
            TEXT_LABEL_BACK,
            NAV_EXIT_ARCADE_REMATCH,
            // WBP_MatchOptions SelectedLabel ({mode}:, Normal)
            "CDC94FB34FC59D8BC2BEDDB0B8C255ED",
            "40307D3A4C151424C26AB188EC2891FE",
        ];
        keys.extend(NAV_EXIT_TEXT);
        let missing: Vec<&str> = keys.into_iter().filter(|k| text.get("", k).is_none()).collect();
        assert!(missing.is_empty(), "not in Game.locres: {missing:?}");
        assert_eq!(text.get("", TEXT_SELECT_PERKS), Some("Select Perks"));
        let c = crate::menu::hydra::cosmetics_in(&bundle).expect("the catalogue");
        for id in ["bot1", "bot2", "bot3"] {
            let icon = queue_bot_icon(id).expect("an icon");
            assert!(
                c.profile_icon.iter().any(|e| crate::menu::lobby::loadout::asset_name(&e.path) == icon),
                "{icon} not in the catalogue"
            );
        }
        // every icon a custom game's bot can draw (a slug) finds its picture
        let pool = crate::menu::lobby::loadout::BotPool::of(c);
        assert!(!pool.icons.is_empty());
        let texture = |name: &str| bundle.textures.get(name).map(|t| t.entry().to_string());
        let blank: Vec<&String> =
            pool.icons.iter().filter(|s| banner_icon_texture(c, BannerIconOf::Slug(s), texture).is_none()).collect();
        assert!(blank.is_empty(), "bot icons with no picture: {blank:?}");
        let tips = &bundle.menu.as_ref().expect("the menu data").gameplay_tips;
        assert_eq!(tips.len(), 25);
        assert!(tips.iter().all(|k| text.get("", k).is_some_and(|t| !t.is_empty())));
    }

    #[test]
    fn the_session_is_set_and_cleared() {
        set_session(Some(PreMatchSetup { me: 1, ..PreMatchSetup::default() }));
        assert_eq!(session().map(|s| s.me), Some(1));
        set_session(None);
        assert!(session().is_none());
        let mut prefs = Settings::default();
        assert_eq!(last_chosen(&prefs), None);
        set_last_chosen(&mut prefs, "shaggy".into());
        assert_eq!(last_chosen(&prefs).as_deref(), Some("shaggy"));
    }
}
