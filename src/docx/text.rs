//! Paragraph text over runs, as the verifier's document model reads it: `w:t` text, `w:tab`
//! and `w:br` as a tab, through hyperlinks, inline content controls, simple fields, smart
//! tags, insertions and moved-to text (never deleted text). Replacing text keeps the run properties of the
//! text it replaces, also when the text is split over several runs; the new text goes in
//! one run with the first replaced run's properties (`replace`). With a [`Rev`] the change
//! is tracked.

use crate::verifier::xml::{El, Node};
use serde::Deserialize;

use super::revise::Rev;
use super::styles::Styles;
use crate::opc::EResult;

pub const CONTAINERS: [&str; 10] = [
    "hyperlink",
    "ins",
    "moveTo",
    "smartTag",
    "sdt",
    "sdtContent",
    "fldSimple",
    "customXml",
    "dir",
    "bdo",
];
/// Run content that is not text and survives a text replacement (pictures, note and comment
/// references).
pub(crate) const SPECIAL: [&str; 7] = [
    "drawing",
    "pict",
    "object",
    "commentReference",
    "footnoteReference",
    "endnoteReference",
    "AlternateContent",
];
pub(crate) const TEXTUAL: [&str; 11] = [
    "t",
    "tab",
    "br",
    "cr",
    "fldChar",
    "instrText",
    "sym",
    "noBreakHyphen",
    "softHyphen",
    "ptab",
    "lastRenderedPageBreak",
];

/// One text item of a run: `path` leads from the container to the run's parent, `run` and
/// `item` are child indices, `start`/`len` the item's position in the paragraph text.
#[derive(Clone, Debug)]
pub struct Seg {
    pub path: Vec<usize>,
    pub run: usize,
    pub item: usize,
    pub start: usize,
    pub len: usize,
    pub is_text: bool,
}

/// The characters a run item stands for, and whether it is `w:t` text: a tab or any break is
/// one `\t` (the layout tells a page break from a line break), a carriage return `\n`, a
/// position tab `\t`, a non-breaking hyphen U+2011, a symbol its character and an inline
/// picture U+FFFC (`para_pictures`), as the layout reads them. None for anything else (a soft
/// hyphen is not drawn).
pub(crate) fn item_chars(x: &El) -> Option<(Vec<char>, bool)> {
    Some(match x.local() {
        "t" => (x.text().chars().collect(), true),
        "tab" | "br" | "ptab" => (vec!['\t'], false),
        "cr" => (vec!['\n'], false),
        "noBreakHyphen" => (vec!['\u{2011}'], false),
        // One character the editor keeps intact (`para_notes`); the page shows its label.
        "footnoteReference" | "endnoteReference" | "footnoteRef" | "endnoteRef" => {
            (vec![super::para_notes::NOTE_CH], false)
        }
        "drawing" | "AlternateContent" if super::para_pictures::counts(x) => {
            (vec![super::para_pictures::PIC_CH], false)
        }
        "sym" => {
            let ch = x
                .attrs
                .iter()
                .find(|(k, _)| crate::verifier::xml::local(k) == "char")
                .and_then(|(_, h)| u32::from_str_radix(h, 16).ok())
                .and_then(char::from_u32)?;
            (vec![crate::docx_layout::bullet_char(ch)], false)
        }
        _ => return None,
    })
}

pub fn segments(c: &El) -> (Vec<char>, Vec<Seg>) {
    fn rec(e: &El, path: &mut Vec<usize>, chars: &mut Vec<char>, segs: &mut Vec<Seg>) {
        for (ci, n) in e.children.iter().enumerate() {
            let Node::El(c) = n else { continue };
            match c.local() {
                "r" => {
                    for (ii, it) in c.children.iter().enumerate() {
                        let Node::El(x) = it else { continue };
                        let Some((txt, is_text)) = item_chars(x) else {
                            continue;
                        };
                        segs.push(Seg {
                            path: path.clone(),
                            run: ci,
                            item: ii,
                            start: chars.len(),
                            len: txt.len(),
                            is_text,
                        });
                        chars.extend(txt);
                    }
                }
                l if CONTAINERS.contains(&l) => {
                    path.push(ci);
                    rec(c, path, chars, segs);
                    path.pop();
                }
                _ => {}
            }
        }
    }
    let (mut chars, mut segs) = (vec![], vec![]);
    rec(c, &mut vec![], &mut chars, &mut segs);
    (chars, segs)
}

