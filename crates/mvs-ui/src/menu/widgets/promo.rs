//! The promotions box of the home screen: UI_PromoTickerSmall and
//! UI_PromoTickerItemSmall; the large promotions modal its click opens (UI_PromoTickerLarge, from the Blueprint) and
//! the UI_PromoParent children it shows.

use std::any::Any;
use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};

use serde_json::Value;

use serde_json::json;

use super::common::{ModalBase, Quadrilateral, rgba};
use super::controls::bar_buttons::{P_ICON, P_ID, P_LABEL, P_TOOLTIP};
use super::controls::buttons::ButtonSecondary;
use super::controls::interactor::{FocusedCommon, InteractorState, batch_set_context, set_focused};
use super::controls::pips::PaginationPips;
use super::controls::{bind, find, prop_bool, prop_f64, prop_str, wd};
use super::modals::show_modal_generic;
use super::nav::live;
use super::section_bar::SectionBar;
use super::shop_cells::rarity_color;
use super::social::SocialPanel;
use crate::bundle::{Bundle, WData};
use crate::menu::controller::{Controller, Cx, Handler};
use crate::menu::manager::{Manager, Modal};
use crate::menu::scroll::{ScrollDestination, scroll_into_view};
use crate::menu::view::MenuView;
use crate::slate::{HAlign, Margin, Mid, VAlign, Vis, WidgetId};

/// What UI_PromoTickerItemSmall and UI_PromoTickerLarge read of a Promotion (the struct's other fields, the purchase,
/// action and deep link data, are none in every promotion of the port: their buttons stay hidden).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Promotion {
    pub slug: String,
    /// A UI_PromoParent child class by name ("" = none: the hydra look, its title, description and pictures).
    pub pre_determined_widget: String,
    pub title_small: String,
    pub title: String,
    pub description: String,
    /// The pictures the build downloads by URL; the port's own promotions name a picture of the port's own instead
    /// (`mvs_render::port_pictures`, `mvs_render::map_pictures::NEWS_HOLIDAYS`).
    pub small_image_url: String,
    pub large_image_url: String,
    /// (the port's own) A news page of the port's own: `pre_determined_widget` is its page class, filled with the
    /// port's words and pictures (`NewsPage::fill`); its card on the box is drawn as one without a class (its
    /// `title_small` and `small_image_url`), not from the class's defaults.
    pub page: Option<NewsPage>,
}

/// (the port's own) The port's own news pages, each drawn on one of the build's hand-made promotion pages: its class's
/// layout (tag, headline, lines, text, tile) and entrance with the port's words and pictures in, the build's art
/// hidden.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NewsPage {
    /// The stages' holiday decorations, on UI_Promo_Cromulons: the decorated stage behind it all.
    Holidays,
    /// The mods the launcher adds, on UI_Promo_BatmanDay: the launcher's Mods page on its tile.
    Mods,
}

/// (the port's own) The mods page's tile, the launcher's Mods page at its own shape (its picture's size), in the
/// page's units.
const MODS_TILE: [f64; 2] = [1200.0, 675.0];
/// (the port's own) The holidays page's note: its margin from the page's foot, over the slanted band.
const HOLIDAYS_NOTE_BOTTOM: f64 = 170.0;
/// (the port's own) The mods tile's margin from the page's left and bottom, its turn in degrees and its trim (the
/// FestiVersus tiles' blue, linear).
const MODS_TILE_PAD: Margin = Margin { l: 80.0, t: 0.0, r: 0.0, b: 60.0 };
const MODS_TILE_ANGLE: f64 = -3.0;
const MODS_TRIM: [f64; 4] = [0.0, 0.25, 1.0, 1.0];
/// (the port's own) The mods page under its halftone, in the place of Batman's art: the launcher's night blue (linear).
const MODS_PAGE: [f64; 4] = [0.004, 0.007, 0.04, 1.0];

impl NewsPage {
    pub fn class(self) -> &'static str {
        match self {
            NewsPage::Holidays => "UI_Promo_Cromulons",
            NewsPage::Mods => "UI_Promo_BatmanDay",
        }
    }

    /// The port's words and pictures into `page`, a widget of `class()`, made once per modal.
    fn fill(self, cx: &mut Cx<'_>, page: WidgetId) {
        use crate::menu::custom_text as t;
        let at = |cx: &Cx<'_>, n: &str| cx.view.tree().find_in(page, n);
        let text = |cx: &mut Cx<'_>, n: &str, s: &str| {
            let w = at(cx, n);
            wd(cx, w).text = s.to_string();
        };
        let hide = |cx: &mut Cx<'_>, names: &[&str]| {
            for n in names {
                let w = at(cx, n);
                wd(cx, w).vis = Vis::Collapsed;
            }
        };
        let picture = |cx: &mut Cx<'_>, n: &str, tex: &str, [w, h]: [f64; 2]| {
            let i = at(cx, n);
            let x = wd(cx, i);
            x.tex = Some(tex.to_string());
            x.mid = None;
            [x.brush_w, x.brush_h] = [w, h];
        };
        match self {
            NewsPage::Holidays => {
                // the Cromulons' heads, the desert's mountains and stage, the tag's timer icon
                let art = ["CromulonHeadSmall_1", "CromulonHeadSmall_2", "CromulonHeadSmall_3", "CromulonHead"];
                hide(cx, &art);
                hide(cx, &["ScaleBox_3", "Stage", "Image_231"]);
                // the challenge's two yellow lines under the headline (Hidden: the headline keeps its size)
                let lines = at(cx, "HorizontalBox_2");
                wd(cx, lines).vis = Vis::Hidden;
                // the decorated stage over the whole page, in the place of the sky's colour and picture
                hide(cx, &["ScaleBox_2"]);
                picture(cx, "BackingColor", mvs_render::map_pictures::NEWS_HOLIDAYS, NEWS_PICTURE);
                let b = at(cx, "BackingColor");
                let x = wd(cx, b);
                (x.color, x.brush_tint) = ([1.0; 4], [1.0; 4]);
                text(cx, "ItemTypeLabel", t::NEWS_HOLIDAYS_TAG);
                text(cx, "Header", t::NEWS_HOLIDAYS_HEADLINE);
                text(cx, "RichTextBlock_328", t::NEWS_HOLIDAYS_NOTE);
                // the text made a note at the page's foot, over the stage
                let note = at(cx, "RichTextBlock_328");
                let x = wd(cx, note);
                x.v_align = VAlign::Bottom;
                x.pad = Margin { t: 0.0, b: HOLIDAYS_NOTE_BOTTOM, ..x.pad };
            }
            NewsPage::Mods => {
                picture(cx, "Icon", mvs_render::port_pictures::NEWS_MODS, NEWS_PICTURE);
                let size = at(cx, "SizeBox_1");
                let x = wd(cx, size);
                [x.w_override, x.h_override] = MODS_TILE;
                // the tile with its name out of the text's column, on the page's left, a little turned
                let (tile, root) = (at(cx, "CapedCrusader"), at(cx, "Overlay_1"));
                let t = cx.view.tree_mut();
                t.remove(tile);
                t.insert(root, tile, None);
                let x = wd(cx, tile);
                (x.h_align, x.v_align) = (HAlign::Left, VAlign::Center);
                x.pad = MODS_TILE_PAD;
                x.transform.angle = MODS_TILE_ANGLE;
                x.transform.pivot = [0.5, 0.5];
                let trim = at(cx, "QuadTypeSlant");
                cx.visit::<Quadrilateral, _>(trim, |q, cx| q.update_color(cx, MODS_TRIM));
                // the text's column across from the tile, and the halftone night blue where Batman's art was
                let column = at(cx, "VerticalBox_1");
                let x = wd(cx, column);
                x.v_align = VAlign::Center;
                x.pad = Margin { t: 0.0, b: MODS_TILE_PAD.b, ..x.pad };
                let bg = at(cx, "Image_115");
                let x = wd(cx, bg);
                (x.tex, x.mid, x.color) = (None, None, MODS_PAGE);
                text(cx, "titleLabel", t::NEWS_MODS_TILE);
                text(cx, "TextBlock", t::NEWS_MODS_HEADLINE);
                text(cx, "TextBlock_101", t::NEWS_MODS_LINE);
                text(cx, "TextBlock_2", t::NEWS_MODS_NOTE);
            }
        }
    }
}

