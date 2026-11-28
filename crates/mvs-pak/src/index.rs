//! One pak's footer, primary index and full directory index, read, decrypted and checked; its entry records decoded.

use std::fs::File;
use std::path::Path;

use aes::Aes256;
use aes::cipher::BlockDecrypt;
use aes::cipher::inout::InOutBuf;
use sha1::{Digest, Sha1};

use crate::{PakError, Result};

pub(crate) const MAGIC: u32 = 0x5A6F_12E1;

pub(crate) fn align16(n: u64) -> u64 {
    (n + 15) & !15
}

/// AES-256-ECB in place; `data` is whole 16-byte blocks.
pub(crate) fn aes_decrypt(cipher: &Aes256, data: &mut [u8]) -> std::result::Result<(), String> {
    if !data.len().is_multiple_of(16) {
        return Err(format!("encrypted block of {} bytes, not a multiple of 16", data.len()));
    }
    let (blocks, _) = InOutBuf::from(data).into_chunks();
    cipher.decrypt_blocks_inout(blocks);
    Ok(())
}

/// Fills `buf` from `file` at `offset` (a positioned read: it moves no cursor another reader depends on).
pub(crate) fn read_at(file: &File, buf: &mut [u8], offset: u64) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::FileExt;
        let mut done = 0;
        while done < buf.len() {
            let n = file.seek_read(&mut buf[done..], offset + done as u64)?;
            if n == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    format!("read past the end at {}", offset + done as u64),
                ));
            }
            done += n;
        }
        Ok(())
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileExt;
        file.read_exact_at(buf, offset)
    }
}

/// A little-endian reader over a slice; every read is bounds-checked.
pub(crate) struct Reader<'a> {
    pub b: &'a [u8],
    pub p: usize,
}

impl<'a> Reader<'a> {
    pub fn new(b: &'a [u8]) -> Reader<'a> {
        Reader { b, p: 0 }
    }
    pub fn bytes(&mut self, n: usize) -> std::result::Result<&'a [u8], String> {
        let s = self
            .b
            .get(self.p..self.p.checked_add(n).ok_or("length overflows")?)
            .ok_or_else(|| format!("read of {n} bytes at {} past the end of {}", self.p, self.b.len()))?;
        self.p += n;
        Ok(s)
    }
    fn arr<const N: usize>(&mut self) -> std::result::Result<[u8; N], String> {
        Ok(self.bytes(N)?.try_into().unwrap())
    }
    pub fn u8(&mut self) -> std::result::Result<u8, String> {
        Ok(self.arr::<1>()?[0])
    }
    pub fn u32(&mut self) -> std::result::Result<u32, String> {
        Ok(u32::from_le_bytes(self.arr()?))
    }
    pub fn i32(&mut self) -> std::result::Result<i32, String> {
        Ok(i32::from_le_bytes(self.arr()?))
    }
    pub fn u64(&mut self) -> std::result::Result<u64, String> {
        Ok(u64::from_le_bytes(self.arr()?))
    }
    /// A signed 64-bit size or offset; a negative one is refused.
    pub fn i64(&mut self) -> std::result::Result<u64, String> {
        let at = self.p;
        let v = i64::from_le_bytes(self.arr()?);
        u64::try_from(v).map_err(|_| format!("64-bit value {v} out of range at {at}"))
    }
    /// An FString: a negative length is UTF-16 code units, a positive one Latin-1 bytes; trailing NULs dropped.
    pub fn fstr(&mut self) -> std::result::Result<String, String> {
        let n = self.i32()?;
        let mut s = if n < 0 {
            let units = n.unsigned_abs() as usize;
            let raw = self.bytes(units.checked_mul(2).ok_or("length overflows")?)?;
            let u: Vec<u16> = raw.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            String::from_utf16(&u).map_err(|_| "a string that is not well-formed UTF-16".to_string())?
        } else {
            self.bytes(n as usize)?.iter().map(|&c| c as char).collect()
        };
        while s.ends_with('\0') {
            s.pop();
        }
        Ok(s)
    }
}

