//! Read-only, screen-space Lab diagnostics.
use super::*;
use mvs_ui::{canvas::Canvas, menu::custom_text::inspector as words};
type Ink = [f64; 4];
const WHITE: Ink = [0.86, 0.92, 1., 1.];
const DIM: Ink = [0.39, 0.5, 0.63, 1.];
const CYAN: Ink = [0.1, 0.79, 0.95, 1.];
const GOOD: Ink = [0.19, 0.9, 0.49, 1.];
const BAD: Ink = [1., 0.27, 0.22, 1.];
const HOT: Ink = [1., 0.63, 0.14, 1.];

fn clip(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        return s.into();
    }
    format!("{}~", s.chars().take(n - 1).collect::<String>())
}
impl Event {
    fn line(&self) -> String {
        match self {
            Self::Script { phase, fuel, issue } => format!("{phase} {fuel} {}", issue.as_deref().unwrap_or_default()),
            Self::ReloadFailed { reason } => format!("{}  {reason}", words::FAILED),
            Self::Move { name } => format!("{}  {name}", words::MOVE),
            Self::Dropped { actor, limit } => format!("{} {limit} {actor}", words::DROPPED),
            Self::Spawn { actor } => format!("{}  {actor}", words::SPAWN),
            Self::Expired { slot } => format!("{}  {slot}", words::EXPIRED),
            Self::Write { slot, old, new, source, op } => format!("{slot}  {old} -> {new}   {source} / {op}"),
        }
    }
}
impl Inspector {
    pub(crate) fn draw(&self, c: &mut Canvas<'_>, w: &World, reviewing: bool) {
        if self.page == 0 {
            return;
        }
        let snapshot;
        let r = if reviewing || w.flow.tick != self.last.tick {
            snapshot = Frame::read(w, self.player, &self.moves);
            &snapshot
        } else {
            &self.last
        };
        let events = self.history.iter().rev().take(if reviewing { 0 } else { 64 });
        let mut lines = Vec::new();
        let state = if r.dead {
            words::OUT
        } else if r.hit_pause {
            words::PAUSED
        } else if r.grounded {
            words::GROUND
        } else {
            words::AIR
        };
        let mode = if reviewing { words::REVIEW } else { state };
        lines.push((CYAN, format!("P{}  {:<26}  #{:<7} {}", r.player, clip(&r.fighter, 26), r.tick, mode)));
        lines.push((
            WHITE,
            r.movement
                .as_ref()
                .map_or_else(|| words::IDLE.into(), |name| format!("{name}    f{} / {}", r.frame, r.frames)),
        ));
        if let Some(s) = &r.section {
            lines.push((DIM, format!("{}  {s}", words::SECTION)));
        }
        if let Some(pct) = r.charge {
            lines.push((
                if r.released { GOOD } else { HOT },
                format!("{}  {:.1}%", if r.released { words::RELEASED } else { words::CHARGE }, 100. * pct),
            ));
        }
        if let Some(deg) = r.aim.last() {
            lines.push((CYAN, format!("{}  {deg:.1} deg", words::AIM)));
        }
        if r.air_used > 0 || !r.grounded {
            let cap = r.air_max.map_or_else(|| "*".into(), |n| n.to_string());
            lines.push((DIM, format!("{}  {} / {cap}", words::SPENT, r.air_used)));
        }
        if !r.windows.is_empty() {
            lines.push((DIM, format!("{}  {}", words::WINDOW, r.windows.join("  "))));
        }
        for edge in r.cancels.iter().take(3) {
            let (ink, gate) = if edge.blocked_by.is_empty() {
                (GOOD, String::new())
            } else {
                (BAD, format!(" !{}", edge.blocked_by.join(",")))
            };
            lines.push((ink, format!("{}  {} -> {}{gate}", words::CANCEL, edge.input, edge.target)));
        }
        if r.cancels.len() > 3 {
            lines.push((DIM, format!("+{}", r.cancels.len() - 3)));
        }
        let chunks = r.script.as_ref().map_or(0, |s| s.words.len().div_ceil(4));
        if let Some(script) = &r.script {
            let state = if script.disabled { words::DISABLED } else { words::SCRIPT };
            lines.push((
                if script.disabled { BAD } else { CYAN },
                format!("{state}  {}    {}", self.last.revision, words::RELOAD),
            ));
            lines.push((
                WHITE,
                format!(
                    "{} {}   {} {}   {} {}",
                    words::CALLS,
                    script.calls,
                    words::FUEL,
                    script.fuel,
                    words::STRIKES,
                    script.strikes
                ),
            ));
            if let Some(notice) = &script.notice {
                lines.push((HOT, format!("#{}  {}", script.notice_tick, notice)));
            }
        }
        const ROWS: usize = 18;
        let pages = (r.slots.len() + r.guards.len() + chunks).div_ceil(ROWS).max(1);
        let page = self.page.min(pages);
        if pages > 1 {
            lines.push((DIM, format!("{} {page}/{pages}", words::PAGE)));
        }
        let start = (page - 1) * ROWS;
        let n = r.slots.len().saturating_sub(start).min(ROWS);
        if n > 0 {
            lines.push((CYAN, words::STATE.into()));
        }
        for s in r.slots.iter().skip(start).take(n) {
            let hot = events
                .clone()
                .take_while(|(tick, _)| r.tick - *tick < 30)
                .any(|(_, e)| matches!(e,Event::Write{slot,old,new,..} if slot==&s.name && old!=new));
            let value = if s.kind == "flag" { (s.value != 0).to_string() } else { s.value.to_string() };
            let range = format!("{}..{}", s.min, s.max);
            lines.push((
                if hot { HOT } else { WHITE },
                format!(
                    "{:<12} {:<9} {:>6}     {:<13} {}{}",
                    clip(&s.name, 12),
                    s.kind,
                    value,
                    range,
                    s.reset,
                    if s.paused { "*" } else { "" }
                ),
            ));
        }
        let mut guards = r.guards.iter().skip(start.saturating_sub(r.slots.len())).take(ROWS - n).peekable();
        if guards.peek().is_some() {
            lines.push((CYAN, words::GUARDS.into()));
        }
        for g in guards {
            let (ink, status) = if g.pass { (GOOD, words::PASS) } else { (BAD, words::FAIL) };
            lines.push((ink, format!("{:<12} {status:<6} {}", clip(&g.name, 12), g.expression)));
        }
        let first = r.slots.len() + r.guards.len();
        if let Some(script) = &r.script
            && start < first + chunks
            && first < start + ROWS
            && chunks > 0
        {
            lines.push((CYAN, words::WORDS.into()));
            for (i, values) in
                script.words.chunks(4).enumerate().take(start + ROWS - first).skip(start.saturating_sub(first))
            {
                let mut row = format!("{:>4}", i * 4);
                for value in values {
                    use std::fmt::Write as _;
                    let _ = write!(row, " {value:>11}");
                }
                lines.push((WHITE, row));
            }
        }
        if !reviewing {
            lines.push((CYAN, words::HISTORY.into()));
            for (tick, e) in events.take(5) {
                lines.push((if r.tick - *tick < 30 { HOT } else { DIM }, format!("#{tick:<7} {}", e.line())));
            }
        }
        let scale = (f64::from(c.size[1]) / 1080.).min(f64::from(c.size[0]) / 1680.);
        let at = [16. * scale, 22. * scale];
        let h = (16. + lines.len() as f64 * 21.) * scale;
        c.rect_fill(at, [499. * scale, h], [0.003, 0.007, 0.015, 0.94]);
        c.rect_fill(at, [3. * scale, h], CYAN);
        for (i, (ink, line)) in lines.iter().enumerate() {
            let y = (30. + 21. * i as f64) * scale;
            if *ink == CYAN {
                c.rect_fill([19. * scale, y], [496. * scale, 21. * scale], [0.012, 0.045, 0.072, 1.]);
            }
            c.debug_text([28. * scale, y.round()], &clip(line, 53), *ink, 16. * scale);
        }
    }
}

