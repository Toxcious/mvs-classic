//! The Settings panel on the menu bundle: made, its Graphics page built, a pick written into the settings, a
//! volume row writing its volume, the Controls page it opens on and the Interface and Classic pages writing their
//! rows. Needs the dev store; without one each test says so and passes.

use std::sync::Arc;

use mvs_settings::{Settings, WindowMode};
use mvs_ui::Bundle;
use mvs_ui::bindings::Bindings;
use mvs_ui::element::ElementList;
use mvs_ui::menu::controller::{Controller, MenuRun};
use mvs_ui::menu::input::{MenuInput, MenuPad, Pointer};
use mvs_ui::menu::local_play_match::{Device, local_player_devices, set_local_player_devices};
use mvs_ui::menu::prefs::{DisplayInfo, WindowInfo};
use mvs_ui::menu::widgets::controls::buttons::ToggleSwitch;
use mvs_ui::menu::widgets::controls::input_binding::{InputBinding, InputBindingSet};
use mvs_ui::menu::widgets::controls::input_label::break_apart_mappings;
use mvs_ui::menu::widgets::preferences_graphics::PreferencesGraphics;
use mvs_ui::menu::widgets::preferences_interface::PreferencesInterface;
use mvs_ui::menu::widgets::section_bar::SectionBar;
use mvs_ui::menu::{Manager, MenuScreen, MenuSink, MenuView};
use mvs_ui::slate::{Vis, Widget, WidgetId};
use mvs_ui::text::{Fonts, GameText};

struct Env {
    bundle: Arc<Bundle>,
    text: Arc<GameText>,
    fonts: Fonts,
    prefs: Settings,
    bindings: Bindings,
    sink: Sink,
    pointer: Pointer,
}

/// No sound; with a window mode, one display and the window on it in that mode (the Graphics page's window rows).
#[derive(Default)]
struct Sink(Option<WindowMode>);

impl MenuSink for Sink {
    fn post(&mut self, _event: &str) {}
    fn has_event(&self, _event: &str) -> bool {
        true
    }
    fn set_rtpc(&mut self, _name: &str, _value: f64, _interp_ms: f64) {}
    fn set_switch(&mut self, _group: &str, _value: &str) {}
    fn set_state(&mut self, _group: &str, _value: &str) {}
    fn displays(&self) -> Vec<DisplayInfo> {
        let d = DisplayInfo { name: "DISPLAY1".into(), size: [1920, 1080], refresh_hz: 60.0, primary: true };
        self.0.map(|_| d).into_iter().collect()
    }
    fn window(&self) -> WindowInfo {
        WindowInfo { mode: self.0.unwrap_or(WindowMode::Windowed), size: [1280, 720], display: 0 }
    }
}

fn env() -> Option<Env> {
    let store = match mvs_store::Store::open(mvs_store::dev_store_dir()) {
        Ok(s) if s.version("font").is_some() && s.version("ui").is_some() => s,
        _ => {
            eprintln!("no dev store with the font and ui kinds: skipped");
            return None;
        }
    };
    let bundle = Bundle::load(&store, "menu").ok()?;
    if !bundle.widgets.contains_key("UI_PreferencesPanelRework") {
        eprintln!("no UI_PreferencesPanelRework in the bundle: skipped");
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
        sink: Sink::default(),
        pointer: Pointer::default(),
    })
}

impl Env {
    fn run(&mut self) -> MenuRun<'_> {
        MenuRun {
            fonts: &mut self.fonts,
            prefs: &mut self.prefs,
            bindings: &mut self.bindings,
            sink: &mut self.sink,
            pointer: &mut self.pointer,
            lab: None,
            pause: None,
            tutorial: None,
        }
    }

    fn screen(&mut self) -> MenuScreen {
        let view = MenuView::new(self.bundle.clone(), self.text.clone(), [1600, 900]);
        MenuScreen::new(view, &mut self.run())
    }
}

#[test]
fn the_panel_builds_its_graphics_page_and_writes_the_picks() {
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    let g = s.with_cx(&mut e.run(), |cx| {
        let w = MenuView::create(cx, "UI_PreferencesGraphicsRework");
        MenuView::add_to_viewport(cx, w, 0);
        w
    });
    assert!(s.view.is_constructed(g));
    // the rows the port cannot honour are collapsed, the window's rows too (no displays given)
    let vs = s.view.tree().find_in(g, "UI_ToggleVerticalSync");
    assert_eq!(s.view.tree().widget(vs).vis, Vis::Collapsed);
    let wm = s.view.tree().find_in(g, "DropdownWindowMode");
    assert_eq!(s.view.tree().widget(wm).vis, Vis::Collapsed);
    // Constrain Mouse Cursor to Viewport: off, shown only in windowed fullscreen (none here), its switch writes it
    let lock = s.view.tree().find_in(g, "UI_ToggleLockMouseToViewport");
    assert_eq!(s.view.tree().widget(lock).vis, Vis::Collapsed);
    assert!(!s.with_cx(&mut e.run(), |cx| cx.visit::<ToggleSwitch, _>(lock, |t, _| t.is_on)).unwrap());
    s.with_cx(&mut e.run(), |cx| click_toggle(cx, lock));
    assert!(e.prefs.input.players[0].lock_mouse_to_viewport);
    // the frame rate row is added under the display row
    assert!(
        s.view.tree().widget(s.view.tree().widget(wm).parent.unwrap()).children.iter().any(|&c| s
            .view
            .tree()
            .widget(c)
            .name
            == "DropdownFrameRateLimit")
    );
    // an anti-aliasing and a resolution scale pick
    s.with_cx(&mut e.run(), |cx| {
        cx.visit::<PreferencesGraphics, _>(g, |p, cx| {
            p.handle(cx, 5, &(1_i32, "1".to_string()));
            p.handle(cx, 4, &(0_i32, "50".to_string()));
            p.handle(cx, 6, &(1_i32, "1".to_string()));
        });
    });
    assert_eq!(e.prefs.graphics.anti_aliasing_quality, 1);
    assert_eq!(e.prefs.graphics.texture_quality, 1);
    assert!(e.prefs.graphics.resolution_quality < 100.0 && e.prefs.graphics.resolution_quality >= 10.0);
}

#[test]
fn the_mouse_lock_row_shows_in_windowed_fullscreen_only() {
    let Some(mut e) = env() else { return };
    e.sink = Sink(Some(WindowMode::WindowedFullscreen));
    let mut s = e.screen();
    let g = s.with_cx(&mut e.run(), |cx| {
        let w = MenuView::create(cx, "UI_PreferencesGraphicsRework");
        MenuView::add_to_viewport(cx, w, 0);
        w
    });
    let lock = s.view.tree().find_in(g, "UI_ToggleLockMouseToViewport");
    assert_eq!(s.view.tree().widget(lock).vis, Vis::Visible);
    // a pick of Windowed hides it, of Windowed Fullscreen shows it again
    let pick = |s: &mut MenuScreen, e: &mut Env, id: &str| {
        s.with_cx(&mut e.run(), |cx| {
            cx.visit::<PreferencesGraphics, _>(g, |p, cx| p.handle(cx, 1, &(0_i32, id.to_string())))
        })
    };
    pick(&mut s, &mut e, "windowed");
    assert_eq!(s.view.tree().widget(lock).vis, Vis::Collapsed);
    pick(&mut s, &mut e, "windowedFullscreen");
    assert_eq!(s.view.tree().widget(lock).vis, Vis::Visible);
}

#[test]
fn a_volume_row_writes_its_volume() {
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    let panel = s.with_cx(&mut e.run(), |cx| {
        let w = MenuView::create(cx, "UI_PreferencesPanelRework");
        MenuView::add_to_viewport(cx, w, 0);
        let bar = cx.view.tree().find_in(w, "mainMenuSectionBar");
        cx.visit::<SectionBar, _>(bar, |b, cx| b.button_clicked(cx, "audio", true));
        w
    });
    let row = s.view.tree().find_in(panel, "UI_MusicVolume");
    s.with_cx(&mut e.run(), |cx| {
        cx.visit::<mvs_ui::menu::widgets::controls::buttons::PlusMinusHorizontal, _>(row, |r, cx| {
            r.set_percentage(cx, 0.5)
        });
    });
    assert!((e.prefs.audio.music - 0.5).abs() < 0.02, "{}", e.prefs.audio.music);
    assert_eq!(e.prefs.audio.master, 1.0);
}

