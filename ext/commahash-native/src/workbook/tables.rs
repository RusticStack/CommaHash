//! Names of table columns in formulas, such as `Sales[Amount]`. The model turns them into plain cells
//! when it reads a formula; here they are kept, so that a formula still means the column when the
//! table grows, and is written to the file as it was.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use ironcalc_base::types::{Cell, Table};

use super::engine::{Engine, table_of, to_i32};
use super::extras::{Extras, Name};
use super::ops::{Formulas, set_formula};
use super::refs::{self, Host, Rect, Stored};
use super::value;
use super::xml::Element;

pub(super) type Tables = HashMap<String, Table>;

/// The rows of a table a reference means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rows {
    All,
    Data,
    Headers,
    Totals,
    This,
}

impl Rows {
    fn read(text: &str) -> Option<Self> {
        Some(match text.to_ascii_lowercase().as_str() {
            "#all" => Self::All,
            "#data" => Self::Data,
            "#headers" => Self::Headers,
            "#totals" => Self::Totals,
            "#this row" => Self::This,
            _ => return None,
        })
    }

    fn name(self) -> &'static str {
        match self {
            Self::All => "#All",
            Self::Data => "#Data",
            Self::Headers => "#Headers",
            Self::Totals => "#Totals",
            Self::This => "#This Row",
        }
    }
}

/// A reference to a table found in a formula, as byte positions in it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct TableRef {
    pub(super) start: usize,
    pub(super) end: usize,
    /// The name of the table, or nothing for the one the formula is in.
    table: Option<String>,
    rows: Option<Rows>,
    /// The first and the last column.
    columns: Option<(String, String)>,
}

/// What a reference to a table means.
struct Target<'a> {
    table: &'a Table,
    /// The first and last column, counted from zero.
    columns: Option<(usize, usize)>,
}

/// Finds the references to tables in a formula. `known` tells the names of tables, which can stand
/// alone.
fn scan(formula: &str, known: &dyn Fn(&str) -> bool) -> Vec<TableRef> {
    let text = formula.as_bytes();
    let mut found = Vec::new();
    let mut i = 0;
    while i < text.len() {
        let start = i;
        match text[i] {
            b'"' | b'\'' => {
                i = refs::skip_quoted(text, i);
                continue;
            }
            b'[' => {}
            b if refs::is_word(b) => {
                while i < text.len() && refs::is_word(text[i]) {
                    i += 1;
                }
            }
            _ => {
                i += 1;
                continue;
            }
        }
        let word = &formula[start..i];
        // Behind a `!` it is something of another file.
        let elsewhere = start > 0 && text[start - 1] == b'!';
        if text.get(i) != Some(&b'[') {
            let alone = !matches!(text.get(i), Some(b'(' | b'!' | b':'));
            if alone && !elsewhere && known(word) {
                found.push(TableRef {
                    start,
                    end: i,
                    table: Some(word.to_owned()),
                    rows: None,
                    columns: None,
                });
            }
            continue;
        }
        let end = refs::skip_brackets(text, i);
        let inner = formula.get(i + 1..end - 1).unwrap_or_default();
        let read = (!elsewhere && !is_offset(word)).then(|| read_inner(inner));
        if let Some((rows, columns)) = read.flatten()
            && (!word.is_empty() || inner.trim_start().starts_with('@'))
        {
            found.push(TableRef {
                start,
                end,
                table: (!word.is_empty()).then(|| word.to_owned()),
                rows,
                columns,
            });
        }
        i = end;
    }
    found
}

/// Whether a word before a bracket is a part of `R[1]C[2]`, the form formulas are stored in.
fn is_offset(word: &str) -> bool {
    let rest = word.strip_prefix(['R', 'r']).unwrap_or(word);
    let rest = rest.trim_start_matches(|c: char| c.is_ascii_digit());
    matches!(rest, "" | "C" | "c") && !word.is_empty()
}

type Inner = (Option<Rows>, Option<(String, String)>);

