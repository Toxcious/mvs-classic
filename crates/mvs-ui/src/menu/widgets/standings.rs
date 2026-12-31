//! Public standings modal. All reads are asynchronous.
use super::controls::{
    bind, find,
    interactor::{set_context, set_interactable},
    wd,
};
use crate::menu::{
    controller::{Controller, Cx, Handler},
    custom_text::standings::*,
    list_look::{add, block, fit, label, plain, sized},
    manager::{Manager, Modal},
    screens::stage_select::tree::{FACE, FACE_KEY, col, picture},
    view::MenuView,
};
use crate::slate::{HAlign, VAlign, Vis, WidgetId};
use std::any::Any;
type Rect = [f64; 4];
const W: f64 = 2056.;
const H: f64 = 1256.;
const GOLD: u32 = 0xffc521;
const INK: u32 = 0x12162c;
const WHITE: u32 = 0xf5fff3;
const DIM: u32 = 0xa7bad4;
const MINT: u32 = 0x70e2da;
use mvs_protocol::{
    roster::CHARACTERS,
    standings::{Filter, Metric, PAGE, PLACEMENTS, Page, Period, Query, Reply, Row, Stats, WIN_RATE_GAMES},
};
use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
};
#[derive(Debug, Default)]
pub(crate) struct Read(Option<(u32, f64)>);
impl Read {
    pub(crate) fn ask(&mut self, cx: &mut Cx<'_>, q: Query) {
        static NEXT: AtomicU32 = AtomicU32::new(1);
        let id = NEXT.fetch_add(2, Ordering::Relaxed);
        let connected = cx.view.session.online.connected;
        self.0 = Some((id, cx.now() + if connected { 6. } else { 0. }));
        if connected {
            cx.online(crate::menu::online::OnlineCmd::Standings(id, q));
        }
    }
    pub(crate) fn poll(&mut self, cx: &Cx<'_>) -> Option<Option<Reply>> {
        let (id, until) = self.0?;
        let answer = cx.view.session.online.standings.iter().find(|r| r.0 == id);
        if answer.is_none() && cx.now() < until {
            return None;
        }
        self.0 = None;
        Some(answer.and_then(|r| r.1.clone()))
    }
}
fn value(p: &Stats, metric: usize) -> String {
    let n = p.score(&Filter { metric: Metric::ALL[metric], ..Default::default() });
    if metric == 2 {
        format!("{}%", (n + 500) / 1000)
    } else if n >= 1000 {
        format!("{},{:03}", n / 1000, n % 1000)
    } else {
        n.to_string()
    }
}
#[derive(Default, Debug)]
pub struct Board {
    ctx: String,
    answer: Arc<Page>,
    status: &'static str,
    read: Read,
    jumping: bool,
    art: Option<WidgetId>,
    mode: usize,
    metric: usize,
    period: usize,
    fighter: usize,
    page: usize,
    selected: usize,
    menu: u32,
    hits: Vec<(WidgetId, WidgetId)>,
}
struct Draw {
    root: WidgetId,
}
impl Draw {
    fn area(&self, cx: &mut Cx<'_>, [x, y, w, h]: Rect) -> WidgetId {
        let a = sized(cx, "Slot", w, h);
        let v = wd(cx, a);
        v.h_align = HAlign::Left;
        v.v_align = VAlign::Top;
        v.pad.l = x;
        v.pad.t = y;
        add(cx, self.root, a);
        a
    }
    fn rect(&self, cx: &mut Cx<'_>, r: Rect, c: u32, slant: f64) -> WidgetId {
        let a = self.area(cx, r);
        let v = block(cx, "Fill", col(c));
        wd(cx, v).transform.shear[0] = slant;
        add(cx, a, v);
        v
    }
    fn pic(&self, cx: &mut Cx<'_>, r: Rect, t: &str, c: u32) -> WidgetId {
        let a = self.area(cx, r);
        cx.view.load_texture(t);
        let v = picture(cx, "Art", Some(t), [r[2], r[3]], col(c));
        add(cx, a, v);
        v
    }
    fn line(&self, cx: &mut Cx<'_>, r: Rect, s: &str, size: f64, c: u32, center: bool) -> WidgetId {
        let a = self.area(cx, r);
        let t = label(cx, "Label", if size <= 20. { FACE_KEY } else { FACE }, size, col(c));
        wd(cx, t).text = s.into();
        let f = fit(cx, t);
        if center {
            wd(cx, t).h_align = HAlign::Center;
            wd(cx, f).h_align = HAlign::Center;
        }
        wd(cx, f).v_align = VAlign::Center;
        add(cx, a, f);
        t
    }
    fn mid(&self, cx: &mut Cx<'_>, r: Rect, s: &str, size: f64, c: u32) {
        self.line(cx, r, s, size, c, true);
    }
    fn left(&self, cx: &mut Cx<'_>, r: Rect, s: &str, size: f64, c: u32) {
        self.line(cx, r, s, size, c, false);
    }
}
impl Board {
    pub fn make(_: &mut Cx<'_>) -> Box<dyn Controller> {
        Box::new(Self::default())
    }
    fn pages(&self) -> usize {
        (self.answer.total as usize).div_ceil(PAGE).max(1)
    }
    fn request(&mut self, cx: &mut Cx<'_>, jump: bool) {
        self.jumping = jump;
        self.status = LOADING;
        self.read.ask(
            cx,
            Query::Page {
                filter: Filter {
                    mode: 1 - self.mode as u8,
                    fighter: if self.fighter == 0 { String::new() } else { CHARACTERS[self.fighter - 1].into() },
                    metric: Metric::ALL[self.metric],
                    period: Period::ALL[self.period],
                },
                page: (!jump).then_some(self.page as u32),
            },
        );
    }
    fn hit(&mut self, cx: &mut Cx<'_>, d: &Draw, r: Rect, id: u32) {
        let a = d.area(cx, r);
        wd(cx, a).vis = Vis::SelfHitTestInvisible;
        let stack = plain(cx, "Overlay", "Button");
        wd(cx, stack).vis = Vis::SelfHitTestInvisible;
        add(cx, a, stack);
        let glow = block(cx, "Hover", col(WHITE));
        wd(cx, glow).opacity = 0.;
        add(cx, stack, glow);
        let hit = MenuView::create(cx, "UI_Interactor");
        wd(cx, hit).h_align = HAlign::Fill;
        wd(cx, hit).v_align = VAlign::Fill;
        add(cx, stack, hit);
        bind(cx, hit, |s| &mut s.on_click, id);
        set_context(cx, hit, &self.ctx);
        set_interactable(cx, hit, true);
        self.hits.push((hit, glow));
    }
    fn draw(&mut self, cx: &mut Cx<'_>) {
        if let Some(prev) = self.art.take() {
            MenuView::discard(cx, prev);
        }
        self.hits.clear();
        let frame = find(cx, "Overlay_0");
        let root = plain(cx, "Overlay", "Standings");
        wd(cx, root).vis = Vis::SelfHitTestInvisible;
        add(cx, frame, root);
        self.art = Some(root);
        let d = Draw { root };
        let data = self.answer.clone();
        let fighters: Vec<_> = CHARACTERS
            .iter()
            .map(|&id| cx.view.fighters().get(id).map_or_else(|| id.to_owned(), |f| f.display_name.clone()))
            .collect();
        let chosen = if self.fighter == 0 { ALL } else { &fighters[self.fighter - 1] };
        d.rect(cx, [0., 0., W, H], INK, 0.);
        d.rect(cx, [0., 0., W, 132.], 0x29326c, 0.);
        let pattern = d.pic(cx, [0., 0., 730., 132.], "halftone_jagged", 0x5169d9);
        wd(cx, pattern).opacity = 0.36;
        d.pic(cx, [44., 29., 76., 76.], "ui_icons_trophy_victory", GOLD);
        d.left(cx, [146., 0., 580., 132.], &TITLE.to_uppercase(), 57., WHITE);
        for (i, m) in MODES.iter().enumerate() {
            let r = [763. + i as f64 * 256., 28., 248., 78.];
            let on = i == self.mode;
            d.rect(cx, r, if on { GOLD } else { 0x19204a }, -10.);
            d.mid(cx, r, m, 31., if on { INK } else { WHITE });
            self.hit(cx, &d, r, i as u32 + 1);
        }
        d.pic(cx, [1952., 40., 52., 52.], "ui_icons_x", WHITE);
        self.hit(cx, &d, [1916., 0., 140., 126.], 3);
        d.rect(cx, [0., 129., W, 4.], 0x5261b9, 0.);
        let filters = [
            (44., 433., chosen, "ui_icons_fighters"),
            (
                497.,
                432.,
                if self.period > 0 && self.metric == 0 { CLIMB } else { METRICS[self.metric] },
                "ui_icons_medal",
            ),
            (949., 395., PERIODS[self.period], "ui_icons_event"),
        ];
        for (i, &(x, w, s, t)) in filters.iter().enumerate() {
            let r = [x, 168., w, 76.];
            let active = self.menu == 10 + i as u32;
            d.rect(cx, r, if active { MINT } else { 0x42527a }, -6.);
            d.rect(cx, [x + 3., 171., w - 6., 70.], 0x202c49, -6.);
            d.pic(cx, [x + 22., 186., 40., 40.], t, MINT);
            d.left(cx, [x + 80., 168., w - 148., 76.], &s.to_uppercase(), 27., WHITE);
            d.pic(cx, [x + w - 56., 190., 32., 32.], "ui_icons_downarrow", MINT);
            self.hit(cx, &d, r, 10 + i as u32);
        }
        let metric = METRICS[self.metric].to_uppercase();
        let last = if self.metric == 0 && self.period > 0 {
            CLIMB
        } else if self.metric == 0 {
            RATING
        } else {
            &metric
        };
        let mut headers = [HEAD[0], HEAD[1], HEAD[2], HEAD[3], HEAD[4], last];
        if self.metric == 1 {
            headers[3] = RATING;
        }
        if self.metric == 2 {
            headers[4] = RATING;
        }
        if self.fighter != 0 {
            headers[2] = GAMES;
        }
        for (i, &s) in headers.iter().enumerate() {
            let (x, w) = [(46., 110.), (285., 280.), (600., 215.), (843., 109.), (988., 145.), (1149., 185.)][i];
            d.line(cx, [x, 262., w, 55.], s, 18., DIM, i != 1 && i != 2);
        }
        if self.status.is_empty() {
            for n in 0..=PAGE {
                let pinned = n == PAGE;
                let Some(row) = (if pinned { data.mine.as_ref() } else { data.rows.get(n) }) else { continue };
                let idx = row.rank.saturating_sub(1) as usize;
                let p = &row.stats;
                let mine = pinned || data.mine_index == Some((self.page * PAGE + n) as u32);
                let y = if pinned { 1138. } else { 320. + n as f64 * 91. };
                let on = self.selected == n && !pinned;
                let r = [44., y, 1300., 86.];
                if on {
                    d.rect(cx, r, MINT, -4.);
                }
                d.rect(
                    cx,
                    [47., y + 3., 1294., 80.],
                    if pinned {
                        0x393049
                    } else if on {
                        0x20435c
                    } else if n % 2 == 0 {
                        0x202946
                    } else {
                        0x19213a
                    },
                    -4.,
                );
                let color = if mine { GOLD } else { WHITE };
                let medal = [GOLD, 0xc3d6ee, 0xff945d].get(idx).copied();
                if let Some(c) = medal {
                    d.rect(cx, [66., y + 15., 74., 56.], c, -9.);
                }
                d.mid(cx, [60., y, 86., 86.], &format!("#{}", idx + 1), 28., if medal.is_some() { INK } else { color });
                let delta = row.change.unwrap_or_default();
                if delta != 0 {
                    let arrow = d.pic(
                        cx,
                        [157., y + 21., 21., 21.],
                        "ui_icons_downarrow",
                        if delta > 0 { 0x77e8a7 } else { 0xff7882 },
                    );
                    if delta > 0 {
                        wd(cx, arrow).transform.angle = 180.;
                    }
                    d.mid(
                        cx,
                        [146., y + 37., 42., 34.],
                        &delta.unsigned_abs().to_string(),
                        17.,
                        if delta > 0 { 0x77e8a7 } else { 0xff7882 },
                    );
                } else {
                    d.mid(cx, [146., y, 42., 86.], "-", 24., DIM);
                }
                let pic = crate::menu::own_profile::profile_icon_by_asset(cx.view, &row.icon)
                    .and_then(|i| i.icon)
                    .as_deref()
                    .and_then(crate::menu::hydra::picture_name);
                if let Some(icon) = pic {
                    d.pic(cx, [204., y + 12., 62., 62.], &icon, 0xffffff);
                }
                d.left(cx, [286., y, 234., 86.], &row.name, 30., color);
                if mine {
                    d.rect(cx, [48., y + 3., 7., 80.], GOLD, -4.);
                    d.mid(cx, [481., y, 83., 86.], MINE, 17., GOLD);
                }
                if self.fighter == 0 {
                    if let Some(f) = cx.view.fighters().get(&row.fighter) {
                        let (t, s) = (f.skin.icon.clone(), f.display_name.clone());
                        d.pic(cx, [568., y + 7., 102., 72.], &t, 0xffffff);
                        d.left(cx, [678., y, 155., 86.], &s, 24., WHITE);
                    }
                } else {
                    d.left(cx, [600., y, 160., 86.], &p.games.to_string(), 26., WHITE);
                }
                d.mid(cx, [843., y, 109., 86.], &value(p, if self.metric == 1 { 0 } else { 1 }), 26., WHITE);
                d.mid(cx, [988., y, 145., 86.], &value(p, if self.metric == 2 { 0 } else { 2 }), 26., WHITE);
                d.mid(
                    cx,
                    [1149., y, 185., 86.],
                    &if self.metric == 0 && self.period > 0 { format!("{:+}", p.gain) } else { value(p, self.metric) },
                    34.,
                    if mine { GOLD } else { MINT },
                );
                self.hit(cx, &d, r, 100 + n as u32);
            }
            if self.period == 0 {
                let arrow = d.pic(cx, [53., 1077., 25., 25.], "ui_icons_downarrow", 0x77e8a7);
                wd(cx, arrow).transform.angle = 180.;
                d.pic(cx, [82., 1077., 25., 25.], "ui_icons_downarrow", 0xff7882);
                d.left(cx, [123., 1059., 430., 60.], UP, 16., DIM);
            }
            for (i, t) in ["ui_icons_arrowsingle_l", "ui_icons_arrowsingle"].iter().enumerate() {
                let x = 1086. + i as f64 * 188.;
                d.pic(cx, [x, 1071., 34., 34.], t, MINT);
                self.hit(cx, &d, [x - 16., 1059., 66., 60.], 6 + i as u32);
            }
            d.mid(cx, [1124., 1059., 148., 60.], &format!("{} / {}", self.page + 1, self.pages()), 23., WHITE);
            if let Some(row) = data.rows.get(self.selected) {
                self.detail(cx, &d, row);
            }
            if data.rows.is_empty() {
                d.mid(cx, [44., 520., 1300., 80.], EMPTY, 34., DIM);
            }
            if data.mine.is_none() {
                let need = match self.metric {
                    0 | 5 => PLACEMENTS,
                    2 => WIN_RATE_GAMES,
                    _ => 1,
                };
                d.mid(
                    cx,
                    [44., 1138., 1300., 86.],
                    &format!("{MINE}    {} / {need}    {GAMES}", data.progress),
                    25.,
                    GOLD,
                );
            }
        } else {
            d.mid(cx, [44., 540., W - 88., 80.], self.status, 34., DIM);
            if self.status == OFFLINE {
                let r = [850., 660., 356., 80.];
                d.rect(cx, r, GOLD, -7.);
                d.mid(cx, r, RETRY, 28., INK);
                self.hit(cx, &d, r, 4);
            }
        }
        if self.menu != 0 {
            let (x, w, _, _) = filters[(self.menu - 10) as usize];
            let mut options = vec![ALL];
            options.extend(fighters.iter().map(String::as_str));
            let (items, current): (&[&str], usize) = match self.menu {
                10 => (&options, self.fighter),
                11 => (&METRICS, self.metric),
                _ => (&PERIODS, self.period),
            };
            let shade = d.rect(cx, [0., 255., 1360., 988.], 0x080c21, 0.);
            wd(cx, shade).opacity = 0.78;
            for (i, s) in items.iter().enumerate() {
                let a = [x + (i / 8) as f64 * (w + 3.), 256. + (i % 8) as f64 * 83., w, 80.];
                let on = i == current;
                d.rect(cx, a, if on { GOLD } else { 0x303d6b }, 0.);
                let mut offset = 28.;
                if self.menu == 10 {
                    if i == 0 {
                        d.pic(cx, [a[0] + 28., a[1] + 16., 48., 48.], "ui_icons_fighters", if on { INK } else { MINT });
                    } else {
                        let tex =
                            cx.view.fighters().get(CHARACTERS[i - 1]).map(|f| f.skin.icon.clone()).unwrap_or_default();
                        d.pic(cx, [a[0] + 3., a[1] + 4., 100., 75.], &tex, 0xffffff);
                    }
                    offset = 116.;
                }
                let name = if self.menu == 11 && i == 0 && self.period > 0 { CLIMB } else { *s };
                d.left(
                    cx,
                    [a[0] + offset, a[1], w - offset - 22., 80.],
                    &name.to_uppercase(),
                    26.,
                    if on { INK } else { WHITE },
                );
                self.hit(cx, &d, a, 200 + i as u32);
            }
        }
    }
    fn detail(&self, cx: &mut Cx<'_>, d: &Draw, row: &Row) {
        let p = &row.stats;
        let Some(f) = cx.view.fighters().get(&row.fighter) else { return };
        let (fighter, art) = (f.display_name.clone(), f.skin.icon.clone());
        d.rect(cx, [1390., 168., 624., 1056.], 0x212a4b, 0.);
        d.rect(cx, [1390., 168., 624., 426.], 0x3747a6, 0.);
        let dot = d.pic(cx, [1390., 168., 624., 410.], "halftone_jagged", 0x212973);
        wd(cx, dot).opacity = 0.6;
        d.pic(cx, [1390., 174., 624., 420.], &art, 0xffffff);
        d.rect(cx, [1372., 192., 137., 81.], GOLD, -9.);
        d.mid(cx, [1372., 192., 137., 81.], &format!("#{}", row.rank), 42., INK);
        d.rect(cx, [1376., 555., 625., 94.], 0x0d152e, -9.);
        d.rect(cx, [1376., 647., 625., 6.], MINT, -9.);
        d.left(cx, [1420., 552., 363., 94.], &row.name, 42., WHITE);
        d.mid(cx, [1788., 561., 165., 52.], &value(p, 0), 35., MINT);
        d.mid(cx, [1788., 607., 165., 34.], RATING, 16., DIM);
        d.left(cx, [1426., 673., 285., 53.], if self.fighter == 0 { MAIN } else { FIGHTER }, 18., DIM);
        d.left(cx, [1426., 714., 285., 59.], &fighter, 31., WHITE);
        d.left(cx, [1726., 673., 265., 53.], RECORD, 18., DIM);
        d.left(
            cx,
            [1726., 714., 259., 59.],
            &format!("{} W   {} L", p.wins, p.games.saturating_sub(p.wins)),
            30.,
            WHITE,
        );
        d.rect(cx, [1426., 788., 550., 2.], 0x414f73, 0.);
        let streak = p.streak;
        let values = [value(p, 5), streak.to_string(), value(p, 4), value(p, 3)];
        for i in 0..4 {
            let x = 1426. + 300. * (i % 2) as f64;
            let y = 807. + (i / 2) as f64 * 110.;
            d.left(cx, [x, y, 251., 43.], STATS[i], 18., DIM);
            d.left(cx, [x, y + 37., 254., 57.], &values[i], 32., WHITE);
        }
        d.rect(cx, [1426., 1030., 550., 2.], 0x414f73, 0.);
        d.left(cx, [1426., 1046., 512., 52.], FORM, 18., DIM);
        for (i, &won) in p.recent.iter().take(10).enumerate() {
            let r = [1430. + i as f64 * 55., 1111., 48., 66.];
            d.rect(cx, r, if won { 0x23556a } else { 0x633450 }, -6.);
            d.mid(cx, r, if won { "W" } else { "L" }, 23., if won { MINT } else { 0xff91a2 });
        }
    }
}
pub(super) fn position(r: mvs_protocol::standings::Rank) -> String {
    if r.rank > 0 { format!("#{}", r.rank) } else { format!("{}/{}", r.games, PLACEMENTS) }
}
pub(crate) const RANK_BADGES: [&str; 2] = ["classic_rank_overall", "classic_rank_fighter"];