/// ToggleSwitch's click (its interactor's OnClick).
fn click_toggle(cx: &mut mvs_ui::menu::controller::Cx<'_>, w: WidgetId) {
    cx.visit::<ToggleSwitch, _>(w, |t, cx| t.handle(cx, 3, &()));
}

#[test]
fn the_panel_opens_on_the_controls_page_and_its_rows_write_the_input_settings() {
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    let panel = s.with_cx(&mut e.run(), |cx| {
        let w = MenuView::create(cx, "UI_PreferencesPanelRework");
        MenuView::add_to_viewport(cx, w, 0);
        w
    });
    // CONTROLS > Controller: the binding set has its rows, in the controller's mode
    let page = s.view.tree().find_in(panel, "UI_PreferencesControlsRework");
    assert!(s.view.is_constructed(page));
    let set = s.view.tree().find_in(page, "Bindings");
    let (rows, keyboard) = s.with_cx(&mut e.run(), |cx| {
        cx.visit::<InputBindingSet, _>(set, |b, _| (b.rows.len(), b.keyboard_mode)).unwrap()
    });
    assert!(rows > 10, "{rows} binding rows");
    assert!(!keyboard);
    // a switch writes player 0's preference
    let toggles = s.view.tree().find_in(page, "Toggles");
    let row = s.view.tree().find_in(toggles, "UI_ToggleSwapSideNeutralGround");
    s.with_cx(&mut e.run(), |cx| click_toggle(cx, row));
    assert!(e.prefs.input.players[0].swapped_attack_style_ground);
    assert!(!e.prefs.input.players[1].swapped_attack_style_ground);
}

#[test]
fn the_interface_page_writes_its_rows() {
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    let panel = s.with_cx(&mut e.run(), |cx| {
        let w = MenuView::create(cx, "UI_PreferencesPanelRework");
        MenuView::add_to_viewport(cx, w, 0);
        let bar = cx.view.tree().find_in(w, "mainMenuSectionBar");
        cx.visit::<SectionBar, _>(bar, |b, cx| b.button_clicked(cx, "interface", true));
        w
    });
    let canvas = s.view.tree().find_in(panel, "InterfaceCanvasv2");
    let page = *s.view.tree().widget(canvas).children.last().expect("the Interface page");
    assert!(s.view.is_constructed(page));
    // the port's own rows are on the Classic page, not here
    for n in ["UI_ToggleChatInMatch", "UI_ToggleShowInOnlineList", "UI_ToggleInvites"] {
        assert!(s.view.tree().find_opt(page, n).is_none(), "{n} on the Interface page");
    }
    s.with_cx(&mut e.run(), |cx| {
        // the cooldowns on the scoreboard (the position row's pick), Knockback Influence on
        cx.visit::<PreferencesInterface, _>(page, |p, cx| {
            p.handle(cx, 2, &(0_i32, "scoreboard".to_string()));
            p.handle(cx, 26, &true);
        });
    });
    let u = &e.prefs.ui;
    assert!(!u.world_show_cooldowns && u.hud_show_cooldowns);
    assert!(u.world_show_di);
    assert_eq!(mvs_ui::menu::prefs::preset_id(u), "custom");
}

#[test]
fn the_classic_section_shows_the_ports_own_rows_and_they_write_their_settings() {
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    let panel = s.with_cx(&mut e.run(), |cx| {
        let w = MenuView::create(cx, "UI_PreferencesPanelRework");
        MenuView::add_to_viewport(cx, w, 0);
        w
    });
    // CLASSIC is the bar's last section
    let bar = s.view.tree().find_in(panel, "mainMenuSectionBar");
    let last = s.with_cx(&mut e.run(), |cx| {
        cx.visit::<SectionBar, _>(bar, |b, cx| {
            b.button_clicked(cx, "classic", true);
            (b.button_by_id("classic"), b.current_selected_id())
        })
    });
    let (button, current) = last.unwrap();
    assert!(button.is_some());
    assert_eq!(current, "classic");
    // its page is the switcher's active one
    let sw = s.view.tree().find_in(panel, "WidgetSwitcher");
    let page = s.view.tree().find_in(panel, "PanelClassic");
    let active = s.view.tree().widget(sw).active as usize;
    assert_eq!(s.view.tree().widget(sw).children.get(active), Some(&page));
    let rows: Vec<_> = ["UI_ToggleChatInMatch", "UI_ToggleShowInOnlineList", "UI_ToggleInvites"]
        .iter()
        .map(|n| s.view.tree().find_in(page, n))
        .collect();
    for &r in &rows {
        assert!(s.view.is_constructed(r));
    }
    let u = &e.prefs.ui;
    assert!(u.chat_in_match && u.show_in_online_list && u.invites);
    s.with_cx(&mut e.run(), |cx| {
        for &r in &rows {
            click_toggle(cx, r);
        }
    });
    let u = &e.prefs.ui;
    assert!(!u.chat_in_match && !u.show_in_online_list && !u.invites);
    s.with_cx(&mut e.run(), |cx| click_toggle(cx, rows[1]));
    let u = &e.prefs.ui;
    assert!(!u.chat_in_match && u.show_in_online_list && !u.invites);
    // Weather Effects (moved here from the Graphics page): shown on, its clicks write the switch off and on again
    let weather = s.view.tree().find_in(page, "UI_ToggleWeatherEffects");
    let on = |s: &mut MenuScreen, e: &mut Env| {
        s.with_cx(&mut e.run(), |cx| cx.visit::<ToggleSwitch, _>(weather, |t, _| t.is_on)).unwrap()
    };
    assert!(on(&mut s, &mut e) && e.prefs.weather.effects);
    s.with_cx(&mut e.run(), |cx| click_toggle(cx, weather));
    assert!(!on(&mut s, &mut e) && !e.prefs.weather.effects);
    s.with_cx(&mut e.run(), |cx| click_toggle(cx, weather));
    assert!(on(&mut s, &mut e) && e.prefs.weather.effects);
    // New Results Screen: on by default, a click turns the cards off
    let cards = s.view.tree().find_in(page, "UI_ToggleResultsCards");
    assert!(e.prefs.ui.results_cards);
    s.with_cx(&mut e.run(), |cx| click_toggle(cx, cards));
    assert!(!e.prefs.ui.results_cards);
    // Motion Smoothing: on by default, a click turns it off
    let smooth = s.view.tree().find_in(page, "UI_ToggleMotionSmoothing");
    assert!(e.prefs.graphics.motion_smoothing);
    s.with_cx(&mut e.run(), |cx| click_toggle(cx, smooth));
    assert!(!e.prefs.graphics.motion_smoothing);
}

#[test]
fn the_wheel_scrolls_the_interface_page_built_after_the_panel_was_shown() {
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    s.view.set_parts(
        Box::new(mvs_ui::menu::scroll::ScrollBars::new(e.bundle.clone())),
        Box::new(mvs_ui::menu::rich_text::RichTexts::new(e.bundle.clone())),
    );
    let panel = s.with_cx(&mut e.run(), |cx| {
        let w = MenuView::create(cx, "UI_PreferencesPanelRework");
        MenuView::add_to_viewport(cx, w, 0);
        w
    });
    let mut t = 0.0;
    let mut frames = |e: &mut Env, s: &mut MenuScreen, input: &[MenuInput], n: usize| {
        for k in 0..n {
            t += 1.0 / 60.0;
            s.frame(&mut e.run(), if k == 0 { input } else { &[] }, t, &mut ElementList::default());
        }
    };
    frames(&mut e, &mut s, &[], 10);
    // the Interface page is built now, into the layer already shown
    s.with_cx(&mut e.run(), |cx| {
        let bar = cx.view.tree().find_in(panel, "mainMenuSectionBar");
        cx.visit::<SectionBar, _>(bar, |b, cx| b.button_clicked(cx, "interface", true));
    });
    frames(&mut e, &mut s, &[], 10);
    let page = s.view.tree().find_in(panel, "UI_PreferencesInterfaceRework");
    let sb = s.view.tree().find_in(page, "interfaceScrollBox");
    assert!(s.view.tree().widget(sb).scroll_max > 0.0);
    // the pointer over a row of the page (1600 x 900), one notch down
    let input = [MenuInput::MouseMove { x: 833.0, y: 667.0 }, MenuInput::Wheel { notches: -1.0 }];
    frames(&mut e, &mut s, &input, 30);
    assert!(s.view.tree().widget(sb).scroll > 0.0, "the page scrolled");
}

