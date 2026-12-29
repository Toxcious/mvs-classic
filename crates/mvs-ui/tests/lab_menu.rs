//! The Lab menu on the menu bundle with a fake Lab session: the pause menu made, its config applied to the four
//! panels, the pickers and the Move List opened. Needs the dev store; without one each test says so and passes.

use std::sync::Arc;

use mvs_settings::Settings;
use mvs_ui::Bundle;
use mvs_ui::bindings::Bindings;
use mvs_ui::menu::controller::MenuRun;
use mvs_ui::menu::input::Pointer;
use mvs_ui::menu::screens::lab::{LabPanel, LabPauseMenu, LabPlayerPanel};
use mvs_ui::menu::screens::lab_selectors::GridItemList;
use mvs_ui::menu::screens::move_list::toggle_movelist;
use mvs_ui::menu::training_config::{LabConfig, LabGuest, LabPlayerConfig, LabSession, LabToggles, SandboxBlock};
use mvs_ui::menu::{MenuScreen, MenuView, NoSound};
use mvs_ui::text::{Fonts, GameText};

#[cfg(feature = "custom-fighters")]
use crate::fighter_grid;

pub struct Fake {
    #[cfg(feature = "custom-fighters")]
    pub packages: Vec<mvs_ui::bundle::RosterEntry>,
    config: LabConfig,
    toggles: LabToggles,
    sent: Vec<LabConfig>,
    broadcast: Option<LabConfig>,
    clock: f64,
    block: Option<SandboxBlock>,
    guest: Option<LabGuest>,
    loading: bool,
    sandbox: bool,
    running: bool,
}

impl LabSession for Fake {
    #[cfg(feature = "custom-fighters")]
    fn packages(&self) -> &[mvs_ui::bundle::RosterEntry] {
        &self.packages
    }

    fn config(&self) -> &LabConfig {
        &self.config
    }
    fn me(&self) -> &str {
        "me"
    }
    fn guest_device(&self) -> Option<LabGuest> {
        self.guest
    }
    fn toggles(&mut self) -> &mut LabToggles {
        &mut self.toggles
    }
    fn request_config_update(&mut self, config: LabConfig) {
        self.sent.push(config.clone());
        self.config = config.clone();
        self.broadcast = Some(config);
    }
    fn request_authority_config(&mut self) {
        self.broadcast = Some(self.config.clone());
    }
    fn request_kick_player(&mut self, account: &str) {
        let slot = self.config.players.iter_mut().find(|p| p.account_id == account).unwrap();
        *slot = LabPlayerConfig::default();
        self.request_authority_config();
    }
    fn pause(&mut self, _on: bool) {}
    fn take_config(&mut self) -> Option<LabConfig> {
        self.broadcast.take()
    }
    fn sandbox_block(&self) -> Option<SandboxBlock> {
        self.block
    }
    fn sandbox_loading(&self) -> bool {
        self.loading
    }
    fn sandbox_on(&self) -> bool {
        self.sandbox
    }
    fn sandbox_running(&self) -> bool {
        self.running
    }
    fn set_sandbox(&mut self, on: bool) {
        self.sandbox = on;
    }
    fn is_matchmaking(&self) -> bool {
        self.block == Some(SandboxBlock::Queue)
    }
    fn back_to_matchmaking(&mut self) {}
}

struct Env {
    bundle: Arc<Bundle>,
    text: Arc<GameText>,
    fonts: Fonts,
    prefs: Settings,
    bindings: Bindings,
    sink: NoSound,
    pointer: Pointer,
}

fn env() -> Option<Env> {
    let store = match mvs_store::Store::open(mvs_store::dev_store_dir()) {
        Ok(s) if s.version("font").is_some() && s.version("ui").is_some() => s,
        _ => {
            eprintln!("no dev store with the font and ui kinds: skipped");
            return None;
        }
    };
    let bundle = match Bundle::load(&store, "menu") {
        Ok(b) => b,
        Err(e) => {
            eprintln!("no menu bundle ({e}): skipped");
            return None;
        }
    };
    if !bundle.widgets.contains_key("UI_LAB_PauseMenu") {
        eprintln!("no UI_LAB_PauseMenu in the bundle: skipped");
        return None;
    }
    let fonts = Fonts::new(&store, &bundle).unwrap();
    let text = GameText::load(&store).unwrap_or_default();
    Some(Env {
        bundle: Arc::new(bundle),
        text: Arc::new(text),
        fonts,
        prefs: Settings::default(),
        bindings: Bindings::default(),
        sink: NoSound,
        pointer: Pointer::default(),
    })
}

impl Env {
    fn run<'a>(&'a mut self, lab: &'a mut Fake) -> MenuRun<'a> {
        MenuRun {
            fonts: &mut self.fonts,
            prefs: &mut self.prefs,
            bindings: &mut self.bindings,
            sink: &mut self.sink,
            pointer: &mut self.pointer,
            lab: Some(lab),
            pause: None,
            tutorial: None,
        }
    }
}

// The frame without its paint: the retained outline quad draw is not ported (slate.rs Ty::Quad), and the menus' quads
// with outlines are in every picker.
fn tick(s: &mut MenuScreen, e: &mut Env, lab: &mut Fake, now: f64) {
    while lab.clock < now {
        lab.clock = (lab.clock + 0.03).min(now);
        s.view.set_now(lab.clock);
        s.with_cx(&mut e.run(lab), MenuView::tick);
    }
}

fn press(s: &mut MenuScreen, e: &mut Env, lab: &mut Fake, i: mvs_ui::slate::WidgetId) {
    use mvs_ui::menu::widgets::controls::interactor::{set_focused, submit};
    s.with_cx(&mut e.run(lab), |cx| {
        cx.view.manager.cursor_mode[0] = false;
        set_focused(cx, i, false);
        cx.view.manager.interactor_mut(i).unwrap().is_focused = true;
        submit(cx, i, 0);
    });
}

fn player(id: &str, name: &str, character: Option<&str>) -> LabPlayerConfig {
    LabPlayerConfig {
        account_id: id.into(),
        player_name: name.into(),
        character: character.map(str::to_string),
        skin: String::new(),
        starting_damage: 0.0,
        bot_difficulty: 0,
        team_index: 0,
        perks: vec![None; 4],
    }
}