/// Reads what is between the brackets.
fn read_inner(inner: &str) -> Option<Inner> {
    let inner = inner.trim();
    if inner.is_empty() {
        return Some((None, None));
    }
    if let Some(rest) = inner.strip_prefix('@') {
        return Some((Some(Rows::This), read_columns(rest)?));
    }
    if inner.starts_with('#') {
        return Some((Some(Rows::read(inner)?), None));
    }
    if !inner.starts_with('[') {
        let name = plain_name(inner);
        return Some((None, Some((name.clone(), name))));
    }
    let end = refs::skip_brackets(inner.as_bytes(), 0);
    let first = inner.get(1..end - 1)?;
    if !first.starts_with('#') {
        return Some((None, read_columns(inner)?));
    }
    let rows = Rows::read(first)?;
    let rest = inner[end..].trim_start();
    if rest.is_empty() {
        return Some((Some(rows), None));
    }
    let rest = rest.strip_prefix(',')?.trim_start();
    // Two kinds of rows at once are not known here.
    (!rest.starts_with("[#")).then_some(())?;
    Some((Some(rows), read_columns(rest)?))
}

/// Reads `Column`, `[Column]` or `[First]:[Last]`, or nothing at all.
fn read_columns(text: &str) -> Option<Option<(String, String)>> {
    let text = text.trim();
    if text.is_empty() {
        return Some(None);
    }
    if !text.starts_with('[') {
        let name = plain_name(text);
        return Some(Some((name.clone(), name)));
    }
    let end = refs::skip_brackets(text.as_bytes(), 0);
    let first = plain_name(text.get(1..end - 1)?);
    let rest = text[end..].trim();
    if rest.is_empty() {
        return Some(Some((first.clone(), first)));
    }
    let rest = rest.strip_prefix(':')?.trim();
    let end = refs::skip_brackets(rest.as_bytes(), 0);
    (rest.starts_with('[') && end == rest.len()).then_some(())?;
    Some(Some((first, plain_name(rest.get(1..end - 1)?))))
}

/// The name of a column without the marks before special characters.
fn plain_name(text: &str) -> String {
    let mut name = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        name.push(if c == '\'' {
            chars.next().unwrap_or(c)
        } else {
            c
        });
    }
    name
}

fn marked_name(name: &str) -> String {
    let mut text = String::with_capacity(name.len());
    for c in name.chars() {
        if matches!(c, '[' | ']' | '#' | '\'' | '@') {
            text.push('\'');
        }
        text.push(c);
    }
    text
}

fn same_name(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b) || a.to_lowercase() == b.to_lowercase()
}

/// The name of a column as formulas and cells have it. The file writes line breaks as codes.
pub(super) fn shown_column(name: &str) -> String {
    name.replace("_x000a_", "\n").replace("_x000A_", "\n")
}

impl TableRef {
    fn target<'a>(&self, tables: &'a Tables, host: Host<'_>) -> Option<Target<'a>> {
        let table = match &self.table {
            Some(name) => tables
                .get(name)
                .or_else(|| tables.values().find(|t| same_name(&t.name, name))),
            None => tables.values().find(|t| {
                let rect = refs::parse_range(&t.reference);
                refs::same_sheet(&t.sheet_name, host.sheet)
                    && rect.is_some_and(|r| r.contains(host.row, host.col))
            }),
        }?;
        let place = |name: &str| table.columns.iter().position(|c| same_name(&c.name, name));
        let columns = match &self.columns {
            Some((first, last)) => Some((place(first)?, place(last)?)),
            None => None,
        };
        Some(Target { table, columns })
    }

    /// The cells it means now.
    fn cells(&self, target: &Target<'_>, row: i32) -> Option<Rect> {
        let table = target.table;
        let all = refs::parse_range(&table.reference)?;
        let count = |n: u32| i32::try_from(n).unwrap_or(0);
        let data = Rect {
            r1: all.r1 + count(table.header_row_count),
            r2: all.r2 - count(table.totals_row_count),
            ..all
        };
        let rows = match self.rows.unwrap_or(Rows::Data) {
            Rows::All => (all.r1, all.r2),
            Rows::Data => (data.r1, data.r2),
            Rows::Headers => (all.r1, data.r1 - 1),
            Rows::Totals => (data.r2 + 1, all.r2),
            Rows::This => (row, row),
        };
        let (first, last) = match target.columns {
            Some((a, b)) => (to_i32(a.min(b)), to_i32(a.max(b))),
            None => (0, all.cols() - 1),
        };
        (rows.0 <= rows.1).then_some(Rect {
            r1: rows.0,
            r2: rows.1,
            c1: all.c1 + first,
            c2: all.c1 + last,
        })
    }

