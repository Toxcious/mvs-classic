//! UI_Spectator_Hotkeys: a spectator's one input label over the match (UI specs 55_spectator 4.5): UISubmit3 with
//! the "Exit" text, at the edge the HUD does not use. One press turns it white and, a second later, leaves for the
//! main menu (BPI_TransitionToMainMenu); a press after the first does nothing (the DoOnce). UI_Game adds it for a
//! spectator, no pause menu, and removes it at the match's end (@14359-14654: `UISpectatorHotkey.DestroySelf`).

mod paint;
mod placement;

pub use paint::{WatchFrame, draw};
pub use placement::hit;

use crate::menu::controller::{Controller, Cx, Handler, MenuRun};
use crate::menu::manager::{Manager, TransitionParams};
use crate::menu::screen::MenuScreen;
use crate::menu::view::MenuView;
use crate::menu::widgets::controls::input_label::{InputLabel, InputLabelParams};
use crate::menu::widgets::controls::wd;
use crate::slate::{Margin, Vis, WidgetId};

pub const CLASS: &str = "UI_Spectator_Hotkeys";

/// The label's Game.locres key (UpdateOverlayUI's Label, "Exit").
const LABEL_KEY: &str = "EE719CD244A601192BD55CB61C30F591";
/// OnOnSubmit3's Add Timer(TimerGUID, 1.0).
const LEAVE_DELAY: f64 = 1.0;
/// The box (HorizontalBox_0) padding of 20 inside the widget's 50 inset (`add_spectator_hotkeys`).
const INSET: f64 = 20.0;

const H_SUBMIT3: u32 = 1;
const H_LEAVE: u32 = 2;

#[derive(Debug, Default)]
pub struct SpectatorHotkeys {
    label: Option<WidgetId>,
    /// The hud-positionBottom the layout last followed.
    bottom: Option<bool>,
    /// OnOnSubmit3's DoOnce.
    pressed: bool,
    /// The widget was destroyed (the match ended): a pending leave timer does nothing.
    gone: bool,
}

impl SpectatorHotkeys {
    pub fn make(_cx: &mut Cx<'_>) -> Box<dyn Controller> {
        Box::<SpectatorHotkeys>::default()
    }

    /// UpdateOverlayUI: one input label, Action UISubmit3, Modifier None, PlayerIndex 0, automatic input type, the
    /// tint (0.68, 0.8, 0.85, 1), label size 16 and key size 16, icon 32 x 32.
    // Unverified: the key font's letter spacing of -100 is not applied (the label's key font has no spacing).
    fn build(&mut self, cx: &mut Cx<'_>) {
        let text = cx.view.game_text(LABEL_KEY).to_string();
        let label = MenuView::create(cx, "UI_InputLabel");
        let params = InputLabelParams {
            action: "UISubmit3".to_string(),
            modifier: "None".to_string(),
            label: text,
            player_index: 0,
            automatic_input_type: true,
            fixed_input_type: 0,
            tint: [0.68, 0.8, 0.85, 1.0],
            text_size: 16.0,
            key_size: 16.0,
            icon_size: [32.0, 32.0],
            custom_icon: None,
        };
        cx.visit::<InputLabel, _>(label, |l, cx| l.update_params(cx, params));
        let me = cx.w;
        MenuView::add_child(cx, me, label, None);
        self.label = Some(label);
    }

    /// OnUIPrefsChanged @765: the label at the edge the HUD does not use (hud-positionBottom: the top). Read each
    /// frame and applied when it changed.
    // Deviation: the build binds PM.OnUIPrefsChanged; the port reads the preference each frame.
    fn layout_for_prefs(&mut self, cx: &mut Cx<'_>) {
        let bottom = cx.prefs.ui.hud_position_bottom;
        if self.bottom == Some(bottom) {
            return;
        }
        self.bottom = Some(bottom);
        let Some(label) = self.label else { return };
        let w = wd(cx, label);
        let edge = if bottom { 0.0 } else { 1.0 };
        w.anchors = [0.5, edge, 0.5, edge];
        w.align = [0.5, edge];
        w.auto_size = true;
        w.offsets = Margin { l: 0.0, t: if bottom { INSET } else { -INSET }, r: 0.0, b: 0.0 };
    }

