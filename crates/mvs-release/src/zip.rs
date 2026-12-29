//! Zip files as a release uses them: the packing tool's writer (deflated entries, no zip64), and one reader for the
//! guard (in memory), the updater (to files) and the launcher's mods (one entry at a time): its central directory
//! read with Zip64, each entry stored or deflated and checked against its CRC-32. Encrypted entries and other
//! methods are refused.

use std::fs::File;
use std::io::{BufReader, BufWriter, Cursor, Read, Seek, SeekFrom, Write};
use std::path::Path;

use flate2::Compression;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;

const LOCAL_SIG: u32 = 0x0403_4b50;
const CENTRAL_SIG: u32 = 0x0201_4b50;
const END_SIG: u32 = 0x0605_4b50;
const ZIP64_LOCATOR: u32 = 0x0706_4b50;
const ZIP64_END: u32 = 0x0606_4b50;
/// General purpose flag bit 11: the name is UTF-8.
const UTF8_NAME: u16 = 1 << 11;
const STORED: u16 = 0;
const DEFLATED: u16 = 8;

/// One file of a zip: its name (`/` between folders) and its bytes; `executable` marks a Unix program (the Linux
/// relay), which keeps its mode where the unpacker reads Unix modes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub data: Vec<u8>,
    pub executable: bool,
}

/// A name's folder and file parts, refused when it is not a plain relative path inside the zip's folder: a leading
/// slash, a `.` or `..` part, a drive (`:`), or a part ending in `.` or a space (Windows drops those, so `data.` would
/// land on `data`).
pub fn parts(name: &str) -> Result<Vec<&str>, String> {
    let bad = || format!("zip: {name} is not a relative path inside the folder");
    if name.starts_with(['/', '\\']) {
        return Err(bad());
    }
    let parts: Vec<&str> = name.split(['/', '\\']).filter(|s| !s.is_empty()).collect();
    if parts.is_empty() || parts.iter().any(|s| *s == "." || *s == ".." || s.contains(':') || s.ends_with(['.', ' '])) {
        return Err(bad());
    }
    Ok(parts)
}

// ---------------------------------------------------------------------------------------------------------------
// The writer

/// The DOS time and date of now, local time as a zip stores it (unpackers read it as their local time).
#[cfg(windows)]
fn dos_now() -> (u16, u16) {
    // SAFETY: GetLocalTime only writes the SYSTEMTIME it returns.
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    let y = t.wYear.clamp(1980, 2107);
    ((t.wHour << 11) | (t.wMinute << 5) | (t.wSecond / 2), ((y - 1980) << 9) | (t.wMonth << 5) | t.wDay)
}

/// Elsewhere (no local time read): 1980-01-01, the first DOS date.
#[cfg(not(windows))]
fn dos_now() -> (u16, u16) {
    (0, 1 << 5 | 1)
}

/// A size or offset below 0xFFFFFFFF, the zip64 marker.
fn below_zip64(v: usize) -> Option<u32> {
    u32::try_from(v).ok().filter(|&v| v != u32::MAX)
}