/// The part of the page's width one thumbnail covers: the box's sizeContainer, 500 of the 1920 wide layout (the mip
/// a hold loads before any draw).
pub const PROMO_TILE: f64 = 500.0 / 1920.0;

/// The menu bundle's promotion class `cls`: its class defaults' Title and Thumbnail (a soft texture of the bundle).
fn promo_widget<'a>(b: &'a Bundle, cls: &str) -> Option<(&'a str, &'a str)> {
    let w = b.menu.as_ref()?.promo_widgets.get(cls)?;
    Some((w.get("title")?.as_str()?, w.get("thumbnail")?.as_str()?))
}

/// (the port's own) The thumbnails the main menu's promotions box draws (a promotion's PreDeterminedWidget class's
/// Thumbnail, else its small image). Held before the main menu's first frame.
pub fn promo_pictures(b: &Bundle) -> Vec<String> {
    local_promotions(b)
        .iter()
        .filter_map(|p| match promo_widget(b, &p.pre_determined_widget).filter(|_| p.page.is_none()) {
            Some((_, t)) => Some(t.to_string()),
            None => (!p.small_image_url.is_empty()).then(|| p.small_image_url.clone()),
        })
        .collect()
}

/// (the port's own) The holidays' card's picture on the box, and the one its page draws until its own
/// (`map_pictures::NEWS_HOLIDAYS`, made on the player's machine) is there: the build's holiday promotion's thumbnail
/// (UI_Promo_Winter2022's).
pub fn holidays_base_picture(b: &Bundle) -> Option<String> {
    let p = bundle_promotions(b).into_iter().find(|p| p.slug == "festiversus")?;
    promo_widget(b, &p.pre_determined_widget).map(|(_, t)| t.to_string())
}

/// (the port's own) The promotions the ticker shows, the port's own news standing in for the backend's (the build
/// waits for ClientHydraManager's PromotionsManager and its GetCachedPromotions, which never come without the
/// backend): the holidays (the stages' Christmas decorations, and where they are turned off) and the mods the
/// launcher adds, each on a page of the build's (`NewsPage`). Their cards on the box draw build pictures
/// (`holidays_base_picture`, `MODS_CARD`). The build's own UI_PromoParent children (`bundle_promotions`) are not
/// shown.
pub fn local_promotions(b: &Bundle) -> Vec<Promotion> {
    use crate::menu::custom_text as t;
    let news = |slug: &str, title: &str, card: &str, page: NewsPage| Promotion {
        slug: slug.to_string(),
        pre_determined_widget: page.class().to_string(),
        title_small: title.to_string(),
        title: title.to_string(),
        small_image_url: card.to_string(),
        page: Some(page),
        ..Promotion::default()
    };
    let holiday_card = holidays_base_picture(b).unwrap_or_default();
    vec![
        news("holidays", t::NEWS_HOLIDAYS_TITLE, &holiday_card, NewsPage::Holidays),
        news("mods", t::NEWS_MODS_TITLE, MODS_CARD, NewsPage::Mods),
    ]
}

/// (the port's own) The mods' card on the box: the build's maintenance promotion's thumbnail, a wrench on a gear.
pub const MODS_CARD: &str =
    "/Game/Panda_Main/UI/MainMenu/PromoTicker/Maintenance_Promo_Thumbnails.Maintenance_Promo_Thumbnails";

/// Every promotion of the menu bundle.
pub fn bundle_promotions(b: &Bundle) -> Vec<Promotion> {
    let Some(Value::Array(list)) = b.menu.as_ref().map(|m| &m.promotions) else { return Vec::new() };
    list.iter()
        .map(|p| Promotion {
            slug: p.get("slug").and_then(Value::as_str).unwrap_or_default().to_string(),
            pre_determined_widget: p.get("widget").and_then(Value::as_str).unwrap_or_default().to_string(),
            ..Promotion::default()
        })
        .collect()
}

fn warn_once(key: &str, what: &str) {
    static W: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    let mut w = W.get_or_init(|| Mutex::new(HashSet::new())).lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if w.insert(key.to_string()) {
        eprintln!("menu: {what}");
    }
}

/// A node of a class's tree in the bundle by name.
fn tree_node<'a>(n: &'a WData, name: &str) -> Option<&'a WData> {
    if n.n == name {
        return Some(n);
    }
    n.c.iter().find_map(|c| tree_node(c, name))
}

// ---------- UI_PromoTickerSmall ----------

const H_PAGE: u32 = 1;
const H_CLICK: u32 = 2;
const H_SWITCH_PAGE: u32 = 3;

/// UI_PromoTickerSmall.
#[derive(Debug)]
pub struct PromoTickerSmall {
    promotions: Vec<Promotion>,
    last_scale: f64,
    /// (the port's own, for the checks) The child index of the last ScrollWidgetIntoView.
    pub scrolled_to: i32,
}