fn fake() -> Fake {
    fake_as("shaggy")
}

pub fn fake_as(character: &str) -> Fake {
    let mut players = vec![player("me", "Me", Some(character))];
    players.extend((0..3).map(|_| LabPlayerConfig::default()));
    Fake {
        #[cfg(feature = "custom-fighters")]
        packages: Vec::new(),
        config: LabConfig { players, leader_account_id: "me".into(), ..LabConfig::default() },
        toggles: LabToggles::default(),
        sent: Vec::new(),
        broadcast: None,
        clock: 0.0,
        block: None,
        guest: None,
        loading: false,
        sandbox: false,
        running: false,
    }
}

fn check_selector(mut e: Env, packages: bool) {
    let mut lab = fake_as("wonderwoman");
    let view = MenuView::new(e.bundle.clone(), e.text.clone(), [1600, 900]);
    let mut s = MenuScreen::new(view, &mut e.run(&mut lab));
    #[cfg(feature = "custom-fighters")]
    if packages {
        lab.packages = fighter_grid::packages(&mut s.view);
    }
    #[cfg(not(feature = "custom-fighters"))]
    let _ = packages;
    let menu = s.with_cx(&mut e.run(&mut lab), |cx| {
        let w = MenuView::create(cx, "UI_LAB_PauseMenu");
        MenuView::add_to_viewport(cx, w, 0);
        cx.visit::<LabPauseMenu, _>(w, |m, cx| m.shown(cx));
        w
    });
    tick(&mut s, &mut e, &mut lab, 3.0);
    s.with_cx(&mut e.run(&mut lab), |cx| {
        let panel = {
            let lp = cx.view.tree().find_in(menu, "UI_LAB_Panel");
            cx.view.tree().find_in(lp, "UI_LAB_PlayerPanel0")
        };
        let card = cx.view.tree().find_in(panel, "UI_LAB_PlayerPanel_Character");
        let b = cx.view.tree().find_in(card, "buttonChangeCharacter");
        // (on a pad: with the cursor, SetFocused moves the context only)
        cx.view.manager.cursor_mode[0] = false;
        mvs_ui::menu::widgets::controls::interactor::set_focused(cx, b, false);
        cx.view.manager.interactor_mut(b).unwrap().is_focused = true;
        mvs_ui::menu::widgets::controls::interactor::submit(cx, b, 0);
    });
    tick(&mut s, &mut e, &mut lab, 4.0);
    let m = s.view.manager.get_modal("labCharacterSelector").expect("the selector");
    let focused: Vec<String> = s.with_cx(&mut e.run(&mut lab), |cx| {
        let grid = cx.view.tree().find_in(m, "CharacterGrid");
        cx.visit::<GridItemList, _>(grid, |g, cx| {
            g.items()
                .into_iter()
                .filter(|&t| {
                    let i = cx.view.tree().find_in(t, "UI_InteractorP0");
                    cx.view.manager.interactor(i).is_some_and(|st| st.is_focused)
                })
                .filter_map(|t| g.record(t)?.0?.roster()?.fighter.clone())
                .collect()
        })
        .unwrap()
    });
    assert_eq!(focused, ["wonderwoman"]);
    #[cfg(feature = "custom-fighters")]
    if packages {
        fighter_grid::check_focus(&mut s, &mut e.run(&mut lab), m, "UI_PM_CharacterInfo_V2", 4.);
    }
    s.with_cx(&mut e.run(&mut lab), |cx| cx.visit::<LabPauseMenu, _>(menu, |m, cx| m.hidden(cx)));
    s.remove(&mut e.run(&mut lab));
}

/// The character selector opened from the card focuses the card's fighter's tile first (Wonder Woman's, not the
/// grid's first).
#[test]
fn the_character_selector_focuses_the_current_fighter() {
    if let Some(e) = env() {
        check_selector(e, false);
    }
}

#[cfg(feature = "custom-fighters")]
#[test]
fn focusing_custom_fighters_keeps_the_lab_grid_still() {
    if let Some(e) = env() {
        check_selector(e, true);
    }
}

/// The skin page opened for a Lab slot ticks the slot's skin, not the profile's saved one; with no slot skin it ticks
/// the profile's (the default here).
#[test]
fn the_skin_page_ticks_the_lab_slots_skin() {
    use mvs_ui::menu::manager::Manager;
    use mvs_ui::menu::screens::lab_selectors::skin_selector_data;
    let Some(mut e) = env() else { return };
    let mut lab = fake();
    let view = MenuView::new(e.bundle.clone(), e.text.clone(), [1600, 900]);
    let mut s = MenuScreen::new(view, &mut e.run(&mut lab));
    let Some(f) = s.view.fighters().get("shaggy").cloned() else { return };
    let Some(other) = f.skins.iter().find(|k| !k.is_default) else { return };
    let ticked = |s: &mut MenuScreen, e: &mut Env, lab: &mut Fake, extra: &str, t: f64| -> Vec<String> {
        let m = s.with_cx(&mut e.run(lab), |cx| {
            Manager::show_modal(cx, "UI_LAB_SkinSelector", "labSkinSelector", "lab", extra).expect("the page")
        });
        tick(s, e, lab, t);
        tick(s, e, lab, t + 0.1);
        let names = s.with_cx(&mut e.run(lab), |cx| {
            let grid = cx.view.tree().find_in(m, "SkinGrid");
            cx.visit::<GridItemList, _>(grid, |g, _| {
                g.items()
                    .into_iter()
                    .filter_map(|w| g.record(w)?.0)
                    .filter_map(|d| d.skin().filter(|k| k.selected).map(|k| k.skin.slug.clone()))
                    .collect::<Vec<_>>()
            })
            .unwrap()
        });
        s.with_cx(&mut e.run(lab), |cx| Manager::dismiss_modal(cx, "labSkinSelector"));
        tick(s, e, lab, t + 1.0);
        names
    };
    let slot = ticked(&mut s, &mut e, &mut lab, &skin_selector_data("shaggy", Some(&other.name)), 1.0);
    assert_eq!(slot, std::slice::from_ref(&other.slug));
    let saved = ticked(&mut s, &mut e, &mut lab, "shaggy", 3.0);
    let default = f.skins.iter().find(|k| k.is_default).map(|k| k.slug.clone());
    assert_eq!(saved.first(), default.as_ref());
    s.remove(&mut e.run(&mut lab));
}

