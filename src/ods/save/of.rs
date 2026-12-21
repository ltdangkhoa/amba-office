//! Formulas for writing: A1 formula text to OpenFormula (`SUM(A1:B2)` →
//! `of:=SUM([.A1:.B2])`), and references of OpenFormula text and ODF cell range addresses
//! moved by a structural edit.
//!
//! A translation is accepted only when reading it back ([`super::super::formula::to_a1`])
//! gives the formula it came from; anything else is refused, so nothing is written wrongly.

use super::super::formula;
use crate::verifier::refs::{self, RefEdit};

/// Error literals OpenFormula and Excel spell the same.
pub(in crate::ods) const ERRORS: [&str; 7] = [
    "#NULL!", "#DIV/0!", "#VALUE!", "#REF!", "#NAME?", "#NUM!", "#N/A",
];

/// The error literal at `chars[i..]`, if any.
pub(in crate::ods) fn error_at(chars: &[char], i: usize) -> Option<&'static str> {
    ERRORS.iter().copied().find(|e| {
        let n = e.chars().count();
        i + n <= chars.len()
            && chars[i..i + n]
                .iter()
                .zip(e.chars())
                .all(|(a, b)| a.to_ascii_uppercase() == b)
    })
}

/// An ODF sheet name, quoted when it is not a plain word.
fn odf_sheet(name: &str) -> String {
    let plain = name
        .chars()
        .next()
        .is_some_and(|c| c.is_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_alphanumeric() || c == '_');
    if plain {
        name.to_string()
    } else {
        format!("'{}'", name.replace('\'', "''"))
    }
}

/// Splits an A1 reference (`Sheet!A1:B2`, `'My Sheet'!A:A`, `3:5`, `#REF!`) into its sheet
/// and its one or two cell parts.
fn split_a1(r: &str) -> Option<(Option<String>, Vec<String>)> {
    let (sheet, area) = if let Some(rest) = r.strip_prefix('\'') {
        let mut name = String::new();
        let mut it = rest.char_indices().peekable();
        let mut end = None;
        while let Some((i, c)) = it.next() {
            if c == '\'' {
                if it.peek().is_some_and(|(_, n)| *n == '\'') {
                    name.push('\'');
                    it.next();
                    continue;
                }
                end = Some(i + 1);
                break;
            }
            name.push(c);
        }
        (Some(name), rest[end?..].strip_prefix('!')?)
    } else if let Some((s, a)) = r
        .rsplit_once('!')
        .filter(|(s, _)| !s.is_empty() && !s.starts_with('#'))
    {
        (Some(s.to_string()), a)
    } else {
        (None, r)
    };
    if area == "#REF!" {
        return Some((sheet, vec![area.to_string()]));
    }
    let parts: Vec<String> = area.split(':').map(str::to_string).collect();
    // 0 a cell, 1 a whole column, 2 a whole row.
    let kind = |p: &str| -> Option<u8> {
        let t = p.strip_prefix('$').unwrap_or(p);
        let letters = t.chars().take_while(char::is_ascii_alphabetic).count();
        let rest = t[letters..].strip_prefix('$').unwrap_or(&t[letters..]);
        if letters > 3 || !rest.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        if letters > 0 && t[letters..].starts_with('$') && rest.is_empty() {
            return None;
        }
        match (letters > 0, !rest.is_empty()) {
            (true, true) => Some(0),
            (true, false) => Some(1),
            (false, true) => Some(2),
            (false, false) => None,
        }
    };
    let kinds: Option<Vec<u8>> = parts.iter().map(|p| kind(p)).collect();
    let ok = match kinds.as_deref() {
        Some([0]) => true,
        Some([a, b]) => a == b,
        _ => false,
    };
    ok.then_some((sheet, parts))
}

/// An A1 reference as the inside of an OpenFormula bracket: `$Sheet.A1:.B2`, `.A1`.
pub(super) fn bracket_inner(r: &str) -> Option<String> {
    let (sheet, parts) = split_a1(r)?;
    let mut out = match &sheet {
        Some(s) => format!("${}.", odf_sheet(s)),
        None => ".".to_string(),
    };
    out.push_str(&parts[0].to_ascii_uppercase());
    if let Some(p) = parts.get(1) {
        out.push_str(":.");
        out.push_str(&p.to_ascii_uppercase());
    }
    Some(out)
}

