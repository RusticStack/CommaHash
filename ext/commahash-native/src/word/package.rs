//! The ZIP package of an Office file: parts nobody changed go back exactly as they were compressed.

use std::borrow::Cow;
use std::collections::HashMap;
use std::io::{Read as _, Write as _};

use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use flate2::{Compression, Crc};

/// The most all parts of a file may hold unpacked.
const MAX_UNPACKED: u64 = 1024 * 1024 * 1024;
/// The most one part may hold unpacked.
const MAX_PART: u64 = 256 * 1024 * 1024;
const MAX_PARTS: usize = 20_000;

const NOT_A_DOCUMENT: &str = "This is not a Word document";
const DAMAGED: &str = "The document is damaged and cannot be opened";

#[derive(Debug, Clone)]
struct Entry {
    name: String,
    /// The name as the archive has it.
    raw_name: Vec<u8>,
    flags: u16,
    method: u16,
    time: [u8; 4],
    crc: u32,
    unpacked: u32,
    /// Where its compressed bytes are in the file.
    start: usize,
    end: usize,
}

/// A part's name and its new content; `None` leaves the part out.
pub(super) type NewPart = (String, Option<Vec<u8>>);

/// An opened package.
#[derive(Debug, Clone, Default)]
pub(super) struct Package {
    bytes: Vec<u8>,
    entries: Vec<Entry>,
    by_name: HashMap<String, usize>,
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

/// Part names are the same in any letter case.
fn key_of(name: &str) -> String {
    name.trim_start_matches('/').to_lowercase()
}

impl Package {
    /// Reads the directory of an archive.
    pub(super) fn open(bytes: Vec<u8>) -> Result<Self, String> {
        if bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
            return Err(
                "This document is protected with a password or saved in the old .doc format. Save it as .docx in Word first"
                    .to_owned(),
            );
        }
        if !bytes.starts_with(b"PK") {
            return Err(NOT_A_DOCUMENT.to_owned());
        }
        let entries = Self::directory(&bytes).ok_or_else(|| DAMAGED.to_owned())?;
        if entries.iter().map(|e| u64::from(e.unpacked)).sum::<u64>() > MAX_UNPACKED {
            return Err("The document is too large to open".to_owned());
        }
        if entries.iter().any(|entry| entry.flags & 1 != 0) {
            return Err("This document is protected with a password".to_owned());
        }
        let by_name = entries
            .iter()
            .enumerate()
            .map(|(i, entry)| (key_of(&entry.name), i))
            .collect();
        Ok(Self {
            bytes,
            entries,
            by_name,
        })
    }

    fn directory(bytes: &[u8]) -> Option<Vec<Entry>> {
        // The end record is last, before a comment of up to 64 KiB.
        let from = bytes.len().checked_sub(22)?;
        let end = (from.saturating_sub(65_535)..=from)
            .rev()
            .find(|&at| bytes[at..].starts_with(b"PK\x05\x06"))?;
        let count = usize::from(u16_at(bytes, end + 10)?);
        if count > MAX_PARTS {
            return None;
        }
        let mut at = u32_at(bytes, end + 16)? as usize;
        let mut entries = Vec::with_capacity(count);
        for _ in 0..count {
            if !bytes.get(at..)?.starts_with(b"PK\x01\x02") {
                return None;
            }
            let name_len = usize::from(u16_at(bytes, at + 28)?);
            let extra_len = usize::from(u16_at(bytes, at + 30)?);
            let comment_len = usize::from(u16_at(bytes, at + 32)?);
            let packed = u32_at(bytes, at + 20)? as usize;
            let local = u32_at(bytes, at + 42)? as usize;
            let raw_name = bytes.get(at + 46..at + 46 + name_len)?.to_vec();
            if !bytes.get(local..)?.starts_with(b"PK\x03\x04") {
                return None;
            }
            // The local header has its own extra field.
            let start = local
                + 30
                + usize::from(u16_at(bytes, local + 26)?)
                + usize::from(u16_at(bytes, local + 28)?);
            let end = start.checked_add(packed)?;
            if end > bytes.len() {
                return None;
            }
            entries.push(Entry {
                name: String::from_utf8_lossy(&raw_name).replace('\\', "/"),
                raw_name,
                flags: u16_at(bytes, at + 8)?,
                method: u16_at(bytes, at + 10)?,
                time: bytes.get(at + 12..at + 16)?.try_into().ok()?,
                crc: u32_at(bytes, at + 16)?,
                unpacked: u32_at(bytes, at + 24)?,
                start,
                end,
            });
            at += 46 + name_len + extra_len + comment_len;
        }
        Some(entries)
    }

    /// Whether the package has the part.
    pub(super) fn has(&self, name: &str) -> bool {
        self.by_name.contains_key(&key_of(name))
    }

