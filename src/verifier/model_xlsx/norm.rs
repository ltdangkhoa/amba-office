use super::*;

/// A conditional-format operand that is a plain number in canonical form (`22.00` → `22`,
/// `-0.050` → `-0.05`), so writers that print numbers differently compare equal (TASK-443).
/// Columns of a `<col>` span the model expands, and the columns it compares (TASK-443).
pub const COL_MODEL_LIMIT: u32 = 1024;
pub const COL_COMPARE_LIMIT: u32 = 960;

pub fn norm_operand(f: &str) -> String {
    let t = f.trim();
    match t.parse::<f64>() {
        Ok(x)
            if x.is_finite()
                && t.bytes().all(|b| {
                    b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'+' | b'e' | b'E')
                }) =>
        {
            format!("{x}")
        }
        _ => f.to_string(),
    }
}

/// Column width as the model records it (`{:.2}`, optional ` hidden`), from a task spec
/// value given as a number or text (`22`, `"22.00"`, `"9.5 hidden"`).
pub fn norm_width(v: &str) -> String {
    let (w, hidden) = match v.trim().strip_suffix("hidden") {
        Some(w) => (w.trim(), " hidden"),
        None => (v.trim(), ""),
    };
    match w.parse::<f64>() {
        Ok(x) => format!("{x:.2}{hidden}"),
        Err(_) => v.to_string(),
    }
}

pub fn norm_formula(f: &str) -> String {
    let f = f.trim().trim_start_matches('=');
    // drop whitespace outside strings
    let mut out = String::new();
    let mut in_str = false;
    let mut in_sheet = false;
    for c in f.chars() {
        if c == '"' && !in_sheet {
            in_str = !in_str;
        }
        if c == '\'' && !in_str {
            in_sheet = !in_sheet;
        }
        if !in_str && !in_sheet && c.is_whitespace() {
            continue;
        }
        out.push(c);
    }
    // Normalise sheet-name quoting ('Dashboard'!A1 == Dashboard!A1): a no-op rename
    // re-emits every qualified reference with canonical quoting.
    let out = out.replace("_xlfn.", "");
    refs::edit_formula(
        &out,
        &RefEdit::Rename {
            from: "\u{0}".into(),
            to: String::new(),
        },
        None,
    )
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
