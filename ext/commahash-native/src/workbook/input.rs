//! What a person types into a cell: numbers, money, percentages, dates, times, true and false.

use std::sync::OnceLock;

use ironcalc_base::expressions::token::Error;
use ironcalc_base::formatter::dates::date_to_serial_number;

/// How the system of the user writes dates and numbers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Conventions {
    /// Whether `1/2/2026` is the first of February.
    pub(super) day_first: bool,
    /// Whether `1,234` is a bit more than one.
    pub(super) decimal_comma: bool,
}

impl Conventions {
    /// Those of the system, as they are when the first workbook opens.
    pub(super) fn of_system() -> Self {
        static SYSTEM: OnceLock<Conventions> = OnceLock::new();
        *SYSTEM.get_or_init(|| {
            system_formats().map_or_else(Self::default, |(date, decimal)| Self::of(&date, &decimal))
        })
    }

    /// Those of a date format, like `dd/MM/yyyy` or `%d/%m/%Y`, and a decimal sign.
    fn of(date: &str, decimal: &str) -> Self {
        let date = date.to_lowercase();
        let day = date.find(['d', 'e']);
        Self {
            day_first: day.is_some_and(|day| date.find('m').is_some_and(|month| day < month)),
            decimal_comma: decimal == ",",
        }
    }
}

/// The short date format and the decimal sign of the system.
#[cfg(windows)]
fn system_formats() -> Option<(String, String)> {
    let user = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    let formats = user.open_subkey(r"Control Panel\International").ok()?;
    Some((
        formats.get_value("sShortDate").ok()?,
        formats.get_value("sDecimal").ok()?,
    ))
}

/// The short date format and the decimal sign of the system, from `LC_TIME`, `LC_NUMERIC` or `LANG`.
#[cfg(not(windows))]
fn system_formats() -> Option<(String, String)> {
    let mut locale = std::process::Command::new("locale");
    let told = locale.args(["d_fmt", "decimal_point"]).output().ok()?;
    let told = String::from_utf8_lossy(&told.stdout);
    let mut lines = told.lines().map(str::to_owned);
    Some((lines.next()?, lines.next()?))
}

/// What typed text means.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Typed {
    Empty,
    /// A formula without its `=`.
    Formula(String),
    Number {
        value: f64,
        /// The number format it was typed in, if it was not a plain number.
        format: Option<String>,
        kind: NumberKind,
    },
    Bool(bool),
    Error(Error),
    Text {
        text: String,
        /// It would mean something else without an apostrophe in front.
        quoted: bool,
    },
}

/// What sort of number was typed. A cell that already shows this sort keeps its own format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NumberKind {
    Plain,
    Percent,
    Money,
    Moment,
}

fn number(value: f64, format: Option<&str>, kind: NumberKind) -> Typed {
    Typed::Number {
        value,
        format: format.map(str::to_owned),
        kind,
    }
}

/// Reads what was typed.
pub(super) fn read(typed: &str, conventions: Conventions) -> Typed {
    if let Some(text) = typed.strip_prefix('\'') {
        return Typed::Text {
            text: text.to_owned(),
            quoted: !matches!(read_plain(text, conventions), Typed::Text { .. }),
        };
    }
    read_plain(typed, conventions)
}

fn read_plain(typed: &str, conventions: Conventions) -> Typed {
    if typed.is_empty() {
        return Typed::Empty;
    }
    let text = typed.trim();
    if let Some(formula) = text.strip_prefix('=')
        && !formula.trim().is_empty()
    {
        return Typed::Formula(formula.trim().to_owned());
    }
    // No number or date is this long.
    if text.len() <= 64 && !text.is_empty() {
        if let Some(number) = read_number(text, conventions.decimal_comma) {
            return number;
        }
        if let Some(moment) = read_moment(text, conventions.day_first) {
            return moment;
        }
        if text.eq_ignore_ascii_case("true") {
            return Typed::Bool(true);
        }
        if text.eq_ignore_ascii_case("false") {
            return Typed::Bool(false);
        }
        if let Some(error) = read_error(text) {
            return Typed::Error(error);
        }
    }
    Typed::Text {
        text: typed.to_owned(),
        quoted: false,
    }
}