impl PromoTickerSmall {
    pub fn make(_cx: &mut Cx<'_>) -> Box<dyn Controller> {
        Box::new(PromoTickerSmall { promotions: Vec::new(), last_scale: -1.0, scrolled_to: -1 })
    }

    /// Populate(Promotions) @3020: Promotions, scrollContainer cleared (the designer's placeholders go), per
    /// promotion a UI_PromoTickerItemSmall with Init(promotion, (sizeContainer.WidthOverride, HeightOverride)) added
    /// to scrollContainer, its slot centred both ways; then UI_PaginationPips.Init(count, 0) @3938 and the pips
    /// SelfHitTestInvisible with more than one, else Hidden (@4081). The items' ImageFailedEvent (-> OnImageFailed,
    /// which reloads the promotions) is not bound: no image is downloaded in the port.
    pub fn populate(&mut self, cx: &mut Cx<'_>, promotions: Vec<Promotion>) {
        let sc = find(cx, "scrollContainer");
        for c in cx.view.tree().widget(sc).children.clone() {
            MenuView::discard(cx, c);
        }
        // the SizeBox's WidthOverride / HeightOverride properties (500, 275; only the width's override is on, which
        // the read does not look at): nothing writes them at run time, so the class's tree has them
        let dims =
            cx.view.bundle.widgets.get("UI_PromoTickerSmall").and_then(|c| tree_node(&c.root, "sizeContainer")).map_or(
                [0.0, 0.0],
                |n| {
                    let f = |k| n.p.get(k).and_then(Value::as_f64).unwrap_or(0.0);
                    [f("WidthOverride"), f("HeightOverride")]
                },
            );
        for p in &promotions {
            let w = MenuView::create(cx, "UI_PromoTickerItemSmall");
            cx.visit::<PromoTickerItemSmall, _>(w, |i, cx| i.init(cx, p.clone(), dims));
            MenuView::add_child(cx, sc, w, None);
            // SetHorizontalAlignment(2) / SetVerticalAlignment(2)
            let x = wd(cx, w);
            x.h_align = HAlign::Center;
            x.v_align = VAlign::Center;
        }
        let n = promotions.len() as i32;
        self.promotions = promotions;
        let pips = find(cx, "UI_PaginationPips");
        cx.visit::<PaginationPips, _>(pips, |p, cx| p.init(cx, n, 0));
        wd(cx, pips).vis = if n > 1 { Vis::SelfHitTestInvisible } else { Vis::Hidden };
    }

    /// CanPaginate?: no modal active, no dialog active, and FindOrCreateSocialPanel(false) (the newest
    /// UI_SocialPanel seen) not open.
    fn can_paginate(cx: &mut Cx<'_>) -> bool {
        if Manager::is_modal_active(cx.view) || Manager::is_dialog_active(cx.view) {
            return false;
        }
        let social = live(cx, "UI_SocialPanel").into_iter().rev().find(|&w| cx.view.visible_in_hierarchy(w));
        !social.is_some_and(|s| cx.visit::<SocialPanel, _>(s, |p, cx| p.is_open(cx)).unwrap_or(false))
    }

    /// UpdateContext @2745: BatchSetContext([UI_Interactor]), then the pips' UpdateContext (the home screen's
    /// Update Context calls it).
    pub fn update_context(&mut self, cx: &mut Cx<'_>, ctx: &str) {
        let i = find(cx, "UI_Interactor");
        batch_set_context(cx, &[i], ctx);
        let pips = find(cx, "UI_PaginationPips");
        pips_context(cx, pips, ctx);
    }
}

/// The pips' UpdateContext, run when the pips' own call returns if they are busy: a page change (the pips'
/// PageChanged) reaches the tickers' UpdateAppearance -> UpdateContext inside the pips' call, where the build's
/// graph calls them again at once (a re-entrant call the port's controllers do not take; same context string).
fn pips_context(cx: &mut Cx<'_>, pips: WidgetId, ctx: &str) {
    let ctx = ctx.to_string();
    cx.run(
        pips,
        Box::new(move |c, cx| {
            let any: &mut dyn Any = c;
            if let Some(p) = any.downcast_mut::<PaginationPips>() {
                p.update_context(cx, &ctx);
            }
        }),
    );
}

impl Controller for PromoTickerSmall {
    /// OnInitialized @2869: the focused common's interactor, then @1839 the wait for ClientHydraManager, its
    /// PromotionsManager and the PGI auth handler's resources (Delay 0 / 0.1 at a time), the delegates bound
    /// (@574-1017: the manager's OnRequestSwitchPage among them) and Populate(GetCachedPromotions) @1305 when it has
    /// any, else ReloadPromotions (LoadPromotionsFromGlobalConfig / GlobalMessages). The port binds the delegates and
    /// populates from the local list at once (local_promotions). The pips' PageChanged and the interactor's OnClick
    /// are component bound events.
    fn on_initialized(&mut self, cx: &mut Cx<'_>) {
        let me = cx.w;
        let (fc, i) = (find(cx, "UI_FocusedCommon"), find(cx, "UI_Interactor"));
        cx.visit::<FocusedCommon, _>(fc, |f, cx| f.set_interactor(cx, i));
        let pips = find(cx, "UI_PaginationPips");
        cx.visit::<PaginationPips, _>(pips, |p, _| p.on_page_changed.add(Handler { owner: me, id: H_PAGE }));
        bind(cx, i, |s: &mut InteractorState| &mut s.on_click, H_CLICK);
        cx.view.manager.on_request_switch_page.add(Handler { owner: me, id: H_SWITCH_PAGE });
        let list = local_promotions(&cx.view.bundle);
        self.populate(cx, list);
    }

    fn destruct(&mut self, cx: &mut Cx<'_>) {
        let me = cx.w;
        cx.view.manager.on_request_switch_page.remove(Handler { owner: me, id: H_SWITCH_PAGE });
    }

    /// Tick @5422: timerBar's render scale (1 - UI_PaginationPips.AutoTimePercentage, 1). Written only when it
    /// changes.
    fn tick(&mut self, cx: &mut Cx<'_>, _dt: f64) {
        let pips = find(cx, "UI_PaginationPips");
        let Some(p) = cx.visit::<PaginationPips, _>(pips, |p, cx| p.auto_time_percentage(cx)) else { return };
        let s = 1.0 - p;
        if s == self.last_scale {
            return;
        }
        self.last_scale = s;
        let bar = find(cx, "timerBar");
        wd(cx, bar).transform.scale[0] = s;
    }