// Only the chooser and the three profile slots see these entries. They
// aren't lifetime counters, rewards or part of the bot cosmetic pool.
pub(crate) fn rank_item(slug: &str) -> Option<crate::bundle::CosmeticItem> {
    let i = RANK_BADGES.iter().position(|&s| s == slug)?;
    let icon = ["UI_Stat_OverallWins_Badge", "UI_Stat_MaxCharacters_Badge"][i].to_owned();
    Some(crate::bundle::CosmeticItem {
        slug: slug.into(),
        name: RANK_NAMES[i].into(),
        sort: Some(format!("_rank{i}")),
        icon: Some(icon.clone()),
        thumb: Some(icon.clone()),
        tex: Some(icon),
        rarity: "None".into(),
        def: true,
        show: Some(2),
        stars: Some(vec![0.]),
        ..Default::default()
    })
}

#[derive(Default, Debug)]
pub(crate) struct Emblem {
    read: Read,
    mode: usize,
    label: Option<WidgetId>,
    area: Option<WidgetId>,
}
// Use the same catalogue thumbnails as WBP_StatBadge. A leaderboard place
// replaces the badge's star rating, which measures lifetime wins.
pub(crate) fn win_badge(cx: &Cx<'_>, fighter: &str) -> String {
    let fallback = "UI_Stat_OverallWins_Badge";
    if fighter.is_empty() {
        return fallback.into();
    }
    let Some(f) = cx.view.fighters().get(fighter) else { return fallback.into() };
    cx.view
        .bundle
        .menu
        .as_ref()
        .and_then(|m| {
            m.cosmetics.stat_tracker.iter().find(|e| {
                e.slug.ends_with("_wins") && e.char_slug.as_deref().is_some_and(|s| s.eq_ignore_ascii_case(&f.slug))
            })
        })
        .and_then(|e| e.thumb.as_deref())
        .and_then(crate::menu::hydra::picture_name)
        .unwrap_or_else(|| f.skin.icon.clone())
}