    /// OnOnSubmit3 @1271: the first press turns the label white and starts the timer.
    fn on_submit3(&mut self, cx: &mut Cx<'_>) {
        if self.pressed {
            return;
        }
        self.pressed = true;
        if let Some(label) = self.label {
            cx.visit::<InputLabel, _>(label, |l, cx| {
                l.params.tint = [1.0; 4];
                l.force_refresh(cx);
            });
        }
        let me = cx.w;
        cx.view.delay(LEAVE_DELAY, Handler { owner: me, id: H_LEAVE });
    }

    /// OnTimerEvent @1276: BPI_TransitionToMainMenu (the pause menu's transition, which leaves the level at its end).
    fn leave(cx: &mut Cx<'_>) {
        Manager::transition(
            cx,
            TransitionParams {
                next_level: "New_MainMenu".to_owned(),
                kind: 0,
                delay: 0.0,
                force: false,
                instant: false,
                level_options: "Lobby".to_owned(),
            },
        );
    }
}

impl Controller for SpectatorHotkeys {
    /// OnInitialized @249: UIManager.OnSubmit3 bound, the label built.
    fn on_initialized(&mut self, cx: &mut Cx<'_>) {
        let me = cx.w;
        cx.view.manager.on_submit3.add(Handler { owner: me, id: H_SUBMIT3 });
        self.build(cx);
        self.layout_for_prefs(cx);
    }

    fn destruct(&mut self, cx: &mut Cx<'_>) {
        let me = cx.w;
        cx.view.manager.on_submit3.remove_owner(me);
    }

    fn tick(&mut self, cx: &mut Cx<'_>, _dt: f64) {
        self.layout_for_prefs(cx);
    }

    fn resume(&mut self, cx: &mut Cx<'_>, id: u32) {
        match id {
            H_SUBMIT3 => self.on_submit3(cx),
            H_LEAVE if !self.gone => Self::leave(cx),
            _ => {}
        }
    }
}

/// The widget `add_spectator_hotkeys` made: its canvas root and the controller's widget.
#[derive(Clone, Copy, Debug)]
pub struct SpectatorLabel {
    pub root: WidgetId,
    pub widget: WidgetId,
}

/// UI_Game: the widget added over the match, filling the viewport with the inset on every side.
pub fn add_spectator_hotkeys(screen: &mut MenuScreen, run: &mut MenuRun<'_>) -> SpectatorLabel {
    screen.with_cx(run, |cx| {
        let w = MenuView::create(cx, CLASS);
        let bundle = cx.view.bundle.clone();
        let root = cx.view.tree_mut().create_plain(&bundle, "CanvasPanel", "RootCanvas");
        cx.view.tree_mut().add(root, w);
        let x = cx.view.tree_mut().widget_mut(w);
        x.anchors = [0.0, 0.0, 1.0, 1.0];
        x.offsets = Margin { l: 50.0, t: 50.0, r: 50.0, b: 50.0 };
        x.align = [0.0, 0.0];
        x.auto_size = false;
        MenuView::add_to_viewport(cx, root, 1);
        SpectatorLabel { root, widget: w }
    })
}

/// The spectator controls use the same exit request, delay and transition as UISubmit3.
/// Only the catch-up screen uses the standalone label. During play Exit hides with the dock.
pub fn update_spectator_label(cx: &mut Cx<'_>, label: SpectatorLabel, catching_up: bool, exit: bool) -> bool {
    cx.visit::<SpectatorHotkeys, _>(label.widget, |h, cx| {
        if h.gone {
            return false;
        }
        if exit {
            h.on_submit3(cx);
        }
        if let Some(w) = h.label {
            wd(cx, w).vis = if catching_up && !h.pressed { Vis::SelfHitTestInvisible } else { Vis::Hidden };
        }
        h.pressed
    })
    .unwrap_or(false)
}

/// The label gone from the screen: the match ended (@14359-14654, `DestroySelf`). Its key binding and a pending leave
/// timer go with it, so a press just before the end does not skip the results.
pub fn remove_spectator_hotkeys(cx: &mut Cx<'_>, label: SpectatorLabel) {
    cx.view.manager.on_submit3.remove_owner(label.widget);
    cx.visit::<SpectatorHotkeys, _>(label.widget, |h, _| h.gone = true);
    wd(cx, label.root).vis = Vis::Collapsed;
}
