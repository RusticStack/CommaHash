//! Tests of whole workbooks, through the methods the interface calls.

use std::collections::BTreeSet;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use super::package::{Package, Rels};
use super::*;

const NS: &str = "xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" \
     xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"";

/// So that the tests do the same on every system.
const DAY_FIRST: Conventions = Conventions {
    day_first: true,
    decimal_comma: false,
};

fn blank() -> Workbook {
    let mut book = Workbook::started(Engine::blank().unwrap(), Original::blank().unwrap(), None);
    book.engine.conventions = DAY_FIRST;
    book
}

fn first(book: &Workbook) -> u32 {
    book.sheets()[0].id
}

fn cells(a1: &str) -> NativeCellRange {
    NativeCellRange::from_rect(refs::parse_range(a1).unwrap_or_else(|| panic!("{a1}")))
}

fn put(book: &mut Workbook, sheet: u32, a1: &str, input: &str) {
    let at = cells(a1);
    let done = book.set_cell(sheet, at.row_start, at.col_start, input.to_owned());
    done.unwrap_or_else(|e| panic!("{a1} {input}: {e}"));
}

fn cell(book: &Workbook, sheet: u32, a1: &str) -> NativeCell {
    let at = cells(a1);
    book.cell(sheet, at.row_start, at.col_start).unwrap()
}

fn text(book: &Workbook, a1: &str) -> String {
    cell(book, first(book), a1).text
}

fn input(book: &Workbook, a1: &str) -> String {
    cell(book, first(book), a1).input
}

fn fill(book: &mut Workbook, sheet: u32, from: &str, rows: &[&[&str]]) {
    let at = cells(from);
    let mut list = Vec::new();
    for (row, line) in (0..).zip(rows) {
        for (col, input) in (0..).zip(*line) {
            list.push(NativeCellInput {
                row: at.row_start + row,
                col: at.col_start + col,
                input: (*input).to_owned(),
            });
        }
    }
    book.set_cells(sheet, list).unwrap();
}

/// All workbooks share what was copied last, so only one test at a time copies and pastes.
fn clipboard() -> MutexGuard<'static, ()> {
    static CLIPBOARD: Mutex<()> = Mutex::new(());
    CLIPBOARD.lock().unwrap_or_else(PoisonError::into_inner)
}

#[test]
fn search_reads_rows_and_leads_back_to_their_cells() {
    let mut book = blank();
    let one = first(&book);
    fill(
        &mut book,
        one,
        "B2",
        &[&["Rent", "1200"], &["", ""], &["Food", "=C2/4"]],
    );
    let two = book.add_sheet(None, None).unwrap();
    put(&mut book, two, "D5", "Rent paid");

    assert_eq!(
        rows::to_text(&book.engine),
        "Rent\t1200\nFood\t300\nRent paid\n"
    );
    let place = |line, text: &str| {
        let found = book.place_of_line(line, text.to_owned())?;
        Some((found.sheet, found.range.row_start, found.range.col_start))
    };
    assert_eq!(place(2, "300"), Some((one, 3, 2)));
    assert_eq!(place(3, "rent"), Some((two, 4, 3)));
    assert_eq!(place(1, "gone"), Some((one, 1, 1)));
    assert_eq!(place(4, "rent"), None);
    assert_eq!(place(0, "rent"), None);
}

/// Everything the interface can see of a workbook.
fn state(book: &Workbook) -> String {
    let mut out = String::new();
    for sheet in book.sheets() {
        out.push_str(&format!("{sheet:?}\n"));
        let window = book.window(sheet.id, 0, 40, 0, 14).unwrap();
        for (row, line) in window.texts.iter().enumerate() {
            for (col, text) in line.iter().enumerate() {
                let at = Rect::cell(to_i32(row) + 1, to_i32(col) + 1);
                let index = book.engine.index_of(sheet.id).unwrap();
                let input = book.engine.input_of(index, at.r1, at.c1);
                if !text.is_empty() || !input.is_empty() {
                    out.push_str(&format!("{} {input} -> {text}\n", at.to_a1()));
                }
            }
        }
        for look in window.looks {
            let look = format!("{look:?}\n");
            out.push_str(&look.replace(": None", ":-"));
        }
        let merged: BTreeSet<_> = book
            .merged(sheet.id)
            .unwrap()
            .into_iter()
            .map(|m| m.rect().unwrap().to_a1())
            .collect();
        out.push_str(&format!("{merged:?}\n"));
        out.push_str(&format!("{:?}\n", book.column_widths(sheet.id)));
        out.push_str(&format!("{:?}\n", book.row_heights(sheet.id)));
        for chart in book.charts(sheet.id).unwrap() {
            out.push_str(&format!("{chart:?} {:?}\n", book.chart_data(chart.id)));
        }
    }
    out.push_str(&format!("{:?}\n{:?}", book.names(), book.losses(None)));
    out
}

/// Compares two states and shows only the first lines that differ.
#[track_caller]
fn same(left: &str, right: &str, what: &str) {
    if left != right {
        let lines: Vec<_> = left
            .lines()
            .zip(right.lines())
            .filter(|(a, b)| a != b)
            .take(4)
            .collect();
        let counts = (left.lines().count(), right.lines().count());
        panic!("{what}: {counts:?} lines, {lines:#?}");
    }
}

fn bytes_of(book: &Workbook, macros: bool) -> Vec<u8> {
    let engine = book.engine.snapshot().into_engine(false).unwrap();
    save::write(&engine, &book.original, macros, None).unwrap()
}

fn opened(bytes: &[u8]) -> Result<Workbook, String> {
    let (engine, original) = with_room(|| open::open(bytes))?;
    let mut book = Workbook::started(engine, original, Some("test.xlsx".to_owned()));
    book.engine.conventions = DAY_FIRST;
    Ok(book)
}

/// Saves and opens again.
fn again(book: &Workbook) -> Workbook {
    opened(&bytes_of(book, false)).unwrap()
}

// --- Formulas -------------------------------------------------------------------------------

#[test]
fn the_first_days_of_1900_are_counted_as_excel_counts_them() {
    let mut book = blank();
    let sheet = first(&book);
    for (typed, serial) in [
        ("1/1/1900", "1"),
        ("28/2/1900", "59"),
        ("29/2/1900", "60"),
        ("1/3/1900", "61"),
        ("1/1/2026", "46023"),
    ] {
        put(&mut book, sheet, "A1", typed);
        put(&mut book, sheet, "B1", "=A1*1&\"\"");
        assert_eq!(text(&book, "B1"), serial, "{typed}");
    }
    put(&mut book, sheet, "A1", "15/1/1900");
    for (formula, expected) in [
        ("=DATE(1900,1,1)*1&\"\"", "1"),
        ("=DATE(1900,3,1)-DATE(1900,2,28)&\"\"", "2"),
        ("=DATE(2026,1,1)*1&\"\"", "46023"),
        ("=YEAR(A1)&\"-\"&MONTH(A1)&\"-\"&DAY(A1)", "1900-1-15"),
        ("=DAY(1)", "1"),
        ("=YEAR(DATE(1900,1,1))", "1900"),
        ("=MONTH(EDATE(A1,1))", "2"),
        ("=DAY(EOMONTH(A1,0))", "31"),
        ("=EOMONTH(A1,1)*1&\"\"", "59"),
        ("=TEXT(A1,\"dd/mm/yyyy\")", "15/01/1900"),
        ("=TEXT(1.5,\"[h]:mm\")", "36:00"),
        (
            "=TEXT(DATE(1900,1,EDATE(DATE(1900,1,2),0)),\"d mmm\")",
            "2 Jan",
        ),
        ("=DATEDIF(A1,DATE(1900,2,15),\"d\")", "31"),
        ("=SUM(1,DAY(\"x\"))", "#VALUE!"),
    ] {
        put(&mut book, sheet, "C1", formula);
        assert_eq!(text(&book, "C1"), expected, "{formula}");
        assert_eq!(input(&book, "C1"), formula);
    }
    // Filled on, days and months go over the end of February.
    fill(&mut book, sheet, "E1", &[&["28/2/1900"]]);
    assert_eq!(text(&book, "E1"), "28/02/1900");
}

#[test]
fn formulas_calculate() {
    let mut book = blank();
    let sheet = first(&book);
    fill(
        &mut book,
        sheet,
        "A1",
        &[
            &["Fruit", "Sold", "Price"],
            &["Apple", "10", "1.5"],
            &["Pear", "4", "2"],
            &["Apple", "6", "1.25"],
            &["Fig", "", "9"],
        ],
    );
    for (formula, expected) in [
        ("=SUM(B2:B5)", "20"),
        ("=AVERAGE(B2:B5)", "6.666666667"),
        ("=IF(B2>5,\"many\",\"few\")", "many"),
        ("=XLOOKUP(\"Pear\",A2:A5,C2:C5)", "2"),
        ("=XLOOKUP(\"Kiwi\",A2:A5,C2:C5,\"none\")", "none"),
        ("=VLOOKUP(\"Fig\",A2:C5,3,FALSE)", "9"),
        ("=INDEX(C2:C5,MATCH(\"Pear\",A2:A5,0))", "2"),
        ("=SUMIF(A2:A5,\"Apple\",B2:B5)", "16"),
        ("=SUMIFS(B2:B5,A2:A5,\"Apple\",C2:C5,\">1.3\")", "10"),
        ("=COUNTIF(A2:A5,\"A*\")", "2"),
        ("=SUMPRODUCT(B2:B5,C2:C5)", "30.5"),
        ("=ROUND(10/3,2)", "3.33"),
        ("=UPPER(LEFT(A2,3))&\"-\"&LEN(A3)", "APP-4"),
        ("=TEXT(0.256,\"0.0%\")", "25.6%"),
        ("=TEXTJOIN(\", \",TRUE,A2:A4)", "Apple, Pear, Apple"),
        ("=YEAR(DATE(2026,2,28)+1)", "2026"),
        (
            "=TEXT(EOMONTH(DATE(2024,2,3),0),\"yyyy-mm-dd\")",
            "2024-02-29",
        ),
        ("=DAYS(DATE(2026,3,1),DATE(2026,2,1))", "28"),
        ("=1/0", "#DIV/0!"),
        ("=IFERROR(1/0,\"oops\")", "oops"),
        ("=NOSUCH(1)", "#NAME?"),
        ("=\"a\"*2", "#VALUE!"),
        ("=VLOOKUP(\"Kiwi\",A2:C5,3,FALSE)", "#N/A"),
        ("=LET(x,B2,x*2)", "20"),
        ("=2^3^2", "64"),
        ("=-2^2", "4"),
        ("=50%*8", "4"),
    ] {
        put(&mut book, sheet, "F9", formula);
        assert_eq!(text(&book, "F9"), expected, "{formula}");
        // Names that are not functions come back in small letters, and powers with brackets.
        let input = input(&book, "F9").replace("(2^3)", "2^3");
        assert!(
            input.eq_ignore_ascii_case(formula),
            "{formula} came back as {input}"
        );
    }
    let divided = {
        put(&mut book, sheet, "F9", "=B2/B5");
        cell(&book, sheet, "F9")
    };
    assert_eq!(divided.kind, NativeCellKind::Error);
    assert_eq!(
        divided.error.as_deref(),
        Some("The formula divides by zero or by an empty cell.")
    );
}

#[test]
fn formulas_that_depend_on_themselves_say_so() {
    let mut book = blank();
    let sheet = first(&book);
    put(&mut book, sheet, "A1", "=B1+1");
    put(&mut book, sheet, "B1", "=A1+1");
    assert_eq!(cell(&book, sheet, "A1").kind, NativeCellKind::Error);
    assert_eq!(
        cell(&book, sheet, "B1").error.as_deref(),
        Some("The formula depends on its own result.")
    );
    put(&mut book, sheet, "B1", "4");
    assert_eq!(text(&book, "A1"), "5");
}

#[test]
fn mistakes_in_formulas_change_nothing() {
    let mut book = blank();
    let sheet = first(&book);
    put(&mut book, sheet, "A1", "7");
    let before = state(&book);
    let revision = book.revision();
    for formula in ["=1+", "=SUM(A1:", "=Nowhere!A1", "=(1", "=A1:B2:"] {
        let result = book.set_cell(sheet, 0, 0, formula.to_owned());
        if formula == "=(1" {
            // A bracket forgotten at the end is added.
            result.unwrap();
            book.undo().unwrap();
            continue;
        }
        let problem = result.expect_err(formula);
        assert!(problem.ends_with('.') && problem.len() < 80, "{problem}");
        assert_eq!(state(&book), before, "{formula}");
    }
    assert!(book.revision() <= revision + 2);
    let deep = format!("={}1{}", "(".repeat(5000), ")".repeat(5000));
    assert!(book.set_cell(sheet, 0, 0, deep).is_err());
    assert_eq!(state(&book), before);
}

