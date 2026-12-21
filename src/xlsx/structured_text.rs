//! The this-row structured reference in two spellings. People type and read Excel's short
//! form, `[@Qty]` or `[@[Unit price]]`; the file stores `Sales[[#This Row],[Qty]]` (Excel
//! 2010 and later), or `[[#This Row],Qty]` as some writers leave it. The viewer shows the
//! short form ([`this_row_display`]); cells the engine writes store Excel's file form
//! ([`this_row_file`]). Every other text, string literals and quoted sheet names included,
//! is left as it is.

fn ident_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '.' | '\\')
}

/// Index just past the bracket group starting at `chars[i] == '['` (an apostrophe escapes
/// the next character).
fn group_end(chars: &[char], mut i: usize) -> usize {
    let mut depth = 0i32;
    while i < chars.len() {
        match chars[i] {
            '\'' => i += 1,
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    chars.len()
}

/// `formula` with each bracket group `f(table name before it, group)` returns replaced
/// (the name included when there is one). Groups inside string literals or quoted sheet
/// names, and external book indexes (`[1]Sheet1!A1`), are not visited.
fn map_groups(formula: &str, mut f: impl FnMut(Option<&str>, &str) -> Option<String>) -> String {
    if !formula.contains('[') {
        return formula.to_string();
    }
    let chars: Vec<char> = formula.chars().collect();
    let mut out = String::with_capacity(formula.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '"' || c == '\'' {
            let start = i;
            i += 1;
            while i < chars.len() {
                if chars[i] == c {
                    if chars.get(i + 1) == Some(&c) {
                        i += 2;
                        continue;
                    }
                    break;
                }
                i += 1;
            }
            i = (i + 1).min(chars.len());
            out.extend(&chars[start..i]);
            continue;
        }
        let prev_ident = i > 0 && ident_char(chars[i - 1]);
        if (c.is_alphabetic() || c == '_' || c == '\\') && !prev_ident {
            let start = i;
            while i < chars.len() && ident_char(chars[i]) {
                i += 1;
            }
            let name: String = chars[start..i].iter().collect();
            if chars.get(i) == Some(&'[') {
                let end = group_end(&chars, i);
                let group: String = chars[i..end].iter().collect();
                match f(Some(&name), &group) {
                    Some(text) => out.push_str(&text),
                    None => {
                        out.push_str(&name);
                        out.push_str(&group);
                    }
                }
                i = end;
            } else {
                out.push_str(&name);
            }
            continue;
        }
        if c == '[' {
            let end = group_end(&chars, i);
            let group: String = chars[i..end].iter().collect();
            let after = chars.get(end);
            let external = after.is_some_and(|a| ident_char(*a) || *a == '!' || *a == '\'');
            match (!external).then(|| f(None, &group)).flatten() {
                Some(text) => out.push_str(&text),
                None => out.push_str(&group),
            }
            i = end;
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

/// The items of a group's inside, raw (escapes kept), with the separator before each
/// (`None` for the first).
fn items(inner: &str) -> Vec<(Option<char>, String)> {
    let chars: Vec<char> = inner.chars().collect();
    let mut out = vec![];
    let mut sep = None;
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '[' => {
                let end = group_end(&chars, i);
                let text: String = chars[i + 1..end.saturating_sub(1).max(i + 1)]
                    .iter()
                    .collect();
                out.push((sep.take(), text.trim().to_string()));
                i = end;
            }
            c @ (',' | ':') => {
                sep = Some(c);
                i += 1;
            }
            c if c.is_whitespace() => i += 1,
            _ => {
                let start = i;
                while i < chars.len() && !matches!(chars[i], ',' | ':' | '[') {
                    if chars[i] == '\'' {
                        i += 1;
                    }
                    i += 1;
                }
                let text: String = chars[start..i.min(chars.len())].iter().collect();
                out.push((sep.take(), text.trim().to_string()));
            }
        }
    }
    out
}

/// A column name that reads without its own brackets after `@` (letters, digits, `_`).
fn plain(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_')
}

/// The short form of one group (`[[#This Row],[Qty]]` → `[@Qty]`), or `None` when the group
/// is not a this-row reference.
fn short_group(group: &str) -> Option<String> {
    let inner = group.strip_prefix('[')?.strip_suffix(']')?;
    if !inner.contains('[') {
        // `[#This Row]` alone: the whole row.
        return inner
            .trim()
            .eq_ignore_ascii_case("#This Row")
            .then(|| "[@]".to_string());
    }
    let items = items(inner);
    let (first, rest) = items.split_first()?;
    if first.0.is_some() || !first.1.eq_ignore_ascii_case("#This Row") {
        return None;
    }
    if rest.iter().any(|(_, t)| t.starts_with('#')) {
        return None;
    }
    match rest {
        [] => Some("[@]".to_string()),
        [(Some(','), a)] if plain(a) => Some(format!("[@{a}]")),
        [(Some(','), a)] => Some(format!("[@[{a}]]")),
        [(Some(','), a), (Some(':'), b)] => Some(format!("[@[{a}]:[{b}]]")),
        _ => None,
    }
}

/// `formula` as people read it: every this-row reference in Excel's short form, `[@Qty]`;
/// the table name is dropped when it is `here`, the table holding the formula's cell.
pub fn this_row_display(formula: &str, here: Option<&str>) -> String {
    if !formula.to_ascii_lowercase().contains("#this row") {
        return formula.to_string();
    }
    map_groups(formula, |name, group| {
        let short = short_group(group)?;
        Some(match name {
            Some(n) if !here.is_some_and(|h| h.eq_ignore_ascii_case(n)) => format!("{n}{short}"),
            _ => short,
        })
    })
}

/// `formula` as Excel stores it: every `[@…]` written `[[#This Row],[…]]`, qualified with
/// its table, or with `here` (the table holding the formula's cell) when it has none.
pub fn this_row_file(formula: &str, here: Option<&str>) -> String {
    if !formula.contains('@') {
        return formula.to_string();
    }
    map_groups(formula, |name, group| {
        let inner = group.strip_prefix('[')?.strip_suffix(']')?;
        let rest = inner.trim_start().strip_prefix('@')?.trim();
        let body = if rest.is_empty() {
            "[#This Row]".to_string()
        } else if rest.starts_with('[') {
            format!("[[#This Row],{rest}]")
        } else {
            format!("[[#This Row],[{rest}]]")
        };
        Some(format!("{}{body}", name.or(here).unwrap_or_default()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_forms_read_as_the_short_form() {
        let d = |f: &str| this_row_display(f, Some("Sales"));
        assert_eq!(d("[[#This Row],Số]*2"), "[@Số]*2");
        assert_eq!(d("Sales[[#This Row],[Số]]*2"), "[@Số]*2");
        assert_eq!(d("SALES[[#This Row],[Giá trị]]"), "[@[Giá trị]]");
        assert_eq!(d("Other[[#This Row],[Qty]]"), "Other[@Qty]");
        assert_eq!(d("Sales[[#This Row],[A]:[B]]"), "[@[A]:[B]]");
        assert_eq!(d("Sales[#This Row]"), "[@]");
        assert_eq!(d("[[#This Row],[a'[1']]]"), "[@[a'[1']]]");
        assert_eq!(this_row_display("T[[#This Row],[Qty]]", None), "T[@Qty]");
        // Other references, texts and sheet names stay as written.
        assert_eq!(d("SUBTOTAL(109,Sales[Số])"), "SUBTOTAL(109,Sales[Số])");
        assert_eq!(
            d("\"[[#This Row],x]\"&'a[#This Row]'!A1"),
            "\"[[#This Row],x]\"&'a[#This Row]'!A1"
        );
        assert_eq!(d("Sales[[#Totals],[Số]]"), "Sales[[#Totals],[Số]]");
    }

    #[test]
    fn short_forms_are_stored_as_excel_writes_them() {
        let f = |s: &str| this_row_file(s, Some("Sales"));
        assert_eq!(f("[@Số]*2"), "Sales[[#This Row],[Số]]*2");
        assert_eq!(f("[@[Giá trị]]+1"), "Sales[[#This Row],[Giá trị]]+1");
        assert_eq!(f("Other[@Qty]"), "Other[[#This Row],[Qty]]");
        assert_eq!(f("[@[A]:[B]]"), "Sales[[#This Row],[A]:[B]]");
        assert_eq!(f("[@]"), "Sales[#This Row]");
        assert_eq!(this_row_file("[@Qty]", None), "[[#This Row],[Qty]]");
        assert_eq!(f("\"[@Qty]\"&A1"), "\"[@Qty]\"&A1");
        assert_eq!(f("Sales[Số]"), "Sales[Số]");
        // Round trip.
        for s in ["[@Số]*2", "[@[Giá trị]]", "Other[@Qty]", "[@[A]:[B]]"] {
            assert_eq!(this_row_display(&f(s), Some("Sales")), s);
        }
    }
}
