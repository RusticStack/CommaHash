//! Puts a document on pages and writes them as a PDF.

use std::collections::{HashMap, VecDeque};
use std::io::Write as _;

use image::GenericImageView as _;

use super::fonts::stream;
use super::layout::{Body, Edge, Keep, Op, Press, Rgb, Stack, Start, Strip, Text, split};
use super::media::{Kind, Picture, decode};
use super::model::{Block, Marks, points};
use super::page::Section;
use super::read::{Document, What};
use super::styles::{Counters, number_in};

/// The room between the text and the notes at the foot of a page.
const NOTE_GAP: f32 = 12.0;

/// The kinds of pages, which can have headers and footers of their own, in Word's names.
const KINDS: [&str; 3] = ["default", "first", "even"];
const FIRST: usize = 1;
const EVEN: usize = 2;

/// The page of a section, in points.
#[derive(Debug, Clone)]
struct Area {
    width: f32,
    height: f32,
    left: f32,
    /// How wide the text is.
    wide: f32,
    /// Where the text starts and ends on each kind of page.
    top: [f32; KINDS.len()],
    bottom: [f32; KINDS.len()],
    header_at: f32,
    footer_at: f32,
    title_page: bool,
    continuous: bool,
    first_number: Option<i32>,
    number_format: String,
}

fn area(section: &Section) -> Area {
    let pt = |twips: i32| points(twips) as f32;
    let (width, height) = (
        pt(section.width).min(14_400.0),
        pt(section.height).min(14_400.0),
    );
    let mut left = pt(section.left).max(0.0);
    let mut wide = width - left - pt(section.right).max(0.0);
    if wide < 20.0 {
        (left, wide) = (width * 0.05, width * 0.9);
    }
    let (mut top, mut bottom) = (
        pt(section.top.saturating_abs()),
        height - pt(section.bottom.saturating_abs()),
    );
    if bottom - top < 20.0 {
        (top, bottom) = (height * 0.05, height * 0.95);
    }
    Area {
        width,
        height,
        left,
        wide,
        top: [top; KINDS.len()],
        bottom: [bottom; KINDS.len()],
        header_at: pt(section.header_at).min(height / 2.0),
        footer_at: pt(section.footer_at).min(height / 2.0),
        title_page: section.title_page,
        continuous: section.continuous,
        first_number: section.first_number,
        number_format: section.number_format.clone(),
    }
}

/// A page and what is on it.
struct Leaf {
    section: usize,
    kind: usize,
    number: String,
    drawing: Drawing,
}

#[derive(Default)]
struct Drawing {
    height: f32,
    out: Vec<u8>,
    links: Vec<([f32; 4], usize)>,
}

fn push(out: &mut Vec<u8>, text: std::fmt::Arguments<'_>) {
    // Writing to memory does not fail.
    let _ = out.write_fmt(text);
}

fn push_color(out: &mut Vec<u8>, [r, g, b]: Rgb, operator: &str) {
    let part = |n: u8| (f32::from(n) / 255.0 * 1000.0).round() / 1000.0;
    push(
        out,
        format_args!("{} {} {} {operator} ", part(r), part(g), part(b)),
    );
}

fn round(n: f32) -> f32 {
    (n * 100.0).round() / 100.0
}

impl Drawing {
    fn fill(&mut self, x: f32, y: f32, width: f32, height: f32, color: Rgb) {
        push_color(&mut self.out, color, "rg");
        let below = self.height - y - height;
        push(
            &mut self.out,
            format_args!(
                "{} {} {} {} re f\n",
                round(x),
                round(below),
                round(width),
                round(height)
            ),
        );
    }

    fn strip(&mut self, press: &Press, strip: &Strip, x: f32, y: f32) {
        match &strip.body {
            Body::Ops(ops) => ops.iter().for_each(|op| self.op(press, op, x, y)),
            Body::Row(cells) => {
                for cell in cells {
                    if let Some(back) = cell.back {
                        self.fill(x + cell.x, y, cell.width, strip.height, back);
                    }
                }
                for cell in cells {
                    for (down, inner) in &cell.strips {
                        self.strip(press, inner, x + cell.x + cell.pad, y + down);
                    }
                }
                for cell in cells {
                    let (left, right) = (x + cell.x, x + cell.x + cell.width);
                    let mut line = |edge: Edge, x: f32, y: f32, width: f32, height: f32| {
                        if let Some((thick, color)) = edge {
                            let half = thick / 2.0;
                            self.fill(x - half, y - half, width + thick, height + thick, color);
                        }
                    };
                    let [top, right_edge, bottom, left_edge] = cell.edges;
                    line(top, left, y, cell.width, 0.0);
                    line(bottom, left, y + strip.height, cell.width, 0.0);
                    line(left_edge, left, y, 0.0, strip.height);
                    line(right_edge, right, y, 0.0, strip.height);
                }
            }
        }
    }