fn u16le(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn u32le(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

/// A zip of `entries`, each deflated at the best level.
pub fn write(entries: &[Entry]) -> Result<Vec<u8>, String> {
    let too_big = |what: &str| format!("zip: {what} is past 4 GiB (no zip64 here)");
    let (time, date) = dos_now();
    let mut out = Vec::new();
    let mut central = Vec::new();
    for e in entries {
        if e.name.contains('\\') {
            return Err(format!("zip: {} has a backslash", e.name));
        }
        parts(&e.name)?;
        let mut enc = DeflateEncoder::new(Vec::new(), Compression::best());
        enc.write_all(&e.data).map_err(|err| format!("zip: {}: {err}", e.name))?;
        let packed = enc.finish().map_err(|err| format!("zip: {}: {err}", e.name))?;
        let mut crc = flate2::Crc::new();
        crc.update(&e.data);
        let size = below_zip64(e.data.len()).ok_or_else(|| too_big(&e.name))?;
        let csize = below_zip64(packed.len()).ok_or_else(|| too_big(&e.name))?;
        let offset = below_zip64(out.len()).ok_or_else(|| too_big("the zip"))?;
        let name_len = u16::try_from(e.name.len()).map_err(|_| format!("zip: {} is too long a name", e.name))?;

        u32le(&mut out, LOCAL_SIG);
        u16le(&mut out, 20);
        u16le(&mut out, UTF8_NAME);
        u16le(&mut out, DEFLATED);
        u16le(&mut out, time);
        u16le(&mut out, date);
        u32le(&mut out, crc.sum());
        u32le(&mut out, csize);
        u32le(&mut out, size);
        u16le(&mut out, name_len);
        u16le(&mut out, 0);
        out.extend_from_slice(e.name.as_bytes());
        out.extend_from_slice(&packed);

        // made by Unix (3), zip 2.0: the external attributes carry the Unix mode in their high half
        let mode: u32 = if e.executable { 0o100_755 } else { 0o100_644 };
        u32le(&mut central, CENTRAL_SIG);
        u16le(&mut central, 3 << 8 | 20);
        u16le(&mut central, 20);
        u16le(&mut central, UTF8_NAME);
        u16le(&mut central, DEFLATED);
        u16le(&mut central, time);
        u16le(&mut central, date);
        u32le(&mut central, crc.sum());
        u32le(&mut central, csize);
        u32le(&mut central, size);
        u16le(&mut central, name_len);
        u16le(&mut central, 0);
        u16le(&mut central, 0);
        u16le(&mut central, 0);
        u16le(&mut central, 0);
        u32le(&mut central, mode << 16);
        u32le(&mut central, offset);
        central.extend_from_slice(e.name.as_bytes());
    }
    let count = u16::try_from(entries.len())
        .ok()
        .filter(|&c| c != u16::MAX)
        .ok_or_else(|| "zip: 65535 files or more (no zip64 here)".to_owned())?;
    let cd_offset = below_zip64(out.len()).ok_or_else(|| too_big("the zip"))?;
    let cd_size = below_zip64(central.len()).ok_or_else(|| too_big("the zip's directory"))?;
    out.extend_from_slice(&central);
    u32le(&mut out, END_SIG);
    u16le(&mut out, 0);
    u16le(&mut out, 0);
    u16le(&mut out, count);
    u16le(&mut out, count);
    u32le(&mut out, cd_size);
    u32le(&mut out, cd_offset);
    u16le(&mut out, 0);
    Ok(out)
}

// ---------------------------------------------------------------------------------------------------------------
// The reader

/// An entry of the central directory.
#[derive(Debug)]
struct Item {
    attrs: u32,
    name: String,
    method: u16,
    crc: u32,
    packed: u64,
    size: u64,
    /// Its local header's offset.
    at: u64,
    executable: bool,
}

fn u16_at(b: &[u8], k: usize) -> u16 {
    u16::from_le_bytes([b[k], b[k + 1]])
}
fn u32_at(b: &[u8], k: usize) -> u32 {
    u32::from_le_bytes(b[k..k + 4].try_into().expect("four bytes"))
}
fn u64_at(b: &[u8], k: usize) -> u64 {
    u64::from_le_bytes(b[k..k + 8].try_into().expect("eight bytes"))
}

fn io(e: std::io::Error) -> String {
    format!("zip: {e}")
}

/// The most a central directory may hold, checked before it is read into memory.
#[derive(Clone, Copy)]
struct Most {
    bytes: u64,
    records: u64,
}
const ANY: Most = Most { bytes: u64::MAX, records: u64::MAX };

/// The central directory's entries.
fn directory<R: Read + Seek>(f: &mut R, most: Most) -> Result<Vec<Item>, String> {
    let len = f.seek(SeekFrom::End(0)).map_err(io)?;
    // (the end record is 22 bytes and a comment of at most 65535 after it; the Zip64 locator 20 before it)
    let tail_len = len.min(22 + 65_535 + 20);
    f.seek(SeekFrom::Start(len - tail_len)).map_err(io)?;
    let mut tail = vec![0u8; usize::try_from(tail_len).expect("under 64 KiB")];
    f.read_exact(&mut tail).map_err(io)?;
    let e = (0..tail.len().saturating_sub(21))
        .rev()
        .find(|&k| u32_at(&tail, k) == END_SIG)
        .ok_or_else(|| "zip: no end record".to_owned())?;
    let mut count = u64::from(u16_at(&tail, e + 10));
    let mut cd_size = u64::from(u32_at(&tail, e + 12));
    let mut cd_at = u64::from(u32_at(&tail, e + 16));
    if (count == 0xffff || cd_size == 0xffff_ffff || cd_at == 0xffff_ffff) && e >= 20 {
        let l = e - 20;
        if u32_at(&tail, l) == ZIP64_LOCATOR {
            f.seek(SeekFrom::Start(u64_at(&tail, l + 8))).map_err(io)?;
            let mut z = [0u8; 56];
            f.read_exact(&mut z).map_err(io)?;
            if u32_at(&z, 0) != ZIP64_END {
                return Err("zip: its Zip64 end record does not read".to_owned());
            }
            count = u64_at(&z, 32);
            cd_size = u64_at(&z, 40);
            cd_at = u64_at(&z, 48);
        }
    }
    if cd_size > most.bytes || count > most.records {
        return Err(format!(
            "zip: its list of files is over {} files and folders or {} MiB",
            most.records,
            most.bytes >> 20
        ));
    }
    if cd_at.checked_add(cd_size).is_none_or(|end| end > len) {
        return Err("zip: its central directory lies past its end".to_owned());
    }
    f.seek(SeekFrom::Start(cd_at)).map_err(io)?;
    let mut cd = vec![0u8; usize::try_from(cd_size).map_err(|_| "zip: its central directory is too large")?];
    f.read_exact(&mut cd).map_err(io)?;
    let mut out = Vec::new();
    let mut k = 0;
    for _ in 0..count {
        if k + 46 > cd.len() || u32_at(&cd, k) != CENTRAL_SIG {
            return Err("zip: a damaged central directory".to_owned());
        }
        let flags = u16_at(&cd, k + 8);
        let method = u16_at(&cd, k + 10);
        let crc = u32_at(&cd, k + 16);
        let mut packed = u64::from(u32_at(&cd, k + 20));
        let mut size = u64::from(u32_at(&cd, k + 24));
        let (n, x, c) =
            (usize::from(u16_at(&cd, k + 28)), usize::from(u16_at(&cd, k + 30)), usize::from(u16_at(&cd, k + 32)));
        let attrs = u32_at(&cd, k + 38);
        let mut at = u64::from(u32_at(&cd, k + 42));
        let end = k + 46 + n + x + c;
        if end > cd.len() {
            return Err("zip: a damaged central directory".to_owned());
        }
        let name = std::str::from_utf8(&cd[k + 46..k + 46 + n]).map_err(|_| "zip: an entry's name is not UTF-8")?;
        if flags & 1 != 0 {
            return Err(format!("zip: {name} is encrypted"));
        }
        // The Zip64 extra field: the 8-byte values of the fields that hold 0xffffffff, in this order.
        let mut ex = &cd[k + 46 + n..k + 46 + n + x];
        while ex.len() >= 4 {
            let (id, sz) = (u16_at(ex, 0), usize::from(u16_at(ex, 2)));
            let body = ex.get(4..4 + sz).ok_or_else(|| format!("zip: {name}: an extra field does not read"))?;
            if id == 1 {
                let mut p = 0;
                for v in [&mut size, &mut packed, &mut at] {
                    if *v == 0xffff_ffff {
                        *v = u64_at(body.get(p..p + 8).ok_or_else(|| format!("zip: {name}: its Zip64 field"))?, 0);
                        p += 8;
                    }
                }
            }
            ex = &ex[4 + sz..];
        }
        if [size, packed, at].contains(&0xffff_ffff) {
            return Err(format!("zip: {name}: a Zip64 marker with no Zip64 field"));
        }
        out.push(Item {
            attrs,
            name: name.to_owned(),
            method,
            crc,
            packed,
            size,
            at,
            executable: (attrs >> 16) & 0o111 != 0,
        });
        k = end;
    }
    Ok(out)
}

fn payload<R: Read + Seek>(f: &mut R, it: &Item, check_name: bool) -> Result<u64, String> {
    f.seek(SeekFrom::Start(it.at)).map_err(io)?;
    let mut h = [0u8; 30];
    f.read_exact(&mut h).map_err(io)?;
    if u32_at(&h, 0) != LOCAL_SIG {
        return Err(format!("zip: {}: a damaged local header", it.name));
    }
    let len = u16_at(&h, 26);
    if check_name {
        if usize::from(len) != it.name.len() || u16_at(&h, 6) & 1 != 0 || u16_at(&h, 8) != it.method {
            return Err(format!("zip: {}: the local header disagrees with the directory", it.name));
        }
        let mut name = vec![0; it.name.len()];
        f.read_exact(&mut name).map_err(io)?;
        if name != it.name.as_bytes() {
            return Err(format!("zip: {}: conflicting file names", it.name));
        }
    }
    let skip = u64::from(len) + u64::from(u16_at(&h, 28));
    // (an offset from a damaged or made-up Zip64 field may lie anywhere: no sum that overflows)
    it.at.checked_add(30 + skip).ok_or_else(|| format!("zip: {}: a damaged local header", it.name))
}

/// Check the declared size and CRC while streaming. Stop at the cap even if the directory lies.
fn extract<R: Read + Seek>(f: &mut R, it: &Item, out: &mut dyn Write, cap: u64) -> Result<(), String> {
    if it.size > cap {
        return Err(format!("zip: {}: larger than {cap} bytes", it.name));
    }
    let body = payload(f, it, false)?;
    f.seek(SeekFrom::Start(body)).map_err(io)?;
    let raw = f.take(it.packed);
    let mut src: Box<dyn Read + '_> = match it.method {
        STORED => Box::new(raw),
        DEFLATED => Box::new(DeflateDecoder::new(raw)),
        m => return Err(format!("zip: {}: method {m} is not read here", it.name)),
    };
    let mut crc = flate2::Crc::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut got = 0u64;
    loop {
        let n = src.read(&mut buf).map_err(|e| format!("zip: {}: {e}", it.name))?;
        if n == 0 {
            break;
        }
        got += n as u64;
        if got > cap {
            return Err(format!("zip: {}: larger than {cap} bytes", it.name));
        }
        if got > it.size {
            return Err(format!("zip: {}: longer than its size", it.name));
        }
        crc.update(&buf[..n]);
        out.write_all(&buf[..n]).map_err(io)?;
    }
    if got != it.size || crc.sum() != it.crc {
        return Err(format!("zip: {}: its size or CRC does not match", it.name));
    }
    Ok(())
}

/// Every entry of a zip in memory (folders included, their names ending in `/`), unpacked and checked.
pub fn read(zip: &[u8]) -> Result<Vec<Entry>, String> {
    let mut f = Cursor::new(zip);
    let items = directory(&mut f, ANY)?;
    let mut out = Vec::with_capacity(items.len());
    for it in &items {
        let mut data = Vec::with_capacity(usize::try_from(it.size).unwrap_or(0).min(zip.len() * 8));
        extract(&mut f, it, &mut data, u64::MAX)?;
        out.push(Entry { name: it.name.clone(), data, executable: it.executable });
    }
    Ok(out)
}

/// A file of a zip as its central directory gives it: its place in the directory (two entries may share a name),
/// its name and its unpacked size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZipEntry {
    pub index: usize,
    pub name: String,
    pub size: u64,
}

