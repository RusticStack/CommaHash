//! The computer's fonts: finding the ones a document names, measuring text and putting the letters used in a PDF.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::sync::OnceLock;

use fontdb::{Database, FaceInfo, ID, Stretch, Style};
use ttf_parser::{Face as Parsed, Permissions, RawFace, Tag};

/// Fonts to look in for signs the wanted font does not have.
const WITH_MANY_SIGNS: &[&str] = &[
    "Segoe UI",
    "Segoe UI Symbol",
    "Segoe UI Emoji",
    "Arial",
    "Microsoft YaHei",
    "Yu Gothic",
    "Malgun Gothic",
    "Nirmala UI",
    "Leelawadee UI",
    "Helvetica Neue",
    "PingFang SC",
    "Hiragino Sans",
    "Apple Symbols",
    "Arial Unicode MS",
    "DejaVu Sans",
    "Noto Sans",
    "Noto Sans CJK SC",
    "Noto Sans Symbols2",
];
const SANS: &[&str] = &[
    "Arial",
    "Helvetica Neue",
    "Helvetica",
    "Liberation Sans",
    "Segoe UI",
    "DejaVu Sans",
    "Noto Sans",
];
const SERIF: &[&str] = &[
    "Times New Roman",
    "Times",
    "Liberation Serif",
    "Tinos",
    "DejaVu Serif",
    "Noto Serif",
];
const MONO: &[&str] = &[
    "Consolas",
    "Courier New",
    "Menlo",
    "Courier",
    "Liberation Mono",
    "DejaVu Sans Mono",
    "Noto Sans Mono",
];

/// Fonts that look or measure like the one named, the best first.
fn relatives(name: &str) -> Vec<&'static str> {
    let has = |words: &[&str]| words.iter().any(|word| name.contains(word));
    let mut out = Vec::new();
    if has(&["calibri", "aptos", "carlito"]) {
        out.extend(["Calibri", "Carlito"]);
    } else if has(&["cambria", "caladea"]) {
        out.extend(["Cambria", "Caladea"]);
    } else if has(&["arial narrow"]) {
        out.push("Liberation Sans Narrow");
    }
    if super::styles::is_code_font(name) {
        out.extend(MONO);
    } else if has(&[
        "times",
        "serif",
        "roman",
        "cambria",
        "caladea",
        "garamond",
        "georgia",
        "book",
        "palatino",
        "century",
        "minion",
        "baskerville",
        "didot",
        "bodoni",
        "constantia",
        "tinos",
    ]) && !has(&["sans", "gothic"])
    {
        out.extend(SERIF);
    }
    out.extend(SANS);
    out.extend(SERIF);
    out
}

/// A family without the word for its weight, and that weight.
fn weight_in(name: &str) -> Option<(&str, u16)> {
    [
        (" semilight", 350),
        (" light", 300),
        (" thin", 100),
        (" medium", 500),
        (" semibold", 600),
        (" demibold", 600),
        (" demi", 600),
        (" black", 900),
        (" heavy", 900),
        (" regular", 400),
    ]
    .iter()
    .find_map(|(word, weight)| Some((name.strip_suffix(word)?, *weight)))
}

fn installed() -> &'static Database {
    static FONTS: OnceLock<Database> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut db = Database::new();
        db.load_system_fonts();
        db
    })
}

/// A font that is in use.
pub(crate) struct Face {
    data: Vec<u8>,
    index: u32,
    name: String,
    /// Whether its letters are drawn the PostScript way.
    is_cff: bool,
    weight: u16,
    italic: bool,
    monospaced: bool,
    /// How far lines reach above and below the letters' foot and the space between them, for a size of 1.
    pub(super) ascent: f32,
    pub(super) descent: f32,
    pub(super) gap: f32,
    glyphs: HashMap<char, Option<(u16, f32)>>,
    /// The signs drawn: what each stands for and its width.
    used: BTreeMap<u16, (char, f32)>,
}

