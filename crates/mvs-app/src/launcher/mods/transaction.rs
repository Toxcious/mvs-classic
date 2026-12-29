//! A cosmetic and its optional signature share a backup and a publication point.
//! All callers hold both library writer locks, including during recovery.

use super::{FileStamp, Replacement, file_name, file_stamp, io, pair, w};
use crate::launcher::{archive::identity, managed};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{Read, Write};
use std::path::Path;

const RECEIPT: &str = "cosmetic.json";
const PARTS: [&str; 2] = ["pak.part", "sig.part"];

#[derive(Serialize, Deserialize)]
struct Receipt {
    slot: u64,
    name: String,
    old: [Option<FileStamp>; 2],
    parts: [Option<u64>; 2],
}

type Staged = [Option<fs::File>; 2];

impl Receipt {
    /// Reserve the files and record their identities before any large copy.
    fn start(slot: &Path, review: &Replacement) -> Result<(Self, Staged), String> {
        let mut handles = [None, None];
        let mut parts = [None; 2];
        for i in [0, 1] {
            if review.new[i].is_some() {
                let f = fs::File::create_new(slot.join(PARTS[i])).map_err(io)?;
                parts[i] = Some(super::file_id(&f)?);
                handles[i] = Some(f);
            }
        }
        let receipt = Self {
            slot: identity(&slot.symlink_metadata().map_err(io)?),
            name: file_name(&review.to),
            old: review.old,
            parts,
        };
        let bytes = serde_json::to_vec(&receipt).map_err(|e| e.to_string())?;
        let pending = slot.join("pending.json");
        let mut file = fs::File::create_new(&pending).map_err(io)?;
        file.write_all(&bytes).and_then(|()| file.sync_all()).map_err(io)?;
        drop(file);
        move_file(&pending, &slot.join(RECEIPT))?;
        Ok((receipt, handles))
    }

    fn copy(&self, slot: &Path, review: &Replacement, mut handles: Staged) -> Result<(), String> {
        for (i, path) in [review.from.clone(), review.from.with_extension("sig")].iter().enumerate() {
            if let Some((n, ..)) = review.new[i] {
                let mut from = fs::File::open(path).map_err(io)?.take(n + 1);
                let mut out = handles[i].take().ok_or(w::library::CHANGED)?;
                if std::io::copy(&mut from, &mut out).map_err(io)? != n {
                    return Err(w::library::CHANGED.into());
                }
            }
        }
        if pair(&review.from)? != review.new || pair(&review.to)? != review.old {
            return Err(w::library::CHANGED.into());
        }
        let files = [review.to.clone(), review.to.with_extension("sig")];
        for i in [0, 1] {
            if file_stamp(&slot.join(PARTS[i]))?.map(|s| (s.0, s.2)) != review.new[i].map(|s| s.0).zip(self.parts[i]) {
                return Err(w::library::CHANGED.into());
            }
        }
        fs::File::create_new(slot.join("publishing")).map_err(io)?;
        for i in [0, 1] {
            if self.old[i].is_some() {
                move_file(&files[i], &slot.join(file_name(&files[i])))?;
            }
        }
        // Seeing the pak means its signature is already in place.
        for i in [1, 0] {
            if self.parts[i].is_some() {
                move_file(&slot.join(PARTS[i]), &files[i])?;
            }
        }
        Ok(())
    }