#[test]
fn typed_text_becomes_what_it_means() {
    let mut book = blank();
    let sheet = first(&book);
    for (typed, shown, kind, format) in [
        ("12.5", "12.5", NativeCellKind::Number, "general"),
        ("12%", "12%", NativeCellKind::Number, "0%"),
        ("€1,234.50", "€1,234.50", NativeCellKind::Number, ""),
        ("1234.5 €", "1,234.50 €", NativeCellKind::Number, ""),
        ("$5", "$5", NativeCellKind::Number, ""),
        ("31/01/2026", "31/01/2026", NativeCellKind::Number, ""),
        ("2026-01-31", "2026-01-31", NativeCellKind::Number, ""),
        ("14:30", "14:30", NativeCellKind::Number, ""),
        ("'007", "007", NativeCellKind::Text, ""),
        ("true", "TRUE", NativeCellKind::Boolean, ""),
        ("Olá, 世界", "Olá, 世界", NativeCellKind::Text, ""),
        (
            "https://example.com",
            "https://example.com",
            NativeCellKind::Text,
            "",
        ),
    ] {
        put(&mut book, sheet, "B2", "");
        book.clear_formats(sheet, cells("B2")).unwrap();
        put(&mut book, sheet, "B2", typed);
        let cell = cell(&book, sheet, "B2");
        assert_eq!(
            (cell.text.as_str(), cell.kind),
            (shown, kind),
            "{typed}: {}",
            cell.number_format
        );
        if !format.is_empty() {
            assert_eq!(cell.number_format, format, "{typed}");
        }
        // What the formula bar shows can be entered again and gives the same.
        let input = cell.input.clone();
        put(&mut book, sheet, "B2", &input);
        assert_eq!(
            super::tests::cell(&book, sheet, "B2").text,
            shown,
            "{typed} as {input}"
        );
    }
    assert_eq!(
        cell(&book, sheet, "B2").link.as_deref(),
        Some("https://example.com")
    );
}

#[test]
fn numbers_and_dates_are_typed_as_the_system_writes_them() {
    let mut book = blank();
    let sheet = first(&book);
    book.engine.conventions.decimal_comma = true;
    fill(
        &mut book,
        sheet,
        "A1",
        &[&[
            "0,125",
            "1,234",
            "31/12/2026",
            "05/03/2026",
            "=A1*2",
            "=MONTH(D1)",
        ]],
    );
    let inputs = ["A1", "B1", "C1", "D1"].map(|c| input(&book, c));
    assert_eq!(inputs, ["0.125", "1.234", "31/12/2026", "05/03/2026"]);
    assert_eq!(["E1", "F1"].map(|c| text(&book, c)), ["0.25", "3"]);
    // What the formula bar shows can be entered again and gives the same.
    let before = state(&book);
    for (a1, input) in ["A1", "B1", "C1", "D1"].iter().zip(&inputs) {
        put(&mut book, sheet, a1, input);
    }
    assert_eq!(state(&book), before);

    book.engine.conventions = Conventions::default();
    fill(
        &mut book,
        sheet,
        "A2",
        &[&["0,125", "1,234", "05/03/2026", "=MONTH(C2)"]],
    );
    assert_eq!(["A2", "B2"].map(|c| input(&book, c)), ["0.125", "1234"]);
    assert_eq!(text(&book, "D2"), "5");
}

#[test]
fn sheets_calculate_with_each_other() {
    let mut book = blank();
    let one = first(&book);
    let two = book
        .add_sheet(Some("Dados de Março".to_owned()), None)
        .unwrap();
    put(&mut book, two, "A1", "20");
    put(&mut book, one, "A1", "='Dados de Março'!A1*2");
    assert_eq!(text(&book, "A1"), "40");
    put(&mut book, two, "A1", "21");
    assert_eq!(text(&book, "A1"), "42");
    book.rename_sheet(two, "Data".to_owned()).unwrap();
    assert_eq!(input(&book, "A1"), "=Data!A1*2");
    book.insert_rows(two, 0, 2).unwrap();
    assert_eq!(input(&book, "A1"), "=Data!A3*2");
    book.move_sheet(two, 0).unwrap();
    assert_eq!(cell(&book, one, "A1").text, "42");
    book.delete_sheet(two).unwrap();
    assert_eq!(cell(&book, one, "A1").text, "#REF!");
    assert!(book.delete_sheet(one).is_err());
    book.undo().unwrap();
    assert_eq!(cell(&book, one, "A1").text, "42");
    assert_eq!(cell(&book, one, "A1").input, "=Data!A3*2");
}

#[test]
fn rows_and_columns_shift_formulas() {
    let mut book = blank();
    let sheet = first(&book);
    fill(
        &mut book,
        sheet,
        "A1",
        &[&["1", "10"], &["2", "20"], &["3", "30"]],
    );
    put(&mut book, sheet, "D1", "=SUM(A1:A3)");
    put(&mut book, sheet, "D2", "=A3+$B$1");
    put(&mut book, sheet, "D3", "=SUM(B:B)");
    book.insert_rows(sheet, 1, 2).unwrap();
    assert_eq!(input(&book, "D1"), "=SUM(A1:A5)");
    assert_eq!(input(&book, "D4"), "=A5+$B$1");
    assert_eq!(text(&book, "D1"), "6");
    put(&mut book, sheet, "A2", "100");
    assert_eq!(text(&book, "D1"), "106");
    book.delete_rows(sheet, 1, 2).unwrap();
    assert_eq!(
        (input(&book, "D1").as_str(), text(&book, "D1").as_str()),
        ("=SUM(A1:A3)", "6")
    );
    book.insert_columns(sheet, 0, 1).unwrap();
    assert_eq!(input(&book, "E1"), "=SUM(B1:B3)");
    assert_eq!(input(&book, "E3"), "=SUM(C:C)");
    book.delete_columns(sheet, 1, 1).unwrap();
    assert_eq!(input(&book, "D1"), "=SUM(#REF!)");
    assert_eq!(text(&book, "D1"), "#REF!");
    book.undo().unwrap();
    assert_eq!(
        (input(&book, "E1").as_str(), text(&book, "E1").as_str()),
        ("=SUM(B1:B3)", "6")
    );
    // Rows that would push cells off the sheet are refused.
    assert!(book.insert_rows(sheet, 0, 1_048_575).is_err());
}

#[test]
fn results_can_fill_the_cells_next_to_them() {
    let mut book = blank();
    let sheet = first(&book);
    fill(&mut book, sheet, "A1", &[&["3"], &["1"], &["2"]]);
    put(&mut book, sheet, "C1", "=SORT(A1:A3)");
    let shown = |book: &Workbook| ["C1", "C2", "C3"].map(|c| text(book, c));
    assert_eq!(shown(&book), ["1", "2", "3"]);
    let mut saved = again(&book);
    assert_eq!(shown(&saved), ["1", "2", "3"]);
    assert_eq!(input(&saved, "C1"), "=SORT(A1:A3)");
    put(&mut saved, sheet, "A1", "0");
    assert_eq!(shown(&saved), ["0", "1", "2"]);
    put(&mut saved, sheet, "C2", "x");
    assert_eq!(text(&saved, "C1"), "#SPILL!");
    saved.undo().unwrap();
    assert_eq!(shown(&saved), ["0", "1", "2"]);
}

#[test]
fn long_chains_of_formulas_calculate() {
    // Every cell needs the one below it, so the first one needs them all.
    let rows = 60_000;
    let mut book = blank();
    let sheet = first(&book);
    let list = (0..rows).map(|row| NativeCellInput {
        row,
        col: 0,
        input: format!("=A{}+1", row + 2),
    });
    book.set_cells(sheet, list.collect()).unwrap();
    assert_eq!(text(&book, "A1"), rows.to_string());
}

// --- History --------------------------------------------------------------------------------

/// A workbook with something of everything.
fn full() -> Workbook {
    let mut book = blank();
    let sheet = first(&book);
    fill(
        &mut book,
        sheet,
        "A1",
        &[
            &["Month", "Sales", "Cost", "Profit"],
            &["Jan", "120", "80", "=B2-C2"],
            &["Feb", "90.5", "70", "=B3-C3"],
            &["Mar", "200", "150", "=B4-C4"],
            &["Apr", "15%", "31/01/2026", "=SUM(D2:D4)"],
            &["", "€5", "'007", "=IF(B2>100,\"up\",\"down\")"],
        ],
    );
    book.rename_sheet(sheet, "Vendas 2026".to_owned()).unwrap();
    let other = book.add_sheet(Some("Outra".to_owned()), None).unwrap();
    put(&mut book, other, "B2", "='Vendas 2026'!D5*2");
    put(&mut book, other, "A1", "a <b> & \"c\"\nnew line");
    let style = |book: &mut Workbook, range: &str, path: &str, value: &str| {
        book.set_style(sheet, cells(range), path.to_owned(), value.to_owned())
            .unwrap_or_else(|e| panic!("{path} {value}: {e}"));
    };
    style(&mut book, "A1:D1", "font.b", "true");
    style(&mut book, "A1:D1", "fill.color", "#1F4E79");
    style(&mut book, "A1:D1", "font.color", "#FFFFFF");
    style(&mut book, "A1:D1", "alignment.horizontal", "center");
    style(&mut book, "B2:D4", "numFmt", "eur");
    style(&mut book, "A2:D5", "border.all", "thin #999999");
    style(&mut book, "A2:D5", "border.outer", "medium #000000");
    style(&mut book, "A6", "font.i", "true");
    style(&mut book, "A6", "font.name", "Georgia");
    style(&mut book, "A6", "font.size", "16");
    style(&mut book, "F:F", "fill.color", "#FFF2CC");
    style(&mut book, "9:9", "font.u", "true");
    book.set_column_width(sheet, 0, 0, Some(140.0)).unwrap();
    book.set_column_width(sheet, 7, 7, Some(0.0)).unwrap();
    book.set_row_height(sheet, 0, 0, Some(32.0)).unwrap();
    book.merge(sheet, cells("A8:C9")).unwrap();
    put(&mut book, sheet, "A8", "Merged");
    book.freeze(sheet, 1, 1).unwrap();
    book.set_link(
        sheet,
        9,
        0,
        Some("https://example.com/a?b=1&c=2#top".to_owned()),
    )
    .unwrap();
    book.set_link(sheet, 9, 1, Some("#Outra!A1".to_owned()))
        .unwrap();
    put(&mut book, sheet, "B10", "Go");
    book.set_sheet_color(other, Some("#00B050".to_owned()))
        .unwrap();
    for (kind, title) in [
        (NativeChartKind::Column, "Sales & cost"),
        (NativeChartKind::Line, ""),
        (NativeChartKind::Pie, "Pie"),
        (NativeChartKind::Scatter, "Points"),
        (NativeChartKind::Bar, "Bars"),
        (NativeChartKind::Area, "Area"),
    ] {
        let range = match kind {
            NativeChartKind::Scatter => "B1:C4",
            NativeChartKind::Pie => "A1:B4",
            _ => "A1:C4",
        };
        book.add_chart(
            sheet,
            NativeChartChange {
                kind: Some(kind),
                title: Some(title.to_owned()),
                range: Some(range.to_owned()),
                stacked: Some(kind == NativeChartKind::Bar),
                row: Some(12),
                col: Some(1),
                ..NativeChartChange::default()
            },
        )
        .unwrap();
    }
    book
}