/// The text of `c` (note references and inline pictures left out).
pub fn para_text(c: &El) -> String {
    segments(c)
        .0
        .into_iter()
        .filter(|&ch| ch != super::para_notes::NOTE_CH && ch != super::para_pictures::PIC_CH)
        .collect()
}

/// Whether anything in `c` would be lost with it: text, also deleted text of a tracked change, a
/// picture, a note or comment reference, a field, a content control, a formula. Its properties,
/// empty runs and marks such as bookmarks do not count.
pub(crate) fn holds_something(c: &El) -> bool {
    c.els().any(|e| match e.local() {
        "t" | "delText" => !e.text().is_empty(),
        "r" | "ins" | "del" | "moveFrom" | "moveTo" | "hyperlink" | "smartTag" | "customXml" => {
            holds_something(e)
        }
        "pPr"
        | "rPr"
        | "smartTagPr"
        | "customXmlPr"
        | "proofErr"
        | "permStart"
        | "permEnd"
        | "lastRenderedPageBreak" => false,
        // Bookmarks, and where a comment or a moved text begins and ends.
        l => !l.ends_with("RangeStart") && !l.ends_with("RangeEnd") && !l.starts_with("bookmark"),
    })
}

pub fn at_path_mut<'a>(e: &'a mut El, path: &[usize]) -> &'a mut El {
    let mut cur = e;
    for &i in path {
        let Node::El(c) = &mut cur.children[i] else {
            unreachable!("path to an element")
        };
        cur = c;
    }
    cur
}

fn clean_rpr(mut r: El) -> El {
    r.children.retain(|n| !matches!(n, Node::El(e) if matches!(e.local(), "ins" | "del" | "moveFrom" | "moveTo" | "rPrChange")));
    r.name = "w:rPr".into();
    r
}

/// Run properties new text in this container takes: the first run with visible text, else
/// the paragraph mark's properties.
pub fn base_rpr(c: &El) -> Option<El> {
    let (_, segs) = segments(c);
    if let Some(s) = segs.iter().find(|s| s.len > 0) {
        let parent = path_ref(c, &s.path);
        if let Some(Node::El(r)) = parent.children.get(s.run) {
            return r.child("rPr").cloned().map(clean_rpr);
        }
    }
    c.child("pPr")
        .and_then(|p| p.child("rPr"))
        .cloned()
        .map(clean_rpr)
        .filter(|r| r.els().next().is_some())
}

pub(crate) fn path_ref<'a>(e: &'a El, path: &[usize]) -> &'a El {
    let mut cur = e;
    for &i in path {
        let Node::El(c) = &cur.children[i] else {
            unreachable!("path to an element")
        };
        cur = c;
    }
    cur
}

pub fn t_el(text: &str) -> El {
    El::new("w:t")
        .with_attr("xml:space", "preserve")
        .with_text(text)
}

/// Runs for plain text (`\t` → tab, `\n`, U+000B and U+000C → line break) with the given properties.
pub fn text_run(rpr: Option<&El>, text: &str) -> El {
    let mut r = El::new("w:r");
    if let Some(p) = rpr.filter(|p| p.els().next().is_some()) {
        r.children.push(Node::El(p.clone()));
    }
    let mut buf = String::new();
    for ch in text.chars() {
        match ch {
            '\t' | '\n' | '\u{b}' | '\u{c}' => {
                if !buf.is_empty() {
                    r.children.push(Node::El(t_el(&std::mem::take(&mut buf))));
                }
                r.children
                    .push(Node::El(El::new(if ch == '\t' { "w:tab" } else { "w:br" })));
            }
            _ => buf.push(ch),
        }
    }
    if !buf.is_empty() {
        r.children.push(Node::El(t_el(&buf)));
    }
    r
}

