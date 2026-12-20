//! Walk through Steam's console without leaving the command behind in the launcher.
use super::*;

pub(super) fn draw(c: &mut Canvas, m: &Model, st: &mut PageState, out: &mut Vec<Action>) {
    let r = dialog(c, 730., 472.);
    let [left, top, width, _] = r;
    let x = left + 36.;
    let y = top + 28.;
    let w = width - 72.;
    if close_button(c, left + width - 54., top + 16.) || (c.pointer.click && !c.hover(r)) {
        st.guide = false;
        return;
    }
    if st.copying_depot
        && let Some(ok) = m.beta.depot_copied
    {
        st.copying_depot = false;
        if ok {
            st.steam_page = 1;
            st.copied_at = Some(c.t);
        }
    }
    c.text_with(Face::Bold, 13., 1.5, x, y, 18., &w::STEAM_WALKTHROUGH.to_uppercase(), Fill::Solid(CYAN), None, 1.);
    let tab = w / 3.;
    for (i, label) in w::STEAM_TABS.iter().enumerate() {
        let copied = i == 0
            && st.steam_page == 1
            && st.copied_at.is_some_and(|t| c.t - t < 5.)
            && m.beta.depot_copied == Some(true);
        let tx = x + i as f32 * tab;
        let box_r = [tx, y + 36., tab - 5., 44.];
        if c.clicked(box_r) {
            st.steam_page = i;
        }
        let active = i == st.steam_page;
        let ink = if active { hex(0xffd139, 1.) } else { DIM };
        let bg = if active || c.hover(box_r) { hex(0x263e79, 1.) } else { hex(0x182b5c, 1.) };
        c.solid(box_r, bg, 6.);
        if copied {
            check(c, [tx + 23., y + 58.], 1., GOOD, 3.);
            c.text(Face::Semi, 15., tx + 45., y + 46., 24., w::COPIED, GOOD);
            continue;
        }
        c.dot([tx + 23., y + 58.], 12., ink);
        c.text(Face::Bold, 14., tx + 18.5, y + 46., 24., &(i + 1).to_string(), hex(0x112456, 1.));
        c.text(Face::Semi, 15., tx + 45., y + 46., 24., label, if active { WHITE } else { DIM });
    }
    let step = st.steam_page;
    c.text(Face::Display, 34., x, y + 101., 46., &w::STEAM_TITLES[step].to_uppercase(), WHITE);
    c.para(Face::Body, 16., 24., x, y + 154., w, w::STEAM_LEADS[step], DIM);
    let cy = y + 222.;
    let bottom = y + 372.;
    c.solid([x, cy, w, 107.], hex(0x091634, 1.), 8.);
    c.solid([x, bottom - 19., w, 1.], LINE, 0.);
    let primary = |c: &mut Canvas, label: &str| {
        let bw = c.btn_width(label, false, Btn::Primary);
        c.button(x + w - bw, bottom, label, false, Btn::Primary, false).0
    };
    if step > 0 && c.button(x, bottom, w::BACK, false, Btn::Ghost, false).0 {
        st.steam_page -= 1;
    }
    match step {
        0 => {
            c.text(Face::Semi, 15., x + 20., cy + 12., 22., w::DEPOT_LABEL, CYAN);
            c.text(Face::Mono, 17., x + 20., cy + 39., 25., w::DEPOT, WHITE);
            let failed = m.beta.depot_copied == Some(false);
            c.text(
                Face::Body,
                14.,
                x + 20.,
                cy + 70.,
                22.,
                if failed { w::DEPOT_ERROR } else { w::DEPOT_HINT },
                if failed { ORANGE } else { DIM },
            );
            if c.button(x, bottom, w::STEAM_ALREADY, false, Btn::Ghost, false).0 {
                st.steam_page = 2;
            }
            if primary(c, w::DEPOT_COPY) {
                st.copying_depot = true;
                out.push(Action::CopyDepot);
            }
        }
        1 => {
            for (i, (key, label)) in [(w::PASTE_KEYS, w::PASTE_HINT), (w::RETURN_KEY, w::SEND_HINT)].iter().enumerate()
            {
                let tx = x + 20. + i as f32 * 320.;
                c.solid([tx, cy + 18., 88., 34.], WHITE, 5.);
                let tw = c.width(Face::Bold, 16., 0., key);
                c.text(Face::Bold, 16., tx + 44. - tw * 0.5, cy + 18., 34., key, hex(0x122556, 1.));
                c.text(Face::Semi, 15., tx + 102., cy + 18., 34., label, WHITE);
            }
            let failed = m.beta.steam_open_failed;
            c.text(
                Face::Body,
                14.,
                x + 20.,
                cy + 66.,
                24.,
                if failed { w::STEAM_FAILED } else { w::STEAM_FALLBACK },
                if failed { ORANGE } else { DIM },
            );
            if c.button(x + 90., bottom, w::STEAM_STARTED, false, Btn::Plain, false).0 {
                st.steam_page = 2;
            }
            if primary(c, w::STEAM_CONSOLE) {
                out.push(Action::SteamConsole);
            }
        }
        _ => {
            c.text(Face::Semi, 15., x + 20., cy + 12., 22., w::STEAM_EXAMPLE, CYAN);
            c.text(Face::Mono, 17., x + 20., cy + 39., 25., w::STEAM_DONE, GOOD);
            c.text(Face::Body, 14., x + 20., cy + 70., 22., w::STEAM_PATH, DIM);

            let pick = c.button(x + 90., bottom, w::CHOOSE_FOLDER, false, Btn::Plain, false).0;
            if pick || primary(c, w::STEAM_LOCATE) {
                st.guide = false;
                st.beta_box.clear();
                out.push(if pick { Action::PickBeta } else { Action::Detect });
            }
        }
    }
}