#[test]
fn every_change_can_be_undone_and_redone() {
    type Change = Box<dyn Fn(&mut Workbook, u32, u32) -> Result<(), String>>;
    fn change<R>(
        name: &'static str,
        work: impl Fn(&mut Workbook, u32, u32) -> Result<R, String> + 'static,
    ) -> (&'static str, Change) {
        (name, Box::new(move |b, s, o| work(b, s, o).map(|_| ())))
    }
    let style = |path: &'static str, value: &'static str| {
        change("setStyle", move |b, s, _| {
            b.set_style(s, cells("B2:E7"), path.to_owned(), value.to_owned())
        })
    };
    let changes: Vec<(&str, Change)> = vec![
        change("setCell", |b, s, _| b.set_cell(s, 1, 1, "=1+1".to_owned())),
        change("setCell over a formula", |b, s, _| {
            b.set_cell(s, 1, 3, "x".to_owned())
        }),
        change("setCells", |b, s, _| {
            let list = (0..5).map(|row| NativeCellInput {
                row,
                col: 9,
                input: format!("{row}%"),
            });
            b.set_cells(s, list.collect())
        }),
        change("setRange", |b, s, _| {
            b.set_range(s, cells("F1:G3"), 0, 5, "=A1&\"!\"".to_owned())
        }),
        change("clearRange", |b, s, _| b.clear_range(s, cells("A1:D5"))),
        change("clearFormats", |b, s, _| b.clear_formats(s, cells("A:D"))),
        change("clearFormats of a row", |b, s, _| {
            b.clear_formats(s, cells("9:9"))
        }),
        change("insertRows", |b, s, _| b.insert_rows(s, 2, 3)),
        change("deleteRows", |b, s, _| b.delete_rows(s, 1, 2)),
        change("insertColumns", |b, s, _| b.insert_columns(s, 1, 2)),
        change("deleteColumns", |b, s, _| b.delete_columns(s, 1, 1)),
        change("setColumnWidth", |b, s, _| {
            b.set_column_width(s, 0, 3, Some(77.0))
        }),
        change("setRowHeight", |b, s, _| {
            b.set_row_height(s, 0, 3, Some(0.0))
        }),
        change("fitColumns", |b, s, _| b.fit_columns(s, 0, 3)),
        change("freeze", |b, s, _| b.freeze(s, 0, 2)),
        change("merge", |b, s, _| b.merge(s, cells("A1:B3"))),
        change("unmerge", |b, s, _| b.unmerge(s, cells("A8"))),
        style("font.b", "true"),
        style("font.color", "#FF0000"),
        style("fill.color", "#00FF00"),
        style("numFmt", "percent"),
        style("border.all", "medium #0000FF"),
        style("border.outer", "none"),
        style("alignment.wrapText", "true"),
        change("setStyle of columns", |b, s, _| {
            b.set_style(s, cells("C:G"), "font.i".to_owned(), "true".to_owned())
        }),
        change("toggleStyle", |b, s, _| {
            b.toggle_style(s, cells("A1:D1"), "font.b".to_owned())
        }),
        change("setLink", |b, s, _| {
            b.set_link(s, 0, 0, Some("mailto:a@example.com".to_owned()))
        }),
        change("addSheet", |b, _, _| b.add_sheet(None, Some(0))),
        change("renameSheet", |b, s, _| {
            b.rename_sheet(s, "O'Neil".to_owned())
        }),
        change("deleteSheet", |b, s, _| b.delete_sheet(s)),
        change("duplicateSheet", |b, s, _| b.duplicate_sheet(s)),
        change("moveSheet", |b, s, _| b.move_sheet(s, 1)),
        change("setSheetColor", |b, s, _| {
            b.set_sheet_color(s, Some("#123456".to_owned()))
        }),
        change("setSheetHidden", |b, _, o| b.set_sheet_hidden(o, true)),
        change("setShowGrid", |b, s, _| b.set_show_grid(s, false)),
        change("copy and paste", |b, s, o| {
            let _alone = clipboard();
            let text = b.copy(s, cells("A1:D6"), None)?;
            b.paste(o, cells("C3"), text, None)
        }),
        change("cut and paste", |b, s, o| {
            let _alone = clipboard();
            let text = b.copy(s, cells("B1:C6"), Some(true))?;
            b.paste(o, cells("C3"), text, None)
        }),
        change("paste of text", |b, s, _| {
            b.paste(s, cells("B2"), "1\t2\n=A1\tx".to_owned(), None)
        }),
        change("fillDown", |b, s, _| b.fill_down(s, cells("B2:D7"))),
        change("fillRight", |b, s, _| b.fill_right(s, cells("B2:G4"))),
        change("fill", |b, s, _| b.fill(s, cells("A2:A3"), cells("A2:A7"))),
        change("sortRange", |b, s, _| {
            b.sort_range(s, cells("A1:D4"), 1, false, true)
        }),
        change("replaceAll", |b, _, _| {
            b.replace_all("a".to_owned(), "ã".to_owned())
        }),
        change("replace", |b, s, _| {
            b.replace(s, 1, 0, "Jan".to_owned(), "January".to_owned())
        }),
        change("addChart", |b, s, _| {
            let range = Some("A1:B4".to_owned());
            b.add_chart(
                s,
                NativeChartChange {
                    range,
                    ..NativeChartChange::default()
                },
            )
        }),
        change("updateChart", |b, s, _| {
            let id = b.charts(s)?[0].id;
            let kind = Some(NativeChartKind::Pie);
            b.update_chart(
                id,
                NativeChartChange {
                    kind,
                    ..NativeChartChange::default()
                },
            )
        }),
        change("deleteChart", |b, s, _| {
            let id = b.charts(s)?[1].id;
            b.delete_chart(id)
        }),
    ];
    let mut book = full();
    let (sheet, other) = (book.sheets()[0].id, book.sheets()[1].id);
    let steps = |book: &Workbook| book.engine.undo_count();
    for round in 0..2 {
        for (name, work) in &changes {
            let before = state(&book);
            let count = steps(&book);
            work(&mut book, sheet, other).unwrap_or_else(|e| panic!("{name}: {e}"));
            let after = state(&book);
            assert_ne!(after, before, "{name} changes something");
            assert_eq!(steps(&book), count + 1, "{name} is one step");
            // There is no place to show if the sheet is gone or all of them changed.
            let nowhere = ["replaceAll", "addSheet"].contains(name);
            assert_eq!(book.undo().unwrap().is_none(), nowhere, "{name}");
            same(&state(&book), &before, &format!("undo of {name}"));
            book.redo().unwrap();
            same(&state(&book), &after, &format!("redo of {name}"));
            book.undo().unwrap();
            same(&state(&book), &before, &format!("second undo of {name}"));
        }
        if round == 0 {
            // The same with a workbook that comes from a file.
            book = again(&book);
        }
    }
    while book.can_undo() {
        book.undo().unwrap();
    }
    assert!(book.can_redo());
}

#[test]
fn rows_are_as_high_as_what_is_in_them() {
    let mut book = blank();
    let sheet = first(&book);
    let style = |book: &mut Workbook, a1: &str, path: &str, value: &str| {
        let done = book.set_style(sheet, cells(a1), path.to_owned(), value.to_owned());
        done.unwrap_or_else(|e| panic!("{a1} {path}: {e}"));
    };
    let height = |book: &Workbook, row: u32| {
        let sizes = book.row_heights(sheet).unwrap();
        let span = sizes.spans.iter().find(|s| s.first <= row && s.last >= row);
        span.map_or(sizes.usual, |s| s.size)
    };
    put(&mut book, sheet, "A1", "Title");
    let usual = height(&book, 0);
    style(&mut book, "A1", "font.size", "16");
    assert_eq!(height(&book, 0), 28.0);
    // One step, and back again with it.
    book.undo().unwrap();
    assert_eq!(height(&book, 0), usual);
    book.redo().unwrap();
    style(&mut book, "A1", "font.size", "11");
    assert_eq!(height(&book, 0), usual);

    // Lines that were typed are shown, and a row shrinks with them.
    put(&mut book, sheet, "B3", "one\ntwo\nthree");
    assert!(cell(&book, sheet, "B3").wrap);
    let three = height(&book, 2);
    assert!(three > usual * 2.0, "{three}");
    put(&mut book, sheet, "B3", "one\ntwo");
    assert!(height(&book, 2) < three);
    put(&mut book, sheet, "B3", "");
    assert_eq!(height(&book, 2), usual);

    // A long text wraps into the width of its column.
    put(&mut book, sheet, "C5", &"word ".repeat(20));
    assert_eq!(height(&book, 4), usual);
    style(&mut book, "C5", "alignment.wrapText", "true");
    assert!(height(&book, 4) > usual * 5.0);

    // So does what a formula shows.
    style(&mut book, "C9", "alignment.wrapText", "true");
    put(&mut book, sheet, "C9", "=REPT(\"word \",20)");
    let tall = height(&book, 8);
    assert!(tall > usual * 5.0, "{tall}");
    put(&mut book, sheet, "C9", "=REPT(\"word \",10)");
    let lower = height(&book, 8);
    assert!(lower > usual && lower < tall, "{lower}");
    book.undo().unwrap();
    assert_eq!(height(&book, 8), tall);

    // The height somebody gave a row stays, unless the text would be cut off.
    book.set_row_height(sheet, 6, 6, Some(60.0)).unwrap();
    put(&mut book, sheet, "A7", "x");
    style(&mut book, "A7", "font.size", "20");
    assert_eq!(height(&book, 6), 60.0);
    style(&mut book, "A7", "font.size", "60");
    assert!(height(&book, 6) > 90.0);
    // Without a height of its own it has that of its text.
    book.set_row_height(sheet, 6, 6, Some(20.0)).unwrap();
    book.set_row_height(sheet, 6, 6, None).unwrap();
    assert!(height(&book, 6) > 90.0);
}

#[test]
fn a_long_history_goes_back_step_by_step() {
    let mut book = full();
    let (sheet, other) = (book.sheets()[0].id, book.sheets()[1].id);
    let mut seen = vec![state(&book)];
    let mut names = Vec::new();
    let mut random = Random(7);
    for step in 0..60 {
        let row = random.below(12);
        let col = random.below(8);
        let range = NativeCellRange {
            row_start: row,
            col_start: col,
            row_end: row + random.below(4),
            col_end: col + random.below(3),
        };
        let at = if random.below(4) == 0 { other } else { sheet };
        let steps = book.engine.undo_count();
        let what = random.below(12);
        let result = match what {
            0 => book.insert_rows(at, row, 1 + random.below(3)),
            1 => book.delete_rows(at, row, 1 + random.below(2)),
            2 => book.insert_columns(at, col, 1),
            3 => book.delete_columns(at, col, 1),
            4 => book.clear_range(at, range),
            5 => book.merge(at, range).map(|_| ()),
            6 => book.sort_range(at, range, col, step % 2 == 0, false),
            7 => {
                let _alone = clipboard();
                let text = book.copy(at, range, Some(step % 3 == 0)).unwrap();
                let target = NativeCellRange {
                    row_start: 14,
                    row_end: 14,
                    ..range
                };
                book.paste(sheet, target, text, None).map(|_| ())
            }
            8 => book.fill_down(at, range),
            9 => book.set_style(at, range, "numFmt".to_owned(), "0.0".to_owned()),
            10 => book.set_cell(at, row, col, format!("=A{}*2+'Vendas 2026'!B2", row + 3)),
            _ => book.set_cell(at, row, col, step.to_string()),
        };
        let now = state(&book);
        if result.is_err() {
            same(
                &now,
                seen.last().unwrap(),
                "a failed change changes nothing",
            );
        } else if book.engine.undo_count() > steps {
            seen.push(now);
            names.push(format!("{what} {range:?}"));
        }
    }
    let base = book.engine.undo_count() + 1 - seen.len();
    for at in (0..seen.len() - 1).rev() {
        book.undo().unwrap();
        same(
            &state(&book),
            &seen[at],
            &format!("back to step {at}, before {}", names[at]),
        );
    }
    assert_eq!(book.engine.undo_count(), base);
    for (expected, name) in seen[1..].iter().zip(&names) {
        book.redo().unwrap();
        same(&state(&book), expected, &format!("redo of {name}"));
    }
}

// --- Editing --------------------------------------------------------------------------------

#[test]
fn copied_formulas_adjust_and_other_text_is_typed_in() {
    let _alone = clipboard();
    let mut book = blank();
    let sheet = first(&book);
    fill(
        &mut book,
        sheet,
        "A1",
        &[&["1", "10", "=A1+$B$1"], &["2", "20", ""]],
    );
    let copied = book.copy(sheet, cells("C1"), None).unwrap();
    assert_eq!(copied, "11");
    let filled = book
        .paste(sheet, cells("C2:C3"), copied.clone(), None)
        .unwrap();
    assert_eq!(filled, cells("C2:C3"));
    assert_eq!(
        (input(&book, "C2").as_str(), text(&book, "C2").as_str()),
        ("=A2+$B$1", "12")
    );
    book.paste(sheet, cells("E5"), copied, Some(NativePasteMode::Values))
        .unwrap();
    assert_eq!(input(&book, "E5"), "11");
    let filled = book
        .paste(
            sheet,
            cells("A5"),
            "a\t\"two\nlines\"\r\n5%\t=A1*3\r\n".to_owned(),
            None,
        )
        .unwrap();
    assert_eq!(filled, cells("A5:B6"));
    assert_eq!(text(&book, "B5"), "two\nlines");
    assert_eq!(
        (text(&book, "A6").as_str(), text(&book, "B6").as_str()),
        ("5%", "3")
    );
    // Cells that are cut take the formulas that name them along.
    let cut = book.copy(sheet, cells("A1:B1"), Some(true)).unwrap();
    book.paste(sheet, cells("G1"), cut, None).unwrap();
    assert_eq!(input(&book, "C1"), "=G1+$H$1");
    assert_eq!(
        (text(&book, "A1").as_str(), text(&book, "C1").as_str()),
        ("", "11")
    );
}

#[test]
fn results_that_fill_cells_are_copied_once() {
    let _alone = clipboard();
    let mut book = blank();
    let sheet = first(&book);
    fill(&mut book, sheet, "A1", &[&["3"], &["1"], &["2"]]);
    put(&mut book, sheet, "C1", "=SORT(A1:A3)");
    let shown =
        |book: &Workbook, col: &str| [1, 2, 3].map(|row| text(book, &format!("{col}{row}")));
    let copied = book.copy(sheet, cells("C1:C3"), None).unwrap();
    let values = Some(NativePasteMode::Values);
    book.paste(sheet, cells("E1"), copied.clone(), None)
        .unwrap();
    assert_eq!(input(&book, "E1"), "=SORT(C1:C3)");
    assert_eq!(shown(&book, "E"), ["1", "2", "3"]);
    book.paste(sheet, cells("G1"), copied.clone(), values)
        .unwrap();
    assert_eq!(input(&book, "G1"), "1");
    assert_eq!(shown(&book, "G"), ["1", "2", "3"]);
    let mut other = blank();
    other.paste(sheet, cells("D1"), copied, None).unwrap();
    assert_eq!(input(&other, "D1"), "=SORT(B1:B3)");
    // Without the formula there are only its results.
    let part = book.copy(sheet, cells("C2:C3"), None).unwrap();
    book.paste(sheet, cells("I2"), part, None).unwrap();
    assert_eq!(shown(&book, "I"), ["", "2", "3"]);
}