#[test]
fn the_pause_menu_takes_the_labs_config_and_opens_its_pickers() {
    let Some(mut e) = env() else { return };
    let mut lab = fake();
    let view = MenuView::new(e.bundle.clone(), e.text.clone(), [1600, 900]);
    let mut s = MenuScreen::new(view, &mut e.run(&mut lab));
    let menu = s.with_cx(&mut e.run(&mut lab), |cx| {
        let w = MenuView::create(cx, "UI_LAB_PauseMenu");
        MenuView::add_to_viewport(cx, w, 0);
        cx.visit::<LabPauseMenu, _>(w, |m, cx| m.shown(cx));
        w
    });
    for i in 0..4 {
        tick(&mut s, &mut e, &mut lab, 1.0 + i as f64 * 0.02);
    }
    // the config came back through take_config: panel 0 holds the local player
    let (occupied, leader) = s.with_cx(&mut e.run(&mut lab), |cx| {
        let panel = {
            let lp = cx.view.tree().find_in(menu, "UI_LAB_Panel");
            cx.view.tree().find_in(lp, "UI_LAB_PlayerPanel0")
        };
        cx.visit::<LabPlayerPanel, _>(panel, |p, _| (p.is_occupied, p.is_leader)).unwrap()
    });
    assert!(occupied && leader);

    tick(&mut s, &mut e, &mut lab, 3.0);
    // Lab Tools leaves the four regular Lab cards editable during preparation and play.
    let (toggle, invites, perks) = s.with_cx(&mut e.run(&mut lab), |cx| {
        use mvs_ui::menu::widgets::perks::{PerkItem, PerksLoadout};
        let t = cx.view.tree();
        let lp = t.find_in(menu, "UI_LAB_Panel");
        let toggle = t.find_in(t.find_in(lp, "toggleSandbox"), "UI_Interactor");
        let invites = [1, 2, 3].map(|index| {
            let slot = t.find_in(lp, &format!("UI_LAB_PlayerPanel{index}"));
            t.find_in(t.find_in(slot, "btn_InviteBot"), "UI_Interactor")
        });
        let row = t.find_in(t.find_in(lp, "UI_LAB_PlayerPanel0"), "UI_LAB_PlayerPanel_Perks");
        let lo = t.find_in(row, "UI_Perks_Loadout");
        (toggle, invites, PerksLoadout::items_of(cx, lo).map(|p| PerkItem::interactor(cx, p)))
    });
    press(&mut s, &mut e, &mut lab, toggle);
    assert!(lab.sandbox);
    for (index, invite) in invites.into_iter().enumerate() {
        let slot = index + 1;
        lab.loading = slot == 1;
        lab.running = !lab.loading;
        tick(&mut s, &mut e, &mut lab, 3.0 + slot as f64 * 0.3);
        assert!(s.view.manager.interactor(invite).unwrap().is_enabled());
        assert!(perks.iter().all(|i| s.view.manager.interactor(*i).unwrap().is_enabled()));
        press(&mut s, &mut e, &mut lab, invite);
        assert_eq!(lab.sent.last().unwrap().players[slot].account_id, format!("Bot{slot}"));
    }
    tick(&mut s, &mut e, &mut lab, 4.0);
    pick_behavior(&mut s, &mut e, &mut lab, menu, "menuBehavior", "idle");
    assert_eq!(lab.config.players[1].bot_difficulty, 6);
    assert!(lab.config.players.iter().all(|p| !p.account_id.is_empty()));
    let t = s.view.tree();
    let last = t.find_in(t.find_in(menu, "UI_LAB_Panel"), "UI_LAB_PlayerPanel3");
    let kick = t.find_in(t.find_in(last, "UI_ButtonSecondary"), "UI_Interactor");
    press(&mut s, &mut e, &mut lab, kick);
    tick(&mut s, &mut e, &mut lab, 5.0);
    assert!(lab.config.players[3].account_id.is_empty());
    assert!(s.view.manager.interactor(invites[2]).unwrap().is_enabled());

    // the Move List opens for the local player's fighter and closes again
    s.with_cx(&mut e.run(&mut lab), toggle_movelist);
    tick(&mut s, &mut e, &mut lab, 5.2);
    assert!(s.view.manager.get_modal("training_movelist").is_some());
    s.with_cx(&mut e.run(&mut lab), toggle_movelist);
    assert!(s.view.manager.get_modal("training_movelist").is_none());

    tick(&mut s, &mut e, &mut lab, 5.4);
    // the character selector opens from the card and fills its grid
    s.with_cx(&mut e.run(&mut lab), |cx| {
        let panel = {
            let lp = cx.view.tree().find_in(menu, "UI_LAB_Panel");
            cx.view.tree().find_in(lp, "UI_LAB_PlayerPanel0")
        };
        let card = cx.view.tree().find_in(panel, "UI_LAB_PlayerPanel_Character");
        let b = cx.view.tree().find_in(card, "buttonChangeCharacter");
        mvs_ui::menu::widgets::controls::interactor::set_focused(cx, b, false);
        cx.view.manager.interactor_mut(b).unwrap().is_focused = true;
        mvs_ui::menu::widgets::controls::interactor::submit(cx, b, 0);
    });
    tick(&mut s, &mut e, &mut lab, 5.7);
    assert!(s.view.manager.get_modal("labCharacterSelector").is_some());

    s.with_cx(&mut e.run(&mut lab), |cx| {
        cx.visit::<LabPanel, _>(cx.view.tree().find_in(menu, "UI_LAB_Panel"), |_, _| ());
        cx.visit::<LabPauseMenu, _>(menu, |m, cx| m.hidden(cx));
    });
    s.remove(&mut e.run(&mut lab));
}