/// The error a name such as `#N/A` stands for.
pub(super) fn read_error(text: &str) -> Option<Error> {
    let all = [
        Error::REF,
        Error::NAME,
        Error::VALUE,
        Error::DIV,
        Error::NA,
        Error::NUM,
        Error::NULL,
        Error::SPILL,
        Error::CALC,
        Error::CIRC,
        Error::ERROR,
    ];
    if !text.starts_with('#') {
        return None;
    }
    all.into_iter()
        .find(|e| e.to_string().eq_ignore_ascii_case(text))
}

/// The digits of a number without its separators, how many are decimals and whether thousands were
/// separated.
struct Digits {
    value: f64,
    decimals: usize,
    grouped: bool,
}

fn read_digits(text: &str, decimal_comma: bool) -> Option<Digits> {
    let is_space = |c: char| matches!(c, '\u{A0}' | '\u{202F}');
    let (mantissa, exponent) = match text.find(['e', 'E']) {
        Some(at) => (&text[..at], &text[at + 1..]),
        None => (text, ""),
    };
    let has_exponent = mantissa.len() < text.len();
    if has_exponent {
        let digits = exponent.strip_prefix(['+', '-']).unwrap_or(exponent);
        if digits.is_empty() || digits.len() > 3 || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
    }
    let allowed = |c: char| c.is_ascii_digit() || matches!(c, '.' | ',') || is_space(c);
    if !mantissa.contains(|c: char| c.is_ascii_digit()) || !mantissa.chars().all(allowed) {
        return None;
    }
    let commas = mantissa.matches(',').count();
    let dots = mantissa.matches('.').count();
    let last_comma = mantissa.rfind(',');
    let last_dot = mantissa.rfind('.');
    // Which sign is the decimal one: the last if there are both, otherwise a dot, or a comma if the
    // system writes it so or it cannot separate thousands.
    let thousands = |comma: usize| mantissa.len() - comma == 4 && !mantissa.starts_with("0,");
    let decimal = match (last_comma, last_dot) {
        (Some(comma), Some(dot)) if comma > dot => ',',
        (Some(comma), None) if commas == 1 && (decimal_comma || !thousands(comma)) => ',',
        (Some(_), None) if mantissa.starts_with(',') => return None,
        _ => '.',
    };
    let group = if decimal == ',' { '.' } else { ',' };
    if (if decimal == ',' { commas } else { dots }) > 1 {
        return None;
    }
    let (whole, fraction) = mantissa.split_once(decimal).unwrap_or((mantissa, ""));
    if !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let is_group = |c: char| c == group || is_space(c);
    let grouped = whole.contains(is_group);
    if grouped {
        let mut parts = whole.split(is_group);
        let first = parts.next()?;
        if first.is_empty() || first.len() > 3 || !parts.all(|p| p.len() == 3) {
            return None;
        }
    }
    let mut plain: String = whole.chars().filter(|c| c.is_ascii_digit()).collect();
    // More digits than a number can hold: a card or account number, which stays text.
    if plain.trim_start_matches('0').len() > 15 && !has_exponent {
        return None;
    }
    plain.push('.');
    plain.push_str(fraction);
    plain.push('0');
    if has_exponent {
        plain.push('e');
        plain.push_str(exponent);
    }
    let value: f64 = plain.parse().ok()?;
    value.is_finite().then_some(Digits {
        value,
        decimals: fraction.len(),
        grouped,
    })
}

/// The signs of money, and how amounts in it are shown before and after the number.
const MONEY: [(&str, &str, &str); 5] = [
    ("€", "€#,##0", "#,##0{} €"),
    // Before the sign it ends with.
    ("R$", "\"R$\" #,##0", "#,##0{} \"R$\""),
    ("$", "$#,##0", "#,##0{} $"),
    ("£", "£#,##0", "#,##0{} £"),
    ("¥", "¥#,##0", "#,##0{} ¥"),
];