#[test]
fn pasting_values_empties_cells_and_keeps_their_looks() {
    let _alone = clipboard();
    let mut book = blank();
    let sheet = first(&book);
    fill(
        &mut book,
        sheet,
        "A1",
        &[&["1", "", "3"], &["7", "8%", "9"]],
    );
    let copied = book.copy(sheet, cells("A1:C1"), None).unwrap();
    book.paste(sheet, cells("A2"), copied, Some(NativePasteMode::Values))
        .unwrap();
    assert_eq!(["A2", "B2", "C2"].map(|c| text(&book, c)), ["1", "", "3"]);
    assert_eq!(cell(&book, sheet, "B2").number_format, "0%");
}

#[test]
fn a_link_goes_with_the_content_it_was_for() {
    let _alone = clipboard();
    let mut book = blank();
    let sheet = first(&book);
    fill(&mut book, sheet, "A1", &[&["x", "y", "z"]]);
    let link = "https://example.com";
    let linked = |book: &Workbook, a1: &str| cell(book, sheet, a1).link.is_some();
    for range in ["A3:C3", "A5:C5", "A7:C7", "A9:C9"] {
        fill(&mut book, sheet, &range[..2], &[&[link, link, link]]);
    }
    let copied = book.copy(sheet, cells("A1:B1"), None).unwrap();
    book.paste(sheet, cells("A3"), copied.clone(), None)
        .unwrap();
    assert_eq!(
        ["A3", "B3", "C3"].map(|c| linked(&book, c)),
        [false, false, true]
    );
    let looks = Some(NativePasteMode::Looks);
    book.paste(sheet, cells("A5"), copied, looks).unwrap();
    assert!(linked(&book, "A5"));
    let cut = book.copy(sheet, cells("A1:B1"), Some(true)).unwrap();
    book.paste(sheet, cells("A5"), cut, None).unwrap();
    assert_eq!(
        ["A5", "B5", "C5"].map(|c| linked(&book, c)),
        [false, false, true]
    );
    book.fill(sheet, cells("B5"), cells("B5:B8")).unwrap();
    assert_eq!(
        ["A7", "B7", "C7"].map(|c| linked(&book, c)),
        [true, false, true]
    );
    // Cells that are cut take their link along.
    let cut = book.copy(sheet, cells("A9"), Some(true)).unwrap();
    book.paste(sheet, cells("A11"), cut, None).unwrap();
    assert!(linked(&book, "A11") && !linked(&book, "A9"));
}

#[test]
fn filling_continues_series() {
    let mut book = blank();
    let sheet = first(&book);
    fill(
        &mut book,
        sheet,
        "A1",
        &[
            &["1", "Jan", "Item 1", "31/01/2026", "=A1*2", "x"],
            &["3", "Feb", "Item 2", "28/02/2026", "=A2*2", "x"],
        ],
    );
    book.fill(sheet, cells("A1:F2"), cells("A1:F4")).unwrap();
    let row = |book: &Workbook, row: u32| {
        let window = book.window(sheet, row, 1, 0, 6).unwrap();
        window.texts[0].clone()
    };
    assert_eq!(
        row(&book, 3),
        ["7", "Apr", "Item 4", "30/04/2026", "14", "x"]
    );
    book.undo().unwrap();
    book.fill_down(sheet, cells("A2:F4")).unwrap();
    assert_eq!(
        row(&book, 3),
        ["3", "Feb", "Item 2", "28/02/2026", "6", "x"]
    );
}

#[test]
fn whole_rows_and_columns_are_filled() {
    let mut book = blank();
    let sheet = first(&book);
    let bold = |book: &mut Workbook, range: &str| {
        book.set_style(sheet, cells(range), "font.b".to_owned(), "true".to_owned())
            .unwrap();
    };
    fill(&mut book, sheet, "A1", &[&["a", "b"]]);
    bold(&mut book, "1:1");
    book.fill_down(sheet, cells("1:500")).unwrap();
    assert_eq!(text(&book, "B500"), "b");
    assert!(cell(&book, sheet, "B500").bold && cell(&book, sheet, "Z500").bold);
    assert!(!cell(&book, sheet, "B501").bold);

    let mut book = blank();
    fill(&mut book, sheet, "A1", &[&["a"], &["b"]]);
    bold(&mut book, "A:A");
    book.fill_right(sheet, cells("A:C")).unwrap();
    assert_eq!(text(&book, "C2"), "b");
    assert!(cell(&book, sheet, "C2").bold && cell(&book, sheet, "C900").bold);
    assert!(!cell(&book, sheet, "D2").bold);
}

#[test]
fn sorting_keeps_rows_together() {
    let mut book = blank();
    let sheet = first(&book);
    fill(
        &mut book,
        sheet,
        "A1",
        &[
            &["Name", "Age", "Next"],
            &["Zoé", "30", "=B2+1"],
            &["Ana", "", "=B3+1"],
            &["Rui", "4", "=B4+1"],
        ],
    );
    book.sort_range(sheet, cells("A1:C4"), 1, true, true)
        .unwrap();
    let window = book.window(sheet, 1, 3, 0, 3).unwrap();
    assert_eq!(
        window.texts,
        [["Rui", "4", "5"], ["Zoé", "30", "31"], ["Ana", "", "1"]]
    );
    assert_eq!(input(&book, "C2"), "=B2+1");
    book.sort_range(sheet, cells("A:C"), 0, false, true)
        .unwrap();
    let window = book.window(sheet, 0, 4, 0, 1).unwrap();
    assert_eq!(window.texts, [["Name"], ["Zoé"], ["Rui"], ["Ana"]]);

    // INDEX can fill other cells, so the calculator treats it another way than most functions.
    let mut book = blank();
    let rows: [&[&str]; 3] = [
        &["a", "=INDEX(F1:F3,1)"],
        &["b", "=INDEX(F1:F3,2)"],
        &["c", "=4/2"],
    ];
    fill(&mut book, sheet, "F1", &[&["3"], &["1"]]);
    fill(&mut book, sheet, "A1", &rows);
    book.sort_range(sheet, cells("A1:B3"), 1, true, false)
        .unwrap();
    assert_eq!(["A1", "A2", "A3"].map(|c| text(&book, c)), ["b", "c", "a"]);
}

#[test]
fn searching_and_replacing() {
    let mut book = full();
    let sheet = first(&book);
    let found = book.find("sales".to_owned(), None).unwrap();
    assert_eq!(found.matches.len(), 1);
    assert_eq!((found.matches[0].row, found.matches[0].col), (0, 1));
    // Both the shown value and the typed one can be found.
    assert_eq!(
        book.find("90.50 €".to_owned(), None).unwrap().matches.len(),
        1
    );
    assert_eq!(
        book.find("SUM(D2".to_owned(), None).unwrap().matches.len(),
        1
    );
    let limit = NativeFindOptions { limit: Some(2) };
    let some = book.find("a".to_owned(), Some(limit)).unwrap();
    assert!(some.more && some.matches.len() == 2);
    // A formula that would no longer work stays, with its value.
    let before = state(&book);
    let done = book
        .replace_all("vendas".to_owned(), "Compras".to_owned())
        .unwrap();
    assert_eq!((done.changed, done.skipped), (0, 1));
    same(&state(&book), &before, "a skipped formula stays");
    assert!(
        book.replace(sheet, 1, 3, "B2".to_owned(), "*".to_owned())
            .is_err()
    );
    let done = book.replace_all("B2".to_owned(), "B3".to_owned()).unwrap();
    assert_eq!((done.changed, done.skipped), (2, 0));
    assert_eq!(cell(&book, sheet, "D2").input, "=B3-C2");
    book.undo().unwrap();
    assert_eq!(cell(&book, sheet, "D2").input, "=B2-C2");
    // What nobody can see is neither found nor replaced.
    let other = book.sheets()[1].id;
    book.set_sheet_hidden(other, true).unwrap();
    let find = |text: &str| book.find(text.to_owned(), None).unwrap().matches.len();
    assert_eq!(find("new line"), 0);
    let done = book
        .replace_all("new line".to_owned(), "x".to_owned())
        .unwrap();
    assert_eq!((done.changed, done.skipped), (0, 0));
}

#[test]
fn the_status_bar_has_its_numbers() {
    let mut book = blank();
    let sheet = first(&book);
    fill(
        &mut book,
        sheet,
        "A1",
        &[&["a", "0.1"], &["", "0.2"], &["b", "=B1+B2"], &["", "=1/0"]],
    );
    let summary = book.summary(sheet, cells("A:B")).unwrap();
    assert_eq!((summary.count, summary.numbers, summary.sum), (6, 3, 0.6));
    assert_eq!(
        (summary.min, summary.max),
        (Some(0.1), Some(0.300_000_000_000_000_04))
    );
    let nothing = book.summary(sheet, cells("X1:Z9")).unwrap();
    assert_eq!((nothing.count, nothing.average), (0, None));
}

#[test]
fn formulas_can_be_colored_while_they_are_typed() {
    let mut book = blank();
    let sheet = first(&book);
    let other = book.add_sheet(Some("Ação".to_owned()), None).unwrap();
    let formula = "=\"é𝄞\"&SUM(A1:B2)+'Ação'!$C$3+Nope!A1";
    let found = book.references(sheet, 9, 9, formula.to_owned()).unwrap();
    assert_eq!(found.len(), 2);
    let units: Vec<u16> = formula.encode_utf16().collect();
    let part = |r: &NativeFormulaReference| {
        String::from_utf16(&units[r.start as usize..r.end as usize]).unwrap()
    };
    assert_eq!(
        (part(&found[0]).as_str(), found[0].range),
        ("A1:B2", cells("A1:B2"))
    );
    assert_eq!(
        (part(&found[1]).as_str(), found[1].sheet),
        ("'Ação'!$C$3", other)
    );
    assert!(
        Workbook::formula_help()
            .iter()
            .any(|f| f.name == "SUMIF" && !f.purpose.is_empty())
    );
}

#[test]
fn borders_and_whole_columns_look_right() {
    let mut book = blank();
    let sheet = first(&book);
    let style = |book: &mut Workbook, range: &str, path: &str, value: &str| {
        book.set_style(sheet, cells(range), path.to_owned(), value.to_owned())
            .unwrap();
    };
    style(&mut book, "B2:C3", "border.outer", "thin #FF0000");
    let look = |book: &Workbook, a1: &str| cell(book, sheet, a1).borders.unwrap_or_default();
    let corner = look(&book, "B2");
    assert!(corner.top.is_some() && corner.left.is_some());
    assert!(corner.right.is_none() && corner.bottom.is_none());
    style(&mut book, "B2:C3", "border.all", "none");
    assert!(cell(&book, sheet, "B2").borders.is_none());
    put(&mut book, sheet, "E5", "x");
    style(&mut book, "E:E", "font.b", "true");
    assert!(cell(&book, sheet, "E5").bold && cell(&book, sheet, "E900000").bold);
    put(&mut book, sheet, "E900000", "far");
    assert!(cell(&book, sheet, "E900000").bold);
    assert_eq!(book.sheets()[0].used_rows, 900_000);
    let window = book.window(sheet, 899_998, 10, 3, 3).unwrap();
    assert_eq!(window.texts[1][1], "far");

    // A row takes nothing from the columns, and its cells keep the look of theirs.
    style(&mut book, "B:B", "fill.color", "#FFFF00");
    style(&mut book, "5:6", "font.b", "true");
    let shown = |book: &Workbook, a1: &str| {
        let cell = cell(book, sheet, a1);
        (cell.bold, cell.background.is_some())
    };
    assert_eq!(shown(&book, "B5"), (true, true));
    assert_eq!(
        ["A5", "C6", "XFD6"].map(|c| shown(&book, c)),
        [(true, false); 3]
    );
    assert_eq!(shown(&book, "B7"), (false, true));
    style(&mut book, "5:5", "font.b", "false");
    assert_eq!(shown(&book, "B5"), (false, true));
    assert_eq!(shown(&book, "A5"), (false, false));
    style(&mut book, "11:100010", "font.i", "true");
    let many = book.set_style(
        sheet,
        cells("20:120000"),
        "font.b".to_owned(),
        "true".to_owned(),
    );
    assert!(many.is_err());

    // New columns are not hidden like the one before them.
    book.set_column_width(sheet, 7, 7, Some(0.0)).unwrap();
    book.insert_columns(sheet, 8, 1).unwrap();
    let hidden = book.column_widths(sheet).unwrap().spans;
    let hidden: Vec<_> = hidden.iter().filter(|s| s.size == 0.0).collect();
    assert_eq!((hidden[0].first, hidden[0].last, hidden.len()), (7, 7, 1));
}

// --- Files ----------------------------------------------------------------------------------

