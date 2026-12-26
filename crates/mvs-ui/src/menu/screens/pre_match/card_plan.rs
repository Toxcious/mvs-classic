//! (the port's own big matches) Where the pre-match's cards go past four players: the teams as blocks of cards, the
//! blocks in one or two rows, everything scaled to the room the screen leaves. Pure, so the layout is tested
//! without a store.
//!
//! Deviation: the build's screen has four fighter points and no layout for more players. The port's lays the
//! teams out the way the build's 2v2 face-off groups them: each side together, the two sides apart with the mode
//! label's VS between them at the screen's centre (UI_PreMatch CanvasPanelSlot_7: anchors and alignment 0.5);
//! free for all as the players in two rows; three or four teams as one block each.

/// A box in the screen's 2560 x 1440 canvas: x, y, width, height.
pub type Rect = [f64; 4];

/// How the players are grouped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grouping {
    /// Two teams: the two sides apart, the VS between them.
    Versus,
    /// Free for all: one group in two rows, no team band.
    FreeForAll,
    /// Three or four teams: a block each, in one or two rows.
    Teams,
}

/// A card at full size, in canvas units: the name bar over the portrait (the character select's tile, its
/// height for its width) and the perk card beside it.
pub const PORTRAIT_W: f64 = 280.0;
pub const PORTRAIT_ASPECT: f64 = 1.29;
pub const NAME_H: f64 = 52.0;
pub const NAME_GAP: f64 = 8.0;
/// The perk card's box (UI_Perks_Loadout is scaled to fit its width) and the space before it. The card draws past
/// its box: its signature diamond about a sixth of the width to the left, the small ones a ninth to the right, its
/// names under the box (a third of the width): the space and the card gap hold them, and at this width the names
/// end above the portrait's foot.
pub const PERKS_W: f64 = 260.0;
pub const PERKS_GAP: f64 = 56.0;
/// The spaces at full size: between two cards of a block, between two blocks of a row, between the rows, between
/// the two sides (room for the VS), and the team band's height over a block and its space to the cards.
pub const CARD_GAP: f64 = 44.0;
pub const BLOCK_GAP: f64 = 80.0;
pub const ROW_GAP: f64 = 64.0;
pub const SIDES_GAP: f64 = 280.0;
pub const BAND_H: f64 = 10.0;
pub const BAND_GAP: f64 = 14.0;

/// The portrait's height at full size.
pub const PORTRAIT_H: f64 = PORTRAIT_W * PORTRAIT_ASPECT;
/// A card's size at full size.
pub const CARD_W: f64 = PORTRAIT_W + PERKS_GAP + PERKS_W;
pub const CARD_H: f64 = NAME_H + NAME_GAP + PORTRAIT_H;

/// The cards laid out: each card's box in the players' order, each block's band, the VS's centre (Versus) and the
/// scale every size takes (1: full size).
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub cards: Vec<Rect>,
    pub bands: Vec<Rect>,
    pub vs: Option<[f64; 2]>,
    pub scale: f64,
}

/// A block: its cards' count and its columns.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Block {
    cards: usize,
    cols: usize,
}

impl Block {
    fn rows(self) -> usize {
        self.cards.div_ceil(self.cols.max(1))
    }

    /// The block's size at full size, its band not counted.
    fn size(self) -> [f64; 2] {
        let cols = self.cols.min(self.cards).max(1) as f64;
        let rows = self.rows() as f64;
        [cols * CARD_W + (cols - 1.0) * CARD_GAP, rows * CARD_H + (rows - 1.0) * ROW_GAP]
    }
}

/// An arrangement: the blocks (a team's cards each, free for all's in one) and the rows of blocks.
type Arrangement = (Vec<Block>, Vec<Vec<usize>>);

/// The arrangements tried for `teams` grouped as `grouping`: one row or two.
fn arrangements(grouping: Grouping, teams: &[usize]) -> Vec<Arrangement> {
    match grouping {
        Grouping::Versus => {
            // each side in one row of cards, or in two
            let most = teams.iter().copied().max().unwrap_or(1);
            let mut out = Vec::new();
            for cols in [most, most.div_ceil(2)] {
                let b: Vec<Block> = teams.iter().map(|&n| Block { cards: n, cols: cols.min(n).max(1) }).collect();
                out.push((b, vec![(0..teams.len()).collect()]));
            }
            out
        }
        Grouping::FreeForAll => {
            let n: usize = teams.iter().sum();
            [n, n.div_ceil(2)]
                .iter()
                .map(|&cols| (vec![Block { cards: n, cols: cols.max(1) }], vec![vec![0]]))
                .collect()
        }
        Grouping::Teams => {
            let b: Vec<Block> = teams.iter().map(|&n| Block { cards: n, cols: n.max(1) }).collect();
            let mut out = vec![(b.clone(), vec![(0..teams.len()).collect()])];
            if teams.len() > 1 {
                out.push((b, split_rows(teams)));
            }
            out
        }
    }
}