/// A complex field (`fldChar` begin / `instrText` / separate / result / end), marked dirty
/// so Word recomputes it; the result shown until then is `result`.
pub fn field_runs(rpr: Option<&El>, instr: &str, result: &str) -> Vec<El> {
    let mk = |child: El| {
        let mut r = El::new("w:r");
        if let Some(p) = rpr.filter(|p| p.els().next().is_some()) {
            r.children.push(Node::El(p.clone()));
        }
        r.children.push(Node::El(child));
        r
    };
    let mut out = vec![
        mk(El::new("w:fldChar")
            .with_attr("w:fldCharType", "begin")
            .with_attr("w:dirty", "true")),
        mk(El::new("w:instrText")
            .with_attr("xml:space", "preserve")
            .with_text(&format!(" {} ", instr.trim()))),
        mk(El::new("w:fldChar").with_attr("w:fldCharType", "separate")),
    ];
    if !result.is_empty() {
        out.push(text_run(rpr, result));
    }
    out.push(mk(El::new("w:fldChar").with_attr("w:fldCharType", "end")));
    out
}

/// Inline content: a string, or formatted text, or a field.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum RunSpec {
    Text(String),
    Styled {
        #[serde(default)]
        text: Option<String>,
        #[serde(default)]
        bold: Option<bool>,
        #[serde(default)]
        italic: Option<bool>,
        #[serde(default)]
        underline: Option<bool>,
        /// Font size in points.
        #[serde(default)]
        size: Option<f64>,
        /// Hex colour, e.g. "C00000".
        #[serde(default)]
        color: Option<String>,
        /// Character style id or name.
        #[serde(default)]
        style: Option<String>,
        /// Font family (e.g. "Consolas" for inline code).
        #[serde(default)]
        font: Option<String>,
        #[serde(default)]
        strike: Option<bool>,
        /// Hyperlink target (http, https or mailto URL); the text defaults to the URL.
        #[serde(default)]
        link: Option<String>,
        /// Field instruction (`PAGE`, `NUMPAGES`, `SEQ Table \* ARABIC`, `DATE`).
        #[serde(default)]
        field: Option<String>,
        #[serde(default)]
        result: Option<String>,
    },
}

/// Run property order of the schema; a paragraph mark's revision marks (`w:ins`, `w:del`,
/// moves) come first and `w:rPrChange` last.
const RPR_ORDER: [&str; 44] = [
    "ins",
    "del",
    "moveFrom",
    "moveTo",
    "rStyle",
    "rFonts",
    "b",
    "bCs",
    "i",
    "iCs",
    "caps",
    "smallCaps",
    "strike",
    "dstrike",
    "outline",
    "shadow",
    "emboss",
    "imprint",
    "noProof",
    "snapToGrid",
    "vanish",
    "webHidden",
    "color",
    "spacing",
    "w",
    "kern",
    "position",
    "sz",
    "szCs",
    "highlight",
    "u",
    "effect",
    "bdr",
    "shd",
    "fitText",
    "vertAlign",
    "rtl",
    "cs",
    "em",
    "lang",
    "eastAsianLayout",
    "specVanish",
    "oMath",
    "rPrChange",
];

/// Sets (or with `None` removes) one run property, in schema order.
pub fn set_rpr(rpr: &mut El, local: &str, el: Option<El>) {
    rpr.children
        .retain(|n| !matches!(n, Node::El(e) if e.local() == local));
    let Some(el) = el else { return };
    let rank = |l: &str| {
        RPR_ORDER
            .iter()
            .position(|x| *x == l)
            .unwrap_or(RPR_ORDER.len() - 1)
    };
    let me = rank(local);
    let pos = rpr
        .children
        .iter()
        .position(|n| matches!(n, Node::El(e) if rank(e.local()) > me))
        .unwrap_or(rpr.children.len());
    rpr.children.insert(pos, Node::El(el));
}

fn flag(on: bool, name: &str) -> Option<El> {
    Some(if on {
        El::new(name)
    } else {
        El::new(name).with_attr("w:val", "0")
    })
}