    fn op(&mut self, press: &Press, op: &Op, left: f32, top: f32) {
        match op {
            Op::Fill {
                x,
                y,
                width,
                height,
                color,
            } => self.fill(left + x, top + y, *width, *height, *color),
            Op::Image {
                x,
                y,
                width,
                height,
                picture,
            } => {
                let below = self.height - top - y - height;
                push(
                    &mut self.out,
                    format_args!(
                        "q {} 0 0 {} {} {} cm /P{picture} Do Q\n",
                        round(*width),
                        round(*height),
                        round(left + x),
                        round(below)
                    ),
                );
            }
            Op::Link {
                x,
                y,
                width,
                height,
                link,
            } => {
                let (x, y) = (left + x, self.height - top - y);
                self.links.push(([x, y - height, x + width, y], *link));
            }
            Op::Text {
                x,
                y,
                ink,
                codes,
                stretch,
            } => {
                let ink = &press.inks[*ink];
                push_color(&mut self.out, ink.color, "rg");
                let out = &mut self.out;
                push(
                    out,
                    format_args!("BT /F{} {} Tf ", ink.font.face, round(ink.size)),
                );
                if ink.font.thick {
                    // A font without bold letters gets an outline.
                    push(out, format_args!("2 Tr {} w ", round(ink.size * 0.03)));
                    push_color(out, ink.color, "RG");
                }
                let slant = if ink.font.slant { 0.21 } else { 0.0 };
                push(
                    out,
                    format_args!(
                        "1 0 {slant} 1 {} {} Tm ",
                        round(left + x),
                        round(self.height - top - y)
                    ),
                );
                let wider = -(stretch / ink.size.max(0.1) * 1000.0).round();
                out.extend_from_slice(b"[<");
                for (code, is_gap) in codes {
                    push(out, format_args!("{code:04X}"));
                    if *is_gap && wider != 0.0 {
                        push(out, format_args!(">{wider}<"));
                    }
                }
                out.extend_from_slice(b">]TJ");
                out.extend_from_slice(if ink.font.thick {
                    b" 0 Tr ET\n"
                } else {
                    b" ET\n"
                });
            }
        }
    }
}

/* ── Pages ── */

/// Fills pages from top to bottom.
struct Pager<'p> {
    press: &'p Press,
    areas: &'p [Area],
    /// Whether pages on the left are different.
    even_pages: bool,
    leaves: Vec<Leaf>,
    section: usize,
    number: i32,
    y: f32,
    /// Whether nothing is on the page yet, and whether it began because the last one was full.
    fresh: bool,
    soft: bool,
    /// Whether a page break began the page and nothing came after it yet.
    broken: bool,
    /// The notes at the foot of the page and how much room they take.
    feet: Vec<Strip>,
    feet_height: f32,
}

