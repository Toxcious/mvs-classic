//! More Stats shares one set of row labels across the podium.
use super::*;
use crate::menu::input::MenuInput;
use crate::results::awards::Award;
use crate::slate::Vis;

const LABEL: f64 = 262.;
const END: f64 = 950.;
const GAP: f64 = 12.;
const BLOCKS: [u32; 5] = [0x164c88, 0x532748, 0x074955, 0x3d2977, 0x193567];

#[derive(Debug)]
struct Layout {
    left: f64,
    width: f64,
    labels: f64,
    columns: Vec<f64>,
    groups: Vec<std::ops::Range<usize>>,
}

impl Layout {
    fn new(d: &EndOfGame, order: &[usize]) -> Self {
        let n = order.len();
        let left = if d.duel() {
            549.
        } else {
            match n {
                2 | 3 => 322.,
                4 => 243.,
                5 => 156.,
                6 => 104.,
                _ => 54.,
            }
        };
        let mut groups = Vec::new();
        let mut start = 0;
        for j in 1..=n {
            if j == n || d.players[order[j]].team_index != d.players[order[j - 1]].team_index {
                groups.push(start..j);
                start = j;
            }
        }
        // Split only between whole teams. Odd team counts and FFA read left to right.
        let split = if d.team_style == 2 || groups.len() % 2 == 1 { 0 } else { groups[groups.len() / 2].start };
        let gap = if d.many_teams() { GAP } else { 0. };
        let width = (1920. - left * 2. - LABEL - gap * (groups.len() - 1) as f64) / n as f64;
        let mut x = left;
        let mut labels = left;
        let mut columns = Vec::new();
        for group in &groups {
            for j in group.clone() {
                if j == split {
                    labels = x;
                    x += LABEL;
                }
                columns.push(x);
                x += width;
            }
            x += gap;
        }
        Self { left, width, labels, columns, groups }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Best {
    High,
    Low,
    None,
}

#[derive(Debug)]
struct Row {
    block: usize,
    title: String,
    values: Vec<Option<f64>>,
    best: Best,
}

impl Row {
    fn leader(&self) -> Option<usize> {
        let mut indices = 0..self.values.len();
        indices.find(|&i| {
            self.values[i].is_some_and(|v| {
                self.values.iter().enumerate().all(|(j, &other)| {
                    i == j
                        || other.is_some_and(|u| match self.best {
                            Best::High => v > u,
                            Best::Low => v < u,
                            Best::None => false,
                        })
                })
            })
        })
    }
    fn display(&self, j: usize) -> String {
        match self.values[j] {
            Some(v) if v != 0. || self.block == 0 || self.best == Best::Low => v.to_string(),
            _ => "–".into(),
        }
    }
}

fn rows(view: &MenuView, d: &EndOfGame, order: &[usize]) -> Vec<Row> {
    let ffa = d.team_style == 2;
    let teams = !ffa && !d.duel();
    let mut rows = Vec::new();
    let mut add = |block, title: &str, best, optional: bool, get: &dyn Fn(usize) -> Option<f64>| {
        let values: Vec<_> = order.iter().map(|&i| get(i)).collect();
        if !optional || values.iter().flatten().any(|&v| v > 0.) {
            rows.push(Row { block, title: title.into(), values, best });
        }
    };
    if ffa && !d.stocks {
        add(0, view.game_text(crate::results::TEXT_SCORE), Best::High, false, &|i| {
            Some(f64::from(d.players[i].score).trunc())
        });
    }
    add(0, view.game_text(TEXT_KOS), Best::High, false, &|i| Some(f64::from(d.players[i].ring_outs)));
    add(0, words::FALLS, Best::Low, false, &|i| Some(f64::from(d.players[i].falls)));
    if teams {
        add(0, words::ASSISTS, Best::High, false, &|i| Some(f64::from(d.players[i].assists)));
    }
    add(0, view.game_text(TEXT_DAMAGE), Best::High, false, &|i| Some(f64::from(d.players[i].damage_dealt.round())));
    let values: Vec<_> = (0..d.players.len()).map(|i| detail_values(d, i)).collect();
    for (k, title) in words::DETAIL_ROWS.iter().enumerate().take(7) {
        let best = if k == 5 { Best::Low } else { Best::High };
        add(if k < 5 { 1 } else { 2 }, title, best, k == 6, &|i| (!missing(d, k)).then_some(values[i][k]));
    }
    add(2, words::ATTACKS_DODGED, Best::High, false, &|i| Some(f64::from(d.players[i].dodges)));
    add(3, words::EXTRA_STATS[1], Best::High, true, &|i| Some(f64::from(d.players[i].off_platform_ring_outs)));
    if !d.duel() {
        add(3, words::EXTRA_STATS[2], Best::High, true, &|i| Some(f64::from(d.players[i].doubles)));
    }
    if teams {
        add(3, words::EXTRA_STATS[3], Best::High, true, &|i| Some(f64::from(d.players[i].assisted)));
    }
    for (k, title) in words::DETAIL_ROWS.iter().enumerate().skip(7) {
        add(4, title, Best::None, false, &|i| (!missing(d, k)).then_some(values[i][k]));
    }
    rows
}

// Full portraits have different amounts of transparent space above the head.
// Centre the upper body in a short strip, or show the full pose in a duel.
fn portrait(key: &str) -> Option<(&'static str, f64, f64, f64)> {
    Some(match key {
        "batman" => ("Batman", 0.60, 0.10, 2.38),
        "velma" => ("Velma", 0.49, 0.12, 2.35),
        "steven" => ("Steven", 0.40, 0.27, 1.63),
        "lebron" => ("C016_S00", 0.50, 0.14, 1.69),
        "rick" => ("C020", 0.52, 0.37, 1.74),
        "bugs" => ("Bugs", 0.455, 0.37, 1.76),
        "tomandjerry" => ("TomAndJerry", 0.36, 0.27, 1.58),
        "arya" => ("Arya", 0.405, 0.14, 2.1),
        "harley" => ("HarleyQuinn", 0.5, 0.16, 2.1),
        "shaggy" => ("Shaggy", 0.45, 0.22, 2.),
        "superman" => ("Superman", 0.50, 0.13, 2.3),
        "wonderwoman" => ("WW", 0.58, 0.13, 2.2),
        "finn" => ("Finn", 0.56, 0.2, 1.94),
        "garnet" => ("Garnet", 0.50, 0.19, 1.95),
        "creature" => ("Reindog", 0.35, 0.46, 1.6),
        "taz" => ("C015_S00", 0.5, 0.42, 1.5),
        "jake" => ("C005_S00", 0.5, 0.28, 1.6),
        "irongiant" => ("C017_S00", 0.5, 0.19, 1.8),
        "morty" => ("C019_S00", 0.5, 0.26, 1.55),
        "marvin" => ("C018_S00", 0.5, 0.49, 1.65),
        "blackadam" => ("C021_S00", 0.5, 0.22, 2.),
        "gizmo" => ("C023A_S00", 0.5, 0.36, 1.4),
        "stripe" => ("C023B_S00", 0.5, 0.52, 1.65),
        _ => return None,
    })
}

fn fighter(cx: &mut Cx<'_>, root: WidgetId, d: &EndOfGame, i: usize, [x, y, w, h]: Rect) {
    let clip = panel(cx, "CanvasPanel", "FighterArt");
    wd(cx, clip).clip = true;
    place(cx, root, clip, [x, y, w, h]);
    let fill = [0., 0., w, h];
    image(cx, clip, fill, None, team(cx, d, i));
    if let Some(t) = banner(cx.view, d, i) {
        image(cx, clip, [-1.1 * w, -0.13 * w, 3.2 * w, 2.4 * w], Some(&t), WHITE);
    }
    image(cx, clip, fill, Some(crate::menu::weather::RAMP), alpha(col(0x101833), 0.78));
    let key = &d.info(i).character;
    if let Some((name, a, b, z)) = portrait(key)
        && let Some(tex) = cx.view.bundle.result_art.get(&format!("FullPortrait_{name}")).cloned()
    {
        let size = if d.duel() { h * 1.14 } else { h * z * if d.players.len() >= 6 { 1.08 } else { 1.32 } };
        let top = if d.duel() { 0. } else { 0.38 * h - b * size };
        image(cx, clip, [w / 2. - a * size, top, size, size], Some(&tex), WHITE);
    } else if let Some(c) = character_of(cx.view, key) {
        let size = w.min(h);
        image(cx, clip, [(w - size) / 2., (h - size) / 2., size, size], Some(&c.portrait), WHITE);
    }
}

fn award(cx: &mut Cx<'_>, root: WidgetId, a: Option<Award>, [x, y, w, h]: Rect) {
    image(cx, root, [x, y, w, h], None, col(0x132445));
    let Some(a) = a else { return };
    let (title, value) = words::highlight(a);
    let narrow = w < 260.;
    let side = if narrow { 32. } else { h * 0.62 };
    let l = if narrow { 0. } else { side + 14. };
    let mid = y + h / 2. + if narrow { 16. } else { 0. };
    highlights::icon(
        cx,
        root,
        a,
        x + if narrow { (w - side) / 2. } else { 10. },
        y + if narrow { 4. } else { (h - side) / 2. },
        side,
    );
    label(cx, root, [x + l + 4., mid - 26., w - l - 8., 29.], title, if narrow { 23. } else { 27. }, WHITE);
    label(cx, root, [x + l + 4., mid + 2., w - l - 8., 23.], &value, 20., col(0x84e6f4));
}

#[derive(Debug)]
pub(in super::super) struct Sheet {
    columns: Vec<f64>,
    lines: Vec<f64>,
    width: f64,
    step: f64,
    local: usize,
    hover: [WidgetId; 3],
    caption: WidgetId,
    names: Vec<String>,
    rows: Vec<Row>,
    cursor: Option<(usize, usize)>,
    held: u32,
}

impl Sheet {
    pub(in super::super) fn input(&mut self, screen: &mut MenuScreen, input: &[MenuInput], reset: bool) {
        let mut cursor = self.cursor;
        let mut held = 0;
        for &ev in input {
            let key =
                match ev {
                    MenuInput::MouseMove { x, y } => {
                        let [w, h] = screen.view.viewport_pixels();
                        let scale = (w / 1920.).min(h / 1080.);
                        let x = (x - w / 2.) / scale + 960.;
                        let y = (y - h / 2.) / scale + 540.;
                        cursor = self
                            .columns
                            .iter()
                            .position(|&l| x >= l && x < l + self.width)
                            .zip(self.lines.iter().position(|&t| y >= t && y < t + self.step));
                        continue;
                    }
                    MenuInput::Key { key, down: true, .. } => key,
                    MenuInput::Pad { state, .. } => {
                        held |= state.buttons;
                        let pressed = held & !self.held;
                        let Some(&key) = crate::bindings::PAD_BUTTONS.iter().enumerate().find_map(|(i, k)| {
                            (pressed & (1 << i) != 0 && k.starts_with("Gamepad_DPad_")).then_some(k)
                        }) else {
                            continue;
                        };
                        key
                    }
                    _ => continue,
                };
            let (j, k) = cursor.unwrap_or((self.local, 0));
            cursor = Some(match key {
                "Left" | "Gamepad_DPad_Left" => (j.saturating_sub(1), k),
                "Right" | "Gamepad_DPad_Right" => ((j + 1).min(self.columns.len() - 1), k),
                "Up" | "Gamepad_DPad_Up" => (j, k.saturating_sub(1)),
                "Down" | "Gamepad_DPad_Down" => (j, (k + 1).min(self.lines.len() - 1)),
                _ => continue,
            });
        }
        self.held = held;
        if reset {
            cursor = None;
        }

        if cursor == self.cursor {
            return;
        }
        self.cursor = cursor;
        let caption = screen.view.tree_mut().widget_mut(self.caption);
        if let Some((j, k)) = cursor {
            let row = &self.rows[k];
            caption.text = words::inspection(&self.names[j], &row.title, &row.display(j));
            caption.color = if row.leader() == Some(j) { GOLD } else { WHITE };
        } else {
            caption.text = words::MATCH_BEST.into();
            caption.color = GOLD;
        }
        for (index, id) in self.hover.into_iter().enumerate() {
            let w = screen.view.tree_mut().widget_mut(id);
            if let Some((j, k)) = cursor {
                if index != 0 {
                    w.offsets.l = self.columns[j];
                }
                if index != 1 {
                    w.offsets.t = self.lines[k];
                }
                w.vis = Vis::HitTestInvisible;
            } else {
                w.vis = Vis::Hidden;
            }
        }
    }
}

pub(super) fn draw(cx: &mut Cx<'_>, root: WidgetId, d: &EndOfGame, order: &[usize], awards: &[Option<Award>]) -> Sheet {
    let layout = Layout::new(d, order);
    let Layout { left, width: w, labels, .. } = layout;
    let duel = d.duel();
    let ffa = d.team_style == 2;
    let top = if d.duel_tiebreak.is_some() { 147. } else { 122. };
    let strip = if d.many_teams() { 31. } else { 0. };
    let head = if duel { 76. } else { 157. + strip * 0.5 };
    let prizes = if duel {
        0.
    } else if w < 260. {
        90.
    } else {
        76.
    };
    let start = top + head + prizes + GAP;
    let span = 1920. - left * 2.;
    let cyan = col(0x84e6f4);
    image(cx, root, [0., top - 5., 1920., 963. - top + 5.], None, col(0x0b152d));
    let mode = if ffa {
        words::STATUS_QUEUE_FFA.into()
    } else {
        layout.groups.iter().map(|g| g.len().to_string()).collect::<Vec<_>>().join("v")
    };
    image(cx, root, [labels, top, LABEL, head], None, col(0x101e39));
    if !duel {
        let icon = if ffa { "ui_icons_trophy_victory" } else { "ui_icons_fighters" };
        if let Some(tex) = cx.view.bundle.result_art.get(icon).cloned() {
            image(cx, root, [labels + 104., top + 12., 54., 54.], Some(&tex), WHITE);
        }
        label(cx, root, [labels, top + 65., LABEL, 49.], &mode, 38., WHITE);
        let caption = if ffa { format!("{} {}", order.len(), words::REPLAY_PLAYERS) } else { words::DUEL_STATS.into() };
        label(cx, root, [labels, top + head - 46., LABEL, 36.], &caption, 23., cyan);
        image(cx, root, [labels, top + head, LABEL, prizes], None, col(0x101932));
        label(cx, root, [labels, top + head, LABEL, prizes], words::HIGHLIGHTS, 24., GOLD);
    } else {
        label(cx, root, [labels, top, LABEL, 38.], &mode, 30., cyan);
        label(cx, root, [labels, top + 36., LABEL, 35.], words::DUEL_STATS, 24., WHITE);
    }
    if d.many_teams() {
        for g in &layout.groups {
            let i = order[g.start];
            let x = layout.columns[g.start];
            let width = w * g.len() as f64;
            image(cx, root, [x, top, width, strip], None, team(cx, d, i));
            if let Some(score) = d.scores.get(d.players[i].team_index as usize) {
                let total = format!("{} {}", score, cx.view.game_text(TEXT_KOS));
                label(cx, root, [x, top, width, strip], &total, 26., WHITE);
            }
        }
    }
    let places = places(d, order);
    let mut names = Vec::new();
    let local = order.iter().position(|&i| !d.spectator && i == d.me);
    for (j, &i) in order.iter().enumerate() {
        let x = layout.columns[j];
        let p = d.player(i);
        let fallback = character_of(cx.view, &p.info.character);
        let mut name = p.info.local_name.as_deref().unwrap_or(&p.username);
        if name.is_empty() {
            name = fallback.as_ref().map_or(&p.info.character, |c| &c.display_name);
        }
        names.push(name.to_owned());
        let ink = if local == Some(j) { GOLD } else { WHITE };
        let edge = team(cx, d, i);
        let (px, py, pw, ph) = if duel {
            (if j == 0 { 48. } else { 1920. - left + 20. }, top, left - 68., END - top - 110.)
        } else {
            (x + 1., top + strip, w - 2., head - strip)
        };
        fighter(cx, root, d, i, [px, py, pw, ph]);
        let bar = if duel { 52. } else { 40. };
        let y = py + ph - bar;
        image(cx, root, [px, y, pw, bar], None, alpha(if duel { edge } else { col(0x08142b) }, 0.83));
        label(cx, root, [px + 5., y, pw - 10., bar], name, if duel { 39. } else { 29. }, ink);
        image(cx, root, [px, py + ph - 4., pw, 4.], None, edge);
        if duel {
            image(cx, root, [x, top, w, head], None, edge);
            label(cx, root, [x + 6., top, w - 12., head], name, 36., ink);
        }
        if ffa && let Some(rank) = places[j] {
            image(cx, root, [px + 6., py + 5., 52., 36.], None, col(0x101932));
            label(
                cx,
                root,
                [px + 6., py + 5., 52., 36.],
                &format!("#{rank}"),
                27.,
                if rank == 1 { GOLD } else { WHITE },
            );
        } else if p.entry.is_winner
            && (!d.many_teams() || j == 0)
            && let Some(tex) = cx.view.bundle.result_art.get("ui_icons_trophy_victory").cloned()
        {
            let ty = if d.many_teams() { top } else { py + 4. };
            if !d.many_teams() {
                image(cx, root, [px + 4., ty, 42., 36.], None, alpha(col(0x101932), 0.83));
            }
            image(cx, root, [px + 10., ty + 1., 30., 30.], Some(&tex), WHITE);
        }
        let ah = if duel { 110. } else { prizes };
        award(cx, root, awards[i], [px, py + ph, pw, ah]);
        if local == Some(j) {
            image(cx, root, [px, py + ph + ah - 4., pw, 4.], None, GOLD);
        }
    }
    let rows = rows(cx.view, d, order);
    let gaps = rows.windows(2).filter(|r| r[0].block != r[1].block).count();
    let step = (END - start - GAP * gaps as f64) / rows.len() as f64;
    let mut lines = Vec::new();
    let mut y = start;
    let mut stripe = false;
    for (k, row) in rows.iter().enumerate() {
        if k > 0 && row.block != rows[k - 1].block {
            y += GAP;
            stripe = false;
        }
        lines.push(y);
        let base = col(BLOCKS[row.block]);
        image(cx, root, [left, y, span, step + 0.2], None, base);
        image(cx, root, [labels, y, LABEL, step + 0.2], None, alpha(col(0x071329), 0.48));
        if stripe {
            image(cx, root, [left, y, span, step], None, alpha(WHITE, 0.023));
        }
        stripe = !stripe;
        label(cx, root, [labels + 6., y, LABEL - 12., step], &row.title, 25., WHITE);
        let leader = row.leader();
        for (j, &x) in layout.columns.iter().enumerate() {
            if local == Some(j) {
                image(cx, root, [x, y, w, step], None, alpha(GOLD, 0.105));
            }
            if d.many_teams() && layout.groups.iter().skip(1).any(|g| g.start == j) {
                image(cx, root, [x - GAP, y, GAP, step + 0.2], None, col(0x0b152d));
            }
            let value = row.display(j);
            let ink = if value == "–" {
                col(0x95b2ce)
            } else if leader == Some(j) {
                GOLD
            } else {
                WHITE
            };
            label(cx, root, [x + 3., y, w - 6., step], &value, if duel { 33. } else { 28. }, ink);
        }
        y += step;
    }
    let caption = label(cx, root, [555., 976., 810., 60.], words::MATCH_BEST, 25., GOLD);
    let hover = [([left, 0., span, step], 0.085), ([0., top, w, END - top], 0.055), ([0., 0., w, step], 0.12)].map(
        |(rect, a)| {
            let id = picture(cx, "Inspection", None, [rect[2], rect[3]], alpha(WHITE, a));
            place(cx, root, id, rect);
            wd(cx, id).vis = Vis::Hidden;
            id
        },
    );
    Sheet {
        caption,
        names,
        rows,
        columns: layout.columns,
        lines,
        width: w,
        step,
        local: local.unwrap_or(0),
        hover,
        cursor: None,
        held: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::results::awards::tests::game;

    #[test]
    fn labels_do_not_split_teams() {
        for n in 2..=8 {
            for teams in 2..=n.min(4) {
                let mut d = game(n);
                d.teams = teams as u8;
                for (i, p) in d.players.iter_mut().enumerate() {
                    p.team_index = (i % teams) as i32;
                    p.is_winner = p.team_index == 0;
                }
                let order = podium_order(&d);
                let layout = Layout::new(&d, &order);
                assert_eq!(layout.groups.len(), teams);
                assert_eq!(layout.labels == layout.left, teams == 3);
                for group in &layout.groups {
                    let left = layout.columns[group.start];
                    let right = layout.columns[group.end - 1] + layout.width;
                    assert!(left >= layout.labels + LABEL - 0.01 || right <= layout.labels + 0.01);
                }
                assert!((layout.columns[n - 1] + layout.width + layout.left - 1920.).abs() < 0.01);
                d.team_style = 2;
                d.teams = 2;
                let ffa = Layout::new(&d, &order);
                assert_eq!(ffa.labels, ffa.left);
            }
        }
    }

    #[test]
    fn optional_and_unavailable_stats() {
        let view = MenuView::new(Default::default(), Default::default(), [1920, 1080]);
        let mut d = game(4);
        let order = podium_order(&d);
        d.players[2].falls = 0;
        let base = rows(&view, &d, &order);
        assert!(base.iter().all(|r| r.block != 3 && r.title != words::DETAIL_ROWS[6]));
        assert_eq!(base[1].leader(), Some(1));
        assert_eq!(base[1].display(1), "0");
        assert_eq!(base[0].leader(), None);
        d.players[0].assisted = 1;
        d.player_stats[2].armored = 2;
        let shown = rows(&view, &d, &order);
        assert_eq!(shown.len(), base.len() + 2);
        let armor = shown.iter().find(|r| r.title == words::DETAIL_ROWS[6]).unwrap();
        assert_eq!(armor.display(0), "–");
        assert_eq!(armor.display(1), "2");
        d.team_style = 2;
        d.player_stats.clear();
        let ffa = rows(&view, &d, &order);
        assert!(!ffa.iter().any(|r| r.block == 3 || r.title == words::ASSISTS));
        assert!(ffa.iter().filter(|r| r.block == 1).all(|r| r.display(0) == "–" && r.leader().is_none()));
        d.stocks = true;
        assert_eq!(rows(&view, &d, &order).len() + 1, ffa.len());
    }
}
