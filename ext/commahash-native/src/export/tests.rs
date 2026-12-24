use std::io::{Cursor, Read as _};

use super::*;
use crate::csv::CsvSheet;

const PAPER: Paper<'_> = Paper {
    title: "Metrics",
    margin_mm: 25.0,
    header: true,
    footer: true,
};

fn options(note: Option<&Path>) -> NativeExportOptions {
    NativeExportOptions {
        title: "Metrics".to_owned(),
        margin_mm: 25.0,
        show_header: true,
        show_footer: true,
        include_frontmatter: true,
        doc_path: note.map(|path| path.to_string_lossy().into_owned()),
        vault_root: None,
        vault_assets: Vec::new(),
    }
}

fn print_beside(md: &str, note: Option<&Path>) -> Printed {
    let options = options(note);
    let note = read_note(md, true);
    let images = Images::of(&note, &options);
    pdf::print_note(&note, options.paper(), images).unwrap()
}

fn print(md: &str) -> Printed {
    print_beside(md, None)
}

/// What is drawn on each page.
fn pages(pdf: &Printed) -> Vec<String> {
    let start = b"<< /Filter /FlateDecode /Length ";
    let found = pdf.bytes.windows(start.len()).enumerate();
    let starts = found.filter(|(_, bytes)| bytes == start).map(|(at, _)| at);
    let pages = starts.map(|at| {
        let stream = pdf.bytes[at..]
            .windows(7)
            .position(|bytes| bytes == b"stream\n");
        let mut out = String::new();
        flate2::read::ZlibDecoder::new(&pdf.bytes[at + stream.unwrap() + 7..])
            .read_to_string(&mut out)
            .unwrap();
        out
    });
    pages.collect()
}

/// The text on a page that is in the usual fonts, a piece after the other.
fn text(page: &str) -> String {
    let pieces = page.lines().filter_map(|line| line.strip_suffix(") Tj"));
    let pieces = pieces.filter_map(|line| line.strip_prefix('('));
    pieces.collect::<Vec<_>>().join(" ")
}

fn docx(md: &str, note: Option<&Path>) -> Vec<u8> {
    let options = options(note);
    let note = read_note(md, true);
    let images = Images::of(&note, &options);
    docx::write_note(&note, options.paper(), &images).unwrap()
}

/// A part of a document. Fails if it is no XML.
fn part(docx: &[u8], name: &str) -> String {
    let mut zip = zip::ZipArchive::new(Cursor::new(docx)).unwrap();
    let mut out = String::new();
    zip.by_name(name).unwrap().read_to_string(&mut out).unwrap();
    let mut xml = quick_xml::Reader::from_str(&out);
    while xml.read_event().unwrap() != quick_xml::events::Event::Eof {}
    out
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(width, height)
        .write_to(&mut out, image::ImageFormat::Png)
        .unwrap();
    out.into_inner()
}

/// A folder for the images of a test.
fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("commahash-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_table_becomes_a_document_and_a_pdf() {
    let source = "Name,Amount\n\"A & B\",1200\n\"C < D\u{1}\",-45.5\n";
    let sheet = CsvSheet::new(source.to_owned(), None);
    let docx = docx::write_csv(sheet.data_ref(), PAPER).unwrap();
    let xml = part(&docx, "word/document.xml");
    assert!(xml.contains("<w:tbl>"));
    assert!(xml.contains("A &amp; B"));
    assert!(xml.contains("C &lt; D<"));

    let pdf = pdf::print_csv(sheet.data_ref(), PAPER).unwrap();
    assert!(pdf.bytes.starts_with(b"%PDF-1.4"));
    assert!(pdf.bytes.ends_with(b"%%EOF\n"));
    let pages = pages(&pdf);
    assert_eq!(pages.len(), 1);
    assert!(pages[0].contains("(Metrics) Tj"));
    assert!(pages[0].contains("(Page 1 of 1) Tj"));
}

