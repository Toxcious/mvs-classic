//! The lobby's lighting and artwork. Keep the roster and input targets still.
use super::*;

#[derive(Debug, Clone, Copy)]
pub(super) struct Banner {
    header: WidgetId,
    row: WidgetId,
    label: WidgetId,
}

impl Frame<'_, '_> {
    /// A window on a full banner. Reuse its clip across redraws and changes of fighter.
    fn crop(&mut self, r: Rect, tex: &str, tint: Rgba, aspect: f64, zoom: f64, focus: f64) {
        let id = self.image(r, Some(tex), tint);
        let i = self.paint.used - 1;
        let root = self.root;
        let window = *self.paint.layers[i].window.get_or_insert_with(|| {
            let at = self.cx.view.tree().widget(root).children.iter().position(|&w| w == id);
            let win = panel(self.cx, "CanvasPanel", "LocalArtWindow");

            self.cx.view.tree_mut().insert(root, win, at);
            self.cx.view.tree_mut().add(win, id);
            win
        });
        self.place(window, r);
        wd(self.cx, window).clip = true;
        let [_, _, width, height] = r;
        let w = (width * zoom).max(height * aspect);
        let h = w / aspect;
        let k = self.layout.scale;
        let x = wd(self.cx, id);
        x.offsets = Margin { l: (width - w) * 0.5 * k, t: (height - h) * focus * k, r: w * k, b: h * k };
        x.brush_w = w * k;
        x.brush_h = h * k;
    }

    pub(super) fn backdrop(&mut self, title: &str) {
        let full = self.layout.backdrop();
        self.image(full, None, col(0x17192e));
        // Reuse the imported Local Play banner, independent of the old sidebar and grid.
        let Banner { header, row, label } = *self.paint.banner.get_or_insert_with(|| {
            let tree = self.cx.view.tree_mut();
            let header = tree.find_in(self.cx.w, "WBP_MenuHeader");
            let label = tree.find_in(header, "txt_PageTitle");
            let spacer = tree.find_in(header, "SpacerFillVert");
            tree.widget_mut(spacer).brush_h = 700.;
            tree.add(self.root, header);
            Banner { header, row: tree.find_in(header, "CollectionHomeHeader"), label }
        });
        self.place(header, full);
        // Keep the 2560-wide menu's icon and title aligned to the centered roster.
        // The banner and its oversized background lettering span the viewport.
        let [left, middle] = self.layout.point([58., 57.]);
        let transform = &mut wd(self.cx, row).transform;
        transform.pivot = [0.; 2];
        transform.scale = [0.75 * self.layout.scale; 2];
        // The row starts at (100, 48) in the imported page. Only its contents scale.
        transform.translation = [left - 100., middle - 48. - 48. * transform.scale[1]];
        let text = &mut wd(self.cx, label).text;
        if text != title {
            title.clone_into(text);
        }
    }

    pub(super) fn card_art(&mut self, seat: &Seat, body: Rect, team: Rgba) {
        let [x, y, w, h] = body;
        self.image(body, None, team);
        let art = seat.fighter.and_then(|i| self.cx.view.local_roster().get(i)?.fighter.as_deref()).and_then(|key| {
            let banner = seat
                .human
                .and_then(|p| self.cx.prefs.local_play.players.get(p))
                .map(|s| s.banner_slug.as_str())
                .filter(|s| !s.is_empty());
            crate::menu::pictures::fighter_banner(self.cx.view, key, banner)
        });
        if let Some(tex) = art {
            // As on results, the artwork occupies the middle third of a banner.
            self.crop(body, &tex, alpha(WHITE, 0.88), 1.32, 3.15, 0.22);
            self.paint.textures.push(tex);
            self.image(body, Some("halftone_jagged"), alpha(col(0x06102a), 0.16));
        } else {
            self.image(body, Some("halftone_jagged"), alpha(WHITE, 0.12));
        }
        self.image(body, Some(RAMP), alpha(col(0x040d26), 0.86));
        self.image([x, y, w, 2.], None, alpha(WHITE, 0.27));
        self.image([x, y + h - 5., w, 5.], None, alpha(col(0x030b1d), 0.36));
    }

    pub(super) fn shadow(&mut self, [x, y, w, h]: Rect) {
        for (pad, a) in [(7., 0.13), (4., 0.22), (2., 0.42)] {
            self.image([x - pad, y + 5. - pad, w + 2. * pad, h + 2. * pad], None, alpha(col(0x020516), a));
        }
    }

    pub(super) fn surface(&mut self, r: Rect, base: Rgba, shade: Rgba) {
        self.image(r, None, base);
        self.image(r, Some(RAMP), shade);
        self.image([r[0], r[1], r[2], 2.], None, alpha(WHITE, 0.12));
    }

    // The same square silhouette as Custom Games and the local player editor.
    // Paint the border separately so the menu still shows through the backing.
    pub(super) fn secondary(&mut self, r: Rect, hot: bool, enabled: bool) {
        use crate::menu::screens::stage_select::tree::CYAN;
        use crate::menu::widgets::controls::buttons::DISABLED;
        let [x, y, w, h] = r;
        let edge = if !enabled {
            DISABLED
        } else if hot {
            WHITE
        } else {
            col(CYAN)
        };
        let backing = if enabled { col(0x35496f) } else { DISABLED };
        self.image(r, None, alpha(backing, if hot { 1. } else { 0.4 }));
        for top in [y, y + h - 3.] {
            self.image([x, top, w, 3.], None, edge);
        }
        for left in [x, x + w - 3.] {
            self.image([left, y + 3., 3., h - 6.], None, edge);
        }
    }

    pub(super) fn primary(&mut self, r: Rect, hot: bool, enabled: bool) {
        use crate::menu::screens::stage_select::tree::ORANGE;
        use crate::menu::widgets::controls::buttons::DISABLED;
        let fill = if enabled { col(if hot { GOLD } else { ORANGE }) } else { alpha(DISABLED, 0.5) };
        self.image(r, None, fill);
    }
}
