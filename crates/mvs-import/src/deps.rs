//! A pack's dependency file (`<pack>.deps`, beside it in the store folder): what each entry's build read, as
//! `mvs_pak::deps` recorded it (package bases and store entry keys). The mod import reads it to rebuild only the
//! entries a mod reaches (`crate::mods`). A pack of a kind the sim reads has none, nor one written before the record.
//!
//! An item whose build failed is kept too, flagged: it is not in the pack, and a mod import rebuilds it only when a
//! mod reaches what it read (an item in neither is one the kind's list finds only with the mods).
//!
//! Format: "MVSDEPS1", then one zstd frame of (little-endian): u32 key count, per key (u32 length, UTF-8); u32 entry
//! count, per entry in path order (u32 length, path UTF-8, u8 1 when its build failed else 0, u32 key count, the
//! keys' u32 indexes).

use std::path::Path;

use indexmap::IndexMap;
use mvs_pak::deps::Reads;
use mvs_store::StoreError;
use mvs_store::manage::{rename_retry, write_synced};

const HEAD: &[u8; 8] = b"MVSDEPS1";
/// The most bytes a dependency file decodes to (far above the largest kind's: ~2 MB for every kind at once).
const MAX_DECODED: usize = 1 << 30;

/// A pack's dependency file as read: the keys, and per entry path the indexes of its keys.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Deps {
    pub keys: Vec<String>,
    pub entries: IndexMap<String, DepEntry>,
}

/// One item of a dependency file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DepEntry {
    pub keys: Vec<u32>,
    /// Its build failed: the pack has no entry for it.
    pub failed: bool,
}

impl Deps {
    /// The keys entry `path` read (none for a path it does not hold).
    pub fn reads_of<'a>(&'a self, path: &str) -> impl Iterator<Item = &'a str> + 'a {
        let ix: &'a [u32] = self.entries.get(path).map_or(&[], |e| e.keys.as_slice());
        ix.iter().filter_map(|&i| self.keys.get(i as usize).map(String::as_str))
    }
}

/// The bytes of the dependency file of the entries built and the items that failed (each path once; sorted by path
/// here).
pub fn encode(entries: &[(String, Reads)], failed: &[(String, Reads)]) -> Vec<u8> {
    let mut order: Vec<(&String, &Reads, bool)> =
        entries.iter().map(|(p, r)| (p, r, false)).chain(failed.iter().map(|(p, r)| (p, r, true))).collect();
    order.sort_by(|a, b| mvs_pak::cmp_utf16(a.0, b.0));
    let mut keys: IndexMap<&str, u32> = IndexMap::new();
    for (_, r, _) in &order {
        for k in r.iter() {
            let n = keys.len() as u32;
            keys.entry(k).or_insert(n);
        }
    }
    let mut out = Vec::new();
    let put = |out: &mut Vec<u8>, n: usize| out.extend_from_slice(&(n as u32).to_le_bytes());
    put(&mut out, keys.len());
    for k in keys.keys() {
        put(&mut out, k.len());
        out.extend_from_slice(k.as_bytes());
    }
    put(&mut out, order.len());
    for (p, r, failed) in &order {
        put(&mut out, p.len());
        out.extend_from_slice(p.as_bytes());
        out.push(u8::from(*failed));
        put(&mut out, r.len());
        for k in r.iter() {
            out.extend_from_slice(&keys[k].to_le_bytes());
        }
    }
    let mut file = HEAD.to_vec();
    file.extend(zstd::bulk::compress(&out, 3).expect("zstd compresses a buffer in memory"));
    file
}