impl Pager<'_> {
    fn area(&self) -> &Area {
        &self.areas[self.section]
    }

    fn kind(&self) -> usize {
        self.leaves.last().map_or(0, |leaf| leaf.kind)
    }

    fn top(&self) -> f32 {
        self.area().top[self.kind()]
    }

    fn bottom(&self) -> f32 {
        self.area().bottom[self.kind()]
    }

    fn open(&mut self, soft: bool, first: bool) {
        let area = &self.areas[self.section];
        self.number = match area.first_number {
            Some(number) if first => number,
            _ => self.number.saturating_add(1),
        };
        self.leaves.push(Leaf {
            section: self.section,
            kind: if first && area.title_page {
                FIRST
            } else if self.even_pages && self.number % 2 == 0 {
                EVEN
            } else {
                0
            },
            number: number_in(self.number, &area.number_format),
            drawing: Drawing {
                height: area.height,
                ..Drawing::default()
            },
        });
        self.y = self.top();
        self.fresh = true;
        self.soft = soft;
        self.broken = false;
        // Notes that did not fit go on here.
        self.feet_height = self.height_of_feet(&self.feet);
    }

    fn height_of_feet(&self, feet: &[Strip]) -> f32 {
        if feet.is_empty() {
            return 0.0;
        }
        let whole: f32 = feet.iter().map(|strip| strip.height).sum::<f32>() + NOTE_GAP;
        whole.min((self.bottom() - self.top()) * 0.6)
    }

    fn close(&mut self) {
        let feet = std::mem::take(&mut self.feet);
        if feet.is_empty() {
            return;
        }
        let bottom = self.bottom();
        let (left, wide) = (self.area().left, self.area().wide);
        let mut y = (bottom - self.feet_height).max(self.top());
        let press = self.press;
        let Some(leaf) = self.leaves.last_mut() else {
            return;
        };
        leaf.drawing.fill(
            left,
            y + NOTE_GAP / 2.0,
            (wide / 3.0).min(144.0),
            0.5,
            [0; 3],
        );
        y += NOTE_GAP;
        let mut drawn = 0;
        for strip in &feet {
            if y + strip.height > bottom + 0.5 && drawn > 0 {
                break;
            }
            leaf.drawing.strip(press, strip, left, y);
            y += strip.height;
            drawn += 1;
        }
        self.feet = feet.into_iter().skip(drawn).collect();
    }

    fn turn(&mut self, soft: bool, first: bool) {
        self.close();
        self.open(soft, first);
    }

    fn feet_with(&self, notes: &[usize]) -> f32 {
        if notes.is_empty() {
            return self.feet_height;
        }
        let new = notes.iter().flat_map(|note| &self.press.notes[*note]);
        let new: f32 = new.map(|strip| strip.height).sum();
        self.feet_height + new + if self.feet.is_empty() { NOTE_GAP } else { 0.0 }
    }

    fn draw(&mut self, strip: &Strip) {
        if !(self.fresh && self.soft) {
            self.y += strip.space;
        }
        let left = self.area().left;
        let y = self.y;
        if let Some(leaf) = self.leaves.last_mut() {
            leaf.drawing.strip(self.press, strip, left, y);
        }
        self.y += strip.height;
        self.fresh = false;
        for note in &strip.notes {
            self.feet.extend(self.press.notes[*note].iter().cloned());
        }
        if !strip.notes.is_empty() {
            self.feet_height = self.height_of_feet(&self.feet);
        }
    }

    fn place(&mut self, strips: Vec<Strip>) {
        let mut queue: VecDeque<Strip> = strips.into();
        while let Some(strip) = queue.pop_front() {
            match strip.start {
                Start::Here => {}
                Start::Page => {
                    // A second break leaves a page empty.
                    if !self.fresh || self.soft || self.broken {
                        self.turn(false, false);
                    }
                    self.broken = matches!(&strip.body, Body::Ops(ops) if ops.is_empty() && strip.height == 0.0);
                    self.soft = false;
                    if self.broken {
                        continue;
                    }
                }
                Start::Section(section) => {
                    let old = self.area().clone();
                    self.section = section;
                    let new = self.area();
                    if !new.continuous || (old.width, old.height) != (new.width, new.height) {
                        self.turn(false, true);
                    }
                    continue;
                }
            }

            // What has to stay together.
            let mut need = strip.height;
            let mut notes = strip.notes.clone();
            if strip.keep != Keep::Free {
                let after = || queue.iter().take_while(|next| next.start == Start::Here);
                // When paragraphs that stay together fill more than a page, they do not.
                let mut chain = strip.height;
                let page = self.bottom() - self.top();
                let is_long = strip.chained
                    && after().take_while(|next| next.chained).any(|next| {
                        chain += next.space + next.height;
                        chain > page
                    });
                let goes_on = |keep: Keep| keep == Keep::Line || keep == Keep::Next && !is_long;
                if goes_on(strip.keep) {
                    for next in after() {
                        need += next.space + next.height;
                        notes.extend(&next.notes);
                        if !goes_on(next.keep) || need > page {
                            break;
                        }
                    }
                }
            }
            let space = if self.fresh && self.soft {
                0.0
            } else {
                strip.space
            };
            let room = |pager: &Self, notes: &[usize]| {
                pager.bottom() - pager.y - pager.feet_with(notes) + 0.05
            };
            let page = self.bottom() - self.top();
            let fits_together = space + need <= room(self, &notes);
            let fits_alone = space + strip.height <= room(self, &strip.notes);
            if fits_together || fits_alone && need > page {
                self.draw(&strip);
                continue;
            }

            let is_row = matches!(strip.body, Body::Row(_));
            let left = room(self, &[]) - space;
            // Small rows go to the next page as they are.
            let strip = if is_row
                && (strip.height > page / 4.0 || self.fresh)
                && left > 30.0
                && strip.height > left
            {
                match split(strip, left) {
                    Ok((upper, lower)) => {
                        self.draw(&upper);
                        queue.push_front(lower);
                        self.turn(true, false);
                        self.repeat(&queue);
                        continue;
                    }
                    Err(strip) => *strip,
                }
            } else {
                strip
            };
            if self.fresh {
                // Nothing makes it fit.
                self.draw(&strip);
                continue;
            }
            self.turn(true, false);
            queue.push_front(strip);
            self.repeat(&queue);
        }
        self.close();
        while !self.feet.is_empty() {
            self.open(true, false);
            self.close();
        }
    }

    /// Draws the heading rows of a table that goes on on this page.
    fn repeat(&mut self, queue: &VecDeque<Strip>) {
        let Some(head) = queue.front().and_then(|strip| strip.head.clone()) else {
            return;
        };
        for strip in head.iter() {
            self.draw(strip);
        }
        // The row after them is still the first of the page.
        self.fresh = true;
    }
}

