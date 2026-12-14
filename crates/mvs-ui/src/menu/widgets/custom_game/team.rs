//! WBP_CustomGameTeam.

#[allow(clippy::wildcard_imports)]
use super::*;

// ---------- WBP_CustomGameTeam ----------

pub(super) const T_KICK: u32 = 1;
pub(super) const T_SWITCH: u32 = 2;
pub(super) const T_BOT_SETTINGS: u32 = 3;
pub(super) const T_PROMOTE: u32 = 4;

/// Deviation: a row or an empty slot `ROW_H` high with `ROW_GAP` under it, so a column of four sits above the
/// chat; the build's are 135 pixels high at 1080p with 30 under them (its columns hold two).
pub(super) fn fit_cell(cx: &mut Cx<'_>, w: WidgetId) {
    let sb = cx.view.tree().find_in(w, "SizeBox_0");
    wd(cx, sb).h_override = ROW_H;
    wd(cx, w).pad = Margin { l: 0.0, t: 0.0, r: 0.0, b: ROW_GAP };
}

/// The column `team`'s empty slots EmptySlot1.., in order.
pub(super) fn slots_of(cx: &Cx<'_>, team: WidgetId) -> Vec<WidgetId> {
    let t = cx.view.tree();
    (1..=LobbyStyle::FreeForAll.cap()).map_while(|n| t.find_opt(team, &format!("EmptySlot{n}"))).collect()
}

/// A team's column. The colour of TeamIndex -1 (the free-for-all column) comes from a Select without that case: the
/// tree's colour stays. Unverified.
#[derive(Debug, Default)]
pub struct CustomGameTeam {
    pub on_kick_player_clicked: Event<String>,
    pub on_join_team_clicked: Event<(String, WidgetId)>,
    pub on_bot_settings_change_requested: Event<(String, String, i32, String)>,
    pub on_promote_new_leader_clicked: Event<String>,
    pub cached_num_players: usize,
    /// AvailableSlots: the lobby's free places, set by Populate (@5783) and read by every UpdateEmptySlotVisibility,
    /// the calls without a count included (a team switch, a style picked).
    cached_available: usize,
    /// (account id, row).
    players: Vec<(String, WidgetId)>,
    context: String,
    grid: Option<WidgetId>,
    /// (the port's own) The rows are narrow (four team columns): a smaller portrait, `fit_portrait`.
    narrow: bool,
    /// The portrait's width in the tree, kept from the first row.
    portrait_w: Option<f64>,
}

/// (the port's own) A narrow row's portrait width (the tree's is 180): the room goes to the name.
const PORTRAIT_NARROW: f64 = 92.0;

impl CustomGameTeam {
    pub fn make(_cx: &mut Cx<'_>) -> Box<dyn Controller> {
        Box::new(CustomGameTeam::default())
    }

    /// (the port's own) Narrow rows or not, for the rows shown and those made later.
    /// Deviation: the build's lobby has two columns, its rows never narrow.
    pub fn set_narrow(&mut self, cx: &mut Cx<'_>, on: bool) {
        self.narrow = on;
        for w in self.players.iter().map(|p| p.1).collect::<Vec<_>>() {
            self.fit_portrait(cx, w);
        }
    }

    /// A row's portrait (the IconButton's SizeBox) at the column's width: the tree's, or a narrow one; and its bot
    /// difficulty drop fitted to it (`CustomGamePlayer::set_narrow`).
    fn fit_portrait(&mut self, cx: &mut Cx<'_>, row: WidgetId) {
        let t = cx.view.tree();
        let Some(icon) = t.find_opt(row, "IconButton") else { return };
        let sb = t.find_in(icon, "SizeBox_0");
        let own = *self.portrait_w.get_or_insert(t.widget(sb).w_override);
        wd(cx, sb).w_override = if self.narrow { PORTRAIT_NARROW } else { own };
        let narrow = self.narrow;
        cx.visit::<CustomGamePlayer, _>(row, |c, cx| c.set_narrow(cx, narrow));
    }

    pub(super) fn team_index(cx: &Cx<'_>) -> i32 {
        super::super::controls::prop_f64(cx, "TeamIndex", 0.0) as i32
    }

    /// EmptySlot1..4, and the free-for-all column's EmptySlot5..8 (`as_grid`).
    pub fn empty_slots(cx: &Cx<'_>) -> Vec<WidgetId> {
        slots_of(cx, cx.w)
    }

