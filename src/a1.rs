//! A1 cell references: column letters, cell / column / range references and sheet prefixes,
//! within Excel's grid limits (XFD, row 1,048,576).

/// Convert 1-based column index like 1 -> "A", 2 -> "B", 26 -> "Z", 27 -> "AA", 28 -> "AB"
pub fn col_idx_to_letters(mut col: usize) -> String {
    if col == 0 {
        return String::new();
    }
    let mut result = Vec::new();
    while col > 0 {
        let rem = (col - 1) % 26;
        result.push((b'A' + rem as u8) as char);
        col = (col - 1) / 26;
    }
    result.into_iter().rev().collect()
}

/// Convert column letters like "A" -> 1, "B" -> 2, "Z" -> 26, "AA" -> 27
pub fn col_letters_to_idx(letters: &str) -> usize {
    letters
        .chars()
        .filter(|c| c.is_ascii_alphabetic())
        .fold(0usize, |acc, c| {
            acc.saturating_mul(26)
                .saturating_add(c.to_ascii_uppercase() as usize - 'A' as usize + 1)
        })
}

/// Excel's last column (XFD).
pub const EXCEL_MAX_COL: usize = 16_384;
/// Excel's last row.
pub const EXCEL_MAX_ROW: usize = 1_048_576;

/// Parse an A1 cell reference like "AB12" or "$AB$12" -> (col: 28, row: 12).
///
/// Strict: 1–3 column letters within XFD, a row within 1..=1,048,576, optional `$`
/// markers, nothing else. A sheet prefix (`Ledger!D2`) is NOT accepted here — split it
/// off with [`split_sheet_prefix`] first. Loose parsing used to read `LEDGERD2` as a
/// column with ~10^8 index, which made range expansion hang (TASK-429).
pub fn parse_cell_ref(r: &str) -> Option<(usize, usize)> {
    let col = parse_col_part(r)?;
    let rest = r.trim_start_matches('$');
    let digits_at = rest.find(|c: char| !c.is_ascii_alphabetic())?;
    let row = parse_row_part(&rest[digits_at..])?;
    Some((col, row))
}

/// Column part of a reference: "$D" / "D" / "D12" -> 4. `None` beyond XFD or if no letters.
fn parse_col_part(r: &str) -> Option<usize> {
    let rest = r.strip_prefix('$').unwrap_or(r);
    let end = rest
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(rest.len());
    let letters = &rest[..end];
    if letters.is_empty() || letters.len() > 3 {
        return None;
    }
    let col = col_letters_to_idx(letters);
    (col <= EXCEL_MAX_COL).then_some(col)
}

/// Row part of a reference: "$12" / "12" -> 12. `None` for 0, > 1,048,576 or non-digits.
fn parse_row_part(r: &str) -> Option<usize> {
    let digits = r.strip_prefix('$').unwrap_or(r);
    if digits.is_empty() || digits.len() > 7 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let row = digits.parse::<usize>().ok()?;
    (1..=EXCEL_MAX_ROW).contains(&row).then_some(row)
}

/// Parse a whole-column reference like "D" or "$D" -> 4 (used for `D:D` ranges).
pub fn parse_col_ref(r: &str) -> Option<usize> {
    let col = parse_col_part(r)?;
    let rest = r.strip_prefix('$').unwrap_or(r);
    rest.bytes().all(|b| b.is_ascii_alphabetic()).then_some(col)
}

/// Split an optional sheet prefix off a reference:
/// `Ledger!D2` -> (Some("Ledger"), "D2"), `'P&L'!A1` -> (Some("P&L"), "A1"),
/// `'It''s'!A1` -> (Some("It's"), "A1"), `D2` -> (None, "D2").
pub fn split_sheet_prefix(r: &str) -> (Option<String>, &str) {
    if let Some(quoted) = r.strip_prefix('\'') {
        // Find the closing quote that is followed by '!' ('' is an escaped quote).
        let bytes = quoted.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'\'' {
                if bytes.get(i + 1) == Some(&b'\'') {
                    i += 2;
                    continue;
                }
                if bytes.get(i + 1) == Some(&b'!') {
                    let name = quoted[..i].replace("''", "'");
                    return (Some(name), &quoted[i + 2..]);
                }
                break;
            }
            i += 1;
        }
        return (None, r);
    }
    match r.rfind('!') {
        Some(idx) if idx > 0 => (Some(r[..idx].to_string()), &r[idx + 1..]),
        _ => (None, r),
    }
}

/// Parse range reference like "A1:B3" -> ((1, 1), (2, 3)). A single cell "A1" is the
/// range A1:A1. Sheet-qualified refs are not accepted (see [`split_sheet_prefix`]).
pub fn parse_range_ref(r: &str) -> Option<((usize, usize), (usize, usize))> {
    let mut parts = r.split(':');
    let start = parse_cell_ref(parts.next()?)?;
    let end = if let Some(p2) = parts.next() {
        parse_cell_ref(p2)?
    } else {
        start
    };
    if parts.next().is_some() {
        return None;
    }
    Some((start, end))
}