/// The state without what a file cannot hold, such as ids.
fn lasting(book: &Workbook) -> String {
    let text = state(book);
    let without = |line: &str| {
        let line = line.replace("general", "General");
        match line.split_once("NativeChart { id: ") {
            Some((before, after)) => {
                let rest = after.split_once(',').map_or("", |r| r.1);
                format!("{before}NativeChart {rest}")
            }
            None => line,
        }
    };
    text.lines().map(without).collect::<Vec<_>>().join("\n")
}

#[test]
fn a_saved_workbook_opens_as_it_was() {
    let book = full();
    let once = again(&book);
    same(&lasting(&once), &lasting(&book), "saved once");
    let twice = again(&once);
    same(&lasting(&twice), &lasting(&book), "saved twice");
    assert!(once.losses(None).is_empty() && once.unseen().is_empty());
    assert_eq!(bytes_of(&once, false).len(), bytes_of(&twice, false).len());
}

/// A file made of parts, with one sheet unless there are others among them.
struct File {
    package: Package,
    workbook: Rels,
    sheets: Vec<(String, Rels)>,
}

impl File {
    fn new() -> Self {
        Self {
            package: Package::default(),
            workbook: Rels::default(),
            sheets: Vec::new(),
        }
    }

    fn sheet(&mut self, xml: &str) -> &mut Rels {
        let number = self.sheets.len() + 1;
        self.part(
            &format!("xl/worksheets/sheet{number}.xml"),
            &format!("<worksheet {NS}>{xml}</worksheet>"),
        );
        self.sheets
            .push((format!("xl/worksheets/sheet{number}.xml"), Rels::default()));
        &mut self.sheets.last_mut().unwrap().1
    }

    fn part(&mut self, name: &str, xml: &str) {
        self.package
            .put(name, xml.as_bytes().to_vec(), Some("application/xml"));
    }

    fn bytes(mut self, extra: &str) -> Vec<u8> {
        let mut list = String::new();
        for (at, (part, rels)) in self.sheets.iter().enumerate() {
            let id = self.workbook.add("worksheet", part);
            list.push_str(&format!(
                "<sheet name=\"S{0}\" sheetId=\"{0}\" r:id=\"{id}\"/>",
                at + 1
            ));
            self.package.put_rels(part, &rels.list);
        }
        let xml = format!("<workbook {NS}><sheets>{list}</sheets>{extra}</workbook>");
        self.package
            .put("xl/workbook.xml", xml.into_bytes(), Some("application/xml"));
        self.package
            .put_rels("xl/workbook.xml", &self.workbook.list);
        let mut root = Rels::default();
        root.add("officeDocument", "xl/workbook.xml");
        self.package.put_rels("", &root.list);
        self.package.write().unwrap()
    }
}

fn simple(sheet: &str) -> Vec<u8> {
    let mut file = File::new();
    file.sheet(sheet);
    file.bytes("")
}

fn parts(bytes: &[u8]) -> Package {
    Package::read(bytes).unwrap()
}

fn part_text(package: &Package, name: &str) -> String {
    let part = package
        .part(name)
        .unwrap_or_else(|| panic!("{name} is missing"));
    String::from_utf8(part.to_vec()).unwrap()
}

const DRAWING: &str = "xmlns:xdr=\"http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing\" \
     xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
     xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"";

/// A file with much of what is not edited here.
fn rich_file() -> Vec<u8> {
    let mut file = File::new();
    file.workbook.add("vbaProject", "xl/vbaProject.bin");
    file.part("xl/vbaProject.bin", "macro code");
    file.workbook
        .add("pivotCacheDefinition", "xl/pivotCache/def1.xml");
    file.part(
        "xl/pivotCache/def1.xml",
        &format!(
            "<pivotCacheDefinition {NS} r:id=\"rIdc1\"><cacheSource type=\"worksheet\">\
         <worksheetSource ref=\"A1:B3\" sheet=\"S1\"/></cacheSource></pivotCacheDefinition>"
        ),
    );
    let mut records = Rels::default();
    records.add("pivotCacheRecords", "xl/pivotCache/rec1.xml");
    file.part(
        "xl/pivotCache/rec1.xml",
        &format!("<pivotCacheRecords {NS} count=\"0\"/>"),
    );
    file.package
        .put_rels("xl/pivotCache/def1.xml", &records.list);
    let rels = file.sheet(
        "<sheetPr codeName=\"Sheet1\"/><sheetData>\
         <row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>k</t></is></c>\
         <c r=\"B1\" t=\"inlineStr\"><is><t>v</t></is></c></row>\
         <row r=\"2\"><c r=\"A2\" t=\"str\"><v>x</v></c><c r=\"B2\"><v>5</v></c></row>\
         <row r=\"3\"><c r=\"A3\" t=\"str\"><v>y</v></c><c r=\"B3\"><v>-3</v></c>\
         <c r=\"C3\"><f>[1]Sheet1!A1*2</f><v>84</v></c><c r=\"D3\"><f>_xlfn.FROMTHEFUTURE(B2)</f><v>1</v></c>\
         <c r=\"F3\"><f>_xlfn.FROMTHEFUTURE(A2)</f></c></row></sheetData><sheetProtection sheet=\"0\"/><conditionalFormatting sqref=\"B2:B3\"><cfRule type=\"cellIs\" \
         dxfId=\"0\" priority=\"1\" operator=\"lessThan\"><formula>0</formula></cfRule>\
         </conditionalFormatting><dataValidations count=\"1\"><dataValidation type=\"list\" \
         sqref=\"A2:A3\"><formula1>\"x,y\"</formula1></dataValidation></dataValidations>\
         <pageMargins left=\"0.7\" right=\"0.7\" top=\"0.75\" bottom=\"0.75\" header=\"0.3\" \
         footer=\"0.3\"/><drawing r:id=\"rIdc1\"/><legacyDrawing r:id=\"rIdc2\"/>\
         <mc:AlternateContent xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\">\
         <mc:Choice Requires=\"x14\"><controls><control shapeId=\"1025\" r:id=\"rIdc5\" name=\"Button 1\"/>\
         </controls></mc:Choice></mc:AlternateContent>",
    );
    rels.add("drawing", "xl/drawings/drawing1.xml");
    rels.add("vmlDrawing", "xl/drawings/vmlDrawing1.vml");
    rels.add("comments", "xl/comments1.xml");
    rels.add("pivotTable", "xl/pivotTables/pivotTable1.xml");
    rels.add("ctrlProp", "xl/ctrlProps/ctrlProp1.xml");
    file.part("xl/ctrlProps/ctrlProp1.xml", "<formControlPr/>");
    file.workbook.add("styles", "xl/styles.xml");
    file.part("xl/styles.xml", &format!(
        "<styleSheet {NS}><fonts count=\"1\"><font><sz val=\"10\"/><name val=\"Arial\"/></font></fonts>\
         <fills count=\"2\"><fill><patternFill patternType=\"none\"/></fill><fill>\
         <patternFill patternType=\"gray125\"/></fill></fills><borders count=\"1\"><border/></borders>\
         <cellXfs count=\"2\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/>\
         <xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"><alignment textRotation=\"45\"/></xf>\
         </cellXfs><dxfs count=\"1\"><dxf><font><color rgb=\"FFFF0000\"/></font></dxf></dxfs></styleSheet>"
    ));
    file.part("xl/comments1.xml", &format!(
        "<comments {NS}><authors><author>A</author></authors><commentList><comment ref=\"B3\" \
         authorId=\"0\"><text><r><t>Look </t></r><r><t>here</t></r></text></comment></commentList></comments>"
    ));
    file.part("xl/drawings/vmlDrawing1.vml",
        "<xml xmlns:v=\"urn:schemas-microsoft-com:vml\" xmlns:x=\"urn:schemas-microsoft-com:office:excel\">\
         <v:shape id=\"s1\"><x:ClientData ObjectType=\"Note\"><x:Anchor>2, 15, 1, 2, 4, 15, 5, 1</x:Anchor>\
         <x:Row>2</x:Row><x:Column>1</x:Column></x:ClientData></v:shape>\
         <v:shape id=\"s2\"><v:textbox><div>Run<br>it</div></v:textbox><x:ClientData ObjectType=\"Button\"/>\
         </v:shape></xml>",
    );
    file.part(
        "xl/pivotTables/pivotTable1.xml",
        &format!(
            "<pivotTableDefinition {NS} name=\"P\" cacheId=\"1\"><location ref=\"F1:G3\" \
         firstHeaderRow=\"1\" firstDataRow=\"1\" firstDataCol=\"1\"/></pivotTableDefinition>"
        ),
    );
    let mut cache = Rels::default();
    cache.add("pivotCacheDefinition", "xl/pivotCache/def1.xml");
    file.package
        .put_rels("xl/pivotTables/pivotTable1.xml", &cache.list);
    file.part("xl/drawings/drawing1.xml", &format!(
        "<xdr:wsDr {DRAWING}><xdr:twoCellAnchor><xdr:from><xdr:col>3</xdr:col><xdr:colOff>0</xdr:colOff>\
         <xdr:row>4</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:to><xdr:col>6</xdr:col>\
         <xdr:colOff>0</xdr:colOff><xdr:row>9</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to><xdr:pic>\
         <xdr:nvPicPr><xdr:cNvPr id=\"2\" name=\"P\"/><xdr:cNvPicPr/></xdr:nvPicPr><xdr:blipFill>\
         <a:blip r:embed=\"rIdc1\"/></xdr:blipFill><xdr:spPr/></xdr:pic><xdr:clientData/>\
         </xdr:twoCellAnchor><xdr:twoCellAnchor><xdr:from><xdr:col>8</xdr:col><xdr:colOff>0</xdr:colOff>\
         <xdr:row>4</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:to><xdr:col>12</xdr:col>\
         <xdr:colOff>0</xdr:colOff><xdr:row>9</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>\
         <xdr:graphicFrame macro=\"\"><xdr:nvGraphicFramePr><xdr:cNvPr id=\"3\" name=\"C\"/>\
         <xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off x=\"0\" y=\"0\"/>\
         <a:ext cx=\"0\" cy=\"0\"/></xdr:xfrm><a:graphic><a:graphicData \
         uri=\"http://schemas.openxmlformats.org/drawingml/2006/chart\"><c:chart \
         xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" r:id=\"rIdc2\"/>\
         </a:graphicData></a:graphic></xdr:graphicFrame><xdr:clientData/></xdr:twoCellAnchor></xdr:wsDr>"
    ));
    let mut drawing = Rels::default();
    drawing.add("image", "xl/media/image1.png");
    drawing.add("chart", "xl/charts/chart1.xml");
    file.package
        .put_rels("xl/drawings/drawing1.xml", &drawing.list);
    file.part("xl/media/image1.png", "not really a picture");
    file.part("xl/charts/chart1.xml",
        "<c:chartSpace xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\"><c:chart>\
         <c:plotArea><c:radarChart><c:ser><c:idx val=\"0\"/><c:val><c:numRef><c:f>'S1'!$B$2:$B$3</c:f>\
         </c:numRef></c:val></c:ser></c:radarChart></c:plotArea></c:chart></c:chartSpace>",
    );
    file.bytes(
        "<definedNames><definedName name=\"Total\">'S1'!$B$2:$B$3</definedName></definedNames>\
        <pivotCaches><pivotCache cacheId=\"1\" r:id=\"rIdc2\"/></pivotCaches>",
    )
}

