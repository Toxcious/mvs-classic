//! The Local Play match start and the way back: PandaGameInstance
//! BPI_LocalPlayBegin (@35771), its homescreen queue entry 14 and BPI_SetIsLocalPlay, and
//! LocalPlayFacilitator.BeginMatch, which makes the match config and the local players from the Local Play
//! preferences (mvs-settings `LocalPlaySettings`) and opens one map of the selection.

use std::cell::RefCell;

use mvs_settings::{LOCAL_PLAY_PADS, LocalPlaySettings, Settings};
use mvs_sim::MatchSetup;
use mvs_sim::setup::{MatchPlayer, Rules, TeamStyle};

use super::lobby::loadout::{self, ring_out_asset_of};
use super::lobby::{LobbyMatch, LocalHuman};
use super::view::MenuView;

/// The menus' local players and pad events (the homescreen queue, the Local Play flag and the started
/// match are the session's).
/// Unverified: kept in a per-thread slot (the menus run on the program's main thread) until the menu host gives it
/// a field of its own.
#[derive(Debug)]
pub struct LocalPlayFlow {
    /// The menus' local players: index = local player, value = the device it holds.
    players: Vec<Option<Device>>,
    /// The device of the last menu input.
    last_menu: InputSource,
    /// Whether a live Local Play screen listens for pad plug / unplug (UI_LocalPlay's
    /// handler is its one listener).
    pad_listener: bool,
    /// The pad events the listener has not heard yet: (pad, connected, the local player that held the pad before the
    /// table changed).
    pad_events: Vec<PadEvent>,
    /// The organiser keeps their pad assignment even when the disconnect happens during a match or results.
    missing_organiser_pad: Option<usize>,
    /// The roster has a keyboard available for the organiser to take over with.
    keyboard_free: bool,
    /// (the port's own) The keyboard that pressed first on the Local Play screen: the 'kbm' player's own, which takes
    /// no seat (`seat_keyboard`); None outside Local Play and until one presses there.
    kbm_keyboard: Option<usize>,
}

/// A pad plugged in or out, as the Local Play screen hears it: `player` is the local
/// player that held the pad when it changed (GetPlayerIdForController before the id moves), None none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PadEvent {
    pub pad: usize,
    pub connected: bool,
    pub player: Option<usize>,
}

/// An input device: 'kbm+pad0' is the build's device 0 (the Lab, a queue, a lobby, online);
/// Deviation: in Local Play the keyboard and mouse are a device of their own (`Kbm`), apart from pad 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    /// The mouse and every keyboard no player holds as its own (`Keyboard`).
    Kbm,
    /// Every keyboard, the mouse and the main pad.
    KbmPad0,
    Pad(usize),
    /// (the port's own) Keyboard n (the window's numbering) alone: a Local Play player on a keyboard of its own. The
    /// build has one keyboard device.
    Keyboard(usize),
}

/// What sent a menu input: the mouse or a keyboard no player holds as its own, a pad by its device index, or (the
/// port's own) keyboard n that a player holds as its own (`keyboard_source`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputSource {
    Kbm,
    Pad(usize),
    Keyboard(usize),
}

/// (the port's own) The source of a key of keyboard `n` (the window's numbering): its own when a player holds it as
/// its own, else the keyboard and mouse's.
pub fn keyboard_source(n: usize) -> InputSource {
    flow(|f| if f.players.contains(&Some(Device::Keyboard(n))) { InputSource::Keyboard(n) } else { InputSource::Kbm })
}

impl Default for LocalPlayFlow {
    fn default() -> LocalPlayFlow {
        LocalPlayFlow {
            players: vec![Some(Device::KbmPad0)],
            last_menu: InputSource::Kbm,
            pad_listener: false,
            pad_events: Vec::new(),
            missing_organiser_pad: None,
            keyboard_free: false,
            kbm_keyboard: None,
        }
    }
}

thread_local! {
    static FLOW: RefCell<LocalPlayFlow> = RefCell::new(LocalPlayFlow::default());
}

fn flow<R>(f: impl FnOnce(&mut LocalPlayFlow) -> R) -> R {
    FLOW.with(|c| f(&mut c.borrow_mut()))
}

// ---------- the menus' local players ----------

/// The menu's local players' devices (None: no device, -1). Outside Local Play only player 0 exists, with the
/// build's device 0. Begin Match keeps them, so slot i's human reads entry i.
pub fn local_player_devices() -> Vec<Option<Device>> {
    flow(|f| f.players.clone())
}

/// True while the Local Play screen is up (`listen_pads`) and its players point with devices of their own. False
/// in the match and its results, whose players keep their devices.
pub fn separate_pointers() -> bool {
    flow(|f| f.pad_listener && f.players.len() > 1)
}

/// At results a guest can back out to the roster if the organiser lost their pad.
pub fn organiser_pad_missing() -> bool {
    flow(|f| f.missing_organiser_pad.is_some())
}

pub fn set_local_player_devices(d: Vec<Option<Device>>) {
    flow(|f| f.players = d);
}

/// The device of the last menu input: the app sets it with each input.
pub fn set_last_menu_device(s: InputSource) {
    flow(|f| f.last_menu = s);
}

