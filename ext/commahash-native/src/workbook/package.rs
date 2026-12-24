//! The zip package around a workbook: its parts, their types and the relationships between them.

use std::collections::{BTreeMap, HashSet};
use std::io::{Cursor, Read, Write};
use std::sync::Arc;

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use super::xml::{self, Element};

/// Limits for a file that asks for more than a workbook needs.
const MAX_PARTS: usize = 20_000;
const MAX_TOTAL: u64 = 1024 * 1024 * 1024;

const RELATIONSHIPS_TYPE: &str = "application/vnd.openxmlformats-package.relationships+xml";
const RELATIONSHIPS_NS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const TYPES_NS: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
/// What the types of the relationships of office files start with.
pub(super) const OFFICE_RELS: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// A relationship of a part.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Rel {
    pub(super) id: String,
    /// The whole type address.
    pub(super) kind: String,
    /// The part it points to, or the address if it is external.
    pub(super) target: String,
    pub(super) external: bool,
}

impl Rel {
    /// The last word of the type, such as `drawing`.
    pub(super) fn is(&self, kind: &str) -> bool {
        self.kind.rsplit('/').next() == Some(kind)
    }
}

/// The parts of a package by name, without a leading slash.
#[derive(Debug, Clone, Default)]
pub(super) struct Package {
    parts: BTreeMap<String, Arc<[u8]>>,
    defaults: BTreeMap<String, String>,
    types: BTreeMap<String, String>,
}