impl Face {
    fn open(info: &FaceInfo) -> Option<Self> {
        let (data, index) =
            installed().with_face_data(info.id, |data, index| (data.to_vec(), index))?;
        let face = Parsed::parse(&data, index).ok()?;
        let tables = face.tables();
        let is_cff = tables.cff.is_some();
        if !is_cff && tables.glyf.is_none() || face.permissions() == Some(Permissions::Restricted) {
            return None;
        }
        let units = f32::from(face.units_per_em().max(1));
        let hhea = &tables.hhea;
        let (above, below, gap) = (
            i32::from(hhea.ascender),
            -i32::from(hhea.descender),
            i32::from(hhea.line_gap),
        );
        // Lines are as high as in Word on Windows, whatever system this is.
        let (ascent, descent, gap) = match &tables.os2 {
            Some(os2) if os2.use_typographic_metrics() => (
                i32::from(os2.typographic_ascender()),
                -i32::from(os2.typographic_descender()),
                i32::from(os2.typographic_line_gap()),
            ),
            Some(os2) => {
                let high = i32::from(os2.windows_ascender());
                // The table keeps how far down as a positive number, the parser turns it around.
                let low = i32::from(os2.windows_descender()).abs();
                (high, low, gap - (high + low - above - below))
            }
            None => (above, below, gap),
        };
        let of_size = |n: i32| n.clamp(0, 10 * units as i32) as f32 / units;
        let (mut ascent, descent) = (of_size(ascent), of_size(descent));
        if ascent + descent < 0.1 {
            ascent = 1.0;
        }
        Some(Self {
            index,
            name: info.post_script_name.clone(),
            is_cff,
            weight: info.weight.0,
            italic: info.style != Style::Normal,
            monospaced: info.monospaced,
            ascent,
            descent,
            gap: of_size(gap),
            glyphs: HashMap::new(),
            used: BTreeMap::new(),
            data,
        })
    }

    /// The code and the width of a sign for a size of 1.
    fn glyph(&mut self, c: char) -> Option<(u16, f32)> {
        if let Some(known) = self.glyphs.get(&c) {
            return *known;
        }
        let found = Parsed::parse(&self.data, self.index).ok().and_then(|face| {
            let id = face.glyph_index(c).filter(|id| id.0 != 0)?;
            let width = f32::from(face.glyph_hor_advance(id).unwrap_or(0))
                / f32::from(face.units_per_em().max(1));
            let code = face
                .tables()
                .cff
                .as_ref()
                .and_then(|cff| cff.glyph_cid(id))
                .unwrap_or(id.0);
            Some((code, width))
        });
        self.glyphs.insert(c, found);
        if let Some((code, width)) = found {
            self.used.entry(code).or_insert((c, width));
        }
        found
    }
}

/// The font for a piece of text and what has to be imitated because no font has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Choice {
    pub(crate) face: usize,
    pub(super) thick: bool,
    pub(super) slant: bool,
}

/// The fonts of a PDF.
#[derive(Default)]
pub(crate) struct Fonts {
    pub(crate) faces: Vec<Face>,
    opened: HashMap<ID, Option<usize>>,
    chosen: HashMap<(String, bool, bool), Choice>,
    substitutes: HashMap<char, Option<usize>>,
}

impl Fonts {
    fn open(&mut self, info: &FaceInfo) -> Option<usize> {
        if let Some(known) = self.opened.get(&info.id) {
            return *known;
        }
        let at = Face::open(info).map(|face| {
            self.faces.push(face);
            self.faces.len() - 1
        });
        self.opened.insert(info.id, at);
        at
    }

    /// The best font of a family that can be used.
    fn in_family(&mut self, name: &str, weight: u16, italic: bool) -> Option<usize> {
        let squeezed: String = name.chars().filter(|c| !c.is_whitespace()).collect();
        let is_named = |info: &FaceInfo| {
            info.families
                .iter()
                .any(|(family, _)| family.to_lowercase() == name)
        };
        let is_exact = |info: &FaceInfo| {
            let own: String = info
                .post_script_name
                .chars()
                .filter(|c| *c != '-')
                .collect();
            own.to_lowercase() == squeezed
        };
        let faces = installed().faces();
        let mut found: Vec<&FaceInfo> = faces
            .filter(|info| is_named(info) || is_exact(info))
            .collect();
        found.sort_by_key(|info| {
            let is_italic = info.style != Style::Normal;
            u32::from(info.weight.0.abs_diff(weight))
                + if is_italic == italic { 0 } else { 1000 }
                + if info.stretch == Stretch::Normal || is_exact(info) {
                    0
                } else {
                    5000
                }
        });
        found.into_iter().find_map(|info| self.open(info))
    }