    /// The names of all parts, in the archive's order.
    #[cfg(test)]
    pub(super) fn names(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|entry| entry.name.as_str())
    }

    /// Unpacks a part; `None` when there is none.
    pub(super) fn read(&self, name: &str) -> Result<Option<Vec<u8>>, String> {
        let Some(&at) = self.by_name.get(&key_of(name)) else {
            return Ok(None);
        };
        let entry = &self.entries[at];
        if u64::from(entry.unpacked) > MAX_PART {
            return Err("A part of the document is too large to open".to_owned());
        }
        let packed = &self.bytes[entry.start..entry.end];
        let data = match entry.method {
            0 => packed.to_vec(),
            8 => {
                // The size a file claims is no promise: it is read up to that and not a byte further.
                let limit = u64::from(entry.unpacked);
                let mut data = Vec::with_capacity(limit.min(16 * 1024 * 1024) as usize);
                DeflateDecoder::new(packed)
                    .take(limit + 1)
                    .read_to_end(&mut data)
                    .map_err(|_| DAMAGED.to_owned())?;
                data
            }
            _ => return Err("The document is packed in a way that is not supported".to_owned()),
        };
        let mut crc = Crc::new();
        crc.update(&data);
        if data.len() as u64 != u64::from(entry.unpacked) || crc.sum() != entry.crc {
            return Err(DAMAGED.to_owned());
        }
        Ok(Some(data))
    }

    /// A part as text; `None` when there is none.
    pub(super) fn text(&self, name: &str) -> Result<Option<String>, String> {
        let Some(data) = self.read(name)? else {
            return Ok(None);
        };
        let is_utf16 = data.starts_with(&[0xFF, 0xFE]) || data.starts_with(&[0xFE, 0xFF]);
        if !is_utf16 {
            // Some programs put a mark in front that says it is UTF-8.
            let text = String::from_utf8(data).map_err(|_| DAMAGED.to_owned())?;
            return Ok(Some(
                text.strip_prefix('\u{feff}')
                    .map(str::to_owned)
                    .unwrap_or(text),
            ));
        }
        // Parts are written back in UTF-8.
        let (text, _) = crate::textio::decode(data)?;
        Ok(Some(
            text.replacen("encoding=\"UTF-16\"", "encoding=\"UTF-8\"", 1)
                .replacen("encoding=\"utf-16\"", "encoding=\"UTF-8\"", 1),
        ))
    }

    /// The package with the parts in `changed` replaced or added, and those with `None` left out.
    pub(super) fn save(&self, changed: &[NewPart]) -> Result<Vec<u8>, String> {
        if changed.is_empty() && !self.bytes.is_empty() {
            return Ok(self.bytes.clone());
        }
        let find = |name: &str| {
            let key = key_of(name);
            changed.iter().find(|(known, _)| key_of(known) == key)
        };
        let mut out = Archive::default();
        for entry in &self.entries {
            match find(&entry.name) {
                None => out.copy(entry, &self.bytes)?,
                Some((_, Some(data))) => out.add(&entry.name, data)?,
                Some((_, None)) => {}
            }
        }
        for (name, data) in changed {
            if let Some(data) = data
                && !self.has(name)
            {
                out.add(name, data)?;
            }
        }
        out.finish()
    }
}

#[derive(Default)]
struct Archive {
    body: Vec<u8>,
    directory: Vec<u8>,
    count: u16,
}

const TOO_LARGE: &str = "The document is too large to save";
/// Names are UTF-8.
const UTF8_NAMES: u16 = 0x0800;

impl Archive {
    fn copy(&mut self, entry: &Entry, bytes: &[u8]) -> Result<(), String> {
        // Sizes go in the header, so nothing follows the data.
        let entry = Entry {
            flags: entry.flags & !0x0008,
            ..entry.clone()
        };
        self.put(&entry, &bytes[entry.start..entry.end])
    }

    fn add(&mut self, name: &str, data: &[u8]) -> Result<(), String> {
        let mut crc = Crc::new();
        crc.update(data);
        let packed = pack(data);
        let entry = Entry {
            name: name.to_owned(),
            raw_name: name.trim_start_matches('/').as_bytes().to_vec(),
            flags: UTF8_NAMES,
            method: if matches!(packed, Cow::Owned(_)) {
                8
            } else {
                0
            },
            // 1980-01-01, what Word writes.
            time: [0, 0, 0x21, 0],
            crc: crc.sum(),
            unpacked: u32::try_from(data.len()).map_err(|_| TOO_LARGE.to_owned())?,
            start: 0,
            end: 0,
        };
        self.put(&entry, &packed)
    }

