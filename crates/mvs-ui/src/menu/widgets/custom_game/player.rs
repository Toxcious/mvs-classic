//! WBP_CustomGamePlayer.

#[allow(clippy::wildcard_imports)]
use super::*;
use crate::menu::list_look;
use crate::slate::Stretch;

// ---------- WBP_CustomGamePlayer ----------

pub(super) const P_BOT_FOCUS: u32 = 1;
pub(super) const P_BOT_UNFOCUS: u32 = 2;
pub(super) const P_INVITE_FOCUS: u32 = 3;
pub(super) const P_INVITE_UNFOCUS: u32 = 4;
pub(super) const P_INVITE_CLICK: u32 = 5;
pub(super) const P_BOT_CLICK: u32 = 6;
pub(super) const P_ICON_CLICK: u32 = 7;
pub(super) const P_SWITCH_CLICK: u32 = 8;
pub(super) const P_PROMOTE_CLICK: u32 = 9;
pub(super) const P_KICK_CLICK: u32 = 10;
pub(super) const P_DIFFICULTY: u32 = 11;
pub(super) const P_ICON_FOCUS: u32 = 12;
pub(super) const P_ICON_UNFOCUS: u32 = 13;
pub(super) const P_KICK_CONFIRMED: u32 = 14;
pub(super) const P_CHARACTER_SELECTED: u32 = 15;
pub(super) const P_CHARACTER_CANCELED: u32 = 16;
pub(super) const P_SKIN_SELECTED: u32 = 17;
pub(super) const P_SKIN_CANCELED: u32 = 18;
pub(super) const R_SHOW_CHARACTER: u32 = 1;
pub(super) const R_SHOW_SKIN: u32 = 2;

/// AreSelectorsActive?'s Modal IDs.
pub(super) const BOT_SELECTOR_MODALS: [&str; 2] = ["labCharacterSelector", "labSkinSelector"];

/// A player row of a team, or one of its empty slots. A bot's character and skin are the port's fighter name and the
/// skin's SkinData name, '' the default (the build: the CharacterData and SkinData asset paths).
/// Not ported: the social actions menu of a human's portrait button (it does nothing here). Humans pick their
/// fighter on the pre-match screen, as in the build.
#[derive(Debug, Default)]
pub struct CustomGamePlayer {
    pub add_bot_dispatch: Event<(String, String)>,
    pub invite_player_clicked: Event<()>,
    pub switch_team_clicked: Event<(String, WidgetId)>,
    pub promote_player_clicked: Event<String>,
    pub kick_player_clicked: Event<String>,
    /// (account id, character, difficulty, skin).
    pub on_bot_settings_changed: Event<(String, String, i32, String)>,
    pub slot_is_empty: bool,
    pub player: Option<LobbyPlayer>,
    pub leader_id: String,
    pub is_ready: bool,
    pub can_swap_teams: bool,
    pub facts: Facts,
    is_leader: bool,
    can_kick: bool,
    /// The row's id a kick dialog was asked for.
    pending_kick: String,
    /// BotCharacter of the selector flow.
    bot_character: String,
    /// The fighter the skin selector opens on (OnCharacterSelected's Delay(0)).
    pending_skin_of: String,
    /// (the port's own) The ready tag under the player's name, made at its first show.
    ready_tag: Option<WidgetId>,
    /// (the port's own) The narrow card's parts, made at their first use.
    narrow_parts: Option<NarrowParts>,
    narrow: bool,
    /// (the port's own) The online dot is over the own card's frame (`place_dot`).
    dot_over: bool,
}

/// Where a part of the card sits in its box: the slot's padding, fill and alignment.
#[derive(Clone, Copy, Debug)]
struct Placed {
    pad: Margin,
    fill: f64,
    h: HAlign,
    v: VAlign,
}

impl Placed {
    fn of(cx: &Cx<'_>, w: WidgetId) -> Placed {
        let x = cx.view.tree().widget(w);
        Placed { pad: x.pad, fill: x.fill, h: x.h_align, v: x.v_align }
    }

    fn give(self, cx: &mut Cx<'_>, w: WidgetId) {
        let x = wd(cx, w);
        (x.pad, x.fill, x.h_align, x.v_align) = (self.pad, self.fill, self.h, self.v);
    }
}

/// What a narrow card adds, and the parts it moves as the wide card has them.
#[derive(Clone, Copy, Debug)]
struct NarrowParts {
    /// The room beside the portrait, over the name: a bot's difficulty and the card's buttons.
    side: WidgetId,
    /// The box that shrinks the difficulty to that room.
    fit: WidgetId,
    wide: [Placed; 4],
}