    fn handle(&mut self, cx: &mut Cx<'_>, id: u32, arg: &dyn Any) {
        match id {
            // the pips' PageChanged(Page Index) @2919: scrollContainer.ScrollWidgetIntoView(GetChildAt(index),
            // animated, EDescendantScrollDestination 0 = IntoView, padding 0). GetChildAt out of range is None:
            // nothing scrolls.
            H_PAGE => {
                let Some(&index) = arg.downcast_ref::<i32>() else { return };
                let sc = find(cx, "scrollContainer");
                let Some(&child) = usize::try_from(index).ok().and_then(|i| cx.view.tree().widget(sc).children.get(i))
                else {
                    return;
                };
                self.scrolled_to = index;
                scroll_into_view(cx.view.tree_mut(), sc, child, true, ScrollDestination::IntoView, 0.0);
            }
            // the interactor's OnClick @4776: with promotions, ShowLargePromoAtIndex(the pips' Active Index) @4925:
            // a valid index opens UI_PromoTickerLarge as a generic modal (promoTicker, DismissOthers false) @4995 and
            // Inits it with the list and the index @5236
            H_CLICK => {
                let pips = find(cx, "UI_PaginationPips");
                let i = cx.visit::<PaginationPips, _>(pips, |p, _| p.active_index).unwrap_or(-1);
                if i < 0 || i as usize >= self.promotions.len() {
                    return;
                }
                let Some(m) = show_modal_generic(cx, false, "UI_PromoTickerLarge", "promoTicker", "") else { return };
                let list = self.promotions.clone();
                cx.visit::<PromoTickerLarge, _>(m, |l, cx| l.init(cx, list, i));
            }
            // OnRequestSwitchPage(Direction, Player Index) @5343: CanPaginate? then the pips' IncrementPage(Direction)
            H_SWITCH_PAGE => {
                let Some(&(_, direction)) = arg.downcast_ref::<(i32, i32)>() else { return };
                if Self::can_paginate(cx) {
                    let pips = find(cx, "UI_PaginationPips");
                    cx.visit::<PaginationPips, _>(pips, |p, cx| p.increment_page(cx, direction));
                }
            }
            _ => {}
        }
    }
}

// ---------- UI_PromoTickerItemSmall ----------

/// UI_PromoTickerItemSmall.
#[derive(Debug, Default)]
pub struct PromoTickerItemSmall {
    promotion: Promotion,
}

impl PromoTickerItemSmall {
    pub fn make(_cx: &mut Cx<'_>) -> Box<dyn Controller> {
        Box::new(PromoTickerItemSmall::default())
    }

    /// Init(Promotion, Dimensions) @135: Promotion, UpdateAppearance, sizeContainer's width and height overrides.
    pub fn init(&mut self, cx: &mut Cx<'_>, p: Promotion, dims: [f64; 2]) {
        self.promotion = p;
        self.update_appearance(cx);
        let s = find(cx, "sizeContainer");
        let s = wd(cx, s);
        s.w_override = dims[0];
        s.h_override = dims[1];
    }

    /// UpdateAppearance @333: with a PreDeterminedWidget, the image's loading look and LoadAssetClass of it (->
    /// OnLoaded @978); else the title from TitleSmall, the loading look and DownloadImage(SmallImageUrl) (@500) ->
    /// OnSuccess @54: thumbnail.SetBrushFromTextureDynamic(its texture, false), the loading look off. A class that is
    /// not in the bundle's promo widgets is warned and stays loading (a class that does not load: the cast @1081
    /// fails). Port: the class loads at once (the thumbnail is asked for and drawn when the renderer has it).
    fn update_appearance(&mut self, cx: &mut Cx<'_>) {
        let cls = self.promotion.pre_determined_widget.clone();
        // (a page of the port's own: its card is its own, not its class's)
        if !cls.is_empty() && self.promotion.page.is_none() {
            Self::toggle_image_loading(cx, true);
            let b = cx.view.bundle.clone();
            let Some((title, thumb)) = promo_widget(&b, &cls) else {
                warn_once(
                    &format!("promo {cls}"),
                    &format!("promo item: {cls} is not in the menu bundle's promo widgets"),
                );
                return;
            };
            cx.view.load_texture(thumb);
            Self::on_loaded(cx, &b, title, thumb);
            return;
        }
        let t = self.promotion.title_small.clone();
        Self::update_title(cx, &t);
        Self::toggle_image_loading(cx, true);
        // Deviation: no download (no backend): the port's own promotions name a picture of the port's own, drawn
        // when the renderer has it.
        let url = self.promotion.small_image_url.clone();
        if url.is_empty() {
            return;
        }
        // (a build texture, as on_loaded draws a class's Thumbnail: asked for now, its size kept when it is not
        // square; else one of the port's own pictures, at its shape: the card shows the whole picture)
        let b = cx.view.bundle.clone();
        let info = b.textures.get(&url);
        if info.is_some() {
            cx.view.load_texture(&url);
        }
        let th = find(cx, "thumbnail");
        let x = wd(cx, th);
        x.tex = Some(info.map_or(url.as_str(), |t| t.entry()).to_string());
        x.mid = None;
        match info {
            Some(t) if t.w != t.h => [x.brush_w, x.brush_h] = [f64::from(t.w), f64::from(t.h)],
            Some(_) => {}
            None => [x.brush_w, x.brush_h] = NEWS_PICTURE,
        }
        Self::toggle_image_loading(cx, false);
    }

    /// OnLoaded @978: the class's object (SpawnObject, cast to UI_PromoParent): Update Title(its Title),
    /// thumbnail.SetBrushFromTexture(its Thumbnail, bMatchSize = SizeX != SizeY), the loading look off.
    fn on_loaded(cx: &mut Cx<'_>, b: &Bundle, title: &str, tex: &str) {
        Self::update_title(cx, title);
        let th = find(cx, "thumbnail");
        let info = b.textures.get(tex);
        let x = wd(cx, th);
        x.tex = Some(info.map_or(tex, |t| t.entry()).to_string());
        x.mid = None;
        if let Some(t) = info.filter(|t| t.w != t.h) {
            x.brush_w = f64::from(t.w);
            x.brush_h = f64::from(t.h);
        }
        Self::toggle_image_loading(cx, false);
    }

    /// ToggleImageLoading(Is Loading) @859: imageLoadingIndicator SelfHitTestInvisible / Hidden, thumbnail the
    /// other.
    fn toggle_image_loading(cx: &mut Cx<'_>, loading: bool) {
        let (on, off) = (Vis::SelfHitTestInvisible, Vis::Hidden);
        let i = find(cx, "imageLoadingIndicator");
        wd(cx, i).vis = if loading { on } else { off };
        let t = find(cx, "thumbnail");
        wd(cx, t).vis = if loading { off } else { on };
    }