/// The section that ends with a block.
fn closes(doc: &Document, block: &Block) -> Option<usize> {
    match block {
        Block::Para(para) => doc.para(doc.source(para.src)?)?.section,
        Block::List(list) => {
            let blocks = list.items.iter().flat_map(|item| &item.blocks);
            blocks.filter_map(|block| closes(doc, block)).next_back()
        }
        Block::Opaque(opaque) => {
            let source = doc.objects.get(&opaque.id)?.source?;
            match doc.sources.get(source)?.what {
                What::Opaque { section } => section,
                _ => None,
            }
        }
        _ => None,
    }
}

/// What is above and below the text of each kind of page.
#[derive(Default)]
struct Running {
    docs: HashMap<String, Option<Document>>,
}

impl Running {
    /// Lays out the part for a page; `None` when it has none.
    fn stack(
        &mut self,
        doc: &Document,
        press: &mut Press,
        area: &Area,
        (section, kind, above): (usize, usize, bool),
        page: (String, String),
    ) -> Result<Option<Stack>, String> {
        let Some(name) = doc.running_part(section, above, KINDS[kind]) else {
            return Ok(None);
        };
        if !self.docs.contains_key(&name) {
            // A part that cannot be read does not keep the text from being written.
            let part = doc.part(&name).unwrap_or_default();
            self.docs.insert(name.clone(), part);
        }
        let Some(part) = self.docs.get(&name).and_then(Option::as_ref) else {
            return Ok(None);
        };
        let mut text = Text {
            doc: part,
            counters: Counters::default(),
            page: Some(page),
            inside: false,
            wide: area.wide,
            tall: area.height / 3.0,
            spill: area.left.min(area.width - area.left - area.wide),
        };
        let mut stack = Stack::default();
        press.blocks(&mut text, &part.blocks, area.wide, &mut stack)?;
        Ok(Some(stack))
    }
}