/// A narrow card's inset of the name and of what is under it, the room a bot's name leaves its remove button, and the
/// wide card's portrait (the build's; a narrow one's is as high as the card).
const NARROW_INSET: f64 = 14.0;
const REMOVE_ROOM: f64 = 64.0;
/// A narrow card's difficulty is at most this high, and its buttons this much of the build's size.
const DROP_H: f64 = 54.0;
const BUTTONS_SCALE: f64 = 0.8;
const WIDE_PORTRAIT: f64 = 180.0;
/// How far the online dot stands out of the portrait's corner (the build's slot padding, half the dot).
const DOT_OUT: f64 = 21.0;

impl CustomGamePlayer {
    pub fn make(_cx: &mut Cx<'_>) -> Box<dyn Controller> {
        Box::new(CustomGamePlayer::default())
    }

    pub(super) fn account_id(&self) -> &str {
        self.player.as_ref().map_or("", |p| p.account_id.as_str())
    }

    pub(super) fn is_me(&self) -> bool {
        self.account_id() == self.facts.my_id
    }

    pub(super) fn btn_interactor(cx: &Cx<'_>, name: &str) -> WidgetId {
        let b = find(cx, name);
        cx.view.tree().find_in(b, "UI_Interactor")
    }

    /// The button the selectors hand the focus back to.
    pub(super) fn picker(&self, cx: &Cx<'_>) -> WidgetId {
        if self.slot_is_empty || self.player.as_ref().is_some_and(|p| p.is_bot) {
            Self::btn_interactor(cx, "btn_InviteBot")
        } else {
            Self::btn_interactor(cx, "IconButton")
        }
    }

    /// AreSelectorsActive? @0: the latest modal is one of the two selectors.
    pub(super) fn selectors_active(cx: &Cx<'_>) -> bool {
        Manager::is_modal_active(cx.view) && BOT_SELECTOR_MODALS.contains(&Manager::latest_modal_id(cx.view).as_str())
    }

    /// @3126: BotCharacter = the first of Get Characters(false, false), whatever the row's bot is; Delay(0) -> @15.
    /// Unverified: Get Characters' order is read as the selector's own (the roster), whose first tile it then
    /// focuses either way.
    pub(super) fn pick_bot(&mut self, cx: &mut Cx<'_>) {
        self.bot_character = cx.view.roster().first().and_then(|r| r.fighter.clone()).unwrap_or_default();
        cx.view.delay(0.0, Handler { owner: cx.w, id: R_SHOW_CHARACTER });
    }

    /// @112: instructions "bot"; SelectedEvent -> OnCharacterSelected, CanceledEvent -> OnCharacterSelectCanceled
    /// (@7997: btn_InviteBot.SetFocused(true), on a bot's row too).
    pub(super) fn show_character_selector(&mut self, cx: &mut Cx<'_>) {
        let me = cx.w;
        let Some(m) =
            Manager::show_modal(cx, "UI_LAB_CharacterSelector", "labCharacterSelector", "bot", &self.bot_character)
        else {
            return;
        };
        cx.visit::<LabCharacterSelector, _>(m, |s, _| {
            s.selected_event.add(Handler { owner: me, id: P_CHARACTER_SELECTED });
            s.canceled_event.add(Handler { owner: me, id: P_CHARACTER_CANCELED });
        });
    }

    /// OnCharacterSelected @3071: Delay(0) -> @565, the skin selector of the event's character (instructions "lab").
    /// ChoseRandom is not read: the fighter the Random tile rolled goes on to its skins like a picked one.
    /// Deviation: a roll on a fighter the port does not have takes one of the ported ones (as the Lab's Random does).
    pub(super) fn on_character_selected(&mut self, cx: &mut Cx<'_>, c: &RosterEntry, random: bool) {
        let fighter = match c.fighter.clone() {
            Some(f) => f,
            None if random => {
                let n = cx.view.fighters().len();
                let at = ((cx.view.manager.random() * n as f64).floor() as usize).min(n.saturating_sub(1));
                match cx.view.fighters().keys().nth(at) {
                    Some(k) => k.clone(),
                    None => return,
                }
            }
            None => return,
        };
        self.pending_skin_of = fighter;
        cx.view.delay(0.0, Handler { owner: cx.w, id: R_SHOW_SKIN });
    }