/// Defaults with player 0's Attack and Jump on a key and a pad button each.
fn input_defaults() -> mvs_data::InputDefaults {
    let mut d = mvs_data::InputDefaults::default();
    let row = |pairs: &[(&str, &[&str])]| {
        pairs.iter().map(|(a, ks)| (a.to_string(), ks.iter().map(|k| k.to_string()).collect())).collect()
    };
    d.rows.insert(
        "Default-P0".into(),
        row(&[("Attack", &["J", "Gamepad_FaceButton_Left"]), ("Jump", &["SpaceBar", "Gamepad_FaceButton_Bottom"])]),
    );
    d
}

/// The Settings panel on the Controls page with `input_defaults`, some frames in: the screen, the panel and the
/// frame clock.
struct Controls {
    e: Env,
    s: MenuScreen,
    panel: WidgetId,
    t: f64,
}

impl Controls {
    fn modal(bindings: Bindings) -> Option<Controls> {
        let mut e = env()?;
        e.bindings = bindings;
        let mut s = e.screen();
        s.with_cx(&mut e.run(), MenuView::enable_cursor);
        let panel = s.with_cx(&mut e.run(), |cx| {
            let w = Manager::show_modal(cx, "UI_PreferencesRework", "settings", "isolated", "").unwrap();
            cx.view.tree().find_in(w, "UI_PreferencesPanelRework")
        });
        let mut c = Controls { e, s, panel, t: 0. };
        c.frames(45, &[], None);
        Some(c)
    }

    fn new() -> Option<Controls> {
        let mut e = env()?;
        e.bindings = Bindings::new(&input_defaults());
        let mut s = e.screen();
        let panel = s.with_cx(&mut e.run(), |cx| {
            let w = MenuView::create(cx, "UI_PreferencesPanelRework");
            MenuView::add_to_viewport(cx, w, 0);
            w
        });
        let mut c = Controls { e, s, panel, t: 0.0 };
        c.frames(10, &[], None);
        Some(c)
    }

    /// P3's controls opened from Local Play or pause. The modal chooses the binding set from the device table.
    fn local(first: Device, third: Device) -> Option<Controls> {
        let mut e = env()?;
        e.bindings = Bindings::new(&input_defaults());
        let mut s = e.screen();
        let old = local_player_devices();
        set_local_player_devices(vec![Some(first), None, Some(third), None]);
        let panel = s.with_cx(&mut e.run(), |cx| {
            Manager::show_modal(cx, "UI_InputBindingModal", "inputSettings", "2", "").expect("shown")
        });
        set_local_player_devices(old);
        let mut c = Controls { e, s, panel, t: 0.0 };
        c.frames(10, &[], None);
        Some(c)
    }

    /// `n` frames: `input` in the first, the pad's state `pad` in each.
    fn frames(&mut self, n: usize, input: &[MenuInput], pad: Option<MenuPad>) {
        for k in 0..n {
            self.t += 1.0 / 60.0;
            let mut i: Vec<MenuInput> = if k == 0 { input.to_vec() } else { Vec::new() };
            if let Some(state) = pad {
                i.push(MenuInput::Pad { pad: 0, player: 0, state });
            }
            self.s.frame(&mut self.e.run(), &i, self.t, &mut ElementList::default());
        }
    }

    /// The binding row of mapping `action`.
    fn row(&mut self, action: &str) -> WidgetId {
        let page = self.s.view.tree().find_in(self.panel, "UI_PreferencesControlsRework");
        let set = self.s.view.tree().find_in(page, "Bindings");
        let rows =
            self.s.with_cx(&mut self.e.run(), |cx| cx.visit::<InputBindingSet, _>(set, |b, _| b.rows.clone())).unwrap();
        let name = |r| self.s.view.tree().props(r).get("Action Name").and_then(|v| v.as_str()).map(str::to_string);
        rows.into_iter().find(|&r| name(r).as_deref() == Some(action)).expect("the action's row")
    }

    /// A click of the row's slot button `slot` (0, 1 the pad's, 2, 3 the keyboard's): the row listens.
    fn listen(&mut self, row: WidgetId, slot: u32) {
        self.s.with_cx(&mut self.e.run(), |cx| cx.visit::<InputBinding, _>(row, |r, cx| r.handle(cx, 1 + slot, &())));
        // (longer than the 0.1 s in which the click's own press is not the new key)
        self.frames(10, &[], Some(MenuPad::default()));
    }

    /// The widget `name` of the row's label `label`, when it shows.
    fn shown(&self, row: WidgetId, label: &str, name: &str) -> Option<&Widget> {
        let t = self.s.view.tree();
        let l = t.find_in(row, label);
        let w = t.widget(t.find_in(l, name));
        (t.widget(l).vis != Vis::Collapsed && w.vis != Vis::Collapsed).then_some(w)
    }
}

#[test]
fn only_the_player_rebinding_can_bind_a_button_or_cancel_with_the_stick() {
    let Some(mut c) = Controls::local(Device::Pad(0), Device::Pad(1)) else { return };
    let attack = c.row("Attack");
    c.listen(attack, 0);
    let stick = MenuPad { axes: [0.0, 0.8, 0.0, 0.0], buttons: 0 };
    c.frames(1, &[], Some(stick));
    assert!(!c.s.view.manager.handle_input, "P1's stick cancelled P3's binding");
    c.frames(1, &[], Some(MenuPad { buttons: 1 << 2, ..MenuPad::default() }));
    assert!(!c.s.view.manager.handle_input, "P1's button ended P3's binding");
    assert!(c.e.prefs.input.bindings.is_none());

    let owner = |state| MenuInput::Pad { pad: 1, player: 2, state };
    c.frames(1, &[owner(MenuPad { buttons: 1 << 3, ..MenuPad::default() })], None);
    assert!(c.s.view.manager.handle_input);
    assert_eq!(c.e.prefs.input.bindings.as_ref().unwrap()["Attack-P2"], ["Gamepad_FaceButton_Top"]);

    c.listen(attack, 0);
    c.frames(1, &[owner(stick)], None);
    assert!(c.s.view.manager.handle_input, "P3 can still cancel with their own stick");
    assert_eq!(c.e.bindings.action_mapping("Attack", 2).collect::<Vec<_>>(), ["Gamepad_FaceButton_Top"]);

    // The guest edits their own layout even when the host moved last.
    use mvs_ui::controllers::{Style, set_styles};
    let mut players = [None; 8];
    players[0] = Some(0);
    players[2] = Some(1);
    set_styles([Style::Ps4, Style::Nintendo, Style::Xbox, Style::Xbox], 0, players);
    c.frames(2, &[], None);
    let primary = c.shown(attack, "UI_InputLabel_GP1", "buttonIcon").and_then(|w| w.tex.as_deref());
    assert!(primary.is_some_and(|t| t.ends_with("XB-Icon-X")), "guest's north button: {primary:?}");
    set_styles([Style::Xbox; 4], 0, [None; 8]);
}

