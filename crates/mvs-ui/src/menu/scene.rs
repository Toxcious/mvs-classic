//! What the screens ask of the level behind them (the pre-match setup, the podium, the main menu's character):
//! commands the view keeps in order until the program takes them
//! (`MenuView::take_scene_cmds`) and hands them to the renderer's `menu_*` calls.

use mvs_protocol::weather::Weather;
use mvs_render::menuscene::{MenuLevel, PreviewSpec, SeqCmd};

/// (the port's own) The stage the stage select screen wants drawn behind it: a map (its MapData name) under a
/// weather pick.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Backdrop {
    pub map: String,
    pub weather: Weather,
}

/// What the program draws of the screens' backdrop, told to the view each frame (`MenuView::backdrop`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BackdropState {
    /// The backdrop drawn behind the menus this frame, its stage loaded and its weather on; None while the program
    /// draws none (none asked, one still loading, one that did not load, a program that draws none: the Lab's
    /// match stays behind its menu). The screen shows the map's picture until this is the one it asked for.
    pub shown: Option<Backdrop>,
    /// (the port's own) A stage is drawn behind the menus this frame: the one asked, or the last one while the next
    /// loads. The screen shows it from the first frame it is drawn, never a still picture in its place.
    pub drawing: bool,
}

/// A call into the menus' level.
#[derive(Clone, Debug, PartialEq)]
pub enum SceneCmd {
    /// The level to show (`Renderer::set_menu_level`).
    Level(MenuLevel),
    /// A preview actor's fighter, or none (`Renderer::menu_preview`: BPI_ChangeFighter, BPI_ClearFighter).
    Preview { slot: usize, spec: Option<PreviewSpec> },
    /// A call into the shown level (`Renderer::menu_sequence`).
    Sequence(SeqCmd),
    /// A preview slot's banner: its BannerData slug, None the default (`Renderer::menu_banner`).
    Banner { slot: usize, slug: Option<String> },
    /// A preview slot's banner profile icon: a store texture path, None the nameplate's own
    /// (`Renderer::menu_banner_icon`).
    BannerIcon { slot: usize, path: Option<String> },
    /// The post chain's fade to black, 0 none, 1 black (`Renderer::set_post_fade`).
    Fade(f32),
    /// UI_Functions.CharacterHover's actor part: a preview actor's hover light on or off (`Renderer::menu_hover`).
    Hover { slot: usize, on: bool },
    /// UI_Homescreen_v2 VO_Clickable's OnClick on the Player1 preview: its `clickable` voice line, posted by the
    /// program when one plays.
    ClickVo,
    /// The match's team style (ETeamStyle) the pre-match level and previews read (`Renderer::set_menu_team_style`:
    /// 0 1v1, 1 2v2, 2 FFA; None no config): a custom lobby's is the one its start derives
    /// (`lobby_rules::LobbyRules::match_setup`), not the lobby's own style. Sent when the pre-match opens and when the
    /// style changes.
    TeamStyle(Option<u8>),
    /// (the port's own) The stage select screen's backdrop: the stage to draw behind the menus in the level's
    /// place, None back to the level (the Random card). The program loads it off the frame thread and answers
    /// through `BackdropState`; the newest command wins.
    Backdrop(Option<Backdrop>),
    /// (the port's own) The stage select screen that asked for backdrops closed: none is wanted from now on.
    BackdropClosed,
}
