//! Public melee descriptors are installed into the borrower's own box and
//! montage tables once before binding. No donor program runs during a cast.
use super::{Arc, Definition, Library, Move, Script, bake_tracks};
use crate::package::script;
use std::collections::BTreeMap;

pub(super) fn library(moves: &[Move], source: &str, borrower: bool) -> Result<Option<Arc<Library>>, String> {
    let mut slots = [false; 4];
    for (i, m) in moves.iter().enumerate() {
        let Some(slot) = m.export else { continue };
        if !(1..=4).contains(&slot)
            || std::mem::replace(&mut slots[usize::try_from(slot - 1).expect("positive slot")], true)
        {
            return Err(format!("moves[{i}].export expected a unique slot 1..4"));
        }
        // Public attacks use the borrower's normal air-special rules.
        // Never install foreign guards, resource writes, actor templates,
        // charge settings, hurt capsules or references to private clips.
        if m.hits.is_empty()
            || m.branch_only
            || m.needs_use.is_some()
            || m.spend_use.is_some()
            || m.spend_on_end
            || m.refund_use
            || m.air_cooldown.is_some()
            || m.cooldown.is_some()
            || m.uses.is_some()
            || m.cycle.is_some()
            || m.on_leave.is_some()
            || m.on_land.is_some()
            || !m.sections.is_empty()
            || !m.jumps.is_empty()
            || m.hold.is_some()
            || !m.guards.is_empty()
            || m.hurt_track.is_some()
            || !m.actors.is_empty()
            || m.teleport.is_some()
            || !m.points.is_empty()
            || !m.actions.is_empty()
            || m.charge.is_some()
            || m.throw.is_some()
            || m.held_throw.is_some()
            || m.pickup.is_some()
            || m.cancels
                .iter()
                .any(|c| !matches!(c.target.as_str(), super::DODGE | super::JUMP) || !c.guards.is_empty())
            || m.regions().any(|r| !r.contact.is_empty())
        {
            return Err(format!("moves[{i}].export requires a self-contained melee move ({})", m.name));
        }
    }
    let donor = slots.contains(&true);
    Ok((donor || borrower).then(|| {
        Arc::new(Library { source: donor.then(|| Arc::from(source)), records: moves.iter().map(Move::records).sum() })
    }))
}

// Existing baked frames grow with every new shape. Charge both that
// widening and the new tracks against the per-package budget, allowing
// at most 2 MiB extra per borrower (16 MiB for eight different players).
struct Budget {
    moves: usize,
    records: usize,
    shapes: usize,
    stride: usize,
    frames: usize,
    limit: usize,
}
impl Budget {
    fn reserve(&mut self, m: &Move) -> bool {
        let mut stride = self.stride;
        let mut shapes = self.shapes;
        for r in m.regions() {
            stride += 4 * r.spheres.len() + 7 * r.capsules.len();
            shapes += r.spheres.len() + r.capsules.len();
        }
        let frames = self.frames + if m.tracked() { 1 + usize::from(m.frames) } else { 0 };
        let records = self.records + m.records();
        if self.moves >= 512 || records > 8192 || shapes > 1025 || frames * stride > self.limit {
            return false;
        }
        self.moves += 1;
        self.records = records;
        self.shapes = shapes;
        self.stride = stride;
        self.frames = frames;
        true
    }
}