#[test]
fn a_shared_keyboard_layout_listens_to_the_player_editing_it() {
    let Some(mut c) = Controls::local(Device::Kbm, Device::Keyboard(1)) else { return };
    let attack = c.row("Attack");
    c.listen(attack, 2);
    let press = |key, player, keyboard| MenuInput::Key { key, down: true, repeat: false, player, keyboard };
    c.frames(1, &[press("K", 0, 0)], None);
    assert!(!c.s.view.manager.handle_input, "P1's keyboard took P3's slot");
    c.frames(1, &[press("L", 2, 1)], None);
    assert!(c.s.view.manager.handle_input);
    assert_eq!(c.e.prefs.input.bindings.as_ref().unwrap()["Attack-P0"], ["L", "Gamepad_FaceButton_Left"]);
}

#[test]
fn a_rebound_pad_slot_shows_its_new_button_and_the_settings_keep_it() {
    let Some(mut c) = Controls::new() else { return };
    let attack = c.row("Attack");
    let icon = |c: &Controls| c.shown(attack, "UI_InputLabel_GP1", "buttonIcon").and_then(|w| w.tex.clone());
    assert_eq!(icon(&c).as_deref(), c.s.view.input_icon("Gamepad_FaceButton_Left"));
    // the first pad slot listens, then the pad's top face button
    c.listen(attack, 0);
    let top = MenuPad { axes: [0.0; 4], buttons: 1 << 3 };
    c.frames(3, &[], Some(top));
    c.frames(10, &[], Some(MenuPad::default()));
    assert_eq!(c.e.bindings.action_mapping("Attack", 0).collect::<Vec<_>>(), ["J", "Gamepad_FaceButton_Top"]);
    let saved = c.e.prefs.input.bindings.as_ref().expect("the settings' copy");
    assert_eq!(saved["Attack-P0"], ["J", "Gamepad_FaceButton_Top"]);
    // the slot shows the new button, and the row listens no more
    assert_eq!(icon(&c).as_deref(), c.s.view.input_icon("Gamepad_FaceButton_Top"));
    assert!(c.s.view.manager.handle_input);
}

#[test]
fn an_empty_alternate_accepts_a_click_and_the_wrong_device_does_not_end_capture() {
    let Some(mut c) = Controls::modal(Bindings::new(&input_defaults())) else { return };
    let jump = c.row("Jump");
    let click = |c: &mut Controls, parent, name: &str| {
        let tree = c.s.view.tree();
        let p = tree.painted(tree.find_in(parent, name)).expect("visible control");
        let x = p.transform[4] + p.transform[0] * p.size[0] * 0.5;
        let y = p.transform[5] + p.transform[3] * p.size[1] * 0.5;
        for event in [
            MenuInput::MouseMove { x, y },
            MenuInput::MouseButton { button: 0, down: true },
            MenuInput::MouseButton { button: 0, down: false },
        ] {
            c.frames(8, &[event], None);
        }
    };
    let alternate = c.s.view.tree().find_in(jump, "Gamepad2");
    click(&mut c, alternate, "EmptyBinding");
    let caption = |c: &Controls| {
        let tree = c.s.view.tree();
        tree.widget(tree.find_in(alternate, "BindingCaption")).text.clone()
    };
    assert!(!c.s.view.manager.handle_input);
    assert!(c.shown(jump, "UI_InputLabel_GP1", "buttonIcon").is_some());
    let waiting = caption(&c);
    setup_picture(&mut c, "binding-listening.png");
    let key = |key| MenuInput::Key { key, down: true, repeat: false, player: 0, keyboard: 0 };
    c.frames(1, &[key("K")], None);
    assert!(!c.s.view.manager.handle_input);
    assert_ne!(caption(&c), waiting);
    c.frames(2, &[key("Escape")], None);
    assert!(c.s.view.manager.handle_input);
    assert!(c.e.prefs.input.bindings.is_none());
    let tree = c.s.view.tree();
    assert!(tree.painted(tree.find_in(alternate, "EmptyBinding")).is_some());

    // Cancel with the mouse on a keyboard row. A click anywhere else on the row would bind the button.
    let bar = tree.find_in(c.panel, "mainMenuSectionBar");
    c.s.with_cx(&mut c.e.run(), |cx| {
        cx.visit::<SectionBar, _>(bar, |b, cx| b.button_clicked(cx, "controls_keyboard", true))
    });
    c.frames(15, &[], None);
    c.listen(jump, 3);
    setup_picture(&mut c, "binding-keyboard.png");
    click(&mut c, jump, "CancelBinding");
    assert!(c.s.view.manager.handle_input);
    assert!(c.e.prefs.input.bindings.is_none());
}

#[test]
fn a_controller_change_refreshes_both_bindings_without_changing_the_action() {
    use mvs_ui::controllers::{Style, set_styles};
    let mut defaults = input_defaults();
    for (action, i) in
        [("Special", 3), ("Evade", 1), ("Neutral Attack", 5), ("Neutral Special", 4), ("Neutral Evade", 6)]
    {
        defaults.rows["Default-P0"].insert(action.into(), vec![mvs_ui::bindings::PAD_BUTTONS[i].into()]);
    }
    let Some(mut c) = Controls::modal(Bindings::new(&defaults)) else { return };
    let attack = c.row("Attack");
    for style in Style::RESOLVED {
        set_styles([style; 4], 0, [None; 8]);
        for (i, key) in mvs_ui::bindings::PAD_BUTTONS.into_iter().enumerate() {
            let text_cap = matches!(
                (style, i),
                (Style::Nintendo | Style::NintendoLetters, 4..=9) | (Style::Ps4Back | Style::Ps5Back, 8)
            );
            assert_eq!(c.s.view.input_icon(key).is_none(), text_cap, "{style:?}: {key}");
            assert!(mvs_ui::prompts::label(style, key).is_some());
        }
    }
    for (style, shot) in [(Style::Ps4, "ps4.png"), (Style::Nintendo, "switch.png")] {
        set_styles([style; 4], 0, [None; 8]);
        c.frames(20, &[MenuInput::MouseMove { x: 1148., y: 815. }], None);
        setup_picture(&mut c, shot);
    }
    c.listen(attack, 1);
    c.frames(3, &[], Some(MenuPad { buttons: 1 << 7, ..MenuPad::default() }));
    c.frames(10, &[], Some(MenuPad::default()));
    let icon = |c: &Controls, label| c.shown(attack, label, "buttonIcon").and_then(|w| w.tex.clone());
    let saved = c.e.prefs.input.bindings.clone();
    let restored = Bindings::load(&defaults, saved.as_ref());
    let pad = break_apart_mappings(restored.action_mapping("Attack", 0));
    assert_eq!(pad.g1.as_deref(), Some("Gamepad_FaceButton_Left"));
    assert_eq!(pad.g2.as_deref(), Some("Gamepad_RightTrigger"));
    for (style, name) in
        [(Style::Ps4, "PS-Icon-SQUARE"), (Style::Nintendo, "XB-Icon-Y"), (Style::Ps5, "PS-Icon-SQUARE")]
    {
        set_styles([style; 4], 0, [None; 8]);
        c.frames(2, &[], None);
        let primary = icon(&c, "UI_InputLabel_GP1").expect("visible first glyph");
        assert!(primary.ends_with(name), "{style:?}: {primary}");
        let other = "UI_InputLabel_GP2";
        if style == Style::Nintendo {
            assert!(icon(&c, other).is_none());
            let trigger = c.shown(attack, other, "keyLabel").expect("trigger text");
            assert_eq!(trigger.text, "ZR");
            assert!(trigger.color[1] < 0.1, "dark ink on the teal keycap");
            assert!(c.shown(attack, other, "keyboardContainer").is_some());
            c.frames(4, &[MenuInput::MouseMove { x: 1150., y: 815. }], None);
            setup_picture(&mut c, "switch-remapped.png");
        } else {
            assert!(icon(&c, other).unwrap().ends_with("PS-Icon-R2"));
            assert!(c.shown(attack, other, "keyboardContainer").is_none());
        }
        assert_eq!(c.e.prefs.input.bindings, saved);
    }
    set_styles([Style::Xbox; 4], 0, [None; 8]);
}

