//! What the machine keeps of the player's loadout and the menus' own saves:
//! the Hydra preferences (the Collection's equipped ring-out, announcer, banner, stat trackers, profile icon, each
//! character's taunts and selected skin), the perks the pre-match screen remembers per character, and the Local Play
//! preferences; the Lab Tools' switch and page are held here for one Lab visit, never saved; (the port's own) the
//! weather picked for each stage.
//!
//! Deviation: the build keeps the Hydra preferences on the Hydra server; the port keeps them in the settings file
//! with the rest.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use mvs_protocol::weather::{TimePick, Weather};

use crate::{any, section, take};

/// An equipped asset: the build's {Slug, AssetPath}; an empty slug is an empty slot. The path is the asset's path
/// name, "/Game/.../Name.Name", "" with an empty slug.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AssetRef {
    pub slug: String,
    pub path: String,
}

/// One character's CharacterPreferences entry.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct CharacterPrefs {
    /// TauntDatas, slots 0-3 (shorter while a slot past the last set is never written).
    pub taunts: Vec<AssetRef>,
    /// SkinData: the selected skin (None until one is set).
    pub skin: Option<AssetRef>,
}

/// HydraPreferences.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct HydraSettings {
    pub ring_out_vfx: AssetRef,
    pub announcer_pack: AssetRef,
    pub banner: AssetRef,
    /// The stat trackers, slots 0-2.
    pub stat_trackers: [AssetRef; 3],
    pub profile_icon: AssetRef,
    /// CharacterPreferences by the character's HydraCharacterData slug.
    pub characters: BTreeMap<String, CharacterPrefs>,
    /// The run's gates of PreferencesManager's SetDefault* rules (not saved: each run starts with them open).
    #[serde(skip)]
    pub defaults_run: HydraDefaultsRun,
}

/// The DoOnce gates of PreferencesManager's SetDefault* rules for this run, and DefaultsAdjusted (menu/hydra.rs
/// writes them).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HydraDefaultsRun {
    pub ring_out: bool,
    pub announcer: bool,
    pub banner: bool,
    pub stat_tracker: bool,
    pub profile_icon: bool,
    pub taunts: bool,
    /// DefaultsAdjusted: a gate passed (the preferences are saved after the load's defaults).
    pub adjusted: bool,
}

impl HydraSettings {
    /// A character's taunt slots 0-3 (empty refs where nothing is stored).
    pub fn character_taunts(&self, character: &str) -> [AssetRef; 4] {
        let t = self.characters.get(character).map_or(&[][..], |c| c.taunts.as_slice());
        std::array::from_fn(|i| t.get(i).cloned().unwrap_or_default())
    }

    /// UI_Functions GetTauntForSlot(slot, character slug): the slot's slug, "" for a slot outside 0-3, a character
    /// with no entry or a slot past its TauntDatas.
    pub fn taunt_for_slot(&self, slot: usize, character: &str) -> &str {
        if slot > 3 {
            return "";
        }
        self.characters.get(character).and_then(|c| c.taunts.get(slot)).map_or("", |r| r.slug.as_str())
    }

    /// SetCharacterTaunt-Rework: a slot outside 0-3 is refused, an unchanged slug returns, else the slot is set
    /// (the array grown with empty entries). True when it changed.
    pub fn set_character_taunt(&mut self, character: &str, slot: usize, r: AssetRef) -> bool {
        if slot > 3 {
            return false;
        }
        let e = self.characters.entry(character.to_string()).or_default();
        if e.taunts.get(slot).is_some_and(|t| t.slug == r.slug) {
            return false;
        }
        while e.taunts.len() < slot {
            e.taunts.push(AssetRef::default());
        }
        if slot < e.taunts.len() {
            e.taunts[slot] = r;
        } else {
            e.taunts.push(r);
        }
        true
    }

    /// The character's SkinData slug ("" for none: GetSelectedSkinForCharacter then takes the IsDefaultSkin one).
    pub fn character_skin_slug(&self, character: &str) -> &str {
        self.characters.get(character).and_then(|c| c.skin.as_ref()).map_or("", |r| r.slug.as_str())
    }

