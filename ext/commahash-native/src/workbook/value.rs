//! What a cell holds and how it reads.

use std::cmp::Ordering;

use ironcalc_base::expressions::token::Error;
use ironcalc_base::formatter::format::{Formatted, format_number};
use ironcalc_base::formatter::lexer::is_likely_date_number_format;
use ironcalc_base::locale::get_locale;
use ironcalc_base::number_format::{to_excel_precision, to_excel_precision_str};
use ironcalc_base::types::{Cell, FormulaValue, SpillValue};

use super::early_dates;
use super::input::{self, Conventions, Typed};

/// The value of a cell, calculated or not.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Value<'a> {
    Empty,
    Number(f64),
    Text(&'a str),
    Bool(bool),
    Error(Error),
}

pub(super) fn value_of<'a>(cell: &'a Cell, strings: &'a [String]) -> Value<'a> {
    match cell {
        Cell::EmptyCell { .. } => Value::Empty,
        Cell::BooleanCell { v, .. } => Value::Bool(*v),
        Cell::NumberCell { v, .. } => Value::Number(*v),
        Cell::ErrorCell { ei, .. } => Value::Error(ei.clone()),
        Cell::SharedString { si, .. } => {
            let text = usize::try_from(*si).ok().and_then(|i| strings.get(i));
            Value::Text(text.map_or("", String::as_str))
        }
        Cell::CellFormula { v, .. } | Cell::ArrayFormula { v, .. } => match v {
            FormulaValue::Unevaluated => Value::Empty,
            FormulaValue::Boolean(v) => Value::Bool(*v),
            FormulaValue::Number(v) => Value::Number(*v),
            FormulaValue::Text(v) => Value::Text(v),
            FormulaValue::Error { ei, .. } => Value::Error(ei.clone()),
        },
        Cell::SpillCell { v, .. } => match v {
            SpillValue::Boolean(v) => Value::Bool(*v),
            SpillValue::Number(v) => Value::Number(*v),
            SpillValue::Text(v) => Value::Text(v),
            SpillValue::Error(v) => Value::Error(v.clone()),
        },
    }
}

/// Whether a number format shows a date or a time.
pub(super) fn is_moment(format: &str) -> bool {
    !format.eq_ignore_ascii_case("general") && is_likely_date_number_format(format)
}

pub(super) fn is_money(format: &str) -> bool {
    ['€', '$', '£', '¥', '₹', '₽', '₩']
        .iter()
        .any(|sign| format.contains(*sign))
}

/// A number as its format shows it, with the color the format gives it.
pub(super) fn show_number(value: f64, format: &str) -> Formatted {
    match get_locale("en") {
        Ok(locale) if (0.0..61.0).contains(&value) && is_moment(format) => {
            early_dates::show(value, format, locale)
        }
        Ok(locale) => format_number(value, format, locale),
        Err(_) => Formatted {
            text: value.to_string(),
            color: None,
            error: None,
        },
    }
}

/// A value as the cell shows it.
pub(super) fn show(value: &Value<'_>, format: &str) -> String {
    match value {
        Value::Empty => String::new(),
        Value::Number(value) => {
            let shown = show_number(*value, format);
            match shown.error {
                // Days before the first one and formats that make no sense.
                Some(_) => plain_number(*value),
                None => shown.text,
            }
        }
        Value::Text(text) => (*text).to_owned(),
        Value::Bool(value) => if *value { "TRUE" } else { "FALSE" }.to_owned(),
        Value::Error(error) => error.to_string(),
    }
}

/// A number with all the digits that count.
pub(super) fn plain_number(value: f64) -> String {
    to_excel_precision_str(value)
}

/// A number without the noise of adding fractions.
pub(super) fn rounded(value: f64) -> f64 {
    to_excel_precision(value, 15)
}

/// The text a person would type to get this value in a cell with this format.
pub(super) fn typed_text(
    value: &Value<'_>,
    format: &str,
    quoted: bool,
    conventions: Conventions,
) -> String {
    match value {
        Value::Number(number) => typed_number(*number, format, conventions),
        Value::Text(text) => {
            let is_text = || {
                let read = input::read(text, conventions);
                matches!(read, Typed::Text { .. } | Typed::Empty)
            };
            let stays = (format == "@" || is_text()) && !text.starts_with('\'');
            if quoted || !stays {
                format!("'{text}")
            } else {
                (*text).to_owned()
            }
        }
        value => show(value, "general"),
    }
}

