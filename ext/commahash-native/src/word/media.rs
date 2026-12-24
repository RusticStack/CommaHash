//! Pictures: showing the ones in a document to the editor and taking new ones in.

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash as _, Hasher as _};
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, Once};
use std::time::{Duration, SystemTime};

use image::{DynamicImage, ImageFormat, ImageReader, Limits};

use super::NativeWordPicture;
use super::package::{Package, Relation};
use crate::export::{decode_base64, file_uri_to_local_path, inspect_raster_bytes};

/// Pictures up to this size are handed over in the document itself.
const MOST_INLINE: usize = 32 * 1024;
/// The most bytes a picture that is put in may have.
const MOST_BYTES: u64 = 100 * 1024 * 1024;
const MOST_PIXELS: u32 = 30_000;

/// The kinds of picture the editor and Word both show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Png,
    Jpeg,
    Gif,
    Bmp,
    WebP,
}

impl Kind {
    pub(super) fn of(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            Some(Self::Png)
        } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
            Some(Self::Jpeg)
        } else if bytes.starts_with(b"GIF8") {
            Some(Self::Gif)
        } else if bytes.starts_with(b"BM") && bytes.len() > 26 {
            Some(Self::Bmp)
        } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
            Some(Self::WebP)
        } else {
            None
        }
    }

    pub(super) fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpeg",
            Self::Gif => "gif",
            Self::Bmp => "bmp",
            Self::WebP => "webp",
        }
    }

    pub(super) fn mime(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::Bmp => "image/bmp",
            Self::WebP => "image/webp",
        }
    }

    fn format(self) -> ImageFormat {
        match self {
            Self::Png => ImageFormat::Png,
            Self::Jpeg => ImageFormat::Jpeg,
            Self::Gif => ImageFormat::Gif,
            Self::Bmp => ImageFormat::Bmp,
            Self::WebP => ImageFormat::WebP,
        }
    }
}