/// An empty Lab card offers a local player only while a spare device is available offline.
#[test]
fn the_host_can_add_edit_and_remove_a_local_guest() {
    use mvs_ui::menu::custom_text::LAB_ADD_PLAYER;
    use mvs_ui::menu::widgets::controls::interactor::{fire_focus, fire_unfocus};
    use mvs_ui::slate::Vis;

    let Some(mut e) = env() else { return };
    let mut lab = fake();
    let view = MenuView::new(e.bundle.clone(), e.text.clone(), [1600, 900]);
    let mut s = MenuScreen::new(view, &mut e.run(&mut lab));
    let menu = s.with_cx(&mut e.run(&mut lab), |cx| {
        let w = MenuView::create(cx, "UI_LAB_PauseMenu");
        MenuView::add_to_viewport(cx, w, 0);
        cx.visit::<LabPauseMenu, _>(w, |m, cx| m.shown(cx));
        w
    });
    tick(&mut s, &mut e, &mut lab, 1.0);
    let t = s.view.tree();
    let panel = t.find_in(menu, "UI_LAB_Panel");
    let seat = t.find_in(panel, "UI_LAB_PlayerPanel2");
    let other = t.find_in(panel, "UI_LAB_PlayerPanel1");
    let caption = t.find_in(seat, "addPlayerLabel");
    let info = t.find_in(seat, "inviteInfoContainer");
    let actions = t.find_in(seat, "inviteActionsContainer");
    let add = t.find_in(seat, "btn_InvitePlayer");
    let add_i = t.find_in(add, "UI_Interactor");
    let second = t.find_in(t.find_in(other, "btn_InvitePlayer"), "UI_Interactor");
    let plus = t.find_in(t.find_in(t.find_in(seat, "settingStartingDamage"), "ButtonPlus"), "UI_Interactor");
    let change_team = t.find_in(t.find_in(seat, "buttonTeamIncrement"), "UI_Interactor");
    let card = t.find_in(t.find_in(seat, "UI_LAB_PlayerPanel_Character"), "buttonChangeCharacter");
    let edit = t.find_in(t.find_in(t.find_in(seat, "UI_LAB_PlayerPanel_Perks"), "buttonEdit"), "UI_Interactor");
    let remove = t.find_in(t.find_in(seat, "UI_ButtonSecondary"), "UI_Interactor");
    let available = |s: &MenuScreen, i| s.view.manager.interactor(i).unwrap().is_enabled();
    assert_eq!(t.widget(add).vis, Vis::Collapsed);
    assert!(s.view.visible_in_hierarchy(caption), "the only choice is Add Bot");
    assert!(!available(&s, add_i));
    lab.guest = Some(LabGuest::Pad(0));
    lab.block = Some(SandboxBlock::Queue);
    tick(&mut s, &mut e, &mut lab, 1.5);
    assert!(!available(&s, add_i));
    lab.block = None;
    tick(&mut s, &mut e, &mut lab, 2.0);
    assert!(available(&s, add_i), "a spare controller should enable the Add Player interactor");
    assert!(s.view.visible_in_hierarchy(add_i), "the empty slot should show Add Player");
    assert_eq!(s.view.tree().widget(s.view.tree().find_in(add, "label")).text, LAB_ADD_PLAYER);
    assert_eq!(s.view.tree().widget(caption).vis, Vis::Collapsed);
    assert_eq!(s.view.tree().widget(info).opacity, 1.);
    assert_eq!(s.view.tree().widget(actions).opacity, 0.);
    s.with_cx(&mut e.run(&mut lab), |cx| fire_focus(cx, add_i, 0));
    assert_eq!(s.view.tree().widget(info).opacity, 0.);
    assert_eq!(s.view.tree().widget(actions).opacity, 1.);
    s.with_cx(&mut e.run(&mut lab), |cx| fire_unfocus(cx, add_i, 0));
    assert_eq!(s.view.tree().widget(info).opacity, 1.);
    assert_eq!(s.view.tree().widget(actions).opacity, 0.);
    press(&mut s, &mut e, &mut lab, add_i);
    tick(&mut s, &mut e, &mut lab, 2.5);
    let guest = &lab.config.players[2];
    assert_eq!(guest.guest_device(), Some(LabGuest::Pad(0)));
    assert_eq!(guest.player_name, "Player 3");
    assert_eq!(guest.bot_difficulty, 0);
    assert!(!available(&s, second), "another seat cannot take the same controller");
    assert!(s.view.visible_in_hierarchy(s.view.tree().find_in(other, "addPlayerLabel")));
    assert!(!s.view.visible_in_hierarchy(s.view.tree().find_in(seat, "menuBehavior")));

    // A guest with a fighter selected stays editable when Lab Tools starts.
    lab.sandbox = true;
    lab.running = true;
    lab.config.players[2].character = Some("shaggy".into());
    lab.request_authority_config();
    tick(&mut s, &mut e, &mut lab, 3.0);
    for button in [card, edit, plus, change_team, remove] {
        let t = s.view.tree();
        let name = &t.widget(t.widget(button).parent.unwrap()).name;
        assert!(available(&s, button), "{name} should be enabled for a local guest");
        assert!(s.view.visible_in_hierarchy(button), "{name} should be visible for a local guest");
    }
    press(&mut s, &mut e, &mut lab, plus);
    tick(&mut s, &mut e, &mut lab, 3.5);
    press(&mut s, &mut e, &mut lab, change_team);
    tick(&mut s, &mut e, &mut lab, 4.0);
    let guest = &lab.config.players[2];
    assert!(guest.starting_damage > 0.);
    assert_eq!(guest.team_index, 3);
    assert_eq!(guest.guest_device(), Some(LabGuest::Pad(0)));
    press(&mut s, &mut e, &mut lab, remove);
    tick(&mut s, &mut e, &mut lab, 4.5);
    assert!(lab.config.players[2].account_id.is_empty());
    assert!(available(&s, second), "removing the guest frees their pad");
    lab.guest = Some(LabGuest::KeyboardMouse);
    press(&mut s, &mut e, &mut lab, second);
    assert_eq!(lab.config.players[1].guest_device(), Some(LabGuest::KeyboardMouse));
    s.with_cx(&mut e.run(&mut lab), |cx| cx.visit::<LabPauseMenu, _>(menu, |m, cx| m.hidden(cx)));
    s.remove(&mut e.run(&mut lab));
}

