//! Variables of a formula: `LET(x,A1*2,x+1)` and the parameters of `LAMBDA(x,x+1)`.
//!
//! A file stores each with a prefix, `_xlfn.LET(_xlpm.x,A1*2,_xlpm.x+1)`, or a spreadsheet shows `#NAME?`;
//! people type and read them without it ([`mark_variables`], [`VARIABLE`]). For every calculation a `LET` is
//! written out: each variable becomes what it stands for, `((A1*2)+1)` ([`written_out`]).

use std::borrow::Cow;
use std::ops::Range;

/// Prefix of a variable in a file.
pub(crate) const VARIABLE: &str = "_xlpm.";

/// A `LET` that is longer than this when it is written out is not calculated.
const MAX_TEXT: usize = 32_768;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    /// A word: a function, a cell, a name, a number.
    Word,
    /// A text in quotes, a sheet with its `!`, a part in brackets.
    Whole,
    Open,
    Close,
    Comma,
    Sign,
}

#[derive(Clone, Debug)]
struct Piece {
    at: Range<usize>,
    kind: Kind,
}

fn in_word(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '.' | '$' | '\\' | '?')
}

/// The pieces of a formula without the blanks between them; `None` when it ends inside a text.
fn pieces(text: &str) -> Option<Vec<Piece>> {
    let mut out = Vec::new();
    let end_of = |from: usize, is: fn(char) -> bool| {
        let rest = &text[from..];
        from + rest.find(|c| !is(c)).unwrap_or(rest.len())
    };
    let mut at = 0;
    while let Some(c) = text[at..].chars().next() {
        let mut end = at + c.len_utf8();
        let kind = match c {
            c if c.is_whitespace() => {
                at = end;
                continue;
            }
            '"' | '\'' => {
                loop {
                    end += text[end..].find(c)? + 1;
                    match text[end..].starts_with(c) {
                        true => end += 1,
                        false => break,
                    }
                }
                if c == '\'' && text[end..].starts_with('!') {
                    end += 1;
                }
                Kind::Whole
            }
            '[' => {
                let mut open = 0usize;
                let mut skip = false;
                let close = text[at..].char_indices().find(|(_, c)| {
                    match c {
                        _ if skip => skip = false,
                        // The next one belongs to the name of a column.
                        '\'' => skip = true,
                        '[' => open += 1,
                        ']' => open -= 1,
                        _ => {}
                    }
                    open == 0
                });
                end = at + close?.0 + 1;
                Kind::Whole
            }
            '(' | '{' => Kind::Open,
            ')' | '}' => Kind::Close,
            ',' => Kind::Comma,
            c if in_word(c) => {
                end = end_of(at, in_word);
                match text[end..].starts_with('!') {
                    true => {
                        end += 1;
                        Kind::Whole
                    }
                    false => Kind::Word,
                }
            }
            _ => Kind::Sign,
        };
        // What is named of a sheet is no variable.
        let of_sheet = |p: &Piece| p.at.end == at && text[p.at.clone()].ends_with('!');
        let kind = match kind {
            Kind::Word if out.last().is_some_and(of_sheet) => Kind::Whole,
            kind => kind,
        };
        out.push(Piece { at: at..end, kind });
        at = end;
    }
    Some(out)
}

/// The name of a word without its prefixes, as names are compared.
fn bare(word: &str) -> String {
    let low = word.to_lowercase();
    let low = low.strip_prefix("_xlfn.").unwrap_or(&low);
    low.strip_prefix(VARIABLE).unwrap_or(low).to_string()
}

/// A call of `LET` or `LAMBDA`.
struct Call {
    /// The piece with its name.
    name: usize,
    /// The one with its `)`.
    close: usize,
    /// Its arguments, as pieces.
    args: Vec<Range<usize>>,
    /// The variables: the argument that names each, and the pieces where it stands for its value.
    variables: Vec<(usize, Range<usize>)>,
    lets: bool,
}