    /// The reference in the form of files, with the names as the table has them.
    fn text(&self, target: &Target<'_>) -> String {
        let names = target.columns.map(|(first, last)| {
            let name = |at: usize| target.table.columns[at].name.clone();
            (name(first), name(last))
        });
        written(&target.table.name, self.rows, names.as_ref())
    }
}

fn written(table: &str, rows: Option<Rows>, columns: Option<&(String, String)>) -> String {
    let columns = columns.map(|(first, last)| {
        let first = marked_name(first);
        let last = marked_name(last);
        (first == last, format!("[{first}]"), format!("[{last}]"))
    });
    match (rows, columns) {
        (rows, None) => format!("{table}[{}]", rows.unwrap_or(Rows::Data).name()),
        (None, Some((true, column, _))) => format!("{table}{column}"),
        (None, Some((false, first, last))) => format!("{table}[{first}:{last}]"),
        (Some(rows), Some((true, column, _))) => format!("{table}[[{}],{column}]", rows.name()),
        (Some(rows), Some((false, first, last))) => {
            format!("{table}[[{}],{first}:{last}]", rows.name())
        }
    }
}

/// Gives the references to tables in a formula the names the tables have, and turns those that
/// mean the row of the formula into cells, `$B7`, which do the same when they are copied. Fails if
/// there is no such table or column.
pub(super) fn prepare<'a>(
    formula: &'a str,
    tables: &Tables,
    host: Host<'_>,
) -> Result<Cow<'a, str>, String> {
    if tables.is_empty() && !formula.contains('[') {
        return Ok(Cow::Borrowed(formula));
    }
    let known = |name: &str| tables.values().any(|t| same_name(&t.name, name));
    let found = scan(formula, &known);
    if found.is_empty() {
        return Ok(Cow::Borrowed(formula));
    }
    let mut out = String::new();
    let mut done = 0;
    for r in found {
        let target = r.target(tables, host).ok_or_else(|| {
            let name = &formula[r.start..r.end];
            format!("there is no table with a column like {name}")
        })?;
        out.push_str(&formula[done..r.start]);
        done = r.end;
        if r.rows == Some(Rows::This) {
            let cells = r.cells(&target, host.row).ok_or("this table is empty")?;
            if !refs::same_sheet(&target.table.sheet_name, host.sheet) {
                out.push_str(&refs::quote_sheet(&target.table.sheet_name));
                out.push('!');
            }
            let corner = |col: i32| format!("${}{}", refs::col_name(col), cells.r1);
            out.push_str(&corner(cells.c1));
            if cells.c1 != cells.c2 {
                out.push(':');
                out.push_str(&corner(cells.c2));
            }
        } else {
            out.push_str(&r.text(&target));
        }
    }
    out.push_str(&formula[done..]);
    Ok(Cow::Owned(out))
}

/// A formula with plain cells in place of the references to tables, or `None` if one of them means
/// nothing.
pub(super) fn flatten(formula: &str, tables: &Tables) -> Option<String> {
    let host = Host {
        sheet: "",
        row: 1,
        col: 1,
    };
    let mut out = String::new();
    let mut done = 0;
    for (r, (sheet, cells)) in cells_of(formula, tables, host) {
        out.push_str(&formula[done..r.start]);
        out.push_str(&refs::quote_sheet(&sheet));
        out.push('!');
        out.push_str(&cells.to_absolute());
        done = r.end;
    }
    out.push_str(&formula[done..]);
    (!out.contains('[')).then_some(out)
}

/// The references to tables in a formula with the sheet and the cells they mean.
pub(super) fn cells_of(
    formula: &str,
    tables: &Tables,
    host: Host<'_>,
) -> Vec<(TableRef, (String, Rect))> {
    let known = |name: &str| tables.values().any(|t| same_name(&t.name, name));
    let found = scan(formula, &known).into_iter();
    let found = found.filter_map(|r| {
        let target = r.target(tables, host)?;
        let cells = r.cells(&target, host.row)?;
        let sheet = target.table.sheet_name.clone();
        Some((r, (sheet, cells)))
    });
    found.collect()
}

