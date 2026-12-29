//! Classify a dropped ZIP once, then let the ordinary installers check each independent mod.
//! Keep the private copies alive through background checks and any replacement prompts.

use super::mods::PAK_MOST as PAK;
use mvs_pak::mods::manifest;
use mvs_release::zip::{self, Package, ZipEntry};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

const TOTAL: u64 = 16 << 30;

#[derive(Debug)]
pub struct Batch {
    /// Each path is one manifest folder or one cosmetic pak with its sidecar beside it.
    pub files: Vec<PathBuf>,
    pub left: Vec<String>,
    pub failed: Vec<String>,
    _scratch: Scratch,
}

struct Group {
    kind: &'static str,
    name: String,
    items: Vec<(PathBuf, ZipEntry)>,
}

impl Group {
    fn check(&self) -> Result<(), String> {
        #[cfg(feature = "custom-fighters")]
        use crate::packages::install::{FILE_LIMIT, LIMIT};
        use mvs_stage::package::{MAX_BYTES, MAX_FILE, MAX_FILES};
        #[cfg(not(feature = "custom-fighters"))]
        const LIMIT: u64 = 4 << 30;
        #[cfg(not(feature = "custom-fighters"))]
        const FILE_LIMIT: u64 = 512 << 20;
        let (count, file, mut left, depth) = match self.kind {
            "pak" => (2, PAK, TOTAL, 1),
            "stage" => (MAX_FILES, MAX_FILE as u64, MAX_BYTES as u64, 13),
            "fighter" => (Package::RECORDS as usize, FILE_LIMIT, LIMIT, 4),
            // A rule manifest and optional Wasm, with room for an author's notes.
            _ => (Package::RECORDS as usize, 256 << 10, 512 << 10, 4),
        };
        if self.items.len() > count {
            return Err(format!("{} exceeds {count} files", self.name));
        }
        for (path, entry) in &self.items {
            let name = path.to_string_lossy().replace('\\', "/");
            let limit = match self.kind {
                // Unknown files stay private. The stage validator explains unsupported inputs.
                "stage" => mvs_stage::package::file_limit(&name).unwrap_or(MAX_FILE) as u64,
                "fighter" if manifest(&name).is_some() => 1 << 20,
                "mode" | "mutator" if manifest(&name).is_some() => 64 << 10,
                _ => file,
            };
            if entry.size > limit || entry.size > left || path.components().count() > depth {
                return Err(format!("{} exceeds the {} package limits", entry.name, self.kind));
            }
            left -= entry.size;
        }
        Ok(())
    }

    fn extract(&self, zip: &mut Package, slot: &Path) -> Result<PathBuf, String> {
        fs::create_dir(slot).map_err(io)?;
        let dir = if self.kind == "pak" { slot.to_owned() } else { slot.join(&self.name) };
        for (path, entry) in &self.items {
            let dest = dir.join(path);
            let parent = dest.parent().ok_or("Missing destination folder")?;
            let mut here = slot.to_owned();
            for part in parent.strip_prefix(slot).map_err(|e| e.to_string())? {
                here.push(part);
                if let Err(e) = fs::create_dir(&here) {
                    if e.kind() != std::io::ErrorKind::AlreadyExists {
                        return Err(io(e));
                    }
                    if !here.symlink_metadata().map_err(io)?.is_dir() || here.canonicalize().map_err(io)? != here {
                        return Err(format!("{} is a linked folder", here.display()));
                    }
                }
            }
            let mut out = fs::File::create_new(dest).map_err(io)?;
            zip.extract(entry.index, entry.size, &mut out)?;
        }
        Ok(if self.kind == "pak" { dir.join(&self.name) } else { dir })
    }
}

/// Avoid publishing even the first copy when two siblings claim the same installation.
/// Leave a malformed manifest to its own installer to explain.
#[derive(Default)]
struct Claims {
    ids: BTreeMap<(&'static str, String), String>,
    destinations: BTreeSet<String>,
}

impl Claims {
    fn claim(&mut self, group: &Group, path: &Path) -> Result<(), String> {
        let claim = match group.kind {
            "stage" => mvs_stage::package::id(path).ok().map(|id| ("stage", id)),
            "mutator" | "mode" => crate::rules::id(path).ok().map(|id| ("rule", id)),
            #[cfg(feature = "custom-fighters")]
            "fighter" => crate::packages::install::id(path).ok().map(|id| ("fighter", id)),
            _ => None,
        };
        if let Some((category, id)) = claim {
            if let Some(other) = self.ids.insert((category, id.clone()), group.name.clone()) {
                return Err(format!("zip: {other} and {} both declare {category} {id}", group.name));
            }
            let target = if category == "fighter" { id } else { format!("{}-{id}", group.kind) };
            self.destination(&target)?;
        } else if group.kind == "pak" {
            for (file, _) in &group.items {
                self.destination(&file.to_string_lossy())?;
            }
        }
        Ok(())
    }

