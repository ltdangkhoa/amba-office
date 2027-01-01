//! Formula tokenizer for the workbook evaluator (split from evaluator.rs).

use crate::a1::{parse_cell_ref, split_sheet_prefix};

/// Tokenizer for Excel formulas.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Token {
    Number(f64),
    StringLit(String),
    Ident(String),
    Colon,   // :
    Comma,   // , or ;
    LParen,  // (
    RParen,  // )
    Plus,    // +
    Minus,   // -
    Star,    // *
    Slash,   // /
    Caret,   // ^
    Eq,      // =
    NotEq,   // <> or !=
    Lt,      // <
    LtEq,    // <=
    Gt,      // >
    GtEq,    // >=
    Amp,     // & (text join)
    Hash,    // # after a reference: its spill range (`A1#`)
    Percent, // % after an operand: a hundredth of it
    /// Something this evaluator does not read, by its first sign: `{1,2}`, `[1]`, `~`. A formula that
    /// needs it has no value; it may stand in a branch of `IF` that is not taken.
    Unread(char),
    /// An error literal (`#REF!`, `#N/A`), canonical spelling.
    Error(&'static str),
}

/// The parts of a formula. What this evaluator does not read is [`Token::Unread`] and never left out:
/// the formula would have another value. An error when the end of a text or a number is not clear.
pub(super) fn tokenize(expr: &str) -> Result<Vec<Token>, String> {
    let mut tokens = Vec::new();
    let expr = &*crate::let_vars::written_out(expr);
    let chars: Vec<char> = expr.chars().collect();
    let len = chars.len();
    let mut i = 0;
    // Where an `@` stood, and whether the values of a list in braces are being read.
    let mut single = Vec::new();
    let mut list = false;

    // Skip optional leading '='
    if i < len && chars[i] == '=' {
        i += 1;
    }

    while i < len {
        let ch = chars[i];

        if ch.is_whitespace() {
            i += 1;
            continue;
        }

        // String literal "..."
        if ch == '"' {
            i += 1;
            let mut s = String::new();
            while i < len {
                if chars[i] == '"' {
                    // `""` inside a literal is one quote.
                    if i + 1 < len && chars[i + 1] == '"' {
                        s.push('"');
                        i += 2;
                        continue;
                    }
                    break;
                }
                s.push(chars[i]);
                i += 1;
            }
            if i == len {
                return Err("a text without its closing quote".into());
            }
            i += 1;
            tokens.push(Token::StringLit(s));
            continue;
        }

        // Numbers: e.g. 123, 123.45, 50%
        if ch.is_ascii_digit() || (ch == '.' && i + 1 < len && chars[i + 1].is_ascii_digit()) {
            let from = i;
            while i < len && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            // An exponent: 1E3, 1.5E-13
            if i < len && matches!(chars[i], 'e' | 'E') {
                let sign = usize::from(matches!(chars.get(i + 1), Some('+' | '-')));
                let digits = chars[i + 1 + sign..]
                    .iter()
                    .take_while(|c| c.is_ascii_digit())
                    .count();
                if digits > 0 {
                    i += 1 + sign + digits;
                }
            }
            let text: String = chars[from..i].iter().collect();
            let number = text.parse::<f64>().ok().filter(|n| n.is_finite());
            let mut val = number.ok_or_else(|| format!("{text} is no number"))?;
            if i < len && chars[i] == '%' {
                val /= 100.0;
                i += 1;
            }
            tokens.push(Token::Number(val));
            continue;
        }

        // Quoted sheet prefix: 'P&L'!A1 ('' escapes a quote inside the name)
        if ch == '\'' {
            let mut ident = String::from("'");
            i += 1;
            while i < len {
                if chars[i] == '\'' {
                    if i + 1 < len && chars[i + 1] == '\'' {
                        ident.push_str("''");
                        i += 2;
                        continue;
                    }
                    break;
                }
                ident.push(chars[i]);
                i += 1;
            }
            if i + 1 < len && chars[i] == '\'' && chars[i + 1] == '!' {
                ident.push_str("'!");
                i += 2;
                while i < len && is_ident_char(chars[i]) && chars[i] != '!' {
                    ident.push(chars[i]);
                    i += 1;
                }
                tokens.push(match deleted_at(&ident, &chars[i..]) {
                    Some((kind, n)) => {
                        i += n;
                        Token::Error(kind)
                    }
                    None => Token::Ident(ident.to_uppercase()),
                });
            } else {
                return Err("unterminated quoted sheet name".into());
            }
            continue;
        }

        // Identifier: cell reference, function name, sheet name
        if ch.is_alphabetic() || ch == '_' || ch == '$' {
            let mut ident = String::new();
            while i < len && is_ident_char(chars[i]) {
                ident.push(chars[i]);
                i += 1;
            }
            tokens.push(match deleted_at(&ident, &chars[i..]) {
                Some((kind, n)) => {
                    i += n;
                    Token::Error(kind)
                }
                None => Token::Ident(ident.to_uppercase()),
            });
            continue;
        }

        // Operators & delimiters
        match ch {
            ':' => {
                tokens.push(Token::Colon);
                i += 1;
            }
            ',' | ';' => {
                tokens.push(Token::Comma);
                i += 1;
            }
            '(' => {
                tokens.push(Token::LParen);
                i += 1;
            }
            ')' => {
                tokens.push(Token::RParen);
                i += 1;
            }
            '+' => {
                tokens.push(Token::Plus);
                i += 1;
            }
            '-' => {
                tokens.push(Token::Minus);
                i += 1;
            }
            '*' => {
                tokens.push(Token::Star);
                i += 1;
            }
            '/' => {
                tokens.push(Token::Slash);
                i += 1;
            }
            '^' => {
                tokens.push(Token::Caret);
                i += 1;
            }
            '&' => {
                tokens.push(Token::Amp);
                i += 1;
            }
            // `A1#` is the spill range anchored at A1; `#N/A` and friends are skipped as before.
            '#' if matches!(tokens.last(), Some(Token::Ident(_)))
                && i > 0
                && !chars[i - 1].is_whitespace() =>
            {
                tokens.push(Token::Hash);
                i += 1;
            }
            // An error literal (`#REF!` left by a deleted reference, `#N/A`).
            '#' if error_at(&chars[i..]).is_some() => {
                let (kind, n) = error_at(&chars[i..]).unwrap_or(("#VALUE!", 1));
                tokens.push(Token::Error(kind));
                i += n;
            }
            '=' => {
                tokens.push(Token::Eq);
                i += 1;
            }
            '<' => {
                if i + 1 < len && chars[i + 1] == '>' {
                    tokens.push(Token::NotEq);
                    i += 2;
                } else if i + 1 < len && chars[i + 1] == '=' {
                    tokens.push(Token::LtEq);
                    i += 2;
                } else {
                    tokens.push(Token::Lt);
                    i += 1;
                }
            }
            '>' => {
                if i + 1 < len && chars[i + 1] == '=' {
                    tokens.push(Token::GtEq);
                    i += 2;
                } else {
                    tokens.push(Token::Gt);
                    i += 1;
                }
            }
            '%' => {
                tokens.push(Token::Percent);
                i += 1;
            }
            '@' => {
                single.push(tokens.len());
                i += 1;
            }
            '{' if is_plain_list(&tokens, &chars[i..]) => {
                list = true;
                i += 1;
            }
            '}' if list => {
                list = false;
                i += 1;
            }
            // One part up to its end: the commas inside separate no arguments.
            '{' | '[' => {
                tokens.push(Token::Unread(ch));
                i += closing(&chars[i..]).ok_or_else(|| format!("{ch} without its end"))? + 1;
            }
            _ => {
                tokens.push(Token::Unread(ch));
                i += 1;
            }
        }
    }

    for at in single.into_iter().rev() {
        if !is_one_value(&tokens, at) {
            tokens.insert(at, Token::Unread('@'));
        }
    }
    Ok(anchor_calls(tokens))
}

