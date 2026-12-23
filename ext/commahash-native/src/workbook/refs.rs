//! Cell references: reading and writing them, finding them in a formula, and moving them when rows,
//! columns or sheets change. Rows and columns are 1-based here, as in the file format.

/// The last row and column of a sheet.
pub(super) const LAST_ROW: i32 = 1_048_576;
pub(super) const LAST_COL: i32 = 16_384;

/// A block of cells, both corners included.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct Rect {
    pub(super) r1: i32,
    pub(super) c1: i32,
    pub(super) r2: i32,
    pub(super) c2: i32,
}

impl Rect {
    pub(super) fn cell(row: i32, col: i32) -> Self {
        Self {
            r1: row,
            c1: col,
            r2: row,
            c2: col,
        }
    }

    pub(super) fn rows(&self) -> i32 {
        self.r2 - self.r1 + 1
    }

    pub(super) fn cols(&self) -> i32 {
        self.c2 - self.c1 + 1
    }

    pub(super) fn count(&self) -> i64 {
        i64::from(self.rows()) * i64::from(self.cols())
    }

    pub(super) fn all_rows(&self) -> bool {
        self.r1 == 1 && self.r2 == LAST_ROW
    }

    pub(super) fn all_cols(&self) -> bool {
        self.c1 == 1 && self.c2 == LAST_COL
    }

    pub(super) fn contains(&self, row: i32, col: i32) -> bool {
        (self.r1..=self.r2).contains(&row) && (self.c1..=self.c2).contains(&col)
    }

    pub(super) fn encloses(&self, other: &Rect) -> bool {
        self.contains(other.r1, other.c1) && self.contains(other.r2, other.c2)
    }

    pub(super) fn meets(&self, other: &Rect) -> bool {
        self.r1 <= other.r2 && other.r1 <= self.r2 && self.c1 <= other.c2 && other.c1 <= self.c2
    }

    pub(super) fn union(&self, other: &Rect) -> Rect {
        Rect {
            r1: self.r1.min(other.r1),
            c1: self.c1.min(other.c1),
            r2: self.r2.max(other.r2),
            c2: self.c2.max(other.c2),
        }
    }

    /// `A1`, `A1:B2`, `A:B` or `1:2`.
    pub(super) fn to_a1(self) -> String {
        if self.r1 == self.r2 && self.c1 == self.c2 {
            return format!("{}{}", col_name(self.c1), self.r1);
        }
        if self.all_rows() {
            return format!("{}:{}", col_name(self.c1), col_name(self.c2));
        }
        if self.all_cols() {
            return format!("{}:{}", self.r1, self.r2);
        }
        let (c1, c2) = (col_name(self.c1), col_name(self.c2));
        format!("{c1}{}:{c2}{}", self.r1, self.r2)
    }

    /// `$A$1:$B$2`, as charts and names write it.
    pub(super) fn to_absolute(self) -> String {
        let (c1, c2) = (col_name(self.c1), col_name(self.c2));
        if self.r1 == self.r2 && self.c1 == self.c2 {
            return format!("${c1}${}", self.r1);
        }
        if self.all_rows() {
            return format!("${c1}:${c2}");
        }
        if self.all_cols() {
            return format!("${}:${}", self.r1, self.r2);
        }
        format!("${c1}${}:${c2}${}", self.r1, self.r2)
    }
}

/// The letters of a 1-based column.
pub(super) fn col_name(mut col: i32) -> String {
    let mut letters = Vec::with_capacity(3);
    while col > 0 {
        let digit = u8::try_from((col - 1) % 26).unwrap_or(0);
        letters.push(b'A' + digit);
        col = (col - 1) / 26;
    }
    letters.iter().rev().map(|&b| char::from(b)).collect()
}

/// A name of a sheet as a formula writes it.
pub(super) fn quote_sheet(name: &str) -> String {
    let plain = name
        .chars()
        .all(|c| c.is_alphanumeric() || c == '_' || c == '.')
        && name.starts_with(|c: char| c.is_alphabetic() || c == '_')
        && parse_corner(name.as_bytes(), 0)
            .is_none_or(|(c, end)| end != name.len() || c.row.is_none() || c.col.is_none())
        && !name.eq_ignore_ascii_case("r")
        && !name.eq_ignore_ascii_case("c")
        && !looks_like_r1c1(name);
    if plain {
        name.to_owned()
    } else {
        format!("'{}'", name.replace('\'', "''"))
    }
}

fn looks_like_r1c1(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    let rest = upper.strip_prefix('R').or_else(|| upper.strip_prefix('C'));
    rest.is_some_and(|r| r.chars().all(|c| c.is_ascii_digit() || c == 'C'))
}