/// `first`: the device index of the first standard-mapping pad ('kbm+pad0''s pad), -1 none.
fn holds(d: Device, s: InputSource, first: i64) -> bool {
    match (d, s) {
        (Device::Kbm | Device::KbmPad0, InputSource::Kbm) => true,
        (Device::KbmPad0, InputSource::Pad(p)) => i64::try_from(p).ok() == Some(first),
        (Device::Pad(q), InputSource::Pad(p)) => q == p,
        (Device::Keyboard(a), InputSource::Keyboard(b)) => a == b,
        _ => false,
    }
}

/// UI_Manager UserIndexesForKeyEvent -> InputIndexToLocalUserIndex (@4423): the local player whose device sent the
/// input, the last match winning; None: no player (ProcessInput then does nothing).
pub fn local_player_of(s: InputSource, first: i64) -> Option<usize> {
    flow(|f| {
        if s == InputSource::Kbm && f.missing_organiser_pad.is_some() && f.keyboard_free {
            return Some(0);
        }
        f.players.iter().enumerate().filter(|(_, d)| d.is_some_and(|d| holds(d, s, first))).map(|(i, _)| i).next_back()
    })
}

/// FighterGameInstance GetPlayerIdForController (1410c4fe0): the first local player holding the device.
pub fn player_id_for_device(s: InputSource, first: i64) -> Option<usize> {
    flow(|f| f.players.iter().position(|d| d.is_some_and(|d| holds(d, s, first))))
}

/// UI_Manager ToggleMultiInput (@2539). On: every local player 0..3 made, each with no controller id given the first
/// free one. Off: players 3, 2, 1 removed; player 0 keeps its own.
/// Deviation: the keyboard and mouse are a device of their own. On, a player 0 still on the build's device 0 takes
/// the device of the last menu input, and a player with none the first free device of Kbm, pad 0, pad 1, pad 2, pad 3
/// (free while no player holds it, plugged in or not; the fifth device gets no player). Off, player 0 goes back to
/// 'kbm+pad0', the menus' one player outside Local Play.
pub fn toggle_multi_input(on: bool) {
    if !on {
        flow(|f| {
            f.players = vec![Some(Device::KbmPad0)];
            f.kbm_keyboard = None;
            f.missing_organiser_pad = None;
        });
        return;
    }
    flow(|f| {
        let mut t: Vec<Option<Device>> = (0..4).map(|i| f.players.get(i).copied().flatten()).collect();
        if matches!(t[0], None | Some(Device::KbmPad0)) {
            // (a keyboard's last input is the keyboard and mouse's: the screens set no other)
            t[0] = Some(match f.last_menu {
                InputSource::Kbm | InputSource::Keyboard(_) => Device::Kbm,
                InputSource::Pad(p) => Device::Pad(p),
            });
        }
        let mut free: Vec<Device> = [Device::Kbm, Device::Pad(0), Device::Pad(1), Device::Pad(2), Device::Pad(3)]
            .into_iter()
            .filter(|d| !t.contains(&Some(*d)))
            .collect();
        free.reverse();
        for slot in &mut t {
            if slot.is_none() {
                *slot = free.pop();
            }
        }
        f.players = t;
    });
}

/// (the port's own) A key of keyboard `k` (the window's numbering) went down: the local player it reaches. A keyboard
/// a player holds as its own reaches that player. Else, while the Local Play screen is up (`listen_pads`) with a
/// player on 'kbm': the first keyboard to press there becomes that player's own and the others take a seat, as a pad
/// finds its player there already: the last of players 3, 2, 1 with no device, else the last holding a pad that is
/// not plugged in (`plugged`), whose player has nothing to press with (a pad plugged in later finds a player with none,
/// `pad_connection_changed`). Every other keyboard (none pressed there, a mouse's keyboard interface, a fifth
/// keyboard with no seat left) reaches 'kbm''s player; outside Local Play that is 'kbm+pad0''s, player 0.
pub fn seat_keyboard(k: usize, first: i64, plugged: impl Fn(usize) -> bool) -> Option<usize> {
    flow(|f| {
        if !f.pad_listener || f.players.contains(&Some(Device::Keyboard(k))) {
            return;
        }
        let Some(kbm) = f.players.iter().position(|d| *d == Some(Device::Kbm)) else { return };
        match f.kbm_keyboard {
            None => f.kbm_keyboard = Some(k),
            Some(own) if own == k => {}
            Some(_) => {
                let free = |want_none: bool| {
                    (1..f.players.len()).rev().find(|&i| match f.players[i] {
                        None => want_none,
                        Some(Device::Pad(p)) => !want_none && !plugged(p),
                        Some(_) => false,
                    })
                };
                if let Some(i) = free(true).or_else(|| free(false)).filter(|&i| i != kbm) {
                    f.players[i] = Some(Device::Keyboard(k));
                }
            }
        }
    });
    local_player_of(keyboard_source(k), first)
}

/// (the port's own) The keyboard number a Local Play player's label shows while players play on more than one
/// keyboard: 1 for 'kbm''s player, then 2 and up for the players on keyboards of their own, in the order the window
/// numbered their keyboards; None for no keyboard or one keyboard alone.
pub fn keyboard_number(player: usize) -> Option<usize> {
    flow(|f| {
        let mut own: Vec<usize> =
            f.players.iter().filter_map(|d| if let Some(Device::Keyboard(k)) = d { Some(*k) } else { None }).collect();
        if own.is_empty() {
            return None;
        }
        own.sort_unstable();
        match f.players.get(player).copied().flatten()? {
            Device::Keyboard(k) => own.iter().position(|&o| o == k).map(|i| i + 2),
            Device::Kbm => Some(1),
            _ => None,
        }
    })
}