/// Writes a document as a PDF.
pub(super) fn write(doc: &Document) -> Result<Vec<u8>, String> {
    let mut press = Press::new();
    let mut areas: Vec<Area> = doc.sections.iter().map(area).collect();
    if areas.is_empty() {
        let page = doc.page()?;
        let twips = super::model::twips;
        areas.push(area(&Section::plain(
            twips(page.width_pt),
            twips(page.height_pt),
        )));
    }

    // High headers and footers push the text away.
    let mut running = Running::default();
    let some = || ("1".to_owned(), "1".to_owned());
    for (at, area) in areas.iter_mut().enumerate() {
        for kind in 0..KINDS.len() {
            let own = area.clone();
            if let Some(stack) = running.stack(doc, &mut press, &own, (at, kind, true), some())? {
                area.top[kind] =
                    own.top[kind].max((own.header_at + stack.height()).min(own.height * 0.45));
            }
            if let Some(stack) = running.stack(doc, &mut press, &own, (at, kind, false), some())? {
                let foot = own.height - (own.footer_at + stack.height()).min(own.height * 0.45);
                area.bottom[kind] = own.bottom[kind].min(foot);
            }
        }
    }

    let mut section = 0;
    let mut text = Text {
        doc,
        counters: Counters::default(),
        page: None,
        inside: false,
        wide: 0.0,
        tall: 0.0,
        spill: 0.0,
    };
    let mut flow = Stack::default();
    for block in &doc.blocks {
        let own = &areas[section];
        text.wide = own.wide;
        // A picture has to fit on every kind of page.
        let heights = own
            .bottom
            .iter()
            .zip(&own.top)
            .map(|(bottom, top)| bottom - top);
        text.tall = heights.fold(own.height, f32::min) - 1.0;
        text.spill = (own.width - own.left - own.wide - 4.0).max(0.0);
        press.blocks(&mut text, std::slice::from_ref(block), own.wide, &mut flow)?;
        if let Some(next) = closes(doc, block)
            .map(|at| at + 1)
            .filter(|next| *next < areas.len())
        {
            section = next;
            flow.start(Start::Section(next));
        }
    }
    let endnotes = std::mem::take(&mut press.endnotes);
    press.end_notes(&text, &endnotes, areas[section].wide, &mut flow)?;

    let mut pager = Pager {
        press: &press,
        areas: &areas,
        even_pages: doc.defs.habits.even_pages,
        leaves: Vec::new(),
        section: 0,
        number: 0,
        y: 0.0,
        fresh: true,
        soft: false,
        broken: false,
        feet: Vec::new(),
        feet_height: 0.0,
    };
    pager.open(false, true);
    pager.place(flow.strips);
    let mut leaves = pager.leaves;

    let count = leaves.len().to_string();
    for leaf in &mut leaves {
        let area = &areas[leaf.section];
        for above in [true, false] {
            let page = (leaf.number.clone(), count.clone());
            let at = (leaf.section, leaf.kind, above);
            let Some(stack) = running.stack(doc, &mut press, area, at, page)? else {
                continue;
            };
            let mut y = if above {
                area.header_at
            } else {
                area.height - area.footer_at - stack.height()
            };
            for strip in &stack.strips {
                y += strip.space;
                leaf.drawing.strip(&press, strip, area.left, y);
                y += strip.height;
            }
        }
    }
    assemble(&press, leaves, &areas)
}

impl Press {
    /// Sets the notes that stand at the end of the text.
    fn end_notes(
        &mut self,
        text: &Text<'_>,
        notes: &[String],
        width: f32,
        out: &mut Stack,
    ) -> Result<(), String> {
        for (at, note) in notes.iter().enumerate() {
            let number = number_in(at as i32 + 1, "lowerRoman");
            if at == 0 {
                let mut line = Strip::starting(Start::Here);
                line.space = out.after + 12.0;
                line.height = 6.0;
                line.body = Body::Ops(vec![Op::Fill {
                    x: 0.0,
                    y: 0.0,
                    width: (width / 3.0).min(144.0),
                    height: 0.5,
                    color: [0; 3],
                }]);
                out.strips.push(line);
                out.after = 0.0;
            }
            let marks = Marks {
                size: Some(20),
                ..Marks::default()
            };
            self.set_plain(text, &format!("{number}  {note}"), &marks, width, out)?;
        }
        Ok(())
    }
}

/* ── The file ── */

/// Does the same to every item, on all processors.
pub(crate) fn on_all<T: Sync, R: Send>(
    items: &[T],
    work: impl Fn(usize, &T) -> R + Sync,
) -> Vec<R> {
    let threads = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(items.len().max(1));
    let size = items.len().div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        let work = &work;
        let parts: Vec<_> = items
            .chunks(size)
            .enumerate()
            .map(|(part, items)| {
                scope.spawn(move || -> Vec<R> {
                    let items = items.iter().enumerate();
                    items
                        .map(|(at, item)| work(part * size + at, item))
                        .collect()
                })
            })
            .collect();
        parts
            .into_iter()
            .flat_map(|part| {
                part.join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            })
            .collect()
    })
}

