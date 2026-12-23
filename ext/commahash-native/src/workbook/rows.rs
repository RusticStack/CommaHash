//! Workbooks from tables of text, and sheets as such tables.

use std::collections::HashMap;

use ironcalc_base::types::Cell;

use super::engine::{Engine, to_i32};
use super::input::{self, Typed};
use super::refs::{LAST_COL, LAST_ROW};
use super::value::{self, Value};

/// Whether a text of digits is a name and not an amount: a postal code, a phone number, the number
/// of a card. As a number it would lose digits.
fn is_code(text: &str) -> bool {
    let digits = text.bytes().filter(u8::is_ascii_digit).count();
    let leading_zero = text.starts_with('0') && text[1..].starts_with(|c: char| c.is_ascii_digit());
    let numeric = !text.contains(|c: char| c.is_alphabetic());
    numeric && (leading_zero || text.starts_with('+') || digits > 15)
}

/// A workbook with one sheet that holds these rows. Numbers and dates become values; everything
/// else, formulas too, stays the text it is.
pub(super) fn from_rows<'a, R>(
    name: &str,
    rows: impl Iterator<Item = R>,
    day_first: bool,
) -> Result<Engine, String>
where
    R: Iterator<Item = &'a str>,
{
    let mut engine = Engine::blank()?;
    engine.day_first = day_first;
    let name = free_of_signs(name);
    if !name.is_empty() {
        engine.sheet_mut(0).name = name;
    }
    let mut formats: HashMap<String, i32> = HashMap::new();
    for (at, row) in rows.enumerate() {
        let row_number = to_i32(at).saturating_add(1);
        if row_number > LAST_ROW {
            return Err("there are more rows than a sheet can hold".to_owned());
        }
        let mut cells = Vec::new();
        for (at, text) in row.enumerate() {
            let col = to_i32(at).saturating_add(1);
            if col > LAST_COL {
                return Err("there are more columns than a sheet can hold".to_owned());
            }
            if text.is_empty() {
                continue;
            }
            let typed = if is_code(text) || text.starts_with(['=', '\'']) {
                Typed::Empty
            } else {
                input::read(text, day_first)
            };
            let cell = match typed {
                Typed::Number { value, format, .. } => {
                    let look = match format {
                        Some(format) => match formats.get(&format) {
                            Some(&look) => look,
                            None => {
                                let look = engine.restyle(0, |s| s.num_fmt.clone_from(&format));
                                formats.insert(format, look);
                                look
                            }
                        },
                        None => 0,
                    };
                    Cell::NumberCell { v: value, s: look }
                }
                Typed::Bool(v) => Cell::BooleanCell { v, s: 0 },
                _ => {
                    let short: String;
                    let text = if text.len() > super::engine::MAX_TEXT {
                        short = text.chars().take(super::engine::MAX_TEXT).collect();
                        &short
                    } else {
                        text
                    };
                    engine.text_cell(text, 0)
                }
            };
            cells.push((col, cell));
        }
        if !cells.is_empty() {
            engine.sheet_mut(0).sheet_data.set_row(row_number, cells);
        }
    }
    engine.refresh()?;
    Ok(engine)
}

/// A name without the characters names of sheets cannot have.
fn free_of_signs(name: &str) -> String {
    let signs = ['[', ']', ':', '*', '?', '/', '\\'];
    let clean = name.replace(signs, " ");
    let clean = clean.trim().trim_matches('\'');
    let short: String = clean.chars().take(31).collect();
    short.trim().trim_end_matches('\'').to_owned()
}

/// The cells of a row with something in them: their columns, and what they show.
type Line = Vec<(i32, String)>;

/// The rows of a sheet that have something in them, in their order. Cells are as they are shown, plain numbers with
/// all their digits.
fn lines_of(engine: &Engine, index: usize) -> Vec<(i32, Line)> {
    let sheet = engine.sheet(index);
    let strings = &engine.model.workbook.shared_strings;
    let mut formats: HashMap<i32, String> = HashMap::new();
    let mut lines: Vec<(i32, Line)> = Vec::new();
    for (row, col, cell) in sheet.sheet_data.cells() {
        let value = value::value_of(&cell, strings);
        if value == Value::Empty {
            continue;
        }
        let look = cell.get_style();
        let format = formats
            .entry(look)
            .or_insert_with(|| engine.style(look).num_fmt);
        let text = match value {
            Value::Number(number) if format.eq_ignore_ascii_case("general") => {
                value::plain_number(number)
            }
            ref value => value::show(value, format),
        };
        match lines.last_mut() {
            Some((at, line)) if *at == row => line.push((col, text)),
            _ => lines.push((row, vec![(col, text)])),
        }
    }
    lines.sort_by_key(|(row, _)| *row);
    for (_, line) in &mut lines {
        line.sort_by_key(|(col, _)| *col);
    }
    lines
}

/// The rows of the sheets that show, in the order of the sheets: the sheet, the row and its cells.
fn all_lines(engine: &Engine) -> impl Iterator<Item = (usize, i32, Line)> + '_ {
    let sheets = engine.sheets().iter().enumerate();
    sheets
        .filter(|(_, sheet)| Engine::is_visible(sheet))
        .flat_map(|(index, _)| {
            let lines = lines_of(engine, index);
            lines.into_iter().map(move |(row, line)| (index, row, line))
        })
}

/// A workbook as text: a line for each row with something in it, its cells with tabs between.
pub(super) fn to_text(engine: &Engine) -> String {
    let mut out = String::new();
    for (_, _, line) in all_lines(engine) {
        for (i, (_, text)) in line.iter().enumerate() {
            if i > 0 {
                out.push('\t');
            }
            // A line stays one line.
            out.extend(text.chars().map(|c| if c.is_control() { ' ' } else { c }));
        }
        out.push('\n');
    }
    out
}

/// The sheet and the cell of a line of [`to_text`], from 1: the first cell with that text, else the first one.
pub(super) fn place_of_line(engine: &Engine, line: usize, text: &str) -> Option<(usize, i32, i32)> {
    let (index, row, cells) = all_lines(engine).nth(line.checked_sub(1)?)?;
    let wanted = text.to_lowercase();
    let found = cells.iter().find(|(_, shown)| shown.to_lowercase().contains(&wanted));
    let (col, _) = found.or_else(|| cells.first())?;
    Some((index, row, *col))
}

/// A sheet as lines of CSV.
pub(super) fn to_csv(engine: &Engine, index: usize, delimiter: u8) -> String {
    let lines = lines_of(engine, index);
    let last_col = lines.iter().filter_map(|(_, line)| Some(line.last()?.0)).max().unwrap_or(0);
    let mut out = String::new();
    let mut next_row = 1;
    let separator = char::from(delimiter);
    for (row, line) in lines {
        while next_row < row {
            (1..last_col).for_each(|_| out.push(separator));
            out.push('\n');
            next_row += 1;
        }
        let mut next_col = 1;
        for (col, text) in line {
            while next_col < col {
                out.push(separator);
                next_col += 1;
            }
            crate::csv::push_escaped_csv_cell(&mut out, &text, delimiter);
        }
        while next_col < last_col {
            out.push(separator);
            next_col += 1;
        }
        out.push('\n');
        next_row += 1;
    }
    out
}