    #[allow(clippy::too_many_arguments)] // populate: one parameter per field of the Lobby call.
    pub fn populate(
        &mut self,
        cx: &mut Cx<'_>,
        can_add_bots: bool,
        leader_id: &str,
        players: &[LobbyPlayer],
        team_index: i32,
        available_slots: usize,
        facts: &Facts,
    ) {
        if team_index != -1 && team_index != Self::team_index(cx) {
            return;
        }
        let gone: Vec<WidgetId> =
            self.players.iter().filter(|(id, _)| !players.iter().any(|p| p.account_id == *id)).map(|x| x.1).collect();
        for w in gone {
            MenuView::discard(cx, w);
        }
        self.players.retain(|(id, _)| players.iter().any(|p| p.account_id == *id));
        for p in players {
            self.update_or_create_player_widget(cx, p, leader_id, facts);
        }
        self.cached_num_players = players.len();
        self.update_empty_slot_visibility(cx, can_add_bots, Some(available_slots));
    }

    // bots are ready; a human is by the lobby's list (ReadyUsers; lobby_rules ready)
    pub(super) fn update_or_create_player_widget(
        &mut self,
        cx: &mut Cx<'_>,
        p: &LobbyPlayer,
        leader_id: &str,
        facts: &Facts,
    ) {
        let swap = super::super::controls::prop_bool(cx, "SwapTeamsEnabled");
        let ready = p.is_bot || facts.ready.contains(&p.account_id);
        let bx = find(cx, "CustomGamePlayers");
        if let Some(&(_, w)) = self.players.iter().find(|(id, _)| *id == p.account_id) {
            // A row SwitchTo moved to the other column's box whose JoinTeam the lobby refused (a full team): the
            // answer still has it here, so it comes back (the port's own: the build's answer to a refused JoinTeam
            // is not decoded).
            if cx.view.tree().widget(w).parent != Some(bx) {
                cx.view.tree_mut().remove(w);
                fit_cell(cx, w);
                cx.view.tree_mut().add(bx, w);
            }
            self.fit_portrait(cx, w);
            let (p2, l2, f2) = (p.clone(), leader_id.to_string(), facts.as_row());
            cx.visit::<CustomGamePlayer, _>(w, |c, cx| c.update_data(cx, p2, &l2, ready, swap, f2));
            return;
        }
        let w = MenuView::create(cx, "WBP_CustomGamePlayer");
        let (p2, l2, f2) = (p.clone(), leader_id.to_string(), facts.as_row());
        cx.visit::<CustomGamePlayer, _>(w, |c, _| {
            c.slot_is_empty = false;
            c.player = Some(p2);
            c.leader_id = l2;
            c.is_ready = ready;
            c.can_swap_teams = swap;
            c.facts = f2;
        });
        self.players.push((p.account_id.clone(), w));
        let ctx = self.context.clone();
        cx.visit::<CustomGamePlayer, _>(w, |c, cx| c.update_context(cx, &ctx));
        fit_cell(cx, w);
        self.fit_portrait(cx, w);
        MenuView::add_child(cx, bx, w, None);
        let me = cx.w;
        cx.visit::<CustomGamePlayer, _>(w, |c, _| {
            c.kick_player_clicked.add(Handler { owner: me, id: T_KICK });
            c.switch_team_clicked.add(Handler { owner: me, id: T_SWITCH });
            c.on_bot_settings_changed.add(Handler { owner: me, id: T_BOT_SETTINGS });
            c.promote_player_clicked.add(Handler { owner: me, id: T_PROMOTE });
        });
    }

    /// UpdateEmptySlotVisibility: the column's free places, at most the lobby's (`available`, kept as AvailableSlots;
    /// None: the last one kept).
    pub fn update_empty_slot_visibility(&mut self, cx: &mut Cx<'_>, can_add_bots: bool, available: Option<usize>) {
        let available = available.unwrap_or(self.cached_available);
        self.cached_available = available;
        let max = super::super::controls::prop_f64(cx, "MaxPlayers", 2.0) as i64;
        let open = (max - self.cached_num_players as i64).min(available as i64);
        for (i, s) in Self::empty_slots(cx).into_iter().enumerate() {
            fit_cell(cx, s);
            wd(cx, s).vis = if open > i as i64 { Vis::Visible } else { Vis::Collapsed };
            let b = cx.view.tree().find_in(cx.view.tree().find_in(s, "btn_InviteBot"), "UI_Interactor");
            interactor::set_interactable(cx, b, can_add_bots);
        }
        self.place_cells(cx);
    }