/// One end of a reference; the flags say whether it is written with `$`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Corner {
    row: Option<(i32, bool)>,
    col: Option<(i32, bool)>,
}

impl Corner {
    fn write(self, out: &mut String) {
        if let Some((col, fixed)) = self.col {
            if fixed {
                out.push('$');
            }
            out.push_str(&col_name(col));
        }
        if let Some((row, fixed)) = self.row {
            if fixed {
                out.push('$');
            }
            out.push_str(&row.to_string());
        }
    }
}

/// Reads `A1`, `$A$1`, `A` or `1` at a position and returns it with its end.
fn parse_corner(text: &[u8], start: usize) -> Option<(Corner, usize)> {
    let mut at = start;
    let fixed = |at: &mut usize| {
        let is = text.get(*at) == Some(&b'$');
        *at += usize::from(is);
        is
    };
    let col_fixed = fixed(&mut at);
    let letters = at;
    let mut col = 0i32;
    while let Some(b) = text.get(at).filter(|b| b.is_ascii_alphabetic()) {
        if at - letters >= 3 {
            return None;
        }
        col = col * 26 + i32::from(b.to_ascii_uppercase() - b'A') + 1;
        at += 1;
    }
    let has_col = at > letters;
    let row_fixed = if has_col { fixed(&mut at) } else { col_fixed };
    let digits = at;
    let mut row = 0i32;
    while let Some(b) = text.get(at).filter(|b| b.is_ascii_digit()) {
        if at - digits >= 7 {
            return None;
        }
        row = row * 10 + i32::from(b - b'0');
        at += 1;
    }
    let has_row = at > digits;
    if has_col && !has_row && row_fixed {
        return None;
    }
    let valid = (has_col || has_row)
        && (!has_col || (1..=LAST_COL).contains(&col))
        && (!has_row || (1..=LAST_ROW).contains(&row) && text[digits] != b'0');
    valid.then_some((
        Corner {
            row: has_row.then_some((row, row_fixed)),
            col: has_col.then_some((col, col_fixed)),
        },
        at,
    ))
}

/// Reads `A1`, `A1:B2`, `A:B` or `1:2`, with or without `$`, and nothing after it.
pub(super) fn parse_range(text: &str) -> Option<Rect> {
    let bytes = text.as_bytes();
    let (a, at) = parse_corner(bytes, 0)?;
    if at == bytes.len() {
        return corners_to_rect(a, None);
    }
    if bytes[at] != b':' {
        return None;
    }
    let (b, end) = parse_corner(bytes, at + 1)?;
    (end == bytes.len()).then(|| corners_to_rect(a, Some(b)))?
}

fn corners_to_rect(a: Corner, b: Option<Corner>) -> Option<Rect> {
    match (a, b) {
        (
            Corner {
                row: Some((row, _)),
                col: Some((col, _)),
            },
            None,
        ) => Some(Rect::cell(row, col)),
        (_, None) => None,
        (a, Some(b)) => {
            let span = |a: Option<(i32, bool)>, b: Option<(i32, bool)>, last| match (a, b) {
                (Some((a, _)), Some((b, _))) => Some((a.min(b), a.max(b))),
                (None, None) => Some((1, last)),
                _ => None,
            };
            let (r1, r2) = span(a.row, b.row, LAST_ROW)?;
            let (c1, c2) = span(a.col, b.col, LAST_COL)?;
            Some(Rect { r1, c1, r2, c2 })
        }
    }
}

/// The blocks of an `sqref`: references separated by spaces.
pub(super) fn parse_sqref(text: &str) -> Option<Vec<Rect>> {
    text.split_ascii_whitespace().map(parse_range).collect()
}

/// A reference found in a formula, as byte positions in it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct RefToken {
    pub(super) start: usize,
    pub(super) end: usize,
    /// Where the cells start, after the name of the sheet.
    cells: usize,
    /// The sheet it names.
    pub(super) sheet: Option<String>,
    /// It points into another file, or into several sheets at once.
    pub(super) foreign: bool,
    a: Corner,
    b: Option<Corner>,
}

impl RefToken {
    pub(super) fn rect(&self) -> Option<Rect> {
        corners_to_rect(self.a, self.b)
    }
}

pub(super) fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'$' | b'\\' | b'?') || b >= 0x80
}

/// The position after a quoted run that starts at `at`; the quote is doubled inside.
pub(super) fn skip_quoted(text: &[u8], at: usize) -> usize {
    let quote = text[at];
    let mut i = at + 1;
    while i < text.len() {
        if text[i] == quote {
            if text.get(i + 1) != Some(&quote) {
                return i + 1;
            }
            i += 1;
        }
        i += 1;
    }
    text.len()
}

