//! Paks of the versions 3 to 11 that the test writes (stored and zlib, the index and the entries encrypted or not),
//! opened through `PakSet` alone and over the beta's paks; damaged paks; and the player's own mods folder.
//!
//! The writer follows the UE 4.26 layouts (FPakInfo, FPakEntry, the v10 and v11 index) and is independent of the
//! reader's code.

use std::io::Write;
use std::path::{Path, PathBuf};

use aes::Aes256;
use aes::cipher::{BlockEncrypt, KeyInit};
use flate2::Compression;
use flate2::write::ZlibEncoder;
use mvs_pak::{AesKey, PakSet, pak_files_in, setup};
use sha1::{Digest, Sha1};

const MAGIC: u32 = 0x5A6F_12E1;
const BLOCK: usize = 1000;

struct Spec {
    path: &'static str,
    data: Vec<u8>,
    zlib: bool,
    encrypt: bool,
}

#[derive(Clone, Copy, Debug)]
struct Layout {
    version: i32,
    /// Compression method names in the footer (v8 and up): 4 in the first v8 paks, else 5.
    names: usize,
    encrypt_index: bool,
}

#[derive(Default, Clone, Copy)]
struct Opts {
    /// The first compressed entry's index record claims 1 << 40 bytes.
    big_size: bool,
    /// The entry count of the index.
    count: Option<i32>,
}

fn key() -> AesKey {
    AesKey([7; 32])
}

fn fstr(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(&(s.len() as i32 + 1).to_le_bytes());
    out.extend_from_slice(s.as_bytes());
    out.push(0);
}

fn pad16(b: &mut Vec<u8>) {
    while !b.len().is_multiple_of(16) {
        b.push(0);
    }
}

fn encrypt(b: &mut [u8]) {
    let c = Aes256::new(&key().0.into());
    for chunk in b.as_chunks_mut::<16>().0 {
        c.encrypt_block(aes::Block::from_mut_slice(&mut chunk[..]));
    }
}

struct Rec {
    offset: u64,
    size: u64,
    usize_: u64,
    zlib: bool,
    sha: [u8; 20],
    /// Relative to the entry.
    blocks: Vec<(u64, u64)>,
    encrypted: bool,
    block_size: u32,
}

fn header_len(zlib: bool, n: usize) -> u64 {
    53 + if zlib { 4 + 16 * n as u64 } else { 0 }
}

fn write_rec(out: &mut Vec<u8>, version: i32, r: &Rec, big_size: bool) {
    out.extend_from_slice(&(r.offset as i64).to_le_bytes());
    out.extend_from_slice(&(r.size as i64).to_le_bytes());
    let us = if big_size { 1i64 << 40 } else { r.usize_ as i64 };
    out.extend_from_slice(&us.to_le_bytes());
    out.extend_from_slice(&u32::from(r.zlib).to_le_bytes());
    out.extend_from_slice(&r.sha);
    if r.zlib {
        out.extend_from_slice(&(r.blocks.len() as i32).to_le_bytes());
        for &(s, e) in &r.blocks {
            // absolute in the file before v5
            let base = if version < 5 { r.offset } else { 0 };
            out.extend_from_slice(&((s + base) as i64).to_le_bytes());
            out.extend_from_slice(&((e + base) as i64).to_le_bytes());
        }
    }
    out.push(u8::from(r.encrypted));
    out.extend_from_slice(&r.block_size.to_le_bytes());
}