impl Package {
    /// Unpacks a file, up to a total size no real workbook reaches.
    pub(super) fn read(bytes: &[u8]) -> Result<Self, String> {
        if bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
            return Err(
                "this workbook is protected by a password or is in the old .xls format".to_owned(),
            );
        }
        let not_zip = |_| "this is not an Excel workbook".to_owned();
        let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(not_zip)?;
        if archive.len() > MAX_PARTS {
            return Err("the file has too many parts".to_owned());
        }
        let mut package = Self::default();
        let mut left = MAX_TOTAL;
        for index in 0..archive.len() {
            let damaged = || "the file is damaged".to_owned();
            let entry = archive.by_index(index).map_err(|_| damaged())?;
            if entry.is_dir() {
                continue;
            }
            let name = entry.name().map_err(|_| damaged())?.replace('\\', "/");
            let name = name.trim_start_matches('/').to_owned();
            // The size in the entry is only a claim: what comes out is counted.
            let capacity = usize::try_from(entry.size().min(16 * 1024 * 1024)).unwrap_or(0);
            let mut data = Vec::with_capacity(capacity);
            let read = entry.take(left + 1).read_to_end(&mut data);
            let size = read.map_err(|_| damaged())? as u64;
            if size > left {
                return Err("the file is too large when unpacked".to_owned());
            }
            left -= size;
            if name.eq_ignore_ascii_case("[Content_Types].xml") {
                package.read_types(&data)?;
            } else {
                package.parts.insert(name, data.into());
            }
        }
        Ok(package)
    }

    fn read_types(&mut self, data: &[u8]) -> Result<(), String> {
        for entry in xml::parse(data, true)?.elements() {
            let Some(kind) = entry.attr("ContentType") else {
                continue;
            };
            if let Some(extension) = entry.attr("Extension") {
                self.defaults
                    .insert(extension.to_lowercase(), kind.to_owned());
            } else if let Some(part) = entry.attr("PartName") {
                self.types
                    .insert(part.trim_start_matches('/').to_owned(), kind.to_owned());
            }
        }
        Ok(())
    }

    /// The name a part really has: names do not differ by case alone.
    pub(super) fn find(&self, name: &str) -> Option<&str> {
        if let Some((name, _)) = self.parts.get_key_value(name) {
            return Some(name);
        }
        let mut names = self.parts.keys();
        names
            .find(|n| n.eq_ignore_ascii_case(name))
            .map(String::as_str)
    }

    pub(super) fn part(&self, name: &str) -> Option<&Arc<[u8]>> {
        self.parts.get(self.find(name)?)
    }

    pub(super) fn has(&self, name: &str) -> bool {
        self.find(name).is_some()
    }

    #[cfg(test)]
    pub(super) fn part_names(&self) -> Vec<String> {
        self.parts.keys().cloned().collect()
    }

    /// The content type given to a part by its name, which may be written there in another case.
    fn own_type(&self, name: &str) -> Option<&String> {
        self.types.get(name).or_else(|| {
            let mut types = self.types.iter();
            types
                .find(|(n, _)| n.eq_ignore_ascii_case(name))
                .map(|t| t.1)
        })
    }

    #[cfg(test)]
    pub(super) fn content_type(&self, name: &str) -> Option<&str> {
        let by_name = self.own_type(name);
        let extension = name.rsplit_once('.').map(|(_, e)| e.to_lowercase());
        by_name
            .or_else(|| self.defaults.get(&extension?))
            .map(String::as_str)
    }

    /// Takes a part out, to give back the memory of what is not needed again.
    pub(super) fn remove(&mut self, name: &str) {
        self.parts.remove(name);
    }

    pub(super) fn put(&mut self, name: &str, data: Vec<u8>, content_type: Option<&str>) {
        self.parts.insert(name.to_owned(), data.into());
        if let Some(kind) = content_type {
            self.types.insert(name.to_owned(), kind.to_owned());
        }
    }

    /// The relationships of a part; `""` is the package itself.
    pub(super) fn rels(&self, part: &str) -> Vec<Rel> {
        let Some(data) = self.part(&rels_name(part)) else {
            return Vec::new();
        };
        let Ok(root) = xml::parse(data, true) else {
            return Vec::new();
        };
        let read = |e: &Element| {
            let external = e.attr("TargetMode") == Some("External");
            let target = e.attr("Target")?;
            Some(Rel {
                id: e.attr("Id")?.to_owned(),
                kind: e.attr("Type")?.to_owned(),
                target: if external {
                    target.to_owned()
                } else {
                    let resolved = resolve(part, target);
                    self.find(&resolved).map(str::to_owned).unwrap_or(resolved)
                },
                external,
            })
        };
        root.elements().filter_map(read).collect()
    }

    /// Writes the package. Content types are those given to `put`, by name.
    pub(super) fn write(&self) -> Result<Vec<u8>, String> {
        self.zip(CompressionMethod::Deflated)
    }

    /// Writes the package without compressing it.
    pub(super) fn write_stored(&self) -> Result<Vec<u8>, String> {
        self.zip(CompressionMethod::Stored)
    }

    fn zip(&self, method: CompressionMethod) -> Result<Vec<u8>, String> {
        let fail = |e: &dyn std::fmt::Display| format!("the workbook could not be packed: {e}");
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        let types = self.types_part();
        let first = std::iter::once(("[Content_Types].xml", types.as_slice()));
        let rest = self.parts.iter().map(|(n, d)| (n.as_str(), &d[..]));
        for (name, data) in first.chain(rest) {
            let packed = [".png", ".jpg", ".jpeg", ".gif"];
            let stored = packed.iter().any(|e| name.to_lowercase().ends_with(e));
            let options = SimpleFileOptions::default().compression_method(if stored {
                CompressionMethod::Stored
            } else {
                method
            });
            // The cells of a large sheet pack well at any level; a low one is several times faster.
            let options = match method {
                CompressionMethod::Deflated if !stored && data.len() > 1024 * 1024 => {
                    options.compression_level(Some(1))
                }
                _ => options,
            };
            zip.start_file(name, options).map_err(|e| fail(&e))?;
            zip.write_all(data).map_err(|e| fail(&e))?;
        }
        let cursor = zip.finish().map_err(|e| fail(&e))?;
        Ok(cursor.into_inner())
    }

    fn types_part(&self) -> Vec<u8> {
        let mut root = Element::new("Types").with("xmlns", TYPES_NS);
        let default = |extension: &str, kind: &str| {
            Element::new("Default")
                .with("Extension", extension)
                .with("ContentType", kind)
        };
        root = root
            .child(default("rels", RELATIONSHIPS_TYPE))
            .child(default("xml", "application/xml"));
        let mut written = HashSet::from(["rels".to_owned(), "xml".to_owned()]);
        for name in self.parts.keys() {
            let Some((_, extension)) = name.rsplit_once('.') else {
                continue;
            };
            let extension = extension.to_lowercase();
            if let Some(kind) = self.defaults.get(&extension)
                && written.insert(extension.clone())
            {
                root = root.child(default(&extension, kind));
            }
        }
        for (name, kind) in &self.types {
            if self.parts.contains_key(name) {
                let entry = Element::new("Override")
                    .with("PartName", format!("/{name}"))
                    .with("ContentType", kind);
                root = root.child(entry);
            }
        }
        root.to_part()
    }

    pub(super) fn set_default_type(&mut self, extension: &str, kind: &str) {
        self.defaults.insert(extension.to_owned(), kind.to_owned());
    }

    /// Turns the addresses of the strict form of the format into those everybody writes.
    pub(super) fn make_transitional(&mut self) {
        const STRICT: &str = "http://purl.oclc.org/ooxml/";
        let pairs = [
            ("spreadsheetml/main", "spreadsheetml/2006/main"),
            (
                "officeDocument/relationships",
                "officeDocument/2006/relationships",
            ),
            ("drawingml/main", "drawingml/2006/main"),
            ("drawingml/chart", "drawingml/2006/chart"),
            (
                "drawingml/spreadsheetDrawing",
                "drawingml/2006/spreadsheetDrawing",
            ),
        ];
        let strict = |data: &[u8]| {
            let head = &data[..data.len().min(4096)];
            head.windows(STRICT.len()).any(|w| w == STRICT.as_bytes())
        };
        for data in self.parts.values_mut() {
            if !strict(data) {
                continue;
            }
            let Ok(text) = std::str::from_utf8(data) else {
                continue;
            };
            let mut text = text.to_owned();
            for (from, to) in pairs {
                let to = format!("http://schemas.openxmlformats.org/{to}");
                text = text.replace(&format!("{STRICT}{from}"), &to);
            }
            *data = text
                .replace(" conformance=\"strict\"", "")
                .into_bytes()
                .into();
        }
    }

    /// Copies a part of another package, and everything it leads to, under the same names.
    pub(super) fn copy_from(&mut self, other: &Package, name: &str) {
        let Some(name) = other.find(name) else {
            return;
        };
        if self.parts.contains_key(name) {
            return;
        }
        self.copy_one(other, name);
        let rels = rels_name(name);
        if let Some(rels) = other.find(&rels) {
            let data = Arc::clone(&other.parts[rels]);
            self.parts.insert(rels.to_owned(), data);
        }
        for rel in other.rels(name) {
            if !rel.external {
                self.copy_from(other, &rel.target);
            }
        }
    }

    /// Copies one part without what it leads to.
    pub(super) fn copy_one(&mut self, other: &Package, name: &str) {
        let Some(name) = other.find(name) else {
            return;
        };
        self.parts
            .insert(name.to_owned(), Arc::clone(&other.parts[name]));
        if let Some(kind) = other.own_type(name) {
            self.types.insert(name.to_owned(), kind.clone());
        } else if let Some((_, extension)) = name.rsplit_once('.') {
            let extension = extension.to_lowercase();
            if let Some(kind) = other.defaults.get(&extension) {
                if extension == "xml" {
                    self.types.insert(name.to_owned(), kind.clone());
                } else {
                    self.defaults.insert(extension, kind.clone());
                }
            }
        }
    }

    /// Writes relationships whose targets are given as seen from the part.
    pub(super) fn put_rels_relative(&mut self, part: &str, rels: &[Rel]) {
        self.put_rels(part, rels);
        let name = rels_name(part);
        if let Some(data) = self.parts.get(&name) {
            let text = String::from_utf8_lossy(data).replace("Target=\"/", "Target=\"");
            self.parts.insert(name, text.into_bytes().into());
        }
    }

    /// Writes the relationships of a part, or nothing if there are none.
    pub(super) fn put_rels(&mut self, part: &str, rels: &[Rel]) {
        if rels.is_empty() {
            return;
        }
        let mut root = Element::new("Relationships").with("xmlns", RELATIONSHIPS_NS);
        for rel in rels {
            let mut entry = Element::new("Relationship")
                .with("Id", &rel.id)
                .with("Type", &rel.kind);
            if rel.external {
                entry = entry
                    .with("Target", &rel.target)
                    .with("TargetMode", "External");
            } else {
                entry = entry.with("Target", format!("/{}", rel.target));
            }
            root = root.child(entry);
        }
        self.parts.insert(rels_name(part), root.to_part().into());
    }
}