#[test]
fn what_is_not_edited_here_is_kept_or_named() {
    let mut book = opened(&rich_file()).unwrap();
    let sheet = first(&book);
    assert_eq!(book.losses(Some("copy.xlsx".to_owned())), ["macros"]);
    assert!(book.losses(Some("copy.xlsm".to_owned())).is_empty());
    let unseen = book.unseen();
    for name in [
        "pictures",
        "pivot tables",
        "comments",
        "data validation",
        "form controls",
        "charts of a kind that is not drawn here",
        "formulas that cannot be calculated here and keep their last value",
    ] {
        assert!(unseen.iter().any(|u| u == name), "{name} in {unseen:?}");
    }
    assert_eq!(
        cell(&book, sheet, "B3").comment.as_deref(),
        Some("Look here")
    );
    assert_eq!(cell(&book, sheet, "B3").color.as_deref(), Some("#FF0000"));
    assert_eq!(cell(&book, sheet, "C3").text, "84");
    assert_eq!(cell(&book, sheet, "C3").input, "=[1]Sheet1!A1*2");
    put(&mut book, sheet, "E3", "=SUM(Total)+C3");
    assert_eq!(cell(&book, sheet, "E3").text, "86");

    // A row before everything moves all that names cells.
    book.insert_rows(sheet, 1, 1).unwrap();
    assert_eq!(cell(&book, sheet, "B4").color.as_deref(), Some("#FF0000"));
    assert_eq!(
        cell(&book, sheet, "B4").comment.as_deref(),
        Some("Look here")
    );
    let saved = parts(&bytes_of(&book, false));
    let xml = part_text(&saved, "xl/worksheets/sheet1.xml");
    for expected in [
        "<conditionalFormatting sqref=\"B3:B4\">",
        "sqref=\"A3:A4\"",
        "<legacyDrawing r:id=",
        "<drawing r:id=",
        "<f>[1]Sheet1!A1*2</f><v>84</v>",
        "<f>_xlfn.FROMTHEFUTURE(B3)</f>",
        "<c r=\"F4\"><f>_xlfn.FROMTHEFUTURE(A3)</f></c>",
        "<control ",
    ] {
        assert!(xml.contains(expected), "{expected} in {xml}");
    }
    assert!(part_text(&saved, "xl/pivotTables/pivotTable1.xml").contains("ref=\"F1:G4\""));
    assert!(part_text(&saved, "xl/pivotCache/def1.xml").contains("ref=\"A1:B4\""));
    assert!(part_text(&saved, "xl/comments1.xml").contains("ref=\"B4\""));
    let shapes = part_text(&saved, "xl/drawings/vmlDrawing1.vml");
    assert!(shapes.contains("<x:Row>3</x:Row>") && shapes.contains("ObjectType=\"Button\""));
    assert!(part_text(&saved, "xl/charts/chart1.xml").contains("$B$3:$B$4"));
    assert!(part_text(&saved, "xl/drawings/drawing1.xml").contains("<xdr:row>5</xdr:row>"));
    assert!(part_text(&saved, "xl/styles.xml").contains("textRotation=\"45\""));
    assert!(part_text(&saved, "xl/workbook.xml").contains("$B$3:$B$4"));
    assert!(saved.has("xl/media/image1.png") && !saved.has("xl/vbaProject.bin"));
    let with_macros = parts(&bytes_of(&book, true));
    assert!(with_macros.has("xl/vbaProject.bin"));
    let kind = with_macros.content_type("xl/workbook.xml").unwrap();
    assert!(kind.contains("macroEnabled"), "{kind}");
    let reopened = opened(&bytes_of(&book, false)).unwrap();
    let expected = lasting(&book).replace("[\"macros\"]", "[]");
    same(&lasting(&reopened), &expected, "opened again");
}

#[test]
fn a_copied_sheet_leaves_its_form_controls() {
    let mut book = opened(&rich_file()).unwrap();
    let sheet = first(&book);
    book.duplicate_sheet(sheet).unwrap();
    let saved = parts(&bytes_of(&book, false));
    let has_controls = |part: &str| part_text(&saved, part).contains("<control ");
    assert!(has_controls("xl/worksheets/sheet1.xml"));
    assert!(!has_controls("xl/worksheets/sheet2.xml"));
}

#[test]
fn fonts_and_lines_look_as_in_excel() {
    let mut file = File::new();
    file.sheet(
        "<cols><col min=\"2\" max=\"2\" width=\"9\" style=\"1\"/></cols><sheetData><row r=\"1\">\
         <c r=\"A1\" s=\"1\"><v>1</v></c><c r=\"B1\"/></row></sheetData>",
    );
    file.workbook.add("styles", "xl/styles.xml");
    file.part("xl/styles.xml", &format!(
        "<styleSheet {NS}><fonts count=\"2\"><font><sz val=\"11\"/><name val=\"Arial\"/></font><font>\
         <b val=\"0\"/><i val=\"1\"/><u val=\"none\"/><sz val=\"10.0\"/><name val=\"Arial\"/></font></fonts>\
         <borders count=\"2\"><border/><border><left style=\"hair\"/><right style=\"mediumDashed\"/>\
         <top style=\"none\"/><bottom style=\"double\"/></border></borders><cellXfs count=\"2\">\
         <xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/>\
         <xf numFmtId=\"0\" fontId=\"1\" fillId=\"0\" borderId=\"1\"/></cellXfs></styleSheet>"
    ));
    let book = opened(&file.bytes("")).unwrap();
    let sheet = first(&book);
    let one = cell(&book, sheet, "A1");
    assert_eq!(
        (one.bold, one.italic, one.underline, one.font_size),
        (false, true, false, 10)
    );
    let lines = one.borders.unwrap();
    let kinds = [lines.left, lines.right, lines.top, lines.bottom].map(|l| l.map(|l| l.style));
    use view::NativeBorderStyle::{Dashed, Dotted, Double};
    assert_eq!(kinds, [Some(Dotted), Some(Dashed), None, Some(Double)]);
    // An empty cell that is plain in a column that is not.
    assert_eq!(cell(&book, sheet, "B1").borders, None);
    assert!(cell(&book, sheet, "B2").borders.is_some());
}

/// A sheet with the table `Vendas` in A1:C4 and formulas that name it.
fn table_file() -> Vec<u8> {
    let mut file = File::new();
    let rels = file.sheet(
        "<sheetData><row r=\"1\"><c r=\"A1\" t=\"str\"><v>Mês</v></c><c r=\"B1\" t=\"str\"><v>Qtd</v></c>\
         <c r=\"C1\" t=\"str\"><v>Dobro</v></c><c r=\"E1\"><f>SUM(Vendas[Qtd])</f></c>\
         <c r=\"F1\"><f>Tudo+1</f></c><c r=\"G1\"><f>ROWS(Vendas)</f></c></row>\
         <row r=\"2\"><c r=\"A2\" t=\"str\"><v>Jan</v></c><c r=\"B2\"><v>1</v></c>\
         <c r=\"C2\"><f>Vendas[[#This Row],[Qtd]]*2</f></c></row>\
         <row r=\"3\"><c r=\"A3\" t=\"str\"><v>Fev</v></c><c r=\"B3\"><v>2</v></c>\
         <c r=\"C3\"><f>Vendas[[#This Row],[Qtd]]*2</f></c></row>\
         <row r=\"4\"><c r=\"A4\" t=\"str\"><v>Mar</v></c><c r=\"B4\"><v>3</v></c>\
         <c r=\"C4\"><f>B4*3</f></c></row></sheetData>\
         <tableParts count=\"1\"><tablePart r:id=\"rIdc1\"/></tableParts>",
    );
    rels.add("table", "xl/tables/table1.xml");
    file.part(
        "xl/tables/table1.xml",
        &format!(
            "<table {NS} id=\"1\" name=\"Vendas\" displayName=\"Vendas\" ref=\"A1:C4\">\
             <autoFilter ref=\"A1:C4\"/><tableColumns count=\"3\"><tableColumn id=\"1\" name=\"Mês\"/>\
             <tableColumn id=\"2\" name=\"Qtd\"/><tableColumn id=\"3\" name=\"Dobro\">\
             <calculatedColumnFormula>Vendas[[#This Row],[Qtd]]*2</calculatedColumnFormula>\
             </tableColumn></tableColumns></table>"
        ),
    );
    file.bytes(
        "<definedNames><definedName name=\"Tudo\">SUM(Vendas[Dobro])</definedName></definedNames>",
    )
}

#[test]
fn formulas_keep_the_names_of_tables() {
    let _alone = clipboard();
    let mut book = opened(&table_file()).unwrap();
    let sheet = first(&book);
    let shown = |book: &Workbook| ["E1", "F1", "G1", "C3"].map(|c| text(book, c));
    assert_eq!(shown(&book), ["6", "16", "3", "4"]);
    assert_eq!(input(&book, "E1"), "=SUM(Vendas[Qtd])");
    let same = part_text(&parts(&bytes_of(&book, false)), "xl/worksheets/sheet1.xml");
    for formula in [
        "<f>SUM(Vendas[Qtd])</f><v>6</v>",
        "<f>ROWS(Vendas[#Data])</f>",
        "<f>Vendas[[#This Row],[Qtd]]*2</f><v>4</v>",
        "<f>B4*3</f>",
    ] {
        assert!(same.contains(formula), "{formula} in {same}");
    }
    // A new first row belongs to the column at once.
    book.insert_rows(sheet, 1, 1).unwrap();
    put(&mut book, sheet, "B2", "10");
    put(&mut book, sheet, "C2", "=[@qtd]*2");
    assert_eq!(shown(&book), ["16", "36", "4", "2"]);
    assert_eq!(input(&book, "C2"), "=$B2*2");
    // Another header renames the column everywhere; two columns never have the same name.
    put(&mut book, sheet, "B1", "Quantity [kg]");
    assert_eq!(input(&book, "E1"), "=SUM(Vendas[Quantity '[kg']])");
    let saved = parts(&bytes_of(&book, false));
    let xml = part_text(&saved, "xl/worksheets/sheet1.xml");
    let own = "<f>Vendas[[#This Row],[Quantity '[kg']]]*2</f>";
    assert_eq!(xml.matches(own).count(), 3, "{xml}");
    let table = part_text(&saved, "xl/tables/table1.xml");
    assert!(table.contains("name=\"Quantity [kg]\"") && table.contains("ref=\"A1:C5\""));
    assert!(part_text(&saved, "xl/workbook.xml").contains("SUM(Vendas[Dobro])"));
    put(&mut book, sheet, "C1", "mês");
    assert_eq!(text(&book, "C1"), "mês2");
    book.undo().unwrap();
    book.undo().unwrap();
    assert_eq!(input(&book, "E1"), "=SUM(Vendas[Qtd])");
    assert_eq!(shown(&book), ["16", "36", "4", "2"]);
    // Copied formulas still name the column, and colors know its cells.
    let copied = book.copy(sheet, cells("E1"), None).unwrap();
    book.paste(sheet, cells("E3"), copied, None).unwrap();
    assert_eq!(
        (input(&book, "E3").as_str(), text(&book, "E3").as_str()),
        ("=SUM(Vendas[Qtd])", "16")
    );
    let found = book
        .references(sheet, 2, 4, "=SUM(Vendas[Qtd])+[@Qtd]".to_owned())
        .unwrap();
    assert_eq!((found.len(), found[0].range), (1, cells("B2:B5")));
    assert!(
        book.set_cell(sheet, 8, 8, "=SUM(Vendas[Nope])".to_owned())
            .is_err()
    );
    // Without the column or the table there is nothing to name.
    let other = book.add_sheet(None, None).unwrap();
    put(&mut book, other, "A1", "=SUM(Vendas[Qtd])");
    assert_eq!(cell(&book, other, "A1").text, "16");
    book.delete_columns(sheet, 1, 1).unwrap();
    assert_eq!(cell(&book, other, "A1").input, "=SUM(#REF!)");
    book.undo().unwrap();
    assert_eq!(cell(&book, other, "A1").text, "16");
    book.delete_sheet(sheet).unwrap();
    assert_eq!(cell(&book, other, "A1").text, "#REF!");
    again(&book);
    book.undo().unwrap();
    assert_eq!(cell(&book, other, "A1").text, "16");
}

#[test]
fn names_of_values_and_formulas_are_calculated() {
    let mut file = File::new();
    file.sheet(
        "<sheetData><row r=\"1\"><c r=\"A1\"><v>10</v></c><c r=\"B1\"><f>A1*Taxa</f></c>\
         <c r=\"C1\"><f>Total+1</f></c><c r=\"D1\"><f>SUM(Valores)</f></c></row>\
         <row r=\"2\"><c r=\"A2\"><v>20</v></c><c r=\"B2\"><f>A2*Taxa</f></c></row></sheetData>",
    );
    let data = file.bytes(
        "<definedNames><definedName name=\"Taxa\">0.5</definedName>\
         <definedName name=\"Total\">SUM('S1'!$A$1:$A$2)*Taxa</definedName>\
         <definedName name=\"Valores\">'S1'!$A$1:$A$2</definedName></definedNames>",
    );
    let mut book = opened(&data).unwrap();
    let sheet = first(&book);
    let shown = |book: &Workbook| ["B1", "B2", "C1", "D1"].map(|c| text(book, c));
    assert_eq!(shown(&book), ["5", "10", "16", "30"]);
    assert_eq!(input(&book, "B2"), "=A2*Taxa");
    put(&mut book, sheet, "E1", "=taxa*4+A1");
    put(&mut book, sheet, "E2", "=taxa*4+A2");
    assert_eq!(
        (text(&book, "E1"), text(&book, "E2")),
        ("12".into(), "22".into())
    );
    assert!(input(&book, "E2").eq_ignore_ascii_case("=taxa*4+A2"));
    put(&mut book, sheet, "A1", "30");
    assert_eq!(shown(&book), ["15", "10", "26", "50"]);
    book.insert_rows(sheet, 0, 1).unwrap();
    assert_eq!(
        (text(&book, "B2"), input(&book, "B2")),
        ("15".into(), "=A2*Taxa".into())
    );
    book.undo().unwrap();
    let xml = part_text(&parts(&bytes_of(&book, false)), "xl/worksheets/sheet1.xml");
    for formula in [
        "<f>A2*Taxa</f><v>10</v>",
        "<f>Total+1</f><v>26</v>",
        "<f>SUM(Valores)</f>",
    ] {
        assert!(xml.contains(formula), "{formula} in {xml}");
    }
    assert_eq!(shown(&again(&book)), ["15", "10", "26", "50"]);
}

