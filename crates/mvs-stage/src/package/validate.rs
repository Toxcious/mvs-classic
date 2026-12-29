//! Source-only checks before any stage enters a catalog. Store references and the resulting
//! ground under each start are checked against the player's clean import during composition.

use super::{BRIDGE, files};
use crate::{BLAST_BOX, BoxSpec, Layout};
use mvs_data::stage::SolidKind;
use serde_json::Value;
use std::collections::BTreeSet;

fn token(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b'-'))
        && files::component(s)
}

pub(super) fn id(id: &str) -> Result<(), String> {
    if !token(id) {
        return Err("stage.toml: use a portable id of 1–64 lowercase letters, digits, underscores or hyphens".into());
    }
    if id.starts_with("map_")
        || id.starts_with("custom_")
        || id.starts_with("stage_")
        || matches!(
            id,
            BRIDGE
                | "sky_arena_large"
                | "sky_arena_platforms_large"
                | "trophys_edge_large"
                | "treehouse"
                | "trophyroom"
                | "scoobydoo"
                | "trainingroom"
                | "training"
                | "rising"
        )
        || matches!(
            id.as_bytes(),
            [b'm', b'0'..=b'9', b'0'..=b'9', b'0'..=b'9'] | [b'm', b'0'..=b'9', b'0'..=b'9', b'0'..=b'9', b'_', ..]
        )
    {
        return Err(format!("stage.toml: {id} is reserved"));
    }
    Ok(())
}

pub(super) fn numbers(value: &Value) -> Result<(), String> {
    match value {
        Value::Array(values) => values.iter().try_for_each(numbers),
        Value::Object(fields) => {
            if fields.keys().any(|k| k.len() > 256) {
                return Err("layout: field name exceeds 256 bytes".into());
            }
            fields.values().try_for_each(numbers)
        }
        Value::String(s) if s.len() > 1024 || s.chars().any(char::is_control) => {
            Err("layout: expected plain text up to 1024 bytes".into())
        }
        Value::Number(n) if n.as_f64().is_none_or(|x| x.abs() > 1_000_000.) => {
            Err("layout: number outside ±1,000,000".into())
        }
        _ => Ok(()),
    }
}

fn extent(v: &[f64]) -> bool {
    v.len() == 3 && v.iter().all(|n| *n >= 0.001)
}

fn bounds(layout: &Layout, spec: &BoxSpec, name: &str) -> Result<(), String> {
    if let Some(piece) = &spec.piece {
        if spec.center.is_some()
            || spec.half_extent.is_some()
            || spec.thickness.is_some_and(|n| n <= 0.)
            || !layout.pieces.iter().any(|p| layout.piece_name(p) == *piece || p.name.as_ref() == Some(piece))
        {
            return Err(format!("{name}: invalid piece box {piece}"));
        }
    } else {
        let b = crate::box_of(layout, spec, &|_| None, name).map_err(|e| e.to_string())?;
        if !extent(&b.half) {
            return Err(format!("{name}: expected three positive half extents"));
        }
    }
    Ok(())
}

pub(super) fn layout(l: &Layout) -> Result<(), String> {
    if l.variant.is_some() || !token(&l.base) {
        return Err("expected a base stage key and no built-in variant".into());
    }
    if l.pieces.len() > 2048
        || l.hide.len() > 4096
        || l.blocks.len() > 128
        || l.looks.len() > 128
        || l.lights.len() > 64
        || l.solids.len() > 512
        || l.waypoints.len() > 512
        || l.items.len() > 64
        || l.spawns.len() > 128
        || l.respawns.len() > 128
        || l.blast.len() > 32
    {
        return Err("layout exceeds the piece, collision, start or lighting limits".into());
    }
    crate::check(l).map_err(|e| e.to_string())?;
    for (name, b) in &l.blast {
        if b.center.len() != 3
            || !extent(&b.half_extent)
            || b.y.len() != 2
            || b.z.len() != 2
            || b.y[0] >= b.y[1]
            || b.z[0] >= b.z[1]
        {
            return Err(format!("blast.{name}: expected 3D bounds and increasing Y and Z limits"));
        }
    }
    if l.blast_box_corners.top_left.len() != 2 || l.blast_box_corners.bottom_right.len() != 2 {
        return Err("blastBoxCorners: expected two coordinates per corner".into());
    }
    if l.camera_center.as_ref().is_some_and(|v| v.len() != 3)
        || l.center.as_ref().is_some_and(|v| v.loc.len() != 3 || v.stage_radius <= 0.)
        || l.waypoints.iter().any(|p| p.loc.len() != 3)
        || l.items.iter().any(|a| !extent(&a.extent) || a.big_object_x.is_empty())
    {
        return Err("invalid camera, centre, waypoint or item area".into());
    }
    let b = &l.blast[BLAST_BOX];
    for (name, list) in [("spawns", &l.spawns), ("respawns", &l.respawns)] {
        let mut seen = BTreeSet::new();
        for (i, start) in list.iter().enumerate() {
            if start.loc.len() != 3
                || !(b.y[0]..b.y[1]).contains(&start.loc[1])
                || !(b.z[0]..b.z[1]).contains(&start.loc[2])
            {
                return Err(format!("{name}[{i}]: expected a position inside the blast box"));
            }
            for style in &start.tags {
                if !seen.insert((&start.tag, style)) {
                    return Err(format!("{name}[{i}]: repeated start for {style}"));
                }
            }
        }
    }
    if let Some(spec) = l.floor.box_spec() {
        bounds(l, &spec, "floor")?;
    }
    if let Some(spec) = &l.bot_ground {
        bounds(l, spec, "botGround")?;
    }
    for p in &l.platforms {
        bounds(l, &p.bx, &p.name)?;
        if p.moving.as_ref().is_some_and(|m| {
            m.start.len() != 3 || m.curves.len() > 256 || m.curves.iter().any(|k| k.d.len() != 3 || k.duration < 0.001)
        }) || p.drift.as_ref().is_some_and(|d| d.period < 0.001)
        {
            return Err(format!("{}: invalid platform movement", p.name));
        }
    }
    for (i, p) in l.pieces.iter().enumerate() {
        if !token(l.piece_stage(p))
            || p.scale.iter().any(|n| n.abs() < 0.0001 || n.abs() > 10000.)
            || p.mesh.as_ref().is_some_and(|m| m.materials.len() > 128)
        {
            return Err(format!("pieces[{i}]: invalid stage, scale or material count"));
        }
    }
    for (i, s) in l.solids.iter().enumerate() {
        let shape = match s.kind {
            SolidKind::Box => true,
            SolidKind::Obox => s.rot.is_some(),
            SolidKind::Convex => s.points.as_ref().is_some_and(|p| (12..=384).contains(&p.len()) && p.len() % 3 == 0),
            SolidKind::Sphere => s.radius.is_some_and(|r| r > 0.),
            SolidKind::Capsule => s.radius.is_some_and(|r| r > 0.) && s.half_height.is_some_and(|h| h > 0.),
        };
        if !shape
            || s.center.len() != 3
            || !extent(&s.half_extent)
            || s.rot.as_ref().is_some_and(|v| v.len() != 3)
            || s.axis.as_ref().is_some_and(|v| v.len() != 3)
            || s.points.as_ref().is_some_and(|p| p.len() > 384)
        {
            return Err(format!("solids[{i}]: invalid shape, position or extents"));
        }
    }
    Ok(())
}