    pub(super) fn show_skin_selector(&mut self, cx: &mut Cx<'_>) {
        let me = cx.w;
        let f = self.pending_skin_of.clone();
        let Some(m) = Manager::show_modal(cx, "UI_LAB_SkinSelector", "labSkinSelector", "lab", &f) else { return };
        cx.visit::<LabSkinSelector, _>(m, |s, _| {
            s.selected_event.add(Handler { owner: me, id: P_SKIN_SELECTED });
            // OnSkinCanceled @4733 -> @112: the character selector again, on BotCharacter
            s.canceled_event.add(Handler { owner: me, id: P_SKIN_CANCELED });
        });
    }

    /// OnSkinSelected @4631: an empty slot asks for the bot (AddBotDispatch @4593); a bot's row asks for the change
    /// (@3607: UpdateBotPortrait, which reloads the row's present character, then OnBotSettingsChanged with the row's
    /// difficulty). The row shows the change at the lobby's echo (UpdateData). `skin`: the pick's MatchPlayer.skin
    /// ('' for the port's default).
    pub(super) fn bot_picked(&mut self, cx: &mut Cx<'_>, character: &str, skin: &str) {
        self.bot_character = character.to_string();
        let p = self.picker(cx);
        interactor::set_focused(cx, p, true);
        if self.slot_is_empty {
            cx.emit(self, |c| &c.add_bot_dispatch, &(character.to_string(), skin.to_string()));
        } else if let Some(pl) = self.player.clone().filter(|p| p.is_bot) {
            let a = (pl.account_id, character.to_string(), pl.difficulty, skin.to_string());
            cx.emit(self, |c| &c.on_bot_settings_changed, &a);
        }
    }

    pub(super) fn update_add_button_visibility(cx: &mut Cx<'_>, focused: bool) {
        let b = find(cx, "AddPlayerButtonBox");
        wd(cx, b).opacity = if focused { 1.0 } else { 0.0 };
        set_vis(cx, "Icon_plus", if focused { Vis::Hidden } else { Vis::SelfHitTestInvisible });
    }

    /// (the port's own) The card of a lobby of three or four teams, whose columns are narrow: beside the portrait the
    /// name on top, the ready tag or the leader's mark under it, and at the bottom the buttons or a bot's difficulty.
    /// `false`: the build's card, all in one line.
    pub(super) fn set_narrow(&mut self, cx: &mut Cx<'_>, narrow: bool) {
        if self.narrow == narrow {
            return;
        }
        self.narrow = narrow;
        // (the card's width changes with the team count)
        let frame = find(cx, "QuadBorder_1");
        cx.visit::<super::super::common::Quadrilateral, _>(frame, |q, _| q.keep_border(super::ROW_H));
        let [info, text, name_row, crown, drop, buttons, icon] = [
            "PlayerInfoBox",
            "VerticalBox_0",
            "HorizontalBox_0",
            "IsLeaderContainer",
            "dropdownBotDifficulty",
            "HorizontalBox_6",
            "IconButton",
        ]
        .map(|n| find(cx, n));
        let portrait = cx.view.tree().find_in(icon, "SizeBox_0");
        let NarrowParts { side, fit, wide } = match self.narrow_parts {
            Some(p) => p,
            None => {
                let wide = [text, crown, drop, buttons].map(|w| Placed::of(cx, w));
                let side = lobby_chat::plain(
                    cx,
                    "Overlay",
                    "CardSide",
                    json!({}),
                    json!({
                        "Padding": { "Left": super::ROW_H + NARROW_INSET, "Right": 8, "Top": 2, "Bottom": 2 },
                        "HorizontalAlignment": "HAlign_Fill",
                        "VerticalAlignment": "VAlign_Fill",
                    }),
                    "OverlaySlot",
                );
                // (over the card, by the row it extends)
                let over = cx.view.tree().widget(info).parent.expect("the card's overlay");
                let at = cx.view.tree().widget(over).children.iter().position(|c| *c == info).map(|i| i + 1);
                MenuView::add_child(cx, over, side, at);
                cx.view.tree_mut().remove(drop);
                let fit = list_look::fit(cx, drop);
                let f = wd(cx, fit);
                (f.vis, f.stretch) = (Vis::SelfHitTestInvisible, Stretch::ScaleToFit);
                let low = list_look::sized(cx, "CardDifficulty", f64::NAN, DROP_H);
                cx.view.tree_mut().add(low, fit);
                cx.view.tree_mut().add(side, low);
                let l = wd(cx, low);
                (l.vis, l.pad.b) = (Vis::SelfHitTestInvisible, 6.0);
                (l.h_align, l.v_align) = (HAlign::Fill, VAlign::Bottom);
                let parts = NarrowParts { side, fit, wide };
                self.narrow_parts = Some(parts);
                parts
            }
        };
        let size = if narrow { super::ROW_H } else { WIDE_PORTRAIT };
        (wd(cx, portrait).w_override, wd(cx, portrait).h_override) = (size, size);
        for w in [crown, drop, buttons] {
            cx.view.tree_mut().remove(w);
        }
        if narrow {
            // (under the name, where the others have their ready tag: the leader has none)
            MenuView::add_child(cx, text, crown, None);
            cx.view.tree_mut().add(fit, drop);
            cx.view.tree_mut().add(side, buttons);
            let t = wd(cx, text);
            (t.pad.l, t.pad.t, t.v_align) = (NARROW_INSET, 5.0, VAlign::Top);
            wd(cx, crown).pad.l = -8.0; // (the mark's own space in its box)
            let d = wd(cx, drop);
            (d.pad, d.h_align, d.v_align) = (Margin::default(), HAlign::Left, VAlign::Center);
            let b = wd(cx, buttons);
            (b.pad, b.h_align) = (Margin::default(), HAlign::Right);
            b.transform.scale = [BUTTONS_SCALE; 2];
        } else {
            MenuView::add_child(cx, name_row, crown, Some(0));
            cx.view.tree_mut().add(text, drop);
            cx.view.tree_mut().add(info, buttons);
            for (w, p) in [text, crown, drop, buttons].into_iter().zip(wide) {
                p.give(cx, w);
            }
            wd(cx, buttons).transform.scale = [1.0; 2];
        }
        self.place_dot(cx);
        self.show_side(cx);
    }