/// The calls of `LET` and `LAMBDA` in order. One whose arguments are not right has no variables.
fn calls(text: &str, all: &[Piece]) -> Vec<Call> {
    let word = |i: usize| match all.get(i) {
        Some(p) if p.kind == Kind::Word => Some(&text[p.at.clone()]),
        _ => None,
    };
    let mut out = Vec::new();
    for i in 0..all.len() {
        let Some(name) = word(i).map(bare) else {
            continue;
        };
        let lets = name == "let";
        if !(lets || name == "lambda") || all.get(i + 1).map(|p| p.kind) != Some(Kind::Open) {
            continue;
        }
        let (mut depth, mut from, mut args) = (0usize, i + 2, Vec::new());
        let mut close = None;
        for (j, p) in all.iter().enumerate().skip(i + 2) {
            match p.kind {
                Kind::Open => depth += 1,
                Kind::Close if depth == 0 => {
                    args.push(from..j);
                    close = Some(j);
                    break;
                }
                Kind::Close => depth -= 1,
                Kind::Comma if depth == 0 => {
                    args.push(from..j);
                    from = j + 1;
                }
                _ => {}
            }
        }
        let Some(close) = close else { continue };
        let last = args.len() - 1;
        let step = if lets { 2 } else { 1 };
        let named: Vec<usize> = (0..last).step_by(step).collect();
        let right = (!lets || (args.len() >= 3 && args.len() % 2 == 1))
            && named
                .iter()
                .all(|&k| args[k].len() == 1 && word(args[k].start).is_some());
        let variables = match right {
            true => named
                .into_iter()
                // From the argument after its value on.
                .map(|k| (k, args[k + step].start..close))
                .collect(),
            false => Vec::new(),
        };
        out.push(Call {
            name: i,
            close,
            args,
            variables,
            lets,
        });
    }
    out
}

/// Whether `text` may call one of them.
fn may_call(text: &str, names: &[&[u8]]) -> bool {
    let b = text.as_bytes();
    let opens = (0..b.len()).filter(|&i| b[i] == b'(');
    let ends = |i: usize, n: &[u8]| i >= n.len() && b[i - n.len()..i].eq_ignore_ascii_case(n);
    opens.into_iter().any(|i| names.iter().any(|n| ends(i, n)))
}

/// `formula` with the prefix of a file before each of its variables.
pub(crate) fn mark_variables(formula: &str) -> Cow<'_, str> {
    if !may_call(formula, &[b"LET", b"LAMBDA"]) {
        return Cow::Borrowed(formula);
    }
    let Some(all) = pieces(formula) else {
        return Cow::Borrowed(formula);
    };
    let mut marked = vec![false; all.len()];
    for call in calls(formula, &all) {
        for (k, scope) in &call.variables {
            let named = call.args[*k].start;
            let name = bare(&formula[all[named].at.clone()]);
            marked[named] = true;
            for i in scope.clone() {
                marked[i] |= all[i].kind == Kind::Word && bare(&formula[all[i].at.clone()]) == name;
            }
        }
    }
    let mut out = String::with_capacity(formula.len() + 32);
    let mut done = 0;
    for (p, _) in all.iter().zip(&marked).filter(|(_, m)| **m) {
        let word = &formula[p.at.clone()];
        let has = word.get(..VARIABLE.len());
        if !has.is_some_and(|h| h.eq_ignore_ascii_case(VARIABLE)) {
            out.push_str(&formula[done..p.at.start]);
            out.push_str(VARIABLE);
            done = p.at.start;
        }
    }
    out.push_str(&formula[done..]);
    Cow::Owned(out)
}

