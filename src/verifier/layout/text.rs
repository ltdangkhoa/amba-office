//! Greedy line breaking over measured runs, shared by the pptx and docx checks.

use super::{is_wide, width_pt, Metrics};

/// One run of text with its effective font.
#[derive(Clone, Debug)]
pub struct Run {
    pub text: String,
    pub size_pt: f64,
    pub family: String,
    pub bold: bool,
}

/// Lines and widths of one paragraph wrapped at `avail_pt` (`wrap = false`: one line per
/// explicit break).
#[derive(Clone, Debug, Default)]
pub struct Wrapped {
    pub lines: usize,
    pub max_line_pt: f64,
    /// Widest unbreakable token (for "long unbroken string").
    pub widest_token_pt: f64,
    pub widest_token: String,
}

enum Tok {
    Word(f64, String),
    Space(f64),
    Break,
}

fn tokens(m: &dyn Metrics, runs: &[Run]) -> Vec<Tok> {
    let mut out = Vec::new();
    for r in runs {
        let mut word = String::new();
        let flush = |word: &mut String, out: &mut Vec<Tok>| {
            if !word.is_empty() {
                out.push(Tok::Word(
                    width_pt(m, word, r.size_pt, &r.family, r.bold),
                    std::mem::take(word),
                ));
            }
        };
        for c in r.text.chars() {
            if c == '\n' || c == '\u{b}' {
                flush(&mut word, &mut out);
                out.push(Tok::Break);
            } else if c.is_whitespace() {
                flush(&mut word, &mut out);
                out.push(Tok::Space(
                    width_pt(m, " ", r.size_pt, &r.family, r.bold)
                        * if c == '\t' { 4.0 } else { 1.0 },
                ));
            } else if is_wide(c) {
                flush(&mut word, &mut out);
                out.push(Tok::Word(
                    width_pt(m, &c.to_string(), r.size_pt, &r.family, r.bold),
                    c.to_string(),
                ));
            } else {
                word.push(c);
                if c == '-' || c == '/' {
                    // Break opportunity after a hyphen or slash (URLs, ranges).
                    flush(&mut word, &mut out);
                }
            }
        }
        flush(&mut word, &mut out);
    }
    out
}

/// Wraps `runs` at `avail_pt` (`wrap = false`: one line per explicit break).
pub fn wrap(m: &dyn Metrics, runs: &[Run], avail_pt: f64, wrap: bool) -> Wrapped {
    let avail = avail_pt.max(1.0);
    let mut w = Wrapped {
        lines: 1,
        ..Default::default()
    };
    let (mut line, mut pending) = (0.0f64, 0.0f64);
    // Glued word pieces (split at '-' or '/') still form one visual token for "widest".
    let (mut glued_w, mut glued) = (0.0f64, String::new());
    for t in tokens(m, runs) {
        match t {
            Tok::Break => {
                w.max_line_pt = w.max_line_pt.max(line);
                w.lines += 1;
                line = 0.0;
                pending = 0.0;
                glued_w = 0.0;
                glued.clear();
            }
            Tok::Space(s) => {
                pending += s;
                glued_w = 0.0;
                glued.clear();
            }
            Tok::Word(ww, s) => {
                glued_w += ww;
                glued.push_str(&s);
                if glued_w > w.widest_token_pt && !s.chars().all(is_wide) {
                    w.widest_token_pt = glued_w;
                    w.widest_token = glued.clone();
                }
                if s.ends_with('-') || s.ends_with('/') {
                    glued_w = 0.0;
                    glued.clear();
                }
                if wrap && line > 0.0 && line + pending + ww > avail {
                    w.max_line_pt = w.max_line_pt.max(line);
                    w.lines += 1;
                    line = ww;
                } else {
                    line += pending + ww;
                }
                pending = 0.0;
                if wrap && line > avail {
                    // A word longer than the line is broken mid-word.
                    let extra = (line / avail).ceil() as usize - 1;
                    w.lines += extra;
                    w.max_line_pt = w.max_line_pt.max(avail);
                    line -= extra as f64 * avail;
                }
            }
        }
    }
    w.max_line_pt = w.max_line_pt.max(line);
    w
}