    /// Update TItle @1475: titleLabel's text, Hidden when empty, else SelfHitTestInvisible.
    fn update_title(cx: &mut Cx<'_>, t: &str) {
        let l = find(cx, "titleLabel");
        let l = wd(cx, l);
        l.text = t.to_string();
        l.vis = if t.is_empty() { Vis::Hidden } else { Vis::SelfHitTestInvisible };
    }
}

impl Controller for PromoTickerItemSmall {}

// ---------- UI_PromoTickerLarge (the modal promoTicker) ----------

/// (the port's own) The size of the port's own news pictures (`mvs_render::map_pictures::NEWS_SIZE`, the Mods page's
/// shot).
const NEWS_PICTURE: [f64; 2] = [1600.0, 900.0];

const L_BACK: u32 = 1;
const L_BAR_CLICK: u32 = 2;
const L_PAGE: u32 = 3;
const R_POST_SHOW: u32 = 1;

/// UI_PromoTickerLarge (a UI_ModalBase child): the promotions' titles on a section bar (Collapsed in its tree), the
/// pips and the current promotion's PreDeterminedWidget in ContentPanel, or the hydra look of one without (its title,
/// description and large picture). The image downloader (PreConstruct @4479; the port's own promotions name their
/// pictures), the analytics (Record UIFlow Event) and the Purchase, Link and DeepLink buttons' clicks are not ported
/// (no promotion of the port has their data).
#[derive(Debug, Default)]
pub struct PromoTickerLarge {
    base: ModalBase,
    promotions: Vec<Promotion>,
    current: i32,
    updating: bool,
    /// WidgetMap: each PreDeterminedWidget class's widget, made once.
    widgets: Vec<(String, WidgetId)>,
    /// PreDeterminedWidgets: the widgets in ContentPanel.
    shown: Vec<WidgetId>,
    section_bar_params: Vec<Value>,
}

impl PromoTickerLarge {
    pub fn make(_cx: &mut Cx<'_>) -> Box<dyn Controller> {
        Box::<PromoTickerLarge>::default()
    }

    /// Init(Promotions, ActiveIndex) @1029: the list, UpdatingAppearance on, Current Index, then
    /// LoadAllSectionBarParams (its AllSectionBarParamsReady bound to OnAllSectionBarParamsReady @1094).
    pub fn init(&mut self, cx: &mut Cx<'_>, promotions: Vec<Promotion>, index: i32) {
        self.promotions = promotions;
        self.updating = true;
        self.current = index;
        self.load_all_section_bar_params(cx);
    }

    /// LoadAllSectionBarParams @4943: per promotion, with a PreDeterminedWidget, LoadAssetClass -> OnLoaded @5511:
    /// the class's widget made (Create), into WidgetMap, and a section bar button of its Title, the index as its ID
    /// (@5845-6045); else GetSectionBarParamFromPromo (its TitleSmall). Then AllSectionBarParamsReady @5432 ->
    /// OnAllSectionBarParamsReady @5461: the bar's Populate, SetCurrentIndex(Current Index) @4836, then @4176.
    // Deviation: the classes load at once (LoadAssetClass is a later frame in the build), so the modal's first
    // frame has them.
    fn load_all_section_bar_params(&mut self, cx: &mut Cx<'_>) {
        let b = cx.view.bundle.clone();
        for (i, p) in self.promotions.clone().iter().enumerate() {
            let cls = &p.pre_determined_widget;
            let label = if cls.is_empty() {
                p.title_small.clone()
            } else {
                // a class that is not a UI_PromoParent of the bundle: the cast @5692 fails and the loop stops there
                let Some((title, _)) = promo_widget(&b, cls).filter(|_| b.widgets.contains_key(cls.as_str())) else {
                    warn_once(&format!("promo {cls}"), &format!("promo ticker: {cls} is not in the menu bundle"));
                    return;
                };
                let w = MenuView::create(cx, cls);
                match self.widgets.iter_mut().find(|(k, _)| k == cls) {
                    Some(e) => e.1 = w,
                    None => self.widgets.push((cls.clone(), w)),
                }
                match p.page {
                    Some(page) => {
                        page.fill(cx, w);
                        p.title_small.clone()
                    }
                    None => title.to_string(),
                }
            };
            self.section_bar_params.push(json!({
                P_LABEL: { "CultureInvariantString": label },
                P_ICON: null,
                P_ID: i.to_string(),
                P_TOOLTIP: { "CultureInvariantString": null },
            }));
        }
        let bar = find(cx, "sectionBarPromos");
        let params = self.section_bar_params.clone();
        let current = self.current;
        cx.visit::<SectionBar, _>(bar, |s, cx| {
            s.populate(cx, Some(params));
            s.set_current_index(cx, current);
        });
        self.after_bar(cx);
    }

    /// @4176: UpdateAppearance, the pips' Init(promotion count, Current Index) (its PageChanged runs
    /// UpdateAppearance again, UpdatingAppearance being off by then), the pips SelfHitTestInvisible with more than
    /// one promotion, else Hidden (@4396), then UpdateContext(Context).
    fn after_bar(&mut self, cx: &mut Cx<'_>) {
        self.update_appearance(cx);
        let n = self.promotions.len() as i32;
        let pips = find(cx, "UI_PaginationPips");
        let current = self.current;
        cx.visit::<PaginationPips, _>(pips, |p, cx| p.init(cx, n, current));
        wd(cx, pips).vis = if n > 1 { Vis::SelfHitTestInvisible } else { Vis::Hidden };
        let ctx = self.base.context.clone();
        self.update_context(cx, &ctx);
    }

    /// UpdateAppearance @3004: RemoveAllPreDeterminedWidgets; the current promotion's widget from WidgetMap
    /// (HydraData Collapsed, the loading look on then off): into PreDeterminedWidgets and ContentPanel (its slot
    /// HAlign Fill @3654), Visible, UpdateContext(Context), and its PostShow("", null) when it is a modal
    /// (BPI_ModalInterface) @3980. Then UpdatingAppearance off (@4164).
    fn update_appearance(&mut self, cx: &mut Cx<'_>) {
        self.remove_all_pre_determined_widgets(cx);
        // (GetCurrentData of an index out of range: Array_Get's default Promotion, no widget)
        let p = usize::try_from(self.current).ok().and_then(|i| self.promotions.get(i)).cloned().unwrap_or_default();
        if p.pre_determined_widget.is_empty() {
            self.hydra_look(cx, &p);
            self.updating = false;
            return;
        }
        let hd = find(cx, "HydraData");
        wd(cx, hd).vis = Vis::Collapsed;
        Self::toggle_image_loading(cx, true);
        // (not in the map: LoadAssetClass -> @6331, which makes it and goes on at @3364; the map has every class
        // load_all_section_bar_params made)
        if let Some(&(_, w)) = self.widgets.iter().find(|(k, _)| *k == p.pre_determined_widget) {
            self.shown.push(w);
            Self::toggle_image_loading(cx, false);
            let panel = find(cx, "ContentPanel");
            MenuView::add_child(cx, panel, w, None);
            // Unverified: AddChildToOverlay's slot keeps UOverlaySlot's defaults (VAlign Top, no padding: the 4.26
            // source) but the HAlign @3654
            let x = wd(cx, w);
            x.h_align = HAlign::Fill;
            x.v_align = VAlign::Top;
            x.pad = Margin::default();
            x.vis = Vis::Visible;
            let ctx = self.base.context.clone();
            self.update_context(cx, &ctx);
            cx.visit_dyn(w, |c, cx| {
                if let Some(m) = c.as_modal() {
                    m.post_show(cx, "", "");
                }
            });
        }
        self.updating = false;
    }

