//! Text from right to left: the order its signs stand in on a line and the shapes Arabic letters take in a word.

/// Whether a sign belongs to a script written from right to left.
pub(super) fn is_rtl(c: char) -> bool {
    matches!(c, '\u{0590}'..='\u{08FF}' | '\u{FB1D}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFC}' | '\u{10800}'..='\u{10FFF}' | '\u{1E800}'..='\u{1EFFF}')
        && !matches!(c, '\u{0660}'..='\u{0669}' | '\u{06F0}'..='\u{06F9}')
}

/// Whether a letter is Arabic or of a script like it, after which numbers do not take signs such as `%` along.
fn is_arabic(c: char) -> bool {
    matches!(c, '\u{0600}'..='\u{07BF}' | '\u{0860}'..='\u{08FF}' | '\u{FB50}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFC}')
}

/// Signs that go with the number they stand next to.
fn is_unit(c: char) -> bool {
    matches!(c, '#' | '$' | '%' | '°' | '‰' | '\u{A2}'..='\u{A5}' | '\u{20A0}'..='\u{20CF}')
}

/// The places of a line's signs from left to right, each with whether it runs from right to left.
pub(super) fn visual(signs: &[char], from_right: bool) -> Vec<(usize, bool)> {
    let base = u8::from(from_right);
    // Even levels run from left to right, odd ones from right to left; numbers stay as they are inside both.
    // With each level goes the side its text counts for: numbers among such letters count for the right.
    let mut levels: Vec<Option<(u8, bool)>> = Vec::with_capacity(signs.len());
    let mut after_rtl = from_right;
    for c in signs {
        levels.push(if is_rtl(*c) {
            after_rtl = true;
            Some((1, true))
        } else if c.is_numeric() && after_rtl {
            Some((2, true))
        } else if c.is_alphanumeric() {
            after_rtl = after_rtl && c.is_numeric();
            Some((base * 2, false))
        } else {
            None
        });
    }
    // Signs in a number and next to it are part of it.
    let number = Some((2, true));
    let mut after_arabic = false;
    for at in 0..signs.len() {
        let c = signs[at];
        if c.is_alphabetic() {
            after_arabic = is_arabic(c);
        }
        let is_digit = |at: usize| levels[at] == number && signs[at].is_numeric();
        let joins = match c {
            '.' | ',' | ':' | '/' | '\u{A0}' | '٫' | '٬' => true,
            '+' | '-' => !after_arabic,
            _ => false,
        };
        let is_inside =
            joins && at > 0 && at + 1 < signs.len() && is_digit(at - 1) && is_digit(at + 1);
        let is_beside = is_unit(c)
            && !after_arabic
            && (at > 0 && levels[at - 1] == number
                || (at..signs.len())
                    .find(|next| !is_unit(signs[*next]))
                    .is_some_and(is_digit));
        if is_inside || is_beside {
            levels[at] = number;
        }
    }
    // What stands between two pieces goes with them when they agree, else with the paragraph.
    let mut at = 0;
    while at < levels.len() {
        if levels[at].is_some() {
            at += 1;
            continue;
        }
        let end = (at..levels.len())
            .find(|i| levels[*i].is_some())
            .unwrap_or(levels.len());
        let side = |level: Option<(u8, bool)>| level.map_or(from_right, |(_, right)| right);
        let before = side(at.checked_sub(1).and_then(|i| levels[i]));
        let after = side(levels.get(end).copied().flatten());
        let right = if before == after { before } else { from_right };
        levels[at..end].fill(Some((if right { 1 } else { base * 2 }, right)));
        at = end;
    }
    let levels: Vec<u8> = levels
        .into_iter()
        .map(|level| level.map_or(base, |(level, _)| level))
        .collect();
    let mut order: Vec<usize> = (0..signs.len()).collect();
    for level in (1..=2).rev() {
        let mut at = 0;
        while at < order.len() {
            let end = (at..order.len())
                .find(|i| levels[*i] < level)
                .unwrap_or(order.len());
            order[at..end].reverse();
            at = end.max(at + 1);
        }
    }
    order.into_iter().map(|at| (at, levels[at] == 1)).collect()
}

/// The bracket that closes what this one opens, for text from right to left.
pub(super) fn mirrored(c: char) -> Option<char> {
    Some(match c {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        '{' => '}',
        '}' => '{',
        '<' => '>',
        '>' => '<',
        '«' => '»',
        '»' => '«',
        _ => return None,
    })
}

