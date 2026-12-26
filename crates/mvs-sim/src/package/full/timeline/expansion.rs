//! BranchManager collects every candidate before exclusions and conditions
//! run. Count the windows a dispatch can collect, including section links.
use super::{Branch, BranchGroup, Map, Montage, Value};
use mvs_data::Props;
use std::collections::{BTreeMap, BTreeSet};

const WINDOWS: usize = 64;
const LINKS: usize = 1024;
const ROWS: usize = 1024;
const CHECKS: usize = 4096;

// Inline metadata passes settings::check. Entries declared once in a
// branch group are deserialized directly and cloned on each evaluation.
pub(super) fn metadata(path: &str, row: &Branch) -> Result<(), String> {
    let oversized = |s: &str| s.len() > 512 || s.chars().any(char::is_control);
    if oversized(&row.unique_id) || row.display_name.as_deref().is_some_and(oversized) {
        return Err(format!("{path}: UniqueId and DisplayName allow up to 512 bytes without control characters"));
    }
    Ok(())
}

fn list<'a>(props: &'a Props, key: &str) -> &'a [Value] {
    props.get(key).and_then(Value::as_arr).unwrap_or_default()
}

struct Window {
    index: usize,
    start: f64,
    end: f64,
    links: usize,
    rows: usize,
    checks: usize,
}

fn budget<'a>(key: &str, windows: impl Iterator<Item = &'a Window>) -> Result<(), String> {
    let (mut links, mut rows, mut checks) = (0, 0, 0);
    for (i, w) in windows.enumerate() {
        links += w.links;
        rows += w.rows;
        checks += w.checks;
        let index = w.index;
        let why = if i >= WINDOWS {
            format!("{WINDOWS} branch windows")
        } else if links > LINKS {
            format!("{LINKS} branch group links")
        } else if rows > ROWS {
            format!("{ROWS} expanded branch rows")
        } else if checks > CHECKS {
            format!("{CHECKS} branch conditions and exclusion checks")
        } else {
            continue;
        };
        return Err(format!("{key}.notifies[{index}]: exceeds {why} in one dispatch"));
    }
    Ok(())
}

// step_move takes up to nine links in one advance. A non-contiguous
// successor can join the tail of a section to a distant set of windows.
// Include both sides, allowing a full step on each side of the first link.
// The queue dispatches an index only once, even after a loop.
fn linked(key: &str, m: &Montage, windows: &[Window], span: f64) -> Result<(), String> {
    let player = mvs_anim::montage::MontageState::new((), false);
    let positions: BTreeMap<_, _> = m.sections.iter().map(|s| (s.name.to_lowercase(), s.t)).collect();
    let next: Vec<_> = m
        .sections
        .iter()
        .map(|s| s.next.as_deref().filter(|&v| v != "None").and_then(|v| positions.get(&v.to_lowercase()).copied()))
        .collect();
    let mut ranges = Vec::new();
    for (i, &target) in next.iter().enumerate() {
        let Some(mut at) = target else { continue };
        let end = player.section_end(m, i);
        if at == end {
            continue;
        }
        ranges.clear();
        ranges.push((end - span, end));
        let mut left = span;
        for advance in 1..=9 {
            let j = player.section_index_at(m, at);
            let finish = player.section_end(m, j);
            if advance == 9 || at + left < finish {
                ranges.push((at, at + left));
                break;
            }
            ranges.push((at, finish));
            left -= finish - at;
            let Some(target) = next[j] else { break };
            at = target;
        }
        budget(key, windows.iter().filter(|w| ranges.iter().any(|&(a, b)| w.start <= b && w.end >= a)))?;
    }
    Ok(())
}

// The timeline has checked all group references, conditions and list
// lengths. Walk the links directly without materializing expanded rows.
pub(super) fn check(key: &str, montage: &Montage, groups: &Map<BranchGroup>) -> Result<(), String> {
    let mut windows = Vec::new();
    let mut pending = Vec::new();
    let mut seen = BTreeSet::new();
    for (i, n) in montage.notifies.iter().enumerate() {
        if n.cls != "AnimNotify_BranchWindow_C" {
            continue;
        }
        let direct = list(&n.p, "Branches");
        let mut count = direct.len();
        let mut links = 0;
        let mut checks = list(&n.p, "BranchWindowConditions").len();
        for row in direct.iter().filter_map(Value::as_obj) {
            checks += list(row, "Conditions").len();
        }
        seen.clear();
        pending.extend(list(&n.p, "BranchGroups").iter().filter_map(Value::as_str));
        while let Some(name) = pending.pop() {
            links += 1;
            if links > LINKS {
                return Err(format!("{key}.notifies[{i}]: exceeds {LINKS} branch group links in one window"));
            }
            if !seen.insert(name) {
                continue;
            }
            let group = &groups[name];
            for row in group.branches.iter().flatten() {
                count += 1;
                checks += row.conditions.len();
            }
            pending.extend(group.branch_groups.iter().flatten().map(String::as_str));
        }
        checks += count * list(&n.p, "BranchesToExclude").len();
        let start = if n.t < 0. { 0. } else { n.t };
        windows.push(Window { index: i, start, end: start + n.dur, links, rows: count, checks });
    }
    // The usual case needs no timing walk, even with arbitrary jumps.
    if budget(key, windows.iter()).is_ok() {
        return Ok(());
    }
    let span = if montage.rate_scale > 6. { montage.rate_scale / 60. } else { 0.1 };
    let mut active: Vec<&Window> = Vec::new();
    for w in &windows {
        active.retain(|prev| prev.end + span >= w.start);
        active.push(w);
        budget(key, active.iter().copied())?;
    }
    linked(key, montage, &windows, span)
}