    fn destination(&mut self, target: &str) -> Result<(), String> {
        if self.destinations.insert(target.to_uppercase()) {
            Ok(())
        } else {
            Err(format!("zip: two mods would install as {target}"))
        }
    }
}

/// Assign all descendants to their manifest before looking for cosmetics, regardless of ZIP order.
fn plan(entries: Vec<ZipEntry>, archive: &str) -> Result<(Vec<Group>, Vec<String>), String> {
    let mut files = Vec::new();
    let mut groups = Vec::new();
    let mut roots = BTreeMap::new();
    let mut wrapper: Option<Option<PathBuf>> = None;
    for entry in entries {
        let parts = zip::parts(&entry.name)?;
        let path: PathBuf = parts.iter().copied().collect();
        if let Some(kind) = parts.last().and_then(|part| manifest(part)) {
            let root = path.parent().ok_or("Missing mod folder")?;
            let parent = root.parent();
            if parts.len() > 3
                || wrapper.as_ref().is_some_and(|p| p.as_deref() != parent)
                || roots.insert(root.to_owned(), groups.len()).is_some()
            {
                return Err(format!("zip: put each mod in a separate sibling folder: {}", entry.name));
            }
            wrapper = Some(parent.map(Path::to_owned));
            let name = root.file_name().and_then(|n| n.to_str()).unwrap_or(archive).to_owned();
            groups.push(Group { kind, name, items: Vec::new() });
        }
        files.push((path, entry));
    }
    let mut outputs = BTreeSet::new();
    let mut sidecars = BTreeMap::new();
    let mut left = Vec::new();
    let mut paks = Vec::new();
    for (path, entry) in files {
        if let Some((root, &i)) = path.ancestors().find_map(|p| roots.get_key_value(p)) {
            let relative = path.strip_prefix(root).map_err(|e| e.to_string())?;
            groups[i].items.push((relative.to_owned(), entry));
        } else if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("pak")) {
            let name = path.file_name().and_then(|n| n.to_str()).ok_or("Missing pak name")?;
            if !outputs.insert(name.to_uppercase()) {
                return Err(format!("zip: two cosmetic files would install as {name}"));
            }
            paks.push((path, entry));
        } else if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("sig")) {
            sidecars.insert(path.to_string_lossy().to_uppercase(), entry);
        } else {
            left.push(entry.name);
        }
    }
    for (path, entry) in paks {
        let name = path.file_name().and_then(|n| n.to_str()).ok_or("Missing pak name")?;
        let mut items = vec![(PathBuf::from(name), entry)];
        if let Some(sig) = sidecars.remove(&path.with_extension("sig").to_string_lossy().to_uppercase()) {
            items.push((Path::new(name).with_extension("sig"), sig));
        }
        groups.push(Group { kind: "pak", name: name.into(), items });
    }
    left.extend(sidecars.into_values().map(|e| e.name));
    if groups.is_empty() {
        return Err("zip: no mod folders or cosmetic paks".into());
    }
    Ok((groups, left))
}

fn io(e: std::io::Error) -> String {
    e.to_string()
}

/// Always create a new directory. Neither a stale session nor a pre-existing link is ours to clean up.
#[derive(Debug)]
struct Scratch {
    dir: PathBuf,
    identity: u64,
}

pub(crate) fn identity(meta: &fs::Metadata) -> u64 {
    #[cfg(unix)]
    {
        std::os::unix::fs::MetadataExt::ino(meta)
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::MetadataExt::creation_time(meta)
    }
}