#[test]
fn the_edit_button_opens_the_perk_page_and_its_save_goes_to_the_config() {
    use mvs_ui::menu::widgets::controls::buttons::ButtonSecondary;
    use mvs_ui::menu::widgets::controls::interactor::{set_focused, submit};
    use mvs_ui::menu::widgets::perks::PerksEquipper;
    use mvs_ui::slate::Vis;

    let Some(mut e) = env() else { return };
    let mut lab = fake();
    let view = MenuView::new(e.bundle.clone(), e.text.clone(), [1600, 900]);
    let mut s = MenuScreen::new(view, &mut e.run(&mut lab));
    let menu = s.with_cx(&mut e.run(&mut lab), |cx| {
        let w = MenuView::create(cx, "UI_LAB_PauseMenu");
        MenuView::add_to_viewport(cx, w, 0);
        cx.visit::<LabPauseMenu, _>(w, |m, cx| m.shown(cx));
        w
    });
    for i in 0..4 {
        tick(&mut s, &mut e, &mut lab, 1.0 + i as f64 * 0.02);
    }
    let vis = |s: &MenuScreen| {
        let t = s.view.tree();
        let lp = t.find_in(menu, "UI_LAB_Panel");
        t.widget(t.find_in(lp, "PerksContainer")).vis
    };
    // UI_LAB_PlayerPanel_Perks.buttonEdit of panel 0
    s.with_cx(&mut e.run(&mut lab), |cx| {
        let lp = cx.view.tree().find_in(menu, "UI_LAB_Panel");
        let panel = cx.view.tree().find_in(lp, "UI_LAB_PlayerPanel0");
        let row = cx.view.tree().find_in(panel, "UI_LAB_PlayerPanel_Perks");
        let b = cx.view.tree().find_in(row, "buttonEdit");
        let i = ButtonSecondary::interactor(cx, b);
        set_focused(cx, i, false);
        cx.view.manager.interactor_mut(i).unwrap().is_focused = true;
        submit(cx, i, 0);
    });
    tick(&mut s, &mut e, &mut lab, 2.0);
    assert_eq!(vis(&s), Vis::SelfHitTestInvisible, "the page's container is shown");
    let eq = {
        let t = s.view.tree();
        let lp = t.find_in(menu, "UI_LAB_Panel");
        t.find_in(lp, "UI_Perks_Equipper")
    };
    assert_eq!(s.view.controller::<PerksEquipper>(eq).unwrap().character.as_deref(), Some("shaggy"));
    // Ready: the page's save reaches the config, the container hides after 0.1 s
    let sent = lab.sent.len();
    s.with_cx(&mut e.run(&mut lab), |cx| {
        cx.visit::<PerksEquipper, _>(eq, |p, cx| p.ready(cx, true));
    });
    assert!(lab.sent.len() > sent, "the config was sent");
    tick(&mut s, &mut e, &mut lab, 2.5);
    assert_eq!(vis(&s), Vis::Hidden);
    s.with_cx(&mut e.run(&mut lab), |cx| cx.visit::<LabPauseMenu, _>(menu, |m, cx| m.hidden(cx)));
    s.remove(&mut e.run(&mut lab));
}

/// The starting damage's plus and minus change the local player's damage in the config, and a second press
/// moves it again.
#[test]
fn the_starting_damage_buttons_change_the_config() {
    use mvs_ui::menu::screens::lab::PlusMinusVertical;
    use mvs_ui::menu::widgets::controls::buttons::ButtonSecondary;
    use mvs_ui::menu::widgets::controls::interactor::{set_focused, submit};

    let Some(mut e) = env() else { return };
    let mut lab = fake();
    let view = MenuView::new(e.bundle.clone(), e.text.clone(), [1600, 900]);
    let mut s = MenuScreen::new(view, &mut e.run(&mut lab));
    let menu = s.with_cx(&mut e.run(&mut lab), |cx| {
        let w = MenuView::create(cx, "UI_LAB_PauseMenu");
        MenuView::add_to_viewport(cx, w, 0);
        cx.visit::<LabPauseMenu, _>(w, |m, cx| m.shown(cx));
        w
    });
    for i in 0..4 {
        tick(&mut s, &mut e, &mut lab, 1.0 + i as f64 * 0.02);
    }
    let press = |s: &mut MenuScreen, e: &mut Env, lab: &mut Fake, name: &str| {
        s.with_cx(&mut e.run(lab), |cx| {
            let lp = cx.view.tree().find_in(menu, "UI_LAB_Panel");
            let panel = cx.view.tree().find_in(lp, "UI_LAB_PlayerPanel0");
            let dmg = cx.view.tree().find_in(panel, "settingStartingDamage");
            let b = cx.view.tree().find_in(dmg, name);
            let i = ButtonSecondary::interactor(cx, b);
            set_focused(cx, i, false);
            cx.view.manager.interactor_mut(i).unwrap().is_focused = true;
            submit(cx, i, 0);
        });
    };
    let shown = |s: &mut MenuScreen| {
        let t = s.view.tree();
        let lp = t.find_in(menu, "UI_LAB_Panel");
        let dmg = t.find_in(t.find_in(lp, "UI_LAB_PlayerPanel0"), "settingStartingDamage");
        s.view.controller::<PlusMinusVertical>(dmg).unwrap().value
    };
    tick(&mut s, &mut e, &mut lab, 3.0);
    press(&mut s, &mut e, &mut lab, "ButtonPlus");
    tick(&mut s, &mut e, &mut lab, 3.5);
    let first = lab.config.players[0].starting_damage;
    assert!(first > 0.0, "the first plus moved the damage (shown {})", shown(&mut s));
    press(&mut s, &mut e, &mut lab, "ButtonPlus");
    tick(&mut s, &mut e, &mut lab, 4.0);
    assert!(lab.config.players[0].starting_damage > first, "the second plus moved it again");
    press(&mut s, &mut e, &mut lab, "ButtonMinus");
    tick(&mut s, &mut e, &mut lab, 4.5);
    assert_eq!(lab.config.players[0].starting_damage, first, "minus took one step back");
    assert_eq!(shown(&mut s), first);
    s.with_cx(&mut e.run(&mut lab), |cx| cx.visit::<LabPauseMenu, _>(menu, |m, cx| m.hidden(cx)));
    s.remove(&mut e.run(&mut lab));
}

