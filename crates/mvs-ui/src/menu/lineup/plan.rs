//! The card board on a 1600 × 900 stage. The order here is team order, independent of the order in the match.
use super::{Phase, Rect};

pub(super) struct Plan {
    pub bands: Vec<Rect>,
    pub cards: Vec<Rect>,
    pub vs: Option<Rect>,
}

pub(super) fn plan(counts: &[usize], ffa: bool, phase: Phase, compact: bool, player: bool) -> Plan {
    let mut p = Plan { bands: Vec::new(), cards: Vec::new(), vs: None };
    let joining = phase == Phase::CatchUp;
    let duel = !ffa && counts == [1, 1];
    let two = !ffa && counts.len() == 2;
    let pairs = two && !duel && counts.iter().all(|&n| n <= 2);
    let (left, right, gap) = if compact {
        (545., 1565., if two { 90. } else { 23. })
    } else if duel {
        (162., 1449., 277.)
    } else if pairs {
        (76., 1524., 152.)
    } else {
        (63., 1537., if two { 133. } else { 30. })
    };
    let (top, bottom) = if joining {
        (158., 672.)
    } else if compact {
        (182., 742.)
    } else if duel {
        if phase.perks_visible() { (169., 765.) } else { (209., 723.) }
    } else if pairs {
        if phase.perks_visible() { (159., 770.) } else { (169., 707.) }
    } else if phase == Phase::Fighters {
        if ffa { (198., 724.) } else { (174., 736.) }
    } else if player && phase == Phase::Reveal {
        // The reveal has no progress counter, so its cards can start closer to the heading.
        (125., 764.)
    } else {
        (149., if player { 764. } else { 789. })
    };
    let n = counts.len().max(1) as f64;
    let width = (right - left + gap) / n - gap;
    if two {
        let w = gap.min(198.) - 24.;
        let y = if duel { (top + bottom) / 2. - 35. } else { (top + bottom) / 2. + 24. };
        p.vs = Some([(left + right - w) / 2., y - w / 2., w, w]);
    }
    for (team, &count) in counts.iter().enumerate() {
        let x = left + team as f64 * (width + gap);
        let y = if ffa {
            top
        } else if duel {
            p.bands.push([x + 10., top - 11., 115., 42.]);
            top
        } else {
            p.bands.push([x, top, width, 42.]);
            top + if pairs { 63. } else { 58. }
        };
        let (cols, rows) = if ffa {
            let rows = if count > 4 { 2 } else { 1 };
            (count.div_ceil(rows), rows)
        } else if count == 3 && two && !counts.contains(&1) {
            (1, 3)
        } else if count >= 3 || pairs {
            (2, count.div_ceil(2))
        } else {
            (1, count)
        };
        let dx = if compact { 18. } else { 22. };
        let dy = if rows == 3 {
            15.
        } else if compact {
            16.
        } else {
            18.
        };
        let cw = if rows == 3 { width } else { ((width + dx) / cols.max(1) as f64 - dx).min(515.) };
        let ch = (bottom - y + dy) / rows.max(1) as f64 - dy;
        for i in 0..count {
            let row = i / cols;
            let col = i % cols;
            let in_row = (count - row * cols).min(cols);
            let wide = !ffa && count == 3 && cols == 2 && i == 2;
            let w = if wide { width } else { cw };
            let start = x + (width - (w + dx) * in_row as f64 + dx) / 2.;
            p.cards.push([start + col as f64 * (w + dx), y + row as f64 * (ch + dy), w, ch]);
        }
    }
    p
}

pub(super) struct Face {
    pub portrait: Rect,
    pub plate: Rect,
    pub details: Rect,
    pub strip: Rect,
    pub slots: [Rect; 4],
}