/// A parser error can quote an entire input. Bound the text before measuring or shaping it.
fn reason_lines(reason: &str, rows: usize, mut line: impl FnMut(&str, Ink)) {
    let mut chars = reason.chars().map(|ch| if ch.is_control() { ' ' } else { ch });
    for i in 0..rows {
        let mut row = chars.by_ref().take(78).collect::<String>();
        if row.is_empty() {
            break;
        }
        if i + 1 == rows && chars.next().is_some() {
            row.pop();
            row.push('~');
        }
        line(&row, HOT);
    }
}

#[test]
fn package_notice_bounds_multiline_errors() {
    let mut lines = Vec::new();
    let error = format!("bad.json\n{}", "x".repeat(512));
    reason_lines(&error, 2, |line, _| lines.push(line.to_owned()));
    assert_eq!(lines.len(), 2);
    assert!(lines[0].starts_with("bad.json "));
    assert_eq!(lines[1].len(), 78);
    assert!(lines[1].ends_with('~'));
}

/// Show faults in the Lab even when only trace recording, or no inspector at all, is enabled.
/// Drawing a notice reads the live tick so repeated renders never prolong it.
pub(crate) fn notices(
    c: &mut Canvas<'_>,
    w: &World,
    reload_error: Option<&str>,
    selection_error: Option<&str>,
    warnings: &[String],
) {
    let tick = w.flow.tick.unsigned_abs();
    let scale = (f64::from(c.size[1]) / 1080.).min(f64::from(c.size[0]) / 1680.);
    let x = f64::from(c.size[0]) - 740. * scale;
    let mut y = 24. * scale;
    let mut line = |text: &str, ink: Ink| {
        c.rect_fill([x, y], [724. * scale, 25. * scale], [0.003, 0.007, 0.015, 0.94]);
        c.debug_text([x + 10. * scale, (y + 2. * scale).round()], &clip(text, 78), ink, 16. * scale);
        y += 25. * scale;
    };
    if let Some(error) = reload_error {
        let (active, reason) = error.split_once('\n').unwrap_or((error, ""));
        line(words::KEPT, BAD);
        for revision in active.split(", ") {
            line(revision, WHITE);
        }
        reason_lines(reason, 4, &mut line);
    } else if tick < 480 {
        if let Some(reason) = selection_error {
            line(words::RESTORED, BAD);
            reason_lines(reason, 4, &mut line);
        } else if !warnings.is_empty() {
            line(words::SKIPPED, BAD);
            for warning in warnings.iter().take(3) {
                reason_lines(warning, 2, &mut line);
            }
            if warnings.len() > 3 {
                line(words::MORE_ERRORS, WHITE);
            }
        }
    }
    for (i, &id) in w.players.iter().enumerate() {
        let Some(s) = mvs_sim::package::script::inspect(w, id) else { continue };
        if let Some(notice) = s.notice
            && tick.saturating_sub(s.notice_tick) < 240
        {
            let status = if s.disabled { words::DISABLED } else { words::RETRY };
            let name = clip(w.names.str(w.fighter(id).ch), 42);
            line(&format!("P{}  {name}  #{:<7} {status}", i + 1, s.notice_tick), if s.disabled { BAD } else { HOT });
            line(notice, WHITE);
        }
    }
}