/// The references of a formula in their order: `None` for cells, the text for tables. `cells` are the
/// positions of the plain ones.
fn in_order(formula: &str, cells: &[(usize, usize)]) -> Option<Vec<Option<String>>> {
    let tables = scan(formula, &|_| false);
    if tables.is_empty() {
        return None;
    }
    let mut all: Vec<(usize, Option<String>)> = cells.iter().map(|c| (c.0, None)).collect();
    all.extend(
        tables
            .iter()
            .map(|t| (t.start, Some(formula[t.start..t.end].to_owned()))),
    );
    all.sort_by_key(|(start, _)| *start);
    Some(all.into_iter().map(|(_, text)| text).collect())
}

/// Puts names of tables back in a formula the model wrote with plain cells at `places`.
fn put_back(plain: &str, places: &[(usize, usize)], names: &[Option<String>]) -> Option<String> {
    if places.len() != names.len() {
        return None;
    }
    let mut out = String::new();
    let mut done = 0;
    for ((start, end), name) in places.iter().zip(names) {
        if let Some(name) = name {
            out.push_str(&plain[done..*start]);
            out.push_str(name);
            done = *end;
        }
    }
    out.push_str(&plain[done..]);
    Some(out)
}

fn places_in(formula: &str) -> Vec<(usize, usize)> {
    let refs = refs::find_refs(formula).into_iter();
    refs.map(|r| (r.start, r.end)).collect()
}

/// The stored form of a formula with its names of tables. `plain` is what the model made of the
/// prepared formula.
pub(super) fn keep_names(plain: String, prepared: &str) -> String {
    let Some(names) = in_order(prepared, &places_in(prepared)) else {
        return plain;
    };
    put_back(&plain, &Stored::parse(&plain).places(), &names).unwrap_or(plain)
}

/// A formula for the file with its names of tables. `plain` is what the model wrote for `stored`.
pub(super) fn write_names(plain: String, stored: &str) -> String {
    let Some(names) = in_order(stored, &Stored::parse(stored).places()) else {
        return plain;
    };
    put_back(&plain, &places_in(&plain), &names).unwrap_or(plain)
}

/// Whether a formula in stored form names a table.
pub(super) fn names_tables(stored: &str) -> bool {
    !scan(stored, &|_| false).is_empty()
}

// --- What the model reads -------------------------------------------------------------------

/// Names that stand for a value or a formula and not for cells, by the name in small letters. The
/// model only knows names of cells, so the formula is put in their place when it reads them.
#[derive(Debug, Default)]
pub(super) struct Shorthands(HashMap<String, Vec<(Option<u32>, String)>>);

impl Shorthands {
    pub(super) fn of(names: &[Name], tables: &Tables) -> Self {
        let mut found: HashMap<String, Vec<(Option<u32>, String)>> = HashMap::new();
        for name in names.iter().filter(|n| !n.name.starts_with('_')) {
            let Some(formula) = flatten(&name.formula, tables) else {
                continue;
            };
            let formula = formula.trim().trim_start_matches('=');
            let refs = refs::find_refs(formula);
            let cells = refs.len() == 1 && (refs[0].start, refs[0].end) == (0, formula.len());
            let lambda = formula.to_uppercase().contains("LAMBDA(");
            if cells || lambda || formula.is_empty() || refs.iter().any(|r| r.foreign) {
                continue;
            }
            // Cells that are not fixed are counted from A1 in names.
            let stored = refs::to_stored(formula, 1, 1);
            let scopes = found.entry(name.name.to_lowercase()).or_default();
            scopes.push((name.sheet, stored));
        }
        Self(found)
    }

    fn get(&self, word: &str, sheet: u32) -> Option<&str> {
        if self.0.is_empty() {
            return None;
        }
        let scopes = self.0.get(&word.to_lowercase())?;
        let own = scopes.iter().find(|(scope, _)| *scope == Some(sheet));
        let found = own.or_else(|| scopes.iter().find(|(scope, _)| scope.is_none()));
        found.map(|(_, text)| text.as_str())
    }

    /// Whether a formula on this sheet uses one of them.
    pub(super) fn are_in(&self, formula: &str, sheet: u32) -> bool {
        !self.0.is_empty()
            && words(formula).any(|(start, end)| self.get(&formula[start..end], sheet).is_some())
    }