    /// A promotion without a PreDeterminedWidget (@4121, then @2527 -> @1558): HydraData Visible, titleLabel and
    /// descriptionLabel its Title and Description; Btn_Purchase, Btn_Link and Btn_DeepLink Hidden (it has no purchase,
    /// action or deep link data: Conditional Visibility's false); the loading look on and the Image Downloader's
    /// GetImage(LargeImageUrl) -> OnImageReady @4700: promoImage.SetBrushFromTextureDynamic(its texture, false) when
    /// it is still the current promotion's, the loading look off and ImageLoadedAnim; then ChangeAnim (@2227).
    // Deviation: no download (no backend): a promotion of the hydra look names a picture, there at once (drawn when
    // the renderer has it). The port shows none: its own news has pages (`NewsPage`).
    fn hydra_look(&mut self, cx: &mut Cx<'_>, p: &Promotion) {
        let hd = find(cx, "HydraData");
        wd(cx, hd).vis = Vis::Visible;
        for (n, t) in [("titleLabel", &p.title), ("descriptionLabel", &p.description)] {
            let l = find(cx, n);
            wd(cx, l).text = t.clone();
        }
        for n in ["Btn_Purchase", "Btn_Link", "Btn_DeepLink"] {
            let b = find(cx, n);
            wd(cx, b).vis = Vis::Hidden;
        }
        Self::toggle_image_loading(cx, true);
        let me = cx.w;
        if !p.large_image_url.is_empty() {
            let img = find(cx, "promoImage");
            let x = wd(cx, img);
            x.tex = Some(p.large_image_url.clone());
            x.mid = None;
            Self::toggle_image_loading(cx, false);
            cx.view.play(me, "ImageLoadedAnim", false, 1.0);
        }
        cx.view.play(me, "ChangeAnim", false, 1.0);
    }

    /// RemoveAllPreDeterminedWidgets: from the last, each Collapsed, its RequestDismiss("", false) when it is a
    /// modal, RemoveFromParent; the list cleared.
    fn remove_all_pre_determined_widgets(&mut self, cx: &mut Cx<'_>) {
        for w in std::mem::take(&mut self.shown).into_iter().rev() {
            wd(cx, w).vis = Vis::Collapsed;
            cx.visit_dyn(w, |c, cx| {
                if let Some(m) = c.as_modal() {
                    m.request_dismiss(cx, "", false);
                }
            });
            MenuView::remove_child(cx, w);
        }
    }

    /// ToggleImageLoading(Is Loading) @2757: imageLoadingIndicator SelfHitTestInvisible / Hidden, promoImage the
    /// other.
    fn toggle_image_loading(cx: &mut Cx<'_>, loading: bool) {
        let (on, off) = (Vis::SelfHitTestInvisible, Vis::Hidden);
        let i = find(cx, "imageLoadingIndicator");
        wd(cx, i).vis = if loading { on } else { off };
        let p = find(cx, "promoImage");
        wd(cx, p).vis = if loading { off } else { on };
    }

    /// UpdateContext(Context) @187: Context; BatchSetContext(GetInteractors: buttonBack's, Btn_Link's,
    /// Btn_Purchase's and Btn_DeepLink's interactors and nullTarget), the bar's UpdateContext(Context, 0), the
    /// pips' UpdateContext, and each shown widget's UpdatePromoContext (UI_PromoParent: its Promo Context, which
    /// nothing of the ported classes reads).
    fn update_context(&mut self, cx: &mut Cx<'_>, ctx: &str) {
        self.base.context = ctx.to_string();
        let mut list: Vec<WidgetId> = ["buttonBack", "Btn_Link", "Btn_Purchase", "Btn_DeepLink"]
            .iter()
            .map(|n| {
                let b = find(cx, n);
                cx.view.tree().find_in(b, "UI_Interactor")
            })
            .collect();
        list.push(find(cx, "nullTarget"));
        batch_set_context(cx, &list, ctx);
        let bar = find(cx, "sectionBarPromos");
        cx.visit::<SectionBar, _>(bar, |s, cx| s.update_context(cx, ctx, Some(0)));
        let pips = find(cx, "UI_PaginationPips");
        pips_context(cx, pips, ctx);
    }
}

impl Modal for PromoTickerLarge {
    fn pre_show(&mut self, cx: &mut Cx<'_>, id: &str) {
        self.base.pre_show(cx, id);
    }

    /// PostShow @53: UpdateContext(NewGuid), then Delay 0.2 -> nullTarget.SetFocused(false) @15.
    fn post_show(&mut self, cx: &mut Cx<'_>, _instructions: &str, _extra_data: &str) {
        let g = cx.view.manager.new_guid();
        self.update_context(cx, &g);
        cx.view.delay(0.2, Handler { owner: cx.w, id: R_POST_SHOW });
    }