/// Reads a dependency file's bytes; an error says what is wrong (a file of another format, cut short, damaged).
pub fn decode(bytes: &[u8]) -> Result<Deps, String> {
    let body = bytes.strip_prefix(HEAD).ok_or("not a dependency file (no MVSDEPS1)")?;
    let raw = zstd::stream::decode_all(std::io::Read::take(body, MAX_DECODED as u64 + 1))
        .map_err(|e| format!("zstd: {e}"))?;
    if raw.len() > MAX_DECODED {
        return Err("decodes past its bound".into());
    }
    let mut at = 0usize;
    let u32_at = |at: &mut usize| -> Result<u32, String> {
        let b = raw.get(*at..*at + 4).ok_or("cut short")?;
        *at += 4;
        Ok(u32::from_le_bytes(b.try_into().unwrap_or_default()))
    };
    let text = |at: &mut usize, n: usize| -> Result<String, String> {
        let b = raw.get(*at..(*at).checked_add(n).ok_or("cut short")?).ok_or("cut short")?;
        *at += n;
        String::from_utf8(b.to_vec()).map_err(|_| "a key that is not UTF-8".to_string())
    };
    let nkeys = u32_at(&mut at)? as usize;
    let mut keys = Vec::with_capacity(nkeys.min(raw.len() / 4));
    for _ in 0..nkeys {
        let n = u32_at(&mut at)? as usize;
        keys.push(text(&mut at, n)?);
    }
    let nentries = u32_at(&mut at)? as usize;
    let mut entries = IndexMap::with_capacity(nentries.min(raw.len() / 8));
    for _ in 0..nentries {
        let n = u32_at(&mut at)? as usize;
        let path = text(&mut at, n)?;
        let failed = match raw.get(at) {
            Some(0) => false,
            Some(1) => true,
            Some(f) => return Err(format!("{path}: flag {f}")),
            None => return Err("cut short".into()),
        };
        at += 1;
        let m = u32_at(&mut at)? as usize;
        let mut ix = Vec::with_capacity(m.min(raw.len() / 4));
        for _ in 0..m {
            let i = u32_at(&mut at)?;
            if i as usize >= keys.len() {
                return Err(format!("{path}: key {i} of {}", keys.len()));
            }
            ix.push(i);
        }
        entries.insert(path, DepEntry { keys: ix, failed });
    }
    if at != raw.len() {
        return Err(format!("{} bytes after the last entry", raw.len() - at));
    }
    Ok(Deps { keys, entries })
}

/// Writes the dependency file `file` (a temp file flushed, then renamed into place).
pub fn write(file: &Path, entries: &[(String, Reads)], failed: &[(String, Reads)]) -> Result<(), StoreError> {
    let tmp = file.with_file_name(format!("{}.tmp", file.file_name().unwrap_or_default().to_string_lossy()));
    write_synced(&tmp, &encode(entries, failed))?;
    rename_retry(&tmp, file)
}

/// The dependency file of the pack `pack` in `dir`, `None` when there is none or it does not read.
pub fn read(dir: &Path, pack: &str) -> Option<Deps> {
    let bytes = std::fs::read(dir.join(mvs_store::manage::deps_file(pack))).ok()?;
    decode(&bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_damage() {
        let entries = vec![
            ("/B.B".to_string(), Reads::from_keys(["game/b", "game/shared"])),
            ("/A.A".to_string(), Reads::from_keys(["@fighter:/F.F", "game/shared"])),
            ("/C.C".to_string(), Reads::default()),
        ];
        let failed = vec![("/AB.AB".to_string(), Reads::from_keys(["game/x"]))];
        let bytes = encode(&entries, &failed);
        let d = decode(&bytes).unwrap();
        assert_eq!(d.entries.keys().collect::<Vec<_>>(), ["/A.A", "/AB.AB", "/B.B", "/C.C"]);
        assert!(d.entries["/AB.AB"].failed && !d.entries["/A.A"].failed);
        assert_eq!(d.reads_of("/AB.AB").collect::<Vec<_>>(), ["game/x"]);
        assert_eq!(d.reads_of("/A.A").collect::<Vec<_>>(), ["@fighter:/F.F", "game/shared"]);
        assert_eq!(d.reads_of("/B.B").collect::<Vec<_>>(), ["game/b", "game/shared"]);
        assert_eq!(d.reads_of("/none").count(), 0);
        assert_eq!(d.keys.len(), 4);
        assert!(decode(&bytes[..bytes.len() - 3]).is_err());
        assert!(decode(b"MVSPACK2").is_err());
        let mut raw = Vec::new();
        raw.extend_from_slice(&1u32.to_le_bytes());
        raw.extend_from_slice(&u32::MAX.to_le_bytes());
        let mut f = HEAD.to_vec();
        f.extend(zstd::bulk::compress(&raw, 3).unwrap());
        assert!(decode(&f).is_err());
    }
}