/// An entry as decoded from the index, with its compression blocks (start / end relative to `offset`).
#[derive(Clone, Debug)]
pub(crate) struct Record {
    pub offset: u64,
    pub size: u64,
    pub uncompressed_size: u64,
    /// 0 none, else 1-based into the footer's method names.
    pub method: u32,
    pub encrypted: bool,
    pub block_size: u64,
    /// [start, end) pairs relative to `offset`. Empty when stored.
    pub blocks: Vec<(u64, u64)>,
    /// SHA1 of the first `size` stored bytes; full records only (the encoded form drops it).
    pub sha1: Option<[u8; 20]>,
}

/// A full FPakEntry record (the index's non-encoded list, and the copy before each entry's data).
pub(crate) fn read_record(r: &mut Reader<'_>) -> std::result::Result<Record, String> {
    let offset = r.i64()?;
    let size = r.i64()?;
    let uncompressed_size = r.i64()?;
    let method = r.u32()?;
    // SHA1 of the first `size` stored bytes (still encrypted when the entry is).
    let sha1: [u8; 20] = r.bytes(20)?.try_into().unwrap();
    let mut blocks = Vec::new();
    if method != 0 {
        let n = r.i32()?;
        for _ in 0..n.max(0) {
            blocks.push((r.i64()?, r.i64()?));
        }
    }
    let flags = r.u8()?;
    let block_size = u64::from(r.u32()?);
    Ok(Record {
        offset,
        size,
        uncompressed_size,
        method,
        encrypted: flags & 1 != 0,
        block_size,
        blocks,
        sha1: Some(sha1),
    })
}

/// FPakEntry's serialized size for v11: what precedes an entry's data.
pub(crate) fn header_size(method: u32, block_count: u64) -> u64 {
    8 + 8 + 8 + 4 + 20 + 1 + 4 + if method != 0 { 4 + 16 * block_count } else { 0 }
}

/// FPakFile::DecodePakEntry of 4.26: a 32-bit word of flags and counts, then 32 or 64-bit fields.
pub(crate) fn decode_entry(b: &[u8], at: usize) -> std::result::Result<Record, String> {
    let mut r = Reader { b, p: at };
    let value = r.u32()?;
    let mut block_size = if value & 0x3f == 0x3f { u64::from(r.u32()?) } else { u64::from(value & 0x3f) << 11 };
    let method = (value >> 23) & 0x3f;
    let mut read =
        |is32: bool| -> std::result::Result<u64, String> { if is32 { Ok(u64::from(r.u32()?)) } else { r.u64() } };
    let offset = read(value & (1 << 31) != 0)?;
    let uncompressed_size = read(value & (1 << 30) != 0)?;
    let size = if method != 0 { read(value & (1 << 29) != 0)? } else { uncompressed_size };
    let encrypted = value & (1 << 22) != 0;
    let count = u64::from((value >> 6) & 0xffff);
    let mut blocks = Vec::with_capacity(count as usize);
    if count > 0 {
        if count == 1 {
            block_size = uncompressed_size;
        }
        let mut start = header_size(method, count);
        if count == 1 && !encrypted {
            blocks.push((start, start + size));
        } else {
            for _ in 0..count {
                let len = u64::from(r.u32()?);
                blocks.push((start, start + len));
                start += if encrypted { align16(len) } else { len };
            }
        }
    } else {
        block_size = 0;
    }
    Ok(Record { offset, size, uncompressed_size, method, encrypted, block_size, blocks, sha1: None })
}

/// One pak's index as read: the encoded entries, the full records, the directory index's bytes.
pub(crate) struct RawIndex {
    /// The mount point without "../../../", ending in "/" when not empty.
    pub mount: String,
    pub methods: Vec<String>,
    pub entry_count: u32,
    pub encoded: Vec<u8>,
    /// The full records as stored (v11 layout, blocks relative to the entry), and where each starts in them.
    pub records: Vec<u8>,
    pub record_at: Vec<u32>,
    pub dir_bytes: Vec<u8>,
    /// A pak before v10: its files (path under the mount, location) in place of the directory index.
    pub legacy: Option<Vec<(String, i32)>>,
}