/// The number of color channels in a JPEG and whether Adobe wrote it, which turns four of them around.
fn jpeg_channels(bytes: &[u8]) -> (u8, bool) {
    let mut at = 2;
    let mut adobe = false;
    while let (Some(0xFF), Some(&kind)) = (bytes.get(at), bytes.get(at + 1)) {
        if kind == 0xFF {
            at += 1;
            continue;
        }
        if matches!(kind, 0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF) {
            return (bytes.get(at + 9).copied().unwrap_or(3), adobe);
        }
        adobe |= kind == 0xEE && bytes.get(at + 4..at + 9) == Some(b"Adobe");
        let length = match (bytes.get(at + 2), bytes.get(at + 3)) {
            (Some(high), Some(low)) => usize::from(u16::from_be_bytes([*high, *low])),
            _ => break,
        };
        at += 2 + length.max(2);
    }
    (3, adobe)
}

/// The packed pixels of a PNG.
fn png_data(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut at = 8;
    while let Some(&[a, b, c, d, ref name @ ..]) = bytes.get(at..at + 8) {
        let length = u32::from_be_bytes([a, b, c, d]) as usize;
        let Some(data) = bytes[at + 8..].get(..length) else {
            break;
        };
        if name == b"IDAT" {
            out.extend_from_slice(data);
        }
        at += length + 12;
    }
    out
}

/// The object of a picture, and the one that says where it is see-through. `None` when it cannot be read.
pub(crate) fn picture_objects(picture: &Picture, mask: usize) -> Option<Vec<Vec<u8>>> {
    let (width, height) = (picture.width, picture.height);
    let entries = |space: &str| {
        format!(
            "/Type/XObject/Subtype/Image/Width {width}/Height {height}/BitsPerComponent 8/ColorSpace/{space}"
        )
    };
    let raw = |entries: String, data: &[u8]| {
        let mut out = format!("<<{entries}/Length {}>>\nstream\n", data.len()).into_bytes();
        out.extend_from_slice(data);
        out.extend_from_slice(b"\nendstream");
        out
    };
    if picture.kind == Kind::Jpeg {
        let (space, turned) = match jpeg_channels(&picture.bytes) {
            (1, _) => ("DeviceGray", ""),
            (4, true) => ("DeviceCMYK", "/Decode[1 0 1 0 1 0 1 0]"),
            (4, false) => ("DeviceCMYK", ""),
            _ => ("DeviceRGB", ""),
        };
        return Some(vec![raw(
            format!("{}{turned}/Filter/DCTDecode", entries(space)),
            &picture.bytes,
        )]);
    }
    // A plain PNG goes in as it is: what follows its header says whether something in it is see-through.
    let has_tint = picture
        .bytes
        .windows(4)
        .take(100_000)
        .any(|name| name == b"tRNS");
    if picture.kind == Kind::Png
        && !has_tint
        && let Some([8, color @ (0 | 2), _, _, 0]) = picture.bytes.get(24..29)
    {
        let (space, channels) = if *color == 2 {
            ("DeviceRGB", 3)
        } else {
            ("DeviceGray", 1)
        };
        let how = format!(
            "/Filter/FlateDecode/DecodeParms<</Predictor 15/Colors {channels}/BitsPerComponent 8/Columns {width}>>"
        );
        return Some(vec![raw(
            format!("{}{how}", entries(space)),
            &png_data(&picture.bytes),
        )]);
    }
    let image = decode(&picture.bytes)?;
    let see_through =
        image.color().has_alpha() && image.pixels().any(|(_, _, pixel)| pixel[3] != 255);
    if !see_through {
        return Some(vec![stream(&entries("DeviceRGB"), &image.to_rgb8())]);
    }
    let pixels = image.to_rgba8();
    let colors: Vec<u8> = pixels
        .pixels()
        .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]])
        .collect();
    let alpha: Vec<u8> = pixels.pixels().map(|pixel| pixel[3]).collect();
    Some(vec![
        stream(
            &format!("{}/SMask {mask} 0 R", entries("DeviceRGB")),
            &colors,
        ),
        stream(&entries("DeviceGray"), &alpha),
    ])
}