/// The relationships a part gets while it is written; every one has its own id.
#[derive(Debug, Default)]
pub(super) struct Rels {
    pub(super) list: Vec<Rel>,
}

impl Rels {
    /// Adds a relationship of a common office kind and returns its id.
    pub(super) fn add(&mut self, kind: &str, target: &str) -> String {
        self.add_as(&format!("{OFFICE_RELS}/{kind}"), target, false)
    }

    pub(super) fn add_as(&mut self, kind: &str, target: &str, external: bool) -> String {
        let id = self.free_id();
        self.list.push(Rel {
            id: id.clone(),
            kind: kind.to_owned(),
            target: target.to_owned(),
            external,
        });
        id
    }

    /// Keeps a relationship of the opened file under its own id.
    pub(super) fn keep(&mut self, rel: &Rel) {
        if self.list.iter().all(|r| r.id != rel.id) {
            self.list.push(rel.clone());
        }
    }

    fn free_id(&self) -> String {
        let mut n = self.list.len() + 1;
        loop {
            let id = format!("rIdc{n}");
            if self.list.iter().all(|r| r.id != id) {
                return id;
            }
            n += 1;
        }
    }
}

fn rels_name(part: &str) -> String {
    match part.rsplit_once('/') {
        Some((folder, name)) => format!("{folder}/_rels/{name}.rels"),
        None => format!("_rels/{part}.rels"),
    }
}