fn check_sha1(data: &[u8], want: &[u8], file: &Path, what: &str, encrypted: bool) -> Result<()> {
    if Sha1::digest(data).as_slice() != want {
        // The primary index is the one a wrong key fails first.
        if what == "index" && encrypted {
            return Err(PakError::Key(file.to_path_buf()));
        }
        return Err(PakError::Format(
            file.to_path_buf(),
            format!("{what}: SHA1 mismatch (wrong key, or a damaged pak)"),
        ));
    }
    Ok(())
}

/// The smallest FPakEntry record (a stored one, v3 and up).
const MIN_RECORD: usize = 8 + 8 + 8 + 4 + 20 + 1 + 4;

/// The footer layouts of the pak versions 3 to 11: (serialized size, where the magic lies in it, versions).
///
/// Rests on FPakInfo::Serialize of UE 4.26 (no pak of v5 to v7 or v9 was at hand): the footer is, in order, the key
/// guid (v7 and up, 16 bytes), the encrypted-index flag (v4 and up), the magic, the version, the index offset, size
/// and SHA1, the frozen-index flag (v9 only) and the compression method names (v8 and up: 4 of 32 bytes in the first
/// v8 paks, 5 after).
const FOOTERS: [(usize, usize, &[i32]); 6] =
    [(221, 17, &[8, 10, 11]), (222, 17, &[9]), (189, 17, &[8]), (61, 17, &[7]), (45, 1, &[4, 5, 6]), (44, 0, &[3])];
const MAX_FOOTER: u64 = 222;
const MIN_FOOTER: u64 = 44;

struct Footer {
    version: i32,
    encrypted_index: bool,
    index_offset: u64,
    index_size: u64,
    index_hash: Vec<u8>,
    methods: Vec<String>,
}

fn read_footer(fh: &File, file: &Path, file_size: u64) -> Result<Footer> {
    let io = |e| PakError::Io(file.to_path_buf(), e);
    let bad = |why: String| PakError::Format(file.to_path_buf(), why);
    if file_size < MIN_FOOTER {
        return Err(bad("too small for a pak".into()));
    }
    let mut tail = vec![0u8; file_size.min(MAX_FOOTER) as usize];
    let at = file_size - tail.len() as u64;
    read_at(fh, &mut tail, at).map_err(io)?;
    let mut unknown: Option<i32> = None;
    for (size, magic_at, versions) in FOOTERS {
        if size > tail.len() {
            continue;
        }
        let start = tail.len() - size;
        let mut f = Reader::new(&tail);
        f.p = start + magic_at;
        if f.u32().map_err(bad)? != MAGIC {
            continue;
        }
        let version = f.i32().map_err(bad)?;
        if !versions.contains(&version) {
            unknown = Some(version);
            continue;
        }
        let mut f = Reader::new(&tail);
        f.p = start;
        if version >= 7 {
            f.bytes(16).map_err(bad)?; // the key guid: the one key is the beta's
        }
        let encrypted_index = version >= 4 && f.u8().map_err(bad)? != 0;
        f.p += 8; // magic, version
        let index_offset = f.i64().map_err(bad)?;
        let index_size = f.i64().map_err(bad)?;
        let index_hash = f.bytes(20).map_err(bad)?.to_vec();
        if version == 9 && f.u8().map_err(bad)? != 0 {
            return Err(bad("a frozen index (v9), which this reader does not read".into()));
        }
        let names = match size {
            189 => 4,
            221 | 222 => 5,
            _ => 0,
        };
        let mut methods = Vec::new();
        for _ in 0..names {
            let raw = f.bytes(32).map_err(bad)?;
            let end = raw.iter().position(|&c| c == 0).unwrap_or(raw.len());
            let s: String = raw[..end].iter().map(|&c| c as char).collect();
            if !s.is_empty() {
                methods.push(s);
            }
        }
        if version < 8 {
            // the method is a flag word (1 zlib, 2 gzip, 4 custom), mapped to an index by `read_legacy_record`
            methods = vec!["zlib".into(), "gzip".into(), "custom".into()];
        }
        return Ok(Footer { version, encrypted_index, index_offset, index_size, index_hash, methods });
    }
    match unknown {
        Some(v) => Err(bad(format!("version {v}, this reader knows 3 to 11"))),
        None => Err(bad("no pak footer".into())),
    }
}

