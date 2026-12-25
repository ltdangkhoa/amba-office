//! A formula as a person types it, in the form a file has it in: `,` between arguments and `.` for
//! the decimals, whatever the signs of the person.
//!
//! `render-ts/src/edit/typedFormula.ts` does the same, and both read the cases of
//! `tests/fixtures/typed_formulas.json`.

use std::borrow::Cow;

use super::NumberLocale;

/// `formula` (with or without its `=`), typed with the signs `n`, as it is stored.
///
/// The stored form has no `;` but in braces, texts and names, so one elsewhere says that the
/// formula is typed in the local form: it stands between arguments, and where the decimal sign is a
/// comma, a comma in a number is that sign (`=IF(A1;1,5;2)` is `=IF(A1,1.5,2)`). Without a `;` a comma
/// in a call of a function stands between arguments (`=ROUND(1,5)`), and one outside every call is a
/// decimal sign (`=A1*1,5`, `=A1*(1+0,5)`). A stored formula comes back as it is.
///
/// A point is never converted, as a stored formula that is opened again has points for its decimals:
/// `=A1*1.000` is A1 times 1, also for a person who groups thousands with a point. Only decimals behind
/// it say that its points group (`=A1*1.234,5` is `=A1*1234.5`).
pub fn stored_formula(formula: &str, n: NumberLocale) -> String {
    let chars: Vec<char> = formula.chars().collect();
    let depths = code(&chars);
    let local = (0..chars.len()).any(|i| chars[i] == ';' && depths[i].is_some());
    let mut out: Vec<char> = Vec::with_capacity(chars.len());
    // Where the last decimal comma stood: a number has one only.
    let mut decimal = None;
    for (i, &c) in chars.iter().enumerate() {
        match (c, depths[i]) {
            (';', Some(_)) => out.push(','),
            (',', Some(depth)) if n.decimal() == ',' && (local || depth == 0) => {
                match digits_before(&chars, i, decimal) {
                    Some(dots) if number_goes_on(&chars, i + 1) => {
                        // `1.234,5`: the points stand between thousands.
                        let int = out.split_off(out.len() - dots);
                        out.extend(int.into_iter().filter(|&c| c != '.'));
                        out.push('.');
                        decimal = Some(i);
                    }
                    _ => out.push(','),
                }
            }
            _ => out.push(c),
        }
    }
    out.into_iter().collect()
}

/// `formula` of an operation as it is stored: a `;` between its arguments becomes `,`.
///
/// The numbers of an operation have a `.`, so nothing says what a comma in a number is beside such a
/// `;`: `IF(A1;1,5;2)` could be 1.5, or 1 and 5. That is refused.
pub(crate) fn operation_formula(formula: &str) -> Result<Cow<'_, str>, String> {
    if !formula.contains(';') {
        return Ok(Cow::Borrowed(formula));
    }
    let chars: Vec<char> = formula.chars().collect();
    let depths = code(&chars);
    if !(0..chars.len()).any(|i| chars[i] == ';' && depths[i].is_some()) {
        return Ok(Cow::Borrowed(formula));
    }
    let stored = stored_formula(formula, NumberLocale::EN_US);
    if stored != stored_formula(formula, NumberLocale::VI_VN) {
        return Err(format!(
            "formula '{formula}' has ';' between its arguments and ',' in a number, which can mean two \
             things: write ',' between arguments and '.' for decimals, as in IF(A1,1.5,2)"
        ));
    }
    Ok(Cow::Owned(stored))
}

/// The number of calls of a function around each character; `None` in a text, a quoted name, brackets and
/// braces, which are stored as they are typed.
fn code(chars: &[char]) -> Vec<Option<usize>> {
    let mut depths = vec![None; chars.len()];
    // For each open parenthesis whether it is a call.
    let mut open = Vec::new();
    let mut depth = 0usize;
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '"' | '\'' => i = after_quote(chars, i),
            '[' => i = after_brackets(chars, i),
            '{' => i = after_braces(chars, i),
            c => {
                match c {
                    '(' => {
                        open.push(is_call(&chars[..i]));
                        depth += usize::from(open.last() == Some(&true));
                    }
                    ')' => depth -= usize::from(open.pop() == Some(true)),
                    _ => {}
                }
                depths[i] = Some(depth);
                i += 1;
            }
        }
    }
    depths
}

/// Whether a parenthesis behind `before` holds the arguments of a call: a name stands there, or the call
/// that gives the function (`LAMBDA(x,x)(1,5)`).
fn is_call(before: &[char]) -> bool {
    let last = before.iter().rev().find(|c| !c.is_whitespace());
    last.is_some_and(|&c| c.is_alphanumeric() || matches!(c, '_' | '.' | ')'))
}