/// Builds runs from specs on top of `base` (the formatting of the text they replace or
/// continue). Returns the runs and whether a field needing a refresh was written.
pub fn build_runs(
    specs: &[RunSpec],
    base: Option<&El>,
    styles: &Styles,
) -> EResult<(Vec<El>, bool)> {
    let mut out = vec![];
    let mut needs_update = false;
    for s in specs {
        match s {
            RunSpec::Text(t) => out.push(text_run(base, t)),
            RunSpec::Styled {
                text,
                bold,
                italic,
                underline,
                size,
                color,
                style,
                font,
                strike,
                link,
                field,
                result,
            } => {
                let mut rpr = base.cloned().unwrap_or_else(|| El::new("w:rPr"));
                if let Some(st) = style {
                    let id = styles.resolve(st, "character")?;
                    set_rpr(
                        &mut rpr,
                        "rStyle",
                        Some(El::new("w:rStyle").with_attr("w:val", &id)),
                    );
                }
                if let Some(f) = font.as_deref().map(str::trim).filter(|f| !f.is_empty()) {
                    if f.len() > 64 || f.chars().any(|c| c.is_control()) {
                        return Err(format!("font name '{f}' is not valid"));
                    }
                    set_rpr(
                        &mut rpr,
                        "rFonts",
                        Some(
                            El::new("w:rFonts")
                                .with_attr("w:ascii", f)
                                .with_attr("w:hAnsi", f)
                                .with_attr("w:cs", f),
                        ),
                    );
                }
                if let Some(x) = strike {
                    set_rpr(&mut rpr, "strike", flag(*x, "w:strike"));
                }
                if let Some(url) = link {
                    if field.is_some() {
                        return Err("a run cannot be both a link and a field".into());
                    }
                    let url = super::media::check_url(url)?;
                    match styles
                        .resolve("Hyperlink", "character")
                        .ok()
                        .filter(|_| style.is_none())
                    {
                        Some(id) => set_rpr(
                            &mut rpr,
                            "rStyle",
                            Some(El::new("w:rStyle").with_attr("w:val", &id)),
                        ),
                        None if style.is_none() => {
                            set_rpr(
                                &mut rpr,
                                "color",
                                Some(El::new("w:color").with_attr("w:val", "0563C1")),
                            );
                            set_rpr(
                                &mut rpr,
                                "u",
                                Some(El::new("w:u").with_attr("w:val", "single")),
                            );
                        }
                        None => {}
                    }
                    let shown = text.as_deref().filter(|t| !t.is_empty()).unwrap_or(&url);
                    out.push(super::media::hyperlink(
                        &url,
                        vec![text_run(Some(&rpr), shown)],
                    ));
                    continue;
                }
                if let Some(b) = bold {
                    set_rpr(&mut rpr, "b", flag(*b, "w:b"));
                    set_rpr(&mut rpr, "bCs", flag(*b, "w:bCs"));
                }
                if let Some(i) = italic {
                    set_rpr(&mut rpr, "i", flag(*i, "w:i"));
                    set_rpr(&mut rpr, "iCs", flag(*i, "w:iCs"));
                }
                if let Some(u) = underline {
                    set_rpr(
                        &mut rpr,
                        "u",
                        Some(El::new("w:u").with_attr("w:val", if *u { "single" } else { "none" })),
                    );
                }
                if let Some(pt) = size {
                    if !(1.0..=1638.0).contains(pt) {
                        return Err(format!("font size {pt} pt is out of range"));
                    }
                    let half = ((pt * 2.0).round() as i64).to_string();
                    set_rpr(
                        &mut rpr,
                        "sz",
                        Some(El::new("w:sz").with_attr("w:val", &half)),
                    );
                    set_rpr(
                        &mut rpr,
                        "szCs",
                        Some(El::new("w:szCs").with_attr("w:val", &half)),
                    );
                }
                if let Some(c) = color {
                    let c = c.trim_start_matches('#');
                    if c.len() != 6 || !c.chars().all(|x| x.is_ascii_hexdigit()) {
                        return Err(format!("colour '{c}' must be 6 hex digits"));
                    }
                    set_rpr(
                        &mut rpr,
                        "color",
                        Some(El::new("w:color").with_attr("w:val", &c.to_ascii_uppercase())),
                    );
                }
                match field {
                    Some(f) => {
                        let name = f
                            .split_whitespace()
                            .next()
                            .unwrap_or("")
                            .to_ascii_uppercase();
                        if name.is_empty() {
                            return Err("'field' needs an instruction such as PAGE".into());
                        }
                        needs_update |=
                            !matches!(name.as_str(), "PAGE" | "NUMPAGES" | "SECTIONPAGES");
                        out.extend(field_runs(
                            Some(&rpr),
                            f,
                            result.as_deref().or(text.as_deref()).unwrap_or(""),
                        ));
                    }
                    None => out.push(text_run(Some(&rpr), text.as_deref().unwrap_or(""))),
                }
            }
        }
    }
    Ok((out, needs_update))
}