/// The files of the zip file `zip` (no folders), nothing unpacked: for a caller that picks some of them and caps
/// their sizes before it unpacks one.
pub fn entries(zip: &Path) -> Result<Vec<ZipEntry>, String> {
    let mut f = BufReader::new(File::open(zip).map_err(|e| format!("zip: {}: {e}", zip.display()))?);
    let items = directory(&mut f, ANY)?;
    Ok(items
        .into_iter()
        .enumerate()
        .filter(|(_, it)| !it.name.ends_with(['/', '\\']))
        .map(|(index, it)| ZipEntry { index, name: it.name, size: it.size })
        .collect())
}

/// A mod zip: its list of files bounded and read once, plain files and folders only.
pub struct Package {
    f: BufReader<File>,
    items: Vec<Item>,
}

/// Avoid aliases on either platform, including reserved Windows device names with extensions.
fn plain_part(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or("").trim_end().to_uppercase();
    let device = stem.strip_prefix("COM").or_else(|| stem.strip_prefix("LPT"));
    part.len() <= 255
        && !part.contains(['<', '>', '"', '|', '?', '*'])
        && !part.chars().any(char::is_control)
        && !matches!(stem.as_str(), "CON" | "NUL" | "PRN" | "AUX" | "CONIN$" | "CONOUT$")
        && !device.is_some_and(|n| matches!(n, "¹" | "²" | "³") || matches!(n.as_bytes(), [b'0'..=b'9']))
}