#[test]
fn files_can_have_any_name() {
    let folder = std::env::temp_dir().join(format!("commahash books {}", std::process::id()));
    let path = folder.join("Relatório de março – 日本語 العربية.xlsx");
    let path = path.to_str().unwrap().to_owned();
    let mut book = blank();
    let sheet = first(&book);
    for text in ["first", "second"] {
        put(&mut book, sheet, "A1", text);
        crate::export::write_bytes_to_file(&path, &bytes_of(&book, false)).unwrap();
        let opened = Workbook::open(path.clone()).unwrap();
        assert_eq!(cell(&opened, first(&opened), "A1").text, text);
    }
    let missing = folder.join("missing.xlsx").to_str().unwrap().to_owned();
    assert!(Workbook::open(missing).is_err());
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn unusual_files_open() {
    // No styles, no strings, cells without addresses, dates as text, an error, an empty row.
    let book = opened(&simple(
        "<sheetData><row><c><v>1</v></c><c t=\"b\"><v>1</v></c><c t=\"e\"><v>#N/A</v></c></row>\
         <row r=\"3\"/><row r=\"4\"><c r=\"B4\"><f>A1+1</f></c><c r=\"D4\"><f t=\"shared\" ref=\"D4:D5\" \
         si=\"0\">A4&amp;\"!\"</f></c></row><row r=\"5\"><c r=\"D5\"><f t=\"shared\" si=\"0\"/></c>\
         <c r=\"E5\" t=\"inlineStr\"><is><r><t>a</t></r><r><t xml:space=\"preserve\"> b</t></r></is></c>\
         </row></sheetData>",
    ))
    .unwrap();
    let texts = ["A1", "B1", "C1", "B4", "D5", "E5"].map(|c| text(&book, c));
    assert_eq!(texts, ["1", "TRUE", "#N/A", "2", "!", "a b"]);
    assert_eq!(input(&book, "D5"), "=A5&\"!\"");
    // Prefixed names, as some programs write them.
    let mut file = File::new();
    file.sheets
        .push(("xl/worksheets/sheet1.xml".to_owned(), Rels::default()));
    file.part("xl/worksheets/sheet1.xml",
        "<x:worksheet xmlns:x=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">\
         <x:sheetData><x:row r=\"1\"><x:c r=\"A1\"><x:v>7</x:v></x:c><x:c r=\"B1\" t=\"s\"><x:v>0</x:v></x:c></x:row>\
         </x:sheetData></x:worksheet>");
    file.workbook.add("sharedStrings", "xl/sharedStrings.xml");
    file.part("xl/sharedStrings.xml",
        "<x:sst xmlns:x=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><x:si><x:r><x:rPr><x:b/>\
         </x:rPr><x:t xml:space=\"preserve\">a </x:t></x:r><x:r><x:t>b</x:t></x:r></x:si></x:sst>");
    let book = opened(&file.bytes("")).unwrap();
    assert_eq!(
        (text(&book, "A1"), text(&book, "B1")),
        ("7".into(), "a b".into())
    );
    let saved = part_text(&parts(&bytes_of(&book, false)), "xl/sharedStrings.xml");
    let item = "<si><r><rPr><b/></rPr><t xml:space=\"preserve\">a </t></r><r><t>b</t></r></si>";
    assert!(saved.contains(item), "{saved}");
}

#[test]
fn damaged_files_are_refused_with_a_sentence() {
    let good = rich_file();
    let mut cases: Vec<(&str, Vec<u8>)> = vec![
        ("nothing", Vec::new()),
        ("text", b"hello world, this is no workbook at all".to_vec()),
        ("half a file", good[..good.len() / 2].to_vec()),
        (
            "an old workbook",
            [
                &[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1][..],
                &[0; 600],
            ]
            .concat(),
        ),
        ("no sheets", File::new().bytes("")),
        (
            "row out of range",
            simple(
                "<sheetData><row r=\"9999999\"><c r=\"A9999999\"><v>1</v></c></row></sheetData>",
            ),
        ),
        (
            "column out of range",
            simple("<sheetData><row r=\"1\"><c r=\"ZZZZ1\"><v>1</v></c></row></sheetData>"),
        ),
        (
            "bad tags",
            simple("<sheetData><row r=\"1\"><c r=\"A1\"></row></sheetData>"),
        ),
        ("no end", simple("<sheetData><row r=\"1\"><c r=\"A1\"><v>1")),
        (
            "bad entity",
            simple(
                "<sheetData><row r=\"1\"><c r=\"A1\" t=\"str\"><v>&nope;</v></c></row></sheetData>",
            ),
        ),
        (
            "deep tags",
            simple(&format!(
                "<sheetData/>{}{}",
                "<a>".repeat(200_000),
                "</a>".repeat(200_000)
            )),
        ),
    ];
    let mut package = parts(&good);
    package.remove("xl/worksheets/sheet1.xml");
    cases.push(("a missing sheet", package.write().unwrap()));
    for (name, bytes) in cases {
        let Err(problem) = opened(&bytes) else {
            panic!("{name} opens");
        };
        assert!(
            problem.len() < 120 && !problem.contains("panick"),
            "{name}: {problem}"
        );
    }
    // Things that are only strange are mended.
    for (name, xml) in [
        ("formula nested deeply", format!(
            "<sheetData><row r=\"1\"><c r=\"A1\"><f>{}1{}</f><v>1</v></c></row></sheetData>",
            "(".repeat(20_000), ")".repeat(20_000))),
        ("merged cells without end", "<sheetData/><mergeCells><mergeCell ref=\"A1:XFD1048576\"/>\
            <mergeCell ref=\"B2:C3\"/></mergeCells>".to_owned()),
        ("styles that are not there", "<sheetData><row r=\"1\" s=\"99\" customFormat=\"1\"><c r=\"A1\" \
            s=\"77\"><v>1</v></c></row></sheetData>".to_owned()),
        ("strings that are not there", "<sheetData><row r=\"1\"><c r=\"A1\" t=\"s\"><v>5</v></c></row>\
            </sheetData>".to_owned()),
        ("rules for everything", "<sheetData><row r=\"1\"><c r=\"A1\"><v>1</v></c></row></sheetData>\
            <conditionalFormatting sqref=\"A1:XFD1048576\"><cfRule type=\"duplicateValues\" dxfId=\"5\" \
            priority=\"1\"/></conditionalFormatting>".to_owned()),
    ] {
        let mut book = opened(&simple(&xml)).unwrap_or_else(|e| panic!("{name}: {e}"));
        let sheet = first(&book);
        let _ = book.set_cell(sheet, 8, 3, "1".to_owned());
        book.window(sheet, 0, 50, 0, 20).unwrap();
        again(&book);
    }
}

#[test]
fn colors_follow_the_cells_of_other_sheets() {
    let mut file = File::new();
    file.sheet(
        "<sheetData><row r=\"1\"><c r=\"A1\"><v>1</v></c></row></sheetData>\
         <conditionalFormatting sqref=\"A1\"><cfRule type=\"expression\" dxfId=\"0\" priority=\"1\">\
         <formula>S2!$A$1&gt;0</formula></cfRule></conditionalFormatting>",
    );
    file.sheet("<sheetData><row r=\"1\"><c r=\"A1\"><v>5</v></c></row></sheetData>");
    file.workbook.add("styles", "xl/styles.xml");
    file.part(
        "xl/styles.xml",
        &format!(
            "<styleSheet {NS}><dxfs count=\"1\"><dxf><font><color rgb=\"FFFF0000\"/></font></dxf>\
             </dxfs></styleSheet>"
        ),
    );
    let mut book = opened(&file.bytes("")).unwrap();
    let (sheet, other) = (first(&book), book.sheets()[1].id);
    let red = |book: &Workbook| cell(book, sheet, "A1").color.as_deref() == Some("#FF0000");
    assert!(red(&book));
    book.insert_rows(other, 0, 1).unwrap();
    assert!(red(&book));
    put(&mut book, other, "A2", "-5");
    assert!(!red(&book));
}

#[test]
fn files_that_unpack_to_too_much_are_refused() {
    use std::io::Write as _;
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    let zeros = vec![b' '; 1 << 20];
    for part in 0..3 {
        zip.start_file(format!("xl/part{part}.xml"), options)
            .unwrap();
        for _ in 0..500 {
            zip.write_all(&zeros).unwrap();
        }
    }
    let bytes = zip.finish().unwrap().into_inner();
    assert!(bytes.len() < 4 << 20);
    let problem = opened(&bytes).err().unwrap();
    assert!(
        problem.contains("large") || problem.contains("much"),
        "{problem}"
    );
}

/// Numbers that look random and are the same every time.
struct Random(u64);

impl Random {
    fn below(&mut self, end: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        u32::try_from(self.0 % u64::from(end.max(1))).unwrap()
    }
}

#[test]
fn files_with_random_damage_never_bring_it_down() {
    let whole = parts(&bytes_of(&opened(&rich_file()).unwrap(), true));
    let everything = parts(&bytes_of(&full(), false));
    let mut random = Random(42);
    let mut opened_anyway = 0;
    for round in 0..160 {
        let source = if round % 2 == 0 { &whole } else { &everything };
        let mut package = source.clone();
        let names: Vec<String> = source.part_names();
        for _ in 0..=random.below(2) {
            let name = &names[random.below(count_of(names.len())) as usize];
            let mut data = package.part(name).unwrap().to_vec();
            let at = random.below(count_of(data.len())) as usize;
            let kind = package.content_type(name).map(str::to_owned);
            match random.below(5) {
                0 => data.truncate(at),
                1 => data[at] = b"<>\"&/0-9:A"[random.below(10) as usize],
                2 => {
                    let end = (at + random.below(60) as usize).min(data.len());
                    data.drain(at..end);
                }
                3 => {
                    // Another number in place of one that was there.
                    if let Some(digit) = data[at..].iter().position(u8::is_ascii_digit) {
                        let new =
                            ["-1", "999999999999", "0", "1e308", "NaN"][random.below(5) as usize];
                        data.splice(at + digit..=at + digit, new.bytes());
                    }
                }
                _ => {
                    let end = (at + random.below(200) as usize).min(data.len());
                    let copy = data[at..end].to_vec();
                    data.splice(at..at, copy);
                }
            }
            package.put(name, data, kind.as_deref());
        }
        let bytes = package.write().unwrap();
        let ran = std::panic::catch_unwind(|| {
            let Ok(mut book) = opened(&bytes) else {
                return false;
            };
            let sheet = first(&book);
            for sheet in book.sheets() {
                book.window(sheet.id, 0, 30, 0, 12).unwrap();
                for chart in book.charts(sheet.id).unwrap() {
                    book.chart_data(chart.id).unwrap();
                }
            }
            let _ = book.insert_rows(sheet, 1, 1);
            let _ = book.set_cell(sheet, 3, 3, "=SUM(A1:B9)".to_owned());
            opened(&bytes_of(&book, true)).unwrap();
            true
        });
        opened_anyway += usize::from(ran.unwrap_or_else(|_| panic!("round {round}")));
    }
    assert!(opened_anyway > 20, "{opened_anyway}");
}

#[test]
fn tables_of_text_become_workbooks() {
    let rows = [
        vec!["Código", "Data", "Valor", "Nota"],
        vec!["007", "2026-01-31", "1,234.5", "=1+1"],
        vec!["+351 912 345 678", "", "12%", "4111111111111111"],
        vec!["030 123 456", "01/02/2026", "3.141592653589793", "08:30"],
        vec!["", "11/02/2026", "0,125", "14:30"],
    ];
    let lines = rows.iter().map(|r| r.iter().copied());
    let engine = rows::from_rows("Folha/1", lines, DAY_FIRST).unwrap();
    let mut book = Workbook::started(engine, Original::blank().unwrap(), None);
    let sheet = first(&book);
    assert_eq!(book.sheets()[0].name, "Folha 1");
    let window = book.window(sheet, 0, 3, 0, 4).unwrap();
    assert_eq!(window.texts[1], ["007", "2026-01-31", "1,234.50", "=1+1"]);
    assert_eq!(window.texts[2][0], "+351 912 345 678");
    assert_eq!(window.texts[2][3], "4111111111111111");
    let kinds = ["A2", "B2", "C2", "D2", "C3"].map(|c| cell(&book, sheet, c).kind);
    use NativeCellKind::{Number, Text};
    assert_eq!(kinds, [Text, Number, Number, Text, Number]);
    // Dates and times may start with a zero, and a number may have many decimals.
    let kinds = ["A4", "B4", "C4", "D4", "B5", "C5", "D5"].map(|c| cell(&book, sheet, c).kind);
    assert_eq!(
        kinds,
        [Text, Number, Number, Number, Number, Number, Number]
    );
    assert_eq!(text(&book, "B4"), "01/02/2026");
    assert_eq!(input(&book, "C5"), "0.125");
    // A formula takes the format of the cells it names, also if the same one has another format.
    fill(&mut book, sheet, "E2", &[&["=C2+C2"], &["=C3+C3"]]);
    assert_eq!(["E2", "E3"].map(|c| text(&book, c)), ["2,469.00", "24%"]);
}

#[test]
fn a_sheet_prints_to_pages() {
    let mut book = full();
    let sheet = first(&book);
    let long = (0..200).map(|row| NativeCellInput {
        row: 20 + row,
        col: 1,
        input: format!("Linha número {row} – 5 €"),
    });
    book.set_cells(sheet, long.collect()).unwrap();
    put(&mut book, sheet, "B21", "Привет");
    let print = |landscape: bool, fit_width: bool| {
        let engine = book.engine.snapshot().into_engine(true).unwrap();
        let setup = pdf::Setup {
            landscape,
            fit_width,
            margin_mm: 15.0,
            grid: true,
        };
        pdf::print(&engine, 0, &setup).unwrap()
    };
    let upright = print(false, true);
    assert!(upright.bytes.starts_with(b"%PDF-1.4"));
    assert_eq!(upright.missing, 6);
    assert!((4..12).contains(&pages(&upright)), "{}", pages(&upright));
    let wide = print(true, true);
    assert!(pages(&wide) > pages(&upright));
    let box_text = b"/MediaBox [0 0 841.89 595.28]";
    assert!(wide.bytes.windows(box_text.len()).any(|w| w == box_text));
}

/// What is drawn on each page.
fn drawn(printed: &pdf::Printed) -> Vec<String> {
    let start = b"<< /Filter /FlateDecode /Length ";
    let found = printed.bytes.windows(start.len()).enumerate();
    let starts = found.filter(|(_, bytes)| bytes == start).map(|(at, _)| at);
    let pages = starts.map(|at| {
        let stream = printed.bytes[at..]
            .windows(7)
            .position(|bytes| bytes == b"stream\n");
        let mut out = String::new();
        std::io::Read::read_to_string(
            &mut flate2::read::ZlibDecoder::new(&printed.bytes[at + stream.unwrap() + 7..]),
            &mut out,
        )
        .unwrap();
        out
    });
    pages.collect()
}

#[test]
fn charts_are_printed_whole_beside_and_below_the_cells() {
    let mut book = blank();
    let sheet = first(&book);
    for (cell, text) in [
        ("A1", "Month"),
        ("B1", "Sales"),
        ("C1", "Cost"),
        ("A2", "Jan"),
        ("B2", "120"),
        ("C2", "80"),
        ("A3", "Feb"),
        ("B3", "-30"),
        ("C3", "70"),
        ("A4", "Mar"),
        ("B4", "200"),
        ("C4", ""),
    ] {
        put(&mut book, sheet, cell, text);
    }
    let kinds = [
        NativeChartKind::Column,
        NativeChartKind::Bar,
        NativeChartKind::Line,
        NativeChartKind::Area,
        NativeChartKind::Pie,
        NativeChartKind::Scatter,
    ];
    for (at, kind) in kinds.into_iter().enumerate() {
        let chart = NativeChartChange {
            kind: Some(kind),
            title: Some(format!("Chart {at}")),
            range: Some("A1:C4".to_owned()),
            row: Some(6 + 18 * at as u32),
            col: Some(1),
            stacked: Some(at % 2 == 1),
            ..NativeChartChange::default()
        };
        book.add_chart(sheet, chart).unwrap();
    }
    let engine = book.engine.snapshot().into_engine(true).unwrap();
    let setup = pdf::Setup {
        landscape: false,
        fit_width: true,
        margin_mm: 15.0,
        grid: false,
    };
    let printed = pdf::print(&engine, 0, &setup).unwrap();
    assert_eq!(printed.missing, 0);
    let drawn = drawn(&printed);
    assert_eq!(drawn.len(), pages(&printed));
    // Each is on one page only, with its names and numbers.
    for at in 0..kinds.len() {
        let title = format!("(Chart {at}) Tj");
        let on = drawn.iter().filter(|page| page.contains(&title)).count();
        assert_eq!(on, 1, "{title}");
    }
    let all = drawn.concat();
    for text in [
        "(Sales) Tj",
        "(Cost) Tj",
        "(Feb) Tj",
        "(200) Tj",
        "(62.5%) Tj",
    ] {
        assert!(all.contains(text), "{text}");
    }
}

fn pages(printed: &pdf::Printed) -> usize {
    let page = b"/Type /Page ";
    let all = printed.bytes.windows(page.len());
    all.filter(|bytes| bytes == page).count()
}

#[test]
fn print_areas_and_merged_cells_are_printed_whole() {
    let mut file = File::new();
    // The fonts of a PDF do not have these letters, so each one printed is counted.
    file.sheet(
        "<sheetData><row r=\"1\" hidden=\"1\"><c r=\"A1\" t=\"str\"><v>销</v></c></row><row r=\"2\"/>\
         <row r=\"9\"><c r=\"A9\" t=\"str\"><v>价</v></c></row><row r=\"200\"><c r=\"B200\"><v>1</v></c></row>\
         </sheetData><mergeCells><mergeCell ref=\"A1:A2\"/><mergeCell ref=\"A9:A200\"/></mergeCells>",
    );
    let areas = "<definedNames><definedName name=\"_xlnm.Print_Area\" localSheetId=\"0\">\
         'S1'!$A$1:$B$2,'S1'!$A$9:$B$200</definedName></definedNames>";
    let book = opened(&file.bytes(areas)).unwrap();
    let engine = book.engine.snapshot().into_engine(true).unwrap();
    let setup = pdf::Setup {
        landscape: false,
        fit_width: true,
        margin_mm: 15.0,
        grid: true,
    };
    let printed = pdf::print(&engine, 0, &setup).unwrap();
    assert!(pages(&printed) > 2, "{}", pages(&printed));
    assert_eq!(printed.missing, 2);
}

#[test]
fn charts_follow_their_cells() {
    let mut book = full();
    let sheet = first(&book);
    let id = book.charts(sheet).unwrap()[0].id;
    let data = book.chart_data(id).unwrap();
    assert_eq!(data.categories, ["Jan", "Feb", "Mar"]);
    assert_eq!(data.series[0].name, "Sales");
    assert_eq!(data.series[1].values, [Some(80.0), Some(70.0), Some(150.0)]);
    put(&mut book, sheet, "B2", "999");
    assert_eq!(
        book.chart_data(id).unwrap().series[0].values[0],
        Some(999.0)
    );
    book.insert_rows(sheet, 0, 1).unwrap();
    assert_eq!(book.charts(sheet).unwrap()[0].range, "'Vendas 2026'!A2:C5");
    assert_eq!(book.chart_data(id).unwrap(), {
        book.undo().unwrap();
        book.chart_data(id).unwrap()
    });
    book.update_chart(
        id,
        NativeChartChange {
            // More columns than rows: every row is a series.
            range: Some("A1:D3".to_owned()),
            title: Some("Por mês".to_owned()),
            ..NativeChartChange::default()
        },
    )
    .unwrap();
    let data = book.chart_data(id).unwrap();
    assert_eq!(data.categories, ["Sales", "Cost", "Profit"]);
    assert_eq!(data.series.len(), 2);
    // Moving and renaming a chart of a file leaves its look alone.
    let mut file = again(&book);
    let chart = file.charts(sheet).unwrap().remove(0);
    let move_it = NativeChartChange {
        row: Some(30),
        title: Some("Outro".to_owned()),
        ..NativeChartChange::default()
    };
    file.update_chart(chart.id, move_it).unwrap();
    let moved = again(&file);
    let moved = moved.charts(sheet).unwrap();
    assert!(
        moved.iter().any(|c| c.title == "Outro" && c.row == 30),
        "{moved:?}"
    );
    // Every shape has its own number, also when a chart takes the place of one of the file.
    file.delete_chart(chart.id).unwrap();
    let another = NativeChartChange {
        range: Some("A1:B4".to_owned()),
        ..NativeChartChange::default()
    };
    file.add_chart(sheet, another).unwrap();
    let drawing = part_text(&parts(&bytes_of(&file, false)), "xl/drawings/drawing1.xml");
    let numbers = drawing.split("cNvPr id=\"").skip(1);
    let numbers: Vec<_> = numbers.map(|rest| rest.split('"').next()).collect();
    let different: BTreeSet<_> = numbers.iter().collect();
    assert!(
        numbers.len() > 1 && different.len() == numbers.len(),
        "{numbers:?}"
    );
    let bad = NativeChartChange {
        range: Some("nonsense".to_owned()),
        ..NativeChartChange::default()
    };
    assert!(file.add_chart(sheet, bad).is_err());
}

// --- By hand --------------------------------------------------------------------------------

/// Writes workbooks for other programs to read, into the directory `COMMAHASH_OUT`. If that has
/// files named `in-*.xlsx`, they are opened, changed a little and saved as `out-*.xlsx`.
#[test]
#[ignore = "manual: COMMAHASH_OUT=dir cargo gc test --lib writes_files -- --ignored"]
fn writes_files_for_other_programs() {
    let dir = std::path::PathBuf::from(std::env::var("COMMAHASH_OUT").unwrap());
    let write = |name: &str, bytes: &[u8]| std::fs::write(dir.join(name), bytes).unwrap();
    let book = full();
    write("full.xlsx", &bytes_of(&book, false));
    write("full-twice.xlsx", &bytes_of(&again(&book), false));
    write("blank.xlsx", &bytes_of(&blank(), false));
    let mut spills = blank();
    let sheet = first(&spills);
    fill(
        &mut spills,
        sheet,
        "A1",
        &[&["3", "=SORT(A1:A3)"], &["1"], &["2"], &["=SUM(B1#)"]],
    );
    write("spills.xlsx", &bytes_of(&spills, false));
    let engine = book.engine.snapshot().into_engine(true).unwrap();
    let setup = pdf::Setup {
        landscape: true,
        fit_width: true,
        margin_mm: 15.0,
        grid: true,
    };
    write("full.pdf", &pdf::print(&engine, 0, &setup).unwrap().bytes);
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let Some(rest) = name.strip_prefix("in-") else {
            continue;
        };
        let macros = has_extension(&name, "xlsm");
        let mut book = match opened(&std::fs::read(&path).unwrap()) {
            Ok(book) => book,
            Err(problem) => {
                println!("{name}: {problem}");
                continue;
            }
        };
        println!(
            "{name}: losses {:?}, unseen {:?}",
            book.losses(Some(name.clone())),
            book.unseen()
        );
        write(&format!("same-{rest}"), &bytes_of(&book, macros));
        let sheet = first(&book);
        book.insert_rows(sheet, 1, 1).unwrap();
        put(&mut book, sheet, "J2", "=1+1");
        write(&format!("out-{rest}"), &bytes_of(&book, macros));
    }
}