/// The mount point as the paths use it: without the leading "../" steps, a "/" after a directory.
///
/// Rests on FPakFile's MakeDirectoryFromPath of UE 4.26.
fn normalize_mount(mount_point: &str) -> String {
    let mut m = mount_point.replace('\\', "/");
    while let Some(rest) = m.strip_prefix("../").or_else(|| m.strip_prefix("./")).or_else(|| m.strip_prefix('/')) {
        m = rest.to_string();
    }
    if !m.is_empty() && !m.ends_with('/') {
        m.push('/');
    }
    m
}

/// A full FPakEntry record of the versions before 10 (FPakEntry::Serialize of UE 4.26), as a v11 record: compression
/// blocks relative to the entry (they are absolute in the versions before 5). `None` for a deleted entry (flag 2).
fn read_legacy_record(r: &mut Reader<'_>, version: i32) -> std::result::Result<Option<Record>, String> {
    let offset = r.i64()?;
    let size = r.i64()?;
    let uncompressed_size = r.i64()?;
    let method = if version >= 8 {
        r.u32()?
    } else {
        // the engine's ECompressionFlags: 0 none, 1 zlib, 2 gzip, 4 custom
        match r.i32()? {
            0 => 0,
            m if m & 1 != 0 => 1,
            m if m & 2 != 0 => 2,
            m if m & 4 != 0 => 3,
            m => return Err(format!("compression flags {m}")),
        }
    };
    let sha1: [u8; 20] = r.bytes(20)?.try_into().unwrap();
    let mut blocks = Vec::new();
    if method != 0 {
        let n = usize::try_from(r.i32()?).map_err(|_| "negative block count".to_string())?;
        if n > (r.b.len() - r.p) / 16 {
            return Err(format!("{n} compression blocks past the end of the index"));
        }
        blocks.reserve(n);
        for _ in 0..n {
            let (s, e) = (r.i64()?, r.i64()?);
            if version < 5 {
                let rel = |v: u64| v.checked_sub(offset).ok_or_else(|| format!("block offset {v} before its entry"));
                blocks.push((rel(s)?, rel(e)?));
            } else {
                blocks.push((s, e));
            }
        }
    }
    let flags = r.u8()?;
    let block_size = u64::from(r.u32()?);
    if flags & 2 != 0 {
        return Ok(None);
    }
    Ok(Some(Record {
        offset,
        size,
        uncompressed_size,
        method,
        encrypted: flags & 1 != 0,
        block_size,
        blocks,
        sha1: Some(sha1),
    }))
}

/// A record in the v11 full layout (what `read_record` reads).
fn write_record(out: &mut Vec<u8>, rec: &Record) {
    out.extend_from_slice(&(rec.offset as i64).to_le_bytes());
    out.extend_from_slice(&(rec.size as i64).to_le_bytes());
    out.extend_from_slice(&(rec.uncompressed_size as i64).to_le_bytes());
    out.extend_from_slice(&rec.method.to_le_bytes());
    out.extend_from_slice(&rec.sha1.unwrap_or([0; 20]));
    if rec.method != 0 {
        out.extend_from_slice(&(rec.blocks.len() as i32).to_le_bytes());
        for &(s, e) in &rec.blocks {
            out.extend_from_slice(&(s as i64).to_le_bytes());
            out.extend_from_slice(&(e as i64).to_le_bytes());
        }
    }
    out.push(u8::from(rec.encrypted));
    out.extend_from_slice(&(rec.block_size as u32).to_le_bytes());
}