pub(super) fn base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let group = u32::from(chunk[0]) << 16
            | u32::from(*chunk.get(1).unwrap_or(&0)) << 8
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for at in 0..4 {
            if at <= chunk.len() {
                out.push(char::from(DIGITS[(group >> (18 - 6 * at) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn folder() -> PathBuf {
    std::env::temp_dir().join("commahash-media")
}

/// Removes pictures that were last used long ago.
fn tidy() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        for entry in fs::read_dir(folder()).into_iter().flatten().flatten() {
            let is_old = entry
                .metadata()
                .and_then(|meta| meta.modified())
                .ok()
                .and_then(|time| time.elapsed().ok())
                .is_some_and(|age| age > Duration::from_hours(24 * 7));
            if is_old {
                let _ = fs::remove_file(entry.path());
            }
        }
    });
}

/// Where the editor finds a picture: in the address itself, or in a file for a large one.
fn show(bytes: &[u8]) -> Option<String> {
    let kind = Kind::of(bytes)?;
    if bytes.len() <= MOST_INLINE {
        return Some(format!("data:{};base64,{}", kind.mime(), base64(bytes)));
    }
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    tidy();
    let path = folder().join(format!("{:016x}.{}", hasher.finish(), kind.extension()));
    let is_there = fs::metadata(&path).is_ok_and(|meta| meta.len() == bytes.len() as u64);
    if is_there {
        // It is in use again, so it must not count as old.
        let file = fs::File::options().write(true).open(&path);
        let _ = file.and_then(|file| file.set_modified(SystemTime::now()));
    } else {
        fs::create_dir_all(folder()).ok()?;
        fs::write(&path, bytes).ok()?;
    }
    Some(path.to_string_lossy().into_owned())
}

/// Where the editor finds each picture that the relations name, by part.
pub(super) fn show_all(package: &Package, relations: &[Relation]) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for relation in relations
        .iter()
        .filter(|r| r.kind == "image" && !r.external)
    {
        if out.contains_key(&relation.target) {
            continue;
        }
        // A picture that cannot be read is shown as a box instead.
        if let Ok(Some(bytes)) = package.read(&relation.target)
            && let Some(src) = show(&bytes)
        {
            out.insert(relation.target.clone(), src);
        }
    }
    out
}

/// A picture ready to go into a document.
#[derive(Debug)]
pub(super) struct Picture {
    pub(super) bytes: Vec<u8>,
    pub(super) kind: Kind,
    pub(super) width: u32,
    pub(super) height: u32,
}

/// Pictures already read, by their `src`, so that saving again does not need the files.
pub(super) type Pictures = Mutex<HashMap<String, Arc<Picture>>>;

fn reader(bytes: &[u8], kind: Kind) -> ImageReader<Cursor<&[u8]>> {
    let mut reader = ImageReader::with_format(Cursor::new(bytes), kind.format());
    let mut limits = Limits::default();
    limits.max_image_width = Some(MOST_PIXELS);
    limits.max_image_height = Some(MOST_PIXELS);
    limits.max_alloc = Some(512 * 1024 * 1024);
    reader.limits(limits);
    reader
}

/// Unpacks a picture that is not a JPEG.
pub(super) fn decode(bytes: &[u8]) -> Option<DynamicImage> {
    let kind = Kind::of(bytes).filter(|kind| *kind != Kind::Jpeg)?;
    reader(bytes, kind).decode().ok()
}

pub(super) fn read_source(src: &str) -> Result<Vec<u8>, String> {
    if let Some(data) = src.strip_prefix("data:") {
        let (head, body) = data
            .split_once(',')
            .ok_or_else(|| "A picture in the document cannot be read".to_owned())?;
        if !head.ends_with(";base64") {
            return Err("A picture in the document cannot be read".to_owned());
        }
        return decode_base64(body)
            .ok_or_else(|| "A picture in the document cannot be read".to_owned());
    }
    if src.starts_with("http://") || src.starts_with("https://") {
        return Err(
            "A picture from the web cannot be saved in the document. Save the picture to a file and insert that"
                .to_owned(),
        );
    }
    let path = if src.starts_with("file:") {
        file_uri_to_local_path(src)
    } else {
        PathBuf::from(src)
    };
    let missing = |_| format!("The picture {} cannot be read", path.display());
    let size = fs::metadata(&path).map_err(missing)?.len();
    if size > MOST_BYTES {
        return Err(format!("The picture {} is too large", path.display()));
    }
    fs::read(&path).map_err(missing)
}

impl Picture {
    /// Takes in a picture of any kind the editor shows.
    fn of(bytes: Vec<u8>) -> Result<Self, String> {
        let unknown = || {
            "A picture has a format that Word documents cannot hold. Use PNG, JPEG, GIF, BMP or WebP"
                .to_owned()
        };
        let kind = Kind::of(&bytes).ok_or_else(unknown)?;
        Ok(if kind == Kind::Jpeg {
            let raster = inspect_raster_bytes(bytes).ok_or_else(unknown)?;
            Picture {
                width: raster.width,
                height: raster.height,
                bytes: raster.bytes,
                kind,
            }
        } else if kind == Kind::WebP {
            // Older versions of Word do not show WebP.
            let image = reader(&bytes, kind).decode().map_err(|_| unknown())?;
            let mut png = Vec::new();
            image
                .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
                .map_err(|_| unknown())?;
            Picture {
                width: image.width(),
                height: image.height(),
                bytes: png,
                kind: Kind::Png,
            }
        } else {
            let (width, height) = reader(&bytes, kind)
                .into_dimensions()
                .map_err(|_| unknown())?;
            Picture {
                bytes,
                kind,
                width,
                height,
            }
        })
    }
}

/// A picture as the editor takes it.
pub(super) fn from_bytes(bytes: &[u8]) -> Result<NativeWordPicture, String> {
    let picture = Picture::of(bytes.to_vec())?;
    let src = show(bytes).ok_or_else(|| "The picture could not be kept".to_owned())?;
    Ok(NativeWordPicture {
        src,
        width: picture.width,
        height: picture.height,
    })
}

/// Reads the picture a `src` names: a file, a `file:` address or a `data:` address.
pub(super) fn load(src: &str, pictures: &Pictures) -> Result<Arc<Picture>, String> {
    if let Ok(known) = pictures.lock()
        && let Some(picture) = known.get(src)
    {
        return Ok(Arc::clone(picture));
    }
    let picture = Arc::new(Picture::of(read_source(src)?)?);
    if let Ok(mut known) = pictures.lock() {
        known.insert(src.to_owned(), Arc::clone(&picture));
    }
    Ok(picture)
}