    fn finish(&self, root: &Path, slot: &Path) -> Result<(), String> {
        let pak = managed::destination(root, &self.name)?;
        if !pak.extension().is_some_and(|e| e.eq_ignore_ascii_case("pak"))
            || self.parts[0].is_none()
            || self.slot != identity(&slot.symlink_metadata().map_err(io)?)
        {
            return Err(w::library::CHANGED.into());
        }
        let staged = [file_stamp(&slot.join(PARTS[0]))?, file_stamp(&slot.join(PARTS[1]))?];
        for i in [0, 1] {
            if staged[i].is_some() && staged[i].map(|s| s.2) != self.parts[i] {
                return Err(w::library::CHANGED.into());
            }
        }
        // No pending pak means publication finished. Never resurrect a later removal.
        let publishing = slot.join("publishing");
        let started = file_stamp(&publishing)?.is_some();
        if started && staged[0].is_some() && file_stamp(&pak)?.is_none() {
            let sig = pak.with_extension("sig");
            let current = file_stamp(&sig)?;
            if staged[1].is_none() && current.is_some() && current.map(|s| s.2) == self.parts[1] {
                // Publication stopped just after installing the signature. Keep it
                // out of the scan, including any edits since the interruption.
                move_file(&sig, &slot.join("sig.unpublished"))?;
            }
            // Never put the old pak next to a different signature.
            for (i, file) in [(1, &sig), (0, &pak)] {
                let current = file_stamp(file)?;
                if current != self.old[i] {
                    let backup = slot.join(file_name(file));
                    if current.is_some() || self.old[i].is_none() || file_stamp(&backup)? != self.old[i] {
                        return Err(w::library::CHANGED.into());
                    }
                    move_file(&backup, file)?;
                }
            }
        }
        for i in [1, 0] {
            if staged[i].is_some() {
                fs::remove_file(slot.join(PARTS[i])).map_err(io)?;
            }
        }
        if started {
            fs::remove_file(publishing).map_err(io)?;
        }
        fs::remove_file(slot.join(RECEIPT)).map_err(io)?;
        // Leave any saved files together, outside the mod scans.
        let _ = fs::remove_dir(slot);
        Ok(())
    }
}

fn move_file(from: &Path, to: &Path) -> Result<(), String> {
    if file_stamp(to)?.is_some() {
        return Err(w::library::CHANGED.into());
    }
    fs::rename(from, to).map_err(io)
}

pub(super) fn publish(root: &Path, review: &Replacement) -> Result<(), String> {
    let slot = managed::slot(root)?;
    let (receipt, handles) = Receipt::start(&slot, review)?;
    let result = receipt.copy(&slot, review, handles);
    receipt.finish(root, &slot)?;
    result
}

fn load(slot: &Path) -> Result<Option<Receipt>, String> {
    let path = slot.join(RECEIPT);
    let Some((size, ..)) = file_stamp(&path)? else { return Ok(None) };
    if size > 4096 {
        return Err(w::library::CHANGED.into());
    }
    let receipt = serde_json::from_reader(fs::File::open(path).map_err(io)?.take(4097)).map_err(|e| e.to_string())?;
    Ok(Some(receipt))
}

/// Check receipts only if a saved pak disappears. A shared installer can be
/// between renames, or recovery can be waiting for a conflicting signature.
pub(super) fn waiting(root: &Path) -> impl Fn(&str) -> bool + '_ {
    let pending = std::cell::OnceCell::new();
    move |name| {
        let Ok(path) = managed::destination(root, name) else { return false };
        let names = pending.get_or_init(|| {
            let mut names = Vec::new();
            managed::visit_slots(root, |slot| {
                if let Some(receipt) = load(slot)? {
                    names.push(receipt.name);
                }
                Ok(())
            })
            .ok()?;
            Some(names)
        });
        // Keep switches if the receipts were unreadable or publication
        // finished after the inventory but before the receipt check.
        names.as_ref().is_none_or(|v| v.iter().any(|n| n.eq_ignore_ascii_case(name)))
            || path.symlink_metadata().is_ok_and(|m| m.is_file())
    }
}