    /// The font for text; an error when the computer has none.
    pub(crate) fn choose(
        &mut self,
        name: &str,
        bold: bool,
        italic: bool,
    ) -> Result<Choice, String> {
        let key = (name.to_lowercase(), bold, italic);
        if let Some(known) = self.chosen.get(&key) {
            return Ok(*known);
        }
        let name = key.0.as_str();
        let heavy = |own: u16| if bold { own.max(400) + 300 } else { own };
        let face = self
            .in_family(name, heavy(400), italic)
            .or_else(|| {
                let (family, weight) = weight_in(name)?;
                self.in_family(family, heavy(weight), italic)
            })
            .or_else(|| {
                relatives(name)
                    .into_iter()
                    .find_map(|other| self.in_family(&other.to_lowercase(), heavy(400), italic))
            })
            .or_else(|| installed().faces().find_map(|info| self.open(info)))
            .ok_or_else(|| {
                "The PDF could not be written: this computer has no fonts to use".to_owned()
            })?;
        let own = &self.faces[face];
        let choice = Choice {
            face,
            thick: bold && own.weight < 600,
            slant: italic && !own.italic,
        };
        self.chosen.insert(key, choice);
        Ok(choice)
    }

    /// The code and width of a sign in a font, or in another one when that font does not have it.
    pub(crate) fn glyph(&mut self, face: usize, c: char) -> Option<(usize, u16, f32)> {
        if let Some((code, width)) = self.faces[face].glyph(c) {
            return Some((face, code, width));
        }
        let other = match self.substitutes.get(&c) {
            Some(known) => *known,
            None => {
                let found = self.substitute(c);
                self.substitutes.insert(c, found);
                found
            }
        }?;
        let (code, width) = self.faces[other].glyph(c)?;
        Some((other, code, width))
    }

    fn substitute(&mut self, c: char) -> Option<usize> {
        if let Some(at) = (0..self.faces.len()).find(|at| self.faces[*at].glyph(c).is_some()) {
            return Some(at);
        }
        let has = |info: &FaceInfo| {
            installed()
                .with_face_data(info.id, |data, index| {
                    Parsed::parse(data, index)
                        .is_ok_and(|face| face.glyph_index(c).is_some_and(|id| id.0 != 0))
                })
                .unwrap_or(false)
        };
        let named = |name: &&str| {
            let mut faces = installed().faces();
            faces.find(|info| {
                info.style == Style::Normal
                    && info.weight.0 == 400
                    && info
                        .families
                        .iter()
                        .any(|(family, _)| family.as_str() == *name)
                    && has(info)
            })
        };
        let known = WITH_MANY_SIGNS.iter().filter_map(named);
        let others = installed().faces().filter(|info| has(info));
        known.chain(others).find_map(|info| self.open(info))
    }
}

/* ── In the PDF ── */

fn table(name: &[u8; 4]) -> Tag {
    Tag::from_bytes(name)
}

fn number(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*data.get(at)?, *data.get(at + 1)?]))
}

/// Where the outline of each sign is.
fn outline(raw: &RawFace<'_>, id: u16) -> Option<std::ops::Range<usize>> {
    let loca = raw.table(table(b"loca"))?;
    let long = number(raw.table(table(b"head"))?, 50)? != 0;
    let offset = |at: usize| {
        if long {
            Some(
                (usize::from(number(loca, at * 4)?) << 16) | usize::from(number(loca, at * 4 + 2)?),
            )
        } else {
            Some(usize::from(number(loca, at * 2)?) * 2)
        }
    };
    let range = offset(usize::from(id))?..offset(usize::from(id) + 1)?;
    (range.start < range.end).then_some(range)
}

/// The signs an outline is put together from.
fn components(outline: &[u8]) -> Vec<u16> {
    let mut out = Vec::new();
    if number(outline, 0).is_none_or(|count| count < 0x8000) {
        return out;
    }
    let mut at = 10;
    while let (Some(flags), Some(id)) = (number(outline, at), number(outline, at + 2)) {
        out.push(id);
        at += if flags & 0x01 == 0 { 6 } else { 8 };
        at += match flags {
            _ if flags & 0x08 != 0 => 2,
            _ if flags & 0x40 != 0 => 4,
            _ if flags & 0x80 != 0 => 8,
            _ => 0,
        };
        if flags & 0x20 == 0 || out.len() > 256 {
            break;
        }
    }
    out
}

