//! Revealed perks get the same focus, tooltip and dismissal as a UI_Perks_Item on a 2v2 card.

use crate::menu::controller::Cx;
use crate::menu::lineup::Lineup;
use crate::menu::view::MenuView;
use crate::menu::widgets::controls::tooltip::TooltipTarget;
use crate::menu::widgets::controls::{interactor, set_tooltip, wd};
use crate::menu::widgets::perks::{Perk, PerkTooltipData};
use crate::slate::{Vis, WidgetId};

#[derive(Debug)]
pub(super) struct Target {
    pub(super) interactor: WidgetId,
    tooltip: WidgetId,
    sel: usize,
    slot: usize,
}

#[derive(Debug, Default)]
pub(super) struct Inspection {
    pub(super) targets: Vec<Target>,
    focused: Option<usize>,
}

impl Inspection {
    /// Build the hit boxes once, after the compact layout has expanded and all loadouts are final.
    pub(super) fn add_player(
        &mut self,
        cx: &mut Cx<'_>,
        lineup: &Lineup,
        sel: usize,
        fighter: Option<&str>,
        perks: &[Option<Perk>],
        ally_equipped: impl Fn(&str) -> bool,
    ) {
        for (_, slot, image) in lineup.slots().filter(|(i, _, _)| *i == sel) {
            let Some(Some(perk)) = perks.get(slot) else { continue };
            let tile = cx.view.tree().widget(image);
            let Some(parent) = tile.parent else { continue };
            let bounds = tile.offsets;
            let id = MenuView::create(cx, "UI_Interactor");
            let w = wd(cx, id);
            w.anchors = [0.; 4];
            w.align = [0.; 2];
            w.auto_size = false;
            w.offsets = bounds;
            MenuView::add_child(cx, parent, id, None);
            if let Some(s) = cx.view.manager.interactor_mut(id) {
                s.rate_limited = false;
                s.navigable = true;
                s.rate_limit = 0.;
            }
            let data = PerkTooltipData {
                perk: perk.clone(),
                character: fighter.map(str::to_owned),
                player_index: 0,
                equipped: true,
                ally_equipped: !perk.info.stacked.is_empty() && ally_equipped(&perk.id),
                cost: 0.,
                discount: 0.,
            };
            set_tooltip(cx, id, data.params());
            let tooltip = cx.view.tree().find_in(id, "UI_TooltipTarget");
            self.targets.push(Target { interactor: id, tooltip, sel, slot });
        }
    }

    pub(super) fn tick(&mut self, cx: &mut Cx<'_>, lineup: &Lineup) {
        let active =
            self.targets.iter().position(|t| cx.view.manager.interactor(t.interactor).is_some_and(|s| s.is_focused));
        if self.focused != active {
            self.focused = active;
            lineup.focus(cx, active.map(|i| (self.targets[i].sel, self.targets[i].slot)));
        }
        if let Some(i) = active {
            self.targets[i].fit_tooltip(cx);
        }
    }

    pub(super) fn dismiss(self, cx: &mut Cx<'_>, lineup: &Lineup) {
        lineup.focus(cx, None);
        for target in self.targets {
            interactor::toggle_tooltip(cx, target.interactor, false);
            interactor::set_interactable(cx, target.interactor, false);
            wd(cx, target.interactor).vis = Vis::Collapsed;
        }
    }
}

impl Target {
    /// MatchBottomLeft measures before the description wraps. Keep the final tip inside the viewport
    /// and mirror its horizontal gap on the right so it never sits over the focused diamond.
    fn fit_tooltip(&self, cx: &mut Cx<'_>) {
        let Some(target) = cx.view.controller_ref::<TooltipTarget>(self.tooltip) else { return };
        let Some(tip) = target.tooltip_widget() else { return };
        let [width, height] = cx.view.tree().arranged_size(tip);
        if width <= 0. || height <= 0. {
            return;
        }
        let [vw, vh] = cx.view.viewport_size();
        let gap = target.params.offset[0].max(cx.view.tree().arranged_size(self.interactor)[0] * 0.5 + 6.);
        let w = wd(cx, tip);
        let (x, y) = (w.offsets.l, w.offsets.t);
        let left = if x < vw * 0.5 { x + gap } else { x - gap - width };
        let top = y + w.transform.translation[1];
        w.transform.translation =
            [left.clamp(8., (vw - width - 8.).max(8.)) - x, top.clamp(8., (vh - height - 8.).max(8.)) - y];
    }
}