    /// PreferencesManager SetCharacterSkin: the entry's slug compared without case with the new one's (an invalid
    /// asset, an empty slug, with an empty entry) leaves it; else the ref goes into the entry, made with no taunts
    /// when the character has none. True when it changed.
    pub fn set_character_skin(&mut self, character: &str, r: AssetRef) -> bool {
        let had = self.character_skin_slug(character).to_string();
        if self.characters.contains_key(character)
            && (if r.slug.is_empty() { had.is_empty() } else { had.eq_ignore_ascii_case(&r.slug) })
        {
            return false;
        }
        let e = self.characters.entry(character.to_string()).or_default();
        e.skin = Some(if r.slug.is_empty() { AssetRef::default() } else { r });
        true
    }
}

/// The Lab Tools panel's switch and page, held with the settings for one visit of
/// the Lab: a Lab entered from the menus starts them at the defaults (mvs-app lab_host.rs), and they are not saved.
// Deviation: they and the Display screen's switches (the shapes, Hide HUD, Hide Effects) are not saved;
// they start at their defaults with each Lab entered from the menus.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LabSettings {
    /// The Lab menu's Lab Tools switch.
    pub tools_on: bool,
    /// The panel's page.
    pub page: u32,
}

/// LocalPlaySettingsFromPlayer's fields: one slot of the Local Play screen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LocalPlayPlayer {
    pub character_slug: String,
    pub skin_slug: String,
    pub skin_reference: String,
    pub team_index: u8,
    /// Four entries, "" for none.
    pub perk_slugs: [String; 4],
    pub ringout_slug: String,
    pub banner_slug: String,
    /// Taunt 1-4 (array entries 0-3).
    pub taunts: [String; 4],
    /// "" = none (GetLocalPlayUsername: "Player n").
    pub username: String,
    /// (the port's own) A seat past the four pads' (`LOCAL_PLAY_PADS`) is a bot: its EBotDifficulty, as a custom
    /// lobby's (2 Very Easy .. 5 Hard, 6 Expert); Medium (4) by default. The seats of the pads do not read it.
    pub bot_difficulty: u8,
}

impl Default for LocalPlayPlayer {
    fn default() -> LocalPlayPlayer {
        LocalPlayPlayer {
            character_slug: String::new(),
            skin_slug: String::new(),
            skin_reference: String::new(),
            team_index: 0,
            perk_slugs: Default::default(),
            ringout_slug: String::new(),
            banner_slug: String::new(),
            taunts: Default::default(),
            username: String::new(),
            bot_difficulty: 4,
        }
    }
}

impl LocalPlayPlayer {
    /// (the port's own big matches) A new seat `i`: the defaults on the alternating team `i % 2`, so seats added past
    /// the pads split evenly in Teams.
    pub fn seat(i: usize) -> LocalPlayPlayer {
        LocalPlayPlayer { team_index: u8::try_from(i % 2).unwrap_or(0), ..LocalPlayPlayer::default() }
    }
}

/// The Local Play seats the pads hold (the build's four local players); a seat past them is a bot.
pub const LOCAL_PLAY_PADS: usize = crate::input::LOCAL_PLAYERS;
/// (the port's own big matches) The maximum number of fighters in a match.
pub const LOCAL_PLAY_MAX: usize = 8;
/// Keep preferences for unjoined humans too. A single human can play with seven bots.
const LOCAL_PLAY_RECORDS: usize = LOCAL_PLAY_PADS + LOCAL_PLAY_MAX - 1;

/// The LocalPlay preferences (PreferencesManager LocalPreferences.LocalPlayPreferences).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LocalPlaySettings {
    /// ETeamStyle's 1 (Teams) or 2 (FFA). (the port's own) 1 is Versus: any split of the players into teams, a 1 vs 1
    /// included. The build's own 1v1 (0) and none (3) are read as it.
    pub team_style: u8,
    pub ringouts: u32,
    /// Seconds, 0 = no time limit.
    pub time: u32,
    pub hazards: bool,
    /// The map selector's slugs (Set-LocalPlay-Maps).
    pub maps: Vec<String>,
    /// (the port's own) Versus's team count, one of `TEAM_COUNTS` (2 to 4): the settings' Teams row. The build's
    /// Teams has two.
    pub teams: u8,
    /// Four human preference records followed by up to seven bots, regardless of the cards' visual order.
    pub players: Vec<LocalPlayPlayer>,
    /// Lobby card order for the next round in this session, bots included. Empty cards have no record index; no
    /// cards at all is a new lobby.
    #[serde(skip)]
    pub lineup: Vec<Option<usize>>,
}