pub(super) fn link(defs: &[Definition], setup: &crate::MatchSetup) -> Result<Vec<Definition>, String> {
    let mut linked = defs.to_vec();
    let selected = |d: &Definition| setup.players.iter().any(|p| p.character.as_deref() == Some(d.0.key.as_str()));
    let borrowers = linked
        .iter_mut()
        .filter(|d| selected(d) && d.1.as_ref().is_some_and(|b| b.program.reads_borrow()))
        .collect::<Vec<_>>();
    if borrowers.is_empty() {
        return Ok(linked);
    }
    // Parse once per selected donor. Only public rows enter the link
    // table. Package order on disk cannot influence budget allocation.
    let mut exports = BTreeMap::new();
    for d in defs.iter().filter(|d| selected(d)) {
        let Some(source) = d.2.as_ref().and_then(|lib| lib.source.as_deref()) else { continue };
        let parsed: Script = toml::from_str(source).map_err(|e| format!("{}: {e}", d.0.key))?;
        for mut m in parsed.moves {
            if let Some(slot) = m.export {
                m.script_only = true;
                m.both_sides = false;
                exports.insert((d.0.key.as_str(), slot), m);
            }
        }
    }
    if exports.is_empty() {
        return Ok(linked);
    }
    for def in borrowers {
        let Some(lib) = def.2.as_ref() else { continue };
        let d = Arc::make_mut(&mut def.0);
        let b = Arc::make_mut(def.1.as_mut().expect("borrower"));
        let old = d.boxes.stride as usize;
        let size = d.box_data.0.len();
        let mut budget = Budget {
            moves: b.moves.len(),
            records: lib.records,
            shapes: d.boxes.shapes.len(),
            stride: old,
            frames: size / old,
            limit: (size + 524_288).min(4_194_304),
        };
        let mut frame = d.box_data.0[..old].to_vec();
        let mut accepted = Vec::new();
        let mirror = setup.players.iter().filter(|p| p.character.as_deref() == Some(d.key.as_str())).count() > 1;
        for (&(donor, slot), m) in &mut exports {
            if (donor == d.key && !mirror) || !budget.reserve(m) {
                continue;
            }
            // Neither package IDs nor authored move identifiers admit '#'.
            m.name = format!("@{}.#{}#{}", d.key, donor, slot);
            let start = frame.len();
            m.install(d, &[], -1, &mut frame)?;
            let entry = script::Move { air: m.air, script_only: true, row: m.entry(d)? };
            b.borrowed.push(script::Borrowed { donor: donor.to_owned(), slot, entry, details: super::details(m, &[]) });
            accepted.push((start, m));
        }
        if accepted.is_empty() {
            continue;
        }
        // Preserve the borrower's existing local samples and clip offsets.
        let mut widened = Vec::with_capacity(budget.frames * budget.stride);
        for row in d.box_data.0.chunks_exact(old) {
            widened.extend_from_slice(row);
            widened.extend_from_slice(&frame[old..]);
        }
        d.box_data.0 = widened;
        d.boxes.stride = u32::try_from(frame.len()).expect("bounded stride");
        for clip in d.boxes.anims.values_mut() {
            clip.offset = clip.offset / u32::try_from(old).expect("old stride") * d.boxes.stride;
        }
        for (start, m) in accepted {
            bake_tracks(d, std::slice::from_ref(m), &frame, start)?;
        }
    }
    Ok(linked)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MatchSetup, setup::MatchPlayer};

    const SOURCE: &str = r#"