    /// The own card's online dot, out of its portrait's box (`dot_over`): on the portrait's bottom right corner, as
    /// the build's stands in it.
    fn place_dot(&self, cx: &mut Cx<'_>) {
        if !self.dot_over {
            return;
        }
        let dot = find(cx, "statusIndicator_1");
        let d = wd(cx, dot);
        let side = if self.narrow { super::ROW_H } else { WIDE_PORTRAIT };
        d.pad = Margin { l: side - DOT_OUT, t: 0.0, r: 0.0, b: -DOT_OUT };
        (d.h_align, d.v_align) = (HAlign::Left, VAlign::Bottom);
    }

    /// The room beside a narrow card's portrait: a human's buttons at its bottom right, a bot's remove button at its
    /// top right, over the difficulty.
    fn show_side(&self, cx: &mut Cx<'_>) {
        let Some(NarrowParts { side, .. }) = self.narrow_parts else { return };
        let shown = self.narrow && !self.slot_is_empty;
        wd(cx, side).vis = if shown { Vis::SelfHitTestInvisible } else { Vis::Collapsed };
        if self.narrow {
            let bot = self.player.as_ref().is_some_and(|p| p.is_bot);
            let [text, buttons] = ["VerticalBox_0", "HorizontalBox_6"].map(|n| find(cx, n));
            // (drawn smaller towards the corner they stand in)
            let b = wd(cx, buttons);
            (b.v_align, b.transform.pivot) = if bot { (VAlign::Top, [1.0, 0.0]) } else { (VAlign::Bottom, [1.0, 1.0]) };
            wd(cx, text).pad.r = if bot { REMOVE_ROOM } else { NARROW_INSET };
        }
    }

    pub(super) fn update_leader_info(&mut self, leader_id: &str) {
        self.leader_id = leader_id.to_string();
        self.is_leader = self.account_id() == leader_id;
        self.can_kick = self.facts.am_leader && !self.is_leader;
    }

    pub fn update_data(
        &mut self,
        cx: &mut Cx<'_>,
        player: LobbyPlayer,
        leader_id: &str,
        is_ready: bool,
        can_swap_teams: bool,
        facts: Facts,
    ) {
        self.player = Some(player);
        self.facts = facts;
        self.is_ready = is_ready;
        self.can_swap_teams = can_swap_teams;
        self.update_leader_info(leader_id);
        let s = Self::btn_interactor(cx, "buttonSwitchTeam");
        interactor::set_interactable(cx, s, true);
        self.update_appearance(cx);
    }

