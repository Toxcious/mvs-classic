//! The beta's own words on the shared Local Play board: their keys in the player's `Game.locres`, and the header's
//! rules line made from them. The port's own words are in `menu/custom_text/local.rs`.
use mvs_settings::LocalPlaySettings;

use crate::menu::MenuView;
use crate::menu::custom_text::{self, local as words};

/// "Match Settings" (UI_QuickMatchSettings' title).
pub(super) const SETTINGS: &str = "7C8EAE5843456DE34BB15CAA29B29FA0";
/// "PRESS ANY BUTTON TO JOIN" (UI_LP_Player_Vacant).
pub(super) const JOIN: &str = "AB88168949A487A870F77CAA0FAB8D14";
/// "Banner", "Ringout" (UI_CollectionOverview).
pub(super) const BANNER: &str = "4441AC9B4C1ADAE324A896BE1DEA24A5";
pub(super) const RINGOUT: &str = "48F80BEF4AC2099A0FD36CBF88D7D553";
/// "Edit Perks" (UI_PM_EditPerks).
pub(super) const EDIT_PERKS: &str = "9E97401F4AB7CFB89677FA85E538C5BF";
/// "CONTROLS" (UI_LP_Player_ConfirmReady), "Name".
pub(super) const CONTROLS: &str = "7B5EEE3343261785468FB199EB91ACA9";
pub(super) const NAME: &str = "369BFC424C63DF81185AB78E37901A9F";
/// "BACK", "Perks" (UI_Perks_Equipper), "Skin", "TEAM".
pub(super) const BACK: &str = "236BBA9A4F869C25AEE457BB914D1B39";
pub(super) const PERKS: &str = "3D7B36E9465BE086F8816F880EA3F2B5";
pub(super) const SKIN: &str = "D688EA9A4FBF53E08FBC068E22169D97";
pub(super) const TEAM: &str = "A146B2DE49751D09A18F33A7FC892CA2";
/// "Clear All" (UI_LAB_MapSelector), "Done" (UI_QuickMatchSettings).
pub(super) const CLEAR: &str = "6CF8199144F2FECED13E0EB0AFE73F81";
pub(super) const DONE: &str = "FAF96B524360B181244D728ECE6E5146";
/// "Empty", "Equip", "Remove" (WBP_CustomGamePlayer).
pub(super) const EMPTY: &str = "1EBD79704E3E5E4B4FF18C84E31408DF";
pub(super) const EQUIP: &str = "47FFEC864D93C799EC279E8C2E8C4CE1";
pub(super) const REMOVE: &str = "04EA44BF494B75AD8D3DAB9320FF2448";
/// "Very Easy", "Easy", "Medium", "Hard" (the bot menu of the Lab's player panel).
const DIFFICULTY: [&str; 4] = [
    "7A5592C04B4A052EEC5E818FFC31F48C",
    "8BE0F05249DAB76C6935C29C5FE29AB1",
    "44C471CC4564D259E4CA049BF6F7E28C",
    "FFA874FB4DA535030CD3C4BF9EB1CC0D",
];
/// "Local", "Free For All" (UI_QuickMatchSettings' Game Mode).
const LOCAL: &str = "252741434A9AFDD5A1A831B0739C19CB";
const FREE_FOR_ALL: &str = "DE84372842736317FC52319090700206";
/// "{ringouts} RINGOUTS, {time}, {hazards}", "HIGHEST SCORE WINS, {time}, {hazards}", "{minutes} MIN",
/// "NO TIME LIMIT", "HAZARDS ON", "HAZARDS OFF".
const RULES: &str = "DB9D6CD24AFC8A35F4AF8B91AB6734A4";
const RULES_SCORE: &str = "624B63C9422ABC0410C588854C723352";
const MINUTES: &str = "5B3B4310426FAC18B675D890A427577A";
const NO_LIMIT: &str = "56BFB90D4CFB53336D12D5952B96906B";
const HAZARDS_ON: &str = "C41F374749CD82BC0E0B29B63E16638A";
const HAZARDS_OFF: &str = "5A99CE5C44FB26CA074E08A79FB77651";

/// A bot's level (2 to 6); 6 is the port's own Expert.
pub(super) fn difficulty(view: &MenuView, level: i32) -> &str {
    let i = usize::try_from(level - 2).unwrap_or(0);
    DIFFICULTY.get(i).map_or(custom_text::EXPERT, |key| view.game_text(key))
}

/// The header's title and its rules line.
pub(super) fn settings(view: &MenuView, p: &LocalPlaySettings) -> (String, String) {
    let ffa = p.team_style == 2;
    let mode = if ffa { view.game_text(FREE_FOR_ALL) } else { words::VERSUS };
    let time = match p.time {
        0 => view.game_text(NO_LIMIT).to_owned(),
        t => view.game_text(MINUTES).replace("{minutes}", &(t / 60).to_string()),
    };
    let rules = view
        .game_text(if ffa { RULES_SCORE } else { RULES })
        .replace("{ringouts}", &p.ringouts.to_string())
        .replace("{time}", &time)
        .replace("{hazards}", view.game_text(if p.hazards { HAZARDS_ON } else { HAZARDS_OFF }));
    let teams = if p.team_style == 1 { words::teams(p.teams) } else { String::new() };
    (format!("{}: {mode}", view.game_text(LOCAL)), teams + &rules)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::GameText;

    #[test]
    fn the_players_text_has_every_line() {
        let store = mvs_store::Store::open(mvs_store::dev_store_dir()).ok().filter(|s| s.version("text").is_some());
        let Some(store) = store else {
            eprintln!("no dev store with the text kind: skipped");
            return;
        };
        let text = GameText::load(&store).unwrap();
        let keys = [
            SETTINGS,
            JOIN,
            BANNER,
            RINGOUT,
            EDIT_PERKS,
            CONTROLS,
            NAME,
            BACK,
            PERKS,
            SKIN,
            TEAM,
            CLEAR,
            DONE,
            EMPTY,
            EQUIP,
            REMOVE,
            LOCAL,
            FREE_FOR_ALL,
            NO_LIMIT,
            HAZARDS_ON,
            HAZARDS_OFF,
        ];
        for key in keys.into_iter().chain(DIFFICULTY) {
            assert!(text.get("", key).is_some_and(|s| !s.is_empty()), "no line {key}");
        }
        for (key, args) in [
            (RULES, &["{ringouts}", "{time}", "{hazards}"][..]),
            (RULES_SCORE, &["{time}", "{hazards}"]),
            (MINUTES, &["{minutes}"]),
        ] {
            let line = text.get("", key).unwrap_or_default();
            assert!(args.iter().all(|a| line.contains(a)), "{key} takes other arguments");
        }
    }
}
