//! Reading and writing documents without changing how they are stored: the encoding, the byte
//! order mark and the line endings of a file are kept, and a save replaces the file in one step.

use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use nsh_core::prelude::*;

/// How a text file is stored on disk.
#[derive(Debug, Clone, PartialEq, Eq, JsObject)]
pub struct NativeTextFormat {
    /// "utf-8", "utf-16le", "utf-16be" or "windows-1252".
    pub encoding: String,
    /// Whether the file starts with a byte order mark.
    pub bom: bool,
    /// Whether its lines end with a carriage return and a line feed.
    pub crlf: bool,
}

impl Default for NativeTextFormat {
    fn default() -> Self {
        Self {
            encoding: UTF_8.to_owned(),
            bom: false,
            crlf: false,
        }
    }
}

const UTF_8: &str = "utf-8";
const UTF_16_LE: &str = "utf-16le";
const UTF_16_BE: &str = "utf-16be";
const WINDOWS_1252: &str = "windows-1252";

/// The characters of the Windows-1252 bytes `0x80..=0x9F`; the five unassigned ones map to themselves.
const WINDOWS_1252_HIGH: [char; 32] = [
    '\u{20AC}', '\u{81}', '\u{201A}', '\u{192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}',
    '\u{2C6}', '\u{2030}', '\u{160}', '\u{2039}', '\u{152}', '\u{8D}', '\u{17D}', '\u{8F}',
    '\u{90}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}',
    '\u{2DC}', '\u{2122}', '\u{161}', '\u{203A}', '\u{153}', '\u{9D}', '\u{17E}', '\u{178}',
];

fn decode_windows_1252(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| match b {
            0x80..=0x9F => WINDOWS_1252_HIGH[usize::from(b - 0x80)],
            _ => char::from(b),
        })
        .collect()
}

/// The byte of a character that can be seen in Windows-1252, the encoding of the fonts of a PDF.
pub(crate) fn windows_1252_code(c: char) -> Option<u8> {
    match c {
        ' '..='~' | '\u{A0}'..='\u{FF}' => u8::try_from(u32::from(c)).ok(),
        _ if c.is_control() => None,
        _ => {
            let at = WINDOWS_1252_HIGH.iter().position(|&h| h == c)?;
            u8::try_from(0x80 + at).ok()
        }
    }
}

fn encode_windows_1252(text: &str) -> Option<Vec<u8>> {
    text.chars()
        .map(|c| {
            if let Some(i) = WINDOWS_1252_HIGH.iter().position(|&h| h == c) {
                return u8::try_from(0x80 + i).ok();
            }
            u8::try_from(u32::from(c)).ok()
        })
        .collect()
}

fn decode_utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> Result<String, String> {
    if !bytes.len().is_multiple_of(2) {
        return Err("the UTF-16 text is cut off".to_owned());
    }
    let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|&p| unit(p)).collect();
    String::from_utf16(&units).map_err(|_| "the UTF-16 text is damaged".to_owned())
}

/// Decodes the bytes of a text file. Line endings are reported in the format and left in the text.
pub(crate) fn decode(bytes: Vec<u8>) -> Result<(String, NativeTextFormat), String> {
    let (text, encoding, bom) = if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        let text = String::from_utf8(bytes[3..].to_vec())
            .map_err(|_| "the UTF-8 text is damaged".to_owned())?;
        (text, UTF_8, true)
    } else if bytes.starts_with(&[0xFF, 0xFE]) {
        (
            decode_utf16(&bytes[2..], u16::from_le_bytes)?,
            UTF_16_LE,
            true,
        )
    } else if bytes.starts_with(&[0xFE, 0xFF]) {
        (
            decode_utf16(&bytes[2..], u16::from_be_bytes)?,
            UTF_16_BE,
            true,
        )
    } else {
        match String::from_utf8(bytes) {
            Ok(text) => (text, UTF_8, false),
            Err(err) => {
                let bytes = err.into_bytes();
                if bytes.contains(&0) {
                    return Err("this is not a text file".to_owned());
                }
                (decode_windows_1252(&bytes), WINDOWS_1252, false)
            }
        }
    };
    let crlf_count = text.matches("\r\n").count();
    let crlf = crlf_count > 0 && crlf_count * 2 >= text.matches('\n').count();
    let format = NativeTextFormat {
        encoding: encoding.to_owned(),
        bom,
        crlf,
    };
    Ok((text, format))
}