fn typed_number(number: f64, format: &str, conventions: Conventions) -> String {
    if is_moment(format) && number >= 0.0 {
        let reads_back = |text: &str| match input::read(text, conventions) {
            Typed::Number { value, .. } => (value - number).abs() < 1e-9,
            _ => false,
        };
        let candidates = [
            format,
            "yyyy-mm-dd",
            "yyyy-mm-dd hh:mm",
            "hh:mm",
            "hh:mm:ss",
            "yyyy-mm-dd hh:mm:ss",
        ];
        for format in candidates {
            let text = show_number(number, format).text;
            if reads_back(&text) {
                return text;
            }
        }
    }
    if format.contains('%') {
        return format!("{}%", plain_number(number * 100.0));
    }
    plain_number(number)
}

/// The order of values in a sorted column: numbers, texts, false, true, errors. Empty cells are not
/// part of it, they always come last.
pub(super) fn compare(a: &Value<'_>, b: &Value<'_>) -> Ordering {
    let rank = |v: &Value<'_>| match v {
        Value::Number(_) => 0,
        Value::Text(_) => 1,
        Value::Bool(_) => 2,
        Value::Error(_) => 3,
        Value::Empty => 4,
    };
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a.total_cmp(b),
        (Value::Text(a), Value::Text(b)) => crate::csv::cmp_natural_ci(a, b),
        (Value::Bool(a), Value::Bool(b)) => a.cmp(b),
        _ => rank(a).cmp(&rank(b)),
    }
}

/// What an error means, in plain words.
pub(super) fn explain(error: &Error) -> &'static str {
    match error {
        Error::DIV => "The formula divides by zero or by an empty cell.",
        Error::NA => "The value that was looked for was not found.",
        Error::NAME => "The formula uses a function or name that does not exist.",
        Error::REF => "The formula refers to cells that no longer exist.",
        Error::VALUE => "The formula got a value of the wrong kind, such as text for a number.",
        Error::NUM => "The result is not a number that can be shown.",
        Error::NULL => "The two ranges have no cell in common.",
        Error::SPILL => "The results need cells that are not empty.",
        Error::CALC => "The formula has nothing to calculate.",
        Error::CIRC => "The formula depends on its own result.",
        Error::NIMPL => "This function cannot be calculated here.",
        Error::ERROR => "The formula could not be read.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_can_be_typed_again() {
        let cases = [
            (Value::Number(0.125), "0.00%", "12.5%"),
            (Value::Number(46_053.0), "dd/mm/yyyy", "31/01/2026"),
            (Value::Number(46_053.0), "mmm yy", "2026-01-31"),
            (Value::Number(46_053.5), "dd/mm/yyyy", "2026-01-31 12:00"),
            (Value::Number(0.5), "hh:mm", "12:00"),
            (Value::Number(15.0), "dd/mm/yyyy", "15/01/1900"),
            (Value::Number(60.0), "dd/mm/yyyy", "29/02/1900"),
            (Value::Number(1234.5), "#,##0 €", "1234.5"),
            (Value::Text("007"), "general", "'007"),
            (Value::Text("007"), "@", "007"),
            (Value::Text("'tis"), "@", "''tis"),
            (Value::Text("word"), "general", "word"),
            (Value::Bool(true), "general", "TRUE"),
        ];
        let conventions = Conventions {
            day_first: true,
            decimal_comma: true,
        };
        for (value, format, expected) in cases {
            assert_eq!(
                typed_text(&value, format, false, conventions),
                expected,
                "{format}"
            );
        }
    }

    #[test]
    fn formats_show_money_and_dates() {
        let cases = [
            (1234.5, "#,##0.00 €", "1,234.50 €"),
            (1234.5, "$#,##0.00", "$1,234.50"),
            (1234.5, "\"R$\" #,##0.00", "R$ 1,234.50"),
            (0.5, "0%", "50%"),
            (46_053.0, "d mmm yyyy", "31 Jan 2026"),
            (0.604_166_666_666_666_7, "h:mm AM/PM", "2:30 PM"),
            (1.5, "[h]:mm", "36:00"),
            (-5.0, "0.00", "-5.00"),
            (12.0, "general", "12"),
            // As Excel counts, with a day that never was.
            (0.0, "dd/mm/yyyy", "00/01/1900"),
            (0.75, "yyyy-mm-dd hh:mm", "1900-01-00 18:00"),
            (0.75, "hh:mm", "18:00"),
            (1.0, "d mmm yyyy", "1 Jan 1900"),
            (31.0, "dd/mm/yyyy", "31/01/1900"),
            (59.0, "dd/mm/yyyy", "28/02/1900"),
            (60.0, "dd/mm/yyyy", "29/02/1900"),
            (60.5, "d mmm yyyy hh:mm", "29 Feb 1900 12:00"),
            (61.0, "dd/mm/yyyy", "01/03/1900"),
        ];
        for (value, format, expected) in cases {
            assert_eq!(show(&Value::Number(value), format), expected, "{format}");
        }
    }
}
