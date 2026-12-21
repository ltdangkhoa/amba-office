//! OpenFormula (`of:=SUM([.A1:.B3])`) to A1 formula text. The common set translates; anything
//! else returns the reason as `Err` and the caller keeps the cached value.

/// Functions whose OpenFormula name and meaning match Excel's.
const FUNCTIONS: &[&str] = &[
    "ABS",
    "ACOS",
    "ASIN",
    "ATAN",
    "ATAN2",
    "AND",
    "AVERAGE",
    "AVERAGEA",
    "AVERAGEIF",
    "AVERAGEIFS",
    "CEILING",
    "CHAR",
    "CHOOSE",
    "CLEAN",
    "CODE",
    "COLUMN",
    "COLUMNS",
    "CONCATENATE",
    "COS",
    "COUNT",
    "COUNTA",
    "COUNTBLANK",
    "COUNTIF",
    "COUNTIFS",
    "DATE",
    "DATEVALUE",
    "DAY",
    "DAYS",
    "DEGREES",
    "EDATE",
    "EOMONTH",
    "EXACT",
    "EXP",
    "FALSE",
    "FIND",
    "FLOOR",
    "FV",
    "HLOOKUP",
    "HOUR",
    "IF",
    "IFERROR",
    "IFNA",
    "INDEX",
    "INDIRECT",
    "INT",
    "IRR",
    "ISBLANK",
    "ISERROR",
    "ISEVEN",
    "ISLOGICAL",
    "ISNA",
    "ISNONTEXT",
    "ISNUMBER",
    "ISODD",
    "ISTEXT",
    "LARGE",
    "LEFT",
    "LEN",
    "LN",
    "LOG",
    "LOG10",
    "LOOKUP",
    "LOWER",
    "MATCH",
    "MAX",
    "MAXA",
    "MEDIAN",
    "MID",
    "MIN",
    "MINA",
    "MINUTE",
    "MOD",
    "MONTH",
    "N",
    "NA",
    "NOT",
    "NOW",
    "NPV",
    "OFFSET",
    "OR",
    "PI",
    "PMT",
    "POWER",
    "PRODUCT",
    "PROPER",
    "PV",
    "RADIANS",
    "RANK",
    "RATE",
    "REPLACE",
    "REPT",
    "RIGHT",
    "ROUND",
    "ROUNDDOWN",
    "ROUNDUP",
    "ROW",
    "ROWS",
    "SEARCH",
    "SECOND",
    "SIGN",
    "SIN",
    "SMALL",
    "SQRT",
    "STDEV",
    "STDEVP",
    "SUBSTITUTE",
    "SUBTOTAL",
    "SUM",
    "SUMIF",
    "SUMIFS",
    "SUMPRODUCT",
    "SUMSQ",
    "TAN",
    "TEXT",
    "TIME",
    "TIMEVALUE",
    "TODAY",
    "TRIM",
    "TRUE",
    "TRUNC",
    "UPPER",
    "VALUE",
    "VAR",
    "VARP",
    "VLOOKUP",
    "WEEKDAY",
    "WEEKNUM",
    "XOR",
    "YEAR",
];

/// Translates the formula text of `table:formula` (with its `of:=` prefix). `Err` names the
/// construct that cannot be translated.
pub(super) fn to_a1(formula: &str) -> Result<String, String> {
    let body = formula
        .strip_prefix("of:=")
        .ok_or_else(|| format!("namespace {}", formula.split(':').next().unwrap_or("none")))?;
    let chars: Vec<char> = body.chars().collect();
    let mut out = String::with_capacity(body.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '"' => {
                let end = string_end(&chars, i)?;
                out.extend(&chars[i..=end]);
                i = end + 1;
            }
            '[' => {
                let end = bracket_end(&chars, i)?;
                out.push_str(&reference(&chars[i + 1..end].iter().collect::<String>())?);
                i = end + 1;
            }
            '{' => {
                let end = chars[i..]
                    .iter()
                    .position(|&c| c == '}')
                    .ok_or("unclosed array")?
                    + i;
                out.push_str(&array(&chars[i..=end])?);
                i = end + 1;
            }
            '0'..='9' => {
                let end = number_end(&chars, i);
                out.extend(&chars[i..end]);
                i = end;
            }
            '.' if chars.get(i + 1).is_some_and(char::is_ascii_digit) => {
                let end = number_end(&chars, i);
                out.extend(&chars[i..end]);
                i = end;
            }
            c if c.is_alphabetic() || c == '_' => {
                let mut end = i;
                while end < chars.len()
                    && (chars[end].is_alphanumeric() || matches!(chars[end], '_' | '.'))
                {
                    end += 1;
                }
                let name: String = chars[i..end].iter().collect();
                let call = chars[end..].iter().find(|c| !c.is_whitespace()) == Some(&'(');
                out.push_str(&if call { function(&name)? } else { name });
                i = end;
            }
            ';' => {
                out.push(',');
                i += 1;
            }
            '#' => {
                let e = super::save::of::error_at(&chars, i)
                    .ok_or_else(|| "unknown error literal".to_string())?;
                out.push_str(e);
                i += e.chars().count();
            }
            '!' | '~' => return Err("intersection or union operator".into()),
            '<' | '>' | '=' | '+' | '-' | '*' | '/' | '^' | '&' | '%' | '(' | ')' | ':' | ','
            | ' ' => {
                out.push(c);
                i += 1;
            }
            other => return Err(format!("character {other:?}")),
        }
    }
    Ok(out)
}