/// Check the destination tree before extracting. A folder may be named explicitly after its children.
fn check_paths(items: &[Item]) -> Result<(), String> {
    struct Node<'a> {
        id: usize,
        name: &'a str,
        folder: bool,
        explicit: bool,
    }
    let mut tree = std::collections::BTreeMap::new();
    for it in items {
        if !matches!((it.attrs >> 16) & 0o170000, 0 | 0o100000 | 0o040000) || it.attrs & 0x400 != 0 {
            return Err(format!("zip: {} is a link or special file", it.name));
        }
        let parts = parts(&it.name)?;
        if parts.len() > 16 || it.name.len() > 1024 || parts.iter().any(|part| !plain_part(part)) {
            return Err(format!("zip: invalid or too long a path: {}", it.name));
        }
        let mut parent = 0;
        for (i, &name) in parts.iter().enumerate() {
            let explicit = i + 1 == parts.len();
            let folder = !explicit || it.name.ends_with(['/', '\\']);
            let id = tree.len() + 1;
            let node = tree.entry((parent, name.to_uppercase())).or_insert(Node { id, name, folder, explicit: false });
            if node.name != name || node.folder != folder || (explicit && node.explicit) {
                return Err(format!("zip: conflicting paths at {}", it.name));
            }
            node.explicit |= explicit;
            parent = node.id;
        }
    }
    Ok(())
}