#[test]
fn a_rebound_key_slot_shows_its_new_key_and_takes_it_from_the_action_that_had_it() {
    let Some(mut c) = Controls::new() else { return };
    // CONTROLS > Keyboard
    let bar = c.s.view.tree().find_in(c.panel, "mainMenuSectionBar");
    c.s.with_cx(&mut c.e.run(), |cx| {
        cx.visit::<SectionBar, _>(bar, |b, cx| b.button_clicked(cx, "controls_keyboard", true))
    });
    c.frames(10, &[], None);
    let (attack, jump) = (c.row("Attack"), c.row("Jump"));
    let key = |c: &Controls, row| c.shown(row, "UI_InputLabel_KB1", "keyLabel").map(|w| w.text.clone());
    let name = |c: &Controls, k: &str| c.s.view.text.key_names().name(k);
    assert_eq!(key(&c, attack), Some(name(&c, "J")));
    assert_eq!(key(&c, jump), Some(name(&c, "SpaceBar")));
    // Attack's first key slot listens, then Jump's key
    c.listen(attack, 2);
    c.frames(3, &[MenuInput::Key { key: "SpaceBar", down: true, repeat: false, player: 0, keyboard: 0 }], None);
    c.frames(10, &[MenuInput::Key { key: "SpaceBar", down: false, repeat: false, player: 0, keyboard: 0 }], None);
    assert_eq!(c.e.bindings.action_mapping("Attack", 0).collect::<Vec<_>>(), ["SpaceBar", "Gamepad_FaceButton_Left"]);
    assert_eq!(c.e.bindings.action_mapping("Jump", 0).collect::<Vec<_>>(), ["Gamepad_FaceButton_Bottom"]);
    assert_eq!(c.e.prefs.input.bindings.as_ref().expect("the settings' copy")["Attack-P0"].len(), 2);
    // Attack's slot shows the key, Jump's slot is empty
    assert_eq!(key(&c, attack), Some(name(&c, "SpaceBar")));
    assert_eq!(key(&c, jump), None);

    // Alternate sorts before Primary. It must stay in the second column through a
    // replacement of the first column and after the settings are loaded again.
    for (slot, pressed, primary) in [(3, "B", "SpaceBar"), (2, "Z", "Z")] {
        c.listen(attack, slot);
        for down in [true, false] {
            c.frames(3, &[MenuInput::Key { key: pressed, down, repeat: false, player: 0, keyboard: 0 }], None);
        }
        assert_eq!(key(&c, attack), Some(name(&c, primary)));
        assert_eq!(c.shown(attack, "UI_InputLabel_KB2", "keyLabel").unwrap().text, name(&c, "B"));
        let restored = Bindings::load(&input_defaults(), c.e.prefs.input.bindings.as_ref());
        let keys = break_apart_mappings(restored.action_mapping("Attack", 0));
        assert_eq!(keys.k1.as_deref(), Some(primary));
        assert_eq!(keys.k2.as_deref(), Some("B"));
        assert_eq!(restored.actions_of(primary, 0), ["Attack"]);
        assert_eq!(restored.actions_of("B", 0), ["Attack"]);
    }
}

/// The centre of the `nth` shown widget whose path holds `has` and ends in `end`, as the last frame drew it.
fn centre_of(s: &MenuScreen, has: &str, end: &str, nth: usize) -> Option<[f64; 2]> {
    let tape = s.tape_frame();
    let w = tape
        .roots
        .iter()
        .flat_map(|r| r.widgets.iter())
        .filter(|w| w.vis != 1 && w.vis != 2 && w.path.contains(has) && w.path.ends_with(end))
        .nth(nth)?;
    let [a, b, c, d, e, f] = w.matrix;
    let [x, y] = [w.size[0] / 2.0, w.size[1] / 2.0];
    Some([a * x + c * y + e, b * x + d * y + f])
}

/// A mouse click on the Interface page's own colour row opens its grid, and a click on another swatch of the grid
/// picks that colour: the settings keep the swatch's row.
#[test]
fn a_colour_swatch_takes_a_click() {
    let Some(mut e) = env() else { return };
    let mut s = e.screen();
    s.view.set_parts(
        Box::new(mvs_ui::menu::scroll::ScrollBars::new(e.bundle.clone())),
        Box::new(mvs_ui::menu::rich_text::RichTexts::new(e.bundle.clone())),
    );
    let panel = s.with_cx(&mut e.run(), |cx| {
        let w = MenuView::create(cx, "UI_PreferencesPanelRework");
        MenuView::add_to_viewport(cx, w, 0);
        w
    });
    let mut t = 0.0;
    let mut frames = |e: &mut Env, s: &mut MenuScreen, n: usize| {
        for _ in 0..n {
            t += 1.0 / 60.0;
            s.frame(&mut e.run(), &[], t, &mut ElementList::default());
        }
    };
    frames(&mut e, &mut s, 10);
    s.with_cx(&mut e.run(), |cx| {
        let bar = cx.view.tree().find_in(panel, "mainMenuSectionBar");
        cx.visit::<SectionBar, _>(bar, |b, cx| b.button_clicked(cx, "interface", true));
    });
    frames(&mut e, &mut s, 30);
    let click = |e: &mut Env, s: &mut MenuScreen, at: [f64; 2], t: &mut f64| {
        let [x, y] = at;
        for input in [
            vec![MenuInput::MouseMove { x: x - 3.0, y }],
            vec![MenuInput::MouseMove { x, y }],
            vec![MenuInput::MouseButton { button: 0, down: true }],
            vec![MenuInput::MouseButton { button: 0, down: false }],
        ] {
            for k in 0..2 {
                *t += 1.0 / 60.0;
                s.frame(&mut e.run(), if k == 0 { &input } else { &[] }, *t, &mut ElementList::default());
            }
        }
        for _ in 0..20 {
            *t += 1.0 / 60.0;
            s.frame(&mut e.run(), &[], *t, &mut ElementList::default());
        }
    };
    let mut t = 2.0;
    // the colour rows are below the page's fold: the wheel over the page brings them up
    for _ in 0..6 {
        t += 1.0 / 60.0;
        let input = [MenuInput::MouseMove { x: 833.0, y: 667.0 }, MenuInput::Wheel { notches: -1.0 }];
        s.frame(&mut e.run(), &input, t, &mut ElementList::default());
        for _ in 0..10 {
            t += 1.0 / 60.0;
            s.frame(&mut e.run(), &[], t, &mut ElementList::default());
        }
    }
    let before = mvs_ui::menu::prefs::color_binding(&e.prefs.ui, 2).to_string();
    let row = centre_of(&s, "UI_MeColorPicker", "mainInteractor/hitbox", 0).expect("the row shown");
    click(&mut e, &mut s, row, &mut t);
    // (the grid opens below the row; its fourth swatch is another colour than the default)
    let swatch = centre_of(&s, "UI_MeColorPicker", "UI_Interactor/hitbox", 3).expect("the grid's swatches shown");
    click(&mut e, &mut s, swatch, &mut t);
    let after = mvs_ui::menu::prefs::color_binding(&e.prefs.ui, 2).to_string();
    assert_ne!(before, after, "the swatch's click picks its colour");
}

/// The Interface page scrolled to its colour rows, with the dropdown of the colour row `picker` open: by a click at
/// the row's left, or by Enter with `keys`. `saved`: the player's own colour's setting.
struct ColourPage {
    e: Env,
    s: MenuScreen,
    t: f64,
    picker: &'static str,
}