    pub fn update_appearance(&mut self, cx: &mut Cx<'_>) {
        self.show_side(cx);
        if self.slot_is_empty {
            set_vis(cx, "Icon_plus", Vis::SelfHitTestInvisible);
            set_vis(cx, "QuadBorder_1", Vis::SelfHitTestInvisible);
            set_vis(cx, "PlayerInfoBox", Vis::Collapsed);
            set_vis(cx, "MeIndicator", Vis::Collapsed);
            set_vis(cx, "emptyBG", Vis::Hidden);
            set_vis(cx, "AddPlayerButtonBox", Vis::SelfHitTestInvisible);
            return;
        }
        let Some(p) = self.player.clone() else { return };
        let me = self.is_me();
        let leader = self.facts.am_leader;
        let icon_btn = find(cx, "IconButton");
        let icon_interactor = Self::btn_interactor(cx, "IconButton");
        set_vis(cx, "Icon_plus", Vis::Collapsed);
        let container = cx.view.tree().find_in(icon_btn, "IconContainer");
        wd(cx, container).pad = Margin { l: 0.0, t: 0.0, r: 0.0, b: 0.0 };
        set_vis(cx, "PlayerInfoBox", Vis::SelfHitTestInvisible);
        set_vis(cx, "buttonKickPlayer", if self.can_kick { Vis::Visible } else { Vis::Collapsed });
        set_vis(cx, "buttonPromotePlayer", if leader && !me && !p.is_bot { Vis::Visible } else { Vis::Collapsed });
        let diff = find(cx, "dropdownBotDifficulty");
        let diff_main = cx.view.tree().find_in(diff, "mainInteractor");
        interactor::set_interactable(cx, diff_main, self.can_kick);
        set_vis(cx, "EditIcon", if self.can_kick { Vis::HitTestInvisible } else { Vis::Collapsed });
        set_vis(cx, "buttonSwitchTeam", if me && self.can_swap_teams { Vis::Visible } else { Vis::Collapsed });
        // Deviation: the player's own card has the empty slots' frame around it in a light grey; the build's mark
        // is a yellow bar over the card's top edge (MeIndicator).
        set_vis(cx, "MeIndicator", Vis::Collapsed);
        let frame = find(cx, "QuadBorder_1");
        if me {
            let mark = find(cx, "MeIndicator");
            let over = cx.view.tree().widget(mark).parent.expect("the card's overlay");
            if cx.view.tree().widget(frame).parent != Some(over) {
                cx.view.tree_mut().add(over, frame);
                // (the online dot on the portrait's corner goes over the frame)
                let dot = find(cx, "statusIndicator_1");
                cx.view.tree_mut().remove(dot);
                cx.view.tree_mut().add(over, dot);
                self.dot_over = true;
                self.place_dot(cx);
            }
            cx.visit::<super::super::common::Quadrilateral, _>(frame, |q, cx| q.update_color(cx, OWN_FRAME));
        }
        wd(cx, frame).vis = if me { Vis::HitTestInvisible } else { Vis::Collapsed };
        set_vis(cx, "emptyBG", Vis::SelfHitTestInvisible);
        // SetReady (@4748, UpdateData @7411): a ready row's ReadyCheck collapsed and its portrait white; a row not
        // ready plays SpinAnimation over a dimmed portrait.
        // Deviation: (the port's own, user decision) every joined row is drawn as a ready one: the spin and the grey
        // read as a player still joining. The ready state is the tag under the name (`update_ready_tag`).
        set_vis(cx, "ReadyCheck", Vis::Collapsed);
        let owner = cx.w;
        if cx.view.is_animation_playing(owner, "SpinAnimation") {
            cx.view.stop_animation(owner, "SpinAnimation");
        }
        wd(cx, icon_btn).color = [1.0, 1.0, 1.0, 1.0]; // @10587
        self.update_ready_tag(cx, &p);
        let title = find(cx, "PlayerTitle");
        let kick = find(cx, "buttonKickPlayer");
        let kick_image = cx.view.tree().find_in(kick, "iconImage");
        let icon_image = cx.view.tree().find_in(icon_btn, "iconImage");
        if p.is_bot {
            interactor::set_interactable(cx, icon_interactor, self.can_kick);
            set_vis(cx, "PlayerButtonStrip", Vis::Collapsed);
            set_vis(cx, "statusIndicator_1", Vis::Collapsed);
            set_vis(cx, "IsLeaderContainer", Vis::Collapsed);
            set_vis(cx, "dropdownBotDifficulty", Vis::SelfHitTestInvisible);
            wd(cx, kick_image).tex = Some("ui_icons_x".into());
            // (the port's own) Expert after Hard
            DropMenu::offer_own_item(cx, diff, custom_text::EXPERT_DIFFICULTY, EXPERT_ID);
            let id = bot_difficulty_id(p.difficulty);
            cx.visit::<DropMenu, _>(diff, |d, cx| d.set_active_by_id(cx, id));
            // UpdateBotPortrait @2929 -> OnCharacterLoaded @3708: "{DisplayName} (Bot)" of the CharacterData;
            // OnSkinAssetLoaded @13140: the SkinData's VariantIconMaterial (a skin the bundle does not have: the
            // fighter's default one; a fighter it does not have: the tree's icon and the lobby's name)
            let f = cx.view.fighters().get(&p.character).cloned();
            wd(cx, title).text =
                format!("{} (Bot)", f.as_ref().map_or(p.username.as_str(), |f| f.display_name.as_str()));
            if let Some(f) = &f {
                let tex = skin_by_name(Some(f), &p.skin).map_or(&f.skin.icon, |s| &s.icon).clone();
                wd(cx, icon_image).tex = Some(tex);
            }
        } else {
            interactor::set_interactable(cx, icon_interactor, true);
            set_vis(cx, "PlayerButtonStrip", Vis::SelfHitTestInvisible);
            set_vis(cx, "statusIndicator_1", Vis::SelfHitTestInvisible);
            set_vis(cx, "dropdownBotDifficulty", Vis::Collapsed);
            // (a human's EditIcon is Collapsed)
            set_vis(cx, "EditIcon", Vis::Collapsed);
            // the row's ProfileIconPath (@7292 / @12978): not empty, LoadAsset -> IconButton.iconImage
            // SetBrushFromSoftTexture(the ProfileIconData's TextureRef) (@1164 / @1514); empty, the brush stays. The
            // port's lobby row carries the asset name (the server's, from each player's profile.icon); the player's
            // own row takes the stored one, which a local lobby's row lacks.
            let asset = if me { my_profile_icon_asset(&cx.prefs.hydra) } else { p.icon.clone() };
            if let Some(tex) = profile_icon_by_asset(cx.view, &asset).and_then(|e| picture_name(e.icon.as_deref()?)) {
                wd(cx, icon_image).tex = Some(tex);
            }
            wd(cx, kick_image).tex = Some("ui_icons_kick".into()); // @12613
            let il = find(cx, "IsLeader");
            let c = palette_entry(cx, 2);
            wd(cx, il).color = c;
            set_vis(cx, "IsLeaderContainer", if self.is_leader { Vis::SelfHitTestInvisible } else { Vis::Collapsed });
            wd(cx, title).text = p.username.clone();
        }
        // @10120-10448: the tip of the leader mark, shown while the mouse is on it
        let tt = find(cx, "leaderTooltipTarget");
        cx.visit::<TooltipTarget, _>(tt, |t, _| t.params = tooltip_params("Lobby Leader", true, 0.0, 45.0, 2));
    }