/// The first of a letter's shapes (alone, last, first, middle) and whether it joins the letter after it.
fn shapes(c: char) -> Option<(u32, bool)> {
    let at = c as usize;
    let table = |first: usize, shapes: &[(u32, bool)]| shapes.get(at.checked_sub(first)?).copied();
    table(
        0x0621,
        &[
            (0xFE80, false),
            (0xFE81, false),
            (0xFE83, false),
            (0xFE85, false),
            (0xFE87, false),
            (0xFE89, true),
            (0xFE8D, false),
            (0xFE8F, true),
            (0xFE93, false),
            (0xFE95, true),
            (0xFE99, true),
            (0xFE9D, true),
            (0xFEA1, true),
            (0xFEA5, true),
            (0xFEA9, false),
            (0xFEAB, false),
            (0xFEAD, false),
            (0xFEAF, false),
            (0xFEB1, true),
            (0xFEB5, true),
            (0xFEB9, true),
            (0xFEBD, true),
            (0xFEC1, true),
            (0xFEC5, true),
            (0xFEC9, true),
            (0xFECD, true),
        ],
    )
    .or_else(|| {
        table(
            0x0641,
            &[
                (0xFED1, true),
                (0xFED5, true),
                (0xFED9, true),
                (0xFEDD, true),
                (0xFEE1, true),
                (0xFEE5, true),
                (0xFEE9, true),
                (0xFEED, false),
                (0xFEEF, false),
                (0xFEF1, true),
            ],
        )
    })
    .or(match c {
        'پ' => Some((0xFB56, true)),
        'چ' => Some((0xFB7A, true)),
        'ژ' => Some((0xFB8A, false)),
        'ک' => Some((0xFB8E, true)),
        'گ' => Some((0xFB92, true)),
        'ی' => Some((0xFBFC, true)),
        _ => None,
    })
}

/// Marks above and below letters, which do not part them.
fn is_mark(c: char) -> bool {
    matches!(c, '\u{064B}'..='\u{065F}' | '\u{0670}')
}

/// The signs to draw for a text: Arabic letters in the shapes they take, everything else as it is. The second
/// of each pair is the letter itself, for fonts without the shape. `has_both` says whether there is a sign for lam
/// and alef in one.
pub(super) fn shaped(text: &str, mut has_both: impl FnMut(char) -> bool) -> Vec<(char, char)> {
    let signs: Vec<char> = text.chars().collect();
    if !signs.iter().any(|c| matches!(c, '\u{0600}'..='\u{06FF}')) {
        return signs.into_iter().map(|c| (c, c)).collect();
    }
    let joins_next = |c: char| c == '\u{0640}' || shapes(c).is_some_and(|(_, joins)| joins);
    let joins_last = |c: char| c == '\u{0640}' || c != 'ء' && shapes(c).is_some();
    let mut out = Vec::with_capacity(signs.len());
    let mut at = 0;
    while at < signs.len() {
        let c = signs[at];
        let before = signs[..at]
            .iter()
            .rev()
            .find(|c| !is_mark(**c))
            .is_some_and(|c| joins_next(*c));
        // Lam and alef are written as one sign.
        let alef = signs
            .get(at + 1)
            .filter(|_| c == 'ل')
            .and_then(|next| match next {
                'آ' => Some(0xFEF5),
                'أ' => Some(0xFEF7),
                'إ' => Some(0xFEF9),
                'ا' => Some(0xFEFB),
                _ => None,
            });
        if let Some(sign) = alef
            .and_then(|first: u32| char::from_u32(first + u32::from(before)))
            .filter(|sign| has_both(*sign))
        {
            out.push((sign, c));
            at += 2;
            continue;
        }
        let shape = shapes(c).and_then(|(first, joins)| {
            let after = joins
                && signs[at + 1..]
                    .iter()
                    .find(|c| !is_mark(**c))
                    .is_some_and(|c| joins_last(*c));
            let before = before && c != 'ء';
            char::from_u32(first + u32::from(before) + 2 * u32::from(after))
        });
        out.push((shape.unwrap_or(c), c));
        at += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(text: &str, from_right: bool) -> String {
        let signs: Vec<char> = text.chars().collect();
        visual(&signs, from_right)
            .into_iter()
            .map(|(at, _)| signs[at])
            .collect()
    }

    #[test]
    fn signs_stand_in_the_order_they_are_seen() {
        assert_eq!(order("abc 12", false), "abc 12");
        assert_eq!(order("שלום", true), "םולש");
        assert_eq!(order("שלום 123 abc", true), "abc 123 םולש");
        assert_eq!(order("say שלום עולם now", false), "say םלוע םולש now");
        assert_eq!(order("", true), "");
    }

    #[test]
    fn numbers_keep_their_signs() {
        for number in [
            "12.5",
            "10:30",
            "1,234.50",
            "24/12/2026",
            "1\u{A0}000",
            "10-20",
            "50%",
            "$50",
            "€1,50",
        ] {
            assert_eq!(
                order(&format!("שלום {number} עולם"), true),
                format!("םלוע {number} םולש")
            );
        }
        assert_eq!(order("abc שלום 12.5 def", false), "abc 12.5 םולש def");
        // After Arabic, only what is inside of a number belongs to it.
        assert_eq!(order("سعر 12.50 ريال", true), "لاير 12.50 رعس");
        assert_eq!(order("سعر 50%", true), "%50 رعس");
        // A full stop ends the sentence, not the number.
        assert_eq!(order("שלום 12.", true), ".12 םולש");
    }

    #[test]
    fn arabic_letters_join() {
        let drawn = |text: &str, has_both: bool| -> String {
            let signs = shaped(text, |_| has_both).into_iter();
            signs.map(|(c, _)| c).collect()
        };
        assert_eq!(drawn("سلام ab", true), "\u{FEB3}\u{FEFC}\u{FEE1} ab");
        assert_eq!(drawn("بيت", true), "\u{FE91}\u{FEF4}\u{FE96}");
        // Without the sign for both, lam and alef are drawn one after the other.
        assert_eq!(drawn("سلام", false), "\u{FEB3}\u{FEE0}\u{FE8E}\u{FEE1}");
    }
}