/// The position after the bracket that closes the one at `at`.
pub(super) fn skip_brackets(text: &[u8], at: usize) -> usize {
    let mut depth = 0;
    let mut i = at;
    while i < text.len() {
        match text[i] {
            b'\'' => i += 1,
            b'[' => depth += 1,
            b']' => {
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    text.len()
}

/// Finds every reference of a formula, with or without its leading `=`.
pub(super) fn find_refs(formula: &str) -> Vec<RefToken> {
    let text = formula.as_bytes();
    let word_end = |mut i: usize| {
        while i < text.len() && is_word(text[i]) {
            i += 1;
        }
        i
    };
    let mut refs = Vec::new();
    let mut i = 0;
    while i < text.len() {
        let start = i;
        match text[i] {
            b'"' => {
                i = skip_quoted(text, i);
                continue;
            }
            b'#' => {
                i += 1;
                while i < text.len()
                    && (text[i].is_ascii_alphanumeric()
                        || matches!(text[i], b'/' | b'!' | b'?' | b'_'))
                {
                    i += 1;
                }
                continue;
            }
            b'\'' | b'[' => {}
            b if is_word(b) => {}
            _ => {
                i += 1;
                continue;
            }
        }

        // The name of a sheet, up to its exclamation mark.
        let mut foreign = false;
        let mut sheet = None;
        let mut at = i;
        if text[at] == b'[' {
            foreign = true;
            at = skip_brackets(text, at);
        }
        let name_start = at;
        let name_end = match text.get(at) {
            Some(b'\'') => skip_quoted(text, at),
            Some(&b) if is_word(b) => word_end(at),
            _ => {
                i = at.max(i + 1);
                continue;
            }
        };
        let mut bang = name_end;
        if text.get(bang) == Some(&b':') && text[name_start] != b'\'' {
            // `Sheet1:Sheet3!A1` reads the same cell of several sheets.
            let second = word_end(bang + 1);
            if second > bang + 1 && text.get(second) == Some(&b'!') {
                foreign = true;
                bang = second;
            }
        }
        if text.get(bang) == Some(&b'!') {
            let name = &formula[name_start..name_end];
            let name = match name.strip_prefix('\'').and_then(|n| n.strip_suffix('\'')) {
                Some(quoted) => quoted.replace("''", "'"),
                None => name.to_owned(),
            };
            foreign |= name.contains(['[', ']']) || name.contains(':');
            sheet = Some(name);
            at = bang + 1;
        } else if text[name_start] == b'\'' || foreign {
            i = name_end;
            continue;
        }

        let end = word_end(at);
        if sheet.is_none() {
            if text.get(end) == Some(&b'(') {
                i = end;
                continue;
            }
            if text.get(end) == Some(&b'[') {
                i = skip_brackets(text, end);
                continue;
            }
        }
        i = end.max(start + 1).max(at);
        let Some((a, a_end)) = parse_corner(text, at) else {
            continue;
        };
        if a_end != end {
            continue;
        }
        let mut token = RefToken {
            start,
            end,
            cells: at,
            sheet,
            foreign,
            a,
            b: None,
        };
        if text.get(end) == Some(&b':')
            && let Some((b, b_end)) = parse_corner(text, end + 1)
            && b_end == word_end(end + 1)
            && text.get(b_end) != Some(&b'(')
        {
            token.b = Some(b);
            token.end = b_end;
        }
        if token.rect().is_some() {
            i = token.end;
            refs.push(token);
        }
    }
    refs
}

/// Rows or columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Axis {
    Row,
    Col,
}

/// Rows or columns put in or taken out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Shift {
    pub(super) axis: Axis,
    /// The first new, or first removed, row or column.
    pub(super) at: i32,
    pub(super) count: i32,
    pub(super) insert: bool,
}

impl Shift {
    fn last(self) -> i32 {
        match self.axis {
            Axis::Row => LAST_ROW,
            Axis::Col => LAST_COL,
        }
    }

    /// Where a row or column of this axis goes, or `None` if it is removed.
    pub(super) fn index(self, i: i32) -> Option<i32> {
        if i < self.at {
            Some(i)
        } else if self.insert {
            (i + self.count <= self.last()).then_some(i + self.count)
        } else {
            (i >= self.at + self.count).then_some(i - self.count)
        }
    }

    /// Where a stretch of this axis goes; it grows and shrinks with what happens inside it.
    pub(super) fn span(self, a: i32, b: i32) -> Option<(i32, i32)> {
        if a == 1 && b == self.last() {
            return Some((a, b));
        }
        if self.insert {
            let a = if a >= self.at { a + self.count } else { a };
            let b = if b >= self.at { b + self.count } else { b };
            return (a <= self.last()).then_some((a, b.min(self.last())));
        }
        let end = self.at + self.count;
        let a = if a >= end {
            a - self.count
        } else {
            a.min(self.at)
        };
        let b = if b >= end {
            b - self.count
        } else {
            b.min(self.at - 1)
        };
        (a <= b).then_some((a, b))
    }

    pub(super) fn cell(self, row: i32, col: i32) -> Option<(i32, i32)> {
        match self.axis {
            Axis::Row => self.index(row).map(|row| (row, col)),
            Axis::Col => self.index(col).map(|col| (row, col)),
        }
    }

    pub(super) fn rect(self, rect: Rect) -> Option<Rect> {
        Some(match self.axis {
            Axis::Row => {
                let (r1, r2) = self.span(rect.r1, rect.r2)?;
                Rect { r1, r2, ..rect }
            }
            Axis::Col => {
                let (c1, c2) = self.span(rect.c1, rect.c2)?;
                Rect { c1, c2, ..rect }
            }
        })
    }

    fn corners(self, a: Corner, b: Option<Corner>) -> Option<(Corner, Option<Corner>)> {
        let of = |corner: Corner| match self.axis {
            Axis::Row => corner.row,
            Axis::Col => corner.col,
        };
        let put = |mut corner: Corner, i: i32| {
            let slot = match self.axis {
                Axis::Row => &mut corner.row,
                Axis::Col => &mut corner.col,
            };
            if let Some((index, _)) = slot {
                *index = i;
            }
            corner
        };
        let Some((i, _)) = of(a) else {
            return Some((a, b));
        };
        match b {
            None => Some((put(a, self.index(i)?), None)),
            Some(b) => {
                let (j, _) = of(b)?;
                let (low, high) = self.span(i.min(j), i.max(j))?;
                let (i, j) = if i <= j { (low, high) } else { (high, low) };
                Some((put(a, i), Some(put(b, j))))
            }
        }
    }
}

/// A block of cells that was cut and put somewhere else.
#[derive(Debug, Clone)]
pub(super) struct Move {
    pub(super) from_sheet: String,
    pub(super) from: Rect,
    pub(super) to_sheet: String,
    pub(super) rows: i32,
    pub(super) cols: i32,
}

/// Something done to the sheets that every reference has to follow.
#[derive(Debug, Clone)]
pub(super) enum Edit {
    /// Rows or columns of a sheet were put in or taken out.
    Shift {
        sheet: String,
        shift: Shift,
    },
    Rename {
        from: String,
        to: String,
    },
    Remove {
        sheet: String,
    },
    Move(Move),
}

/// The name of a formula's own sheet and its cell, before and after an edit.
#[derive(Debug, Clone, Copy)]
pub(super) struct Host<'a> {
    pub(super) sheet: &'a str,
    pub(super) row: i32,
    pub(super) col: i32,
}