impl Package {
    /// Folders count as records. The largest fighter so far has 150.
    pub const RECORDS: u64 = 4096;
    const DIRECTORY: u64 = 4 << 20;

    /// Refuses Unix symbolic links, special files and Windows reparse points before anything is unpacked.
    pub fn open(zip: &Path) -> Result<Self, String> {
        let mut f = BufReader::new(File::open(zip).map_err(io)?);
        let items = directory(&mut f, Most { bytes: Self::DIRECTORY, records: Self::RECORDS })?;
        check_paths(&items)?;
        // A forged directory must not charge the same compressed bytes thousands of times.
        let mut ordered: Vec<_> = items.iter().collect();
        ordered.sort_by_key(|item| item.at);
        let mut next = f.get_ref().metadata().map_err(io)?.len();
        for item in ordered.into_iter().rev() {
            if payload(&mut f, item, true)?.checked_add(item.packed).is_none_or(|end| end > next) {
                return Err(format!("zip: invalid or overlapping data at {}", item.name));
            }
            next = item.at;
        }
        Ok(Self { f, items })
    }

    /// Names in the central directory, including explicit folder entries.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.items.iter().map(|item| item.name.as_str())
    }

    /// Its files, without the folders.
    pub fn files(&self) -> Vec<ZipEntry> {
        let files = self.items.iter().enumerate().filter(|(_, it)| !it.name.ends_with(['/', '\\']));
        files.map(|(index, it)| ZipEntry { index, name: it.name.clone(), size: it.size }).collect()
    }

    /// As [`extract_entry`], without reading the list again.
    pub fn extract(&mut self, index: usize, cap: u64, out: &mut dyn Write) -> Result<(), String> {
        let it = self.items.get(index).ok_or_else(|| format!("zip: no entry {index} in it"))?;
        extract(&mut self.f, it, out, cap)
    }
}

