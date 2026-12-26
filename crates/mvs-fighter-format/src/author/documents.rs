//! Expand explicit JSON values before hashing or compiling a fighter. Preserve token
//! spellings and member order. In particular, never round-trip floats through f64.
use super::{Files, files, regular};
use std::{collections::BTreeSet, ops::Range, path::Path};

#[cfg(test)]
mod tests;

struct Origin {
    bytes: Range<usize>,
    file: String,
    field: String,
}

/// Compact JSON and the source of each included subtree. The compiler sees only bytes.
pub struct Document {
    pub bytes: Vec<u8>,
    origins: Vec<Origin>,
}

impl Document {
    /// Serde reports a byte column on the single compact line. Inner spans are
    /// recorded first, including when a whole file points to another file.
    pub fn explain(&self, reason: &str) -> String {
        let column = reason
            .rsplit_once(" at line 1 column ")
            .and_then(|(_, n)| n.split(|c: char| !c.is_ascii_digit()).next()?.parse::<usize>().ok()?.checked_sub(1));
        let origin = if let Some(pos) = column {
            self.origins.iter().find(|o| o.bytes.contains(&pos))
        } else {
            // Some checks run on the typed model and report a field rather than a byte.
            self.origins
                .iter()
                .filter(|o| {
                    o.field.is_empty()
                        || reason.strip_prefix(&o.field).is_some_and(|tail| {
                            tail.is_empty()
                                || tail.starts_with(['.', '[', ':'])
                                || tail.starts_with(char::is_whitespace)
                        })
                })
                .min_by_key(|o| std::cmp::Reverse(o.field.len()))
        };
        match origin {
            Some(o) if !o.field.is_empty() => format!("{} ({}): {reason}", o.file, o.field),
            Some(o) => format!("{}: {reason}", o.file),
            None => reason.to_owned(),
        }
    }
}

pub(super) fn read(manifest: &Path, name: &str, mib: u64) -> Result<Document, String> {
    let root = manifest.parent().ok_or("missing fighter folder")?;
    let path = Files::read(manifest)?.resolve(&manifest.with_file_name(name))?;
    let source = path.strip_prefix(root).map_err(|_| "expected fighter file")?.to_string_lossy().replace('\\', "/");
    let mut build = Builder {
        root,
        mib,
        left: 4 * ((mib as usize) << 20),
        stack: Vec::new(),
        includes: 0,
        out: Document { bytes: Vec::new(), origins: Vec::new() },
        field: String::new(),
    };
    build.file(&source, 1)?;
    Ok(build.out)
}

struct Builder<'a> {
    root: &'a Path,
    mib: u64,
    left: usize,
    stack: Vec<String>,
    includes: usize,
    out: Document,
    field: String,
}