/// An A1 reference as an ODF cell range address (`$Sheet.$A$1:.$B$2`); `home` names the
/// sheet of an unqualified reference.
pub(super) fn address(r: &str, home: Option<&str>) -> Option<String> {
    let (sheet, parts) = split_a1(r)?;
    let sheet = sheet.or(home.map(str::to_string));
    let prefix = sheet
        .map(|s| format!("{}.", odf_sheet(&s)))
        .unwrap_or_else(|| ".".into());
    let mut out = format!("{prefix}{}", parts[0].to_ascii_uppercase());
    if let Some(p) = parts.get(1) {
        out.push_str(&format!(":{prefix}{}", p.to_ascii_uppercase()));
    }
    Some(out)
}

/// An A1 formula (without `=`) as `table:formula` text, or why it cannot be written.
pub(super) fn to_of(formula: &str) -> Result<String, String> {
    let chars: Vec<char> = formula.chars().collect();
    let mut out = String::from("of:=");
    // Open parentheses: whether each belongs to a function call.
    let mut calls: Vec<bool> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '"' => {
                let start = i;
                i += 1;
                while i < chars.len() {
                    if chars[i] == '"' {
                        if chars.get(i + 1) == Some(&'"') {
                            i += 2;
                            continue;
                        }
                        break;
                    }
                    i += 1;
                }
                if i >= chars.len() {
                    return Err("unclosed string".into());
                }
                i += 1;
                out.extend(&chars[start..i]);
            }
            '{' => {
                let end = chars[i..]
                    .iter()
                    .position(|&c| c == '}')
                    .ok_or("unclosed array")?
                    + i;
                let mut in_str = false;
                for &a in &chars[i..=end] {
                    match a {
                        '"' => {
                            in_str = !in_str;
                            out.push(a);
                        }
                        ',' if !in_str => out.push(';'),
                        ';' if !in_str => out.push('|'),
                        a => out.push(a),
                    }
                }
                i = end + 1;
            }
            '#' => {
                let e = error_at(&chars, i).ok_or("unknown error literal")?;
                out.push_str(e);
                i += e.chars().count();
            }
            '(' => {
                calls.push(false);
                out.push(c);
                i += 1;
            }
            ')' => {
                calls.pop();
                out.push(c);
                i += 1;
            }
            ',' => {
                if calls.last() != Some(&true) {
                    return Err("union operator".into());
                }
                out.push(';');
                i += 1;
            }
            '\'' | '$' => {
                let (r, next) = take_ref(&chars, i).ok_or("reference")?;
                out.push('[');
                out.push_str(&bracket_inner(&r).ok_or_else(|| format!("reference {r}"))?);
                out.push(']');
                i = next;
            }
            c if c.is_alphanumeric() || c == '_' || c == '.' => {
                let mut end = i;
                while end < chars.len()
                    && (chars[end].is_alphanumeric()
                        || matches!(chars[end], '_' | '.' | '$' | ':' | '!'))
                {
                    end += 1;
                }
                // A number (`1.5`, `2E+3`) is copied as written.
                if c.is_ascii_digit() || c == '.' {
                    let word: String = chars[i..end].iter().collect();
                    if split_a1(&word).is_some_and(|(_, p)| p.len() == 2) {
                        let (r, next) = take_ref(&chars, i).ok_or("reference")?;
                        out.push_str(&format!("[{}]", bracket_inner(&r).ok_or("reference")?));
                        i = next;
                        continue;
                    }
                    let mut j = i;
                    while j < chars.len() && (chars[j].is_ascii_digit() || chars[j] == '.') {
                        j += 1;
                    }
                    if matches!(chars.get(j), Some('e' | 'E'))
                        && (chars.get(j + 1).is_some_and(char::is_ascii_digit)
                            || (matches!(chars.get(j + 1), Some('+' | '-'))
                                && chars.get(j + 2).is_some_and(char::is_ascii_digit)))
                    {
                        j += 2;
                        while j < chars.len() && chars[j].is_ascii_digit() {
                            j += 1;
                        }
                    }
                    out.extend(&chars[i..j]);
                    i = j;
                    continue;
                }
                let next_non_space = chars[end..].iter().find(|c| !c.is_whitespace());
                let word: String = chars[i..end].iter().collect();
                if next_non_space == Some(&'(') && !word.contains(['!', ':', '$']) {
                    out.push_str(&word.to_ascii_uppercase());
                    i = end;
                    calls.push(true);
                    // The parenthesis itself.
                    let p = chars[i..].iter().position(|&c| c == '(').unwrap_or(0) + i;
                    out.extend(&chars[i..=p]);
                    i = p + 1;
                    continue;
                }
                if word.contains('!') || split_a1(&word).is_some() {
                    let (r, next) = take_ref(&chars, i).ok_or("reference")?;
                    if r.ends_with('!') || chars.get(next) == Some(&'#') {
                        return Err(format!("reference {r}"));
                    }
                    out.push('[');
                    out.push_str(&bracket_inner(&r).ok_or_else(|| format!("reference {r}"))?);
                    out.push(']');
                    i = next;
                    continue;
                }
                if word.contains([':', '$']) {
                    return Err(format!("name {word}"));
                }
                out.push_str(&word);
                i = end;
            }
            '<' | '>' | '=' | '+' | '-' | '*' | '/' | '^' | '&' | '%' | ' ' => {
                out.push(c);
                i += 1;
            }
            other => return Err(format!("character {other:?}")),
        }
    }
    let back = formula::to_a1(&out)?;
    if !back.eq_ignore_ascii_case(formula) {
        return Err(format!("reads back as {back}"));
    }
    Ok(out)
}