    fn expand(&self, stored: &str, sheet: u32, depth: u32) -> Option<String> {
        if self.0.is_empty() || depth > 8 {
            return None;
        }
        // Variables of these functions can have the same names.
        let upper = stored.to_uppercase();
        let variables = upper.contains("LET(") || upper.contains("LAMBDA(");
        let mut out = String::new();
        let mut done = 0;
        for (start, end) in words(stored) {
            let word = &stored[start..end];
            let Some(text) = self.get(word, sheet) else {
                continue;
            };
            let variable = |(s, e): (usize, usize)| {
                stored[s..e].eq_ignore_ascii_case(word) && stored[e..].trim_start().starts_with(',')
            };
            if variables && words(stored).any(variable) {
                continue;
            }
            out.push_str(&stored[done..start]);
            out.push('(');
            match self.expand(text, sheet, depth + 1) {
                Some(inner) => out.push_str(&inner),
                None => out.push_str(text),
            }
            out.push(')');
            done = end;
            if out.len() > 32_768 {
                return None;
            }
        }
        out.push_str(&stored[done..]);
        (done > 0).then_some(out)
    }
}

/// The words of a formula that can be names: not functions, sheets or tables.
fn words(formula: &str) -> impl Iterator<Item = (usize, usize)> {
    let text = formula.as_bytes();
    let mut i = 0;
    std::iter::from_fn(move || {
        while i < text.len() {
            let start = i;
            match text[i] {
                b'"' | b'\'' => i = refs::skip_quoted(text, i),
                b'[' => i = refs::skip_brackets(text, i),
                b if refs::is_word(b) => {
                    while i < text.len() && refs::is_word(text[i]) {
                        i += 1;
                    }
                    let other = matches!(text.get(i), Some(b'(' | b'!' | b'['));
                    let elsewhere = start > 0 && text[start - 1] == b'!';
                    if !other && !elsewhere && !text[start].is_ascii_digit() {
                        return Some((start, i));
                    }
                }
                _ => i += 1,
            }
        }
        None
    })
}

/// A stored formula as the model can read it, with cells in place of tables and formulas in place of
/// their names, or `None` if it has neither.
pub(super) fn plain_stored(
    stored: &str,
    tables: &Tables,
    names: &Shorthands,
    sheet: u32,
) -> Option<String> {
    let host = Host {
        sheet: "",
        row: 1,
        col: 1,
    };
    let mut out = String::new();
    let mut done = 0;
    if stored.contains('[') && !tables.is_empty() {
        for r in scan(stored, &|_| false) {
            let target = r.target(tables, host);
            let cells = target.and_then(|t| Some((r.cells(&t, 1)?, &t.table.sheet_name)));
            out.push_str(&stored[done..r.start]);
            match cells {
                Some((cells, sheet)) => {
                    let name = refs::quote_sheet(sheet);
                    let Rect { r1, c1, r2, c2 } = cells;
                    out.push_str(&format!("{name}!R{r1}C{c1}:R{r2}C{c2}"));
                }
                None => out.push_str("#REF!"),
            }
            done = r.end;
        }
    }
    let named = done > 0;
    if named {
        out.push_str(&stored[done..]);
    }
    let text = if named { &out } else { stored };
    names
        .expand(text, sheet, 0)
        .or(named.then_some(out.clone()))
}

// --- Following changes ----------------------------------------------------------------------

/// The names of a table and of its columns by their numbers.
#[derive(PartialEq)]
struct Names {
    table: String,
    columns: Vec<(String, String)>,
}

fn names_by_part(extras: &Extras) -> BTreeMap<String, Names> {
    let mut names = BTreeMap::new();
    for part in extras.table_parts() {
        let Some(doc) = extras.docs.get(&part) else {
            continue;
        };
        let Some(table) = doc.attr("displayName").or_else(|| doc.attr("name")) else {
            continue;
        };
        let columns = doc
            .find("tableColumns")
            .into_iter()
            .flat_map(Element::elements);
        let column = |c: &Element| {
            let name = shown_column(c.attr("name").unwrap_or_default());
            (c.attr("id").unwrap_or_default().to_owned(), name)
        };
        let columns = columns.map(column).collect();
        let table = table.to_owned();
        names.insert(part, Names { table, columns });
    }
    names
}

