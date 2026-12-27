//! Texts a spreadsheet may take for a number: amounts of money, dates, times, fractions. Many of them
//! are read differently from region to region (`1/2/2025` is in January or in February), so the
//! evaluator does not read them; it only tells them from texts that are never a number (`A12`).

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

/// Whether a spreadsheet may read `text` as a number of some kind in some region. In doubt it may.
///
/// Never one without a digit: `-`, `/`, `.` and `%` part or mark the digits of an amount, a date or a
/// time in every region, and are none themselves. A month's name needs a day or a year beside it.
pub(super) fn may_be_number(text: &str) -> bool {
    let text = text.trim().to_lowercase();
    if !text.contains(|c: char| c.is_ascii_digit()) {
        return false;
    }
    let sign = |c: char| match c {
        '.' | ',' | '\'' | ':' | '-' | '/' | '+' | '(' | ')' | '%' | '$' => true,
        c => !c.is_ascii() || c.is_ascii_alphanumeric() || c.is_whitespace(),
    };
    if !text.chars().all(sign) {
        return false;
    }
    let Some(month) = words_fit(&text) else {
        return false;
    };
    // Each run without a space or a colon: the date, the time, the amount.
    let parts: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || c == ':')
        .filter(|p| p.contains(|c: char| c.is_ascii_digit()))
        .collect();
    let digits = |p: &str| p.bytes().all(|b| b.is_ascii_digit());
    // `090 123 4567`: a space between digits parts thousands only.
    let apart = !month
        && !text.contains(':')
        && parts
            .windows(2)
            .any(|w| digits(w[0]) && digits(w[1]) && w[1].len() != 3);
    !apart && parts.iter().all(|p| groups_fit(p))
}

/// Whether the words of a text are those of a number, and if so whether one is a month: a month's name,
/// `e` between digits, `a`, `am`, `p` and `pm` behind a digit.
fn words_fit(text: &str) -> Option<bool> {
    let chars: Vec<char> = text.chars().collect();
    let digit = |i: Option<usize>| {
        i.and_then(|i| chars.get(i))
            .is_some_and(char::is_ascii_digit)
    };
    let mut month = false;
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].is_alphabetic() {
            i += 1;
            continue;
        }
        let from = i;
        while i < chars.len() && chars[i].is_alphabetic() {
            i += 1;
        }
        let word: String = chars[from..i].iter().collect();
        let before = chars[..from].iter().rposition(|c| !c.is_whitespace());
        let fits = match word.as_str() {
            "e" => {
                let signed = matches!(chars.get(i), Some('+' | '-'));
                digit(from.checked_sub(1)) && digit(Some(i + usize::from(signed)))
            }
            "a" | "am" | "p" | "pm" => digit(before),
            w => {
                let named = MONTHS.iter().any(|m| *m == w || m[..3] == *w);
                month |= named;
                named
            }
        };
        if !fits {
            return None;
        }
    }
    Some(month)
}

/// Whether the groups of digits in `part` can be those of a date (`2025-01-31`, `1.2.25`) or of one
/// amount (`-1.234.567,5`, `1e-5`).
fn groups_fit(part: &str) -> bool {
    let part = part.trim_start_matches(|c: char| !c.is_alphanumeric());
    // The exponent is no group of a date.
    let part = part.split_once('e').map_or(part, |(n, e)| {
        match e.starts_with(|c: char| c.is_ascii_digit() || c == '+' || c == '-') {
            true => n,
            false => part,
        }
    });
    let groups = |seps: &[char]| -> Vec<usize> {
        part.split(seps)
            .map(|g| g.chars().filter(char::is_ascii_digit).count())
            .filter(|n| *n > 0)
            .collect()
    };
    let date = groups(&['-', '/', '.']);
    let dated = date.len() <= 3
        && date.iter().all(|n| *n <= 4)
        && date.iter().filter(|n| **n > 2).count() <= 1;
    if groups(&['-', '/']).len() > 1 {
        return dated;
    }
    let points = groups(&['.']);
    points.len() <= 2 || dated || points[1..].iter().all(|n| *n == 3)
}

#[cfg(test)]
mod tests {
    use super::may_be_number;

    #[test]
    fn amounts_dates_and_times_may_be_numbers() {
        for t in [
            "5",
            "-5",
            "+5",
            "(5)",
            "$5",
            "-$5",
            "$1,200",
            "5%",
            "5 %",
            "%5",
            "€5",
            "5 €",
            "5 ₫",
            "1.234,57",
            "1,234.57",
            "1.234.567",
            "1.234.567.890",
            "1'234",
            "1 234 567",
            "1e5",
            "1E+05",
            "1.5e-5",
            "0901234567",
            "1/2/2025",
            "1-2-25",
            "1.2.2025",
            "2025-01-01",
            "2025/1/1",
            "2025-07",
            "12/2025",
            "5 Jan",
            "Jan-25",
            "January 5, 2025",
            "5-may-2025",
            "10:30",
            "10:30:15",
            "1:05 PM",
            "5 p",
            "5pm",
            "1/2/2025 10:30",
            "2025-01-01 8:00 AM",
            "1 1/2",
            " 12 ",
        ] {
            assert!(may_be_number(t), "{t}");
        }
    }

    #[test]
    fn codes_and_words_are_no_numbers() {
        for t in [
            "",
            "abc",
            "A12",
            "P-01",
            "E5",
            "E-5",
            "5e",
            "PM5",
            "SP 01",
            "090-123-4567",
            "090 123 4567",
            "1.2.3.4",
            "192.168.1.10",
            "12-34-56-78",
            "123-456",
            "1/2/3/4",
            "5 kg",
            "12abc",
            "#12",
            "12*",
            "1_2",
            "a@1",
            "5?",
            "Q1 2025",
            "R2D2",
            "5 Janet",
        ] {
            assert!(!may_be_number(t), "{t}");
        }
    }
}