impl Emblem {
    pub(crate) fn clear(&mut self, cx: &mut Cx<'_>) {
        if let Some(w) = self.area {
            MenuView::discard(cx, w);
        }
        *self = Self::default();
    }

    pub(crate) fn request(&mut self, cx: &mut Cx<'_>, badge: WidgetId, id: &str, key: &str, slug: &str) -> bool {
        use mvs_protocol::online::QueueMode;
        let fighter = if slug == RANK_BADGES[0] {
            ""
        } else if CHARACTERS.contains(&key) {
            key
        } else {
            return false;
        };
        if id.is_empty() {
            return false;
        }
        if self.label.is_some() {
            return true;
        }
        self.mode = match cx.view.session.online.found_mode {
            Some(QueueMode::OneVOne) => 0,
            Some(QueueMode::TwoVTwo) => 1,
            _ => return false,
        };
        self.read.ask(cx, Query::Cards { ids: vec![id.into()], fighter: fighter.into() });
        let tex = win_badge(cx, fighter);
        let root = cx.view.tree().find_in(badge, "Overlay_0");
        let art = cx.view.tree().find_in(badge, "BadgeImage");
        let stars = cx.view.tree().find_in(badge, "BadgeStarLevel");
        cx.view.load_texture(&tex);
        wd(cx, art).tex = Some(tex);
        wd(cx, stars).vis = Vis::Collapsed;
        let d = Draw { root };
        let area = d.area(cx, [67., 97., 96., 39.]);
        let name = if fighter.is_empty() { "OverallPosition" } else { "FighterPosition" };
        let label = label(cx, name, FACE, 30., col(WHITE));
        let v = wd(cx, label);
        v.outline = 3.;
        v.outline_color = col(INK);
        v.text = "—".into();
        let scale = fit(cx, label);
        wd(cx, scale).h_align = HAlign::Center;
        wd(cx, scale).v_align = VAlign::Center;
        add(cx, area, scale);
        self.area = Some(area);
        self.label = Some(label);
        true
    }
    pub(crate) fn tick(&mut self, cx: &mut Cx<'_>) {
        if let Some(Some(Reply::Cards(cards))) = self.read.poll(cx)
            && let Some(card) = cards.first()
            && let Some(label) = self.label
        {
            let rank = card.modes[self.mode];
            wd(cx, label).text = if rank.rank == 0 { "—".into() } else { position(rank) };
        }
    }
}