/// The short three-a-side rows put the perks beside the portrait. All other cards stack the name, variant
/// and loadout under the portrait. Reserve the same boxes for empty and disclosed slots.
pub(super) fn face([_, top, w, h]: Rect, show_perks: bool, duel: bool) -> Face {
    let row = h <= 190. && w >= 390.;
    let small = w < 260. || (show_perks && h < 255.);
    let tall = h > 370.;
    let (plate, details, strip, portrait) = if row {
        let x = (w * 0.35).round();
        let top = if show_perks { 6. } else { (h - 88.) * 0.5 };
        let plate_h = (h * 0.29).min(53.);
        let info_h = (h * 0.19).min(35.);
        let strip_y = top + plate_h + info_h;
        (
            [x, top, w - x + 7., plate_h],
            [x + 4., top + plate_h, w - x - 10., info_h],
            [x, strip_y, w - x - 9., h - strip_y - 3.],
            [3., 3., x + 6., h - 6.],
        )
    } else {
        let (plate_h, info_h, strip_h) = if tall && w >= 400. {
            (if duel { 72. } else { 63. }, if duel { 58. } else { 41. }, 92.)
        } else if tall {
            (58., 65., 78.)
        } else if small {
            (38., 31., 53.)
        } else {
            (45., 34., 69.)
        };
        let strip_h = if show_perks { strip_h } else { 0. };
        let strip_y = h - strip_h - 3.;
        let info_y = strip_y - info_h;
        let y = info_y - plate_h;
        let inset = if duel {
            31.
        } else if tall && w >= 400. {
            14.
        } else if small {
            6.
        } else {
            9.
        };
        let plate = [tilt(h, y + plate_h / 2.) - inset, y, w + 2. * inset, plate_h];
        let details = [tilt(h, info_y + info_h / 2.) + 3., info_y, w - 6., info_h];
        let strip = [tilt(h, strip_y + strip_h / 2.) + 3., strip_y, w - 6., strip_h];
        let portrait = if duel {
            // Let the pose clear the rim while leaving the mode and stage lines unobstructed.
            // The catch-up and perk boards sit higher than fighter select.
            let rise = (top - 116.).clamp(0., 74.);
            [-30., -rise, w + 60., y + rise]
        } else {
            [tilt(h, (y + 3.) / 2.) + 3., 3., w - 6., y - 3.]
        };
        (plate, details, strip, portrait)
    };
    let [x, y, width, height] = strip;
    let size = (height - 4.).min(width / 4.65).max(0.);
    let normal = size * 0.77;
    let gap = ((width - size - 3. * normal) / 5.).clamp(0., 0.24 * size);
    // Keep every hit box inside the parent even where the leaning foot extends past it.
    let start = (x + (width - size - 3. * normal - 3.5 * gap) / 2.).max(2.);
    let slots = std::array::from_fn(|i| {
        let side = if i == 0 { size } else { normal };
        let left = if i == 0 { start } else { start + size + 1.5 * gap + (i - 1) as f64 * (normal + gap) };
        [left, y + (height - side) / 2., side, side]
    });
    Face { portrait, plate, details, strip, slots }
}

/// Horizontal shift at y in a frame skewed about its centre.
fn tilt(h: f64, y: f64) -> f64 {
    (h / 2. - y) * 5_f64.to_radians().tan()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apart([x, y, w, h]: Rect, [l, t, a, b]: Rect) -> bool {
        x + w < l || y + h < t || l + a < x || t + b < y
    }

    #[test]
    fn cards_and_loadouts_fit_beside_the_picker_and_during_reveal() {
        let check = |counts: &[usize], ffa| {
            for phase in [Phase::Fighters, Phase::FaceOff, Phase::Perks, Phase::Reveal, Phase::CatchUp] {
                for compact in [true, false] {
                    let p = plan(counts, ffa, phase, compact, true);
                    assert_eq!(p.cards.len(), counts.iter().sum::<usize>());
                    assert_eq!(p.bands.len(), if ffa { 0 } else { counts.len() });
                    assert_eq!(p.vs.is_some(), !ffa && counts.len() == 2);
                    for (i, &r) in p.cards.iter().enumerate() {
                        let [x, y, w, h] = r;
                        assert!(x >= if compact { 540. } else { 60. });
                        assert!(x + w <= 1566. && y + h <= 771.);
                        assert!(p.cards[i + 1..].iter().all(|&other| apart(r, other)));
                        if let Some(vs) = p.vs {
                            assert!(apart(r, vs));
                        }
                        let f = face(r, phase.perks_visible(), counts == [1, 1]);
                        assert!(f.portrait[3] > 0., "{counts:?}: {r:?}");
                        assert!(y + f.portrait[1] >= 116., "portrait reaches the header: {r:?}");
                        if phase.perks_visible() {
                            assert!(f.slots[0][2] > f.slots[1][2]);
                            for (j, &s) in f.slots.iter().enumerate() {
                                assert!(s[0] >= 0. && s[0] + s[2] <= w && s[1] + s[3] <= h, "{r:?} {s:?}");
                                assert!(f.slots[j + 1..].iter().all(|&other| apart(s, other)));
                            }
                        }
                    }
                }
            }
        };
        for a in 1..=4 {
            for b in 1..=4 {
                check(&[a, b], false);
            }
        }
        check(&[2, 2, 2, 2], false);
        check(&[2, 2, 2], false);
        check(&[3, 3, 2], false);
        for size in 2..=8 {
            check(&[size], true);
        }
    }
}