/// A guest can leave while the organiser's pad is away. Check the seats after joins and departures.
pub(crate) fn offer_organiser_keyboard(joined: [bool; 4]) {
    flow(|f| {
        f.keyboard_free = f.pad_listener
            && f.missing_organiser_pad.is_some()
            && !f.players.iter().zip(joined).any(|(&d, active)| active && d == Some(Device::Kbm));
    });
}

/// Commit the switch only on an action, so moving the mouse cannot cost a pad player their seat.
pub(crate) fn claim_organiser_keyboard() {
    flow(|f| {
        if !f.keyboard_free {
            return;
        }
        let Some(pad) = f.missing_organiser_pad.take() else { return };
        if let Some(k) = f.players.iter().position(|&d| d == Some(Device::Kbm)) {
            f.players[k] = Some(Device::Pad(pad));
        }
        f.players[0] = Some(Device::Kbm);
    });
}

/// FighterGameInstance HandleControllerConnectionChange (1410c6e40): OnControllerConnectionChange is broadcast first
/// (a live UI_LocalPlay hears it before any id moves: the event is queued for it with the player that held the pad,
/// `take_pad_events`); then a disconnect takes the id from the local player holding it unless that is player 0, and
/// a connect gives it to the first local player with none (the table changes at once).
/// Deviation: a connect of a pad some player holds is no connection change: no event and the table as it is.
/// Unverified: a listener is taken to run inside the call; here the Local Play screen hears the event at its next tick,
/// after the table moved (the player it reads is the one from before the move, as the build's handler sees it).
pub fn pad_connection_changed(pad: usize, connected: bool, first: i64) {
    let s = InputSource::Pad(pad);
    if connected && player_id_for_device(s, first).is_some() {
        flow(|f| {
            // The pad may already be back before the lobby gets a frame to hear about it.
            f.pad_events.retain(|e| e.pad != pad || e.connected || e.player != Some(0));
            if f.missing_organiser_pad == Some(pad) {
                f.missing_organiser_pad = None;
            }
        });
        return;
    }
    let player = player_id_for_device(s, -1);
    flow(|f| {
        if !connected && player == Some(0) {
            f.missing_organiser_pad = Some(pad);
        }
        if f.pad_listener {
            f.pad_events.push(PadEvent { pad, connected, player });
        }
    });
    apply_pad_connection(pad, connected);
}

/// The Local Play screen starts or stops listening for pad changes; stopping drops what it has not heard.
pub fn listen_pads(on: bool) {
    flow(|f| {
        f.pad_listener = on;
        if !on {
            f.pad_events.clear();
            f.keyboard_free = false;
        }
    });
}

/// The pad events queued and not yet heard by the Local Play screen.
pub fn take_pad_events() -> Vec<PadEvent> {
    flow(|f| std::mem::take(&mut f.pad_events))
}

/// The table change that follows the broadcast (see `pad_connection_changed`).
fn apply_pad_connection(pad: usize, connected: bool) {
    let s = InputSource::Pad(pad);
    let at = player_id_for_device(s, -1);
    flow(|f| {
        if !connected {
            if let Some(i) = at.filter(|i| *i > 0) {
                f.players[i] = None;
            }
        } else if let Some(i) = f.players.iter().position(Option::is_none) {
            f.players[i] = Some(Device::Pad(pad));
        }
    });
}

/// The records that play, in slot order: the joined humans, then the bots.
fn lineup_sources(prefs: &LocalPlaySettings, human_ids: &[usize]) -> Vec<usize> {
    let bots = LOCAL_PLAY_PADS..prefs.players.len();
    human_ids.iter().copied().chain(bots).take(lineup_seats(prefs, human_ids)).collect()
}

/// The match's team style. Deviation: (the port's own) Versus takes any split of the players, as a custom lobby's: two
/// teams of one play the build's 1 vs 1, every other split its 2 vs 2 (`LobbyRules::match_shape`).
pub fn match_team_style(prefs: &LocalPlaySettings, human_ids: &[usize]) -> TeamStyle {
    if prefs.team_style == 2 {
        return TeamStyle::FreeForAll;
    }
    match lineup_sources(prefs, human_ids)[..] {
        [a, b] if !prefs.many_teams() && prefs.seat_team(a) != prefs.seat_team(b) => TeamStyle::OneVsOne,
        _ => TeamStyle::TwoVsTwo,
    }
}

/// Map availability with all four pads occupied, used to compare against the custom lobby.
pub fn local_map_plays(bundle: &crate::Bundle, prefs: &LocalPlaySettings, name: &str) -> bool {
    lineup_map_plays(bundle, prefs, &[0, 1, 2, 3], name)
}

/// Joined humans fill the first match slots, then the bots. The preferences reserve four human records even
/// when only one person has joined.
pub fn lineup_seats(prefs: &LocalPlaySettings, human_ids: &[usize]) -> usize {
    (human_ids.len() + prefs.players.len().saturating_sub(LOCAL_PLAY_PADS)).min(prefs.seat_cap())
}