/// A pick in one of a bot panel's behaviour menus as a click takes it: the row's main interactor opens its context
/// menu, the menu's button with the id is submitted.
fn pick_behavior(s: &mut MenuScreen, e: &mut Env, lab: &mut Fake, menu: mvs_ui::slate::WidgetId, row: &str, id: &str) {
    use mvs_ui::menu::widgets::controls::interactor::{set_focused, submit};
    s.with_cx(&mut e.run(lab), |cx| {
        let lp = cx.view.tree().find_in(menu, "UI_LAB_Panel");
        let panel = cx.view.tree().find_in(lp, "UI_LAB_PlayerPanel1");
        let m = cx.view.tree().find_in(panel, row);
        let i = cx.view.tree().find_in(m, "mainInteractor");
        set_focused(cx, i, false);
        cx.view.manager.interactor_mut(i).unwrap().is_focused = true;
        submit(cx, i, 0);
    });
    let now = lab.clock + 0.3;
    tick(s, e, lab, now);
    s.with_cx(&mut e.run(lab), |cx| {
        // the context menu's button: the newest interactor with the id
        let t = cx.view.tree();
        let b = t
            .ids()
            .filter(|&w| cx.view.manager.interactor(w).is_some_and(|s| s.id == id))
            .max_by_key(|&w| t.born(w))
            .unwrap_or_else(|| panic!("no button {id} in {row}'s context menu"));
        set_focused(cx, b, false);
        cx.view.manager.interactor_mut(b).unwrap().is_focused = true;
        submit(cx, b, 0);
    });
    let now = lab.clock + 0.6;
    tick(s, e, lab, now);
}

#[test]
fn a_bots_behaviour_pick_sends_its_ebotbehavior_and_keeps_it_a_bot() {
    let Some(mut e) = env() else { return };
    let mut lab = fake();
    let view = MenuView::new(e.bundle.clone(), e.text.clone(), [1600, 900]);
    let mut s = MenuScreen::new(view, &mut e.run(&mut lab));
    let menu = s.with_cx(&mut e.run(&mut lab), |cx| {
        let w = MenuView::create(cx, "UI_LAB_PauseMenu");
        MenuView::add_to_viewport(cx, w, 0);
        cx.visit::<LabPauseMenu, _>(w, |m, cx| m.shown(cx));
        w
    });
    for i in 0..4 {
        tick(&mut s, &mut e, &mut lab, 1.0 + i as f64 * 0.02);
    }
    s.with_cx(&mut e.run(&mut lab), |cx| {
        let lp = cx.view.tree().find_in(menu, "UI_LAB_Panel");
        let panel = cx.view.tree().find_in(lp, "UI_LAB_PlayerPanel1");
        let btn = cx.view.tree().find_in(panel, "btn_InviteBot");
        let i = cx.view.tree().find_in(btn, "UI_Interactor");
        mvs_ui::menu::widgets::controls::interactor::set_focused(cx, i, false);
        cx.view.manager.interactor_mut(i).unwrap().is_focused = true;
        mvs_ui::menu::widgets::controls::interactor::submit(cx, i, 0);
    });
    tick(&mut s, &mut e, &mut lab, 2.0);
    assert_eq!(lab.config.players[1].bot_difficulty, 1, "a new bot is recovery");

    // (menu, id, the EBotBehavior sent): UI_LAB_PlayerPanel GetBotDifficulty
    let picks = [
        ("menuBehavior", "fight", 2),
        ("menuBehaviorFight", "hard", 5),
        ("menuBehaviorFight", "medium", 4),
        ("menuBehaviorFight", "veryeasy", 2),
        ("menuBehaviorFight", "easy", 3),
        // (the port's own Expert entry, after Hard)
        ("menuBehaviorFight", "expert", 29),
        ("menuBehavior", "evade", 11),
        ("menuBehaviorEvade", "evadeBack", 9),
        ("menuBehaviorEvade", "evadeNeutral", 8),
        ("menuBehaviorEvade", "evadeForward", 10),
        ("menuBehavior", "normalAttack", 12),
        ("menuBehaviorDirection", "up", 14),
        ("menuBehaviorDirection", "forward", 15),
        ("menuBehavior", "specialAttack", 16),
        ("menuBehaviorDirection", "down", 17),
        ("menuBehavior", "evade_di", 24),
        ("menuBehaviorDIDirection", "back", 25),
        ("menuBehaviorDIDirection", "down", 27),
        ("menuBehaviorDIDirection", "up", 26),
        // (the menu has no stun_di entry)
        ("menuBehavior", "idle", 6),
        ("menuBehavior", "jumping", 7),
        ("menuBehavior", "patrolling", 28),
        ("menuBehavior", "recovery", 1),
    ];
    for (row, id, want) in picks {
        let sent = lab.sent.len();
        pick_behavior(&mut s, &mut e, &mut lab, menu, row, id);
        assert!(lab.sent.len() > sent, "{row} {id}: no config sent");
        assert_eq!(lab.config.players[1].bot_difficulty, want, "{row} {id}");
        // the broadcast came back through take_config: the panel is still a bot
        let is_bot = s.with_cx(&mut e.run(&mut lab), |cx| {
            let lp = cx.view.tree().find_in(menu, "UI_LAB_Panel");
            let panel = cx.view.tree().find_in(lp, "UI_LAB_PlayerPanel1");
            cx.visit::<LabPlayerPanel, _>(panel, |p, _| p.is_bot).unwrap()
        });
        assert!(is_bot, "{row} {id}: the panel turned human");
    }
    s.with_cx(&mut e.run(&mut lab), |cx| cx.visit::<LabPauseMenu, _>(menu, |m, cx| m.hidden(cx)));
    s.remove(&mut e.run(&mut lab));
}

#[test]
fn the_random_fighter_portrait_material_is_in_the_bundle() {
    let Some(e) = env() else { return };
    let key = "MI_Quad_RandomChar_Lab";
    let found = e.bundle.materials.contains_key(key) || e.bundle.materials.values().any(|p| p.ends_with(key));
    assert!(found, "{key} is not among the bundle's materials (a short name that slate's resolve leaves as it is)");
}