#[test]
fn columns_are_as_wide_as_their_text_needs() {
    let sheet = |source: String| CsvSheet::new(source, None);
    let one = sheet("Region,NPS,A,B,C,D,E,F\nNorth America,62,1,2,3,4,5,6\n".to_owned());
    let pdf = pdf::print_csv(one.data_ref(), PAPER).unwrap();
    assert!(pages(&pdf)[0].contains("(North America) Tj"));

    let room = 595.0 - 2.0 * PAPER.margin();
    let long = "word ".repeat(100);
    for table in [one, sheet(format!("Id,Text,Other\n1,{long},{long}\n"))] {
        let widths = table.print_layout(PAPER.margin_mm).columns;
        assert!(
            (widths.iter().sum::<f64>() - room).abs() < 1.0,
            "{widths:?}"
        );
    }
    let widths = sheet(format!("Id,Text,Other\n1,{long},{long}\n"));
    let widths = widths.print_layout(PAPER.margin_mm).columns;
    assert!(
        widths[0] < 30.0 && (widths[1] - widths[2]).abs() < 0.01,
        "{widths:?}"
    );
}

#[test]
fn a_long_table_has_all_rows_on_as_many_pages_as_the_preview_shows() {
    let rows = (0..2_500).map(|i| format!("{i},Europe,${}.00\n", i * 10 + 100));
    let source: String = std::iter::once("ID,Region,ARR\n".to_owned())
        .chain(rows)
        .collect();
    let sheet = CsvSheet::new(source, None);
    let pdf = pdf::print_csv(sheet.data_ref(), PAPER).unwrap();
    let pages = pages(&pdf);
    let rows = ExportNative::csv_page_rows(25.0, true, true);
    let count = 1 + (2_500 - rows.first as usize).div_ceil(rows.others as usize);
    assert_eq!(pages.len(), count);
    let on = |page: &str| page.matches("(Europe) Tj").count();
    assert_eq!(on(&pages[0]), rows.first as usize);
    assert_eq!(on(&pages[1]), rows.others as usize);
    assert_eq!(pages.iter().map(|page| on(page)).sum::<usize>(), 2_500);

    let docx = docx::write_csv(sheet.data_ref(), PAPER).unwrap();
    assert_eq!(
        part(&docx, "word/document.xml").matches("<w:tr>").count(),
        2_501
    );
}

#[test]
fn letters_of_every_script_are_in_the_pdf() {
    let shown = |pdf: &Printed| pages(pdf).concat();
    let western = print("Educação – 5 € (já) “ok”…");
    assert!(shown(&western).contains(r"(Educa\347\343o \226 5 \200 \(j\341\) \223ok\224\205) Tj"));
    assert_eq!(western.missing, 0);

    let sheet = CsvSheet::new("Имя\nПривет\n".to_owned(), None);
    for pdf in [
        print("Привет **мир** a"),
        pdf::print_csv(sheet.data_ref(), PAPER).unwrap(),
    ] {
        let shown = shown(&pdf);
        assert!(shown.contains("/E0 ") && !shown.contains('?'), "{shown}");
        assert!(
            pdf.bytes
                .windows(12)
                .any(|bytes| bytes == b"/ToUnicode 1" || bytes == b"/ToUnicode 2")
        );
        assert_eq!(pdf.missing, 0);
    }
    // No font has a sign for a number that stands for nothing.
    let unknown = print("a \u{378}\u{378} b");
    assert!(text(&shown(&unknown)).contains("a ?? b"));
    assert_eq!(unknown.missing, 1);
}

