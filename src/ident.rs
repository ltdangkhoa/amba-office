//! SQLite identifiers from free-form names (column headers, table names).

/// Sanitize column or table names to valid SQLite identifiers. Accents are folded
/// ("Thành tiền" → `thanh_tien`, "Đơn giá" → `don_gia`) so the model sees readable names.
pub fn sanitize_identifier(name: &str) -> String {
    use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};
    let folded: String = name
        .chars()
        .map(|c| match c {
            'đ' => 'd',
            'Đ' => 'D',
            _ => c,
        })
        .collect::<String>()
        .nfd()
        .filter(|c| !is_combining_mark(*c))
        .collect();
    let mut clean = String::new();
    for c in folded.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            clean.push(c.to_ascii_lowercase());
        } else if (c.is_whitespace() || c == '-' || c == '.' || c == '/' || c == '\\')
            && !clean.ends_with('_')
        {
            clean.push('_');
        }
    }
    let trimmed = clean.trim_matches('_');
    if trimmed.is_empty() {
        "col".to_string()
    } else if trimmed.chars().next().unwrap().is_ascii_digit() {
        format!("col_{trimmed}")
    } else {
        trimmed.to_string()
    }
}