#[test]
fn the_row_shows_its_perks_and_a_tile_opens_the_perk_page() {
    use mvs_ui::menu::widgets::controls::interactor::{set_focused, submit};
    use mvs_ui::menu::widgets::perks::{PerkItem, PerksLoadout};
    use mvs_ui::slate::Vis;

    let Some(mut e) = env() else { return };
    let mut lab = fake();
    let view = MenuView::new(e.bundle.clone(), e.text.clone(), [1600, 900]);
    let id = view
        .fighters()
        .get("shaggy")
        .and_then(|f| f.perks.as_ref())
        .and_then(|p| p.lists.iter().flatten().next().cloned());
    let Some(id) = id else { return };
    let mut s = MenuScreen::new(view, &mut e.run(&mut lab));
    let menu = s.with_cx(&mut e.run(&mut lab), |cx| {
        let w = MenuView::create(cx, "UI_LAB_PauseMenu");
        MenuView::add_to_viewport(cx, w, 0);
        cx.visit::<LabPauseMenu, _>(w, |m, cx| m.shown(cx));
        w
    });
    for i in 0..4 {
        tick(&mut s, &mut e, &mut lab, 1.0 + i as f64 * 0.02);
    }
    // the panel's SetPerks (the page's save, a config's perks) reaches the row's tiles
    let saved = id.clone();
    let shown = s.with_cx(&mut e.run(&mut lab), |cx| {
        let lp = cx.view.tree().find_in(menu, "UI_LAB_Panel");
        let panel = cx.view.tree().find_in(lp, "UI_LAB_PlayerPanel0");
        cx.visit::<LabPlayerPanel, _>(panel, |p, cx| p.set_perks(cx, &[None, Some(saved), None, None]));
        let row = cx.view.tree().find_in(panel, "UI_LAB_PlayerPanel_Perks");
        let lo = cx.view.tree().find_in(row, "UI_Perks_Loadout");
        cx.view.controller::<PerksLoadout>(lo).unwrap().equipped_perks(false)
    });
    assert!(shown.iter().flatten().any(|p| p.id == id), "the row's loadout holds the saved perk");
    // a tile pressed opens the page
    s.with_cx(&mut e.run(&mut lab), |cx| {
        let lp = cx.view.tree().find_in(menu, "UI_LAB_Panel");
        let panel = cx.view.tree().find_in(lp, "UI_LAB_PlayerPanel0");
        let row = cx.view.tree().find_in(panel, "UI_LAB_PlayerPanel_Perks");
        let lo = cx.view.tree().find_in(row, "UI_Perks_Loadout");
        let item = PerksLoadout::items_of(cx, lo)[1];
        let i = PerkItem::interactor(cx, item);
        set_focused(cx, i, false);
        cx.view.manager.interactor_mut(i).unwrap().is_focused = true;
        submit(cx, i, 0);
    });
    tick(&mut s, &mut e, &mut lab, 2.0);
    let t = s.view.tree();
    let lp = t.find_in(menu, "UI_LAB_Panel");
    assert_eq!(t.widget(t.find_in(lp, "PerksContainer")).vis, Vis::SelfHitTestInvisible, "the page opened");
    s.with_cx(&mut e.run(&mut lab), |cx| cx.visit::<LabPauseMenu, _>(menu, |m, cx| m.hidden(cx)));
    s.remove(&mut e.run(&mut lab));
}

/// Lab Tools is the only added switch. Its interactor follows availability, not player count.
#[test]
fn the_lab_tools_switch_works_with_any_roster_and_dims_when_blocked() {
    use mvs_ui::menu::custom_text::{LAB_TOOLS_2D, LAB_TOOLS_LABEL, LAB_TOOLS_LEAVE, LAB_TOOLS_QUEUE};
    let Some(mut e) = env() else { return };
    let mut lab = fake();
    let view = MenuView::new(e.bundle.clone(), e.text.clone(), [1600, 900]);
    let mut s = MenuScreen::new(view, &mut e.run(&mut lab));
    let menu = s.with_cx(&mut e.run(&mut lab), |cx| {
        let w = MenuView::create(cx, "UI_LAB_PauseMenu");
        MenuView::add_to_viewport(cx, w, 0);
        cx.visit::<LabPauseMenu, _>(w, |m, cx| m.shown(cx));
        w
    });
    tick(&mut s, &mut e, &mut lab, 1.0);
    let t = s.view.tree();
    let panel = t.find_in(menu, "UI_LAB_Panel");
    assert!(!t.ids().any(|id| t.widget(id).name == "Btn_Experimental"));
    let tools = t.find_in(panel, "toggleSandbox");
    let hazards = t.find_in(panel, "toggleHazardsEnabled");
    let added = t
        .widget(t.widget(hazards).parent.unwrap())
        .children
        .iter()
        .copied()
        .filter(|&id| id != hazards && t.user_class(id) == t.user_class(tools) && s.view.visible_in_hierarchy(id))
        .collect::<Vec<_>>();
    assert_eq!(added, [tools]);
    let switch = t.find_in(tools, "UI_Interactor");
    let resume = t.find_in(t.find_in(panel, "buttonResume"), "UI_Interactor");
    let manager = &s.view.manager;
    assert_eq!(manager.interactor(switch).unwrap().context, manager.interactor(resume).unwrap().context);
    let check = |s: &MenuScreen, available: bool, on: bool, label: &str| {
        let t = s.view.tree();
        assert_eq!(t.widget(t.find_in(tools, "Label")).text, label);
        assert_eq!(s.view.manager.interactor(switch).unwrap().is_enabled(), available);
        assert_eq!(t.widget(tools).opacity < 1., !available);
        assert_eq!(t.widget(t.find_in(tools, "Checkmark")).vis != mvs_ui::slate::Vis::Hidden, on);
    };
    check(&s, true, false, LAB_TOOLS_LABEL);
    press(&mut s, &mut e, &mut lab, switch);
    assert!(lab.sandbox);
    lab.loading = true;
    tick(&mut s, &mut e, &mut lab, 1.5);
    check(&s, true, true, LAB_TOOLS_LABEL);
    // Preparation has its own caption below the panel, leaving the switch label in place.
    let mut list = mvs_ui::element::ElementList::default();
    s.frame(&mut e.run(&mut lab), &[], 1.5, &mut list);
    let Some(mvs_ui::element::Element::Text(line)) = list.elements.last().map(|e| &e.element) else {
        panic!("missing Lab Tools preparation notice")
    };
    let g = &line.geometry;
    let [sx, _, _, sy, x, y] = g.transform;
    assert!((x + g.size[0] * sx / 2. - 800.).abs() < 12.);
    assert!((y + g.size[1] * sy / 2. - 868.).abs() < 2.);
    lab.loading = false;
    lab.running = true;
    tick(&mut s, &mut e, &mut lab, 2.0);
    check(&s, true, true, LAB_TOOLS_LABEL);
    press(&mut s, &mut e, &mut lab, switch);
    tick(&mut s, &mut e, &mut lab, 2.5);
    check(&s, true, false, LAB_TOOLS_LEAVE);
    lab.running = false;
    for (time, reason, label) in
        [(3.0, SandboxBlock::Queue, LAB_TOOLS_QUEUE), (4.0, SandboxBlock::Depth3d, LAB_TOOLS_2D)]
    {
        lab.block = Some(reason);
        tick(&mut s, &mut e, &mut lab, time);
        check(&s, false, false, label);
        press(&mut s, &mut e, &mut lab, switch);
        assert!(!lab.sandbox);
    }
    lab.block = None;
    for i in 1..4 {
        lab.config.players[i] = player(&format!("bot{i}"), "Bot", Some("shaggy"));
    }
    lab.request_authority_config();
    tick(&mut s, &mut e, &mut lab, 5.0);
    check(&s, true, false, LAB_TOOLS_LABEL);
    press(&mut s, &mut e, &mut lab, switch);
    assert!(lab.sandbox);
    s.with_cx(&mut e.run(&mut lab), |cx| cx.visit::<LabPauseMenu, _>(menu, |m, cx| m.hidden(cx)));
    s.remove(&mut e.run(&mut lab));
}