impl ColourPage {
    fn open(picker: &'static str, keys: bool, saved: &str) -> Option<ColourPage> {
        let mut e = env()?;
        e.prefs.ui.color_me = saved.to_string();
        let mut s = e.screen();
        s.view.set_parts(
            Box::new(mvs_ui::menu::scroll::ScrollBars::new(e.bundle.clone())),
            Box::new(mvs_ui::menu::rich_text::RichTexts::new(e.bundle.clone())),
        );
        s.with_cx(&mut e.run(), MenuView::enable_cursor);
        let panel = s.with_cx(&mut e.run(), |cx| {
            let w = MenuView::create(cx, "UI_PreferencesPanelRework");
            MenuView::add_to_viewport(cx, w, 0);
            w
        });
        let mut p = ColourPage { e, s, t: 0.0, picker };
        p.frames(10);
        p.s.with_cx(&mut p.e.run(), |cx| {
            let bar = cx.view.tree().find_in(panel, "mainMenuSectionBar");
            cx.visit::<SectionBar, _>(bar, |b, cx| b.button_clicked(cx, "interface", true));
        });
        p.frames(30);
        while p.at("mainInteractor/hitbox", 0)[1] > 830.0 {
            p.input(&[MenuInput::MouseMove { x: 833.0, y: 667.0 }, MenuInput::Wheel { notches: -1.0 }]);
            // (until the scroll stands)
            p.frames(60);
        }
        let row = p.at("mainInteractor/hitbox", 0);
        p.mouse([row[0] - 280.0, row[1]]);
        if keys {
            p.key("Enter", 1);
        } else {
            p.press();
            p.release();
        }
        p.frames(40);
        Some(p)
    }

    fn input(&mut self, input: &[MenuInput]) {
        self.t += 1.0 / 60.0;
        self.s.frame(&mut self.e.run(), input, self.t, &mut ElementList::default());
    }

    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.input(&[]);
        }
    }

    fn at(&self, end: &str, nth: usize) -> [f64; 2] {
        centre_of(&self.s, self.picker, end, nth).unwrap_or_else(|| panic!("{end} is not shown"))
    }

    fn mouse(&mut self, [x, y]: [f64; 2]) {
        self.input(&[MenuInput::MouseMove { x: x - 3.0, y }]);
        self.input(&[MenuInput::MouseMove { x, y }]);
        self.frames(3);
    }

    fn press(&mut self) {
        self.input(&[MenuInput::MouseButton { button: 0, down: true }]);
        self.frames(1);
    }

    fn release(&mut self) {
        self.input(&[MenuInput::MouseButton { button: 0, down: false }]);
        self.frames(1);
    }

    /// A key held for `n` frames.
    fn key(&mut self, key: &'static str, n: usize) {
        self.input(&[MenuInput::Key { key, down: true, repeat: false, player: 0, keyboard: 0 }]);
        self.frames(n);
        self.input(&[MenuInput::Key { key, down: false, repeat: false, player: 0, keyboard: 0 }]);
        self.frames(12);
    }

    /// The pad with its left stick at `axis` (y up) and `buttons` down, for `n` frames.
    fn pad(&mut self, axis: [f64; 2], buttons: &[usize], n: usize) {
        let state = MenuPad { axes: [axis[0], -axis[1], 0.0, 0.0], buttons: buttons.iter().fold(0, |b, i| b | 1 << i) };
        for _ in 0..n {
            self.input(&[MenuInput::Pad { pad: 0, player: 0, state }]);
        }
    }

    fn colour(&self) -> String {
        mvs_ui::menu::prefs::color_binding(&self.e.prefs.ui, 2).to_string()
    }

    fn rgb(&self) -> [i64; 3] {
        let c = self.colour();
        assert!(c.starts_with('#'), "a colour of the player's own: {c}");
        let n = i64::from_str_radix(&c[1..], 16).unwrap();
        [n >> 16, n >> 8 & 0xFF, n & 0xFF]
    }

    fn open_still(&self) -> bool {
        centre_of(&self.s, self.picker, "ColorWheel", 0).is_some()
    }
}

/// The mouse drags the wheel's marker, also from outside the wheel, and the bar's; the release keeps the colour and
/// Escape brings the one before back. The dropdown stays open for all of it.
#[test]
fn the_colour_wheel_follows_the_mouse() {
    let Some(mut p) = ColourPage::open("UI_MeColorPicker", false, "Yellow1") else { return };
    let [x, y] = p.at("ColorWheel", 0);
    p.mouse([x + 20.0, y]);
    p.press();
    let [r, g, b] = p.rgb();
    assert!(r > g && g == b, "red is at the right: {}", p.colour());
    // out of the wheel and over another row, still dragged: the full red
    p.input(&[MenuInput::MouseMove { x: x + 400.0, y }]);
    p.frames(3);
    let [r, g, b] = p.rgb();
    assert!(r > 200 && g == 0 && b == 0, "{}", p.colour());
    p.input(&[MenuInput::MouseMove { x: x - 120.0, y }]);
    p.release();
    let cyan = p.colour();
    let [r, g, b] = p.rgb();
    assert!(r == 0 && g > 200 && g == b, "{cyan}");
    // let go: the marker stays
    p.mouse([x, y - 30.0]);
    assert_eq!(p.colour(), cyan);
    assert!(p.open_still());
    // the bar's low end is dark, not black
    let [x, y] = p.at("BrightnessBar", 0);
    p.mouse([x, y]);
    p.press();
    p.input(&[MenuInput::MouseMove { x: x - 200.0, y }]);
    p.release();
    let dark = p.colour();
    assert_eq!(dark, "#003333");
    // Escape while dragging
    p.mouse([x, y]);
    p.press();
    assert_ne!(p.colour(), dark);
    p.key("Escape", 1);
    assert_eq!(p.colour(), dark);
    p.input(&[MenuInput::MouseMove { x: x + 50.0, y }]);
    p.frames(2);
    assert_eq!(p.colour(), dark, "the drag ended with the cancel");
    p.release();
    assert!(p.open_still());
}

/// The keyboard: the arrows move between the swatches, the wheel and the bar; Enter takes hold of the wheel's marker,
/// the arrows move it, Enter keeps the colour and Escape brings the one before back; the bar takes left and right.
#[test]
fn the_colour_wheel_takes_the_arrow_keys() {
    let Some(mut p) = ColourPage::open("UI_MeColorPicker", true, "Yellow1") else { return };
    let was = p.colour();
    // (the default is the first swatch: left of it is the wheel)
    p.key("Left", 1);
    p.key("Enter", 1);
    assert_eq!(p.colour(), was, "taking hold changes nothing");
    p.key("Down", 40);
    let moved = p.colour();
    assert_ne!(moved, was);
    p.key("Escape", 1);
    assert_eq!(p.colour(), was, "Escape brings the preset back");
    assert!(p.open_still());
    p.key("Enter", 1);
    p.key("Down", 40);
    p.key("Enter", 1);
    let kept = p.colour();
    assert_ne!(kept, was);
    // let go: down goes to the bar, left darkens
    p.key("Down", 1);
    assert_eq!(p.colour(), kept);
    let before = p.rgb().into_iter().max().unwrap();
    p.key("Left", 40);
    assert!(p.rgb().into_iter().max().unwrap() < before - 30, "{kept} -> {}", p.colour());
    p.key("Up", 1);
    p.key("Up", 1);
    assert!(p.open_still());
}

/// The pad: the stick brings the cursor to the wheel, A takes hold of the marker and the stick moves it (the cursor
/// stays), A keeps the colour, B brings the one before back.
#[test]
fn the_colour_wheel_takes_the_pad() {
    const A: usize = 0;
    const B: usize = 1;
    let Some(mut p) = ColourPage::open("UI_MeColorPicker", false, "Yellow1") else { return };
    let was = p.colour();
    p.pad([0.0; 2], &[], 3);
    p.pad([-0.6, 0.0], &[], 3);
    let wheel = p.at("ColorWheel", 0);
    p.mouse(wheel);
    p.pad([0.0; 2], &[], 5);
    p.pad([0.0; 2], &[A], 3);
    p.pad([0.0; 2], &[], 12);
    let cursor = p.s.view.mouse;
    p.pad([-1.0, 0.0], &[], 90);
    p.pad([0.0; 2], &[], 12);
    let [r, g, b] = p.rgb();
    assert!(r == 0 && g > 100 && b > 100, "the wheel's left is cyan: {}", p.colour());
    assert_eq!(p.s.view.mouse, cursor, "the cursor stays while the marker moves");
    p.pad([0.0; 2], &[B], 3);
    p.pad([0.0; 2], &[], 12);
    assert_eq!(p.colour(), was);
    assert!(p.open_still());
    p.pad([0.0; 2], &[A], 3);
    p.pad([0.0; 2], &[], 12);
    p.pad([0.0, 1.0], &[], 60);
    p.pad([0.0; 2], &[A], 3);
    p.pad([0.0; 2], &[], 12);
    let kept = p.colour();
    assert_ne!(kept, was);
    p.pad([-1.0, 0.0], &[], 5);
    assert_ne!(p.s.view.mouse, cursor, "the stick moves the cursor again");
    assert_eq!(p.colour(), kept);
}