fn checksum(data: &[u8]) -> u32 {
    data.chunks(4).fold(0, |sum: u32, chunk| {
        let mut word = [0; 4];
        word[..chunk.len()].copy_from_slice(chunk);
        sum.wrapping_add(u32::from_be_bytes(word))
    })
}

/// A TrueType font with only the outlines of the signs used. They keep their numbers.
fn subset(data: &[u8], index: u32, used: impl Iterator<Item = u16>) -> Option<Vec<u8>> {
    let raw = RawFace::parse(data, index).ok()?;
    let glyf = raw.table(table(b"glyf"))?;
    let mut wanted: Vec<u16> = std::iter::once(0).chain(used).collect();
    let mut outlines: BTreeMap<u16, &[u8]> = BTreeMap::new();
    while let Some(id) = wanted.pop() {
        if outlines.contains_key(&id) {
            continue;
        }
        let own = outline(&raw, id)
            .and_then(|range| glyf.get(range))
            .unwrap_or_default();
        outlines.insert(id, own);
        wanted.extend(components(own));
    }
    let count = usize::from(*outlines.keys().next_back()?) + 1;

    let mut new_glyf = Vec::new();
    let mut loca = Vec::with_capacity((count + 1) * 4);
    for id in 0..count {
        loca.extend_from_slice(&(new_glyf.len() as u32).to_be_bytes());
        if let Some(outline) = outlines.get(&(id as u16)) {
            new_glyf.extend_from_slice(outline);
            new_glyf.resize(new_glyf.len().next_multiple_of(4), 0);
        }
    }
    loca.extend_from_slice(&(new_glyf.len() as u32).to_be_bytes());

    let mut head = raw.table(table(b"head"))?.get(..54)?.to_vec();
    head[8..12].fill(0);
    head[50..52].copy_from_slice(&1u16.to_be_bytes());
    let mut maxp = raw.table(table(b"maxp"))?.to_vec();
    maxp.get_mut(4..6)?
        .copy_from_slice(&(count as u16).to_be_bytes());
    let mut hhea = raw.table(table(b"hhea"))?.get(..36)?.to_vec();
    let wide = usize::from(number(&hhea, 34)?).min(count);
    hhea[34..36].copy_from_slice(&(wide as u16).to_be_bytes());
    let mut hmtx = raw.table(table(b"hmtx"))?.to_vec();
    hmtx.resize(wide * 4 + (count - wide) * 2, 0);

    let copied = |name| raw.table(table(name)).map(<[u8]>::to_vec);
    // In the order of their names.
    let tables: Vec<(&[u8; 4], Vec<u8>)> = [
        (b"cvt ", copied(b"cvt ")),
        (b"fpgm", copied(b"fpgm")),
        (b"glyf", Some(new_glyf)),
        (b"head", Some(head)),
        (b"hhea", Some(hhea)),
        (b"hmtx", Some(hmtx)),
        (b"loca", Some(loca)),
        (b"maxp", Some(maxp)),
        (b"prep", copied(b"prep")),
    ]
    .into_iter()
    .filter_map(|(name, data)| Some((name, data?)))
    .collect();

    let mut out = vec![0, 1, 0, 0];
    let power = tables.len().ilog2();
    let range = 16u16 << power;
    out.extend_from_slice(&(tables.len() as u16).to_be_bytes());
    out.extend_from_slice(&range.to_be_bytes());
    out.extend_from_slice(&(power as u16).to_be_bytes());
    out.extend_from_slice(&(tables.len() as u16 * 16 - range).to_be_bytes());
    let mut offset = out.len() + tables.len() * 16;
    let mut head_at = 0;
    for (name, data) in &tables {
        if *name == b"head" {
            head_at = offset;
        }
        out.extend_from_slice(*name);
        out.extend_from_slice(&checksum(data).to_be_bytes());
        out.extend_from_slice(&(offset as u32).to_be_bytes());
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        offset += data.len().next_multiple_of(4);
    }
    for (_, data) in &tables {
        out.extend_from_slice(data);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    let sum = 0xB1B0_AFBA_u32.wrapping_sub(checksum(&out));
    out[head_at + 8..head_at + 12].copy_from_slice(&sum.to_be_bytes());
    Some(out)
}

/// A stream object, packed.
pub(super) fn stream(entries: &str, data: &[u8]) -> Vec<u8> {
    let packed = crate::export::zlib_compress_fast(data);
    let mut out = format!(
        "<</Filter/FlateDecode/Length {}{entries}>>\nstream\n",
        packed.len()
    )
    .into_bytes();
    out.extend_from_slice(&packed);
    out.extend_from_slice(b"\nendstream");
    out
}

impl Face {
    /// The objects of the font in a PDF; the first is the font itself, and `first` its number.
    pub(crate) fn objects(&self, at: usize, first: usize) -> Option<Vec<Vec<u8>>> {
        let face = Parsed::parse(&self.data, self.index).ok()?;
        let units = f32::from(face.units_per_em().max(1));
        let scaled = |n: i16| (f32::from(n) / units * 1000.0).round();

        // A tag of six letters tells parts of one font from each other.
        let tag: String = (0..6)
            .scan(at, |rest, _| {
                let letter = char::from(b'A' + (*rest % 26) as u8);
                *rest /= 26;
                Some(letter)
            })
            .collect();
        let name: String = self
            .name
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
            .take(80)
            .collect();
        let name = format!("{tag}+{}", if name.is_empty() { "Font" } else { &name });

        let mut widths = String::new();
        let mut last = None;
        for (code, (_, width)) in &self.used {
            if last.is_none_or(|last: u16| last.checked_add(1) != Some(*code)) {
                let _ = write!(widths, "{}{code}[", if last.is_some() { "]" } else { "" });
            } else {
                widths.push(' ');
            }
            let _ = write!(widths, "{}", (width * 1000.0).round());
            last = Some(*code);
        }
        if last.is_some() {
            widths.push(']');
        }

        let signs: Vec<(&u16, &(char, f32))> = self.used.iter().collect();
        let mut meanings = "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo <</Registry(Adobe)/Ordering(UCS)/Supplement 0>> def\n/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n".to_owned();
        for some in signs.chunks(100) {
            let _ = writeln!(meanings, "{} beginbfchar", some.len());
            for (code, (c, _)) in some {
                let mut units = [0; 2];
                let hex: String = c
                    .encode_utf16(&mut units)
                    .iter()
                    .map(|unit| format!("{unit:04X}"))
                    .collect();
                let _ = writeln!(meanings, "<{code:04X}> <{hex}>");
            }
            meanings.push_str("endbfchar\n");
        }
        meanings.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");

        let (kind, file_key, file) = if self.is_cff {
            let raw = face.raw_face().table(table(b"CFF "))?;
            (
                "CIDFontType0",
                "FontFile3",
                stream("/Subtype/CIDFontType0C", raw),
            )
        } else {
            let font = subset(&self.data, self.index, self.used.keys().copied())?;
            let length = format!("/Length1 {}", font.len());
            ("CIDFontType2", "FontFile2", stream(&length, &font))
        };
        let same_ids = if self.is_cff {
            ""
        } else {
            "/CIDToGIDMap/Identity"
        };
        let bounds = face.global_bounding_box();
        let flags = 4 | u32::from(self.monospaced) | if self.italic { 64 } else { 0 };
        let height = face.capital_height().map_or(700.0, scaled);
        Some(vec![
            format!(
                "<</Type/Font/Subtype/Type0/BaseFont/{name}/Encoding/Identity-H/DescendantFonts[{} 0 R]/ToUnicode {} 0 R>>",
                first + 1,
                first + 4
            )
            .into_bytes(),
            format!(
                "<</Type/Font/Subtype/{kind}/BaseFont/{name}/CIDSystemInfo<</Registry(Adobe)/Ordering(Identity)/Supplement 0>>/FontDescriptor {} 0 R/DW 1000/W[{widths}]{same_ids}>>",
                first + 2
            )
            .into_bytes(),
            format!(
                "<</Type/FontDescriptor/FontName/{name}/Flags {flags}/FontBBox[{} {} {} {}]/ItalicAngle {}/Ascent {}/Descent {}/CapHeight {height}/StemV {}/{file_key} {} 0 R>>",
                scaled(bounds.x_min),
                scaled(bounds.y_min),
                scaled(bounds.x_max),
                scaled(bounds.y_max),
                face.italic_angle(),
                (self.ascent * 1000.0).round(),
                -(self.descent * 1000.0).round(),
                50 + u32::from(self.weight) / 10,
                first + 3
            )
            .into_bytes(),
            file,
            stream("", meanings.as_bytes()),
        ])
    }

    pub(crate) fn is_used(&self) -> bool {
        !self.used.is_empty()
    }
}