/// What an edit makes of a reference.
enum Change {
    Keep,
    /// The cells are gone: `#REF!`, after the name of the sheet if that is still there.
    Dead {
        with_sheet: bool,
    },
    To {
        sheet: Option<String>,
        a: Corner,
        b: Option<Corner>,
    },
}

/// Whether two names are the same sheet; case does not count.
pub(super) fn same_sheet(a: &str, b: &str) -> bool {
    a == b || a.to_lowercase() == b.to_lowercase()
}

impl Edit {
    /// The change of a reference with the sheet name `named`, in a formula that stood on the sheet
    /// `old_own` and now stands on `own`.
    fn change(
        &self,
        named: Option<&str>,
        (a, b): (Corner, Option<Corner>),
        old_own: &str,
        own: &str,
    ) -> Change {
        let on = named.unwrap_or(old_own);
        match self {
            Self::Shift { sheet, shift } if same_sheet(on, sheet) => match shift.corners(a, b) {
                Some(moved) if moved == (a, b) => Change::Keep,
                Some((a, b)) => Change::To {
                    sheet: named.map(str::to_owned),
                    a,
                    b,
                },
                None => Change::Dead { with_sheet: true },
            },
            Self::Rename { from, to } if named.is_some_and(|n| same_sheet(n, from)) => Change::To {
                sheet: Some(to.clone()),
                a,
                b,
            },
            Self::Remove { sheet } if named.is_some_and(|n| same_sheet(n, sheet)) => {
                Change::Dead { with_sheet: false }
            }
            Self::Move(moved) => {
                let follows = same_sheet(on, &moved.from_sheet)
                    && corners_to_rect(a, b).is_some_and(|r| moved.from.encloses(&r));
                let target = if follows { &moved.to_sheet } else { on };
                let name = (named.is_some() || !same_sheet(target, own)).then(|| target.to_owned());
                let shifted = |corner: Corner| Corner {
                    row: corner.row.map(|(row, fixed)| (row + moved.rows, fixed)),
                    col: corner.col.map(|(col, fixed)| (col + moved.cols, fixed)),
                };
                if follows {
                    Change::To {
                        sheet: name,
                        a: shifted(a),
                        b: b.map(shifted),
                    }
                } else if name.as_deref() == named {
                    Change::Keep
                } else {
                    Change::To { sheet: name, a, b }
                }
            }
            _ => Change::Keep,
        }
    }