/// A colour of the player's own that the settings hold is the one the page opens with; a preset replaces it.
#[test]
fn a_saved_colour_of_the_players_own_opens_on_the_wheel() {
    let Some(mut p) = ColourPage::open("UI_MeColorPicker", true, "#2FD84A") else { return };
    assert_eq!(p.colour(), "#2FD84A");
    // (the wheel has the focus: Enter takes hold of the marker, right moves it to a paler or redder colour)
    p.key("Enter", 1);
    p.key("Right", 20);
    assert_ne!(p.colour(), "#2FD84A");
    p.key("Escape", 1);
    assert_eq!(p.colour(), "#2FD84A");
    let swatch = p.at("UI_Interactor/hitbox", 1);
    p.mouse(swatch);
    p.press();
    p.release();
    assert!(!p.colour().starts_with('#'), "{}", p.colour());
}

/// The last colour row at the page's bottom: a click at the row's left opens its dropdown, the page scrolls to show
/// it whole, and it stays open with the pointer beside it.
#[test]
fn the_last_colour_row_opens_whole() {
    let Some(p) = ColourPage::open("UI_Player4ColorPicker", false, "Yellow1") else { return };
    assert!(p.open_still());
    let bar = p.at("BrightnessBar", 0);
    // (the page's box ends at 1046 of 1080)
    assert!(bar[1] < 900.0 * 1046.0 / 1080.0, "{bar:?}");
}

/// The real settings modal, the setup page's hit boxes and the keyboard while the app owns a pad.
#[test]
fn controller_setup_selects_devices_and_keeps_capture_in_the_panel() {
    use mvs_ui::controllers::{self, Command, Device as Pad, Model, Panel, Style, Wizard};
    let Some(mut c) = Controls::modal(Bindings::default()) else { return };
    let bar = c.s.view.tree().find_in(c.panel, "mainMenuSectionBar");
    c.s.with_cx(&mut c.e.run(), |cx| {
        cx.visit::<SectionBar, _>(bar, |b, cx| {
            assert!(b.button_by_id("controller_setup").is_some());
            b.button_clicked(cx, "controller_setup", true);
        });
    });
    c.frames(20, &[], None);
    assert_eq!(controllers::commands(), [Command::Show(true)]);
    let first = Pad {
        id: 4,
        name: "Switch Pro Controller".into(),
        model: Model::SwitchPro,
        detected: Style::NintendoLetters,
        mapped: true,
        enabled: true,
        slot: Some(0),
        buttons: 1 | 1 << 7,
        axes: [-0.7, 0.3, 0., 0., 0., 0.8],
        ..Default::default()
    };
    let second = Pad {
        id: 9,
        name: "Wireless Controller".into(),
        model: Model::Ps4,
        detected: Style::Ps4,
        slot: Some(1),
        ..first.clone()
    };
    let mut state = Panel { devices: vec![first, second], ..Default::default() };
    controllers::publish(state.clone());
    c.frames(20, &[], None);
    c.frames(4, &[MenuInput::MouseMove { x: 1150., y: 815. }], None);
    setup_models(&mut c, &state);
    let click = |c: &mut Controls, name: &str| {
        let [x, y] = centre_of(&c.s, name, "UI_Interactor/hitbox", 0).unwrap_or_else(|| panic!("no hitbox for {name}"));
        assert!((0.0..1600.).contains(&x) && (0.0..900.).contains(&y), "{name} at {x},{y}");
        c.frames(2, &[MenuInput::MouseMove { x: x - 3., y }], None);
        c.frames(3, &[MenuInput::MouseMove { x, y }], None);
        c.frames(2, &[MenuInput::MouseButton { button: 0, down: true }], None);
        c.frames(16, &[MenuInput::MouseButton { button: 0, down: false }], None);
    };
    let key = |c: &mut Controls, key| {
        for down in [true, false] {
            c.frames(3, &[MenuInput::Key { key, down, repeat: false, player: 0, keyboard: 0 }], None);
        }
    };
    click(&mut c, "PadNext");
    state.devices.reverse();
    controllers::publish(state.clone());
    c.frames(3, &[], None);
    // A short value makes left alignment obvious. Hover the forward target while disabled.
    state.devices[0].enabled = false;
    controllers::publish(state.clone());
    let [x, y] = centre_of(&c.s, "PadEnable", "UI_Interactor/hitbox", 0).unwrap();
    c.frames(12, &[MenuInput::MouseMove { x, y }], None);
    setup_picture(&mut c, "hover.png");
    for row in ["PadIcons", "PadSlot", "PadEnable", "PadFaces"] {
        let tree = c.s.view.tree();
        let rows = tree.widget(tree.find_in(c.panel, "PadRows"));
        let centre = |w| {
            let p = tree.painted(w).unwrap();
            p.transform[4] + p.transform[0] * p.size[0] * 0.5
        };
        let name = format!("{row}Arrow");
        let mut arrows = rows.children.iter().copied().filter(|&w| tree.widget(w).name == name).map(centre);
        let (left, right) = (arrows.next().unwrap(), arrows.next().unwrap());
        let value = centre(tree.find_in(tree.find_in(c.panel, row), "label"));
        assert!((value - (left + right) * 0.5).abs() < 1., "{row} value at {value}, arrows at {left} and {right}");
    }
    state.devices[0].enabled = true;
    controllers::publish(state.clone());
    c.frames(4, &[], None);
    for (name, command) in [("PadReset", Command::Reset(9)), ("PadEnable", Command::Enabled(9, false))] {
        click(&mut c, name);
        assert!(controllers::commands().is_empty(), "first click asks for confirmation");
        click(&mut c, name);
        assert_eq!(controllers::commands(), [command]);
    }
    let [x, y] = centre_of(&c.s, "PadIcons", "UI_Interactor/hitbox", 0).unwrap();
    c.frames(4, &[MenuInput::MouseMove { x, y }], Some(MenuPad::default()));
    c.frames(3, &[], Some(MenuPad { buttons: 1, ..Default::default() }));
    c.frames(16, &[], Some(MenuPad::default()));
    assert_eq!(controllers::commands(), [Command::Style(9, Style::Xbox)]);
    click(&mut c, "PadReverseIcons");
    click(&mut c, "PadReverseSlot");
    assert_eq!(controllers::commands(), [Command::Style(9, Style::Nintendo), Command::Assign(9, 0)]);
    click(&mut c, "PadIcons");
    click(&mut c, "PadSlot");
    click(&mut c, "PadFaces");
    // Place the cursor over Vibration and activate it with the pad's physical bottom button.
    let [x, y] = centre_of(&c.s, "PadRumble", "UI_Interactor/hitbox", 0).unwrap();
    c.frames(4, &[MenuInput::MouseMove { x, y }], Some(MenuPad::default()));
    c.frames(3, &[], Some(MenuPad { buttons: 1, ..Default::default() }));
    c.frames(16, &[], Some(MenuPad::default()));
    click(&mut c, "PadTest");
    assert_eq!(
        controllers::commands(),
        [
            Command::Style(9, Style::Xbox),
            Command::Assign(9, 2),
            Command::ByPosition(true),
            Command::Rumble(9),
            Command::Test(true)
        ]
    );
    state.testing = true;
    controllers::publish(state.clone());
    c.frames(3, &[], None);
    c.frames(3, &[], Some(MenuPad { buttons: 3, ..Default::default() }));
    assert!(controllers::commands().is_empty(), "test buttons cannot submit or leave settings");
    key(&mut c, "Escape");
    assert_eq!(controllers::commands(), [Command::Test(false)]);
    state.devices[0].buttons = 0x300;
    controllers::publish(state.clone());
    c.frames(30, &[], None);
    assert!(controllers::commands().is_empty(), "the exit chord needs a full second");
    c.frames(34, &[], None);
    assert_eq!(controllers::commands(), [Command::Test(false)]);
    state.devices[0].buttons = 0;
    state.testing = false;
    controllers::publish(state.clone());
    c.frames(20, &[], None);
    click(&mut c, "PadMap");
    assert_eq!(controllers::commands(), [Command::Map(9)]);
    state.wizard = Some(Wizard {
        id: 9,
        step: 4,
        total: 20,
        prompt: mvs_ui::menu::custom_text::PAD_STEPS[4].into(),
        armed: true,
        ready: false,
    });
    controllers::publish(state.clone());
    c.frames(20, &[], None);
    setup_picture(&mut c, "mapping.png");
    key(&mut c, "SpaceBar");
    assert_eq!(controllers::commands(), [Command::Skip]);
    click(&mut c, "PadAdvance");
    assert_eq!(controllers::commands(), [Command::Skip]);
    state.wizard.as_mut().unwrap().ready = true;
    controllers::publish(state);
    c.frames(4, &[], None);
    key(&mut c, "Enter");
    assert_eq!(controllers::commands(), [Command::Accept]);
    assert!(c.s.view.manager.get_modal("settings").is_some());
    controllers::publish(Panel::default());
    c.frames(4, &[], None);
    c.s.with_cx(&mut c.e.run(), |cx| {
        cx.visit::<SectionBar, _>(bar, |b, cx| b.button_clicked(cx, "audio", true));
    });
    assert_eq!(controllers::commands(), [Command::Show(false)]);
}