    /// (the port's own) READY in green or NOT READY in grey under a human's name, in an online lobby, whoever looks
    /// (the leader and the spectators too); none for the leader (who starts the match) and for a bot.
    pub(super) fn update_ready_tag(&mut self, cx: &mut Cx<'_>, p: &LobbyPlayer) {
        let show = self.facts.ready_tags && !p.is_bot && !self.is_leader;
        if !show && self.ready_tag.is_none() {
            return;
        }
        let tag = match self.ready_tag {
            Some(t) => t,
            None => {
                // the name's face (PlayerTitle, NormsCond-ExtraBoldItalic at its default 24) a size down
                let t = super::super::lobby_chat::plain(
                    cx,
                    "TextBlock",
                    "ReadyTag",
                    json!({
                        "Text": { "CultureInvariantString": "" },
                        "Font": { "FontObject": "PFG", "TypefaceFontName": "NormsCond-ExtraBoldItalic", "Size": 18 },
                        "TextTransformPolicy": "ETextTransformPolicy::ToUpper",
                    }),
                    json!({ "Padding": { "Top": 2 }, "HorizontalAlignment": "HAlign_Left" }),
                    "VerticalBoxSlot",
                );
                let bx = find(cx, "VerticalBox_0");
                let name = find(cx, "HorizontalBox_0");
                let at = cx.view.tree().widget(bx).children.iter().position(|c| *c == name).map(|i| i + 1);
                MenuView::add_child(cx, bx, t, at);
                self.ready_tag = Some(t);
                t
            }
        };
        let (text, color) = if self.is_ready {
            (custom_text::SLOT_READY, READY_GREEN)
        } else {
            (custom_text::SLOT_NOT_READY, READY_GREY)
        };
        let w = wd(cx, tag);
        w.vis = if show { Vis::HitTestInvisible } else { Vis::Collapsed };
        w.text = text.to_string();
        w.color = color;
    }