fn read_number(text: &str, decimal_comma: bool) -> Option<Typed> {
    let (text, negative) = match text.strip_prefix('(').and_then(|t| t.strip_suffix(')')) {
        Some(inner) => (inner.trim(), true),
        None => (text, false),
    };
    let sign = |text: &str| -> Option<(bool, usize)> {
        match text.chars().next()? {
            '-' | '\u{2212}' => Some((true, text.chars().next()?.len_utf8())),
            '+' => Some((false, 1)),
            _ => None,
        }
    };
    let mut minus = negative;
    let mut rest = text;
    if let Some((negative, len)) = sign(rest).filter(|_| !negative) {
        minus = negative;
        rest = &rest[len..];
    }

    let mut money = None;
    for (symbol, before, after) in MONEY {
        if let Some(amount) = rest.strip_prefix(symbol) {
            money = Some(before.to_owned() + "{}");
            rest = amount.trim_start();
            if let Some((negative, len)) = sign(rest).filter(|_| !minus) {
                minus = negative;
                rest = &rest[len..];
            }
        } else if let Some(amount) = rest.strip_suffix(symbol) {
            money = Some(after.to_owned());
            rest = amount.trim_end();
        } else {
            continue;
        }
        break;
    }
    let percent = rest.strip_suffix('%').filter(|_| money.is_none());
    if let Some(amount) = percent {
        rest = amount.trim_end();
    }
    let digits = read_digits(rest, decimal_comma)?;
    let mut value = if minus { -digits.value } else { digits.value };
    if value == 0.0 {
        value = 0.0;
    }
    if percent.is_some() {
        let format = if digits.decimals == 0 { "0%" } else { "0.00%" };
        // Dividing the digits keeps 0.1% from becoming 0.0010000000000000002.
        return Some(number(value / 100.0, Some(format), NumberKind::Percent));
    }
    if let Some(format) = money {
        let decimals = if digits.decimals == 0 { "" } else { ".00" };
        let format = format.replace("{}", decimals);
        return Some(number(value, Some(&format), NumberKind::Money));
    }
    let format = if rest.contains(['e', 'E']) {
        Some("0.00E+00")
    } else if digits.grouped && digits.decimals == 0 {
        Some("#,##0")
    } else if digits.grouped {
        Some("#,##0.00")
    } else {
        None
    };
    Some(number(value, format, NumberKind::Plain))
}

const MONTHS: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];

/// The month a name or its first letters stand for.
pub(super) fn month(name: &str) -> Option<u32> {
    let name = name.trim_end_matches('.').to_lowercase();
    if name.len() < 3 {
        return None;
    }
    let index = MONTHS
        .iter()
        .position(|m| *m == name || name.len() <= 4 && m.starts_with(&name))?;
    u32::try_from(index + 1).ok()
}

/// A date, a time, or both.
fn read_moment(text: &str, day_first: bool) -> Option<Typed> {
    if let Some((time, format)) = read_time(text) {
        return Some(number(time, Some(format), NumberKind::Moment));
    }
    if let Some((date, format)) = read_date(text, day_first) {
        return Some(number(f64::from(date), Some(format), NumberKind::Moment));
    }
    // The time follows the date after a space, or a T as in 2026-01-31T14:30.
    let splits = text.char_indices().filter(|(_, c)| matches!(c, ' ' | 'T'));
    for (at, _) in splits {
        let Some((date, format)) = read_date(text[..at].trim_end(), day_first) else {
            continue;
        };
        let time = text[at + 1..].trim().trim_end_matches('Z');
        if let Some((time, _)) = read_time(time).filter(|(time, _)| *time < 1.0) {
            let format = format!("{format} hh:mm");
            return Some(number(
                f64::from(date) + time,
                Some(&format),
                NumberKind::Moment,
            ));
        }
    }
    None
}

/// A time as a part of a day.
fn read_time(text: &str) -> Option<(f64, &'static str)> {
    let lower = text.to_lowercase();
    let (clock, half) = if let Some(clock) = lower.strip_suffix("am") {
        (clock.trim_end(), Some(0))
    } else if let Some(clock) = lower.strip_suffix("pm") {
        (clock.trim_end(), Some(12))
    } else {
        (lower.as_str(), None)
    };
    let mut parts = clock.split(':');
    let whole = |part: &str, most: u32| -> Option<u32> {
        let digits =
            !part.is_empty() && part.len() <= 4 && part.bytes().all(|b| b.is_ascii_digit());
        part.parse().ok().filter(|n| digits && *n <= most)
    };
    let mut hours = whole(parts.next()?, 9999)?;
    let minutes = whole(parts.next()?, 59)?;
    let seconds = match parts.next() {
        Some(seconds) => Some(seconds.parse::<f64>().ok().filter(|s| {
            seconds.starts_with(|c: char| c.is_ascii_digit()) && (0.0..60.0).contains(s)
        })?),
        None => None,
    };
    if parts.next().is_some() {
        return None;
    }
    if let Some(half) = half {
        if !(1..=12).contains(&hours) {
            return None;
        }
        hours = hours % 12 + half;
    }
    let total = f64::from(hours * 60 + minutes) * 60.0 + seconds.unwrap_or(0.0);
    let format = match (hours >= 24, half.is_some(), seconds.is_some()) {
        (true, _, false) => "[h]:mm",
        (true, _, true) => "[h]:mm:ss",
        (_, true, false) => "h:mm AM/PM",
        (_, true, true) => "h:mm:ss AM/PM",
        (_, _, false) => "hh:mm",
        (_, _, true) => "hh:mm:ss",
    };
    Some((total / 86_400.0, format))
}