/// Exercise the diagram even when the optional GPU captures are off. Keep the same slot and
/// instance ID so a stale cache keyed only by device cannot mask a change in hardware layout.
fn setup_models(c: &mut Controls, initial: &mvs_ui::controllers::Panel) {
    use mvs_ui::controllers::{self, Model, Style};

    let mesh = |c: &Controls| {
        let tree = c.s.view.tree();
        let image = tree.widget(tree.find_in(c.panel, "PadArt"));
        assert_eq!(image.kind, "Image");
        let quads = image.mesh.clone().expect("controller diagram");
        assert!(!quads.is_empty());
        assert!(quads.iter().flatten().all(|v| v.pos.iter().all(|x| x.is_finite())));
        quads
    };
    let mut previous = None;
    for (model, style, name, filename) in [
        (Model::SwitchPro, Style::NintendoLetters, "Switch Pro Controller", "setup.png"),
        (Model::Ps4, Style::Ps4, "DualShock 4", "ps4-device.png"),
        (Model::Ps5, Style::Ps5, "DualSense Wireless Controller", "ps5-device.png"),
        (Model::Xbox, Style::Xbox, "Xbox Wireless Controller", "xbox.png"),
        (Model::Xbox360, Style::Xbox, "Xbox 360 Controller", "xbox360.png"),
        (Model::Generic, Style::Xbox, "USB Dual Analog Gamepad with Wireless Receiver", "generic.png"),
        (Model::JoyLeft, Style::Nintendo, "Joy-Con (L)", "joy-left.png"),
        (Model::JoyRight, Style::NintendoLetters, "Joy-Con (R)", "joy-right.png"),
        (Model::JoyPair, Style::NintendoLetters, "Joy-Con Pair", "joy-pair.png"),
    ] {
        let mut panel = initial.clone();
        let pad = &mut panel.devices[0];
        pad.model = model;
        pad.detected = style;
        pad.name = name.into();
        pad.buttons = 0;
        pad.axes = [0.; 6];
        panel.testing = model == Model::Ps4;
        controllers::publish(panel.clone());
        c.frames(4, &[], None);
        let idle = mesh(c);
        if matches!(model, Model::Ps4 | Model::Ps5) {
            // The font need not contain the four PlayStation symbols. Their outlines are in PadArt.
            let tree = c.s.view.tree();
            let diagram = tree.widget(tree.find_in(c.panel, "PadDiagram"));
            let faces = diagram
                .children
                .iter()
                .map(|&id| tree.widget(id))
                .filter(|fit| fit.children.iter().any(|&id| tree.widget(id).name == "PadLegend"))
                .take(4)
                .collect::<Vec<_>>();
            assert_eq!(faces.len(), 4);
            assert!(faces.iter().all(|face| face.vis == Vis::Collapsed));
        }
        assert!(previous.as_ref() != Some(&idle), "{model:?} kept the previous diagram");
        panel.devices[0].buttons = match model {
            Model::Ps4 => 1 << 8,
            Model::JoyLeft | Model::JoyRight => 1 | (1 << 4),
            _ => 1 | (1 << 7),
        };
        panel.devices[0].axes = match model {
            Model::Ps4 => [0.; 6],
            Model::JoyLeft => [-0.7, 0.3, 0., 0., 0., 0.],
            Model::JoyRight => [0.7, -0.3, 0., 0., 0., 0.],
            _ => initial.devices[0].axes,
        };
        if model == Model::Ps4 {
            let mut active = panel.clone();
            active.testing = false;
            active.devices[0].buttons = (1 << 2) | (1 << 10) | (1 << 14);
            active.devices[0].axes = [0., 0., 0.6, -0.5, 0., 0.];
            controllers::publish(active.clone());
            let [x, y] = centre_of(&c.s, "PadRumble", "UI_Interactor/hitbox", 0).unwrap();
            c.frames(6, &[MenuInput::MouseMove { x, y }], None);
            let held = mesh(c);
            setup_picture(c, "dualshock.png");
            active.devices[0].vibrating = true;
            controllers::publish(active.clone());
            c.frames(3, &[], None);
            let shaking = mesh(c);
            c.frames(1, &[], None);
            assert!(mesh(c) != shaking, "vibration should move the pad even with steady inputs");
            active.devices[0].vibrating = false;
            controllers::publish(active);
            c.frames(3, &[], None);
            assert!(mesh(c) == held, "stopping vibration should restore the original position");
            c.frames(4, &[MenuInput::MouseMove { x: 1150., y: 815. }], None);
        }
        controllers::publish(panel);
        c.frames(4, &[], None);
        assert!(mesh(c) != idle, "{model:?} did not reflect the live input");
        previous = Some(idle);
        setup_picture(c, filename);
    }
    controllers::publish(initial.clone());
    c.frames(4, &[], None);
    assert!(controllers::commands().is_empty());
}

fn setup_picture(c: &mut Controls, name: &str) {
    use mvs_d3d::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM;
    use mvs_render::gpu::{Gpu, Subresource, TexDesc, TexKind, TexViews};
    let Some(dir) = std::env::var_os("MVS_CONTROLLER_SHOTS") else {
        return;
    };
    let mut frame = ElementList::default();
    c.t += 1. / 60.;
    c.s.frame(&mut c.e.run(), &[], c.t, &mut frame);
    let gpu = Gpu::new(None, false).unwrap();
    let store = mvs_store::Store::open(mvs_store::dev_store_dir()).unwrap();
    let assets = mvs_render::Assets::open(store, &gpu).unwrap();
    let [w, h] = [1600, 900];
    let black = [0u8, 0, 0, 0xff].repeat((w * h) as usize);
    let target = gpu
        .texture(
            &TexDesc {
                kind: TexKind::D2,
                size: [w, h, 1],
                mips: 1,
                format: DXGI_FORMAT_R8G8B8A8_UNORM,
                views: TexViews { srv: true, rtv: true, ..Default::default() },
            },
            &[Subresource { data: &black, row_pitch: w * 4, slice_pitch: 0 }],
        )
        .unwrap();
    let mut ui = mvs_ui::element::Ui::new(&gpu, &assets).unwrap();
    ui.time = Some(c.t);
    ui.draw(&gpu, &assets, &mut c.e.fonts, &frame, &target).unwrap();
    let px = gpu.read_texture(&target).unwrap();
    mvs_render::image::write_png(&std::path::Path::new(&dir).join(name), w, h, &px).unwrap();
}