#[test]
#[ignore = "manual: cargo gc test --release --lib times_of -- --ignored --nocapture"]
fn times_of_a_large_sheet() {
    fn timed<R>(name: &str, work: impl FnOnce() -> R) -> R {
        let start = Instant::now();
        let result = work();
        println!("{name}: {:.1} ms", start.elapsed().as_secs_f64() * 1000.0);
        result
    }
    let rows: Vec<Vec<String>> = (0..100_000)
        .map(|row| {
            (0..9)
                .map(|col| match col {
                    0 => format!("Name {}", row % 5000),
                    1 => "2026-01-31".to_owned(),
                    _ => format!("{}.5", (row * col) % 9973),
                })
                .collect()
        })
        .collect();
    let mut book = timed("make from 100k x 9 rows", || {
        let lines = rows.iter().map(|r| r.iter().map(String::as_str));
        let engine = rows::from_rows("Data", lines, Conventions::default()).unwrap();
        Workbook::started(engine, Original::blank().unwrap(), None)
    });
    let sheet = first(&book);
    timed("enter one formula", || {
        put(&mut book, sheet, "J1", "=C1+D1")
    });
    timed("fill it down 100k rows", || {
        book.fill_down(sheet, cells("J1:J100000")).unwrap()
    });
    timed("enter a number", || put(&mut book, sheet, "C5", "12"));
    timed("window of 60 x 20", || {
        book.window(sheet, 50_000, 60, 0, 20).unwrap()
    });
    timed("window of 60 x 20 again", || {
        book.window(sheet, 99_000, 60, 0, 20).unwrap()
    });
    timed("summary of whole columns", || {
        book.summary(sheet, cells("A:J")).unwrap()
    });
    timed("find", || book.find("9999".to_owned(), None).unwrap());
    timed("sort by a column", || {
        book.sort_range(sheet, cells("A:J"), 2, true, false)
            .unwrap()
    });
    timed("insert a row", || book.insert_rows(sheet, 10, 1).unwrap());
    timed("undo that", || book.undo().unwrap());
    timed("bold column", || {
        book.set_style(sheet, cells("A:A"), "font.b".to_owned(), "true".to_owned())
            .unwrap();
    });
    let state = timed("take the state for saving", || book.engine.snapshot());
    let bytes = timed("save", || {
        let engine = state.into_engine(false).unwrap();
        save::write(&engine, &book.original, false, None).unwrap()
    });
    println!("file: {} KB", bytes.len() / 1024);
    let opened = timed("open", || opened(&bytes).unwrap());
    assert_eq!(
        cell(&opened, sheet, "J99999").input,
        cell(&book, sheet, "J99999").input
    );
    let setup = pdf::Setup {
        landscape: false,
        fit_width: true,
        margin_mm: 15.0,
        grid: false,
    };
    let printed = timed("print", || pdf::print(&book.engine, 0, &setup).unwrap());
    println!("pdf: {} KB", printed.bytes.len() / 1024);
}