    /// The formula in A1 form after the edit, or `None` if it stays as it is.
    pub(super) fn formula(&self, formula: &str, own: &str) -> Option<String> {
        let mut out = String::new();
        let mut done = 0;
        for token in find_refs(formula) {
            if token.foreign {
                continue;
            }
            let cells = (token.a, token.b);
            let change = self.change(token.sheet.as_deref(), cells, own, own);
            match change {
                Change::Keep => continue,
                Change::Dead { with_sheet } => {
                    let end = if with_sheet { token.cells } else { token.start };
                    out.push_str(&formula[done..end]);
                    out.push_str("#REF!");
                }
                Change::To { sheet, a, b } => {
                    out.push_str(&formula[done..token.start]);
                    push_sheet(&mut out, sheet.as_deref());
                    write_corners(&mut out, a, b);
                }
            }
            done = token.end;
        }
        if done == 0 {
            return None;
        }
        out.push_str(&formula[done..]);
        (out != formula).then_some(out)
    }
}

fn push_sheet(out: &mut String, sheet: Option<&str>) {
    if let Some(sheet) = sheet {
        out.push_str(&quote_sheet(sheet));
        out.push('!');
    }
}

fn write_corners(out: &mut String, a: Corner, b: Option<Corner>) {
    a.write(out);
    if let Some(b) = b {
        out.push(':');
        b.write(out);
    }
}

/// A formula in the form the engine stores: references say how far they are from their cell
/// (`R[-1]C[0]`), or name an absolute row or column (`R1C1`).
#[derive(Debug, Clone)]
pub(super) struct Stored {
    text: String,
    refs: Vec<StoredRef>,
}

#[derive(Debug, Clone)]
struct StoredRef {
    start: usize,
    end: usize,
    sheet: Option<String>,
    a: StoredCorner,
    b: Option<StoredCorner>,
}

/// A row and a column, each with whether it is absolute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct StoredCorner {
    row: (i32, bool),
    col: (i32, bool),
}

impl StoredCorner {
    fn at(self, row: i32, col: i32) -> Corner {
        let place = |(value, fixed): (i32, bool), host: i32| {
            Some((
                if fixed {
                    value
                } else {
                    value.saturating_add(host)
                },
                fixed,
            ))
        };
        Corner {
            row: place(self.row, row),
            col: place(self.col, col),
        }
    }

    fn of(corner: Corner, row: i32, col: i32) -> Self {
        let place = |part: Option<(i32, bool)>, host: i32| match part {
            Some((value, true)) => (value, true),
            Some((value, false)) => (value - host, false),
            None => (1, true),
        };
        Self {
            row: place(corner.row, row),
            col: place(corner.col, col),
        }
    }

    fn write(self, out: &mut String) {
        for (letter, (value, fixed)) in [('R', self.row), ('C', self.col)] {
            out.push(letter);
            if fixed {
                out.push_str(&value.to_string());
            } else {
                out.push('[');
                out.push_str(&value.to_string());
                out.push(']');
            }
        }
    }
}

/// Reads `R[1]C2` at a position.
fn parse_stored_corner(text: &[u8], start: usize) -> Option<(StoredCorner, usize)> {
    let part = |letter: u8, at: usize| -> Option<((i32, bool), usize)> {
        if text.get(at) != Some(&letter) {
            return None;
        }
        let relative = text.get(at + 1) == Some(&b'[');
        let digits = at + 1 + usize::from(relative);
        let mut end = digits;
        while text
            .get(end)
            .is_some_and(|b| b.is_ascii_digit() || *b == b'-' && relative && end == digits)
        {
            end += 1;
        }
        let value: i32 = std::str::from_utf8(&text[digits..end]).ok()?.parse().ok()?;
        if relative && text.get(end) != Some(&b']') {
            return None;
        }
        Some(((value, !relative), end + usize::from(relative)))
    };
    let (row, at) = part(b'R', start)?;
    let (col, end) = part(b'C', at)?;
    Some((StoredCorner { row, col }, end))
}

