//! Actions above the split Play button and the update states that share the news area.
use super::*;

pub(super) fn menu(c: &mut Canvas, m: &Model, st: &mut PageState, x: f32, top: f32, out: &mut Vec<Action>) {
    let arrow = [x + 257., top, 58., 73.];
    if c.clicked(arrow) {
        st.menu = !st.menu;
        return;
    }
    if !st.menu {
        return;
    }
    let h = &m.home;
    let mut items = Vec::new();
    if h.state == HomeState::Update {
        items.push((w::PLAY_NOW, ICON_PLAY, !h.testing, Action::PlayNow));
    }
    if let Some(enabled) = h.check_updates {
        items.push((
            if h.checking_update { w::CHECKING_UPDATES } else { w::CHECK_UPDATES },
            ICON_CHECK,
            enabled,
            Action::CheckUpdates,
        ));
    }
    items.extend([
        (w::OPEN_INSTALL_FOLDER, ICON_FOLDER, true, Action::OpenRoot),
        (w::OPEN_MODS_FOLDER, ICON_FOLDER, true, Action::OpenModsFolder),
        (w::MANAGE_FILES, ICON_DOWN, true, Action::SettingsOpened),
    ]);
    let height = 46. * items.len() as f32 + 16.;
    let y = top - height - 19.;
    let rect = [x, y, 315., height];
    c.shadow(rect, hex(0x040d32, 0.5), 6., 18.);
    c.framed(rect, Fill::Solid(hex(0x102252, 1.)), 1., hex(0x759cff, 0.48), 5.);
    c.solid([x, y - 32., 28., 4.], GOLD, 0.);
    c.text_with(Face::Bold, 13., 1.4, x + 39., y - 43., 25., w::PLAY_OPTIONS, Fill::Solid(WHITE), None, 1.);
    for (i, (title, ic, enabled, action)) in items.into_iter().enumerate() {
        let ry = y + 8. + i as f32 * 46.;
        let row = [x + 7., ry, 301., 46.];
        let hover = enabled && c.clickable(row);
        if i > 0 {
            c.hline(x + 19., ry, 277., LINE);
        }
        if hover {
            c.solid(row, hex(0x274c99, 1.), 3.);
            c.solid([x + 7., ry, 3., 46.], GOLD, 0.);
        }
        let col = if enabled { WHITE } else { FAINT };
        if action == Action::SettingsOpened {
            gear(c, [x + 30., ry + 23.], CYAN);
            c.path(&[[x + 285., ry + 18.], [x + 290., ry + 23.], [x + 285., ry + 28.]], 2., CYAN);
        } else {
            icon(c, x + 20., ry + 13., 20., 2., if enabled { CYAN } else { FAINT }, ic);
        }
        c.text(Face::Semi, 15., x + 53., ry, 46., title, col);
        if hover && c.pointer.click {
            st.menu = false;
            if action == Action::SettingsOpened {
                // Use the existing file checks and rebuild confirmation in Settings.
                preferences::reset(st);
                st.settings = true;
                st.tab = 1;
            }
            out.push(action);
        }
    }
    if c.pointer.click && !c.hover(rect) {
        st.menu = false;
    }
}

pub(super) fn update(c: &mut Canvas, m: &Model, st: &mut PageState, x: f32, top: f32, out: &mut Vec<Action>) {
    let h = &m.home;
    let downloading = h.state == HomeState::Updating;
    let pct = h.percent.clamp(0., 100.);
    let complete = pct >= 100.;
    let y = top - 276.;
    let version = h.offered_version.as_deref().unwrap_or_default();
    let heading = if !downloading && h.checking_update {
        w::CHECKING_UPDATES
    } else if !downloading {
        w::UPDATE_OFFER
    } else if complete {
        w::UPDATE_UNPACK
    } else {
        w::UPDATE_FETCH
    };
    c.solid([x, y, 35., 4.], GOLD, 0.);
    c.text_with(Face::Bold, 13., 1.35, x, y + 13., 22., heading, Fill::Solid(CYAN), None, 1.);
    let title = if version.is_empty() { h.status.1.clone() } else { w::release_title(version) };
    c.text_cut(Face::Display, 34., x, y + 40., 42., &title, WHITE, 315.);
    if downloading {
        c.text(Face::Bold, 17., x, y + 95., 24., &format!("{}%", pct.floor()), WHITE);
        progress(c, [x, y + 128., 315., 9.], Some((pct / 100.) as f32), false);
        c.para(
            Face::Body,
            15.,
            22.,
            x,
            y + 156.,
            315.,
            if complete { w::UPDATE_READY } else { w::UPDATE_RESTART },
            DIM,
        );
    } else {
        let hint = if cfg!(windows) { w::UPDATE_RESTART } else { w::UPDATE_BROWSER };
        c.para(Face::Body, 15., 22., x, y + 90., 315., hint, DIM);
        if let Some(k) = m.notes.iter().position(|n| !version.is_empty() && n.version == version)
            && c.button(x - 10., y + 144., w::UPDATE_NOTES, true, Btn::Ghost, false).0
        {
            st.note = Some(k);
            st.note_scroll = 0.;
        }
        c.hline(x, top - 79., 315., LINE);
        if c.button(x, top - 62., w::PLAY_NOW, false, Btn::Plain, h.testing).0 {
            out.push(Action::PlayNow);
        }
    }
}