/// The plan of `teams` (each team's card count, in the order the cards go) grouped as `grouping`, in `area`: of
/// the arrangements, the one whose cards come out the largest (the first of two as large).
pub fn plan(grouping: Grouping, teams: &[usize], area: Rect) -> Plan {
    let banded = grouping == Grouping::Teams;
    let band = if banded { BAND_H + BAND_GAP } else { 0.0 };
    let gap = if grouping == Grouping::Versus { SIDES_GAP } else { BLOCK_GAP };
    // an arrangement's rows' sizes at full size, its whole size and its scale in the area
    let fit = |(blocks, rows): &Arrangement| {
        let sizes: Vec<[f64; 2]> = rows
            .iter()
            .map(|r| {
                let w = r.iter().map(|&b| blocks[b].size()[0]).sum::<f64>() + (r.len().max(1) - 1) as f64 * gap;
                let h = r.iter().map(|&b| blocks[b].size()[1]).fold(0.0, f64::max) + band;
                [w, h]
            })
            .collect();
        let full_w = sizes.iter().map(|s| s[0]).fold(0.0, f64::max);
        let full_h = sizes.iter().map(|s| s[1]).sum::<f64>() + (rows.len().max(1) - 1) as f64 * ROW_GAP;
        let scale = (area[2] / full_w).min(area[3] / full_h).min(1.0);
        (sizes, full_h, scale)
    };
    let all = arrangements(grouping, teams);
    let fits: Vec<_> = all.iter().map(fit).collect();
    let best = (0..all.len()).fold(0, |b, i| if fits[i].2 > fits[b].2 + 1e-9 { i } else { b });
    let ((blocks, rows), (sizes, full_h, scale)) = (&all[best], &fits[best]);
    let scale = *scale;
    // centred in the area
    let top = area[1] + (area[3] - full_h * scale) / 2.0;
    let mut cards = vec![[0.0; 4]; teams.iter().sum()];
    let mut bands = Vec::new();
    let mut vs = None;
    let first_card: Vec<usize> = match grouping {
        Grouping::FreeForAll => vec![0],
        _ => teams.iter().scan(0, |at, &n| Some(std::mem::replace(at, *at + n))).collect(),
    };
    let mut y = top;
    for (r, row) in rows.iter().enumerate() {
        let [w, h] = sizes[r];
        let mut x = area[0] + (area[2] - w * scale) / 2.0;
        for (k, &b) in row.iter().enumerate() {
            let block = blocks[b];
            let [bw, bh] = block.size();
            // a block shorter than its row sits at the row's middle
            let by = y + band * scale + (h - band - bh) * scale / 2.0;
            if banded {
                bands.push([x, by - band * scale, bw * scale, BAND_H * scale]);
            }
            place_block(block, [x, by], scale, &mut cards[first_card[b]..first_card[b] + block.cards]);
            if grouping == Grouping::Versus && k == 0 {
                vs = Some([x + (bw + gap / 2.0) * scale, y + h * scale / 2.0]);
            }
            x += (bw + gap) * scale;
        }
        y += (h + ROW_GAP) * scale;
    }
    Plan { cards, bands, vs, scale }
}

/// A block's cards from its top left: row by row, a short last row centred.
fn place_block(block: Block, at: [f64; 2], scale: f64, out: &mut [Rect]) {
    let cols = block.cols.max(1);
    let [bw, _] = block.size();
    for (i, r) in out.iter_mut().enumerate() {
        let (row, col) = (i / cols, i % cols);
        let in_row = (block.cards - row * cols).min(cols) as f64;
        let row_w = in_row * CARD_W + (in_row - 1.0) * CARD_GAP;
        let x = at[0] + ((bw - row_w) / 2.0 + col as f64 * (CARD_W + CARD_GAP)) * scale;
        let y = at[1] + row as f64 * (CARD_H + ROW_GAP) * scale;
        *r = [x, y, CARD_W * scale, CARD_H * scale];
    }
}