fn build(l: Layout, mount: &str, specs: &[Spec], o: Opts) -> Vec<u8> {
    let mut file: Vec<u8> = Vec::new();
    let mut recs: Vec<Rec> = Vec::new();
    for s in specs {
        let offset = file.len() as u64;
        let mut stored: Vec<u8> = Vec::new();
        let mut blocks = Vec::new();
        let n = s.data.len().div_ceil(BLOCK);
        let hs = header_len(s.zlib, n);
        let size;
        if s.zlib {
            let mut total = 0;
            for chunk in s.data.chunks(BLOCK) {
                let mut z = ZlibEncoder::new(Vec::new(), Compression::default());
                z.write_all(chunk).unwrap();
                let mut c = z.finish().unwrap();
                let at = hs + stored.len() as u64;
                blocks.push((at, at + c.len() as u64));
                total += c.len() as u64;
                if s.encrypt {
                    pad16(&mut c);
                    encrypt(&mut c);
                }
                stored.extend_from_slice(&c);
            }
            size = total;
        } else {
            size = s.data.len() as u64;
            stored = s.data.clone();
            if s.encrypt {
                pad16(&mut stored);
                encrypt(&mut stored);
            }
        }
        let sha: [u8; 20] = Sha1::digest(&stored[..(size as usize).min(stored.len())]).into();
        let rec = Rec {
            offset,
            size,
            usize_: s.data.len() as u64,
            zlib: s.zlib,
            sha,
            blocks,
            encrypted: s.encrypt,
            block_size: if s.zlib { BLOCK as u32 } else { 0 },
        };
        write_rec(&mut file, l.version, &rec, false);
        file.extend_from_slice(&stored);
        recs.push(rec);
    }

    let finish_index = |mut plain: Vec<u8>| -> (Vec<u8>, [u8; 20]) {
        if l.encrypt_index {
            pad16(&mut plain);
        }
        let hash: [u8; 20] = Sha1::digest(&plain).into();
        if l.encrypt_index {
            encrypt(&mut plain);
        }
        (plain, hash)
    };
    let big_first = |i: usize| o.big_size && recs[i].zlib && recs.iter().position(|r| r.zlib) == Some(i);
    let index_offset = file.len() as u64;
    let primary_start;
    let index_size;
    let index_hash;
    if l.version < 10 {
        let mut p = Vec::new();
        fstr(&mut p, mount);
        p.extend_from_slice(&o.count.unwrap_or(specs.len() as i32).to_le_bytes());
        for (i, (s, r)) in specs.iter().zip(&recs).enumerate() {
            fstr(&mut p, s.path);
            write_rec(&mut p, l.version, r, big_first(i));
        }
        let (bytes, hash) = finish_index(p);
        primary_start = file.len();
        index_size = bytes.len() as u64;
        index_hash = hash;
        file.extend_from_slice(&bytes);
    } else {
        // the full directory index: files grouped by directory
        let mut dirs: Vec<(String, Vec<(&str, i32)>)> = Vec::new();
        for (i, s) in specs.iter().enumerate() {
            let (dir, name) = match s.path.rfind('/') {
                Some(k) => (&s.path[..=k], &s.path[k + 1..]),
                None => ("/", s.path),
            };
            match dirs.iter_mut().find(|d| d.0 == dir) {
                Some(d) => d.1.push((name, -(i as i32) - 1)),
                None => dirs.push((dir.to_string(), vec![(name, -(i as i32) - 1)])),
            }
        }
        let mut d = Vec::new();
        d.extend_from_slice(&(dirs.len() as i32).to_le_bytes());
        for (name, files) in &dirs {
            fstr(&mut d, name);
            d.extend_from_slice(&(files.len() as i32).to_le_bytes());
            for (f, loc) in files {
                fstr(&mut d, f);
                d.extend_from_slice(&loc.to_le_bytes());
            }
        }
        let (dir_bytes, dir_hash) = finish_index(d);
        let primary = |fd_off: u64| {
            let mut p = Vec::new();
            fstr(&mut p, mount);
            p.extend_from_slice(&o.count.unwrap_or(specs.len() as i32).to_le_bytes());
            p.extend_from_slice(&0u64.to_le_bytes()); // path hash seed
            p.extend_from_slice(&0u32.to_le_bytes()); // no path hash index
            p.extend_from_slice(&1u32.to_le_bytes()); // full directory index
            p.extend_from_slice(&(fd_off as i64).to_le_bytes());
            p.extend_from_slice(&(dir_bytes.len() as i64).to_le_bytes());
            p.extend_from_slice(&dir_hash);
            p.extend_from_slice(&0i32.to_le_bytes()); // encoded entries: none
            p.extend_from_slice(&(specs.len() as i32).to_le_bytes());
            for (i, r) in recs.iter().enumerate() {
                write_rec(&mut p, l.version, r, big_first(i));
            }
            finish_index(p)
        };
        let plen = primary(0).0.len() as u64;
        let (bytes, hash) = primary(index_offset + plen);
        primary_start = file.len();
        index_size = bytes.len() as u64;
        index_hash = hash;
        file.extend_from_slice(&bytes);
        file.extend_from_slice(&dir_bytes);
    }
    let _ = primary_start;

    if l.version >= 7 {
        file.extend_from_slice(&[0; 16]);
    }
    if l.version >= 4 {
        file.push(u8::from(l.encrypt_index));
    }
    file.extend_from_slice(&MAGIC.to_le_bytes());
    file.extend_from_slice(&l.version.to_le_bytes());
    file.extend_from_slice(&(index_offset as i64).to_le_bytes());
    file.extend_from_slice(&(index_size as i64).to_le_bytes());
    file.extend_from_slice(&index_hash);
    if l.version == 9 {
        file.push(0); // not frozen
    }
    if l.version >= 8 {
        for k in 0..l.names {
            let mut n = [0u8; 32];
            if k == 0 {
                n[..4].copy_from_slice(b"Zlib");
            }
            file.extend_from_slice(&n);
        }
    }
    file
}