impl Stored {
    pub(super) fn parse(text: &str) -> Self {
        let bytes = text.as_bytes();
        let mut refs = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            let start = i;
            if bytes[i] == b'"' {
                i = skip_quoted(bytes, i);
                continue;
            }
            if bytes[i] != b'\'' && !is_word(bytes[i]) {
                i += 1;
                continue;
            }
            let (name_end, quoted) = if bytes[i] == b'\'' {
                (skip_quoted(bytes, i), true)
            } else {
                let mut end = i;
                while end < bytes.len() && is_word(bytes[end]) {
                    end += 1;
                }
                (end, false)
            };
            let mut sheet = None;
            let mut at = i;
            if bytes.get(name_end) == Some(&b'!') {
                let name = &text[i..name_end];
                sheet = Some(if quoted {
                    name.trim_matches('\'').replace("''", "'")
                } else {
                    name.to_owned()
                });
                at = name_end + 1;
            }
            i = name_end.max(at);
            let Some((a, end)) = parse_stored_corner(bytes, at) else {
                // The name of a table column can look like a cell.
                if bytes.get(i) == Some(&b'[') {
                    i = skip_brackets(bytes, i);
                }
                continue;
            };
            if bytes.get(end).is_some_and(|&b| is_word(b) || b == b'(') {
                continue;
            }
            let mut found = StoredRef {
                start,
                end,
                sheet,
                a,
                b: None,
            };
            if bytes.get(end) == Some(&b':')
                && let Some((b, end)) = parse_stored_corner(bytes, end + 1)
                && !bytes.get(end).is_some_and(|&b| is_word(b) || b == b'(')
            {
                found.b = Some(b);
                found.end = end;
            }
            i = found.end;
            refs.push(found);
        }
        Self {
            text: text.to_owned(),
            refs,
        }
    }

    /// Where the references are, as byte positions.
    pub(super) fn places(&self) -> Vec<(usize, usize)> {
        self.refs.iter().map(|r| (r.start, r.end)).collect()
    }

    /// Whether the formula names cells of this sheet, when it stands on `own`.
    pub(super) fn names(&self, sheet: &str, own: &str) -> bool {
        let mut refs = self.refs.iter();
        refs.any(|r| same_sheet(r.sheet.as_deref().unwrap_or(own), sheet))
    }

    /// The stored form after an edit that also took the formula from one cell to another, or
    /// `None` if it stays as it is.
    pub(super) fn edited(&self, edit: &Edit, old: Host<'_>, new: Host<'_>) -> Option<String> {
        let mut out = String::new();
        let mut done = 0;
        for r in &self.refs {
            let cells = (
                r.a.at(old.row, old.col),
                r.b.map(|b| b.at(old.row, old.col)),
            );
            let (sheet, a, b) = match edit.change(r.sheet.as_deref(), cells, old.sheet, new.sheet) {
                Change::Dead { .. } => {
                    out.push_str(&self.text[done..r.start]);
                    out.push_str("#REF!");
                    done = r.end;
                    continue;
                }
                Change::Keep => (r.sheet.clone(), cells.0, cells.1),
                Change::To { sheet, a, b } => (sheet, a, b),
            };
            let a = StoredCorner::of(a, new.row, new.col);
            let b = b.map(|b| StoredCorner::of(b, new.row, new.col));
            if (a, b) == (r.a, r.b) && sheet == r.sheet {
                continue;
            }
            out.push_str(&self.text[done..r.start]);
            push_sheet(&mut out, sheet.as_deref());
            a.write(&mut out);
            if let Some(b) = b {
                out.push(':');
                b.write(&mut out);
            }
            done = r.end;
        }
        if done == 0 {
            return None;
        }
        out.push_str(&self.text[done..]);
        (out != self.text).then_some(out)
    }

    /// The formula in A1 form, as its cell reads it.
    pub(super) fn to_a1(&self, row: i32, col: i32) -> String {
        let mut out = String::new();
        let mut done = 0;
        for r in &self.refs {
            out.push_str(&self.text[done..r.start]);
            push_sheet(&mut out, r.sheet.as_deref());
            done = r.end;
            let a = r.a.at(row, col);
            let b = r.b.map(|b| b.at(row, col));
            let inside = |c: Corner| {
                c.row.is_some_and(|(r, _)| (1..=LAST_ROW).contains(&r))
                    && c.col.is_some_and(|(c, _)| (1..=LAST_COL).contains(&c))
            };
            if !inside(a) || b.is_some_and(|b| !inside(b)) {
                out.push_str("#REF!");
                continue;
            }
            match b {
                Some(b) if (a.row, b.row) == (Some((1, true)), Some((LAST_ROW, true))) => {
                    let col = |c: Corner| Corner { row: None, ..c };
                    write_corners(&mut out, col(a), Some(col(b)));
                }
                Some(b) if (a.col, b.col) == (Some((1, true)), Some((LAST_COL, true))) => {
                    let row = |c: Corner| Corner { col: None, ..c };
                    write_corners(&mut out, row(a), Some(row(b)));
                }
                b => write_corners(&mut out, a, b),
            }
        }
        out.push_str(&self.text[done..]);
        out
    }
}