/// The part a target names, seen from another part.
fn resolve(from: &str, target: &str) -> String {
    let target = target.split('#').next().unwrap_or(target);
    if let Some(absolute) = target.strip_prefix('/') {
        return absolute.to_owned();
    }
    let mut path: Vec<&str> = from.split('/').collect();
    path.pop();
    for step in target.split('/') {
        match step {
            "" | "." => {}
            ".." => {
                path.pop();
            }
            step => path.push(step),
        }
    }
    path.join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_are_seen_from_their_part() {
        assert_eq!(
            resolve("xl/workbook.xml", "worksheets/sheet1.xml"),
            "xl/worksheets/sheet1.xml"
        );
        assert_eq!(
            resolve("xl/worksheets/sheet1.xml", "../drawings/d.xml"),
            "xl/drawings/d.xml"
        );
        assert_eq!(
            resolve("xl/workbook.xml", "/xl/styles.xml"),
            "xl/styles.xml"
        );
        assert_eq!(resolve("", "../../../etc/x"), "etc/x");
    }

    #[test]
    fn a_package_reads_back_what_it_wrote() {
        let mut package = Package::default();
        package.put("a/b.xml", b"<x/>".to_vec(), Some("text/x"));
        package.put_rels(
            "a/b.xml",
            &[Rel {
                id: "r1".to_owned(),
                kind: format!("{OFFICE_RELS}/image"),
                target: "a/i.png".to_owned(),
                external: false,
            }],
        );
        let read = Package::read(&package.write().unwrap()).unwrap();
        assert_eq!(read.content_type("a/b.xml"), Some("text/x"));
        let rels = read.rels("a/b.xml");
        assert_eq!(rels[0].target, "a/i.png");
        assert!(rels[0].is("image"));
    }

    #[test]
    fn a_copied_part_keeps_its_type() {
        let mut package = Package::default();
        package.put("a/b.xml", b"<x/>".to_vec(), None);
        // Some programs write the name here in another case.
        package.types.insert("A/B.xml".to_owned(), "text/x".into());
        let mut copy = Package::default();
        copy.copy_one(&package, "a/b.xml");
        assert_eq!(copy.content_type("a/b.xml"), Some("text/x"));
    }

    #[test]
    fn what_is_no_package_is_an_error() {
        for bytes in [
            &b""[..],
            b"hello",
            b"PK\x03\x04",
            &[0xD0, 0xCF, 0x11, 0xE0, 0],
        ] {
            assert!(Package::read(bytes).is_err());
        }
    }
}