    pub fn update_context(&self, cx: &mut Cx<'_>, ctx: &str) {
        let mut list = vec![Self::btn_interactor(cx, "btn_InviteBot"), Self::btn_interactor(cx, "btn_InvitePlayer")];
        for n in ["IconButton", "buttonKickPlayer", "buttonSwitchTeam", "buttonPromotePlayer"] {
            list.push(Self::btn_interactor(cx, n));
        }
        batch_set_context(cx, &list, ctx);
        let d = find(cx, "dropdownBotDifficulty");
        cx.visit_dyn(d, |_, cx| DropMenu::update_context(cx, ctx, None));
    }
}

impl Controller for CustomGamePlayer {
    fn on_initialized(&mut self, cx: &mut Cx<'_>) {
        self.slot_is_empty = cx.view.tree().props(cx.w).get("SlotIsEmpty?").and_then(|v| v.as_bool()).unwrap_or(false);
        // (the catalogue's arrival seeds an empty icon: a row reads the icon after it)
        if !self.slot_is_empty {
            watch_profile_icon(cx);
        }
        let me = cx.w;
        let (bot, invite) = (Self::btn_interactor(cx, "btn_InviteBot"), Self::btn_interactor(cx, "btn_InvitePlayer"));
        if let Some(s) = cx.view.manager.interactor_mut(invite) {
            s.manual_left = Some(bot);
        }
        if let Some(s) = cx.view.manager.interactor_mut(bot) {
            s.manual_right = Some(invite);
        }
        // @5109: the slot's wobbler is an outline quad; the second SetInteractor replaces the first
        let fc = find(cx, "UI_FocusedCommon");
        let wob = cx.view.tree().find_in(fc, "Wobbler");
        cx.visit::<super::super::common::Quadrilateral, _>(wob, |q, cx| q.set_outline(cx, 0.1));
        focus_frame(cx, fc, bot);
        for (n, f, u) in
            [("btn_InviteBot", P_BOT_FOCUS, P_BOT_UNFOCUS), ("btn_InvitePlayer", P_INVITE_FOCUS, P_INVITE_UNFOCUS)]
        {
            let b = find(cx, n);
            cx.visit::<ButtonSecondaryVertical, _>(b, |b, _| {
                b.on_focus.add(Handler { owner: me, id: f });
                b.on_unfocus.add(Handler { owner: me, id: u });
            });
        }
        let ib = find(cx, "btn_InvitePlayer");
        cx.visit::<ButtonSecondaryVertical, _>(ib, |b, _| b.on_click.add(Handler { owner: me, id: P_INVITE_CLICK }));
        // btn_InviteBot OnClick @4738 -> @3126
        let bb = find(cx, "btn_InviteBot");
        cx.visit::<ButtonSecondaryVertical, _>(bb, |b, _| b.on_click.add(Handler { owner: me, id: P_BOT_CLICK }));
        // IconButton OnClick @3303: a bot's goes the same way; a human's opens the social actions menu (not ported:
        // nothing happens)
        for (n, id) in [
            ("IconButton", P_ICON_CLICK),
            ("buttonSwitchTeam", P_SWITCH_CLICK),
            ("buttonPromotePlayer", P_PROMOTE_CLICK),
            ("buttonKickPlayer", P_KICK_CLICK),
        ] {
            let b = find(cx, n);
            cx.visit::<IconButton, _>(b, |b, _| b.on_click.add(Handler { owner: me, id }));
        }
        let d = find(cx, "dropdownBotDifficulty");
        cx.visit::<DropMenu, _>(d, |d, _| d.on_click.add(Handler { owner: me, id: P_DIFFICULTY }));
    }

    fn pre_construct(&mut self, cx: &mut Cx<'_>) {
        Self::update_add_button_visibility(cx, false);
        let l = self.leader_id.clone();
        self.update_leader_info(&l);
        self.update_appearance(cx);
    }

    fn construct(&mut self, cx: &mut Cx<'_>) {
        let i = Self::btn_interactor(cx, "IconButton");
        bind(cx, i, |s| &mut s.on_focus, P_ICON_FOCUS);
        bind(cx, i, |s| &mut s.on_unfocus, P_ICON_UNFOCUS);
    }