/// Both startup and a later install can finish another launcher's interrupted copy.
pub(in crate::launcher) fn recover(root: &Path, slot: &Path, only: Option<&str>) -> Result<(), String> {
    match load(slot) {
        Ok(Some(receipt)) if only.is_none_or(|name| name.eq_ignore_ascii_case(&receipt.name)) => {
            receipt.finish(root, slot)
        }
        Err(reason) if only.is_none() => Err(reason),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_never_claims_an_unrelated_signature() {
        let data = super::super::tests::temp("recover-manual-signature");
        let dir = data.join("mods");
        fs::create_dir(&dir).unwrap();
        let root = dir.canonicalize().unwrap();
        let pak = root.join("Voice.pak");
        let sig = pak.with_extension("sig");
        let from = data.join("Voice.pak");
        fs::write(&from, b"new").unwrap();
        fs::write(from.with_extension("sig"), b"new sig").unwrap();
        fs::write(&pak, b"original").unwrap();
        fs::write(&sig, b"old sig").unwrap();
        fs::write(root.join("Ambience.pak"), b"music").unwrap();
        fs::write(root.join("Unused.pak"), b"unused").unwrap();
        let mut mods = super::super::Mods::new(&data);
        mods.move_to("Voice.pak", 0);
        mods.toggle("Voice.pak");
        let slot = managed::slot(&root).unwrap();
        let review =
            Replacement { from: from.clone(), to: pak.clone(), old: pair(&pak).unwrap(), new: pair(&from).unwrap() };
        let (_, [new, signature]) = Receipt::start(&slot, &review).unwrap();
        new.unwrap().write_all(b"new").unwrap();
        signature.unwrap().write_all(b"new sig").unwrap();
        fs::File::create_new(slot.join("publishing")).unwrap();
        fs::rename(&pak, slot.join("Voice.pak")).unwrap();
        fs::rename(&sig, slot.join("Voice.sig")).unwrap();
        fs::rename(slot.join(PARTS[1]), &sig).unwrap();
        fs::rename(&sig, data.join("moved.sig")).unwrap();
        fs::write(&sig, b"manual!").unwrap();
        fs::remove_file(root.join("Unused.pak")).unwrap();
        assert!(managed::recover_cosmetics(&data).is_err());
        let check = |mods: &super::super::Mods| {
            let saved = mods.list.mods.iter().map(|m| (m.file.as_str(), m.on)).collect::<Vec<_>>();
            assert_eq!(saved, [("Voice.pak", false), ("Ambience.pak", true)]);
        };
        mods.rescan();
        check(&mods);
        check(&super::super::Mods::new(&data));
        assert_eq!(fs::read(&sig).unwrap(), b"manual!");
        assert!(!pak.exists());
        assert_eq!(fs::read(slot.join("Voice.pak")).unwrap(), b"original");
        assert_eq!(fs::read(slot.join("Voice.sig")).unwrap(), b"old sig");
        fs::remove_file(&sig).unwrap();
        check(&super::super::Mods::new(&data));
        assert_eq!(fs::read(&pak).unwrap(), b"original");
        assert_eq!(fs::read(&sig).unwrap(), b"old sig");
        fs::remove_dir_all(data).unwrap();
    }

    /// Interrupt before publication, between renames and immediately after publication.
    #[test]
    fn retry_recovers_only_unfinished_cosmetic_installs() {
        let data = super::super::tests::temp("recover-cosmetic");
        let dir = data.join("mods");
        fs::create_dir(&dir).unwrap();
        let root = dir.canonicalize().unwrap();
        let pak = root.join("unpublished.pak");
        let sig = pak.with_extension("sig");
        let from = data.join("unpublished.pak");
        fs::write(&from, b"new").unwrap();
        fs::write(from.with_extension("sig"), b"new sig").unwrap();
        fs::write(&pak, b"original").unwrap();
        fs::write(&sig, b"original sig").unwrap();
        for step in 0..=4 {
            let slot = managed::slot(&root).unwrap();
            let review = Replacement {
                from: from.clone(),
                to: pak.clone(),
                old: pair(&pak).unwrap(),
                new: pair(&from).unwrap(),
            };
            let (_, [new, signature]) = Receipt::start(&slot, &review).unwrap();
            new.unwrap().write_all(b"new").unwrap();
            signature.unwrap().write_all(b"new sig").unwrap();
            if step >= 1 {
                fs::File::create_new(slot.join("publishing")).unwrap();
                fs::rename(&pak, slot.join("unpublished.pak")).unwrap();
            }
            if step >= 2 {
                fs::rename(&sig, slot.join("unpublished.sig")).unwrap();
            }
            if step >= 3 {
                fs::rename(slot.join(PARTS[1]), &sig).unwrap();
            }
            if step >= 4 {
                fs::rename(slot.join(PARTS[0]), &pak).unwrap();
            }
            managed::recover_cosmetics(&data).unwrap();
            assert!(!slot.join(PARTS[0]).exists() && !slot.join(PARTS[1]).exists());
            if step < 4 {
                assert_eq!(fs::read(&pak).unwrap(), b"original");
                assert_eq!(fs::read(&sig).unwrap(), b"original sig");
            } else {
                assert_eq!(fs::read(&pak).unwrap(), b"new");
                assert_eq!(fs::read(&sig).unwrap(), b"new sig");
                assert_eq!(fs::read(slot.join("unpublished.pak")).unwrap(), b"original");
                assert_eq!(fs::read(slot.join("unpublished.sig")).unwrap(), b"original sig");
                fs::remove_file(&pak).unwrap();
                managed::recover(&data).unwrap();
                assert!(!pak.exists());
            }
        }
        fs::remove_dir_all(data).unwrap();
    }
}