impl Scratch {
    fn new(data: &Path) -> Result<Self, String> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let mods = data.join("mods");
        fs::create_dir_all(&mods).map_err(io)?;
        let root = mods.canonicalize().map_err(io)?;
        for _ in 0..1000 {
            let dir = root.join(format!(".zip-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
            let mut builder = fs::DirBuilder::new();
            builder.recursive(false);
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
            match builder.create(&dir) {
                Ok(()) => {
                    let identity = identity(&dir.symlink_metadata().map_err(io)?);
                    fs::File::create_new(dir.join(".owned")).map_err(io)?;
                    return Ok(Self { identity, dir });
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(io(e)),
            }
        }
        Err("No free ZIP staging directory".into())
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if self.dir.symlink_metadata().is_ok_and(|m| m.is_dir() && identity(&m) == self.identity)
            && self.dir.canonicalize().is_ok_and(|actual| actual == self.dir)
            && self.dir.join(".owned").symlink_metadata().is_ok_and(|m| m.is_file())
        {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }
}

/// Refuse an unsafe directory as a whole. A failed payload only disqualifies its own mod.
pub fn unpack(data: &Path, path: &Path) -> Result<Batch, String> {
    let meta = path.symlink_metadata().map_err(io)?;
    if !meta.is_file() || meta.len() > TOTAL + (16 << 20) {
        return Err("Expected a regular mod ZIP up to 16 GiB plus compression overhead".into());
    }
    let mut zip = Package::open(path)?;
    for name in zip.names() {
        let mut parts = zip::parts(name)?;
        if !name.ends_with(['/', '\\']) {
            parts.pop();
        }
        if parts.iter().any(|part| manifest(part).is_some()) {
            return Err(format!("zip: a manifest must be a regular file: {name}"));
        }
    }
    let name = path
        .file_stem()
        .and_then(|n| n.to_str())
        .filter(|s| zip::parts(s).is_ok_and(|parts| parts == [*s]))
        .unwrap_or("mod");
    let (groups, left) = plan(zip.files(), name)?;
    let mut failed = Vec::new();
    let mut accepted = Vec::new();
    let mut budget = TOTAL;
    for group in groups {
        if let Err(reason) = group.check() {
            failed.push(reason);
            continue;
        }
        for (_, entry) in &group.items {
            budget = budget.checked_sub(entry.size).ok_or("zip: over 16 GiB of mods")?;
        }
        accepted.push(group);
    }
    let scratch = Scratch::new(data)?;
    let mut files = Vec::new();
    let mut claims = Claims::default();
    let several = accepted.len() > 1;
    for (index, group) in accepted.into_iter().enumerate() {
        let slot = scratch.dir.join(index.to_string());
        match group.extract(&mut zip, &slot) {
            Ok(path) => {
                if several {
                    claims.claim(&group, &path)?;
                }
                files.push(path);
            }
            Err(reason) => failed.push(format!("{}: {reason}", group.name)),
        }
    }
    Ok(Batch { files, left, failed, _scratch: scratch })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_mod_limits_apply_to_unpacked_entries() {
        for (kind, ext, per_file, count) in
            [("fighter", "glb", 512u64 << 20, 8), ("stage", "glb", 512 << 20, 4), ("pak", "pak", 8 << 30, 1)]
        {
            let mut group = Group { kind, name: "Large".into(), items: Vec::new() };
            for index in 0..count {
                let name = format!("asset{index}.{ext}");
                group.items.push((PathBuf::from(&name), ZipEntry { index, name, size: per_file }));
            }
            group.check().unwrap();
            group.items[0].1.size += 1;
            assert!(group.check().is_err());
            group.items[0].1.size -= 1;
            if kind != "pak" {
                group.items.push(("extra.glb".into(), ZipEntry { index: count, name: "extra.glb".into(), size: 1 }));
                assert!(group.check().is_err());
            }
        }
        assert_eq!(TOTAL, 16u64 << 30);
    }

    fn archive(data: &Path, names: &[&str]) -> PathBuf {
        let entries: Vec<_> = names
            .iter()
            .map(|name| zip::Entry { name: (*name).into(), data: name.as_bytes().to_vec(), executable: false })
            .collect();
        let path = data.join("example.zip");
        fs::write(&path, zip::write(&entries).unwrap()).unwrap();
        path
    }

    #[test]
    fn sibling_roots_keep_private_assets_and_only_matching_cosmetic_sidecars() {
        let data = std::env::temp_dir().join(format!("mvs-zip-siblings-{}", std::process::id()));
        fs::create_dir(&data).unwrap();
        let names = [
            "Pack/A/inside.pak",
            "Pack/B/private.png",
            "Pack/B/stage.toml",
            "Pack/A/fighter.toml",
            "Pack/C/mode.toml",
            "Pack/D/mutator.toml",
            "Pack/Skin/edge.SIG",
            "Pack/Skin/Edge.pak",
            "Pack/Readme.txt",
            "Pack/Other/Edge.sig",
        ];
        let path = archive(&data, &names);
        let batch = unpack(&data, &path).unwrap();
        assert_eq!(batch.files.len(), 5);
        assert!(batch.failed.is_empty());
        assert_eq!(batch.left, ["Pack/Readme.txt", "Pack/Other/Edge.sig"]);
        assert_eq!(fs::read(batch.files[0].join("private.png")).unwrap(), names[1].as_bytes());
        assert_eq!(fs::read(batch.files[1].join("inside.pak")).unwrap(), names[0].as_bytes());
        assert_eq!(fs::read(batch.files[4].with_extension("sig")).unwrap(), names[6].as_bytes());
        let scratch = batch._scratch.dir.clone();
        let second = unpack(&data, &path).unwrap();
        drop(batch);
        assert!(!scratch.exists());
        assert!(second.files.iter().all(|f| f.exists()));
        drop(second);
        for name in ["fighter.toml", "Wrapped/fighter.toml", "A/B/C/skin.pak"] {
            let batch = unpack(&data, &archive(&data, &[name])).unwrap();
            assert_eq!(batch.files.len(), 1);
            let path = &batch.files[0];
            assert!(path.join("fighter.toml").is_file() || path.ends_with("skin.pak"));
        }
        fs::remove_dir_all(&data).unwrap();
    }

    #[test]
    fn overlapping_roots_or_destinations_stop_the_archive_before_extraction() {
        let data = std::env::temp_dir().join(format!("mvs-zip-conflicts-{}", std::process::id()));
        fs::create_dir(&data).unwrap();
        for names in [
            ["A/fighter.toml", "A/stage.toml"],
            ["A/stage.toml", "A/B/mode.toml"],
            ["fighter.toml", "B/mutator.toml"],
            ["A/first.pak", "B/First.PAK"],
            ["A/stage.toml/", "A/private.pak"],
            ["C/skin.pak", "D/first/second/stage.toml"],
        ] {
            assert!(unpack(&data, &archive(&data, &names)).is_err(), "{names:?}");
        }
        assert!(!data.join("mods").exists());
        fs::remove_dir_all(&data).unwrap();
    }

    #[test]
    fn limits_apply_before_extracting_and_duplicate_ids_prevent_dispatch() {
        let data = std::env::temp_dir().join(format!("mvs-zip-limits-{}", std::process::id()));
        fs::create_dir(&data).unwrap();
        let path = data.join("bundle.zip");
        let rule = b"format=1\nid='score'\nname='Score'\nversion='1'\nzone='switch'\nhold=180\ntarget=5\n";
        let mut entries = [
            zip::Entry { name: "First/mode.toml".into(), data: rule.to_vec(), executable: false },
            zip::Entry { name: "Another/mode.toml".into(), data: rule.to_vec(), executable: false },
        ];
        fs::write(&path, zip::write(&entries).unwrap()).unwrap();
        assert!(unpack(&data, &path).unwrap_err().contains("both declare rule score"));
        assert_eq!(fs::read_dir(data.join("mods")).unwrap().count(), 0);
        entries[1].data = vec![0; (64 << 10) + 1];
        fs::write(&path, zip::write(&entries).unwrap()).unwrap();
        let batch = unpack(&data, &path).unwrap();
        assert_eq!(batch.files.len(), 1);
        assert!(batch.files[0].ends_with("First"));
        assert_eq!(batch.failed.len(), 1);
        assert!(batch.failed[0].contains("Another/mode.toml"));
        assert!(!batch._scratch.dir.join("1").exists());
        drop(batch);
        fs::remove_dir_all(&data).unwrap();
    }

    #[test]
    fn a_bad_payload_leaves_its_sibling_installable() {
        let data = std::env::temp_dir().join(format!("mvs-zip-crc-{}", std::process::id()));
        fs::create_dir(&data).unwrap();
        let path = archive(&data, &["bad.pak", "good.pak"]);
        let mut bytes = fs::read(&path).unwrap();
        let cd = bytes.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
        bytes[cd + 16] ^= 1;
        fs::write(&path, bytes).unwrap();
        let batch = unpack(&data, &path).unwrap();
        assert_eq!(batch.failed.len(), 1);
        assert!(batch.failed[0].contains("bad.pak"));
        assert_eq!(batch.files.len(), 1);
        assert_eq!(fs::read(&batch.files[0]).unwrap(), b"good.pak");
        let slot = batch._scratch.dir.clone();
        fs::rename(&slot, data.join("moved")).unwrap();
        fs::create_dir(&slot).unwrap();
        fs::write(slot.join("unrelated"), b"keep").unwrap();
        drop(batch);
        assert!(slot.join("unrelated").exists());
        fs::remove_dir_all(&data).unwrap();
    }
}