    fn resume(&mut self, cx: &mut Cx<'_>, id: u32) {
        match id {
            R_SHOW_CHARACTER if !Self::selectors_active(cx) => self.show_character_selector(cx),
            R_SHOW_SKIN if !Self::selectors_active(cx) => self.show_skin_selector(cx),
            _ => {}
        }
    }

    fn handle(&mut self, cx: &mut Cx<'_>, id: u32, arg: &dyn Any) {
        let _ = arg;
        match id {
            P_BOT_FOCUS | P_INVITE_FOCUS => Self::update_add_button_visibility(cx, true),
            P_BOT_UNFOCUS | P_INVITE_UNFOCUS => Self::update_add_button_visibility(cx, false),
            P_INVITE_CLICK => {
                cx.emit(self, |c| &c.invite_player_clicked, &());
                Self::update_add_button_visibility(cx, false);
            }
            P_BOT_CLICK => self.pick_bot(cx),
            P_CHARACTER_SELECTED => {
                if let Some((c, random)) = arg.downcast_ref::<(RosterEntry, bool)>() {
                    self.on_character_selected(cx, c, *random);
                }
            }
            P_CHARACTER_CANCELED => {
                let p = self.picker(cx);
                interactor::set_focused(cx, p, true);
            }
            P_SKIN_SELECTED => {
                if let Some((character, skin)) = arg.downcast_ref::<(String, SkinInfo)>() {
                    // (the pick's MatchPlayer.skin: '' for the port's default)
                    let name = picked_skin(cx.view.fighters().get(character), &skin.name);
                    self.bot_picked(cx, character, &name);
                }
            }
            P_SKIN_CANCELED => self.show_character_selector(cx),
            P_ICON_CLICK => {
                if self.player.as_ref().is_some_and(|p| p.is_bot) {
                    self.pick_bot(cx);
                }
            }
            P_SWITCH_CLICK => {
                let a = (self.account_id().to_string(), cx.w);
                cx.emit(self, |c| &c.switch_team_clicked, &a);
                let s = Self::btn_interactor(cx, "buttonSwitchTeam");
                interactor::set_interactable(cx, s, false);
            }
            P_PROMOTE_CLICK => {
                let a = self.account_id().to_string();
                cx.emit(self, |c| &c.promote_player_clicked, &a);
            }
            // a bot goes at once; a human after a confirmation dialog (ConfirmKick). The build also destroys the
            // row here; the lobby's echo removes it.
            P_KICK_CLICK => {
                let a = self.account_id().to_string();
                if self.player.as_ref().is_some_and(|p| p.is_bot) {
                    cx.emit(self, |c| &c.kick_player_clicked, &a);
                    return;
                }
                self.pending_kick = a;
                let d = Manager::show_dialog(
                    cx,
                    DialogParams {
                        title: "REALLY KICK PLAYER?".into(),
                        button_left_label: "OK".into(),
                        button_right_label: "CANCEL".into(),
                        ..DialogParams::default()
                    },
                );
                let me = cx.w;
                if let Some(dl) = cx.view.dialog(d) {
                    dl.button_left_clicked().add(Handler { owner: me, id: P_KICK_CONFIRMED });
                }
            }
            P_KICK_CONFIRMED => {
                let a = std::mem::take(&mut self.pending_kick);
                cx.emit(self, |c| &c.kick_player_clicked, &a);
            }
            P_DIFFICULTY => {
                let Some((index, _)) = arg.downcast_ref::<(i32, String)>() else { return };
                let Some(p) = self.player.clone() else { return };
                let levels = [2, 3, 4, 5, EXPERT_DIFFICULTY];
                let d = usize::try_from(*index).ok().and_then(|i| levels.get(i).copied()).unwrap_or(p.difficulty);
                let a = (p.account_id, p.character, d, p.skin);
                cx.emit(self, |c| &c.on_bot_settings_changed, &a);
                let m = cx.view.tree().find_in(find(cx, "dropdownBotDifficulty"), "mainInteractor");
                interactor::set_interactable(cx, m, false);
            }
            P_ICON_FOCUS | P_ICON_UNFOCUS => {
                let w = find(cx, "WBP_Quadrilateral_126");
                wd(cx, w).color = if id == P_ICON_FOCUS { EDIT_FOCUSED } else { EDIT_IDLE };
            }
            _ => {}
        }
    }
}