/// A formula after tables were renamed, changed or taken out, or `None` if it stays the same.
fn renamed(
    formula: &str,
    before: &BTreeMap<String, Names>,
    now: &BTreeMap<String, Names>,
) -> Option<String> {
    let mut out = String::new();
    let mut done = 0;
    for r in scan(formula, &|_| false) {
        let name = r.table.as_deref().unwrap_or_default();
        let Some((part, old)) = before.iter().find(|(_, t)| same_name(&t.table, name)) else {
            continue;
        };
        let new = now.get(part).and_then(|new| {
            let follow = |name: &str| {
                let id = &old.columns.iter().find(|c| same_name(&c.1, name))?.0;
                Some(new.columns.iter().find(|c| c.0 == *id)?.1.clone())
            };
            let columns = match &r.columns {
                Some((first, last)) => Some((follow(first)?, follow(last)?)),
                None => None,
            };
            Some(written(&new.table, r.rows, columns.as_ref()))
        });
        out.push_str(&formula[done..r.start]);
        out.push_str(new.as_deref().unwrap_or("#REF!"));
        done = r.end;
    }
    out.push_str(&formula[done..]);
    (done > 0 && out != formula).then_some(out)
}

impl Engine {
    /// Gives the columns of every table the names in its header cells, which have to agree, and fills
    /// headers that are empty. Headers are always text.
    pub(super) fn name_table_columns(&mut self) {
        for index in 0..self.sheets().len() {
            let id = self.id(index);
            for part in self.extras.tables_on(id) {
                let Some(doc) = self.extras.docs.get(&part) else {
                    continue;
                };
                let rect = doc.attr("ref").and_then(refs::parse_range);
                let headers = doc.attr("headerRowCount") != Some("0");
                let (Some(rect), true) = (rect, headers) else {
                    continue;
                };
                let mut table = Arc::clone(doc);
                let mut taken: Vec<String> = Vec::new();
                let mut texts = Vec::new();
                let columns = doc
                    .find("tableColumns")
                    .into_iter()
                    .flat_map(Element::elements);
                let old: Vec<String> = columns
                    .map(|c| shown_column(c.attr("name").unwrap_or_default()))
                    .collect();
                for (at, (col, old)) in (rect.c1..=rect.c2).zip(&old).enumerate() {
                    let cell = self.cell(index, rect.r1, col);
                    let strings = &self.model.workbook.shared_strings;
                    let shown = cell.as_ref().map_or_else(String::new, |cell| {
                        let format = self.style(cell.get_style()).num_fmt;
                        value::show(&value::value_of(cell, strings), &format)
                    });
                    let is_text = matches!(cell, Some(Cell::SharedString { .. }));
                    let mut name = if shown.is_empty() { old.clone() } else { shown };
                    if name.is_empty() {
                        "Column".clone_into(&mut name);
                    }
                    let stem = name.clone();
                    let mut number = 2;
                    while taken.contains(&name.to_lowercase()) {
                        name = format!("{stem}{number}");
                        number += 1;
                    }
                    taken.push(name.to_lowercase());
                    if !is_text || name != stem {
                        texts.push((col, name.clone(), self.look(index, rect.r1, col)));
                    }
                    if name != *old
                        && let Some(columns) = Arc::make_mut(&mut table).find_mut("tableColumns")
                        && let Some(column) = columns.elements_mut().nth(at)
                    {
                        column.set("name", name.replace('\n', "_x000a_"));
                    }
                }
                for (col, name, look) in texts {
                    let cell = self.text_cell(&name, look);
                    self.put(index, rect.r1, col, Some(cell));
                }
                if !Arc::ptr_eq(&table, &self.extras.docs[&part]) {
                    Arc::make_mut(&mut self.extras.docs).insert(part, table);
                    self.rebuild_later();
                }
            }
        }
    }