/// An address in the letters a PDF can hold.
pub(crate) fn address(link: &str) -> String {
    let mut out = String::with_capacity(link.len());
    for byte in link.trim().bytes() {
        match byte {
            b'(' | b')' | b'\\' => out.extend(['\\', char::from(byte)]),
            0x21..=0x7E => out.push(char::from(byte)),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn assemble(press: &Press, leaves: Vec<Leaf>, areas: &[Area]) -> Result<Vec<u8>, String> {
    const CATALOG: usize = 1;
    const PAGES: usize = 2;
    const RESOURCES: usize = 3;
    const INFO: usize = 4;
    let mut objects: Vec<Vec<u8>> = vec![Vec::new(); INFO];
    let mut resources = "<</Font<<".to_owned();

    let faces: Vec<usize> = (0..press.fonts.faces.len())
        .filter(|at| press.fonts.faces[*at].is_used())
        .collect();
    let first = objects.len() + 1;
    let fonts = on_all(&faces, |at, face| {
        press.fonts.faces[*face].objects(*face, first + at * 5)
    });
    for (face, font) in faces.iter().zip(fonts) {
        resources.push_str(&format!("/F{face} {} 0 R", objects.len() + 1));
        objects.extend(
            font.ok_or_else(|| "The PDF could not be written: a font cannot be read".to_owned())?,
        );
    }

    resources.push_str(">>/XObject<<");
    let first = objects.len() + 1;
    let pictures = on_all(&press.pictures, |at, picture| {
        picture_objects(picture, first + at * 2 + 1).unwrap_or_else(|| {
            // One white dot in its place.
            let dot = "/Type/XObject/Subtype/Image/Width 1/Height 1/BitsPerComponent 8/ColorSpace/DeviceGray";
            vec![stream(dot, &[255])]
        })
    });
    for (at, mut picture) in pictures.into_iter().enumerate() {
        resources.push_str(&format!("/P{at} {} 0 R", objects.len() + 1));
        // Every picture has two numbers, whether it needs the second or not.
        picture.resize(2, b"null".to_vec());
        objects.append(&mut picture);
    }
    resources.push_str(">>>>");

    let drawings = on_all(&leaves, |_, leaf| stream("", &leaf.drawing.out));
    let mut kids = String::new();
    for (leaf, drawing) in leaves.iter().zip(drawings) {
        let area = &areas[leaf.section];
        let content = objects.len() + 1;
        objects.push(drawing);
        let mut page = format!(
            "<</Type/Page/Parent {PAGES} 0 R/MediaBox[0 0 {} {}]/Resources {RESOURCES} 0 R/Contents {content} 0 R",
            round(area.width),
            round(area.height)
        );
        if !leaf.drawing.links.is_empty() {
            page.push_str("/Annots[");
            for ([left, bottom, right, top], link) in &leaf.drawing.links {
                page.push_str(&format!(
                    "<</Type/Annot/Subtype/Link/Border[0 0 0]/Rect[{} {} {} {}]/A<</S/URI/URI({})>>>>",
                    round(*left),
                    round(*bottom),
                    round(*right),
                    round(*top),
                    address(&press.links[*link])
                ));
            }
            page.push(']');
        }
        page.push_str(">>");
        kids.push_str(&format!("{} 0 R ", objects.len() + 1));
        objects.push(page.into_bytes());
    }
    objects[CATALOG - 1] = format!("<</Type/Catalog/Pages {PAGES} 0 R>>").into_bytes();
    objects[PAGES - 1] = format!(
        "<</Type/Pages/Count {}/Kids[{}]>>",
        leaves.len(),
        kids.trim_end()
    )
    .into_bytes();
    objects[RESOURCES - 1] = resources.into_bytes();
    objects[INFO - 1] = b"<</Producer(CommaHash)>>".to_vec();

    let mut out = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut places = Vec::with_capacity(objects.len());
    for (at, object) in objects.iter().enumerate() {
        places.push(out.len());
        push(&mut out, format_args!("{} 0 obj\n", at + 1));
        out.extend_from_slice(object);
        out.extend_from_slice(b"\nendobj\n");
    }
    let table = out.len();
    push(
        &mut out,
        format_args!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1),
    );
    for place in &places {
        push(&mut out, format_args!("{place:010} 00000 n \n"));
    }
    push(
        &mut out,
        format_args!(
            "trailer\n<</Size {}/Root {CATALOG} 0 R/Info {INFO} 0 R>>\nstartxref\n{table}\n%%EOF\n",
            objects.len() + 1
        ),
    );
    Ok(out)
}