/// Three or four teams' blocks in two rows, split where the wider row is the narrowest (the first row the fuller of
/// two as wide).
fn split_rows(teams: &[usize]) -> Vec<Vec<usize>> {
    let all: Vec<usize> = (0..teams.len()).collect();
    let width = |r: &[usize]| r.iter().map(|&t| teams[t]).sum::<usize>() * 10 + r.len();
    let at = (1..teams.len()).rev().min_by_key(|&k| width(&all[..k]).max(width(&all[k..]))).unwrap_or(1);
    vec![all[..at].to_vec(), all[at..].to_vec()]
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = [80.0, 250.0, 2400.0, 1030.0];
    /// The area while the perk page is up.
    const BESIDE: Rect = [860.0, 250.0, 1620.0, 1030.0];

    fn inside(r: Rect, a: Rect) -> bool {
        r[0] >= a[0] - 1e-6
            && r[1] >= a[1] - 1e-6
            && r[0] + r[2] <= a[0] + a[2] + 1e-6
            && r[1] + r[3] <= a[1] + a[3] + 1e-6
    }

    fn apart(a: Rect, b: Rect, gap: f64) -> bool {
        a[0] + a[2] + gap <= b[0] + 1e-6
            || b[0] + b[2] + gap <= a[0] + 1e-6
            || a[1] + a[3] + gap <= b[1] + 1e-6
            || b[1] + b[3] + gap <= a[1] + 1e-6
    }

    /// Every line-up keeps its cards inside the area and apart, beside the perk page too.
    #[test]
    fn cards_fit_and_keep_apart() {
        let setups: [(Grouping, &[usize]); 14] = [
            (Grouping::Versus, &[3, 1]),
            (Grouping::Versus, &[1, 3]),
            (Grouping::Versus, &[3, 2]),
            (Grouping::Versus, &[3, 3]),
            (Grouping::Versus, &[4, 3]),
            (Grouping::Versus, &[4, 4]),
            (Grouping::FreeForAll, &[1, 1, 1, 1, 1]),
            (Grouping::FreeForAll, &[1; 6]),
            (Grouping::FreeForAll, &[1; 7]),
            (Grouping::FreeForAll, &[1; 8]),
            (Grouping::Teams, &[1, 1, 1]),
            (Grouping::Teams, &[2, 2, 2]),
            (Grouping::Teams, &[2, 2, 2, 2]),
            (Grouping::Teams, &[3, 3, 2]),
        ];
        for (g, teams) in setups {
            for area in [AREA, BESIDE] {
                let p = plan(g, teams, area);
                assert_eq!(p.cards.len(), teams.iter().sum::<usize>(), "{g:?} {teams:?}");
                for (i, &a) in p.cards.iter().enumerate() {
                    assert!(inside(a, area), "{g:?} {teams:?} card {i} {a:?}");
                    for &b in &p.cards[i + 1..] {
                        assert!(apart(a, b, CARD_GAP * p.scale - 1e-6), "{g:?} {teams:?} {a:?} {b:?}");
                    }
                }
                for b in &p.bands {
                    assert!(inside(*b, area), "{g:?} {teams:?} band {b:?}");
                }
            }
        }
    }

    /// Two teams: the local side left, the other right, the VS between them; the sides' cards in two columns.
    #[test]
    fn versus_puts_the_vs_between_the_sides() {
        let p = plan(Grouping::Versus, &[4, 4], AREA);
        let vs = p.vs.expect("a VS");
        assert!(p.cards[..4].iter().all(|c| c[0] + c[2] < vs[0]));
        assert!(p.cards[4..].iter().all(|c| c[0] > vs[0]));
        assert!((vs[0] - (AREA[0] + AREA[2] / 2.0)).abs() < 1e-6, "the VS at the centre: {vs:?}");
        // two columns, two rows a side
        assert!((p.cards[0][1] - p.cards[1][1]).abs() < 1e-6 && p.cards[2][1] > p.cards[0][1]);
        // 3v3: the third card centred under the first two
        let p = plan(Grouping::Versus, &[3, 3], AREA);
        let mid = (p.cards[0][0] + p.cards[1][0] + p.cards[1][2]) / 2.0;
        assert!((p.cards[2][0] + p.cards[2][2] / 2.0 - mid).abs() < 1e-6);
    }

    /// Free for all in two rows: five to eight as 3 + 2, 3 + 3, 4 + 3 and 4 + 4, and no band.
    #[test]
    fn free_for_all_takes_two_rows() {
        for (n, first) in [(5, 3), (6, 3), (7, 4), (8, 4)] {
            let p = plan(Grouping::FreeForAll, &vec![1; n], AREA);
            let top = p.cards[0][1];
            assert_eq!(p.cards.iter().filter(|c| (c[1] - top).abs() < 1e-6).count(), first, "{n}");
            assert!(p.bands.is_empty() && p.vs.is_none());
        }
    }

    /// Four teams of two in two rows of two blocks, three of two as two blocks over one; three teams of one in one
    /// row; a band over each block.
    #[test]
    fn teams_split_into_rows() {
        assert_eq!(split_rows(&[2, 2, 2, 2]), vec![vec![0, 1], vec![2, 3]]);
        assert_eq!(split_rows(&[2, 2, 2]), vec![vec![0, 1], vec![2]]);
        let rows = |p: &Plan| {
            let mut ys: Vec<i64> = p.cards.iter().map(|c| c[1].round() as i64).collect();
            ys.dedup();
            ys.len()
        };
        let p = plan(Grouping::Teams, &[2, 2, 2, 2], AREA);
        assert_eq!((p.bands.len(), rows(&p)), (4, 2));
        let p = plan(Grouping::Teams, &[2, 2, 2], AREA);
        assert_eq!((p.bands.len(), rows(&p)), (3, 2));
        let p = plan(Grouping::Teams, &[1, 1, 1], AREA);
        assert_eq!((p.bands.len(), rows(&p)), (3, 1));
        assert!(plan(Grouping::Versus, &[4, 4], AREA).bands.is_empty());
    }
}