    /// Makes formulas follow tables that are gone or whose columns have other names now.
    pub(super) fn follow_tables(&mut self, before: &Extras) {
        if self.extras.same_tables(before) {
            return;
        }
        let (before, now) = (names_by_part(before), names_by_part(&self.extras));
        if before == now {
            return;
        }
        let new_text = |text: &str| renamed(text, &before, &now);
        for index in 0..self.sheets().len() {
            let sheet = self.sheet(index);
            let changes: HashMap<i32, String> = (0..)
                .zip(&sheet.shared_formulas)
                .filter_map(|(f, text)| Some((f, new_text(text)?)))
                .collect();
            if changes.is_empty() {
                continue;
            }
            let mut formulas = Formulas::of(sheet);
            let mut changed = Vec::new();
            for (row, col, cell) in sheet.sheet_data.cells() {
                let Some(text) = cell.get_formula().and_then(|f| changes.get(&f)) else {
                    continue;
                };
                let mut cell = cell.into_owned();
                set_formula(&mut cell, formulas.index_of(text.clone()));
                changed.push((row, col, cell));
            }
            // The list only grows, so older steps of the history can still use it.
            self.sheet_mut(index).shared_formulas = formulas.list;
            self.rebuild_later();
            for (row, col, cell) in changed {
                self.put(index, row, col, Some(cell));
            }
        }
        let names = self.extras.names.iter().map(|name| Name {
            formula: new_text(&name.formula).unwrap_or_else(|| name.formula.clone()),
            ..name.clone()
        });
        let names: Vec<Name> = names.collect();
        if names != *self.extras.names {
            self.extras.names = Arc::new(names);
        }
        for part in self.extras.table_parts() {
            let Some(doc) = self.extras.docs.get(&part) else {
                continue;
            };
            let mut table = doc.as_ref().clone();
            let mut changed = false;
            table.walk_mut(&mut |e| {
                if matches!(e.local(), "calculatedColumnFormula" | "totalsRowFormula")
                    && let Some(text) = new_text(&e.text())
                {
                    e.set_text(&text);
                    changed = true;
                }
            });
            if changed {
                Arc::make_mut(&mut self.extras.docs).insert(part, Arc::new(table));
            }
        }
    }