impl Default for LocalPlaySettings {
    /// The LocalPreferences defaults (the screen's settings line reads them: Teams, 4 ring-outs, 7 MIN, hazards on).
    /// Unverified: the struct's defaults are taken from what the screen showed before the store existed; the struct
    /// asset's own defaults are not read.
    fn default() -> LocalPlaySettings {
        LocalPlaySettings {
            team_style: 1,
            ringouts: 4,
            time: 420,
            hazards: true,
            maps: Vec::new(),
            teams: 2,
            players: vec![LocalPlayPlayer::default(); LOCAL_PLAY_PADS],
            lineup: Vec::new(),
        }
    }
}

impl LocalPlaySettings {
    /// The match's team count for the style and the seats (`mvs-sim` `setup::team_count`): Free For All one per
    /// seat, at least four; Versus the Teams row's (`teams`).
    pub fn team_count(&self) -> usize {
        match self.team_style {
            2 => self.players.len().clamp(LOCAL_PLAY_PADS, LOCAL_PLAY_MAX),
            _ => usize::from(self.teams),
        }
    }

    /// (the port's own) Versus of three or four teams (`teams`): each team two seats at the most, as a custom
    /// lobby's.
    pub fn many_teams(&self) -> bool {
        self.team_style == 1 && self.teams > 2
    }

    /// (the port's own) The most seats the match takes: two a team with three or four teams (`many_teams`), else
    /// `LOCAL_PLAY_MAX`. The seats past it are kept for another style and sit this one out.
    pub fn seat_cap(&self) -> usize {
        if self.many_teams() { 2 * usize::from(self.teams) } else { LOCAL_PLAY_MAX }
    }

    /// The saved team of human or bot record `i`, alternating if it is out of range. Free For All assigns
    /// the actual teams at match start, once the joined humans are known.
    pub fn seat_team(&self, i: usize) -> u8 {
        let own = u8::try_from(i).unwrap_or(u8::MAX);
        let turn = own % if self.many_teams() { self.teams } else { 2 };
        if i >= LOCAL_PLAY_PADS && self.team_style == 2 {
            return own;
        }
        match self.players.get(i) {
            Some(p) if usize::from(p.team_index) < self.team_count() => p.team_index,
            _ => turn,
        }
    }

    /// (the port's own) The next lobby opens new: the last one's cards and bots go, the match settings and the
    /// humans' records stay.
    pub fn new_lobby(&mut self) {
        self.lineup.clear();
        self.players.truncate(LOCAL_PLAY_PADS);
    }

    /// InitLocalPlayPreferences (PreferencesManager @3477): every slot's character cleared; and OnResourcesLoaded
    /// (@10792): every slot's username cleared, so a name lasts one run of the game. Done once when the file is
    /// read. (the port's own big matches) The bot seats past the pads keep their fighters: their seat has no step
    /// that picks one again.
    pub fn start_of_run(&mut self) {
        for p in self.players.iter_mut().take(LOCAL_PLAY_PADS) {
            p.character_slug.clear();
            p.username.clear();
        }
    }
}

/// The perks the pre-match screen remembers per character: the four slots in order, an
/// empty one None, by the port's character name.
pub type RememberedPerks = BTreeMap<String, Vec<Option<String>>>;

/// (the port's own) The weather: the stage select screen's pick for each stage, and the player's switch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct WeatherSettings {
    /// Off: this game draws no weather and plays none of its sounds, whatever a match's pick is.
    pub effects: bool,
    /// By stage key (`mvs_render::stage::stage_key`): the pick last made for it (its time and sky); a stage without
    /// one is Default.
    pub stages: BTreeMap<String, Weather>,
    /// The stage select screen's secret time of day (Rave) was found: its pick shows from then on.
    pub rave_found: bool,
}

impl Default for WeatherSettings {
    fn default() -> WeatherSettings {
        WeatherSettings { effects: true, stages: BTreeMap::new(), rave_found: false }
    }
}

impl WeatherSettings {
    /// The pick kept for `stage`.
    pub fn of(&self, stage: &str) -> Weather {
        let w = self.stages.get(stage).copied().unwrap_or_default();
        // (a kept Rave while it is parked: the stage's own time)
        if w.time == TimePick::Rave && !mvs_protocol::weather::RAVE_OPEN {
            return Weather::new(TimePick::Default, w.sky);
        }
        w
    }

    /// Keeps `pick` for `stage` (Default: no entry).
    pub fn set(&mut self, stage: &str, pick: Weather) {
        if pick.is_default() {
            self.stages.remove(stage);
        } else {
            self.stages.insert(stage.to_string(), pick);
        }
    }
}