/// Where the bracket at the start of `chars` closes. In braces a text may hold brackets; in `[…]` a
/// quote is a sign like any other, and `'` stands before a bracket that belongs to a name.
fn closing(chars: &[char]) -> Option<usize> {
    let mut open: Vec<char> = Vec::new();
    let mut quote = false;
    let mut i = 0;
    while i < chars.len() {
        let in_name = open.last() == Some(&'[');
        match chars[i] {
            '\'' if in_name => i += 1,
            '"' if !in_name => quote = !quote,
            _ if quote => {}
            c @ ('{' | '[') => open.push(c),
            '}' | ']' => {
                open.pop();
                if open.is_empty() {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// Functions with one value whatever their arguments are.
const ONE_VALUE: [&str; 9] = [
    "INDEX", "MATCH", "VLOOKUP", "HLOOKUP", "SUMIF", "SUMIFS", "COUNTIF", "COUNTIFS", "COUNTA",
];

/// Functions of a flat list of numbers.
const OF_NUMBERS: [&str; 14] = [
    "SUM", "AVERAGE", "MIN", "MAX", "PRODUCT", "COUNT", "MEDIAN", "STDEV", "STDEV.S", "STDEV.P",
    "VAR", "VAR.S", "VAR.P", "SUMSQ",
];

/// Whether a list in braces, at the start of `chars`, is an argument of a function that reads its
/// numbers as if they were arguments of their own: `SUM({1,2,3})`. Any other list is an array.
fn is_plain_list(tokens: &[Token], chars: &[char]) -> bool {
    // The call the list stands in: back to its parenthesis.
    let mut depth = 0usize;
    let open = tokens.iter().rposition(|t| match t {
        Token::RParen => {
            depth += 1;
            false
        }
        Token::LParen if depth == 0 => true,
        Token::LParen => {
            depth -= 1;
            false
        }
        _ => false,
    });
    let of_numbers = matches!(tokens.last(), Some(Token::LParen | Token::Comma))
        && matches!(open.and_then(|at| tokens[..at].last()), Some(Token::Ident(name))
            if OF_NUMBERS.contains(&name.as_str()));
    let Some(end) = chars.iter().position(|c| *c == '}') else {
        return false;
    };
    let after = chars[end + 1..].iter().find(|c| !c.is_whitespace());
    of_numbers
        && matches!(after, Some(',' | ')'))
        && chars[1..end].iter().any(char::is_ascii_digit)
        && chars[1..end]
            .iter()
            .all(|c| c.is_ascii_digit() || ".,;- ".contains(*c))
}

/// Whether the `@` before `tokens[at]` (one value of what follows) changes nothing: before a cell, or
/// a function that gives one value.
fn is_one_value(tokens: &[Token], at: usize) -> bool {
    let Some(Token::Ident(name)) = tokens.get(at) else {
        return false;
    };
    let of_range = |t: Option<&Token>| matches!(t, Some(Token::Colon | Token::Hash));
    match tokens.get(at + 1) {
        Some(Token::LParen) => {
            OF_NUMBERS.contains(&name.as_str()) || ONE_VALUE.contains(&name.as_str())
        }
        next => {
            parse_cell_ref(split_sheet_prefix(name).1).is_some()
                && !of_range(next)
                && !(at > 0 && of_range(tokens.get(at - 1)))
        }
    }
}

/// `ANCHORARRAY(A1)` (how a file stores `A1#`) read as `A1#`.
fn anchor_calls(tokens: Vec<Token>) -> Vec<Token> {
    let is_anchor =
        |t: &Token| matches!(t, Token::Ident(n) if n.trim_start_matches("_XLFN.") == "ANCHORARRAY");
    if !tokens.iter().any(is_anchor) {
        return tokens;
    }
    let mut out = Vec::with_capacity(tokens.len());
    let mut i = 0;
    while i < tokens.len() {
        if let [a, Token::LParen, Token::Ident(r), Token::RParen, ..] = &tokens[i..] {
            if is_anchor(a) {
                out.push(Token::Ident(r.clone()));
                out.push(Token::Hash);
                i += 4;
                continue;
            }
        }
        out.push(tokens[i].clone());
        i += 1;
    }
    out
}

/// The `#REF!` that `rest` starts with behind the name of a sheet (`Sheet1!#REF!`, a deleted cell of it):
/// the sheet says nothing then.
fn deleted_at(name: &str, rest: &[char]) -> Option<(&'static str, usize)> {
    // Asked for every name of a formula: nearly none has such a sign behind it.
    if rest.first() != Some(&'#') || name.len() < 2 || !name.ends_with('!') {
        return None;
    }
    error_at(rest).filter(|(kind, _)| *kind == "#REF!")
}

/// The error literal `chars` starts with (canonical spelling, length), if any.
fn error_at(chars: &[char]) -> Option<(&'static str, usize)> {
    const KNOWN: [&str; 9] = [
        "#SPILL!", "#CALC!", "#NULL!", "#DIV/0!", "#VALUE!", "#REF!", "#NAME?", "#NUM!", "#N/A",
    ];
    KNOWN.iter().find_map(|k| {
        let n = k.chars().count();
        let head: String = chars.iter().take(n).collect();
        head.eq_ignore_ascii_case(k).then_some((*k, n))
    })
}

fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$' || c == '!' || c == '.'
}
