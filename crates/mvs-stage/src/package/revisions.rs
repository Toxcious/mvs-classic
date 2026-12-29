//! Portable stage revisions. Prefix every token with a little-endian length and separate the
//! domains. The game build supplies imported assets and defaults, independent of cosmetic overlays.

use super::{
    FORMAT, Files,
    files::{Pending, linked},
};
use crate::{Layout, audio::Ambience, logic::Logic};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::{fs, io::Read};

struct Revision(Sha256);

impl Revision {
    fn new(domain: &str) -> Self {
        let mut h = Self(Sha256::new());
        h.add(b"mvs-stage");
        h.add(&FORMAT.to_le_bytes());
        h.add(domain.as_bytes());
        h
    }

    fn add(&mut self, data: &[u8]) {
        self.0.update((data.len() as u64).to_le_bytes());
        self.0.update(data);
    }

    fn json(&mut self, value: &impl serde::Serialize) -> Result<(), String> {
        self.add(&serde_json::to_vec(value).map_err(|e| e.to_string())?);
        Ok(())
    }

    fn finish(self) -> String {
        format!("{:x}", self.0.finalize())
    }
}

pub(super) fn combined(gameplay: &str, presentation: &str) -> String {
    let mut revision = Revision::new("package");
    revision.add(gameplay.as_bytes());
    revision.add(presentation.as_bytes());
    revision.finish()
}

pub(super) fn gameplay(layout: &Layout, logic: &Option<Logic>, script: Option<&[u8]>) -> Result<String, String> {
    let mut revision = Revision::new("play");
    let mut play = serde_json::to_value(layout).map_err(|e| e.to_string())?;
    let fields = play.as_object_mut().ok_or("expected layout fields")?;
    for name in ["key", "blank", "blocks", "hide", "pieces", "looks", "lights", "time", "sky", "snowy"] {
        fields.remove(name);
    }
    revision.json(&play)?;
    // A transform or mesh used to derive a box affects play even if the piece is hidden.
    let mut tied = BTreeSet::new();
    tied.extend(layout.floor.piece.as_deref());
    tied.extend(layout.bot_ground.as_ref().and_then(|b| b.piece.as_deref()));
    tied.extend(layout.platforms.iter().filter_map(|p| p.bx.piece.as_deref()));
    for p in &layout.pieces {
        if tied.contains(layout.piece_name(p).as_str()) || p.name.as_deref().is_some_and(|n| tied.contains(n)) {
            revision.json(&(
                &p.instance,
                &p.stage,
                &p.name,
                &p.platform,
                p.mesh.as_ref().map(|m| &m.path),
                p.loc,
                p.rot,
                p.scale,
            ))?;
        }
    }
    revision.json(logic)?;
    if script.is_some() {
        revision.add(mvs_script::Interface::Stage.namespace().as_bytes());
    }
    revision.add(script.unwrap_or_default());
    Ok(revision.finish())
}

pub(super) fn identities(
    layout: &Layout,
    scene: Option<&[u8]>,
    audio: &Ambience,
    assets: &BTreeSet<String>,
    files: &Files,
    pending: &Pending,
) -> Result<(String, String), String> {
    let mut revision = Revision::new("presentation");
    revision.json(&(
        &layout.base,
        &layout.blocks,
        &layout.hide,
        &layout.pieces,
        &layout.looks,
        &layout.lights,
        &layout.time,
        &layout.sky,
        layout.snowy,
        &layout.water,
    ))?;
    if layout.blank {
        revision.add(b"blank");
    }
    revision.add(scene.unwrap_or_default());
    revision.json(audio)?;
    // Feed both digests in their original sorted order. A menu scan needs
    // exact revisions, but never needs the binary assets resident or decoded.
    let mut source = Revision::new("source");
    let mut buffer = vec![0; if pending.is_empty() { 0 } else { 256 << 10 }];
    for (name, data) in files {
        source.add(name.as_bytes());
        let asset = assets.contains(name);
        if asset {
            revision.add(name.as_bytes());
        }
        if let Some((path, size)) = pending.get(name) {
            let meta = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
            if !meta.is_file() || linked(&meta) || !asset || meta.len() != *size as u64 {
                return Err(format!("{name}: stage file changed"));
            }
            let mut reader = fs::File::open(path).map_err(|e| e.to_string())?.take(meta.len() + 1);
            let len = meta.len().to_le_bytes();
            source.0.update(len);
            revision.0.update(len);
            loop {
                let n = reader.read(&mut buffer).map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                source.0.update(&buffer[..n]);
                revision.0.update(&buffer[..n]);
            }
            if reader.limit() != 1 {
                return Err(format!("{name}: stage file changed"));
            }
        } else {
            source.add(data);
            if asset {
                revision.add(data);
            }
        }
    }
    Ok((revision.finish(), source.finish()))
}