/// The index of the versions 3 to 9: mount point, entry count, then per entry its path and its full record.
fn read_legacy_index(primary: &[u8], version: i32, methods: Vec<String>) -> std::result::Result<RawIndex, String> {
    let mut r = Reader::new(primary);
    let mount = normalize_mount(&r.fstr()?);
    let count = usize::try_from(r.i32()?).map_err(|_| "negative entry count".to_string())?;
    if count > (primary.len() - r.p) / (4 + MIN_RECORD) {
        return Err(format!("{count} entries do not fit the index of {} bytes", primary.len()));
    }
    // a path listed twice: the later one stands
    let mut by_path: std::collections::BTreeMap<String, Record> = std::collections::BTreeMap::new();
    for _ in 0..count {
        let name = r.fstr()?;
        match read_legacy_record(&mut r, version)? {
            Some(rec) => {
                by_path.insert(name, rec);
            }
            None => {
                by_path.remove(&name);
            }
        }
    }
    let mut records = Vec::new();
    let mut record_at = Vec::with_capacity(by_path.len());
    let mut files = Vec::with_capacity(by_path.len());
    for (i, (name, rec)) in by_path.into_iter().enumerate() {
        record_at.push(u32::try_from(records.len()).map_err(|_| "index too large".to_string())?);
        write_record(&mut records, &rec);
        files.push((name, -(i as i32) - 1));
    }
    Ok(RawIndex {
        mount,
        methods,
        entry_count: files.len() as u32,
        encoded: Vec::new(),
        records,
        record_at,
        dir_bytes: Vec::new(),
        legacy: Some(files),
    })
}

/// Reads one pak's footer, primary index and full directory index (v10, v11), or its whole index (v3 to v9).
pub(crate) fn read_raw_index(fh: &File, file: &Path, cipher: &Aes256) -> Result<RawIndex> {
    let io = |e| PakError::Io(file.to_path_buf(), e);
    let bad = |why: String| PakError::Format(file.to_path_buf(), why);
    let file_size = fh.metadata().map_err(io)?.len();
    let Footer { version, encrypted_index, index_offset, index_size, index_hash, methods } =
        read_footer(fh, file, file_size)?;

    let read_dec = |off: u64, size: u64| -> Result<Vec<u8>> {
        if off.checked_add(size).is_none_or(|e| e > file_size) {
            return Err(bad(format!("index part at {off} of {size} bytes past the end")));
        }
        let mut b = vec![0u8; size as usize];
        read_at(fh, &mut b, off).map_err(io)?;
        if encrypted_index {
            aes_decrypt(cipher, &mut b).map_err(bad)?;
        }
        Ok(b)
    };
    let primary = read_dec(index_offset, index_size)?;
    check_sha1(&primary, &index_hash, file, "index", encrypted_index)?;
    if version < 10 {
        return read_legacy_index(&primary, version, methods).map_err(bad);
    }
    let mut r = Reader::new(&primary);
    let mount_point = r.fstr().map_err(bad)?;
    let mount = normalize_mount(&mount_point);
    let entry_count = u32::try_from(r.i32().map_err(bad)?).map_err(|_| bad("negative entry count".into()))?;
    let _path_hash_seed = r.u64().map_err(bad)?;
    if r.u32().map_err(bad)? != 0 {
        // the path hash index: offset, size, SHA1 (not read: the directory index names every path)
        r.bytes(8 + 8 + 20).map_err(bad)?;
    }
    if r.u32().map_err(bad)? == 0 {
        return Err(bad("no full directory index".into()));
    }
    let fd_off = r.i64().map_err(bad)?;
    let fd_size = r.i64().map_err(bad)?;
    let fd_hash = r.bytes(20).map_err(bad)?.to_vec();
    let n = r.i32().map_err(bad)?;
    let encoded = r.bytes(usize::try_from(n).map_err(|_| bad("negative encoded size".into()))?).map_err(bad)?.to_vec();
    let n_records = usize::try_from(r.i32().map_err(bad)?).unwrap_or(0);
    if n_records > (primary.len() - r.p) / MIN_RECORD {
        return Err(bad(format!("{n_records} full records do not fit the index")));
    }
    let rec_start = r.p;
    let mut record_at = Vec::with_capacity(n_records);
    for _ in 0..n_records {
        record_at.push((r.p - rec_start) as u32);
        read_record(&mut r).map_err(bad)?;
    }
    let records = primary[rec_start..r.p].to_vec();

    let dir_bytes = read_dec(fd_off, fd_size)?;
    check_sha1(&dir_bytes, &fd_hash, file, "directory index", encrypted_index)?;
    // every file of the directory index takes at least a name's length word and a location
    if entry_count as usize > dir_bytes.len() / 8 {
        return Err(bad(format!("{entry_count} entries do not fit a directory index of {} bytes", dir_bytes.len())));
    }
    Ok(RawIndex { mount, methods, entry_count, encoded, records, record_at, dir_bytes, legacy: None })
}