/// Reads and decodes a text file.
pub(crate) fn read_text_file(file_path: &str) -> Result<(String, NativeTextFormat), String> {
    let bytes = fs::read(file_path).map_err(|e| e.to_string())?;
    decode(bytes)
}

/// The bytes of `text` (whose line endings are already right) in the encoding of `format`. A character
/// Windows-1252 lacks makes the file UTF-8 with a byte order mark, which other apps still recognize.
pub(crate) fn encode(text: &str, format: &NativeTextFormat) -> Vec<u8> {
    let with_mark = |mark: &[u8], body: Vec<u8>| [mark, &body].concat();
    match format.encoding.as_str() {
        UTF_16_LE => with_mark(
            &[0xFF, 0xFE],
            text.encode_utf16().flat_map(u16::to_le_bytes).collect(),
        ),
        UTF_16_BE => with_mark(
            &[0xFE, 0xFF],
            text.encode_utf16().flat_map(u16::to_be_bytes).collect(),
        ),
        WINDOWS_1252 => encode_windows_1252(text)
            .unwrap_or_else(|| with_mark(&[0xEF, 0xBB, 0xBF], text.as_bytes().to_vec())),
        _ if format.bom => with_mark(&[0xEF, 0xBB, 0xBF], text.as_bytes().to_vec()),
        _ => text.as_bytes().to_vec(),
    }
}

/// Whether the text can be streamed to the file as it is.
pub(crate) fn is_utf8(format: &NativeTextFormat) -> bool {
    !matches!(
        format.encoding.as_str(),
        UTF_16_LE | UTF_16_BE | WINDOWS_1252
    )
}

/// Writes text with `\n` line endings to a file stored as `format`. Returns the byte count.
pub(crate) fn write_text_file(
    file_path: &str,
    text: &str,
    format: &NativeTextFormat,
) -> Result<u64, String> {
    let bytes = if format.crlf {
        encode(&text.replace("\r\n", "\n").replace('\n', "\r\n"), format)
    } else {
        encode(text, format)
    };
    write_file(file_path, |w| w.write_all(&bytes))?;
    Ok(bytes.len() as u64)
}

/// Writes a file through `write`, creating its folder. The new content is written beside the file and then
/// takes its place, so a crash or a full disk never leaves half a document. Where that is not possible
/// (a folder that takes no new files, a file another app holds open) the file is written in place; if that
/// fails halfway, the copy beside it stays.
pub(crate) fn write_file(
    file_path: &str,
    write: impl Fn(&mut BufWriter<File>) -> io::Result<()>,
) -> Result<(), String> {
    let fail = |e: io::Error| format!("Could not write `{file_path}`: {e}");
    let path = Path::new(file_path);
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(fail)?;
    }
    // A link stays a link: the file it points to is replaced.
    let target = match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => fs::canonicalize(path).map_err(fail)?,
        _ => path.to_path_buf(),
    };
    let existing = fs::metadata(&target).ok();
    if existing
        .as_ref()
        .is_some_and(|m| m.permissions().readonly())
    {
        return Err(format!("`{file_path}` is read-only"));
    }

    let fill = |file: File| -> io::Result<()> {
        let mut w = BufWriter::with_capacity(256 * 1024, file);
        write(&mut w)?;
        w.flush()?;
        w.get_ref().sync_all()
    };
    let temporary = temporary_beside(&target);
    let file = match File::create_new(&temporary) {
        Ok(file) => file,
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded
            ) =>
        {
            return Err(fail(e));
        }
        Err(_) => return File::create(&target).and_then(fill).map_err(fail),
    };
    let remove_copy = |e: io::Error| {
        let _ = fs::remove_file(&temporary);
        fail(e)
    };
    fill(file).map_err(remove_copy)?;
    let replace = || {
        if let Some(meta) = &existing {
            fs::set_permissions(&temporary, meta.permissions())?;
        }
        fs::rename(&temporary, &target)
    };
    if replace().is_ok() {
        return Ok(());
    }
    let file = File::create(&target).map_err(remove_copy)?;
    fill(file).map_err(|e| format!("{}. Your text is in `{}`", fail(e), temporary.display()))?;
    let _ = fs::remove_file(&temporary);
    Ok(())
}

fn temporary_beside(target: &Path) -> PathBuf {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    target.with_file_name(format!(".{name}.{}-{id}.tmp", std::process::id()))
}

/// Text files, stored as they were found.
#[module]
pub struct TextNative;

