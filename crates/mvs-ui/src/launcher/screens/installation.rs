//! Setup progress uses only launcher shapes. The first ready screen shares Home's imported scene.
use super::super::Build;
use super::*;

pub(super) fn progress_header(c: &mut Canvas, b: &Build, r: [f32; 4]) -> f32 {
    let [x, _, width, _] = r;
    let stopped = b.stopped.is_some();
    let title = if stopped {
        w::BUILD_STOPPED
    } else if b.recovering && !b.verifying {
        w::RECOVERING
    } else {
        w::IMPORT_TITLE
    };
    let y = head(c, r, &w::step_of(3), None, title, None) + 17.;
    let frac = b.frac.clamp(0., 1.) as f32;
    let area = [x, y, width, 143.];
    let bg = c.linear(&[(0., hex(0x293f87, 1.)), (1., hex(0x182d60, 1.))], [x, y], [x + width, y + 130.]);
    c.rect(area, bg, 9.);
    let pct = format!("{}%", (frac * 100.).floor() as u32);
    let size = if pct.len() == 4 { 43. } else { 52. };
    let tw = c.width(Face::Display, size, 0., &pct);
    c.text(Face::Display, size, x + 74. - tw * 0.5, y + 16., 65., &pct, WHITE);
    let tx = x + 150.;
    let span = width - 168.;
    let interrupted = stopped && b.now.is_empty();
    let label = if interrupted {
        w::INTERRUPTED
    } else if b.verifying {
        w::IMPORT_LAST_CHECK
    } else {
        &b.now
    };
    c.text_cut(Face::Semi, 19., tx, y + 21., 26., label, WHITE, span);
    let detail = if interrupted {
        w::SAVED_PARTS
    } else if b.verifying || b.count.is_empty() {
        w::IMPORT_WAIT
    } else {
        &b.count
    };
    if interrupted || !stopped || (!b.verifying && !b.count.is_empty()) {
        c.text_cut(Face::Body, 14., tx, y + 49., 22., detail, DIM, span);
    }
    if !stopped && !b.verifying {
        c.text_cut(Face::Semi, 14., tx, y + 74., 20., &b.left, CYAN, span);
    }
    let written = c.width(Face::Medium, 13., 0., &b.written);
    c.text(Face::Medium, 13., x + 74. - written * 0.5, y + 79., 20., &b.written, DIM);
    progress(c, [x + 21., y + 111., width - 42., 10.], Some(frac), stopped);
    let path = first_run::path_end(c, &b.place, width);
    c.text_cut(Face::Body, 14., x, y + 153., 20., &path, DIM, width);
    y + 180.
}