/// Checks a record against the pak's size before any of its bytes are read or allocated for.
pub(crate) fn check_record(rec: &Record, file_size: u64) -> std::result::Result<(), String> {
    /// The most bytes one entry holds (the build's largest is far under it).
    const MAX_ENTRY: u64 = 1 << 31;
    if rec.uncompressed_size > MAX_ENTRY {
        return Err(format!("{} bytes, more than the {MAX_ENTRY} a read takes", rec.uncompressed_size));
    }
    let room = file_size.checked_sub(rec.offset).ok_or("its data starts past the end of the pak")?;
    if rec.method == 0 {
        if rec.uncompressed_size != rec.size {
            return Err(format!("stored entry of {} bytes with size {}", rec.uncompressed_size, rec.size));
        }
        let span = if rec.encrypted { align16(rec.size) } else { rec.size };
        if header_size(0, 0).checked_add(span).is_none_or(|n| n > room) {
            return Err("its data runs past the end of the pak".into());
        }
        return Ok(());
    }
    // (the blocks lie one after another: a read takes a run of them as one span from the first's start)
    let mut before = 0;
    for &(s, e) in &rec.blocks {
        // zlib may grow a block a little; the stored extent of an encrypted one is padded to 16
        if s > e || e > room || e - s > rec.block_size.saturating_mul(2).saturating_add(1024) {
            return Err(format!("block [{s}, {e}) is not inside its entry or its block size {}", rec.block_size));
        }
        if s < before {
            return Err(format!("block [{s}, {e}) starts before the end of the block ahead of it"));
        }
        before = e;
    }
    Ok(())
}

/// Calls `f` per file of a pak's full directory index, in index order, with its directory (mount point joined, ''
/// for the mount's root), name and location.
pub(crate) fn each_file(ix: &RawIndex, mut f: impl FnMut(&str, String, i32)) -> std::result::Result<u64, String> {
    if let Some(files) = &ix.legacy {
        // a pak before v10 lists its files by path under the mount point, in one directory
        for (file, loc) in files {
            f(&ix.mount, file.clone(), *loc);
        }
        return Ok(files.len() as u64);
    }
    let mut d = Reader::new(&ix.dir_bytes);
    let mut n = 0;
    let mut dir = String::new();
    for _ in 0..d.i32()?.max(0) {
        let name = d.fstr()?;
        dir.clear();
        dir.push_str(&ix.mount);
        if name != "/" {
            dir.push_str(&name);
        }
        for _ in 0..d.i32()?.max(0) {
            let file = d.fstr()?;
            let loc = d.i32()?;
            f(&dir, file, loc);
            n += 1;
        }
    }
    Ok(n)
}

/// The record at an index location: >= 0 decoded from the encoded entries, < 0 a full record.
pub(crate) fn entry_at(
    encoded: &[u8],
    records: &[u8],
    record_at: &[u32],
    loc: i32,
) -> std::result::Result<Record, String> {
    if loc >= 0 {
        return decode_entry(encoded, loc as usize);
    }
    let i = (-(i64::from(loc)) - 1) as usize;
    let at = *record_at.get(i).ok_or_else(|| format!("bad entry location {loc}"))?;
    let mut r = Reader { b: records, p: at as usize };
    read_record(&mut r)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A compressed entry's blocks lie one after another; one that starts inside or ahead of the block before it
    /// is refused before any read slices by them.
    #[test]
    fn blocks_out_of_order_are_refused() {
        let rec = |blocks: Vec<(u64, u64)>| Record {
            offset: 0,
            size: 300,
            uncompressed_size: 3 * 65536,
            method: 1,
            encrypted: false,
            block_size: 65536,
            blocks,
            sha1: None,
        };
        assert!(check_record(&rec(vec![(100, 200), (200, 300), (300, 400)]), 1000).is_ok());
        assert!(check_record(&rec(vec![(300, 400), (200, 300), (100, 200)]), 1000).is_err());
        assert!(check_record(&rec(vec![(100, 200), (150, 300), (300, 400)]), 1000).is_err());
    }
}