pub(crate) fn weather_from(root: &Map<String, Value>, empty: &Map<String, Value>) -> WeatherSettings {
    let s = section(root, "weather", empty);
    let mut w = WeatherSettings {
        effects: take(s, "effects", true, any),
        stages: BTreeMap::new(),
        rave_found: take(s, "rave_found", false, any),
    };
    // (a stage whose value is no pick is left out; an earlier single pick's id reads as its time and sky)
    for (k, v) in section(s, "stages", empty) {
        if let Ok(pick) = mvs_protocol::weather::old_or_new(v.clone()) {
            w.set(k, pick);
        }
    }
    w
}

fn asset(o: &Map<String, Value>, key: &str) -> AssetRef {
    take(o, key, AssetRef::default(), any)
}

pub(crate) fn hydra_from(root: &Map<String, Value>, empty: &Map<String, Value>) -> HydraSettings {
    let s = section(root, "hydra", empty);
    let mut h = HydraSettings {
        ring_out_vfx: asset(s, "ring_out_vfx"),
        announcer_pack: asset(s, "announcer_pack"),
        banner: asset(s, "banner"),
        profile_icon: asset(s, "profile_icon"),
        ..HydraSettings::default()
    };
    if let Some(a) = s.get("stat_trackers").and_then(Value::as_array) {
        for (i, v) in a.iter().take(3).enumerate() {
            h.stat_trackers[i] = serde_json::from_value(v.clone()).unwrap_or_default();
        }
    }
    if let Some(c) = s.get("characters").and_then(Value::as_object) {
        for (k, v) in c {
            let Some(o) = v.as_object() else { continue };
            let taunts: Vec<AssetRef> = take(o, "taunts", Vec::new(), |t: &Vec<AssetRef>| t.len() <= 4);
            let skin: Option<AssetRef> = take(o, "skin", None, any);
            h.characters.insert(k.clone(), CharacterPrefs { taunts, skin });
        }
    }
    h
}

pub(crate) fn perks_from(root: &Map<String, Value>) -> RememberedPerks {
    let mut out = RememberedPerks::new();
    let Some(o) = root.get("perks").and_then(Value::as_object) else { return out };
    for (k, v) in o {
        if let Some(a) = v.as_array() {
            out.insert(k.clone(), a.iter().take(4).map(|p| p.as_str().map(str::to_string)).collect());
        }
    }
    out
}

