//! The crate's integration tests in one program: a program each would be linked each. A new file in `tests/` is
//! listed here, or has a `[[test]]` of its own in `Cargo.toml` when it needs a process to itself.

#[cfg(feature = "custom-fighters")]
#[path = "common/fighter_grid.rs"]
mod fighter_grid;

mod collection_chooser;
mod controls_view;
mod custom_lobby;
mod custom_lobby_clicks;
mod eog_play_again;
mod gauntlet_draft;
mod home_parts_view;
mod lab_menu;
mod lobby_tapes;
mod local_play_layout;
mod local_play_maps;
mod many_fighters;
mod menu_battle_pass;
mod menu_motion;
mod menu_perks;
mod menu_shop;
mod menu_view;
mod menu_widgets;
mod online_custom_fighters;
mod partner_nameplate;
mod pointer_clicks;
mod pre_match_ally_perks;
mod pre_match_select;
mod pre_match_social;
mod pre_match_solo;
mod replays_view;
mod results_m4_flow;
mod results_next;
mod results_toasts;
mod settings_pages;
mod social_actions_menu;
mod stage_select;
mod text;
mod toast_received;
mod tutorial_screens;

#[path = "../../mvs-dev/shared/tests_listed.rs"]
mod tests_listed;