#[module]
impl TextNative {
    /// Writes `text` (with `\n` line endings) to a file on a background thread, stored as `format` says
    /// (UTF-8 without a byte order mark when left out). Resolves with the byte count.
    pub async fn save_text_async(
        file_path: String,
        text: String,
        format: Option<NativeTextFormat>,
    ) -> Result<u64, String> {
        blocking(move || write_text_file(&file_path, &text, &format.unwrap_or_default()))
            .await
            .map_err(|err| format!("Background save failed: {err}"))?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("commahash-{name}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn keeps_encodings_byte_order_marks_and_line_endings() {
        let utf16 = |text: &str| -> Vec<u8> {
            [0xFF, 0xFE]
                .into_iter()
                .chain(text.encode_utf16().flat_map(u16::to_le_bytes))
                .collect()
        };
        let cases: Vec<(Vec<u8>, &str, &str)> = vec![
            ("ação\n".as_bytes().to_vec(), "ação\n", UTF_8),
            ("\u{FEFF}a\r\nb\r\n".as_bytes().to_vec(), "a\nb\n", UTF_8),
            (
                b"a\xE7\xE3o \x80 5\r\n".to_vec(),
                "ação € 5\n",
                WINDOWS_1252,
            ),
            (utf16("olá\r\n"), "olá\n", UTF_16_LE),
        ];
        let dir = scratch_dir("textio");
        let file = dir.join("note.md");
        let path = file.to_string_lossy();
        for (bytes, text, encoding) in cases {
            fs::write(&file, &bytes).unwrap();
            let (read, format) = read_text_file(&path).unwrap();
            assert_eq!(read.replace("\r\n", "\n"), text);
            assert_eq!(format.encoding, encoding);
            write_text_file(&path, text, &format).unwrap();
            assert_eq!(fs::read(&file).unwrap(), bytes);
        }

        // A character the old encoding lacks is never lost.
        let format = NativeTextFormat {
            encoding: WINDOWS_1252.to_owned(),
            ..NativeTextFormat::default()
        };
        write_text_file(&path, "日本\n", &format).unwrap();
        assert_eq!(read_text_file(&path).unwrap().0, "日本\n");

        assert!(decode(vec![0x89, b'P', 0, 0xFF]).is_err());
        assert_eq!(
            fs::read_dir(&dir).unwrap().count(),
            1,
            "no temporary file is left"
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_failed_save_leaves_the_file_as_it_was() {
        let dir = scratch_dir("atomic");
        let file = dir.join("note.md");
        fs::write(&file, "before").unwrap();
        let mut permissions = fs::metadata(&file).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&file, permissions.clone()).unwrap();
        let saved = write_text_file(
            &file.to_string_lossy(),
            "after",
            &NativeTextFormat::default(),
        );
        assert!(saved.unwrap_err().contains("read-only"));
        assert_eq!(fs::read_to_string(&file).unwrap(), "before");
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        fs::set_permissions(&file, permissions).unwrap();

        // A disk that is full before all of the text is on it.
        let path = file.to_string_lossy();
        let saved = write_file(&path, |w| {
            w.write_all(b"aft")?;
            Err(io::ErrorKind::StorageFull.into())
        });
        assert!(saved.is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "before");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// Windows does not replace a file that another app holds open.
    #[cfg(target_os = "windows")]
    #[test]
    fn a_file_in_use_is_written_in_place() {
        use std::os::windows::fs::OpenOptionsExt as _;
        const READ_AND_WRITE: u32 = 3;

        let dir = scratch_dir("in-use");
        let file = dir.join("note.md");
        fs::write(&file, "before").unwrap();
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(READ_AND_WRITE)
            .open(&file)
            .unwrap();
        let path = file.to_string_lossy();
        write_file(&path, |w| w.write_all(b"after")).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "after");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);

        // The text is not lost when the disk fills up during that.
        let writes = std::cell::Cell::new(0);
        let failed = write_file(&path, |w| {
            writes.set(writes.get() + 1);
            if writes.get() > 1 {
                return Err(io::ErrorKind::StorageFull.into());
            }
            w.write_all(b"newest")
        });
        assert!(failed.unwrap_err().contains(".tmp"));
        let copies = fs::read_dir(&dir).unwrap().flatten();
        let mut texts: Vec<_> = copies
            .map(|copy| fs::read_to_string(copy.path()).unwrap())
            .collect();
        texts.sort();
        assert_eq!(texts, ["", "newest"]);
        drop(held);
        fs::remove_dir_all(&dir).unwrap();
    }
}