/// Unpacks the entry `index` (`ZipEntry::index`) of the zip file `zip` to `out`, checked against its size and
/// CRC-32, and stopped past `cap` bytes while it inflates; a zip without it is an error.
pub fn extract_entry(zip: &Path, index: usize, cap: u64, out: &mut dyn Write) -> Result<(), String> {
    let mut f = BufReader::new(File::open(zip).map_err(|e| format!("zip: {}: {e}", zip.display()))?);
    let items = directory(&mut f, ANY)?;
    let it = items.get(index).ok_or_else(|| format!("zip: no entry {index} in it"))?;
    extract(&mut f, it, out, cap)
}

/// Unpacks the zip file `zip` into the folder `into` (made when missing); a name that `parts` refuses stops it.
pub fn unpack(zip: &Path, into: &Path) -> Result<(), String> {
    let mut f = BufReader::new(File::open(zip).map_err(|e| format!("zip: {}: {e}", zip.display()))?);
    let items = directory(&mut f, ANY)?;
    std::fs::create_dir_all(into).map_err(io)?;
    for it in &items {
        let mut path = into.to_path_buf();
        path.extend(parts(&it.name)?);
        if it.name.ends_with(['/', '\\']) {
            std::fs::create_dir_all(&path).map_err(io)?;
            continue;
        }
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(io)?;
        }
        let mut out = BufWriter::new(File::create(&path).map_err(|e| format!("zip: {}: {e}", path.display()))?);
        extract(&mut f, it, &mut out, u64::MAX)?;
        out.flush().map_err(io)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_zip_reads_back() {
        let entries = vec![
            Entry { name: "mvs.exe".into(), data: vec![7; 100_000], executable: false },
            Entry { name: "licenses/a.txt".into(), data: b"text".to_vec(), executable: false },
            Entry { name: "mvs-relay".into(), data: Vec::new(), executable: true },
        ];
        let zip = write(&entries).unwrap();
        assert_eq!(read(&zip).unwrap(), entries);
        assert!(write(&[Entry { name: "../x".into(), data: Vec::new(), executable: false }]).is_err());
        let mut bad = zip.clone();
        bad[40] ^= 0xff;
        assert!(read(&bad).is_err());
        // a zip64 marker in the first central entry's compressed size, with no Zip64 field
        let cd = zip.windows(4).position(|w| w == CENTRAL_SIG.to_le_bytes()).unwrap();
        let mut z64 = zip.clone();
        z64[cd + 20..cd + 24].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(read(&z64).err().unwrap(), "zip: mvs.exe: a Zip64 marker with no Zip64 field");
    }

    /// A fighter's zip is refused by what its end record says, before a list of its records is made; a link in it too.
    #[test]
    fn a_package_is_bounded() {
        let file = std::env::temp_dir().join(format!("mvs-release-package-{}.zip", std::process::id()));
        let files = [
            Entry { name: "a/".into(), data: Vec::new(), executable: false },
            Entry { name: "a/b".into(), data: b"text".to_vec(), executable: false },
        ];
        let zip = write(&files).unwrap();
        let open = |bytes: &[u8]| {
            std::fs::write(&file, bytes).unwrap();
            Package::open(&file).map(|p| (p.files(), p))
        };
        let (listed, mut package) = open(&zip).unwrap();
        assert_eq!(listed, [ZipEntry { index: 1, name: "a/b".into(), size: 4 }]);
        let mut out = Vec::new();
        package.extract(1, 4, &mut out).unwrap();
        assert_eq!(out, b"text");
        assert!(package.extract(1, 3, &mut Vec::new()).is_err());
        assert!(package.extract(2, 4, &mut Vec::new()).is_err());
        drop(package);
        let end = zip.len() - 22;
        let mut many = zip.clone();
        many[end + 10..end + 12].copy_from_slice(&4097u16.to_le_bytes());
        assert!(open(&many).err().unwrap().contains("over 4096 files and folders"));
        let mut long = zip.clone();
        long[end + 12..end + 16].copy_from_slice(&((4 << 20) + 1u32).to_le_bytes());
        assert!(open(&long).err().unwrap().contains("4 MiB"));
        let cd = zip.windows(4).position(|w| w == CENTRAL_SIG.to_le_bytes()).unwrap();
        let mut link = zip.clone();
        link[cd + 38..cd + 42].copy_from_slice(&(0o120_777u32 << 16).to_le_bytes());
        assert!(open(&link).err().unwrap().contains("link"));
        link[cd + 38..cd + 42].copy_from_slice(&0x400u32.to_le_bytes());
        assert!(open(&link).err().unwrap().contains("link"));
        let mut overlap = zip.clone();
        overlap[cd + 20..cd + 24].copy_from_slice(&100u32.to_le_bytes());
        assert!(open(&overlap).err().unwrap().contains("overlapping"));
        let mut different_name = zip.clone();
        different_name[30] = b'.';
        assert!(open(&different_name).err().unwrap().contains("conflicting file names"));
        // A directory can be implicit. Reject the same destination even when the host is case-sensitive.
        for names in [
            ["A/file", "a/file"],
            ["A/file", "a/other"],
            ["x", "x/y"],
            ["x/y", "x"],
            ["x/", "X"],
            ["x/y", "x//y"],
            ["x", "a/COM1.txt"],
            ["x", "nul.pak"],
        ] {
            let contents = names.map(|name| Entry { name: name.into(), data: vec![], executable: false });
            assert!(open(&write(&contents).unwrap()).is_err(), "{names:?}");
        }
        std::fs::remove_file(&file).unwrap();
    }

    /// A zip file's entries listed without unpacking, one of them unpacked; a damaged or truncated zip is an error,
    /// never a panic.
    #[test]
    fn a_zip_file_lists_and_unpacks_one_entry() {
        let dir = std::env::temp_dir().join(format!("mvs-release-zip-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("mod.zip");
        let files = vec![
            Entry { name: "Mod/".into(), data: Vec::new(), executable: false },
            Entry { name: "Mod/Luffy_P.pak".into(), data: vec![3; 5000], executable: false },
            Entry { name: "readme.txt".into(), data: b"hi".to_vec(), executable: false },
        ];
        let zip = write(&files).unwrap();
        std::fs::write(&file, &zip).unwrap();
        let listed = entries(&file).unwrap();
        let named: Vec<(usize, &str, u64)> = listed.iter().map(|e| (e.index, e.name.as_str(), e.size)).collect();
        assert_eq!(named, [(1, "Mod/Luffy_P.pak", 5000), (2, "readme.txt", 2)]);
        let mut out = Vec::new();
        extract_entry(&file, 1, 5000, &mut out).unwrap();
        assert_eq!(out, vec![3; 5000]);
        assert!(extract_entry(&file, 9, u64::MAX, &mut Vec::new()).is_err());
        // a cap under its size stops it, whatever was written before
        assert!(extract_entry(&file, 1, 4999, &mut Vec::new()).is_err());
        // a directory that says less than the entry inflates to is stopped at the cap while it inflates
        let cd = zip.windows(4).position(|w| w == CENTRAL_SIG.to_le_bytes()).unwrap();
        let mut liar = zip.clone();
        liar[cd + 24..cd + 28].copy_from_slice(&10u32.to_le_bytes());
        std::fs::write(&file, &liar).unwrap();
        assert!(extract_entry(&file, 1, 100, &mut Vec::new()).is_err());
        for cut in [0, 3, 30, zip.len() / 2, zip.len() - 1] {
            std::fs::write(&file, &zip[..cut]).unwrap();
            assert!(entries(&file).is_err() || extract_entry(&file, 1, u64::MAX, &mut Vec::new()).is_err());
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn names_stay_inside() {
        assert_eq!(parts("a/b.txt").unwrap(), ["a", "b.txt"]);
        assert_eq!(parts("a\\b.txt").unwrap(), ["a", "b.txt"]);
        assert_eq!(parts("licenses/").unwrap(), ["licenses"]);
        for bad in ["../b.txt", "a/../../b.txt", "/b.txt", "C:/b.txt", "", "data./x", "data /x", "a/b."] {
            assert!(parts(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn zip64_fields_read() {
        // one stored entry whose central sizes and offset sit in a Zip64 extra field, and a Zip64 end record
        let data = b"zip64 body";
        let mut crc = flate2::Crc::new();
        crc.update(data);
        let mut z = Vec::new();
        u32le(&mut z, LOCAL_SIG);
        z.extend_from_slice(&[20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        u32le(&mut z, crc.sum());
        u32le(&mut z, data.len() as u32);
        u32le(&mut z, data.len() as u32);
        u16le(&mut z, 1);
        u16le(&mut z, 0);
        z.push(b'a');
        z.extend_from_slice(data);
        let cd_at = z.len();
        u32le(&mut z, CENTRAL_SIG);
        z.extend_from_slice(&[45, 0, 45, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        u32le(&mut z, crc.sum());
        u32le(&mut z, u32::MAX);
        u32le(&mut z, u32::MAX);
        u16le(&mut z, 1);
        u16le(&mut z, 4 + 24);
        z.extend_from_slice(&[0; 6]);
        u32le(&mut z, 0);
        u32le(&mut z, u32::MAX);
        z.push(b'a');
        u16le(&mut z, 1);
        u16le(&mut z, 24);
        z.extend_from_slice(&(data.len() as u64).to_le_bytes());
        z.extend_from_slice(&(data.len() as u64).to_le_bytes());
        z.extend_from_slice(&0u64.to_le_bytes());
        let cd_size = z.len() - cd_at;
        let end64 = z.len();
        u32le(&mut z, ZIP64_END);
        z.extend_from_slice(&44u64.to_le_bytes());
        z.extend_from_slice(&[45, 0, 45, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        z.extend_from_slice(&1u64.to_le_bytes());
        z.extend_from_slice(&1u64.to_le_bytes());
        z.extend_from_slice(&(cd_size as u64).to_le_bytes());
        z.extend_from_slice(&(cd_at as u64).to_le_bytes());
        u32le(&mut z, ZIP64_LOCATOR);
        u32le(&mut z, 0);
        z.extend_from_slice(&(end64 as u64).to_le_bytes());
        u32le(&mut z, 1);
        u32le(&mut z, END_SIG);
        z.extend_from_slice(&[0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff]);
        u32le(&mut z, u32::MAX);
        u32le(&mut z, u32::MAX);
        u16le(&mut z, 0);
        let back = read(&z).unwrap();
        assert_eq!((back[0].name.as_str(), back[0].data.as_slice()), ("a", &data[..]));
    }
}