/// The reference starting at `chars[i]` (sheet included) and the index after it.
fn take_ref(chars: &[char], mut i: usize) -> Option<(String, usize)> {
    let start = i;
    if chars.get(i) == Some(&'\'') {
        i += 1;
        while i < chars.len() {
            if chars[i] == '\'' {
                if chars.get(i + 1) == Some(&'\'') {
                    i += 2;
                    continue;
                }
                break;
            }
            i += 1;
        }
        i += 1;
        if chars.get(i) != Some(&'!') {
            return None;
        }
        i += 1;
    }
    while i < chars.len()
        && (chars[i].is_alphanumeric() || matches!(chars[i], '_' | '.' | '$' | ':' | '!'))
    {
        i += 1;
    }
    // `#REF!` after a sheet.
    if chars.get(i) == Some(&'#') && chars.get(i.wrapping_sub(1)) == Some(&'!') {
        let e = error_at(chars, i)?;
        i += e.chars().count();
    }
    let r: String = chars[start..i].iter().collect();
    split_a1(&r).map(|_| (r, i))
}

/// `formula` (`of:=…` text) with every bracketed reference moved by `edit`; `home` is the
/// formula's sheet. `Err` names a reference that cannot be moved.
pub(super) fn shift(formula: &str, edit: &RefEdit, home: Option<&str>) -> Result<String, String> {
    let chars: Vec<char> = formula.chars().collect();
    let mut out = String::with_capacity(formula.len());
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '"' => {
                let start = i;
                i += 1;
                while i < chars.len() && chars[i] != '"' {
                    i += 1;
                }
                i = (i + 1).min(chars.len());
                out.extend(&chars[start..i]);
            }
            '[' => {
                let mut end = i + 1;
                let mut quoted = false;
                while end < chars.len() {
                    match chars[end] {
                        '\'' => quoted = !quoted,
                        ']' if !quoted => break,
                        _ => {}
                    }
                    end += 1;
                }
                let inner: String = chars[i + 1..end.min(chars.len())].iter().collect();
                out.push_str(&shift_ref(&inner, edit, home, true)?);
                i = end + 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    Ok(out)
}

/// One reference (bracket inside or address) moved by `edit`: unchanged text when it does
/// not move, `#REF!` when it is deleted.
fn shift_ref(
    inner: &str,
    edit: &RefEdit,
    home: Option<&str>,
    bracket: bool,
) -> Result<String, String> {
    let keep = || {
        if bracket {
            format!("[{inner}]")
        } else {
            inner.to_string()
        }
    };
    if inner.contains("#REF!") {
        return Ok(keep());
    }
    let a1 = formula::reference(inner).map_err(|e| format!("{e} in [{inner}]"))?;
    let moved = refs::edit_formula(&a1, edit, home);
    if moved == a1 {
        return Ok(keep());
    }
    if moved.contains("#REF!") {
        return Ok(if bracket {
            "#REF!".into()
        } else {
            String::new()
        });
    }
    if bracket {
        bracket_inner(&moved)
            .map(|r| format!("[{r}]"))
            .ok_or_else(|| format!("reference {moved}"))
    } else {
        let qualified = moved.contains('!');
        address(&moved, if qualified { None } else { home })
            .ok_or_else(|| format!("reference {moved}"))
    }
}

/// A space-separated list of ODF cell range addresses moved by `edit`; addresses deleted
/// whole are dropped (an empty result means every one was).
pub(in crate::ods) fn shift_addresses(
    list: &str,
    edit: &RefEdit,
    home: Option<&str>,
) -> Result<String, String> {
    let mut out = Vec::new();
    for a in split_addresses(list) {
        let moved = shift_ref(&a, edit, home, false)?;
        if !moved.is_empty() {
            out.push(moved);
        }
    }
    Ok(out.join(" "))
}

/// Splits at spaces outside quoted sheet names.
pub(in crate::ods) fn split_addresses(list: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    for c in list.chars() {
        match c {
            '\'' => {
                quoted = !quoted;
                cur.push(c);
            }
            ' ' if !quoted => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verifier::refs::Axis;

    #[test]
    fn a1_formulas_become_openformula() {
        for (a1, of) in [
            ("SUM(A1:B2)", "of:=SUM([.A1:.B2])"),
            ("A1+Sheet2!$B$3*2", "of:=[.A1]+[$Sheet2.$B$3]*2"),
            ("'My Sheet'!A1:B2", "of:=[$'My Sheet'.A1:.B2]"),
            ("IF(A1>1,\"a,b\",\"c\")", "of:=IF([.A1]>1;\"a,b\";\"c\")"),
            ("SUM(A:A)", "of:=SUM([.A:.A])"),
            ("SUM(3:5)", "of:=SUM([.3:.5])"),
            ("1.5E+3+2%", "of:=1.5E+3+2%"),
            ("SUM({1,2;3,4})", "of:=SUM({1;2|3;4})"),
            ("#REF!+1", "of:=#REF!+1"),
            ("TRUE", "of:=TRUE"),
        ] {
            assert_eq!(to_of(a1).as_deref(), Ok(of), "{a1}");
        }
        for bad in [
            "XLOOKUP(1,A:A,B:B)",
            "SUM((A1,B1))",
            "A1#",
            "Table1[Col]",
            "@A1",
        ] {
            assert!(to_of(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn references_follow_row_inserts_and_deletes() {
        let ins = RefEdit::Insert {
            sheet: "S".into(),
            axis: Axis::Row,
            at: 1,
            n: 2,
        };
        assert_eq!(
            shift("of:=SUM([.A1:.A3])+[$T.A5]", &ins, Some("S")).unwrap(),
            "of:=SUM([.A1:.A5])+[$T.A5]"
        );
        let del = RefEdit::Delete {
            sheet: "S".into(),
            axis: Axis::Row,
            at: 1,
            n: 1,
        };
        assert_eq!(
            shift("of:=[.A2]+[.A3]", &del, Some("S")).unwrap(),
            "of:=#REF!+[.A2]"
        );
        assert_eq!(
            shift_addresses("$S.$A$1:.$A$5 S.B3", &del, None).unwrap(),
            "S.$A$1:S.$A$4 S.B2"
        );
        let ren = RefEdit::Rename {
            from: "T".into(),
            to: "New name".into(),
        };
        assert_eq!(
            shift("of:=[$T.A5]", &ren, Some("S")).unwrap(),
            "of:=[$'New name'.A5]"
        );
    }
}