[[moves]]
name = "Palm"
air = false
button = "attack"
direction = "neutral"
slot = "FullBody"
frames = 2
windows = { active = [0,2] }
hits = [{ window="active", spheres=[[40,5,20]], track=[[1,2],[3,4]], damage=4, base=1, scaling=2, launch=[1,1], pause=1 }]
"#;

    fn donor(fields: &str) -> Result<Definition, String> {
        Definition::new("mod.test.donor", Default::default())?.with_moves(&format!("{SOURCE}{fields}"))
    }

    #[test]
    fn only_explicit_self_contained_slots() {
        assert!(donor("export=4").is_ok());
        for fields in [
            "export=0",
            "export=-1",
            "export=5",
            "export=1\nuses='ammo'",
            "export=1\nbranch_only=true",
            "export=1\nguards=['ready']",
            "export=1\npoints={fire=1}",
            "export=1\ncancels=[{window='active',target='Palm'}]",
        ] {
            assert!(donor(fields).unwrap_err().contains("export"), "{fields}");
        }
        let other = SOURCE.replace("Palm", "Second");
        assert!(donor(&format!("export=1{other}export=1")).unwrap_err().contains("unique"));
        assert!(donor("export='1#secret'").is_err());
        let bad = SOURCE.replace("Palm", "#mod.test.donor#1");
        assert!(donor(&bad).unwrap_err().contains("name invalid"));
    }

    #[test]
    fn refused_row_does_not_spend_the_remaining_budget() {
        let m = toml::from_str::<Script>(SOURCE).unwrap().moves.remove(0);
        // Existing stride 9 grows by four floats. Two base frames and
        // three tracked frames require exactly 65 floats.
        let mut b = Budget { moves: 511, records: 8192 - m.records(), shapes: 1024, stride: 9, frames: 2, limit: 64 };
        assert!(!b.reserve(&m));
        b.limit = 65;
        assert!(b.reserve(&m));
        assert_eq!((b.moves, b.records, b.shapes, b.frames * b.stride), (512, 8192, 1025, 65));
        assert!(!b.reserve(&m));
    }

    fn recipient() -> Definition {
        let guest = wat::parse_str(
            r#"(module
            (import "mvs_v1" "borrow_move" (func (param i32 i32 i32 i32)))
            (memory (export "memory") 1 1)
            (func (export "before_control"))
            (func (export "hit_given") (param f32)))"#,
        )
        .unwrap();
        let config = serde_json::from_str(r#"{"abi":1,"words":1,"reset":"stock"}"#).unwrap();
        Definition::new("mod.test.copy", Default::default())
            .unwrap()
            .with_script(config, &guest)
            .unwrap()
            .with_moves(SOURCE)
            .unwrap()
    }

    #[test]
    fn link_widens_existing_tracks_without_exposing_an_input_or_guest_index() {
        let copy = recipient();
        let public = donor("export=1").unwrap();
        let setup = MatchSetup {
            players: [&copy, &public]
                .map(|d| MatchPlayer { character: Some(d.0.key.clone()), ..Default::default() })
                .to_vec(),
            ..Default::default()
        };
        let defs = [copy, public];
        let linked = link(&defs, &setup).unwrap();
        let data = &linked[0].0;
        let binding = linked[0].1.as_ref().unwrap();
        assert_eq!(binding.moves.len(), 1);
        assert_eq!(binding.names.len(), 1);
        assert_eq!(data.fighter.pawn["AttacksNormalGround"].as_arr().unwrap().len(), 1);
        assert_eq!(binding.borrowed.len(), 1);
        let foreign = &binding.borrowed[0];
        let name = &foreign.entry.row.attack_montage;
        assert_eq!(name, "@mod.test.copy.#mod.test.donor#1");
        assert!(foreign.entry.script_only);
        assert_eq!(foreign.details.frames, 2);
        // Each montage's final frame only changes its own shape.
        let stride = data.boxes.stride as usize;
        assert_eq!(stride, 17);
        let frame = |name: &str| {
            let at = data.boxes.anims[name].offset as usize + 2 * stride;
            &data.box_data.0[at..at + stride]
        };
        let local = frame("@mod.test.copy.Palm");
        let borrowed = frame(name);
        assert_eq!(&local[9..11], &[43., 9.]);
        assert_eq!(&local[13..15], &[40., 5.]);
        assert_eq!(&borrowed[9..11], &[40., 5.]);
        assert_eq!(&borrowed[13..15], &[43., 9.]);
        assert_eq!(defs[0].0.boxes.stride, 13);
        assert!(defs[0].1.as_ref().unwrap().borrowed.is_empty());
        assert_eq!(linked[1].0.boxes.stride, 13);
        let mut only_copy = setup;
        only_copy.players.pop();
        let unlinked = link(&defs, &only_copy).unwrap();
        assert!(unlinked[0].1.as_ref().unwrap().borrowed.is_empty());
    }
}
