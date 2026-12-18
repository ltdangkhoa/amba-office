//! Formula tokenizer for the workbook evaluator (split from evaluator.rs).

/// Tokenizer for Excel formulas.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Token {
    Number(f64),
    StringLit(String),
    Ident(String),
    Colon,  // :
    Comma,  // , or ;
    LParen, // (
    RParen, // )
    Plus,   // +
    Minus,  // -
    Star,   // *
    Slash,  // /
    Caret,  // ^
    Eq,     // =
    NotEq,  // <> or !=
    Lt,     // <
    LtEq,   // <=
    Gt,     // >
    GtEq,   // >=
    Amp,    // & (text join)
    Hash,   // # after a reference: its spill range (`A1#`)
    /// An error literal (`#REF!`, `#N/A`), canonical spelling.
    Error(&'static str),
}

pub(super) fn tokenize(expr: &str) -> Result<Vec<Token>, String> {
    let mut tokens = Vec::new();
    let chars: Vec<char> = expr.chars().collect();
    let len = chars.len();
    let mut i = 0;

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
            if i < len && chars[i] == '"' {
                i += 1;
            }
            tokens.push(Token::StringLit(s));
            continue;
        }

        // Numbers: e.g. 123, 123.45, 50%
        if ch.is_ascii_digit() || (ch == '.' && i + 1 < len && chars[i + 1].is_ascii_digit()) {
            let mut num_str = String::new();
            while i < len && (chars[i].is_ascii_digit() || chars[i] == '.') {
                num_str.push(chars[i]);
                i += 1;
            }
            if let Ok(mut val) = num_str.parse::<f64>() {
                if i < len && chars[i] == '%' {
                    val /= 100.0;
                    i += 1;
                }
                tokens.push(Token::Number(val));
                continue;
            }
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
                tokens.push(Token::Ident(ident.to_uppercase()));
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
            tokens.push(Token::Ident(ident.to_uppercase()));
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
            '!' if i + 1 < len && chars[i + 1] == '=' => {
                tokens.push(Token::NotEq);
                i += 2;
            }
            _ => {
                // Skip unknown or unhandled symbols
                i += 1;
            }
        }
    }

    Ok(anchor_calls(tokens))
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