#[test]
fn nothing_that_is_longer_than_a_page_or_a_line_is_lost() {
    let words = |from: &str| -> String {
        let words: Vec<String> = (0..1_500).map(|i| format!("{from}{i}")).collect();
        words.join(" ")
    };
    let lines: String = (0..150).map(|i| format!("> line{i}\n")).collect();
    let code: String = (0..150).map(|i| format!("code{i}\n")).collect();
    let md = format!(
        "> {}\n\n> [!note] Title\n{lines}\n```\n{code}```\n\n| a | b |\n|---|---|\n| {} | {} |\n\n{}\n",
        words("quote"),
        words("cell"),
        "x".repeat(100),
        "y".repeat(500)
    );
    let pdf = print(&md);
    let pages = pages(&pdf);
    let all = pages
        .iter()
        .map(|page| text(page))
        .collect::<Vec<_>>()
        .join(" ");
    let shown: std::collections::HashSet<&str> = all.split_whitespace().collect();
    for i in 0..1_500 {
        assert!(shown.contains(format!("quote{i}").as_str()), "quote{i}");
        assert!(shown.contains(format!("cell{i}").as_str()), "cell{i}");
    }
    for i in 0..150 {
        assert!(shown.contains(format!("line{i}").as_str()), "line{i}");
        assert!(shown.contains(format!("code{i}").as_str()), "code{i}");
    }
    assert_eq!(all.matches('x').count(), 100);
    assert_eq!(all.matches('y').count(), 500);

    // Everything stays above the line over the page number, and what is in a frame has it on every page.
    let numbers = |line: &str| -> Vec<f64> {
        line.split(' ')
            .filter_map(|part| part.parse().ok())
            .collect()
    };
    for page in &pages {
        let places = page.lines().filter(|line| line.ends_with(" Tm"));
        let feet = places.map(|line| numbers(line)[5]);
        // The page number and the name next to it are the only text below.
        assert_eq!(feet.filter(|y| *y < 87.0).count(), 2);
        let boxes = page
            .lines()
            .filter(|line| line.ends_with(" re f") || line.ends_with(" re S"));
        for area in boxes.map(numbers) {
            assert!(
                area[1] > 87.0 && area[0] + area[2] < 595.28 - 70.0,
                "{area:?}"
            );
        }
    }
}

#[test]
fn text_keeps_its_looks_and_links_in_the_pdf() {
    let pdf = print("A **bold *both*** `code` [link](https://a.org/x_(y)) [[Note]]\n");
    let page = &pages(&pdf)[0];
    for shown in [
        "/F2 10.50 Tf\n0.09 0.1 0.12 rg",
        "/F6 10.50 Tf",
        "(code) Tj",
        "(link) Tj",
        "(Note) Tj",
    ] {
        assert!(page.contains(shown), "{shown}: {page}");
    }
    let file = String::from_utf8_lossy(&pdf.bytes);
    assert!(file.contains(r"/URI (https://a.org/x_\(y\))"));
    assert_eq!(file.matches("/Subtype /Link").count(), 1);
}

#[test]
fn footnotes_have_raised_numbers() {
    let md = "One[^b], [two][^1] and [^none].\n\n[^1]: Second\n[^b]: First *note*.\n[^14]: Third\n";
    let xml = part(&docx(md, None), "word/document.xml");
    let paragraphs = xml.split("</w:p>").map(|paragraph| {
        let texts = paragraph.split("<w:t").skip(1);
        texts
            .filter_map(|text| text.split_once('>')?.1.split_once('<'))
            .map(|(text, _)| text)
            .collect::<String>()
    });
    let shown: Vec<String> = paragraphs.filter(|text| !text.is_empty()).collect();
    assert_eq!(
        shown,
        [
            "One¹, [two]² and [^none].",
            "² Second",
            "¹ First note.",
            "³ Third"
        ]
    );
}

#[test]
fn notes_that_show_nothing_or_little_are_exported() {
    for md in [
        "",
        ">",
        "> ---",
        "> %%x%%",
        "> [a]: b",
        "> [!note]",
        "```\n```",
        "- ",
        "---",
    ] {
        assert_eq!(pages(&print(md)).len(), 1, "{md}");
        part(&docx(md, None), "word/document.xml");
    }
    let xml = part(
        &docx("---\ntext: |\n  one\n  two\n---\n", None),
        "word/document.xml",
    );
    assert!(xml.contains("one") && xml.contains("two"));
    let xml = part(&docx("---\nOne\n---\nTwo", None), "word/document.xml");
    assert!(xml.contains("One") && xml.contains("Two"));
}

