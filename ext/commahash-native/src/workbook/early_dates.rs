//! Dates of January and February 1900.
//!
//! Spreadsheets count days from 1 January 1900 as 1, and count a 29 February 1900 that never was. The engine counts from
//! 31 December 1899 instead, which is the same from March 1900 on. Before that its days are one too many, so they are
//! turned where cells are shown and typed, and in formulas around the functions that work with dates.

use std::sync::{Arc, LazyLock};

use ironcalc_base::Model;
use ironcalc_base::expressions::parser::static_analysis::StaticResult;
use ironcalc_base::expressions::parser::{Node, new_parser_english};
use ironcalc_base::formatter::dates::{date_to_serial_number, from_excel_date};
use ironcalc_base::formatter::format::{Formatted, format_number};
use ironcalc_base::locale::Locale;

/// The day that never was.
const LEAP_DAY: i32 = 60;

/// The number of a date as a cell holds it.
pub(super) fn serial_of(day: u32, month: u32, year: i32) -> Option<i32> {
    if (day, month, year) == (29, 2, 1900) {
        return Some(LEAP_DAY);
    }
    let serial = date_to_serial_number(day, month, year).ok()?;
    Some(if serial <= LEAP_DAY {
        serial - 1
    } else {
        serial
    })
}

/// The year, month and day a number stands for.
pub(super) fn date_of(serial: i32) -> Option<(i32, i32, u32)> {
    let serial = if (1..LEAP_DAY).contains(&serial) {
        serial + 1
    } else {
        serial
    };
    // As in 2026-01-31.
    let text = from_excel_date(i64::from(serial)).ok()?.to_string();
    let mut parts = text.split('-');
    Some((
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    ))
}

/// A number up to the leap day that never was, as a format for dates shows it.
pub(super) fn show(value: f64, format: &str, locale: &Locale) -> Formatted {
    let lower = format.to_ascii_lowercase();
    // Hours that go on past a day.
    let counts_on = ["[h", "[m", "[s"].iter().any(|sign| lower.contains(sign));
    let plain = format_number(value, format, locale);
    if counts_on || value < 1.0 && plain.error.is_none() {
        return plain;
    }
    // Days there is no date for look like the one next to them, but for their number.
    let beside = |days: [f64; 2], digits: (char, char)| {
        let [near, far] = days.map(|day| format_number(day + value.fract(), format, locale));
        let other = far.text.chars().chain(std::iter::repeat(' '));
        let text = near.text.chars().zip(other).map(|(c, other)| {
            if c == digits.0 && other != c {
                digits.1
            } else {
                c
            }
        });
        Formatted {
            text: text.collect(),
            ..near
        }
    };
    if value < 1.0 {
        beside([2.0, 3.0], ('1', '0'))
    } else if value >= f64::from(LEAP_DAY) {
        beside([60.0, 59.0], ('8', '9'))
    } else {
        format_number(value + 1.0, format, locale)
    }
}

/// The formulas that were changed: their sheets, their places in these and what they were.
pub(super) type Changed = Vec<(usize, usize, Arc<Node>)>;

/// Makes the functions of the formulas count days as cells do, for as long as they are calculated.
pub(super) fn adapt(model: &mut Model<'_>) -> Changed {
    let mut changed = Vec::new();
    for (sheet, formulas) in model.parsed_formulas.iter_mut().enumerate() {
        let texts = model.workbook.worksheets.get(sheet);
        let texts = texts.map_or(&[][..], |sheet| &sheet.shared_formulas);
        for (at, (formula, result)) in formulas.iter_mut().enumerate() {
            let has_dates = |text: &String| {
                let names = ["DATE", "YEAR", "MONTH", "DAY", "WEEK", "TEXT("];
                names.iter().any(|name| text.contains(name))
            };
            if !matches!(result, StaticResult::Scalar) || !texts.get(at).is_some_and(has_dates) {
                continue;
            }
            let mut node = Node::clone(formula);
            if turn(&mut node, &mut 0) {
                changed.push((sheet, at, std::mem::replace(formula, Arc::new(node))));
            }
        }
    }
    changed
}

/// Gives the formulas back as they were.
pub(super) fn restore(model: &mut Model<'_>, changed: Changed) {
    for (sheet, at, node) in changed {
        model.parsed_formulas[sheet][at].0 = node;
    }
}