    fn pre_dismiss(&mut self, _cx: &mut Cx<'_>) {}

    fn post_dismiss(&mut self, _cx: &mut Cx<'_>) {}

    /// RequestDismiss @826: DismissModal(Modal ID) (the analytics' Record UIFlow Dismissal Event is not ported).
    fn request_dismiss(&mut self, cx: &mut Cx<'_>, reason: &str, from_cancel: bool) {
        self.base.request_dismiss(cx, reason, from_cancel);
    }

    fn get_modal_context(&self) -> String {
        self.base.get_modal_context()
    }
}

impl Controller for PromoTickerLarge {
    fn as_modal(&mut self) -> Option<&mut dyn Modal> {
        Some(self)
    }

    /// The component bound events: buttonBack's OnClick, the bar's OnClick and the pips' PageChanged (buttonBack's
    /// OnFocus @6330 does nothing).
    fn on_initialized(&mut self, cx: &mut Cx<'_>) {
        let me = cx.w;
        let back = find(cx, "buttonBack");
        cx.visit::<ButtonSecondary, _>(back, |b, _| b.on_click.add(Handler { owner: me, id: L_BACK }));
        let bar = find(cx, "sectionBarPromos");
        cx.visit::<SectionBar, _>(bar, |s, _| s.on_click.add(Handler { owner: me, id: L_BAR_CLICK }));
        let pips = find(cx, "UI_PaginationPips");
        cx.visit::<PaginationPips, _>(pips, |p, _| p.on_page_changed.add(Handler { owner: me, id: L_PAGE }));
    }

    /// Destruct @4886: RemoveAllPreDeterminedWidgets, WidgetMap cleared.
    fn destruct(&mut self, cx: &mut Cx<'_>) {
        self.remove_all_pre_determined_widgets(cx);
        self.widgets.clear();
    }

    fn resume(&mut self, cx: &mut Cx<'_>, id: u32) {
        if id == R_POST_SHOW {
            let n = find(cx, "nullTarget");
            set_focused(cx, n, false);
        }
    }

    fn handle(&mut self, cx: &mut Cx<'_>, id: u32, arg: &dyn Any) {
        match id {
            // buttonBack's OnClick @2876: RemoveAllPreDeterminedWidgets, RequestDismiss("", false), WidgetMap
            // cleared, ui_menu_global_click_close
            L_BACK => {
                self.remove_all_pre_determined_widgets(cx);
                self.request_dismiss(cx, "", false);
                self.widgets.clear();
                cx.post("ui_menu_global_click_close");
            }
            // the bar's OnClick(Index) @1326 and the pips' PageChanged(Page Index) @6283: while UpdatingAppearance
            // nothing, else Current Index and UpdateAppearance
            L_BAR_CLICK => {
                let Some(&(index, _)) = arg.downcast_ref::<(i32, String)>() else { return };
                if !self.updating {
                    self.current = index;
                    self.update_appearance(cx);
                }
            }
            L_PAGE => {
                let Some(&index) = arg.downcast_ref::<i32>() else { return };
                if !self.updating {
                    self.current = index;
                    self.update_appearance(cx);
                }
            }
            _ => {}
        }
    }
}

// ---------- UI_PromoParent's children ----------

/// The PreDeterminedWidget classes of the port's promotions (UI_PromoParent children). UI_Promo_Cromulons and
/// UI_Promo_BatmanDay implement BPI_ModalInterface: PostShow plays AnimIn (at 1.5 and 1.0, @86) and RequestDismiss
/// -> Exit -> DismissModal(Modal ID) (@157), which no PreShow of the large ticker has set: no modal of an empty ID,
/// nothing. UI_ScoobyMansionEventPromo_Shaggy is no modal: its Construct plays AnimIn at 1.0 (@10).
#[derive(Debug, Default)]
pub struct PromoParent {
    base: ModalBase,
    /// PostShow's AnimIn speed (a modal), else None.
    post_show_speed: Option<f64>,
}

impl PromoParent {
    pub fn make_cromulons(_cx: &mut Cx<'_>) -> Box<dyn Controller> {
        Box::new(PromoParent { post_show_speed: Some(1.5), ..PromoParent::default() })
    }

    pub fn make_batman_day(_cx: &mut Cx<'_>) -> Box<dyn Controller> {
        Box::new(PromoParent { post_show_speed: Some(1.0), ..PromoParent::default() })
    }

    pub fn make_shaggy(_cx: &mut Cx<'_>) -> Box<dyn Controller> {
        Box::<PromoParent>::default()
    }
}

impl Modal for PromoParent {
    fn pre_show(&mut self, cx: &mut Cx<'_>, id: &str) {
        self.base.pre_show(cx, id);
    }

    fn post_show(&mut self, cx: &mut Cx<'_>, _instructions: &str, _extra_data: &str) {
        if let Some(speed) = self.post_show_speed {
            let me = cx.w;
            cx.view.play(me, "AnimIn", false, speed);
        }
    }

    fn pre_dismiss(&mut self, _cx: &mut Cx<'_>) {}

    fn post_dismiss(&mut self, _cx: &mut Cx<'_>) {}

    fn request_dismiss(&mut self, cx: &mut Cx<'_>, reason: &str, from_cancel: bool) {
        self.base.request_dismiss(cx, reason, from_cancel);
    }

    fn get_modal_context(&self) -> String {
        self.base.get_modal_context()
    }
}

impl Controller for PromoParent {
    fn as_modal(&mut self) -> Option<&mut dyn Modal> {
        if self.post_show_speed.is_some() { Some(self) } else { None }
    }

    fn construct(&mut self, cx: &mut Cx<'_>) {
        if self.post_show_speed.is_none() {
            let me = cx.w;
            cx.view.play(me, "AnimIn", false, 1.0);
        }
    }
}

// ---------- UI_Promo_Winter2022 ----------

/// UI_Promo_Winter2022, the Festiversus page: PostShow plays AnimIn and the two staggered entrances (@562-820).
/// RequestDismiss is `PromoParent`'s.
// Deviation: the date line, the Holiday Cookie Shop's text and its button, which PostShow focuses and whose click
// opens UI_Event002_Shop, are hidden (the port has neither the event's shop nor its cookies); so is each tile's
// unlock icon, the cookie price tag.
#[derive(Debug, Default)]
pub struct PromoWinter {
    base: PromoParent,
}

impl PromoWinter {
    pub fn make(_cx: &mut Cx<'_>) -> Box<dyn Controller> {
        Box::new(PromoWinter { base: PromoParent { post_show_speed: Some(1.0), ..PromoParent::default() } })
    }
}

impl Modal for PromoWinter {
    fn pre_show(&mut self, cx: &mut Cx<'_>, id: &str) {
        self.base.pre_show(cx, id);
    }

    fn post_show(&mut self, cx: &mut Cx<'_>, instructions: &str, extra_data: &str) {
        self.base.post_show(cx, instructions, extra_data);
        // (UI_StaggerEnter_Main moves the hidden text and button alone)
        let me = cx.w;
        let s = find(cx, "UI_StaggerEnter_Rewards");
        cx.visit::<StaggerEnter, _>(s, |s, cx| s.play(cx, me, 1.0));
    }

    fn pre_dismiss(&mut self, cx: &mut Cx<'_>) {
        self.base.pre_dismiss(cx);
    }

    fn post_dismiss(&mut self, cx: &mut Cx<'_>) {
        self.base.post_dismiss(cx);
    }

    fn request_dismiss(&mut self, cx: &mut Cx<'_>, reason: &str, from_cancel: bool) {
        self.base.request_dismiss(cx, reason, from_cancel);
    }

    fn get_modal_context(&self) -> String {
        self.base.get_modal_context()
    }
}

impl Controller for PromoWinter {
    fn as_modal(&mut self) -> Option<&mut dyn Modal> {
        Some(self)
    }

    fn on_initialized(&mut self, cx: &mut Cx<'_>) {
        for n in ["Border_0", "descriptionContainer", "UI_ButtonMain"] {
            let w = find(cx, n);
            wd(cx, w).vis = Vis::Collapsed;
        }
    }
}

// ---------- UI_PromoEventItem ----------

/// UI_PromoEventItem: a promotion page's tile.
#[derive(Debug)]
pub struct PromoEventItem;

impl PromoEventItem {
    pub fn make(_cx: &mut Cx<'_>) -> Box<dyn Controller> {
        Box::new(PromoEventItem)
    }
}

impl Controller for PromoEventItem {
    /// PreConstruct @15-1630. The instances the port shows set no Associated Asset, Type, Cost Amount or Asset
    /// Texture: the title is Title, labelType and costContainer are Collapsed, the picture is the Asset Icon.
    fn pre_construct(&mut self, cx: &mut Cx<'_>) {
        let p = cx.view.tree().props(cx.w).clone();
        let color = |k: &str| p.get(k).map(rgba).unwrap_or_default();
        let bg = find(cx, "imageBackground");
        wd(cx, bg).color = color("Background Color");
        let trim = if prop_bool(cx, "Trim Color From Rarity") {
            rarity_color(prop_str(cx, "Rarity").rsplit("::").next().unwrap_or_default())
        } else {
            color("Custom Trim Color")
        };
        let slant = find(cx, "quadSlant");
        cx.visit::<Quadrilateral, _>(slant, |q, cx| q.update_color(cx, trim));
        let unlock = find(cx, "ClaimableIndicator_4");
        wd(cx, unlock).vis = Vis::Collapsed;
        let title = super::common::text(p.get("Title"));
        let label = find(cx, "labelTitle");
        let x = wd(cx, label);
        x.text = title;
        x.color = p.get("titleColor").and_then(|c| c.get("SpecifiedColor")).map(rgba).unwrap_or([1.0; 4]);
        let title_bg = find(cx, "titleBG");
        wd(cx, title_bg).color = color("titleBGColor");
        let square = prop_bool(cx, "Is Square");
        let size = find(cx, "sizeContainer");
        wd(cx, size).h_override = if square { 330.0 } else { 240.0 };
        let holder = find(cx, "titleContainer");
        wd(cx, holder).transform.translation = [0.0, if square { 345.0 } else { 255.0 }];
        for n in ["costContainer", "labelType"] {
            let w = find(cx, n);
            wd(cx, w).vis = Vis::Collapsed;
        }
        let icon = prop_str(cx, "Asset Icon");
        let Some(path) = cx.view.bundle.material_path(&icon).map(str::to_string) else {
            warn_once(&format!("promo icon {icon}"), &format!("promo tile: {icon} is not in the menu bundle"));
            return;
        };
        let image = find(cx, "imageIcon");
        let x = wd(cx, image);
        x.mid = Some(Mid::of(&path));
        x.tex = Some(path);
    }
}

// ---------- UI_StaggerEnter ----------

/// UI_StaggerEnter: its Widgets come in one after the other, each fading in from OffsetAdd over Enter Time, Stagger
/// Delay after the last (no Reverse, ScaleAdd or Auto Play: nothing the port shows uses them).
#[derive(Debug, Default)]
pub struct StaggerEnter {
    widgets: Vec<(WidgetId, [f64; 2])>,
    /// The time since Play, and its Speed; None: not playing.
    playing: Option<(f64, f64)>,
}

impl StaggerEnter {
    /// The AutoPlayTimer between Play and DoPlay (@5240).
    const WAIT: f64 = 0.1;

    pub fn make(_cx: &mut Cx<'_>) -> Box<dyn Controller> {
        Box::<StaggerEnter>::default()
    }

    /// Play(false, Speed) @5128, its Widgets found in `owner`: every widget's opacity 0, then DoPlay after the timer.
    /// StoreHomeValues (DoPlay's first step) runs on the first Play alone, so a Play during another keeps the places.
    pub fn play(&mut self, cx: &mut Cx<'_>, owner: WidgetId, speed: f64) {
        if self.widgets.is_empty() {
            let names: Vec<String> = cx
                .view
                .tree()
                .props(cx.w)
                .get("Widgets")
                .and_then(Value::as_array)
                .map(|l| l.iter().filter_map(Value::as_str).map(str::to_string).collect())
                .unwrap_or_default();
            // (they are beside this widget, in `owner`)
            for n in names {
                let w = cx.view.tree().find_in(owner, &n);
                self.widgets.push((w, cx.view.tree().widget(w).transform.translation));
            }
        }
        self.playing = Some((0.0, speed));
        self.apply(cx, 0.0);
    }

    /// The widgets `t` seconds (at Speed 1) into the entrance (@1156-2547).
    fn apply(&self, cx: &mut Cx<'_>, t: f64) {
        let (enter, delay) = (prop_f64(cx, "Enter Time", 0.15), prop_f64(cx, "Stagger Delay", 0.15));
        let add = cx.view.tree().props(cx.w).get("OffsetAdd").cloned().unwrap_or_default();
        let add = ["X", "Y"].map(|k| add.get(k).and_then(Value::as_f64).unwrap_or(0.0));
        for (i, &(w, home)) in self.widgets.iter().enumerate() {
            let a = ((t - i as f64 * delay) / enter).clamp(0.0, 1.0);
            // Ease(0, 1, a, EaseOut, 3)
            let a = 1.0 - (1.0 - a) * (1.0 - a) * (1.0 - a);
            let x = wd(cx, w);
            x.opacity = a;
            x.transform.translation = [home[0] + add[0] * (1.0 - a), home[1] + add[1] * (1.0 - a)];
        }
    }
}

impl Controller for StaggerEnter {
    fn tick(&mut self, cx: &mut Cx<'_>, dt: f64) {
        let Some((time, speed)) = self.playing else { return };
        let time = time + dt;
        let t = (time - Self::WAIT).max(0.0) * speed;
        self.apply(cx, t);
        let n = self.widgets.len().saturating_sub(1) as f64;
        let total = prop_f64(cx, "Enter Time", 0.15) + n * prop_f64(cx, "Stagger Delay", 0.15);
        self.playing = (t < total).then_some((time, speed));
    }
}