/// A doubled quote closes one text and opens the next, which comes to the same.
fn after_quote(chars: &[char], from: usize) -> usize {
    let close = chars[from + 1..].iter().position(|&c| c == chars[from]);
    close.map_or(chars.len(), |n| from + n + 2)
}

fn after_brackets(chars: &[char], from: usize) -> usize {
    let (mut i, mut open) = (from, 0);
    while i < chars.len() {
        match chars[i] {
            // The next one belongs to the name of a column.
            '\'' => i += 1,
            '[' => open += 1,
            ']' => open -= 1,
            _ => {}
        }
        i += 1;
        if open == 0 {
            break;
        }
    }
    i.min(chars.len())
}

fn after_braces(chars: &[char], from: usize) -> usize {
    let mut i = from + 1;
    while i < chars.len() {
        match chars[i] {
            '"' => i = after_quote(chars, i),
            '}' => return i + 1,
            _ => i += 1,
        }
    }
    i
}

fn in_word(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '.' | '$' | '\\')
}

/// The length of the digits before the comma at `at` when they can have decimals: a number that has
/// none yet, or nothing where a value begins (`=A1*,5`).
fn digits_before(chars: &[char], at: usize, decimal: Option<usize>) -> Option<usize> {
    let start = (0..at)
        .rev()
        .take_while(|&i| in_word(chars[i]))
        .last()
        .unwrap_or(at);
    let before = start.checked_sub(1);
    if start == at {
        let value = before.is_none_or(|i| "=(;+-*/^&<>".contains(chars[i]));
        return value.then_some(0);
    }
    // A part of a reference, or decimals already.
    if before.is_some_and(|i| matches!(chars[i], ':' | '!' | '\'' | ']' | '#'))
        || before.is_some() && before == decimal
    {
        return None;
    }
    let word: String = chars[start..at].iter().collect();
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let mut parts = word.split('.');
    let first = parts.next().unwrap_or_default();
    let mut thousands = parts.peekable();
    let number = digits(first)
        && (thousands.peek().is_none()
            || first.len() <= 3
                && !first.starts_with('0')
                && thousands.all(|p| p.len() == 3 && digits(p)));
    number.then_some(at - start)
}

/// Whether decimals stand at `at`, and nothing that makes them a reference or a name.
fn number_goes_on(chars: &[char], at: usize) -> bool {
    let rest = &chars[at.min(chars.len())..];
    let digits = rest.iter().take_while(|c| c.is_ascii_digit()).count();
    let rest = &rest[digits..];
    let exponent = matches!(rest, ['e' | 'E', d, ..] if d.is_ascii_digit())
        || matches!(rest, ['e' | 'E', '+' | '-', d, ..] if d.is_ascii_digit());
    let other = |&c: &char| in_word(c) || matches!(c, ':' | '!');
    digits > 0 && (exponent || !rest.first().is_some_and(other))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cases of a typed formula: one that both signs read alike is stored so, the others are refused.
    #[test]
    fn a_formula_of_an_operation_is_stored_or_refused() {
        let table = include_str!("../../tests/fixtures/typed_formulas.json");
        let table: serde_json::Value = serde_json::from_str(table).unwrap();
        for case in table["cases"].as_array().unwrap() {
            let given = case[0].as_str().unwrap();
            let stored = operation_formula(given).ok();
            // Without a `;` between arguments a comma is one, also in `=A1*1,5`.
            let want =
                (case[2] == case[0] || case[1] == case[2]).then(|| case[2].as_str().unwrap());
            assert_eq!(stored.as_deref(), want, "{given}");
        }
    }

    #[test]
    fn a_typed_formula_is_stored_in_one_form() {
        let table = include_str!("../../tests/fixtures/typed_formulas.json");
        let table: serde_json::Value = serde_json::from_str(table).unwrap();
        for case in table["cases"].as_array().unwrap() {
            let typed = case[0].as_str().unwrap();
            for (n, want) in [
                (NumberLocale::VI_VN, &case[1]),
                (NumberLocale::EN_US, &case[2]),
            ] {
                let stored = stored_formula(typed, n);
                assert_eq!(&stored, want, "{typed} with {}", n.decimal());
                // As the editor shows it: committed again, it is the same formula.
                if n.decimal() == '.' || !stored.contains(";") {
                    assert_eq!(stored_formula(&stored, n), stored, "{typed} again");
                }
            }
        }
    }
}