/// The stored form of a formula in A1 form that stands in this cell.
pub(super) fn to_stored(formula: &str, row: i32, col: i32) -> String {
    let mut out = String::with_capacity(formula.len() + 16);
    let mut done = 0;
    for token in find_refs(formula) {
        if token.foreign {
            continue;
        }
        out.push_str(&formula[done..token.cells]);
        done = token.end;
        let whole = |corner: Corner, first: bool| Corner {
            row: corner
                .row
                .or(Some((if first { 1 } else { LAST_ROW }, true))),
            col: corner
                .col
                .or(Some((if first { 1 } else { LAST_COL }, true))),
        };
        StoredCorner::of(whole(token.a, true), row, col).write(&mut out);
        if let Some(b) = token.b {
            out.push(':');
            StoredCorner::of(whole(b, false), row, col).write(&mut out);
        }
    }
    out.push_str(&formula[done..]);
    out
}

/// A formula in A1 form as it reads from another cell: relative references move along.
pub(super) fn translate(formula: &str, rows: i32, cols: i32) -> String {
    if rows == 0 && cols == 0 {
        return formula.to_owned();
    }
    // The cell only has to leave room for references that point up or left.
    let (row, col) = (LAST_ROW / 2, LAST_COL / 2);
    let stored = Stored::parse(&to_stored(formula, row, col));
    stored.to_a1(row + rows, col + cols)
}