fn rank_shadow(cx: &mut Cx<'_>, id: WidgetId) {
    let w = wd(cx, id);
    w.shadow_color = [0., 0.008, 0.04, 0.95];
    w.shadow_offset = [1.5, 2.5];
}

pub(crate) fn result(parent: WidgetId, cx: &mut Cx<'_>, change: [mvs_protocol::standings::Delta; 2]) {
    let root = plain(cx, "Overlay", "ResultRanks");
    wd(cx, root).vis = Vis::HitTestInvisible;
    let fighter = cx
        .view
        .session
        .eog
        .data
        .as_ref()
        .and_then(|e| e.players.get(e.me).map(|_| e.info(e.me).character))
        .and_then(|key| cx.view.fighters().get(&key).map(|f| (f.display_name.to_uppercase(), f.skin.icon.clone())));
    let (left, scale) = cx.view.session.eog.rating_layout;
    let panel = sized(cx, "RatingPanel", 360., 102.);
    let v = wd(cx, panel);
    v.v_align = VAlign::Top;
    v.h_align = HAlign::Left;
    v.pad.t = 26.;
    v.pad.l = left;
    v.transform.pivot = [0., 0.5];
    v.transform.scale = [scale; 2];

    add(cx, root, panel);
    let layer = plain(cx, "Overlay", "RatingRows");
    add(cx, panel, layer);
    let d = Draw { root: layer };
    for (i, r) in change.iter().enumerate() {
        let y = i as f64 * 47.;
        let c = if i == 0 { GOLD } else { MINT };
        let name = if i == 0 {
            d.pic(cx, [22., 9. + y, 37., 37.], "ui_icons_trophy_victory", GOLD);
            OVERALL
        } else if let Some((name, icon)) = &fighter {
            d.pic(cx, [9., 4. + y, 64., 46.], icon, 0xffffff);
            name
        } else {
            FIGHTER
        };
        let t = d.line(cx, [74., y, 136., 55.], name, 24., WHITE, false);
        rank_shadow(cx, t);
        let rank = if r.rank > 0 { format!("#{}", r.rank) } else { "—".to_string() };
        let t = d.line(cx, [210., y, 80., 55.], &rank, 28., c, true);
        rank_shadow(cx, t);

        let gain = if r.change >= 0 { 0x85e9bd } else { 0xff91a2 };
        let t = d.line(cx, [292., y, 68., 55.], &format!("{:+}", r.change), 26., gain, true);
        rank_shadow(cx, t);
    }
    add(cx, parent, root);
}
impl Modal for Board {
    fn pre_show(&mut self, cx: &mut Cx<'_>, _: &str) {
        self.ctx = cx.view.manager.new_guid();
    }
    fn post_show(&mut self, cx: &mut Cx<'_>, _: &str, _: &str) {
        let frame = find(cx, "Overlay_0");
        wd(cx, frame).offsets.r = W;
        wd(cx, frame).offsets.b = H;
        for name in ["BG", "Overlay_1", "Image_65"] {
            let w = find(cx, name);
            wd(cx, w).vis = Vis::Collapsed;
        }
        Manager::set_current_context(cx, 0, &self.ctx, true);
        let back = find(cx, "backgroundDismisser");
        set_context(cx, back, &self.ctx);
        bind(cx, back, |s| &mut s.on_click, 3);
        self.request(cx, false);
        self.draw(cx);
    }
    fn pre_dismiss(&mut self, _: &mut Cx<'_>) {}
    fn post_dismiss(&mut self, _: &mut Cx<'_>) {}
    fn request_dismiss(&mut self, cx: &mut Cx<'_>, _: &str, _: bool) {
        Manager::dismiss_modal(cx, "leaderboards");
    }
    fn get_modal_context(&self) -> String {
        self.ctx.clone()
    }
}
impl Controller for Board {
    fn as_modal(&mut self) -> Option<&mut dyn Modal> {
        Some(self)
    }
    fn tick(&mut self, cx: &mut Cx<'_>, _: f64) {
        if let Some(reply) = self.read.poll(cx) {
            if let Some(Reply::Page(page)) = reply {
                self.page = page.page as usize;
                self.selected = if self.jumping { page.mine_index.unwrap_or_default() as usize % PAGE } else { 0 };
                self.answer = Arc::from(page);
                self.status = "";
            } else {
                self.status = OFFLINE;
            }
            self.draw(cx);
        }
        for &(i, g) in &self.hits {
            let on = super::controls::ist(cx, i).is_some_and(|s| s.hovered || s.is_focused);
            wd(cx, g).opacity = if on { 0.12 } else { 0. };
        }
    }
    fn handle(&mut self, cx: &mut Cx<'_>, id: u32, _: &dyn Any) {
        match id {
            1 | 2 => {
                self.mode = id as usize - 1;
                self.selected = 0;
                self.page = 0;
                self.menu = 0;
            }
            3 => {
                if self.menu == 0 {
                    Manager::dismiss_modal(cx, "leaderboards");
                    return;
                }
                self.menu = 0;
            }
            6 | 7 => {
                self.page = (self.page + if id == 6 { self.pages() - 1 } else { 1 }) % self.pages();
                self.menu = 0;
            }
            10..=12 => self.menu = if self.menu == id { 0 } else { id },
            4 => {}
            108 => {
                self.menu = 0;
            }
            100..=107 => {
                if self.menu == 0 {
                    self.selected = id as usize - 100;
                }
                self.menu = 0;
            }
            200..=223 => {
                let i = id as usize - 200;
                match self.menu {
                    10 => self.fighter = i,
                    11 => self.metric = i,
                    12 => self.period = i,
                    _ => return,
                }
                self.menu = 0;
                self.selected = 0;
                self.page = 0;
            }
            _ => return,
        }
        if matches!(id, 1 | 2 | 4 | 6 | 7 | 108 | 200..=223) {
            self.request(cx, id == 108);
        }
        cx.view.delay(0., Handler { owner: cx.w, id: 500 });
    }
    fn resume(&mut self, cx: &mut Cx<'_>, id: u32) {
        if id == 500 {
            self.draw(cx);
        }
    }
}