    /// The tables of a sheet with their columns that have a formula of their own: where its cells are
    /// and its text.
    pub(super) fn column_formulas(&self, index: usize) -> Vec<(Rect, String)> {
        let sheet = self.sheet(index);
        let mut found = Vec::new();
        for part in self.extras.tables_on(sheet.sheet_id) {
            let Some(doc) = self.extras.docs.get(&part) else {
                continue;
            };
            let Some(table) = table_of(doc, &sheet.name) else {
                continue;
            };
            let Some(all) = refs::parse_range(&table.reference) else {
                continue;
            };
            let columns = doc
                .find("tableColumns")
                .into_iter()
                .flat_map(Element::elements);
            for (col, column) in (all.c1..=all.c2).zip(columns) {
                let formula = column.find("calculatedColumnFormula");
                let formula = formula.filter(|f| f.attr("array").is_none());
                let rows = (
                    all.r1 + i32::from(table.header_row_count > 0),
                    all.r2 - i32::from(table.totals_row_count > 0),
                );
                if let Some(formula) = formula
                    && rows.0 <= rows.1
                {
                    let cells = Rect {
                        r1: rows.0,
                        r2: rows.1,
                        c1: col,
                        c2: col,
                    };
                    found.push((cells, formula.text()));
                }
            }
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use ironcalc_base::types::TableColumn;

    use super::*;

    fn tables() -> Tables {
        let column = |name: &str| TableColumn {
            name: name.to_owned(),
            ..TableColumn::default()
        };
        let table = Table {
            name: "Sales".to_owned(),
            display_name: "Sales".to_owned(),
            sheet_name: "My Data".to_owned(),
            reference: "B2:D9".to_owned(),
            totals_row_count: 1,
            header_row_count: 1,
            header_row_dxf_id: None,
            data_dxf_id: None,
            totals_row_dxf_id: None,
            columns: ["Month", "Qty [kg]", "Preço"].map(column).to_vec(),
            style_info: ironcalc_base::types::TableStyleInfo::default(),
            has_filters: false,
        };
        HashMap::from([("Sales".to_owned(), table)])
    }

    #[test]
    fn names_of_columns_are_read_and_written() {
        let tables = tables();
        let host = |sheet, row| Host { sheet, row, col: 3 };
        for (typed, prepared, cells) in [
            ("SUM(sales[preço])", "SUM(Sales[Preço])", "D3:D8"),
            ("SUM(Sales[Qty '[kg']])", "SUM(Sales[Qty '[kg']])", "C3:C8"),
            (
                "Sales[[#Totals],[Preço]]*2",
                "Sales[[#Totals],[Preço]]*2",
                "D9",
            ),
            ("ROWS(Sales)", "ROWS(Sales[#Data])", "B3:D8"),
            (
                "SUM(Sales[[Month]:[Preço]])",
                "SUM(Sales[[Month]:[Preço]])",
                "B3:D8",
            ),
            (
                "COUNTA(Sales[#Headers])",
                "COUNTA(Sales[#Headers])",
                "B2:D2",
            ),
            ("Sales[[#This Row],[Preço]]+1", "$D5+1", "D5"),
            ("Sales[@Preço]+1", "$D5+1", "D5"),
            ("[@[Qty '[kg']]]*2", "$C5*2", "C5"),
            ("SUM(Sales[@[Month]:[Preço]])", "SUM($B5:$D5)", "B5:D5"),
        ] {
            let here = host("My Data", 5);
            assert_eq!(prepare(typed, &tables, here).unwrap(), prepared, "{typed}");
            let found = cells_of(typed, &tables, here);
            assert_eq!(found[0].1.1.to_a1(), cells, "{typed}");
        }
        let there = prepare("Sales[@Preço]", &tables, host("Other", 7)).unwrap();
        assert_eq!(there, "'My Data'!$D7");
        assert!(prepare("SUM(Sales[Nope])", &tables, host("Other", 1)).is_err());
        let untouched = "R[1]C[-2]+\"Sales[x]\"+R3C[1]+'Sales[1]'!A1";
        assert_eq!(
            prepare(untouched, &tables, host("Other", 1)).unwrap(),
            untouched
        );
        assert_eq!(
            flatten("SUM(Sales[Preço])", &tables).unwrap(),
            "SUM('My Data'!$D$3:$D$8)"
        );
    }

    #[test]
    fn names_go_back_in_their_place() {
        let stored = keep_names(
            "SUM('My Data'!R3C4:R8C4,R[1]C[0])".to_owned(),
            "SUM(Sales[Preço],C6)",
        );
        assert_eq!(stored, "SUM(Sales[Preço],R[1]C[0])");
        let written = write_names("SUM('My Data'!$D$3:$D$8,C6)".to_owned(), &stored);
        assert_eq!(written, "SUM(Sales[Preço],C6)");
        assert!(names_tables(&stored) && !names_tables("R[1]C[0]*R1C[2]"));
        let plain = plain_stored(&stored, &tables(), &Shorthands::default(), 1);
        assert_eq!(plain.unwrap(), "SUM('My Data'!R3C4:R8C4,R[1]C[0])");
    }

    #[test]
    fn names_of_values_are_put_in() {
        let name = |name: &str, formula: &str, sheet| Name {
            name: name.to_owned(),
            formula: formula.to_owned(),
            sheet,
            ..Name::default()
        };
        let names = [
            name("Taxa", "0.23", None),
            name("Taxa", "0.06", Some(2)),
            name("Total", "SUM(Sales[Preço])*(1+taxa)", None),
            name("Cells", "'My Data'!$A$1:$A$9", None),
            name("Loop", "Loop+1", None),
        ];
        let names = Shorthands::of(&names, &tables());
        let plain = |text: &str, sheet| plain_stored(text, &tables(), &names, sheet);
        assert_eq!(plain("R[0]C[-1]*TAXA", 1).unwrap(), "R[0]C[-1]*(0.23)");
        assert_eq!(plain("Taxa", 2).unwrap(), "(0.06)");
        let total = "(SUM('My Data'!R3C4:R8C4)*(1+(0.23)))";
        assert_eq!(plain("Total", 1).unwrap(), total);
        assert!(plain("Loop", 1).is_some());
        for same in [
            "SUM(Cells)",
            "LET(taxa,1,taxa*2)",
            "\"Taxa\"&Taxa!R1C1",
            "TAXA(1)",
        ] {
            assert_eq!(plain(same, 1), None, "{same}");
        }
    }
}