    /// Deviation: the free-for-all column's rows and empty slots in two columns of two, as the two team columns hold
    /// theirs, not the build's one column of four as wide as both (the port's own layout: room for the lobby's chat
    /// under them). The box keeps the tree's name and place; the slots move into it.
    pub fn as_grid(&mut self, cx: &mut Cx<'_>) {
        let old = find(cx, "CustomGamePlayers");
        let Some(parent) = cx.view.tree().widget(old).parent else { return };
        let bundle = cx.view.bundle.clone();
        let grid = cx.view.tree_mut().create_plain(&bundle, "UniformGridPanel", "CustomGamePlayers");
        let (pad, ha, va, fill) = {
            let o = cx.view.tree().widget(old);
            (o.pad, o.h_align, o.v_align, o.fill)
        };
        let at = cx.view.tree().widget(parent).children.iter().position(|c| *c == old);
        {
            let g = wd(cx, grid);
            g.pad = Margin { l: pad.l - GRID_GAP / 2.0, t: pad.t, r: pad.r - GRID_GAP / 2.0, b: pad.b };
            g.h_align = ha;
            g.v_align = va;
            g.fill = fill;
            g.slot_pad = Margin { l: GRID_GAP / 2.0, t: 0.0, r: GRID_GAP / 2.0, b: ROW_GAP };
        }
        MenuView::add_child(cx, parent, grid, at);
        cx.view.tree_mut().remove(old);
        for s in Self::empty_slots(cx) {
            cx.view.tree_mut().add(grid, s);
        }
        // Deviation: the port's big matches have eight free-for-all places; the build's column has four slots, the
        // others are made here like them.
        let like = cx.view.tree().props(find(cx, "EmptySlot1")).clone();
        for n in 5..=LobbyStyle::FreeForAll.cap() {
            let s = MenuView::create(cx, "WBP_CustomGamePlayer");
            if let Value::Object(m) = &like {
                for (k, v) in m {
                    cx.view.tree_mut().set_prop(s, k, v.clone());
                }
            }
            wd(cx, s).name = format!("EmptySlot{n}");
            cx.visit::<CustomGamePlayer, _>(s, |c, _| c.slot_is_empty = true);
            MenuView::add_child(cx, grid, s, None);
        }
        self.grid = Some(grid);
    }

    /// The shown rows, then the shown empty slots, row by row.
    pub(super) fn place_cells(&self, cx: &mut Cx<'_>) {
        if self.grid.is_none() {
            return;
        }
        let mut cells: Vec<WidgetId> = self.players.iter().map(|p| p.1).collect();
        cells.extend(Self::empty_slots(cx));
        cells.retain(|w| cx.view.tree().widget(*w).vis != Vis::Collapsed);
        for (i, w) in cells.into_iter().enumerate() {
            let x = wd(cx, w);
            x.row = (i / 2) as i32;
            x.col = (i % 2) as i32;
            x.h_align = HAlign::Fill;
        }
    }

    pub fn update_context(&mut self, cx: &mut Cx<'_>, ctx: &str) {
        self.context = ctx.to_string();
        let mut all = Self::empty_slots(cx);
        all.extend(self.players.iter().map(|p| p.1));
        for w in all {
            cx.visit::<CustomGamePlayer, _>(w, |c, cx| c.update_context(cx, ctx));
        }
    }
}

impl Controller for CustomGameTeam {
    fn pre_construct(&mut self, cx: &mut Cx<'_>) {
        let t = Self::team_index(cx);
        let title = find(cx, "TeamTitle");
        // (the port's own third and fourth teams' columns, `CustomGame::add_team_columns`, are teams too)
        let team = (0..4).contains(&t);
        {
            let w = wd(cx, title);
            w.text = if team { format!("Team {}", t + 1) } else { "Players".into() };
            // Deviation: the free-for-all title keeps the teams' left space of 20; the build's (Left 0) has it flush
            // against the bar's edge.
            w.pad = Margin { l: 20.0, t: 10.0, r: 0.0, b: 10.0 };
        }
        if let Some(kind) = usize::try_from(t).ok().and_then(|t| [0u8, 1, 3, 4].get(t).copied()) {
            let img = find(cx, "TeamColorImage");
            let c = palette_entry(cx, kind);
            wd(cx, img).color = c;
        }
    }

    fn handle(&mut self, cx: &mut Cx<'_>, id: u32, arg: &dyn Any) {
        match id {
            T_KICK => {
                if let Some(a) = arg.downcast_ref::<String>() {
                    cx.emit(self, |c| &c.on_kick_player_clicked, a);
                }
            }
            T_SWITCH => {
                if let Some(a) = arg.downcast_ref::<(String, WidgetId)>() {
                    cx.emit(self, |c| &c.on_join_team_clicked, a);
                }
            }
            T_BOT_SETTINGS => {
                if let Some(a) = arg.downcast_ref::<(String, String, i32, String)>() {
                    cx.emit(self, |c| &c.on_bot_settings_change_requested, a);
                }
            }
            T_PROMOTE => {
                if let Some(a) = arg.downcast_ref::<String>() {
                    cx.emit(self, |c| &c.on_promote_new_leader_clicked, a);
                }
            }
            _ => {}
        }
    }
}
