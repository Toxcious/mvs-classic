//! Launcher startup moves old installations before either list is scanned.
//! Only rename within the data directory. No existing destination is replaced.
use mvs_pak::mods::{ModList, plain_name};
use mvs_ui::launcher::{Note, Tone, words as w};
use std::{fs, io, path::Path};

pub(crate) const COSMETICS: &str = if cfg!(windows) { r"mods\cosmetics" } else { "mods/cosmetics" };
#[cfg(feature = "custom-fighters")]
pub(crate) const FIGHTERS: &str = if cfg!(windows) { r"mods\fighters" } else { "mods/fighters" };

fn kind(path: &Path) -> io::Result<Option<fs::FileType>> {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    // (a junction too, but not a file OneDrive keeps online)
    if meta.is_symlink() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(Some(meta.file_type()))
}

fn directory(path: &Path) -> io::Result<bool> {
    match kind(path)? {
        None => Ok(false),
        Some(t) if t.is_dir() => Ok(true),
        _ => Err(io::ErrorKind::NotADirectory.into()),
    }
}

fn ensure(path: &Path) -> io::Result<()> {
    if !directory(path)? {
        fs::create_dir(path)?;
    }
    Ok(())
}

fn move_one(src: &Path, to: &Path) -> io::Result<()> {
    let name = src.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    ensure(to)?;
    let dest = to.join(name);
    if kind(&dest)?.is_some() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    fs::rename(src, dest)
}

fn warn(notes: &mut Vec<Note>, src: &Path, e: io::Error) {
    notes.push(Note::new(w::move_failed(&src.display().to_string(), &e.to_string()), Tone::Warn));
}

fn pak(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("pak"))
}

fn sidecar_or_pak(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ["pak", "sig", "utoc", "ucas"].iter().any(|e| ext.eq_ignore_ascii_case(e)))
}

// Match a category or sidecar using the platform's usual filename rules.
fn same_name(name: &std::ffi::OsStr, expected: &std::ffi::OsStr) -> bool {
    name == expected || (cfg!(windows) && name.eq_ignore_ascii_case(expected))
}

/// A saved path relative to the old root that names a loose pak in the new one.
pub(super) fn cosmetic_name(file: &str) -> Option<&str> {
    let (folder, name) = file.split_once('/')?;
    (same_name(folder.as_ref(), "cosmetics".as_ref()) && plain_name(file) && pak(Path::new(name))).then_some(name)
}

/// A saved pair like Skin.pak and cosmetics/Skin.pak keeps both keys. Move the latter one level
/// deeper before processing the old root, so a loose pak or its sidecars cannot take the other's place.
fn separate(to: &Path, name: &str) -> io::Result<()> {
    let src = to.join(name);
    let nested = to.join("cosmetics");
    if !kind(&src)?.is_some_and(|t| t.is_file()) || kind(&nested.join(name))?.is_some() {
        return Ok(());
    }
    for item in fs::read_dir(to)? {
        let item = item?;
        let path = item.path();
        if path.file_stem().zip(src.file_stem()).is_some_and(|(a, b)| same_name(a, b))
            && sidecar_or_pak(&path)
            && !pak(&path)
            && item.file_type()?.is_file()
        {
            move_one(&path, &nested)?;
        }
    }
    // Move the pak last so the next start can finish an interrupted move.
    move_one(&src, &nested)
}

/// Keep the relative pak names used in mods.json. Move a mod's whole folder with its sidecars.
fn cosmetic(src: &Path, to: &Path) -> io::Result<()> {
    let Some(t) = kind(src)? else { return Ok(()) };
    if t.is_dir() {
        if src.file_name().is_some_and(|n| same_name(n, "cosmetics".as_ref())) {
            return Ok(());
        }
        if src.file_name().is_some_and(|n| same_name(n, "fighters".as_ref())) {
            // An old cosmetic folder could itself be named fighters. Only move loose pak files.
            for item in fs::read_dir(src)? {
                let item = item?;
                if item.file_type()?.is_file() && sidecar_or_pak(&item.path()) {
                    ensure(to)?;
                    move_one(&item.path(), &to.join("fighters"))?;
                }
            }
            return Ok(());
        }
        for item in fs::read_dir(src)? {
            let item = item?;
            if pak(&item.path()) && item.file_type()?.is_file() {
                return move_one(src, to);
            }
        }
    } else if t.is_file() && sidecar_or_pak(src) {
        move_one(src, to)?;
    }
    Ok(())
}

fn run(data: &Path, list: &ModList, notes: &mut Vec<Note>) -> io::Result<()> {
    let root = data.join("mods");
    // The mods folder itself may be a link: a player may keep it on another drive.
    if root.is_dir() {
        let to = data.join(COSMETICS);
        ensure(&to)?;
        let mut paths = fs::read_dir(&root)?.map(|e| e.map(|e| e.path())).collect::<io::Result<Vec<_>>>()?;
        for entry in &list.mods {
            let Some(name) = cosmetic_name(&entry.file) else { continue };
            if paths.iter().any(|p| p.file_name().is_some_and(|n| n.eq_ignore_ascii_case(name)) && p.is_file())
                && let Err(e) = separate(&to, name)
            {
                warn(notes, &to.join(name), e);
                // A sidecar may already have moved before the pak was locked. Leave its loose
                // counterpart in place so the next start can finish separating the two sets.
                if let Some(stem) = Path::new(name).file_stem() {
                    paths.retain(|p| {
                        !(sidecar_or_pak(p) && p.file_stem().is_some_and(|s| s.eq_ignore_ascii_case(stem)))
                    });
                }
            }
        }
        for path in paths {
            if let Err(e) = cosmetic(&path, &to) {
                warn(notes, &path, e);
            }
        }
    }
    #[cfg(feature = "custom-fighters")]
    {
        let old = data.join("fighters");
        if directory(&old)? {
            if !root.is_dir() {
                fs::create_dir(&root)?;
            }
            ensure(&data.join(COSMETICS))?;
            let to = data.join(FIGHTERS);
            if !directory(&to)? {
                return fs::rename(old, to);
            }
            // A previous run may have stopped halfway, or a player may have started using both paths.
            for item in fs::read_dir(&old)? {
                let src = item?.path();
                if let Err(e) = kind(&src).and_then(|_| move_one(&src, &to)) {
                    warn(notes, &src, e);
                }
            }
            if fs::read_dir(&old)?.next().is_none() {
                fs::remove_dir(old)?;
            }
        }
    }
    Ok(())
}

pub(super) fn migrate(data: &Path, list: &ModList) -> Vec<Note> {
    let mut notes = Vec::new();
    if let Err(e) = run(data, list, &mut notes) {
        warn(&mut notes, data, e);
    }
    notes
}