pub(crate) fn local_play_from(root: &Map<String, Value>, empty: &Map<String, Value>) -> LocalPlaySettings {
    let s = section(root, "local_play", empty);
    let d = LocalPlaySettings::default();
    let mut lp = LocalPlaySettings {
        team_style: take(s, "team_style", d.team_style, |v| *v <= 3),
        ringouts: take(s, "ringouts", d.ringouts, any),
        time: take(s, "time", d.time, any),
        hazards: take(s, "hazards", d.hazards, any),
        maps: take(s, "maps", d.maps, any),
        teams: take(s, "teams", d.teams, |v| mvs_protocol::lobby_rules::TEAM_COUNTS.contains(v)),
        players: d.players,
        lineup: Vec::new(),
    };
    // (Versus holds the 1 vs 1 an older file may name: two teams, whatever count its Teams mode had)
    if lp.team_style != 2 {
        if lp.team_style != 1 {
            lp.teams = 2;
        }
        lp.team_style = 1;
    }
    if let Some(a) = s.get("players").and_then(Value::as_array) {
        // (a pad seat that is no seat object keeps its default; one past the pads is dropped)
        let mut i = 0;
        for v in a.iter().take(LOCAL_PLAY_RECORDS) {
            let o = v.as_object();
            if i >= LOCAL_PLAY_PADS && o.is_none() {
                continue;
            }
            let at = i;
            i += 1;
            if at >= lp.players.len() {
                lp.players.push(LocalPlayPlayer::seat(at));
            }
            let Some(o) = o else { continue };
            let p = &mut lp.players[at];
            let d = p.clone();
            *p = LocalPlayPlayer {
                character_slug: take(o, "character_slug", d.character_slug, any),
                skin_slug: take(o, "skin_slug", d.skin_slug, any),
                skin_reference: take(o, "skin_reference", d.skin_reference, any),
                team_index: take(o, "team_index", d.team_index, |v| usize::from(*v) < LOCAL_PLAY_MAX),
                perk_slugs: take(o, "perk_slugs", d.perk_slugs, any),
                ringout_slug: take(o, "ringout_slug", d.ringout_slug, any),
                banner_slug: take(o, "banner_slug", d.banner_slug, any),
                taunts: take(o, "taunts", d.taunts, any),
                username: take(o, "username", d.username, any),
                bot_difficulty: take(o, "bot_difficulty", d.bot_difficulty, |v| (2..=6).contains(v)),
            };
        }
    }
    // (a seat's team below the style's team count, else the alternating default)
    for at in 0..lp.players.len() {
        let team = lp.seat_team(at);
        if lp.team_style != 2 || at < LOCAL_PLAY_PADS {
            lp.players[at].team_index = team;
        }
    }
    lp.start_of_run();
    lp
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Settings;
    use mvs_protocol::weather::{SkyPick, TimePick};
    use serde_json::json;

    fn r(slug: &str) -> AssetRef {
        AssetRef { slug: slug.into(), path: format!("/Game/{slug}.{slug}") }
    }

    #[test]
    fn taunts_and_skins_follow_the_preferences_rules() {
        let mut h = HydraSettings::default();
        assert_eq!(h.taunt_for_slot(2, "shaggy"), "");
        assert!(!h.set_character_taunt("shaggy", 4, r("t")));
        assert!(h.set_character_taunt("shaggy", 2, r("t2")));
        assert_eq!(h.characters["shaggy"].taunts.len(), 3);
        assert_eq!(h.taunt_for_slot(2, "shaggy"), "t2");
        assert!(!h.set_character_taunt("shaggy", 2, r("t2")));
        assert_eq!(h.character_taunts("shaggy")[0], AssetRef::default());
        // a skin: the same slug in another case leaves it
        assert!(h.set_character_skin("shaggy", r("Skin_A")));
        assert!(!h.set_character_skin("shaggy", r("skin_a")));
        assert_eq!(h.character_skin_slug("shaggy"), "Skin_A");
    }

    #[test]
    fn the_saved_sections_read_back_and_a_run_starts_clean() {
        let mut s = Settings::default();
        s.hydra.banner = r("b1");
        s.hydra.set_character_skin("finn", r("s1"));
        s.perks.insert("finn".into(), vec![Some("p".into()), None]);
        s.lab.tools_on = true;
        s.lab.page = 2;
        assert!(serde_json::to_value(&s).unwrap().get("lab").is_none(), "the Lab Tools' switch is saved");
        s.local_play.ringouts = 3;
        s.local_play.lineup = vec![Some(1), None, Some(0)];
        s.local_play.players[1].perk_slugs[2] = "x".into();
        s.local_play.players[0].username = "Sam".into();
        let v = serde_json::to_value(&s).unwrap();
        let back = Settings::from_value(&v);
        assert_eq!(back.hydra, s.hydra);
        assert_eq!(back.perks, s.perks);
        assert_eq!(back.lab, LabSettings::default());
        assert_eq!(back.local_play.ringouts, 3);
        assert!(back.local_play.lineup.is_empty());
        assert_eq!(back.local_play.players[1].perk_slugs[2], "x");
        assert_eq!(back.local_play.players[0].username, "");
        assert_eq!(back.local_play.players.len(), LOCAL_PLAY_PADS);
        // (a big Local Play's bots' seats read back; an older file's four entries load with their defaults)
        s.local_play
            .players
            .extend((0..9).map(|i| LocalPlayPlayer { bot_difficulty: 2 + i % 5, ..LocalPlayPlayer::default() }));
        let back = Settings::from_value(&serde_json::to_value(&s).unwrap());
        assert_eq!(back.local_play.players.len(), LOCAL_PLAY_RECORDS, "four human records plus seven bots");
        assert_eq!(back.local_play.players[10].bot_difficulty, 3);
        assert_eq!(back.local_play.players[4].bot_difficulty, 2);
        assert_eq!(back.local_play.players[7].bot_difficulty, 5);
        let old = Settings::from_value(&json!({ "local_play": { "players": [{ "username": "x", "team_index": 1 }] } }));
        assert_eq!(old.local_play.players.len(), LOCAL_PLAY_PADS);
        assert_eq!((old.local_play.players[0].team_index, old.local_play.players[0].bot_difficulty), (1, 4));
        // (Teams: a pad seat's team past the two is the alternating default; an entry past the pads that is no seat
        // is dropped; the bots' seats alternate)
        let seats = json!({ "local_play": { "team_style": 1, "players": [
            { "team_index": 1 }, { "team_index": 3 }, {}, {}, "junk", {}, { "bot_difficulty": 6 }, 5
        ] } });
        let lp = Settings::from_value(&seats).local_play;
        assert_eq!(lp.players.len(), 6, "the junk entries past the pads dropped");
        let teams: Vec<u8> = lp.players.iter().map(|p| p.team_index).collect();
        assert_eq!(teams, [1, 1, 0, 0, 0, 1]);
        assert_eq!(lp.players[5].bot_difficulty, 6);
        assert_eq!((0..6).map(|i| lp.seat_team(i)).collect::<Vec<_>>(), [1, 1, 0, 0, 0, 1]);
        let three = LocalPlaySettings { teams: 3, ..lp.clone() };
        assert_eq!((three.team_count(), three.seat_cap()), (3, 6));
        // The bots keep the teams chosen on their cards too.
        assert_eq!((0..6).map(|i| three.seat_team(i)).collect::<Vec<_>>(), [1, 1, 0, 0, 0, 1]);
        let back = Settings::from_value(&json!({ "local_play": { "team_style": 1, "teams": 4 } })).local_play;
        assert_eq!((back.teams, back.team_count(), back.seat_cap()), (4, 4, LOCAL_PLAY_MAX));
        let odd = Settings::from_value(&json!({ "local_play": { "teams": 5 } })).local_play;
        assert_eq!(odd.teams, 2, "a count past TEAM_COUNTS reads as two");
        let duel = Settings::from_value(&json!({ "local_play": { "team_style": 0, "teams": 3, "ringouts": 2 } }));
        let duel = duel.local_play;
        assert_eq!((duel.team_style, duel.teams, duel.ringouts), (1, 2, 2), "a saved 1 vs 1 is a Versus of two teams");
        let ffa = LocalPlaySettings { team_style: 2, ..lp };
        assert_eq!((ffa.team_count(), ffa.seat_team(1), ffa.seat_team(5)), (6, 1, 5));
        assert!(!LocalPlaySettings { teams: 3, ..ffa }.many_teams(), "a team count in Free For All is not read");
        // (an older file's Lab Tools keys are not read)
        let old = Settings::from_value(&json!({ "lab": { "tools_on": true, "page": 2, "show": { "hit": true } } }));
        assert_eq!(old.lab, LabSettings::default());
        let bad = Settings::from_value(&json!({ "local_play": { "team_style": 9, "time": "x" }, "perks": { "a": 5 } }));
        assert_eq!(bad.local_play.team_style, 1);
        assert_eq!(bad.local_play.time, 420);
        assert!(bad.perks.is_empty());
    }

    #[test]
    fn the_weather_picks_round_trip() {
        let mut s = Settings::default();
        assert!(s.weather.effects);
        let random = Weather::new(TimePick::Random, SkyPick::Random);
        s.weather.set("m011", Weather::new(TimePick::Default, SkyPick::Snow));
        s.weather.set("batcave", random);
        s.weather.set("m009", Weather::new(TimePick::Night, SkyPick::Clear));
        s.weather.set("m011", Weather::DEFAULT);
        s.weather.effects = false;
        s.weather.rave_found = true;
        let back = Settings::from_value(&serde_json::to_value(&s).unwrap());
        assert_eq!(back.weather, s.weather);
        assert_eq!((back.weather.of("batcave"), back.weather.of("m011")), (random, Weather::DEFAULT));
        assert_eq!(back.weather.of("m009"), Weather::new(TimePick::Night, SkyPick::Clear));
        // (a value that is no pick is left out; an earlier single pick's id reads as its pair)
        let stages =
            json!({ "a": "fog", "b": "night", "c": "rain", "d": "sunny", "e": "random", "f": { "sky": "snow" } });
        let bad = Settings::from_value(&json!({ "weather": { "effects": 3, "stages": stages } }));
        assert!(bad.weather.effects);
        assert!(!bad.weather.rave_found);
        assert_eq!(bad.weather.stages.len(), 5);
        assert_eq!(bad.weather.of("b"), Weather::new(TimePick::Night, SkyPick::Default));
        assert_eq!(bad.weather.of("c"), Weather::new(TimePick::Default, SkyPick::Rain));
        assert_eq!(bad.weather.of("d"), Weather::new(TimePick::Day, SkyPick::Default));
        assert_eq!(bad.weather.of("e"), random);
        assert_eq!(bad.weather.of("f"), Weather::new(TimePick::Default, SkyPick::Snow));
    }
}