/// The position in UTF-16 units, as JavaScript counts, of a byte position.
pub(super) fn utf16_position(text: &str, byte: usize) -> usize {
    text[..byte].encode_utf16().count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(formula: &str) -> Vec<&str> {
        let tokens = find_refs(formula);
        tokens.iter().map(|t| &formula[t.start..t.end]).collect()
    }

    #[test]
    fn references_are_found_and_look_alikes_are_not() {
        let cases: [(&str, &[&str]); 14] = [
            ("=A1+$B$2*c3", &["A1", "$B$2", "c3"]),
            ("=SUM(A1:B2,C:C,3:4)", &["A1:B2", "C:C", "3:4"]),
            (
                "='My Sheet'!A1+Data!B2:B9",
                &["'My Sheet'!A1", "Data!B2:B9"],
            ),
            ("='It''s'!A1", &["'It''s'!A1"]),
            ("=\"A1\"&A2", &["A2"]),
            ("=LOG10(A1)+LOG10", &["A1", "LOG10"]),
            ("=Table1[A1]+Table1[[#This Row],[B2]]", &[]),
            ("=[1]Sheet1!A1+B1", &["[1]Sheet1!A1", "B1"]),
            ("=#REF!+Sheet1!#REF!+A1", &["A1"]),
            ("=1.5E3+A1#", &["A1"]),
            ("=XFE1+A1048577+XFD1048576", &["XFD1048576"]),
            ("=販売!A1+Ação!B1", &["販売!A1", "Ação!B1"]),
            ("=Sheet1:Sheet3!A1", &["Sheet1:Sheet3!A1"]),
            ("=total_A1+A1B", &[]),
        ];
        for (formula, expected) in cases {
            assert_eq!(names(formula), expected, "{formula}");
        }
        assert_eq!(find_refs("='It''s'!A1")[0].sheet.as_deref(), Some("It's"));
        assert!(find_refs("=[1]Sheet1!A1")[0].foreign);
    }

    fn insert(axis: Axis, at: i32, count: i32) -> Shift {
        Shift {
            axis,
            at,
            count,
            insert: true,
        }
    }

    fn delete(axis: Axis, at: i32, count: i32) -> Shift {
        Shift {
            insert: false,
            ..insert(axis, at, count)
        }
    }

    fn on_data(shift: Shift) -> Edit {
        Edit::Shift {
            sheet: "Data".to_owned(),
            shift,
        }
    }

    #[test]
    fn references_move_with_rows_and_columns() {
        let cases = [
            ("=A5+$A$1", insert(Axis::Row, 3, 2), "=A7+$A$1"),
            ("=SUM(A1:A5)", insert(Axis::Row, 3, 1), "=SUM(A1:A6)"),
            ("=SUM(A1:A5)", delete(Axis::Row, 5, 1), "=SUM(A1:A4)"),
            ("=SUM(A2:A5)", delete(Axis::Row, 1, 3), "=SUM(A1:A2)"),
            ("=A2+B9", delete(Axis::Row, 2, 1), "=#REF!+B8"),
            ("=SUM(A:C)", delete(Axis::Col, 2, 1), "=SUM(A:B)"),
            ("=SUM(A:C)", insert(Axis::Row, 2, 1), "=SUM(A:C)"),
            ("=C1&\"C1\"", insert(Axis::Col, 1, 1), "=D1&\"C1\""),
            ("=Data!C1+C1", insert(Axis::Col, 1, 1), "=Data!D1+C1"),
        ];
        for (formula, shift, expected) in cases {
            let own = if formula.contains("Data") {
                "Other"
            } else {
                "data"
            };
            let moved = on_data(shift).formula(formula, own);
            assert_eq!(moved.as_deref().unwrap_or(formula), expected, "{shift:?}");
        }
    }

    #[test]
    fn stored_formulas_move_as_written_ones_do() {
        let formulas = [
            "A5+$A$1+Other!B7",
            "SUM(A1:A5)+SUM($B$2:B9)",
            "SUM(A:C)+SUM(3:4)+C3",
            "IF(\"R1C1\"=A1,Data!C9,'Other'!$A9)",
        ];
        for formula in formulas {
            let (row, col) = (6, 4);
            let stored = Stored::parse(&to_stored(formula, row, col));
            let plain = formula.replace("'Other'", "Other");
            assert_eq!(stored.to_a1(row, col), plain);
            for shift in [
                insert(Axis::Row, 3, 2),
                insert(Axis::Col, 1, 1),
                delete(Axis::Row, 1, 2),
                delete(Axis::Col, 3, 1),
                insert(Axis::Row, 9, 1),
            ] {
                let edit = on_data(shift);
                let (new_row, new_col) = shift.cell(row, col).unwrap();
                let host = |row, col| Host {
                    sheet: "Data",
                    row,
                    col,
                };
                let moved = stored.edited(&edit, host(row, col), host(new_row, new_col));
                let moved = moved.as_deref().map_or(stored.clone(), Stored::parse);
                let expected = edit.formula(&plain, "Data").unwrap_or(plain.clone());
                let expected = expected.replace("Data!#REF!", "#REF!");
                assert_eq!(
                    moved.to_a1(new_row, new_col),
                    expected,
                    "{formula} {shift:?}"
                );
            }
        }
    }

    #[test]
    fn sheets_can_be_renamed_and_removed_in_formulas() {
        let rename = Edit::Rename {
            from: "old".to_owned(),
            to: "New one".to_owned(),
        };
        let renamed = rename.formula("=Old!A1+Other!A1", "x");
        assert_eq!(renamed.as_deref(), Some("='New one'!A1+Other!A1"));
        let remove = Edit::Remove {
            sheet: "Old".to_owned(),
        };
        let removed = remove.formula("=Old!A1:B2+1", "x");
        assert_eq!(removed.as_deref(), Some("=#REF!+1"));
        for (name, written) in [
            ("A1", "'A1'"),
            ("Q1 2026", "'Q1 2026'"),
            ("Data", "Data"),
            ("R1C1", "'R1C1'"),
            ("Rate", "Rate"),
        ] {
            assert_eq!(quote_sheet(name), written);
        }
    }

    #[test]
    fn a_cut_block_takes_its_references_along() {
        let edit = Edit::Move(Move {
            from_sheet: "One".to_owned(),
            from: Rect {
                r1: 1,
                c1: 1,
                r2: 2,
                c2: 2,
            },
            to_sheet: "Two".to_owned(),
            rows: 10,
            cols: 0,
        });
        let stays = edit.formula("=A1+C1+One!A1:B2", "One");
        assert_eq!(stays.as_deref(), Some("=Two!A11+C1+Two!A11:B12"));
        // A formula that went along itself.
        let stored = Stored::parse(&to_stored("A1+C1", 2, 2));
        let host = |sheet, row| Host { sheet, row, col: 2 };
        let goes = stored
            .edited(&edit, host("One", 2), host("Two", 12))
            .unwrap();
        assert_eq!(Stored::parse(&goes).to_a1(12, 2), "A11+One!C1");
    }

    #[test]
    fn formulas_read_from_another_cell() {
        assert_eq!(translate("A1+$B$2+C$3", 2, 1), "B3+$B$2+D$3");
        assert_eq!(translate("A1", -1, 0), "#REF!");
    }

    #[test]
    fn columns_have_names() {
        for (col, name) in [
            (1, "A"),
            (26, "Z"),
            (27, "AA"),
            (702, "ZZ"),
            (703, "AAA"),
            (16_384, "XFD"),
        ] {
            assert_eq!(col_name(col), name);
            assert_eq!(parse_range(&format!("{name}1")), Some(Rect::cell(1, col)));
        }
        for bad in ["", "A", "1", "A0", "A01", "A1:B", "A1:", "XFE1", "A1 "] {
            assert_eq!(parse_range(bad), None, "{bad}");
        }
    }
}