/// Whether `text` needs no brackets in another formula: one operand, a range or a call.
fn is_operand(text: &str, all: &[Piece]) -> bool {
    let mut depth = 0usize;
    let mut before: Option<&Piece> = None;
    for p in all {
        match p.kind {
            Kind::Open => {
                // A list, or brackets that are no call.
                if depth == 0 && !before.is_some_and(|b| b.kind == Kind::Word) && before.is_some() {
                    return false;
                }
                depth += 1;
            }
            Kind::Close => depth = depth.saturating_sub(1),
            Kind::Comma if depth == 0 => return false,
            Kind::Sign if depth == 0 && !matches!(&text[p.at.clone()], ":" | "#") => return false,
            Kind::Word | Kind::Whole if depth == 0 => {
                let sheet = |b: &Piece| text[b.at.clone()].ends_with('!');
                let goes_on =
                    |b: &Piece| b.kind == Kind::Sign || sheet(b) || b.at.end == p.at.start;
                if before.is_some_and(|b| !goes_on(b)) {
                    return false;
                }
            }
            _ => {}
        }
        before = Some(p);
    }
    true
}

fn as_operand(text: String) -> String {
    match pieces(&text) {
        Some(all) if is_operand(&text, &all) => text,
        _ => format!("({text})"),
    }
}

/// `formula` with every `LET` written out. As it is when it has none, or when one cannot be: the arguments
/// are not right, a variable is there twice or is not used, or a `LAMBDA` is in it.
pub(crate) fn written_out(formula: &str) -> Cow<'_, str> {
    if !may_call(formula, &[b"LET"]) {
        return Cow::Borrowed(formula);
    }
    let mut text = formula.to_string();
    loop {
        let Some(all) = pieces(&text) else {
            return Cow::Borrowed(formula);
        };
        let calls = calls(&text, &all);
        // The last one has no other in it.
        let Some(call) = calls.last() else {
            return Cow::Owned(text);
        };
        let Some(value) = (calls.iter().all(|c| c.lets))
            .then(|| value_of(&text, &all, call))
            .flatten()
        else {
            return Cow::Borrowed(formula);
        };
        let (from, to) = (all[call.name].at.start, all[call.close].at.end);
        text = format!("{}{}{}", &text[..from], as_operand(value), &text[to..]);
        if text.len() > MAX_TEXT {
            return Cow::Borrowed(formula);
        }
    }
}

/// The text a `LET` stands for.
fn value_of(text: &str, all: &[Piece], call: &Call) -> Option<String> {
    if call.variables.is_empty() {
        return None;
    }
    // Each variable with its value, and whether it was used.
    let mut known: Vec<(String, String, bool)> = Vec::new();
    for (k, arg) in call.args.iter().enumerate() {
        let (first, last) = (all.get(arg.start)?, all.get(arg.end.checked_sub(1)?)?);
        if arg.is_empty() {
            return None;
        }
        if k % 2 == 0 && k + 1 < call.args.len() {
            let name = bare(&text[first.at.clone()]);
            if known.iter().any(|(n, ..)| *n == name) {
                return None;
            }
            known.push((name, String::new(), false));
            continue;
        }
        // The one whose value this is, is not known in it.
        let naming = (k + 1 < call.args.len()).then(|| known.pop()).flatten();
        let mut out = String::new();
        let mut done = first.at.start;
        for p in &all[arg.clone()] {
            let word = &text[p.at.clone()];
            if p.kind != Kind::Word {
                continue;
            }
            let name = bare(word);
            let Some(v) = known.iter_mut().find(|(n, ..)| *n == name) else {
                continue;
            };
            v.2 = true;
            out.push_str(&text[done..p.at.start]);
            out.push_str(&v.1);
            done = p.at.end;
            if out.len() > MAX_TEXT {
                return None;
            }
        }
        out.push_str(&text[done..last.at.end]);
        match naming {
            Some((name, ..)) => known.push((name, as_operand(out), false)),
            None => return known.iter().all(|(.., used)| *used).then_some(out),
        }
    }
    None
}

#[cfg(test)]
#[path = "let_vars_tests.rs"]
mod tests;