impl Builder<'_> {
    fn file(&mut self, name: &str, depth: usize) -> Result<(), String> {
        if self.stack.len() > 12 || self.includes > 1024 {
            return Err(format!("{name}: exceeds 12 include levels or 1024 includes"));
        }
        if self.stack.iter().any(|s| s.eq_ignore_ascii_case(name)) {
            return Err(format!("{name}: cyclic $include"));
        }
        let path = if self.stack.is_empty() { self.root.join(name) } else { files::checked_path(self.root, name)? };
        let bytes = regular(&path, name, self.mib)?;
        self.left = self
            .left
            .checked_sub(bytes.len())
            .ok_or_else(|| format!("{name}: JSON sources exceed {} MiB", self.mib * 4))?;
        let mut input = Input { bytes: &bytes, at: 0 };
        self.stack.push(name.to_owned());
        let start = self.out.bytes.len();
        self.value(&mut input, depth).map_err(|e| input.error(name, &e))?;
        if input.peek().is_some() {
            return Err(input.error(name, "trailing data after JSON value"));
        }
        self.stack.pop();
        self.out.origins.push(Origin {
            bytes: start..self.out.bytes.len(),
            file: name.to_owned(),
            field: self.field.clone(),
        });
        Ok(())
    }

    fn emit(&mut self, token: &[u8]) -> Result<(), String> {
        if self.out.bytes.len() + token.len() > (self.mib as usize) << 20 {
            return Err(format!("assembled JSON exceeds {} MiB", self.mib));
        }
        self.out.bytes.extend_from_slice(token);
        Ok(())
    }

    fn value(&mut self, input: &mut Input<'_>, depth: usize) -> Result<(), String> {
        if depth > 48 {
            return Err("JSON exceeds 48 levels".into());
        }
        match input.peek() {
            Some(b'{') => self.object(input, depth),
            Some(b'[') => {
                input.at += 1;
                self.emit(b"[")?;
                if !input.take(b']') {
                    let mut i = 0;
                    loop {
                        if i == 32768 {
                            return Err("array exceeds 32768 entries".into());
                        }
                        let len = self.field.len();
                        if len < 512 {
                            self.field.push_str(&format!("[{i}]"));
                        }
                        self.value(input, depth + 1)?;
                        self.field.truncate(len);
                        if input.take(b']') {
                            break;
                        }
                        input.require(b',')?;
                        self.emit(b",")?;
                        i += 1;
                    }
                }
                self.emit(b"]")
            }
            Some(_) => {
                let start = input.at;
                input.scalar()?;
                self.emit(&input.bytes[start..input.at])
            }
            None => Err("expected a JSON value".into()),
        }
    }

    fn object(&mut self, input: &mut Input<'_>, depth: usize) -> Result<(), String> {
        input.at += 1;
        if input.take(b'}') {
            return self.emit(b"{}");
        }
        let mut keys = BTreeSet::new();
        loop {
            input.peek();
            let start = input.at;
            let name = input.string()?;
            let end = input.at;
            input.require(b':')?;
            if name == "$include" {
                let target = input.string()?;
                if !keys.is_empty() || !input.take(b'}') {
                    return Err("$include must be the only field in its object".into());
                }
                if !target.ends_with(".json") || !files::relative(&target) {
                    return Err(format!("invalid $include path {}", target.chars().take(570).collect::<String>()));
                }
                self.includes += 1;
                return self.file(&target, depth);
            }
            if keys.len() == 32768 {
                return Err("object exceeds 32768 entries".into());
            }
            if keys.is_empty() {
                self.emit(b"{")?;
            }
            self.emit(&input.bytes[start..end])?;
            self.emit(b":")?;
            let len = self.field.len();
            if len + name.len() < 512 {
                if len != 0 {
                    self.field.push('.');
                }
                self.field.push_str(&name);
            }
            if !keys.insert(name) {
                return Err(format!("duplicate field {}", self.field));
            }
            self.value(input, depth + 1)?;
            self.field.truncate(len);
            if input.take(b'}') {
                return self.emit(b"}");
            }
            input.require(b',')?;
            self.emit(b",")?;
        }
    }
}

struct Input<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Input<'_> {
    fn peek(&mut self) -> Option<u8> {
        while matches!(self.bytes.get(self.at), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.at += 1;
        }
        self.bytes.get(self.at).copied()
    }
    fn take(&mut self, byte: u8) -> bool {
        if self.peek() == Some(byte) {
            self.at += 1;
            true
        } else {
            false
        }
    }
    fn require(&mut self, byte: u8) -> Result<(), String> {
        if self.take(byte) { Ok(()) } else { Err(format!("expected '{}'", byte as char)) }
    }
    fn string(&mut self) -> Result<String, String> {
        if self.peek() != Some(b'"') {
            return Err("expected a JSON string".into());
        }
        match self.scalar()? {
            serde_json::Value::String(s) => Ok(s),
            _ => Err("expected a JSON string".into()),
        }
    }
    // serde_json validates individual tokens, including escapes, UTF-8 and numeric syntax.
    fn scalar(&mut self) -> Result<serde_json::Value, String> {
        let mut tokens = serde_json::Deserializer::from_slice(&self.bytes[self.at..]).into_iter::<serde_json::Value>();
        let token = tokens.next().ok_or("expected value")?.map_err(|e| e.to_string())?;
        self.at += tokens.byte_offset();
        Ok(token)
    }
    fn error(&self, name: &str, why: &str) -> String {
        let prefix = &self.bytes[..self.at];
        let line = prefix.iter().filter(|&&b| b == b'\n').count() + 1;
        let column = prefix.iter().rev().take_while(|&&b| b != b'\n').count() + 1;
        format!("{name}:{line}:{column}: {why}")
    }
}