/// Run properties without highlighting and shading (`clear_highlight`: template field marks
/// such as yellow `[Company]` placeholders do not carry over to the filled-in text).
pub fn clear_marks(rpr: Option<El>) -> Option<El> {
    let mut r = rpr?;
    r.children
        .retain(|n| !matches!(n, Node::El(e) if matches!(e.local(), "highlight" | "shd")));
    Some(r)
}

pub(crate) fn run_has(r: &El, set: &[&str]) -> bool {
    r.els().any(|x| set.contains(&x.local()))
}

/// Removes the text of a container (recursively), keeping markers and special runs;
/// returns the child index where the first text was.
fn strip_text(c: &mut El) -> Option<usize> {
    let mut first = None;
    let mut out: Vec<Node> = vec![];
    for n in std::mem::take(&mut c.children) {
        match n {
            Node::El(r) if r.local() == "r" => {
                if run_has(&r, &SPECIAL) {
                    let mut k = r;
                    k.children
                        .retain(|x| !matches!(x, Node::El(e) if TEXTUAL.contains(&e.local())));
                    out.push(Node::El(k));
                } else if first.is_none() {
                    first = Some(out.len());
                }
            }
            Node::El(e) if e.local() == "proofErr" => {}
            Node::El(mut e) if CONTAINERS.contains(&e.local()) => {
                let had = strip_text(&mut e).is_some();
                if had && first.is_none() {
                    first = Some(out.len());
                }
                let content = e.els().any(|x| !matches!(x.local(), "rPr" | "fldData"));
                if content || !had {
                    out.push(Node::El(e));
                }
            }
            other => out.push(other),
        }
    }
    c.children = out;
    first
}

/// Like [`strip_text`] but tracked: text runs are wrapped in `w:del` in place.
fn delete_text(c: &mut El, rev: &mut Rev) -> Option<usize> {
    let mut first = None;
    let mut out: Vec<Node> = vec![];
    let mut pending: Vec<El> = vec![];
    let flush =
        |out: &mut Vec<Node>, pending: &mut Vec<El>, rev: &mut Rev, first: &mut Option<usize>| {
            if !pending.is_empty() {
                if first.is_none() {
                    *first = Some(out.len() + 1);
                }
                out.push(Node::El(rev.del(std::mem::take(pending))));
            }
        };
    for n in std::mem::take(&mut c.children) {
        match n {
            Node::El(r) if r.local() == "r" && !run_has(&r, &SPECIAL) => pending.push(r),
            Node::El(e)
                if e.local() == "ins"
                    && super::attr(&e, "author") == Some(rev.author.as_str())
                    && super::attr(&e, "date") == Some(rev.date.as_str()) =>
            {
                if first.is_none() {
                    first = Some(out.len());
                }
            }
            Node::El(mut e) if CONTAINERS.contains(&e.local()) => {
                flush(&mut out, &mut pending, rev, &mut first);
                if delete_text(&mut e, rev).is_some() && first.is_none() {
                    first = Some(out.len() + 1);
                }
                out.push(Node::El(e));
            }
            Node::El(e) if e.local() == "proofErr" => {}
            other => {
                flush(&mut out, &mut pending, rev, &mut first);
                out.push(other);
            }
        }
    }
    flush(&mut out, &mut pending, rev, &mut first);
    c.children = out;
    first
}

/// Replaces all text of a paragraph or inline control with `runs` (inserted where the first
/// text was, after the paragraph properties when there was none).
pub fn set_text(c: &mut El, runs: Vec<El>, rev: Option<&mut Rev>) {
    let after_props = c
        .children
        .iter()
        .position(
            |n| matches!(n, Node::El(e) if !matches!(e.local(), "pPr" | "sdtPr" | "sdtEndPr")),
        )
        .unwrap_or(c.children.len());
    match rev {
        Some(rev) => {
            let at = delete_text(c, rev)
                .unwrap_or(after_props)
                .min(c.children.len());
            if !runs.is_empty() {
                c.children.insert(at, Node::El(rev.ins(runs)));
            }
        }
        None => {
            let at = strip_text(c).unwrap_or(after_props).min(c.children.len());
            for (k, r) in runs.into_iter().enumerate() {
                c.children.insert(at + k, Node::El(r));
            }
        }
    }
}
