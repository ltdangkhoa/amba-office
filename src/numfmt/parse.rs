//! Format-code parser: splits a code into sections and each section into tokens.
//!
//! Parsing never fails. Anything not understood becomes literal text, which is how Excel
//! renders most stray characters too.

use crate::color::{number_format_color, Rgba};

/// A digit placeholder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ph {
    /// `0`: a digit, or a zero when there is none.
    Zero,
    /// `#`: a digit, or nothing.
    Hash,
    /// `?`: a digit, or a space.
    Q,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DtPart {
    Year,
    Month,
    Minute,
    /// `m`/`mm` before disambiguation; never left in a parsed section.
    MonthOrMinute,
    Day,
    Hour,
    Second,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unit {
    H,
    M,
    S,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Tok {
    Lit(String),
    /// `_x`: blank space as wide as `x` (rendered as one space, reported as a pad).
    Skip(char),
    /// `*x`: repeat `x` to fill the cell.
    Fill(char),
    Digit(Ph),
    Point,
    Comma,
    Percent,
    Exp {
        plus: bool,
        upper: bool,
    },
    Slash,
    At,
    General,
    Dt {
        part: DtPart,
        len: usize,
        ch: char,
    },
    /// `AM/PM` (`None`) or `A/P` with the letters as written.
    AmPm(Option<(char, char)>),
    Elapsed(Unit, usize),
    SubSecond(usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Cmp {
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
}

impl Cmp {
    pub fn test(self, v: f64, b: f64) -> bool {
        match self {
            Cmp::Lt => v < b,
            Cmp::Le => v <= b,
            Cmp::Gt => v > b,
            Cmp::Ge => v >= b,
            Cmp::Eq => v == b,
            Cmp::Ne => v != b,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Number,
    Date,
    Text,
    Empty,
}

/// `[$-F800]` / `[$-F400]`: the section is replaced by the locale's long date / time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum System {
    LongDate,
    LongTime,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Section {
    pub toks: Vec<Tok>,
    pub color: Option<Rgba>,
    pub cond: Option<(Cmp, f64)>,
    pub lcid: Option<u32>,
    pub system: Option<System>,
    pub kind: Kind,
}

/// Splits on `;` outside quotes, escapes and brackets.
fn split_sections(code: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut chars = code.chars().peekable();
    let mut quote = false;
    let mut bracket = false;
    while let Some(c) = chars.next() {
        let cur = out.last_mut().expect("one section");
        match c {
            '"' if !bracket => {
                quote = !quote;
                cur.push(c);
            }
            '\\' | '_' | '*' if !quote && !bracket => {
                cur.push(c);
                if let Some(n) = chars.next() {
                    cur.push(n);
                }
            }
            '[' if !quote => {
                bracket = true;
                cur.push(c);
            }
            ']' if !quote => {
                bracket = false;
                cur.push(c);
            }
            ';' if !quote && !bracket => out.push(String::new()),
            _ => cur.push(c),
        }
    }
    out
}

pub(crate) fn parse_code(code: &str) -> Vec<Section> {
    split_sections(code)
        .iter()
        .map(|s| parse_section(s))
        .collect()
}

fn push_lit(toks: &mut Vec<Tok>, s: &str) {
    if s.is_empty() {
        return;
    }
    if let Some(Tok::Lit(l)) = toks.last_mut() {
        l.push_str(s);
    } else {
        toks.push(Tok::Lit(s.to_string()));
    }
}

fn starts_ci(chars: &[char], i: usize, word: &str) -> bool {
    let w: Vec<char> = word.chars().collect();
    chars.len() >= i + w.len()
        && chars[i..i + w.len()]
            .iter()
            .zip(&w)
            .all(|(a, b)| a.to_ascii_lowercase() == *b)
}

pub(crate) fn parse_section(src: &str) -> Section {
    let chars: Vec<char> = src.chars().collect();
    let mut sec = Section {
        toks: vec![],
        color: None,
        cond: None,
        lcid: None,
        system: None,
        kind: Kind::Number,
    };
    let mut toks: Vec<Tok> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '"' => {
                let end = chars[i + 1..]
                    .iter()
                    .position(|&x| x == '"')
                    .map(|p| i + 1 + p)
                    .unwrap_or(chars.len());
                let s: String = chars[i + 1..end].iter().collect();
                push_lit(&mut toks, &s);
                i = end + 1;
                continue;
            }
            '\\' => {
                if let Some(&n) = chars.get(i + 1) {
                    push_lit(&mut toks, &n.to_string());
                }
                i += 2;
                continue;
            }
            '_' => {
                toks.push(Tok::Skip(chars.get(i + 1).copied().unwrap_or(' ')));
                i += 2;
                continue;
            }
            '*' => {
                if let Some(&n) = chars.get(i + 1) {
                    toks.push(Tok::Fill(n));
                }
                i += 2;
                continue;
            }
            '[' => {
                if let Some(p) = chars[i + 1..].iter().position(|&x| x == ']') {
                    let inner: String = chars[i + 1..i + 1 + p].iter().collect();
                    bracket(&inner, &mut sec, &mut toks);
                    i += p + 2;
                } else {
                    push_lit(&mut toks, "[");
                    i += 1;
                }
                continue;
            }
            '0' => toks.push(Tok::Digit(Ph::Zero)),
            '#' => toks.push(Tok::Digit(Ph::Hash)),
            '?' => toks.push(Tok::Digit(Ph::Q)),
            '.' => toks.push(Tok::Point),
            ',' => toks.push(Tok::Comma),
            '%' => toks.push(Tok::Percent),
            '/' => toks.push(Tok::Slash),
            '@' => toks.push(Tok::At),
            'E' | 'e' if matches!(chars.get(i + 1), Some('+') | Some('-')) => {
                toks.push(Tok::Exp {
                    plus: chars[i + 1] == '+',
                    upper: c == 'E',
                });
                i += 2;
                continue;
            }
            'G' | 'g' if starts_ci(&chars, i, "general") => {
                toks.push(Tok::General);
                i += 7;
                continue;
            }
            'A' | 'a' if starts_ci(&chars, i, "am/pm") => {
                toks.push(Tok::AmPm(None));
                i += 5;
                continue;
            }
            'A' | 'a'
                if chars.get(i + 1) == Some(&'/')
                    && matches!(chars.get(i + 2), Some('P') | Some('p')) =>
            {
                toks.push(Tok::AmPm(Some((c, chars[i + 2]))));
                i += 3;
                continue;
            }
            'y' | 'Y' | 'm' | 'M' | 'd' | 'D' | 'h' | 'H' | 's' | 'S' => {
                let lc = c.to_ascii_lowercase();
                let len = chars[i..]
                    .iter()
                    .take_while(|x| x.to_ascii_lowercase() == lc)
                    .count();
                let part = match lc {
                    'y' => DtPart::Year,
                    'm' => DtPart::MonthOrMinute,
                    'd' => DtPart::Day,
                    'h' => DtPart::Hour,
                    _ => DtPart::Second,
                };
                toks.push(Tok::Dt { part, len, ch: c });
                i += len;
                continue;
            }
            _ => push_lit(&mut toks, &c.to_string()),
        }
        i += 1;
    }
    sec.toks = finish(toks);
    sec.kind = kind_of(&sec);
    sec
}

fn bracket(inner: &str, sec: &mut Section, toks: &mut Vec<Tok>) {
    let t = inner.trim();
    if let Some(rest) = t.strip_prefix('$') {
        let (cur, code) = rest.split_once('-').unwrap_or((rest, ""));
        push_lit(toks, cur);
        let code = code.trim().to_ascii_lowercase();
        if code.starts_with("x-sysdate") {
            sec.system = Some(System::LongDate);
        } else if code.starts_with("x-systime") {
            sec.system = Some(System::LongTime);
        } else if let Ok(v) = u32::from_str_radix(&code, 16) {
            match v & 0xFFFF {
                0xF800 => sec.system = Some(System::LongDate),
                0xF400 => sec.system = Some(System::LongTime),
                l => sec.lcid = Some(l),
            }
        }
        return;
    }
    let first = t.chars().next();
    if matches!(first, Some('<') | Some('>') | Some('=')) {
        let (op, n) = if let Some(r) = t.strip_prefix(">=") {
            (Cmp::Ge, r)
        } else if let Some(r) = t.strip_prefix("<=") {
            (Cmp::Le, r)
        } else if let Some(r) = t.strip_prefix("<>") {
            (Cmp::Ne, r)
        } else if let Some(r) = t.strip_prefix('>') {
            (Cmp::Gt, r)
        } else if let Some(r) = t.strip_prefix('<') {
            (Cmp::Lt, r)
        } else {
            (Cmp::Eq, &t[1..])
        };
        if let Ok(v) = n.trim().parse::<f64>() {
            sec.cond = Some((op, v));
        }
        return;
    }
    if let Some(c) = number_format_color(t) {
        sec.color = Some(c);
        return;
    }
    let lower = t.to_ascii_lowercase();
    if let Some(u) = lower.chars().next() {
        if lower.chars().all(|x| x == u) {
            let unit = match u {
                'h' => Some(Unit::H),
                'm' => Some(Unit::M),
                's' => Some(Unit::S),
                _ => None,
            };
            if let Some(unit) = unit {
                toks.push(Tok::Elapsed(unit, lower.len()));
            }
        }
    }
    // Anything else (`[DBNum1]`, calendar tags, …) is ignored.
}

fn is_dt(t: &Tok) -> bool {
    matches!(t, Tok::Dt { .. } | Tok::AmPm(_) | Tok::Elapsed(..))
}

fn dt_literal(t: &Tok) -> String {
    match t {
        Tok::Dt { len, ch, .. } => ch.to_string().repeat(*len),
        Tok::AmPm(None) => "AM/PM".into(),
        Tok::AmPm(Some((a, p))) => format!("{a}/{p}"),
        _ => String::new(),
    }
}

/// Date sections: `.0`–`.000` become sub-seconds and `m`/`mm` is resolved to month or
/// minute. Number sections: stray date letters become literals.
fn finish(toks: Vec<Tok>) -> Vec<Tok> {
    if !toks.iter().any(is_dt) {
        return toks;
    }
    let mut out: Vec<Tok> = Vec::with_capacity(toks.len());
    let mut i = 0;
    let mut stray_digits = false;
    while i < toks.len() {
        if toks[i] == Tok::Point {
            let n = toks[i + 1..]
                .iter()
                .take_while(|t| **t == Tok::Digit(Ph::Zero))
                .count();
            if n > 0 {
                out.push(Tok::SubSecond(n.min(3)));
                i += 1 + n;
                continue;
            }
            out.push(Tok::Lit(".".into()));
            i += 1;
            continue;
        }
        if matches!(toks[i], Tok::Digit(_) | Tok::Exp { .. } | Tok::Percent) {
            stray_digits = true;
        }
        out.push(toks[i].clone());
        i += 1;
    }
    if stray_digits {
        // A number section with letters in it (`0 d`): the letters are text.
        let mut plain = Vec::with_capacity(toks.len());
        for t in toks {
            if is_dt(&t) {
                push_lit(&mut plain, &dt_literal(&t));
            } else {
                plain.push(t);
            }
        }
        return plain;
    }
    resolve_minutes(&mut out);
    out
}

fn resolve_minutes(toks: &mut [Tok]) {
    let kinds: Vec<Option<DtPart>> = toks
        .iter()
        .map(|t| match t {
            Tok::Dt { part, .. } => Some(*part),
            Tok::Elapsed(Unit::H, _) => Some(DtPart::Hour),
            Tok::Elapsed(Unit::S, _) => Some(DtPart::Second),
            Tok::Elapsed(Unit::M, _) => Some(DtPart::Minute),
            _ => None,
        })
        .collect();
    // `s:m` has minutes as well, unless the code has a day or a year beside it.
    let date = |k: &Option<DtPart>| matches!(k, Some(DtPart::Day | DtPart::Year));
    let one_m = kinds
        .iter()
        .flatten()
        .filter(|k| **k == DtPart::MonthOrMinute);
    let time = one_m.count() == 1 && !kinds.iter().any(date);
    for i in 0..toks.len() {
        if let Tok::Dt {
            part: part @ DtPart::MonthOrMinute,
            len,
            ..
        } = &mut toks[i]
        {
            let prev = kinds[..i].iter().rev().flatten().next();
            let next = kinds[i + 1..].iter().flatten().next();
            let minute = *len <= 2
                && (prev == Some(&DtPart::Hour)
                    || next == Some(&DtPart::Second)
                    || (time && prev == Some(&DtPart::Second)));
            *part = if minute {
                DtPart::Minute
            } else {
                DtPart::Month
            };
        }
    }
}

fn kind_of(sec: &Section) -> Kind {
    if sec.system.is_some()
        || sec.toks.iter().any(is_dt)
        || sec.toks.iter().any(|t| matches!(t, Tok::SubSecond(_)))
    {
        return Kind::Date;
    }
    if sec.toks.is_empty() {
        return Kind::Empty;
    }
    let digits = sec
        .toks
        .iter()
        .any(|t| matches!(t, Tok::Digit(_) | Tok::General));
    if !digits && sec.toks.contains(&Tok::At) {
        return Kind::Text;
    }
    Kind::Number
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_and_quotes() {
        let s = parse_code(r#"#,##0;[Red]"(";"x;y"\;@"#);
        assert_eq!(s.len(), 3);
        assert_eq!(s[1].color, Some(Rgba::rgb(255, 0, 0)));
        assert_eq!(s[2].kind, Kind::Text);
    }

    #[test]
    fn minute_vs_month() {
        let s = parse_section("h:mm dd/mm/yy mm:ss");
        let parts: Vec<DtPart> = s
            .toks
            .iter()
            .filter_map(|t| {
                if let Tok::Dt { part, .. } = t {
                    Some(*part)
                } else {
                    None
                }
            })
            .collect();
        use DtPart::*;
        assert_eq!(parts, vec![Hour, Minute, Day, Month, Year, Minute, Second]);
    }

    #[test]
    fn brackets() {
        let s = parse_section("[$₫-42A]#,##0");
        assert_eq!(s.lcid, Some(0x42A));
        assert_eq!(s.toks[0], Tok::Lit("₫".into()));
        assert_eq!(parse_section("[$-F800]dddd").system, Some(System::LongDate));
        assert_eq!(parse_section("[>=100]0").cond, Some((Cmp::Ge, 100.0)));
        assert_eq!(parse_section("[h]:mm").toks[0], Tok::Elapsed(Unit::H, 1));
        assert_eq!(
            parse_section("[Color10]0").color,
            Some(Rgba::rgb(0, 128, 0))
        );
    }
}