    fn put(&mut self, entry: &Entry, packed: &[u8]) -> Result<(), String> {
        let offset = u32::try_from(self.body.len()).map_err(|_| TOO_LARGE.to_owned())?;
        let packed_len = u32::try_from(packed.len()).map_err(|_| TOO_LARGE.to_owned())?;
        let name_len = u16::try_from(entry.raw_name.len()).map_err(|_| TOO_LARGE.to_owned())?;
        let mut shared = Vec::with_capacity(26);
        shared.extend_from_slice(&20u16.to_le_bytes());
        shared.extend_from_slice(&entry.flags.to_le_bytes());
        shared.extend_from_slice(&entry.method.to_le_bytes());
        shared.extend_from_slice(&entry.time);
        shared.extend_from_slice(&entry.crc.to_le_bytes());
        shared.extend_from_slice(&packed_len.to_le_bytes());
        shared.extend_from_slice(&entry.unpacked.to_le_bytes());
        shared.extend_from_slice(&name_len.to_le_bytes());
        shared.extend_from_slice(&0u16.to_le_bytes());

        self.body.extend_from_slice(b"PK\x03\x04");
        self.body.extend_from_slice(&shared);
        self.body.extend_from_slice(&entry.raw_name);
        self.body.extend_from_slice(packed);

        self.directory.extend_from_slice(b"PK\x01\x02");
        self.directory.extend_from_slice(&20u16.to_le_bytes());
        self.directory.extend_from_slice(&shared);
        // Comment, disk, and the internal and external attributes: none.
        self.directory.extend_from_slice(&[0; 10]);
        self.directory.extend_from_slice(&offset.to_le_bytes());
        self.directory.extend_from_slice(&entry.raw_name);
        self.count = self
            .count
            .checked_add(1)
            .ok_or_else(|| TOO_LARGE.to_owned())?;
        Ok(())
    }

    fn finish(mut self) -> Result<Vec<u8>, String> {
        let offset = u32::try_from(self.body.len()).map_err(|_| TOO_LARGE.to_owned())?;
        let size = u32::try_from(self.directory.len()).map_err(|_| TOO_LARGE.to_owned())?;
        self.body.append(&mut self.directory);
        self.body.extend_from_slice(b"PK\x05\x06\0\0\0\0");
        self.body.extend_from_slice(&self.count.to_le_bytes());
        self.body.extend_from_slice(&self.count.to_le_bytes());
        self.body.extend_from_slice(&size.to_le_bytes());
        self.body.extend_from_slice(&offset.to_le_bytes());
        self.body.extend_from_slice(&0u16.to_le_bytes());
        Ok(self.body)
    }
}

/// The data compressed, or as it is when that makes it no smaller.
fn pack(data: &[u8]) -> Cow<'_, [u8]> {
    let mut encoder = DeflateEncoder::new(
        Vec::with_capacity(data.len() / 4 + 64),
        Compression::default(),
    );
    match encoder.write_all(data).and_then(|()| encoder.finish()) {
        Ok(packed) if packed.len() < data.len() => Cow::Owned(packed),
        _ => Cow::Borrowed(data),
    }
}

/// A relationship from one part to another, or to an address.
#[derive(Debug, Clone)]
pub(super) struct Relation {
    pub(super) id: String,
    /// The last word of its type (`image`, `hyperlink`, `styles`).
    pub(super) kind: String,
    /// The part's name in the package, or the address as written for an external one.
    pub(super) target: String,
    pub(super) external: bool,
}

/// Where the relationships of a part are.
pub(super) fn relations_part(part: &str) -> String {
    match part.rsplit_once('/') {
        Some((folder, name)) => format!("{folder}/_rels/{name}.rels"),
        None => format!("_rels/{part}.rels"),
    }
}

/// The part a relationship of `part` leads to.
fn resolve(part: &str, target: &str) -> String {
    if let Some(absolute) = target.strip_prefix('/') {
        return absolute.to_owned();
    }
    let mut folders: Vec<&str> = part.split('/').collect();
    folders.pop();
    for step in target.split('/') {
        match step {
            "" | "." => {}
            ".." => {
                folders.pop();
            }
            name => folders.push(name),
        }
    }
    folders.join("/")
}

/// The relationships of a part (`""` for the package's own).
pub(super) fn relations(package: &Package, part: &str) -> Result<Vec<Relation>, String> {
    let name = if part.is_empty() {
        "_rels/.rels".to_owned()
    } else {
        relations_part(part)
    };
    let Some(text) = package.text(&name)? else {
        return Ok(Vec::new());
    };
    let (root, _) = super::xml::parse_part(&text)?;
    Ok(root
        .els()
        .filter_map(|el| {
            let target = el.attr("Target")?;
            let external = el.attr("TargetMode") == Some("External");
            Some(Relation {
                id: el.attr("Id")?.to_owned(),
                kind: el.attr("Type")?.rsplit('/').next()?.to_owned(),
                target: if external {
                    target.to_owned()
                } else {
                    resolve(part, target)
                },
                external,
            })
        })
        .collect())
}