/// Stage select and match start must agree about big matches even when the lobby includes unused human records.
pub fn lineup_map_plays(bundle: &crate::Bundle, prefs: &LocalPlaySettings, human_ids: &[usize], name: &str) -> bool {
    let big = lineup_seats(prefs, human_ids) > LOCAL_PLAY_PADS;
    bundle.match_map_fits(name, match_team_style(prefs, human_ids), big)
}

/// D8 TranslateTeamStyleToGameModeAlias (exec 14087d9a0): Free For All "FreeForAll", every other style "Versus".
pub fn team_style_alias(style: u8) -> &'static str {
    if style == 2 { "FreeForAll" } else { "Versus" }
}

// ---------- LocalPlayFacilitator.BeginMatch (@1718 -> @15) ----------

/// What BeginMatch makes: the match, its MapData, the gameplay level and the game mode alias.
#[derive(Clone, Debug)]
pub struct LocalPlayStart {
    pub lobby: LobbyMatch,
    pub map: String,
    /// GetLevelAssetPath's ExtensionPart, '' when the menu data lacks it.
    pub level: String,
    pub alias: &'static str,
}

/// LocalPlayFacilitator.BeginMatch (@1718 -> @15): None when a device, team style or map is missing.
/// Deviation: the lobby can start with one to four joined humans and bots in any card. The build always
/// uses two or four humans. Keep the menu player indices for bindings, even if a middle player has left.
pub fn begin_local_lineup(
    view: &MenuView,
    settings: &Settings,
    devices: &[Option<Device>],
    human_ids: &[usize],
    random: &mut dyn FnMut() -> f64,
) -> Option<LocalPlayStart> {
    let prefs = &settings.local_play;
    let style = prefs.team_style;
    let count = lineup_seats(prefs, human_ids);
    if !(1..=2).contains(&style)
        || count < 2
        || human_ids.is_empty()
        || human_ids.len() > count
        || human_ids.iter().any(|&id| id >= LOCAL_PLAY_PADS)
        || human_ids.windows(2).any(|pair| pair[0] >= pair[1])
    {
        return None;
    }
    // SetActiveMatchConfigFromLocalPlaySettings: CreateMatchConfigObject(style, 0, 4, 0, alias) (D9: QueueType 0
    // Unselected, Context 4 Local, ModeDifficulty 0), SetNumRingoutsForWin (0 in FFA, @440), SetMatchDuration(Time)
    // @579, SetAllowHazards @674. (the port's) QueueType and Context have no field in MatchSetup: nothing in the
    // port reads them; MatchSetup.local_play is the match flow's flag.
    let alias = team_style_alias(style);
    // BPI_CreateLocalPlayers (PGI @28113): local players 0..{1,3,3,1}[style], "Player n" each (CreatePlayerData
    // @18330; N4: the player index is the local player's)
    // The match slots are dense. A player keeps the preferences of their input device, not their card position.
    // Deviation: (the port's own) Versus of three or four teams (the Teams row, `LocalPlaySettings::teams`) take two
    // seats a team at the most (`seat_cap`) and name the count in the set-up (`MatchSetup::teams`), as a custom
    // lobby's; the build's Teams has two teams.
    let sources = lineup_sources(prefs, human_ids);
    let numbers = crate::hud::LocalPlayNumbers::new(&view.text);
    let mut players = Vec::new();
    let mut usernames = Vec::new();
    let mut humans = Vec::new();
    let perk_ids = &view.bundle.menu.as_ref()?.perks;
    for (i, &source) in sources.iter().enumerate() {
        let s = prefs.players.get(source)?;
        // SetPlayerSelections (@1286): AssignPlayerAndTeamIndex(index, teamIndex) @55, AssignFighter of the slug's
        // CharacterData @218, AssignSkin @641 (the skin skinReference loads @524: a path no skin of the fighter has
        // loads none, the default), the perks @1561-1681 (a slug the data lacks is a null entry, which the match
        // drops: perk_list). The ring-out VFX @285-479 from the slot's ringoutSlug and the taunts (no match-side
        // class reads the LocalPlay taunt slugs: every fighter of a character takes this machine's one Hydra set)
        // are put in below.
        let catalog = if source >= LOCAL_PLAY_PADS { view.roster() } else { view.local_roster() };
        let entry = catalog.iter().find(|r| r.slug == s.character_slug);
        let fighter = entry.and_then(|e| e.fighter.as_deref());
        if fighter.is_none() {
            eprintln!(
                "menu: Local Play player {i}: character {} is not one the port has, the default one plays",
                if s.character_slug.is_empty() { "(none)" } else { &s.character_slug }
            );
        }
        let perks: Vec<String> = s
            .perk_slugs
            .iter()
            .map(|slug| {
                if slug.is_empty() {
                    String::new()
                } else {
                    #[cfg(feature = "custom-fighters")]
                    if slug.contains('#') {
                        return crate::menu::custom_content::perk_by_slug(view, slug)
                            .filter(|p| p.fighter.as_deref() == fighter)
                            .map(|p| p.slug.clone())
                            .unwrap_or_default();
                    }
                    perk_ids.iter().find(|(_, p)| p.slug == *slug).map(|(k, _)| k.clone()).unwrap_or_default()
                }
            })
            .collect();
        // (a path compared without case, as the soft reference's FName; the port's default skin carries '')
        let fi = fighter.and_then(|f| view.fighters().get(f));
        let skin = if s.skin_reference.is_empty() {
            String::new()
        } else {
            let name = fi
                .and_then(|f| f.skins.iter().find(|k| k.path.eq_ignore_ascii_case(&s.skin_reference)))
                .map_or("", |k| k.name.as_str());
            loadout::picked_skin(fi, name)
        };
        // In Free For All every match slot is a distinct team, even when some devices did not join.
        let bot = source >= LOCAL_PLAY_PADS;
        let team = if style == 1 { prefs.seat_team(source) } else { u8::try_from(i).ok()? };
        players.push(MatchPlayer {
            bot,
            difficulty: bot.then(|| mvs_sim::math::narrow(f64::from(s.bot_difficulty.clamp(2, 6) - 2))),
            team: Some(team),
            character: fighter.map(str::to_string),
            skin: (!skin.is_empty()).then_some(skin),
            perks: mvs_sim::setup::perk_list(&perks),
            ..MatchPlayer::default()
        });
        usernames.push(if bot {
            mvs_protocol::lobby_rules::bot_name(fighter.unwrap_or(""))
        } else {
            numbers.named(source, &s.username).username
        });
        if !bot {
            let device = devices.get(source).copied().flatten()?;
            humans.push(LocalHuman { slot: i, device, set: source });
        }
    }
    // Maps: GetMapsFromSlugs(prefs Maps), Array_Random, LoadAsset -> OnLoad (@1723), of the selection the maps in
    // the style's rotation (the map step ticks no other: `Bundle::map_fits`)
    // (the port's own big matches: of the selection, the maps whose stage holds one; a selection with none
    // plays on any of Local Play's maps that holds one, so the match the screen faded out for starts)
    let team_style = match_team_style(prefs, human_ids);
    let big = count > LOCAL_PLAY_PADS;
    let plays = |n: &&String| lineup_map_plays(&view.bundle, prefs, human_ids, n);
    let maps = &view.bundle.menu.as_ref()?.maps;
    let mut names: Vec<&String> = prefs
        .maps
        .iter()
        .filter_map(|slug| {
            if mvs_stage::is_custom_map(slug) {
                maps.get_key_value(slug).map(|(name, _)| name)
            } else {
                maps.iter().find(|(_, m)| m.slug == *slug).map(|(n, _)| n)
            }
        })
        .filter(plays)
        .collect();
    if names.is_empty() && big && !prefs.maps.iter().any(|slug| mvs_stage::is_custom_map(slug)) {
        names = view.offline_maps().iter().filter(plays).collect();
    }
    if names.is_empty() {
        return None;
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let pick = ((random() * names.len() as f64).floor() as usize).min(names.len() - 1);
    let map = names[pick].clone();
    let level = maps.get(&map).map(|m| m.level.clone()).unwrap_or_default(); // MapData.Level (GetLevelAssetPath)
    let mut setup = MatchSetup {
        team_style,
        players,
        rules: Some(Rules {
            knockouts_to_win: if style == 2 { 0.0 } else { mvs_sim::math::narrow(f64::from(prefs.ringouts)) },
            duration: mvs_sim::math::narrow(f64::from(prefs.time)),
            stocks: false,
        }),
        flow: true,
        allow_hazards: prefs.hazards,
        local_play: true,
        teams: prefs.many_teams().then_some(prefs.teams),
        ..MatchSetup::default()
    };
    let drawable = |c: &str| view.fighters().contains_key(c);
    loadout::ported_setup(&mut setup, &drawable);
    loadout::with_local_loadout(
        &mut setup,
        &settings.hydra,
        view.local_roster(),
        &mut |_, i| ring_out_asset_of(&settings.hydra, &prefs.players[sources[i]].ringout_slug),
        &mut |_, i| prefs.players[sources[i]].banner_slug.clone(),
        &mut |p, i| (!p.bot).then(|| crate::menu::prefs::sim_input_prefs(&settings.input, sources[i])),
    );
    let lobby = LobbyMatch { setup, me: 0, usernames, map: Some(map.clone()), humans: Some(humans), lobby: None };
    // OnLoad @1877: BPI_SetIsLocalPlay(true); BPI_SetMatchState("InMatch") @1994 (the port's match state is the
    // program's)
    Some(LocalPlayStart { lobby, map, level, alias })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bundle::{Bundle, FighterInfo, MapData, MenuData, RosterEntry};
    use crate::text::GameText;
    use std::sync::Arc;

    /// A view of one fighter and two maps: `map_big` on a stage that holds a big Free For All, `map_small` not.
    fn eight_seat_view() -> MenuView {
        let map = |slug: &str, level: &str| MapData {
            slug: slug.to_owned(),
            level: level.to_owned(),
            levels: vec![level.to_owned()],
            rotations: vec!["CustomDuos".to_owned(), "CustomFreeForAll".to_owned()],
            ..MapData::default()
        };
        let menu = MenuData {
            roster: vec![RosterEntry {
                slug: "character_shaggy".to_owned(),
                fighter: Some("shaggy".to_owned()),
                ..RosterEntry::default()
            }],
            fighters: [(
                "shaggy".to_owned(),
                FighterInfo { slug: "character_shaggy".to_owned(), ..FighterInfo::default() },
            )]
            .into_iter()
            .collect(),
            maps: [("map_big".to_owned(), map("s_big", "L_big")), ("map_small".to_owned(), map("s_small", "L_small"))]
                .into_iter()
                .collect(),
            offline_maps: vec!["map_big".to_owned(), "map_small".to_owned()],
            offline_maps_local: vec!["map_big".to_owned(), "map_small".to_owned()],
            ..MenuData::default()
        };
        let bundle = Bundle {
            menu: Some(menu),
            stages: vec![("L_big".to_owned(), "big".to_owned()), ("L_small".to_owned(), "small".to_owned())],
            big_stages: vec![("big".to_owned(), TeamStyle::FreeForAll), ("big".to_owned(), TeamStyle::TwoVsTwo)],
            ..Bundle::default()
        };
        MenuView::new(Arc::new(bundle), Arc::new(GameText::default()), [1920, 1080])
    }

    #[test]
    fn an_eight_seat_free_for_all_fills_the_seats_past_the_pads_with_bots() {
        let view = eight_seat_view();
        let mut settings = Settings::default();
        let lp = &mut settings.local_play;
        lp.team_style = 2;
        lp.maps = vec!["s_small".to_owned(), "s_big".to_owned()];
        lp.players = (0..8usize)
            .map(|i| mvs_settings::LocalPlayPlayer {
                character_slug: "character_shaggy".to_owned(),
                team_index: if i < 4 { u8::try_from(i).expect("a seat") } else { 0 },
                ..mvs_settings::LocalPlayPlayer::seat(i)
            })
            .collect();
        let devices: Vec<Option<Device>> = (0..4).map(|p| Some(Device::Pad(p))).collect();
        let full =
            |s: &Settings, r: f64| begin_local_lineup(&view, s, &devices, &[0, 1, 2, 3], &mut || r).expect("a start");
        for r in [0.0, 0.99] {
            let start = full(&settings, r);
            let setup = &start.lobby.setup;
            assert_eq!(setup.team_style, TeamStyle::FreeForAll);
            assert_eq!(setup.players.len(), 8);
            let bots: Vec<bool> = setup.players.iter().map(|p| p.bot).collect();
            assert_eq!(bots, [false, false, false, false, true, true, true, true]);
            let teams: Vec<Option<u8>> = setup.players.iter().map(|p| p.team).collect();
            assert_eq!(teams, (0..8).map(Some).collect::<Vec<_>>(), "a team per seat");
            // (Medium, the default seat's difficulty: BotBehavior 4, the lobby's 2)
            assert!(setup.players[4..].iter().all(|p| p.difficulty == Some(2.0)));
            assert_eq!(start.lobby.usernames.len(), 8);
            assert_eq!(start.lobby.humans.as_ref().map(Vec::len), Some(4), "the pads hold the first four");
            assert_eq!(start.map, "map_big", "only the map whose stage holds eight");
        }
        // Teams: new seats past the pads alternate, so the sides come out even; a saved team past the two is the
        // alternating default
        let mut teams = settings.clone();
        teams.local_play.team_style = 1;
        teams.local_play.players = (0..8)
            .map(|i| mvs_settings::LocalPlayPlayer {
                character_slug: "character_shaggy".to_owned(),
                ..mvs_settings::LocalPlayPlayer::seat(i)
            })
            .collect();
        teams.local_play.players[2].team_index = 3;
        let start = full(&teams, 0.0);
        let got: Vec<Option<u8>> = start.lobby.setup.players.iter().map(|p| p.team).collect();
        assert_eq!(got, [0, 1, 0, 1, 0, 1, 0, 1].map(Some));
        assert_eq!(start.lobby.setup.team_style, TeamStyle::TwoVsTwo);
        // Three teams: six seats, two a team. Bots keep the teams chosen on their cards.
        let mut three = teams.clone();
        three.local_play.teams = 3;
        for (p, t) in three.local_play.players.iter_mut().zip([0, 1, 2, 0, 2, 1]) {
            p.team_index = t;
        }
        let start = full(&three, 0.0);
        let setup = &start.lobby.setup;
        let got: Vec<Option<u8>> = setup.players.iter().map(|p| p.team).collect();
        assert_eq!(got, [0, 1, 2, 0, 2, 1].map(Some), "the seats past six sit out");
        assert_eq!((setup.teams, mvs_sim::setup::team_count(setup)), (Some(3), 3));
        assert!(mvs_sim::setup::many_teams(setup));
        assert_eq!(start.map, "map_big", "six seats: a stage that holds a big 2v2");
        // two teams name no count
        assert_eq!(full(&teams, 0.0).lobby.setup.teams, None);
        // no selected map holds eight: the match plays on one of Local Play's maps that does
        settings.local_play.maps = vec!["s_small".to_owned()];
        let start = full(&settings, 0.0);
        assert_eq!(start.map, "map_big");
        // A disabled or missing package never silently becomes a different map.
        settings.local_play.maps = vec!["map_stage_missing".to_owned()];
        assert!(begin_local_lineup(&view, &settings, &devices, &[0, 1, 2, 3], &mut || 0.0).is_none());
        settings.local_play.maps = vec!["s_small".to_owned()];
        // four seats play on the selected one
        settings.local_play.players.truncate(4);
        let start = full(&settings, 0.0);
        assert_eq!(start.map, "map_small");
    }

    #[test]
    fn sparse_devices_keep_their_bindings_and_bots_fill_only_the_requested_seats() {
        let view = eight_seat_view();
        let mut settings = Settings::default();
        settings.input.players[2].fastfall_type = 1;
        settings.local_play.maps = vec!["s_small".to_owned()];
        settings.local_play.players = (0..5)
            .map(|i| mvs_settings::LocalPlayPlayer {
                character_slug: "character_shaggy".to_owned(),
                bot_difficulty: 6,
                ..mvs_settings::LocalPlayPlayer::seat(i)
            })
            .collect();
        let devices = [Some(Device::Kbm), None, Some(Device::Pad(3))];
        let start = |s: &Settings, ids: &[usize]| begin_local_lineup(&view, s, &devices, ids, &mut || 0.0);
        settings.local_play.team_style = 1;
        settings.local_play.players[2].team_index = 0;
        settings.local_play.players[4].team_index = 1;
        let duel = start(&settings, &[2]).expect("one pad against a bot").lobby;
        assert_eq!(duel.setup.players.len(), 2);
        assert_eq!(duel.setup.team_style, TeamStyle::OneVsOne, "one player a side is the build's 1 vs 1");
        assert_eq!(duel.setup.players[0].input.fastfall, 1);
        assert_eq!(duel.setup.players[1].difficulty, Some(4.0));
        assert_eq!(duel.setup.players[1].team, Some(1));
        assert!(start(&settings, &[]).is_none());
        assert!(start(&settings, &[1]).is_none(), "missing device");
        assert!(start(&settings, &[2, 2]).is_none(), "duplicate human");

        settings.local_play.team_style = 2;
        settings.local_play.players[0].username = "SAM  ".into();
        settings.local_play.players[1].username = "GONE ".into();
        settings.local_play.players[2].username = "P3   ".into();
        let ffa = start(&settings, &[0, 2]).expect("three-player FFA").lobby;
        assert_eq!(ffa.usernames[..2], ["SAM", "P3"], "the test bundle has no long player numbers");
        settings.local_play.players[2].username = "LEX  ".into();
        let named = start(&settings, &[0, 2]).unwrap().lobby;
        assert_eq!(named.usernames[..2], ["SAM", "LEX"]);
        let people = ffa.humans.unwrap();
        assert_eq!(people.len(), 2);
        assert_eq!((people[0].slot, people[0].device, people[0].set), (0, Device::Kbm, 0));
        assert_eq!((people[1].slot, people[1].device, people[1].set), (1, Device::Pad(3), 2));
        let teams: Vec<_> = ffa.setup.players.iter().map(|p| p.team).collect();
        assert_eq!(teams, [Some(0), Some(1), Some(2)]);
        assert!(ffa.setup.players[2].bot);
        assert_eq!(ffa.map.as_deref(), Some("map_small"));

        settings.local_play.team_style = 1;
        let mut bot = settings.local_play.players[4].clone();
        bot.team_index = 1;
        settings.local_play.players[4] = bot.clone();
        settings.local_play.players.push(bot.clone());
        let outnumbered = start(&settings, &[0]).expect("one against two").lobby.setup;
        let teams: Vec<_> = outnumbered.players.iter().map(|p| p.team).collect();
        assert_eq!((outnumbered.team_style, teams), (TeamStyle::TwoVsTwo, vec![Some(0), Some(1), Some(1)]));
        let pairs = start(&settings, &[0, 2]).expect("two friends against two bots").lobby;
        let teams: Vec<_> = pairs.setup.players.iter().map(|p| (p.bot, p.team)).collect();
        assert_eq!(teams, [(false, Some(0)), (false, Some(0)), (true, Some(1)), (true, Some(1))]);
        settings.local_play.team_style = 2;
        settings.local_play.players.resize(11, bot);
        let full = start(&settings, &[0]).expect("seven bots");
        assert_eq!(full.lobby.setup.players.iter().filter(|p| p.bot).count(), 7);
        assert_eq!(full.map, "map_big");
    }

    #[test]
    fn the_stage_select_closes_the_maps_a_big_match_passes_over() {
        let view = eight_seat_view();
        let mut lp = mvs_settings::LocalPlaySettings { team_style: 1, teams: 3, ..Default::default() };
        lp.players = (0..6).map(mvs_settings::LocalPlayPlayer::seat).collect();
        let plays = |lp: &mvs_settings::LocalPlaySettings| {
            ["map_big", "map_small"].map(|m| local_map_plays(&view.bundle, lp, m))
        };
        assert_eq!(lineup_seats(&lp, &[0, 1, 2, 3]), 6);
        assert_eq!(plays(&lp), [true, false], "six seats: only the stage that holds a big 2v2");
        lp.players.truncate(4);
        assert_eq!(plays(&lp), [true, true], "the pads' four fit every map of the style");
        lp.teams = 2;
        assert_eq!(match_team_style(&lp, &[0, 1]), TeamStyle::OneVsOne);
        assert!(lineup_map_plays(&view.bundle, &lp, &[0, 1], "map_small"), "a 1 vs 1 takes a CustomDuos map");
        lp.teams = 3;
        assert_eq!(match_team_style(&lp, &[0, 1]), TeamStyle::TwoVsTwo, "never a 1 vs 1 with three teams");
    }

    #[test]
    fn free_for_all_has_its_own_alias() {
        assert_eq!(team_style_alias(2), "FreeForAll");
        assert_eq!(team_style_alias(1), "Versus");
    }

    #[test]
    fn multi_input_gives_each_player_a_free_device() {
        set_local_player_devices(vec![Some(Device::KbmPad0)]);
        set_last_menu_device(InputSource::Kbm);
        toggle_multi_input(true);
        assert_eq!(
            local_player_devices(),
            vec![Some(Device::Kbm), Some(Device::Pad(0)), Some(Device::Pad(1)), Some(Device::Pad(2))]
        );
        assert_eq!(local_player_of(InputSource::Pad(1), 0), Some(2));
        assert_eq!(player_id_for_device(InputSource::Kbm, 0), Some(0));
        toggle_multi_input(false);
        assert_eq!(local_player_devices(), vec![Some(Device::KbmPad0)]);
    }

    #[test]
    fn a_keyboard_takes_a_player_in_local_play_only() {
        set_local_player_devices(vec![Some(Device::KbmPad0)]);
        // outside Local Play every keyboard is player 0's, and none is seated
        assert_eq!(seat_keyboard(2, 0, |_| false), Some(0));
        assert_eq!(local_player_devices(), vec![Some(Device::KbmPad0)]);
        assert_eq!(keyboard_number(0), None);
        set_last_menu_device(InputSource::Kbm);
        toggle_multi_input(true);
        assert_eq!(seat_keyboard(1, 0, |_| false), Some(0), "no Local Play screen up: 'kbm''s player");
        listen_pads(true);
        // keyboard 5 presses first on the screen: it is 'kbm''s own, no seat
        let plugged = |p: usize| p == 0;
        assert_eq!(seat_keyboard(5, 0, plugged), Some(0));
        // pad 0 is plugged in: its player waits for it; pads 1 and 2 are not, so their players are free
        assert_eq!(seat_keyboard(1, 0, plugged), Some(3));
        assert_eq!(seat_keyboard(2, 0, plugged), Some(2));
        assert_eq!(seat_keyboard(1, 0, plugged), Some(3), "a seated keyboard keeps its player");
        assert_eq!(seat_keyboard(5, 0, plugged), Some(0), "'kbm''s keyboard takes no seat");
        assert_eq!(seat_keyboard(3, 0, plugged), Some(0), "no seat left but pad 0's: 'kbm''s player");
        assert_eq!(
            local_player_devices(),
            vec![Some(Device::Kbm), Some(Device::Pad(0)), Some(Device::Keyboard(2)), Some(Device::Keyboard(1))]
        );
        assert_eq!(local_player_of(keyboard_source(1), 0), Some(3));
        assert_eq!(local_player_of(keyboard_source(0), 0), Some(0), "a keyboard never pressed there is 'kbm''s");
        assert_eq!([0, 1, 2, 3].map(keyboard_number), [Some(1), None, Some(3), Some(2)]);
        // a player with no device is taken before one holding an unplugged pad
        set_local_player_devices(vec![Some(Device::Kbm), None, Some(Device::Pad(1)), Some(Device::Pad(2))]);
        assert_eq!(seat_keyboard(1, 0, |_| false), Some(1));
        listen_pads(false);
        toggle_multi_input(false);
        assert_eq!(local_player_of(keyboard_source(1), 0), Some(0));
    }

    #[test]
    fn a_mouse_keyboard_pressed_before_local_play_does_not_take_player_1() {
        // the mouse's keyboard interface (keyboard 0) sent the first key of the session, the real keyboard (1) the rest
        set_local_player_devices(vec![Some(Device::KbmPad0)]);
        set_last_menu_device(InputSource::Kbm);
        toggle_multi_input(true);
        listen_pads(true);
        // on the Local Play screen the real keyboard presses first: it keeps 'kbm''s player
        assert_eq!(seat_keyboard(1, 0, |_| false), Some(0));
        assert_eq!(local_player_of(keyboard_source(0), 0), Some(0), "the mouse's keys still reach player 1");
        assert!(!local_player_devices().iter().any(|d| matches!(d, Some(Device::Keyboard(_)))));
        // a second real keyboard splits off
        assert_eq!(seat_keyboard(2, 0, |_| false), Some(3));
        listen_pads(false);
        toggle_multi_input(false);
    }

    #[test]
    fn pad_unplug_frees_a_player_but_not_player_zero() {
        set_local_player_devices(vec![Some(Device::Pad(0)), Some(Device::Pad(1)), None, None]);
        // no Local Play screen: the table changes, nothing is queued
        pad_connection_changed(1, false, 0);
        assert!(take_pad_events().is_empty());
        assert_eq!(local_player_devices()[1], None);
        set_local_player_devices(vec![Some(Device::Pad(0)), Some(Device::Pad(1)), None, None]);
        listen_pads(true);
        pad_connection_changed(1, false, 0);
        assert_eq!(take_pad_events(), vec![PadEvent { pad: 1, connected: false, player: Some(1) }]);
        assert_eq!(local_player_devices()[1], None);
        pad_connection_changed(0, false, 0);
        assert_eq!(local_player_devices()[0], Some(Device::Pad(0)));
        pad_connection_changed(2, true, 0);
        assert_eq!(local_player_devices()[1], Some(Device::Pad(2)));
        // a connect of a held pad is no change
        take_pad_events();
        pad_connection_changed(0, true, 0);
        assert!(take_pad_events().is_empty());
        listen_pads(false);
        set_local_player_devices(vec![Some(Device::KbmPad0)]);
    }
}