fn layouts() -> Vec<Layout> {
    let mut v = Vec::new();
    for (version, names) in [(3, 0), (4, 0), (5, 0), (6, 0), (7, 0), (8, 4), (8, 5), (9, 5), (10, 5), (11, 5)] {
        v.push(Layout { version, names, encrypt_index: false });
        if version >= 4 {
            v.push(Layout { version, names, encrypt_index: true });
        }
    }
    v
}

fn text(seed: u8, n: usize) -> Vec<u8> {
    (0..n).map(|i| b"abcdefgh"[(i / 7 + seed as usize) % 8]).collect()
}

fn specs(encrypt: bool) -> Vec<Spec> {
    vec![
        Spec { path: "Chars/A/stored.uasset", data: text(1, 100), zlib: false, encrypt },
        Spec { path: "Chars/A/zlib.uexp", data: text(2, 5000), zlib: true, encrypt },
        Spec { path: "Chars/B/one_block.ubulk", data: text(3, 600), zlib: true, encrypt },
        Spec { path: "root.txt", data: text(4, 17), zlib: false, encrypt: false },
        Spec { path: "Chars/B/empty.bin", data: Vec::new(), zlib: false, encrypt: false },
    ]
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("mvs-pak-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn check_all(set: &PakSet, mount: &str, specs: &[Spec]) {
    for s in specs {
        let full = format!("{mount}{}", s.path);
        let e = set.entry(&full.to_uppercase()).unwrap_or_else(|| panic!("no entry {full}"));
        assert_eq!(e.path, full);
        assert_eq!(e.uncompressed_size, s.data.len() as u64);
        assert_eq!(set.read(&full).unwrap(), s.data, "{full}");
        if s.data.len() > 40 {
            assert_eq!(set.read_range(&full, 30, 10).unwrap(), s.data[30..40], "{full} range");
        }
    }
}

#[test]
fn every_version_reads() {
    let dir = tmp("versions");
    for (i, l) in layouts().into_iter().enumerate() {
        let sp = specs(l.encrypt_index);
        let path = dir.join(format!("m{i}.pak"));
        std::fs::write(&path, build(l, "../../../Mod/", &sp, Opts::default())).unwrap();
        let set = PakSet::open(&[path], &key()).unwrap_or_else(|e| panic!("{l:?}: {e}"));
        assert_eq!(set.len(), sp.len(), "{l:?}");
        check_all(&set, "Mod/", &sp);
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_mod_wins_over_the_base_by_path_without_case() {
    let dir = tmp("override");
    let base = vec![
        Spec { path: "Content/Chars/Body.uasset", data: text(1, 3000), zlib: true, encrypt: true },
        Spec { path: "Content/Chars/Only.uasset", data: text(2, 50), zlib: false, encrypt: true },
    ];
    let modp = vec![
        Spec { path: "content/chars/BODY.uasset", data: text(9, 2500), zlib: true, encrypt: false },
        Spec { path: "Content/New.uasset", data: text(5, 10), zlib: false, encrypt: false },
    ];
    let a = dir.join("base.pak");
    let b = dir.join("mod4.pak");
    let c = dir.join("mod8.pak");
    std::fs::write(
        &a,
        build(Layout { version: 11, names: 5, encrypt_index: true }, "../../../Game/", &base, Opts::default()),
    )
    .unwrap();
    std::fs::write(
        &b,
        build(Layout { version: 4, names: 0, encrypt_index: false }, "../../../Game/", &modp, Opts::default()),
    )
    .unwrap();
    let mod2 = vec![Spec { path: "Content/chars/body.uasset", data: text(7, 40), zlib: false, encrypt: false }];
    std::fs::write(
        &c,
        build(Layout { version: 8, names: 4, encrypt_index: false }, "../../../Game/", &mod2, Opts::default()),
    )
    .unwrap();

    let set = PakSet::open(&[a.clone(), b.clone()], &key()).unwrap();
    assert_eq!(set.len(), 3);
    assert_eq!(set.read("Game/Content/Chars/Body.uasset").unwrap(), modp[0].data);
    assert_eq!(set.entry("Game/Content/Chars/Body.uasset").unwrap().pak, 1);
    assert_eq!(set.read("Game/Content/Chars/Only.uasset").unwrap(), base[1].data);
    assert_eq!(set.read("Game/Content/New.uasset").unwrap(), modp[1].data);
    // a later mod wins over an earlier one
    let set = PakSet::open(&[a.clone(), b.clone(), c.clone()], &key()).unwrap();
    assert_eq!(set.read("Game/Content/Chars/Body.uasset").unwrap(), mod2[0].data);
    let body = set.entry("Game/Content/Chars/Body.uasset").unwrap();
    // (the file keeps the lowest pak's spelling)
    assert_eq!((body.pak, body.path.as_str()), (2, "Game/Content/Chars/Body.uasset"));
    // opened like the set (its key), a mod's path left out: the lower pak's stays, a new path is gone
    let base_only = PakSet::open(std::slice::from_ref(&a), &key()).unwrap();
    let skip = |p: usize, path: &str| p >= 1 && path.to_lowercase().contains("body");
    let set = base_only.open_like(&[a, b.clone(), c], &skip).unwrap();
    assert_eq!(set.read("Game/Content/Chars/Body.uasset").unwrap(), base[0].data);
    assert_eq!(set.read("Game/Content/New.uasset").unwrap(), modp[1].data);
    let set = base_only.open_like(&[b], &|_, p| p.ends_with("New.uasset")).unwrap();
    assert_eq!(set.len(), 1);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn damaged_paks_are_errors() {
    let dir = tmp("damaged");
    let path = dir.join("x.pak");
    let probe = |bytes: &[u8]| -> Result<(), String> {
        std::fs::write(&path, bytes).unwrap();
        let set = PakSet::open(std::slice::from_ref(&path), &key()).map_err(|e| e.to_string())?;
        let paths: Vec<String> = set.paths().map(str::to_string).collect();
        for p in paths {
            set.read(&p).map_err(|e| e.to_string())?;
        }
        Ok(())
    };
    for l in [
        Layout { version: 3, names: 0, encrypt_index: false },
        Layout { version: 4, names: 0, encrypt_index: false },
        Layout { version: 8, names: 5, encrypt_index: true },
        Layout { version: 9, names: 5, encrypt_index: false },
        Layout { version: 11, names: 5, encrypt_index: false },
        Layout { version: 11, names: 5, encrypt_index: true },
    ] {
        let sp = specs(l.encrypt_index);
        let good = build(l, "../../../M/", &sp, Opts::default());
        assert!(probe(&good).is_ok(), "{l:?}");
        // every truncation lacks its footer or its index
        for n in (0..good.len()).filter(|&n| n % 5 == 0 || n + 260 > good.len()) {
            if l.version == 8 && l.names == 5 && n == good.len() - 32 {
                continue; // a v8 pak of 4 names: the same bytes
            }
            assert!(probe(&good[..n]).is_err(), "{l:?} cut at {n} of {}", good.len());
        }
        // every byte garbled in turn: an error or a pak that still reads, never a panic
        for at in (0..good.len()).filter(|&at| at % 7 == 0 || at + 260 > good.len()) {
            for x in [0xFFu8, 0x01] {
                let mut b = good.clone();
                b[at] ^= x;
                let _ = probe(&b);
            }
        }
        // sizes the index claims that the file cannot hold
        let big = build(l, "../../../M/", &sp, Opts { count: Some(i32::MAX), ..Opts::default() });
        assert!(probe(&big).is_err(), "{l:?} huge count");
        let big = build(l, "../../../M/", &sp, Opts { big_size: true, ..Opts::default() });
        assert!(probe(&big).is_err(), "{l:?} huge entry size");
    }
    // not a pak at all
    assert!(probe(&[0u8; 5]).is_err());
    assert!(probe(&vec![0xAB; 5000]).is_err());
    // a version this reader does not know
    let mut good =
        build(Layout { version: 11, names: 5, encrypt_index: false }, "../../../M/", &specs(false), Opts::default());
    let at = good.len() - 221 + 17 + 4;
    good[at..at + 4].copy_from_slice(&12i32.to_le_bytes());
    assert!(probe(&good).unwrap_err().contains("version 12"));
    std::fs::remove_dir_all(&dir).unwrap();
}

// ---- the beta's paks and the player's mods: skipped when the folders are absent ----

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn paks_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("MVS_PAKS") {
        return Some(PathBuf::from(d));
    }
    let text = std::fs::read_to_string(root().join("content/local.json")).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    let d = PathBuf::from(v.get("paks")?.as_str()?);
    d.is_dir().then_some(d)
}

fn beta() -> Option<(Vec<PathBuf>, AesKey)> {
    let dir = paks_dir()?;
    let key = setup::key_from_exe(&setup::exe_beside_paks(&dir)).ok()?;
    Some((pak_files_in(&dir).ok()?, key))
}

#[test]
fn a_written_mod_wins_over_a_beta_pak() {
    let Some((files, key)) = beta() else {
        eprintln!("no paks folder (MVS_PAKS or content/local.json \"paks\"): skipped");
        return;
    };
    let base = PakSet::open(&files, &key).unwrap();
    let shared = base.entries()[base.len() / 2].path.clone();
    let other = base.entries()[base.len() / 3].path.clone();
    let dir = tmp("beta-mod");
    let sp = vec![
        Spec {
            path: Box::leak(shared.to_uppercase().into_boxed_str()),
            data: text(3, 4321),
            zlib: true,
            encrypt: false,
        },
        Spec { path: "Mod/Brand/New.uasset", data: text(1, 77), zlib: false, encrypt: false },
    ];
    let m = dir.join("Some Mod_P.pak");
    std::fs::write(&m, build(Layout { version: 4, names: 0, encrypt_index: false }, "../../../", &sp, Opts::default()))
        .unwrap();
    let mut all = files.clone();
    all.push(m);
    let set = PakSet::open(&all, &key).unwrap();
    assert_eq!(set.len(), base.len() + 1);
    assert_eq!(set.entry(&shared).unwrap().pak, files.len());
    assert_eq!(set.read(&shared).unwrap(), sp[0].data);
    assert_eq!(set.read("Mod/Brand/New.uasset").unwrap(), sp[1].data);
    assert_eq!(set.read(&other).unwrap(), base.read(&other).unwrap());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The pak version in a file's footer, read apart from the reader.
fn version_of(path: &Path) -> i32 {
    let b = std::fs::read(path).unwrap();
    let tail = &b[b.len().saturating_sub(222)..];
    let at = (0..tail.len().saturating_sub(8)).find(|&i| tail[i..i + 4] == MAGIC.to_le_bytes()).unwrap();
    i32::from_le_bytes(tail[at + 4..at + 8].try_into().unwrap())
}

/// Every `.pak` of the user's mods folder (`MVS_MODS`, else the tree's `.dev/mods`), over the beta's paks when
/// they are at hand, every entry of it read.
#[test]
fn the_users_mods_open_and_read() {
    let mods = std::env::var_os("MVS_MODS")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.dev/mods"));
    let mods = mods.as_path();
    if !mods.is_dir() {
        eprintln!("no mods folder at {}: skipped", mods.display());
        return;
    }
    let beta = beta();
    if beta.is_none() {
        eprintln!("no beta paks: each mod opened alone");
    }
    let (base_files, key) = beta.unwrap_or((Vec::new(), key()));
    let mut paks: Vec<PathBuf> = Vec::new();
    for d in std::fs::read_dir(mods).unwrap().flatten() {
        if d.path().is_dir() {
            for f in std::fs::read_dir(d.path()).unwrap().flatten() {
                if f.path().extension().is_some_and(|e| e == "pak") {
                    paks.push(f.path());
                }
            }
        }
    }
    paks.sort();
    for p in paks {
        let mut files = base_files.clone();
        files.push(p.clone());
        let set = PakSet::open(&files, &key).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        let mut n = 0;
        let mut bytes = 0u64;
        for e in set.entries().iter().filter(|e| e.pak == base_files.len()) {
            bytes += set.read(&e.path).unwrap_or_else(|er| panic!("{}: {er}", e.path)).len() as u64;
            n += 1;
        }
        let first = set.entries().iter().find(|e| e.pak == base_files.len()).map(|e| e.path.clone());
        eprintln!("{}: v{}, {n} entries, {bytes} bytes, first {first:?}", p.display(), version_of(&p));
    }
}