fn read_date(text: &str, day_first: bool) -> Option<(i32, &'static str)> {
    let parts: Vec<&str> = text
        .split(['/', '-', '.', ' ', ','])
        .filter(|p| !p.is_empty())
        .collect();
    let [a, b, c] = parts[..] else {
        return None;
    };
    let whole = |part: &str| -> Option<u32> {
        let digits = part.len() <= 4 && part.bytes().all(|b| b.is_ascii_digit());
        part.parse().ok().filter(|_| digits)
    };
    let year = |part: &str| -> Option<i32> {
        let year = i32::try_from(whole(part)?).ok()?;
        match part.len() {
            2 if year < 30 => Some(2000 + year),
            2 => Some(1900 + year),
            4 if year >= 1900 => Some(year),
            _ => None,
        }
    };
    let serial = |day: u32, month: u32, year: i32| {
        ((1..=12).contains(&month) && (1..=31).contains(&day))
            .then(|| date_to_serial_number(day, month, year).ok())?
    };

    if let Some(month) = month(b) {
        return Some((serial(whole(a)?, month, year(c)?)?, "d mmm yyyy"));
    }
    if let Some(month) = month(a) {
        return Some((serial(whole(b)?, month, year(c)?)?, "d mmm yyyy"));
    }
    // Only one kind of separator: 1/2-2026 is no date.
    let mut signs = text.chars().filter(|c| !c.is_ascii_digit());
    let sign = signs.next()?;
    if signs.next() != Some(sign) || signs.next().is_some() || matches!(sign, ' ' | ',') {
        return None;
    }
    if a.len() == 4 {
        let date = serial(whole(c)?, whole(b)?, year(a)?)?;
        let format = if sign == '/' {
            "yyyy/mm/dd"
        } else {
            "yyyy-mm-dd"
        };
        return Some((date, format));
    }
    let (first, second, year) = (whole(a)?, whole(b)?, year(c)?);
    let day_first = day_first || sign == '.' || first > 12;
    if day_first && second <= 12 {
        let format = match sign {
            '.' => "dd.mm.yyyy",
            '-' => "dd-mm-yyyy",
            _ => "dd/mm/yyyy",
        };
        return Some((serial(first, second, year)?, format));
    }
    Some((serial(second, first, year)?, "m/d/yyyy"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PORTUGUESE: Conventions = Conventions {
        day_first: true,
        decimal_comma: true,
    };

    fn value(text: &str) -> Option<(f64, Option<String>)> {
        match read(text, Conventions::default()) {
            Typed::Number { value, format, .. } => Some((value, format)),
            _ => None,
        }
    }

    #[test]
    fn numbers_are_read_as_people_write_them() {
        let cases = [
            ("12", 12.0, None),
            ("-1.5", -1.5, None),
            ("12,5", 12.5, None),
            ("0,125", 0.125, None),
            ("-0,125", -0.125, None),
            ("1,234", 1234.0, Some("#,##0")),
            ("1,234.50", 1234.5, Some("#,##0.00")),
            ("1.234,56", 1234.56, Some("#,##0.00")),
            ("(5)", -5.0, None),
            ("1e5", 100_000.0, Some("0.00E+00")),
            ("12%", 0.12, Some("0%")),
            ("12.5 %", 0.125, Some("0.00%")),
            ("$5.50", 5.5, Some("$#,##0.00")),
            ("-$5", -5.0, Some("$#,##0")),
            ("5 €", 5.0, Some("#,##0 €")),
            ("5 R$", 5.0, Some("#,##0 \"R$\"")),
            ("€1,234.50", 1234.5, Some("€#,##0.00")),
            ("1.234,50 €", 1234.5, Some("#,##0.00 €")),
            ("007", 7.0, None),
        ];
        for (text, expected, format) in cases {
            let (value, shown) = value(text).unwrap_or_else(|| panic!("{text} is no number"));
            assert!((value - expected).abs() < 1e-12, "{text}: {value}");
            assert_eq!(shown.as_deref(), format, "{text}");
        }
    }

    #[test]
    fn dates_and_times_are_read() {
        let day = 46_053.0; // 31 January 2026
        let cases = [
            ("2026-01-31", day, "yyyy-mm-dd"),
            ("1/31/2026", day, "m/d/yyyy"),
            ("31/1/2026", day, "dd/mm/yyyy"),
            ("31.01.2026", day, "dd.mm.yyyy"),
            ("31-Jan-2026", day, "d mmm yyyy"),
            ("Jan 31, 2026", day, "d mmm yyyy"),
            ("31 january 26", day, "d mmm yyyy"),
            ("14:30", 14.5 / 24.0, "hh:mm"),
            ("2:30 pm", 14.5 / 24.0, "h:mm AM/PM"),
            ("36:00", 1.5, "[h]:mm"),
            ("2026-01-31 12:00", day + 0.5, "yyyy-mm-dd hh:mm"),
            ("2026-01-31T12:00:00Z", day + 0.5, "yyyy-mm-dd hh:mm"),
        ];
        for (text, expected, format) in cases {
            let (value, shown) = value(text).unwrap_or_else(|| panic!("{text} is no date"));
            assert!((value - expected).abs() < 1e-9, "{text}: {value}");
            assert_eq!(shown.as_deref(), Some(format), "{text}");
        }
    }

    #[test]
    fn the_system_decides_what_can_be_read_in_two_ways() {
        for (date, decimal, day_first, decimal_comma) in [
            ("dd/MM/yyyy", ",", true, true),
            ("M/d/yyyy", ".", false, false),
            ("yyyy-MM-dd", ",", false, true),
            ("%d/%m/%Y", ",", true, true),
            ("%-d.%-m.%Y", ",", true, true),
            ("%m/%d/%Y", ".", false, false),
        ] {
            let expected = Conventions {
                day_first,
                decimal_comma,
            };
            assert_eq!(Conventions::of(date, decimal), expected, "{date}");
        }
        let first_of_february = 46_054.0;
        for (text, expected) in [
            ("1/2/2026", first_of_february),
            ("0,125", 0.125),
            ("1,234", 1.234),
            ("1.234,5", 1234.5),
            ("1,234.5", 1234.5),
            ("1,234,567", 1_234_567.0),
            // As numbers are shown and edited here.
            ("1.234", 1.234),
        ] {
            let read = read(text, PORTUGUESE);
            assert!(
                matches!(read, Typed::Number { value, .. } if value == expected),
                "{text}: {read:?}"
            );
        }
    }

    #[test]
    fn everything_else_is_text() {
        for text in [
            "hello",
            "1/2",
            "12.34.56",
            "30/2/2026",
            "+351 912 345 678",
            "4111111111111111",
            "1,23,4",
            "e5",
            "=",
            " ",
            "25:61",
            "12 apples",
            "販売",
            "$",
            "%",
            "-",
            "1-2/2026",
        ] {
            let read = read(text, Conventions::default());
            let expected = Typed::Text {
                text: text.to_owned(),
                quoted: false,
            };
            assert_eq!(read, expected, "{text}");
        }
    }

    #[test]
    fn an_apostrophe_makes_text() {
        let text = |text: &str, quoted| Typed::Text {
            text: text.to_owned(),
            quoted,
        };
        let read = |typed: &str| read(typed, Conventions::default());
        assert_eq!(read("'007"), text("007", true));
        assert_eq!(read("'=A1"), text("=A1", true));
        assert_eq!(read("'word"), text("word", false));
        assert_eq!(read("TRUE"), Typed::Bool(true));
        assert_eq!(read("#n/a"), Typed::Error(Error::NA));
        assert_eq!(read("= A1 "), Typed::Formula("A1".to_owned()));
    }
}