/// Turns the dates that functions take and give. Tells whether there were any.
fn turn(node: &mut Node, names: &mut u32) -> bool {
    let mut all = |nodes: &mut dyn Iterator<Item = &mut Node>| {
        // Every one of them, not only up to the first with dates.
        nodes
            .filter_map(|node| turn(node, names).then_some(()))
            .count()
            > 0
    };
    match node {
        Node::OpRangeKind { left, right }
        | Node::OpConcatenateKind { left, right }
        | Node::OpSumKind { left, right, .. }
        | Node::OpProductKind { left, right, .. }
        | Node::OpPowerKind { left, right }
        | Node::CompareKind { left, right, .. } => {
            all(&mut [&mut **left, &mut **right].into_iter())
        }
        Node::UnaryKind { right, .. } => turn(right, names),
        Node::ImplicitIntersection { child, .. } | Node::SpillRangeOperator { child } => {
            turn(child, names)
        }
        Node::LambdaDefKind { body, .. } => turn(body, names),
        Node::LambdaCallKind { lambda, args } => {
            all(&mut std::iter::once(&mut **lambda).chain(args))
        }
        Node::NamedFunctionKind { args, .. } => all(&mut args.iter_mut()),
        Node::FunctionKind { kind, args } => {
            let mut found = all(&mut args.iter_mut());
            let name = kind.to_xlsx_string();
            let name = name.trim_start_matches("_xlfn.");
            let taken = match name {
                "YEAR" | "MONTH" | "DAY" | "WEEKNUM" | "ISOWEEKNUM" | "EDATE" | "EOMONTH"
                | "WORKDAY" | "WORKDAY.INTL" => 1,
                "NETWORKDAYS" | "NETWORKDAYS.INTL" | "DAYS360" | "DATEDIF" | "YEARFRAC" => 2,
                "TEXT" if args.get(1).is_some_and(shows_date) => 1,
                _ => 0,
            };
            for arg in args.iter_mut().take(taken).filter(|arg| is_single(arg)) {
                wrap(arg, &TAKEN, names);
                found = true;
            }
            let given = [
                "DATE",
                "DATEVALUE",
                "EDATE",
                "EOMONTH",
                "WORKDAY",
                "WORKDAY.INTL",
            ];
            if given.contains(&name) {
                wrap(node, &GIVEN, names);
                found = true;
            }
            found
        }
        _ => false,
    }
}

fn shows_date(format: &Node) -> bool {
    let Node::StringKind(format) = format else {
        return false;
    };
    super::value::is_moment(format) && !format.contains('[')
}

/// Whether a part of a formula is one value and no block of cells.
fn is_single(node: &Node) -> bool {
    match node {
        Node::OpSumKind { left, right, .. }
        | Node::OpProductKind { left, right, .. }
        | Node::OpPowerKind { left, right } => is_single(left) && is_single(right),
        Node::UnaryKind { right, .. } => is_single(right),
        Node::NumberKind(_)
        | Node::StringKind(_)
        | Node::ReferenceKind { .. }
        | Node::FunctionKind { .. }
        | Node::NamedVariableKind { .. }
        | Node::ImplicitIntersection { .. } => true,
        _ => false,
    }
}

/// A date of a cell as the engine counts it, and one of the engine as a cell has it. The value is worked out once.
static TAKEN: LazyLock<Node> =
    LazyLock::new(|| read("LET(day,1,IF(ISNUMBER(day),day+(day>=1)*(day<60),day))"));
static GIVEN: LazyLock<Node> =
    LazyLock::new(|| read("LET(day,1,IF(ISNUMBER(day),day-(day>=1)*(day<=60),day))"));

fn read(formula: &str) -> Node {
    use ironcalc_base::expressions::types::CellReferenceRC;
    let sheet = "Sheet1".to_owned();
    let mut parser = new_parser_english(vec![sheet.clone()], Vec::new(), Default::default());
    let row = 1;
    let column = 1;
    parser.parse(formula, &CellReferenceRC { sheet, row, column })
}

/// Puts a part of a formula in the place of the value in another.
fn wrap(node: &mut Node, around: &Node, names: &mut u32) {
    let mut around = around.clone();
    let Node::FunctionKind { args, .. } = &mut around else {
        return;
    };
    if args.len() != 3 {
        return;
    }
    *names += 1;
    let own = format!("day{names}");
    rename(&mut args[0], &own);
    rename(&mut args[2], &own);
    std::mem::swap(&mut args[1], node);
    *node = around;
}

/// Gives the variable another name, so that one inside another stays apart.
fn rename(node: &mut Node, own: &str) {
    match node {
        Node::NamedVariableKind { name, .. } => own.clone_into(name),
        Node::OpSumKind { left, right, .. }
        | Node::OpProductKind { left, right, .. }
        | Node::CompareKind { left, right, .. } => {
            rename(left, own);
            rename(right, own);
        }
        Node::ImplicitIntersection { child, .. } => rename(child, own),
        Node::FunctionKind { args, .. } => args.iter_mut().for_each(|arg| rename(arg, own)),
        _ => {}
    }
}