#[test]
fn word_documents_have_no_table_that_word_cannot_open() {
    let row = |count: usize| vec!["a"; count].join("|") + "\n";
    let marks = |count: usize| vec!["-"; count].join("|") + "\n";
    let columns = |count: usize| {
        let md = row(count) + &marks(count) + &row(count);
        let xml = part(&docx(&md, None), "word/document.xml");
        xml.matches("<w:gridCol ").count()
    };
    assert_eq!((columns(63), columns(64)), (63, 0));

    let sheet = CsvSheet::new(vec!["a"; 64].join(","), None);
    let error = export_csv_docx(sheet.data_ref(), PAPER, "never written.docx").unwrap_err();
    assert!(error.contains("63 columns"), "{error}");
}

#[test]
fn page_breaks_make_no_empty_pages() {
    let md = "\\pagebreak\n\nOne\n\n\\pagebreak\n\n\\pagebreak\n\nTwo\n\n\\pagebreak\n";
    assert_eq!(pages(&print(md)).len(), 2);
    let xml = part(&docx(md, None), "word/document.xml");
    assert_eq!(xml.matches(r#"w:type="page""#).count(), 1);
}

#[test]
fn the_preview_has_the_pages_of_the_pdf() {
    let section = |i: usize| {
        format!(
            "## Part {i}\n\n{}\n\n1. one\n1. two **words**\n   - [ ] three\n\n> [!tip] Tip\n> {}\n\n```\nlet x = {i};\nlet y = 2;\n```\n\n| a | b |\n|---|---|\n| {i} | *two* |\n\n",
            "Some words, a [link][home] and **more bold** text. ".repeat(i % 9 + 1),
            "advice ".repeat(i * 3)
        )
    };
    let body: String = (0..40).map(section).collect();
    let md = format!("---\ntitle: Long\n---\n{body}\n[home]: https://a.org\n");
    let pdf = print(&md);
    let sheets = sheets_of_note(&md, &options(None));
    assert!(sheets.len() > 10);
    assert_eq!(sheets.len(), pages(&pdf).len());

    let signs = |text: &str| -> String { text.chars().filter(|c| c.is_alphanumeric()).collect() };
    for (sheet, page) in sheets.iter().zip(pages(&pdf)) {
        // Read again, a sheet has the words of its page, but for the heads that are shown again.
        let alone = print(sheet);
        let (own, again) = (text(&page), text(&pages(&alone)[0]));
        let last = |text: &str| -> String {
            let words = text.split_once("Page ").unwrap().0;
            let words = signs(words);
            words[words.len().saturating_sub(30)..].to_owned()
        };
        assert_eq!(last(&own), last(&again), "{sheet}");
    }
}

#[test]
fn pictures_keep_their_shape_and_a_broken_one_is_named() {
    let dir = folder("shapes");
    let note = dir.join("Note.md");
    std::fs::write(dir.join("tall.png"), png(300, 1_500)).unwrap();
    std::fs::write(dir.join("broken.png"), &png(8, 8)[..40]).unwrap();
    // The start of a JPEG with one color, 40 wide and 20 high.
    let gray = b"\xFF\xD8\xFF\xC0\x00\x0B\x08\x00\x14\x00\x28\x01\x01\x11\x00\xFF\xD9";
    std::fs::write(dir.join("gray.jpg"), gray).unwrap();
    let mut clear = Cursor::new(Vec::new());
    image::DynamicImage::new_rgba8(4, 4)
        .write_to(&mut clear, image::ImageFormat::Gif)
        .unwrap();
    std::fs::write(dir.join("clear.gif"), clear.into_inner()).unwrap();

    let md = "![](tall.png)\n\n![|400](tall.png)\n\n![](gray.jpg)\n\n![](clear.gif)\n\n![Lost](broken.png)\n";
    let pdf = print_beside(md, Some(&note));
    let all = pages(&pdf).concat();
    let places: Vec<Vec<f64>> = all
        .lines()
        .filter_map(|line| line.strip_suffix(" cm"))
        .map(|line| line.split(' ').map(|part| part.parse().unwrap()).collect())
        .collect();
    assert_eq!(places.len(), 4);
    for place in &places[..2] {
        assert!((place[3] / place[0] - 5.0).abs() < 0.01, "{place:?}");
    }
    assert!(all.contains("([Image: Lost]) Tj"));
    let file = String::from_utf8_lossy(&pdf.bytes);
    assert!(
        file.contains(
            "/Width 40/Height 20/BitsPerComponent 8/ColorSpace/DeviceGray/Filter/DCTDecode"
        )
    );
    assert!(file.contains("/SMask"));

    let docx = docx(md, Some(&note));
    let xml = part(&docx, "word/document.xml");
    let high: Vec<u32> = xml
        .split(r#"<wp:extent cx=""#)
        .skip(1)
        .map(|rest| rest.split('"').nth(2).unwrap().parse().unwrap())
        .collect();
    // No picture is higher than the text of a page.
    assert!(high.iter().all(|cy| *cy < (842 - 141) * 12_700), "{high:?}");
    assert!(part(&docx, "[Content_Types].xml").contains("image/gif"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_note_becomes_a_document_that_word_can_open() {
    let md = "---\ntitle: Wel\u{B}come\n---\n# Hello **World**\nVisit [Docs](https://example.com?a=1&b) now.\n\n> [!note] A *title*\n> one\n> **two**\n\n3. three\n4. four\n\n| A | B |\n|---|--:|\n| `1` | \u{C}2 |\n";
    let docx = docx(md, None);
    let xml = part(&docx, "word/document.xml");
    for shown in [
        "Welcome",
        r#"<w:pStyle w:val="Heading1"/>"#,
        r#"<w:rPr><w:b/></w:rPr><w:t xml:space="preserve">World</w:t>"#,
        r#"<w:hyperlink r:id="rId4">"#,
        r#"<w:t xml:space="preserve">one</w:t><w:br/><w:t xml:space="preserve">"#,
        r#"<w:b/></w:rPr><w:t xml:space="preserve">two</w:t>"#,
        "4. ",
        r#"<w:gridCol w:w="4536"/><w:gridCol w:w="4536"/></w:tblGrid><w:tr>"#,
        r#"<w:spacing w:before="0" w:after="0"/><w:jc w:val="right"/></w:pPr>"#,
    ] {
        assert!(xml.contains(shown), "{shown}: {xml}");
    }
    let relations = part(&docx, "word/_rels/document.xml.rels");
    assert!(relations.contains(r#"Id="rId4""#));
    assert!(relations.contains("https://example.com?a=1&amp;b"));
    for name in [
        "[Content_Types].xml",
        "word/styles.xml",
        "word/header1.xml",
        "word/footer1.xml",
    ] {
        part(&docx, name);
    }
}

#[test]
fn image_and_link_targets_in_any_script() {
    assert!(is_external_link("HTTPS://example.com"));
    assert!(!is_external_link("日本語.md"));

    let dir = folder("images");
    let notes = dir.join("notes");
    std::fs::create_dir_all(&notes).unwrap();
    for name in ["日本.png", "my pic (1).png"] {
        std::fs::write(notes.join(name), png(7, 5)).unwrap();
    }
    // The same name elsewhere in the vault: the one beside the note wins.
    let other = dir.join("日本.png");
    std::fs::write(&other, png(9, 5)).unwrap();

    let options = options(Some(&notes.join("Note.md")));
    let assets = HashMap::from([
        ("日本.png".to_owned(), other.to_string_lossy().into_owned()),
        ("élan.png".to_owned(), other.to_string_lossy().into_owned()),
    ]);
    let width = |src: &str| load_image(src, &options, &assets).map(|picture| picture.width);
    assert_eq!(width("日本.png"), Some(7));
    assert_eq!(width("my%20pic%20%281%29.png"), Some(7));
    assert_eq!(width("Élan.png"), Some(9));
    assert_eq!(width("missing.png"), None);
    std::fs::remove_dir_all(&dir).unwrap();
}