fn function(name: &str) -> Result<String, String> {
    let upper = name.to_ascii_uppercase();
    let base = upper.strip_prefix("COM.MICROSOFT.").unwrap_or(&upper);
    // ODF's own CEILING and FLOOR take a different third argument; only the Excel-compatible
    // spellings (`COM.MICROSOFT.`) translate.
    let ambiguous = matches!(base, "CEILING" | "FLOOR") && base == upper;
    if FUNCTIONS.contains(&base) && !ambiguous {
        Ok(base.to_string())
    } else {
        Err(format!("function {name}"))
    }
}

fn string_end(chars: &[char], start: usize) -> Result<usize, String> {
    let mut i = start + 1;
    while i < chars.len() {
        if chars[i] == '"' {
            if chars.get(i + 1) == Some(&'"') {
                i += 2;
                continue;
            }
            return Ok(i);
        }
        i += 1;
    }
    Err("unclosed string".into())
}

fn bracket_end(chars: &[char], start: usize) -> Result<usize, String> {
    let mut i = start + 1;
    let mut quoted = false;
    while i < chars.len() {
        match chars[i] {
            '\'' => quoted = !quoted,
            ']' if !quoted => return Ok(i),
            _ => {}
        }
        i += 1;
    }
    Err("unclosed reference".into())
}

fn number_end(chars: &[char], start: usize) -> usize {
    let mut i = start;
    while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
        i += 1;
    }
    if matches!(chars.get(i), Some('e' | 'E')) {
        let mut j = i + 1;
        if matches!(chars.get(j), Some('+' | '-')) {
            j += 1;
        }
        if chars.get(j).is_some_and(char::is_ascii_digit) {
            while chars.get(j).is_some_and(char::is_ascii_digit) {
                j += 1;
            }
            i = j;
        }
    }
    i
}

/// `{1;2|3;4}` (`;` between columns, `|` between rows) as `{1,2;3,4}`.
fn array(chars: &[char]) -> Result<String, String> {
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '"' => {
                let end = string_end(chars, i)?;
                out.extend(&chars[i..=end]);
                i = end + 1;
                continue;
            }
            ';' => out.push(','),
            '|' => out.push(';'),
            c => out.push(c),
        }
        i += 1;
    }
    Ok(out)
}

/// One side of a reference.
struct Part {
    sheet: Option<String>,
    cell: String,
}

/// `.A1:.B3`, `$Sheet 2.A1`, `'My Sheet'.A:.A` as `A1:B3`, `'Sheet 2'!A1`, `'My Sheet'!A:A`.
pub(super) fn reference(inner: &str) -> Result<String, String> {
    let (a, b) = split_range(inner);
    let first = part(a)?;
    let second = b.map(part).transpose()?;
    let sheet = match (&first.sheet, second.as_ref().and_then(|p| p.sheet.as_ref())) {
        (Some(x), Some(y)) if x != y => return Err("range across two sheets".into()),
        (Some(x), _) | (None, Some(x)) => Some(x.clone()),
        (None, None) => None,
    };
    let mut out = sheet
        .map(|s| format!("{}!", quote_sheet(&s)))
        .unwrap_or_default();
    out.push_str(&first.cell);
    if let Some(p) = second {
        out.push(':');
        out.push_str(&p.cell);
    }
    Ok(out)
}

/// Splits at the `:` that is outside a quoted sheet name.
fn split_range(s: &str) -> (&str, Option<&str>) {
    let mut quoted = false;
    for (i, c) in s.char_indices() {
        match c {
            '\'' => quoted = !quoted,
            ':' if !quoted => return (&s[..i], Some(&s[i + 1..])),
            _ => {}
        }
    }
    (s, None)
}

fn part(s: &str) -> Result<Part, String> {
    let s = s.strip_prefix('$').unwrap_or(s);
    let (sheet, cell) = if let Some(rest) = s.strip_prefix('\'') {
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
        let end = end.ok_or("unclosed sheet name")?;
        let cell = rest[end..]
            .strip_prefix('.')
            .ok_or("reference without a cell")?;
        (Some(name), cell)
    } else {
        // The cell address follows the last `.`; a bare sheet name has no dots.
        let (sheet, cell) = s.rsplit_once('.').ok_or("reference without a cell")?;
        (Some(sheet.to_string()).filter(|n| !n.is_empty()), cell)
    };
    Ok(Part {
        sheet,
        cell: cell_address(cell)?,
    })
}

/// `$A$1`, `A`, `$3` in upper case; `#REF!` and anything else is refused.
fn cell_address(s: &str) -> Result<String, String> {
    let ok = {
        let t = s.replace('$', "");
        let letters = t.chars().take_while(char::is_ascii_alphabetic).count();
        let digits = &t[letters..];
        letters <= 3
            && digits.chars().all(|c| c.is_ascii_digit())
            && (letters > 0 || !digits.is_empty())
    };
    if ok {
        Ok(s.to_ascii_uppercase())
    } else {
        Err(format!("reference {s}"))
    }
}

pub(super) fn quote_sheet(name: &str) -> String {
    let letters = name.chars().take_while(char::is_ascii_alphabetic).count();
    let like_cell =
        letters <= 3 && name.len() > letters && name[letters..].chars().all(|c| c.is_ascii_digit());
    let plain = !like_cell
        && name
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