/// The map tile opens the live selector. Both built-in variants and downloaded copies send their
/// exact map ID back to the Lab without changing the hazard switch.
#[test]
fn the_map_tile_opens_the_stage_select_screen_and_its_pick_goes_to_the_config() {
    use mvs_ui::menu::scene::SceneCmd;
    use mvs_ui::menu::screens::stage_select::StageSelect;
    use mvs_ui::menu::widgets::controls::interactor::{set_focused, submit};
    let Some(mut e) = env() else { return };
    let data = Arc::get_mut(&mut e.bundle).unwrap().menu.as_mut().unwrap();
    let copy = "map_stage_moonbridge_copy";
    let mut stage = data.maps["map_custom_moonbridge"].clone();
    stage.display_name = "Moonbridge Copy".into();
    stage.slug = copy.into();
    data.maps.insert(copy.into(), stage);
    data.offline_maps_local.push(copy.into());
    let mut lab = fake();
    let view = MenuView::new(e.bundle.clone(), e.text.clone(), [1600, 900]);
    let mut s = MenuScreen::new(view, &mut e.run(&mut lab));
    let menu = s.with_cx(&mut e.run(&mut lab), |cx| {
        let w = MenuView::create(cx, "UI_LAB_PauseMenu");
        MenuView::add_to_viewport(cx, w, 0);
        cx.visit::<LabPauseMenu, _>(w, |m, cx| m.shown(cx));
        w
    });
    tick(&mut s, &mut e, &mut lab, 3.0);
    let press = |s: &mut MenuScreen, e: &mut Env, lab: &mut Fake, i: mvs_ui::slate::WidgetId| {
        s.with_cx(&mut e.run(lab), |cx| {
            cx.view.manager.cursor_mode[0] = false;
            set_focused(cx, i, false);
            cx.view.manager.interactor_mut(i).unwrap().is_focused = true;
            submit(cx, i, 0);
        });
    };
    let hazards = {
        let t = s.view.tree();
        let panel = t.find_in(menu, "UI_LAB_Panel");
        t.find_in(t.find_in(panel, "toggleHazardsEnabled"), "UI_Interactor")
    };
    press(&mut s, &mut e, &mut lab, hazards);
    tick(&mut s, &mut e, &mut lab, 3.2);
    assert!(lab.config.allow_hazards);
    let tile = s.with_cx(&mut e.run(&mut lab), |cx| {
        let lp = cx.view.tree().find_in(menu, "UI_LAB_Panel");
        let t = cx.view.tree().find_in(lp, "UI_LAB_MapInfo");
        cx.view.tree().find_in(t, "UI_Interactor")
    });
    press(&mut s, &mut e, &mut lab, tile);
    tick(&mut s, &mut e, &mut lab, 3.5);
    let m = s.view.manager.get_modal("mapSelector").expect("the stage select screen is up");
    let (card, want) = s
        .with_cx(&mut e.run(&mut lab), |cx| {
            cx.visit::<StageSelect, _>(m, |st, _| {
                let b = st.board()?;
                let k = (0..b.places.len()).find(|&i| b.places[i].variants.len() > 1 && b.places[i].open())?;
                Some((st.interactors()?.cards[k + 1], b.places[k].variant().map.name.clone()))
            })
        })
        .flatten()
        .expect("a place of several layouts");
    press(&mut s, &mut e, &mut lab, card);
    tick(&mut s, &mut e, &mut lab, 4.0);
    assert!(s.view.manager.get_modal("mapSelector").is_none(), "a pick closes the screen");
    assert_eq!(lab.config.selected_map, want, "the pick is the Lab's map");
    assert!(lab.config.allow_hazards, "the map pick keeps the hazards switch");
    press(&mut s, &mut e, &mut lab, tile);
    tick(&mut s, &mut e, &mut lab, 4.5);
    let m = s.view.manager.get_modal("mapSelector").unwrap();
    let card = s
        .with_cx(&mut e.run(&mut lab), |cx| {
            cx.visit::<StageSelect, _>(m, |st, _| {
                let b = st.board()?;
                let (k, _) = b.find(copy)?;
                assert_ne!(k, b.find("map_custom_moonbridge")?.0);
                Some(st.interactors()?.cards[k + 1])
            })
        })
        .flatten()
        .expect("an enabled copy in the Lab selector");
    press(&mut s, &mut e, &mut lab, card);
    tick(&mut s, &mut e, &mut lab, 5.);
    assert_eq!(lab.config.selected_map, copy);
    assert!(lab.config.allow_hazards);
    assert!(s.view.manager.get_modal("mapSelector").is_none());
    let asked = s.view.take_scene_cmds().into_iter().any(|c| matches!(c, SceneCmd::Backdrop(Some(_))));
    assert!(asked, "the Lab's stage select asks the live backdrop");
    s.with_cx(&mut e.run(&mut lab), |cx| cx.visit::<LabPauseMenu, _>(menu, |m, cx| m.hidden(cx)));
    s.remove(&mut e.run(&mut lab));
}
