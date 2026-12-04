//! The owner's character and paragraph format on a slide (P3 format bar of M122): bold, italic,
//! underline, strike, size, colour and font over a character range of one paragraph, and
//! alignment, bullets and level of the paragraph. Only the runs the range touches change:
//!
//! * a run the range cuts is split at the range edges (each piece keeps the run's other
//!   properties); a run the range covers keeps its element and only its `a:rPr` changes,
//! * after the change, neighbouring runs the change touched are merged again when their
//!   `a:rPr` are identical,
//! * every other run, paragraph, shape and part stays byte-identical (the verification gate
//!   sees the shape as the only change).
//!
//! # Addressing and range
//! As [`super::para_edit`]: `(slide, shape_id, para)`; `from..to` are character offsets in the
//! paragraph's text (a line break counts one, as in the text editor). A collapsed range
//! (`from >= to`) formats the whole paragraph. In an empty paragraph the character format goes
//! to `a:endParaRPr`, which the next typed text takes.
//!
//! # What is written
//! * `b`, `i` (`1`/`0`), `u` (`sng`/`none`), `strike` (`sngStrike`/`noStrike`) and `sz`
//!   (hundredths of a point, 100..=400000) attributes of `a:rPr`; an explicit `0` overrides a
//!   style that is bold (a title), so "off" always shows,
//! * colour: the fill of the rPr becomes `a:solidFill/a:srgbClr`; font: `a:latin`, `a:ea` and
//!   `a:cs` with the same `typeface`; children are placed in schema order,
//! * paragraph: `a:pPr algn` (`l`, `ctr`, `r`, `just`), `lvl` (0..=8, attribute left out at 0),
//!   bullets on (`a:buFont` + `a:buChar`, a hanging indent unless a style has one) or off
//!   (`a:buNone`, indent 0).
//!
//! [`read_format`] reads the same properties back as the slide resolves them (run, paragraph,
//! shape list style, layout, master, theme); a property that differs inside the range is `None`.

use crate::verifier::xml::{El, Node};
use serde::{Deserialize, Serialize};

use super::ops::DeckScope;
use super::para_edit::{
    cell_para, locate_at, text_body_mut, text_items, Located, ParaError, ParaRefusal, Target,
};
use super::shapes::{at, at_mut, placeholder, sp_tree, sp_tree_mut, type_matches};
use super::Deck;

/// Smallest `sz` (hundredths of a point) PowerPoint accepts.
pub const MIN_SIZE: u32 = 100;
/// Largest `sz` (hundredths of a point).
pub const MAX_SIZE: u32 = 400_000;
/// Deepest paragraph level (`lvl`).
pub const MAX_LEVEL: u8 = 8;
/// Hanging indent a bullet gets when no style gives one (EMU, 0.375 inch).
const BULLET_INDENT: &str = "342900";

/// What to change; `None` leaves a property as it is.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FormatChange {
    /// Bold.
    pub bold: Option<bool>,
    /// Italic.
    pub italic: Option<bool>,
    /// Single underline.
    pub underline: Option<bool>,
    /// Single strikethrough.
    pub strike: Option<bool>,
    /// Hundredths of a point.
    pub size: Option<u32>,
    /// `RRGGBB`.
    pub color: Option<String>,
    /// Typeface name for `a:latin`, `a:ea` and `a:cs`.
    pub font: Option<String>,
    /// `left`, `center`, `right` or `justify`.
    pub align: Option<String>,
    /// Bullet on or off.
    pub bullet: Option<bool>,
    /// 0..=8.
    pub level: Option<u8>,
}

impl FormatChange {
    fn has_chars(&self) -> bool {
        self.bold.is_some()
            || self.italic.is_some()
            || self.underline.is_some()
            || self.strike.is_some()
            || self.size.is_some()
            || self.color.is_some()
            || self.font.is_some()
    }

    fn has_para(&self) -> bool {
        self.align.is_some() || self.bullet.is_some() || self.level.is_some()
    }

    /// Normalises the colour to upper case and refuses values the engine does not write.
    fn checked(&self) -> Result<Self, ParaRefusal> {
        let mut c = self.clone();
        if !c.has_chars() && !c.has_para() {
            return Err(ParaRefusal::NoChange);
        }
        if c.size.is_some_and(|s| !(MIN_SIZE..=MAX_SIZE).contains(&s)) {
            return Err(ParaRefusal::BadFormat);
        }
        if let Some(col) = &c.color {
            let hex = col.trim_start_matches('#');
            if hex.len() != 6 || !hex.chars().all(|ch| ch.is_ascii_hexdigit()) {
                return Err(ParaRefusal::BadFormat);
            }
            c.color = Some(hex.to_ascii_uppercase());
        }
        if let Some(f) = &c.font {
            let f = f.trim();
            if f.is_empty() || f.chars().count() > 64 || f.chars().any(char::is_control) {
                return Err(ParaRefusal::BadFormat);
            }
            c.font = Some(f.to_string());
        }
        if c.align.as_deref().is_some_and(|a| algn_code(a).is_none())
            || c.level.is_some_and(|l| l > MAX_LEVEL)
        {
            return Err(ParaRefusal::BadFormat);
        }
        Ok(c)
    }
}

fn algn_code(a: &str) -> Option<&'static str> {
    match a {
        "left" => Some("l"),
        "center" => Some("ctr"),
        "right" => Some("r"),
        "justify" => Some("just"),
        _ => None,
    }
}

fn algn_name(code: &str) -> Option<&'static str> {
    match code {
        "l" => Some("left"),
        "ctr" => Some("center"),
        "r" => Some("right"),
        "just" | "justLow" | "dist" | "thaiDist" => Some("justify"),
        _ => None,
    }
}

/// A done format change: the package ready for the gate.
pub struct Formatted {
    /// The edited package.
    pub bytes: Vec<u8>,
    /// What the change declares it touches (input to the verification gate).
    pub scope: DeckScope,
}

// ─── Tree helpers ───

fn same(a: &El, b: &El) -> bool {
    a.name == b.name
        && a.attrs == b.attrs
        && a.children.len() == b.children.len()
        && a.children
            .iter()
            .zip(&b.children)
            .all(|(x, y)| match (x, y) {
                (Node::El(x), Node::El(y)) => same(x, y),
                (Node::Text(x), Node::Text(y)) | (Node::Raw(x), Node::Raw(y)) => x == y,
                _ => false,
            })
}

fn same_opt(a: Option<&El>, b: Option<&El>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => same(a, b),
        _ => false,
    }
}

/// `a:` from `a:r` (the prefix new children get).
fn prefix_of(name: &str) -> &str {
    name.rsplit_once(':')
        .map_or("", |(p, _)| &name[..p.len() + 1])
}

const RPR_ORDER: &[&[&str]] = &[
    &["ln"],
    &[
        "noFill",
        "solidFill",
        "gradFill",
        "blipFill",
        "pattFill",
        "grpFill",
    ],
    &["effectLst", "effectDag"],
    &["highlight"],
    &["uLnTx", "uLn"],
    &["uFillTx", "uFill"],
    &["latin"],
    &["ea"],
    &["cs"],
    &["sym"],
    &["hlinkClick"],
    &["hlinkMouseOver"],
    &["rtl"],
    &["extLst"],
];

const PPR_ORDER: &[&[&str]] = &[
    &["lnSpc"],
    &["spcBef"],
    &["spcAft"],
    &["buClrTx", "buClr"],
    &["buSzTx", "buSzPct", "buSzPts"],
    &["buFontTx", "buFont"],
    &["buNone", "buAutoNum", "buChar", "buBlip"],
    &["tabLst"],
    &["defRPr"],
    &["extLst"],
];

fn rank(order: &[&[&str]], local: &str) -> usize {
    order
        .iter()
        .position(|g| g.contains(&local))
        .unwrap_or(order.len())
}

/// Puts `child` into `parent` in schema order, replacing a child of the same group.
fn put(parent: &mut El, order: &[&[&str]], child: El) {
    let r = rank(order, child.local());
    parent
        .children
        .retain(|n| !matches!(n, Node::El(e) if rank(order, e.local()) == r));
    let at = parent
        .children
        .iter()
        .position(|n| matches!(n, Node::El(e) if rank(order, e.local()) > r))
        .unwrap_or(parent.children.len());
    parent.children.insert(at, Node::El(child));
}

fn drop_group(parent: &mut El, order: &[&[&str]], local: &str) {
    let r = rank(order, local);
    parent
        .children
        .retain(|n| !matches!(n, Node::El(e) if rank(order, e.local()) == r));
}

/// Applies the character part of `ch` to run properties `rpr` (`a:rPr` or `a:endParaRPr`).
fn apply_chars(rpr: &mut El, ch: &FormatChange) {
    let pre = prefix_of(&rpr.name).to_string();
    let flag = |v: bool, on: &str, off: &str| if v { on.to_string() } else { off.to_string() };
    if let Some(v) = ch.bold {
        rpr.set("b", &flag(v, "1", "0"));
    }
    if let Some(v) = ch.italic {
        rpr.set("i", &flag(v, "1", "0"));
    }
    if let Some(v) = ch.underline {
        rpr.set("u", &flag(v, "sng", "none"));
    }
    if let Some(v) = ch.strike {
        rpr.set("strike", &flag(v, "sngStrike", "noStrike"));
    }
    if let Some(s) = ch.size {
        rpr.set("sz", &s.to_string());
    }
    if let Some(c) = &ch.color {
        let fill = El::new(&format!("{pre}solidFill"))
            .with_child(El::new(&format!("{pre}srgbClr")).with_attr("val", c));
        put(rpr, RPR_ORDER, fill);
    }
    if let Some(f) = &ch.font {
        for slot in ["latin", "ea", "cs"] {
            put(
                rpr,
                RPR_ORDER,
                El::new(&format!("{pre}{slot}")).with_attr("typeface", f),
            );
        }
    }
}

/// The `a:rPr` of a run or break, created first in the element when it has none.
fn rpr_of(run: &mut El) -> &mut El {
    if run.child("rPr").is_none() {
        let name = format!("{}rPr", prefix_of(&run.name));
        run.children.insert(0, Node::El(El::new(&name)));
    }
    run.child_mut("rPr").expect("rPr")
}

/// Characters of a run, break or field as the text edit reads them (a `slidenum` field reads
/// as the slide's number, other fields as their cached text).
fn chars_in(c: &El, slide: usize) -> usize {
    match c.local() {
        "r" => c.child("t").map_or(0, |t| t.text().chars().count()),
        "br" => 1,
        "fld" if c.get("type") == Some("slidenum") => slide.to_string().chars().count(),
        "fld" => c.child("t").map_or(0, |t| t.text().chars().count()),
        _ => 0,
    }
}

fn run_with_text(src: &El, text: String) -> El {
    let mut r = src.clone();
    if let Some(t) = r.child_mut("t") {
        t.set_text(&text);
    }
    r
}

/// A plain run (`a:rPr` and `a:t` only) the merge may join.
fn mergeable(e: &El) -> bool {
    e.local() == "r" && e.els().all(|c| matches!(c.local(), "rPr" | "t"))
}

/// Applies the character change to `from..to` of paragraph `p`; true when something changed.
fn format_chars(
    p: &mut El,
    slide: usize,
    from: usize,
    to: usize,
    total: usize,
    ch: &FormatChange,
) -> bool {
    if total == 0 {
        let pre = prefix_of(&p.name).to_string();
        if p.child("endParaRPr").is_none() {
            p.children
                .push(Node::El(El::new(&format!("{pre}endParaRPr"))));
        }
        apply_chars(p.child_mut("endParaRPr").expect("end"), ch);
        return true;
    }
    let old = std::mem::take(&mut p.children);
    let mut out: Vec<(Node, bool)> = vec![];
    let mut pos = 0usize;
    for node in old {
        let Node::El(e) = node else {
            out.push((node, false));
            continue;
        };
        let n = chars_in(&e, slide);
        let (lo, hi) = (from.max(pos), to.min(pos + n));
        match e.local() {
            "r" if n > 0 && lo < hi => {
                let text = e.child("t").map(|t| t.text()).unwrap_or_default();
                let cut =
                    |a: usize, b: usize| -> String { text.chars().skip(a).take(b - a).collect() };
                let (a, b) = (lo - pos, hi - pos);
                if a == 0 && b == n {
                    let mut whole = e.clone();
                    apply_chars(rpr_of(&mut whole), ch);
                    out.push((Node::El(whole), true));
                } else {
                    if a > 0 {
                        out.push((Node::El(run_with_text(&e, cut(0, a))), false));
                    }
                    let mut mid = run_with_text(&e, cut(a, b));
                    apply_chars(rpr_of(&mut mid), ch);
                    out.push((Node::El(mid), true));
                    if b < n {
                        out.push((Node::El(run_with_text(&e, cut(b, n))), false));
                    }
                }
            }
            // A field is formatted whole when the range touches it, never cut.
            "fld" if n > 0 && lo < hi => {
                let mut whole = e.clone();
                apply_chars(rpr_of(&mut whole), ch);
                out.push((Node::El(whole), true));
            }
            "br" if lo < hi => {
                let mut br = e.clone();
                apply_chars(rpr_of(&mut br), ch);
                out.push((Node::El(br), true));
            }
            _ => out.push((Node::El(e), false)),
        }
        pos += n;
    }
    // Merge identical neighbours where the change touched.
    let mut merged: Vec<(Node, bool)> = vec![];
    for (node, touched) in out {
        if let (Some((Node::El(prev), pt)), Node::El(cur)) = (merged.last_mut(), &node) {
            if (touched || *pt)
                && mergeable(prev)
                && mergeable(cur)
                && same_opt(prev.child("rPr"), cur.child("rPr"))
            {
                let joined = format!(
                    "{}{}",
                    prev.child("t").map(|t| t.text()).unwrap_or_default(),
                    cur.child("t").map(|t| t.text()).unwrap_or_default()
                );
                if let Some(t) = prev.child_mut("t") {
                    t.set_text(&joined);
                }
                *pt = *pt || touched;
                continue;
            }
        }
        merged.push((node, touched));
    }
    p.children = merged.into_iter().map(|(n, _)| n).collect();
    true
}

/// Applies the paragraph part; `has_indent` says a style already gives the level an indent.
fn format_para(p: &mut El, ch: &FormatChange, has_indent: bool) {
    let pre = prefix_of(&p.name).to_string();
    if !matches!(p.children.first(), Some(Node::El(e)) if e.local() == "pPr") {
        p.children
            .insert(0, Node::El(El::new(&format!("{pre}pPr"))));
    }
    let ppr = p.child_mut("pPr").expect("pPr");
    if let Some(a) = ch.align.as_deref().and_then(algn_code) {
        ppr.set("algn", a);
    }
    if let Some(l) = ch.level {
        if l == 0 {
            ppr.remove("lvl");
        } else {
            ppr.set("lvl", &l.to_string());
        }
    }
    match ch.bullet {
        Some(true)
            if ppr
                .els()
                .any(|c| matches!(c.local(), "buChar" | "buAutoNum" | "buBlip")) => {}
        Some(true) => {
            for g in ["buNone", "buClrTx", "buFont"] {
                drop_group(ppr, PPR_ORDER, g);
            }
            put(
                ppr,
                PPR_ORDER,
                El::new(&format!("{pre}buFont")).with_attr("typeface", "Arial"),
            );
            put(
                ppr,
                PPR_ORDER,
                El::new(&format!("{pre}buChar")).with_attr("char", "\u{2022}"),
            );
            if ppr.get("marL") == Some("0") {
                // The zero indent a "bullets off" wrote: back to the style's own.
                ppr.remove("marL");
                ppr.remove("indent");
            }
            if !has_indent && ppr.get("marL").is_none() {
                ppr.set("marL", BULLET_INDENT);
                ppr.set("indent", &format!("-{BULLET_INDENT}"));
            }
        }
        Some(false) => {
            for g in ["buClrTx", "buFont", "buNone"] {
                drop_group(ppr, PPR_ORDER, g);
            }
            put(ppr, PPR_ORDER, El::new(&format!("{pre}buNone")));
            ppr.set("marL", "0");
            ppr.set("indent", "0");
        }
        None => {}
    }
    if ppr.attrs.is_empty() && ppr.children.is_empty() {
        p.children.remove(0);
    }
}

/// A character of a word: letters, digits and combining marks (Vietnamese text in NFD).
fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || ('\u{0300}'..='\u{036F}').contains(&c)
}

/// The word `[start, end)` (characters) a caret at `caret` is strictly inside, that is with a
/// word character on both sides; `None` at a word's edge, in white space or punctuation.
/// Punctuation and spaces break words.
pub fn word_range(chars: &[char], caret: usize) -> Option<(usize, usize)> {
    if caret == 0 || caret >= chars.len() {
        return None;
    }
    if !is_word_char(chars[caret - 1]) || !is_word_char(chars[caret]) {
        return None;
    }
    let mut a = caret;
    let mut b = caret;
    while a > 0 && is_word_char(chars[a - 1]) {
        a -= 1;
    }
    while b < chars.len() && is_word_char(chars[b]) {
        b += 1;
    }
    Some((a, b))
}

/// Formats `from..to` of paragraph `para` of shape `shape_id` on slide `slide` (see the module
/// docs). Nothing is verified or written; run the gate on the result. [`ParaRefusal::NoChange`]
/// when the paragraph already has the format.
pub fn format_paragraph(
    input: &[u8],
    slide: usize,
    shape_id: u32,
    para: usize,
    from: usize,
    to: usize,
    change: &FormatChange,
) -> Result<Formatted, ParaError> {
    format_paragraph_at(
        input,
        &Target::shape(slide, shape_id, para),
        from,
        to,
        change,
    )
}

/// [`format_paragraph`] of any [`Target`]: a table cell's paragraph (`cell`) or a group
/// child's (its own shape id). A field in the paragraph is formatted whole, never cut.
pub fn format_paragraph_at(
    input: &[u8],
    t: &Target,
    from: usize,
    to: usize,
    change: &FormatChange,
) -> Result<Formatted, ParaError> {
    let (slide, para) = (t.slide, t.para);
    let ch = change.checked()?;
    let mut deck = Deck::open(input.to_vec())?;
    let loc = locate_at(&mut deck, t)?;
    let (template, total, chars) = {
        let root = &deck.doc(&loc.part)?.root;
        let shape = at(sp_tree(root)?, &loc.path).ok_or(ParaRefusal::NotFound)?;
        let p = cell_para(shape, t.cell, para)
            .cloned()
            .unwrap_or_else(|| El::new("a:p"));
        let its = text_items(&p, slide)?;
        let total: usize = its.iter().map(|i| i.chars()).sum();
        let chars: Vec<char> = its
            .iter()
            .flat_map(|i| match &i.text {
                Some(t) => t.chars().collect::<Vec<_>>(),
                None => vec!['\u{000B}'],
            })
            .collect();
        (p, total, chars)
    };
    let (from, to) = if from >= to {
        if total > 0 && ch.has_chars() {
            // A caret: the word it is inside, as Word does. At a word's edge or in white
            // space the editor keeps a pending format and writes nothing.
            word_range(&chars, from).ok_or(ParaRefusal::NoChange)?
        } else {
            (0, total)
        }
    } else {
        (from.min(total), to.min(total))
    };
    let level = ch
        .level
        .map(usize::from)
        .or_else(|| level_of(&template))
        .unwrap_or(0);
    let has_indent = if ch.bullet == Some(true) {
        let chain = cascade(&mut deck, &loc, level)?;
        chain
            .iter()
            .any(|l| l.get("marL").is_some_and(|m| m != "0"))
    } else {
        true
    };

    let mut p = template.clone();
    if ch.has_chars() {
        format_chars(&mut p, slide, from, to, total, &ch);
    }
    if ch.has_para() {
        format_para(&mut p, &ch, has_indent);
    }
    if same(&p, &template) {
        return Err(ParaRefusal::NoChange.into());
    }

    let d = deck.doc(&loc.part)?;
    let el = at_mut(sp_tree_mut(&mut d.root)?, &loc.path).ok_or(ParaRefusal::NotFound)?;
    let tx = text_body_mut(el, t.cell).ok_or(ParaRefusal::NotFound)?;
    let idx = tx
        .children
        .iter()
        .enumerate()
        .filter(|(_, c)| matches!(c, Node::El(e) if e.local() == "p"))
        .map(|(i, _)| i)
        .nth(para)
        .ok_or(ParaRefusal::NotFound)?;
    tx.children[idx] = Node::El(p);
    deck.touch(&loc.part);
    let mut scope = DeckScope::default();
    scope.shape(loc.slide_id, loc.top_id);
    Ok(Formatted {
        bytes: deck.save()?,
        scope,
    })
}

// ─── Readout ───

/// The format at a caret or over a selection; `None` where the range is mixed or unknown.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FormatReadout {
    /// Bold.
    pub bold: Option<bool>,
    /// Italic.
    pub italic: Option<bool>,
    /// Single underline.
    pub underline: Option<bool>,
    /// Single strikethrough.
    pub strike: Option<bool>,
    /// Points.
    pub size: Option<f32>,
    /// `RRGGBB`.
    pub color: Option<String>,
    /// Typeface name.
    pub font: Option<String>,
    /// `left`, `center`, `right`, `justify`.
    pub align: Option<String>,
    /// Bullet on or off.
    pub bullet: Option<bool>,
    /// Paragraph level, 0..=8.
    pub level: Option<u8>,
    /// `major` or `minor` where the font is the theme's (`+mj-lt`, `+mn-lt`, ea/cs too).
    pub theme_font: Option<String>,
    /// The theme's heading family (the font list offers it first).
    pub theme_major: Option<String>,
    /// The theme's body family.
    pub theme_minor: Option<String>,
}

fn level_of(p: &El) -> Option<usize> {
    p.child("pPr")?
        .get("lvl")?
        .parse()
        .ok()
        .filter(|l| *l <= usize::from(MAX_LEVEL))
}

fn find_ph<'a>(root: &'a El, ty: &str, idx: u32) -> Option<&'a El> {
    let tree = sp_tree(root).ok()?;
    tree.els()
        .find(|e| placeholder(e).is_some_and(|(t, i)| i == idx && (idx != 0 || t == ty)))
        .or_else(|| {
            tree.els()
                .find(|e| placeholder(e).is_some_and(|(t, _)| type_matches(ty, &t)))
        })
}

fn lst_lvl(shape: &El, lvl: usize) -> Option<El> {
    shape
        .child("txBody")?
        .child("lstStyle")?
        .child(&format!("lvl{}pPr", lvl + 1))
        .cloned()
}

/// The `a:lvlNpPr` that give a paragraph its defaults, most specific first: the shape's own
/// list style, the layout's and the master's placeholder, the master's text style.
fn cascade(deck: &mut Deck, loc: &Located, level: usize) -> Result<Vec<El>, ParaError> {
    let mut chain = vec![];
    let (ph, own) = {
        let root = &deck.doc(&loc.part)?.root;
        let shape = at(sp_tree(root)?, &loc.path).ok_or(ParaRefusal::NotFound)?;
        (placeholder(shape), lst_lvl(shape, level))
    };
    chain.extend(own);
    let Some(layout) = deck.rel_target(&loc.part, "slideLayout")? else {
        return Ok(chain);
    };
    if let Some((ty, idx)) = &ph {
        let root = &deck.doc(&layout)?.root;
        chain.extend(find_ph(root, ty, *idx).and_then(|s| lst_lvl(s, level)));
    }
    let Some(master) = deck.rel_target(&layout, "slideMaster")? else {
        return Ok(chain);
    };
    let root = &deck.doc(&master)?.root;
    if let Some((ty, idx)) = &ph {
        chain.extend(find_ph(root, ty, *idx).and_then(|s| lst_lvl(s, level)));
    }
    let group = match ph.as_ref().map(|(t, _)| t.as_str()) {
        Some("title" | "ctrTitle") => "titleStyle",
        Some("body" | "obj" | "subTitle" | "chart" | "tbl" | "media" | "clipArt" | "dgm") => {
            "bodyStyle"
        }
        _ => "otherStyle",
    };
    chain.extend(
        root.child("txStyles")
            .and_then(|t| t.child(group))
            .and_then(|g| g.child(&format!("lvl{}pPr", level + 1)))
            .cloned(),
    );
    Ok(chain)
}

/// The theme's colours and fonts the readout resolves `schemeClr` and `+mj-lt` through.
#[derive(Default)]
struct Theme {
    colors: Vec<(String, String)>,
    major: Option<String>,
    minor: Option<String>,
    /// East Asian and complex-script families: `[major ea, major cs, minor ea, minor cs]`.
    scripts: [Option<String>; 4],
}

fn theme_of(deck: &mut Deck, loc: &Located) -> Theme {
    let mut t = Theme::default();
    let find = |deck: &mut Deck| -> Result<Option<String>, String> {
        let Some(layout) = deck.rel_target(&loc.part, "slideLayout")? else {
            return Ok(None);
        };
        let Some(master) = deck.rel_target(&layout, "slideMaster")? else {
            return Ok(None);
        };
        deck.rel_target(&master, "theme")
    };
    let Ok(Some(part)) = find(deck) else { return t };
    let Ok(doc) = deck.doc(&part) else { return t };
    let Some(els) = doc.root.child("themeElements") else {
        return t;
    };
    if let Some(cs) = els.child("clrScheme") {
        for c in cs.els() {
            let hex = c.els().find_map(|v| match v.local() {
                "srgbClr" => v.get("val"),
                "sysClr" => v.get("lastClr"),
                _ => None,
            });
            if let Some(h) = hex {
                t.colors
                    .push((c.local().to_string(), h.to_ascii_uppercase()));
            }
        }
    }
    if let Some(fs) = els.child("fontScheme") {
        let latin = |k: &str| {
            fs.child(k)
                .and_then(|f| f.child("latin"))
                .and_then(|l| l.get("typeface"))
                .map(str::to_string)
        };
        let script = |k: &str, tag: &str| {
            fs.child(k)
                .and_then(|f| f.child(tag))
                .and_then(|l| l.get("typeface"))
                .filter(|f| !f.is_empty())
                .map(str::to_string)
        };
        t.major = latin("majorFont");
        t.minor = latin("minorFont");
        t.scripts = [
            script("majorFont", "ea"),
            script("majorFont", "cs"),
            script("minorFont", "ea"),
            script("minorFont", "cs"),
        ];
    }
    t
}

impl Theme {
    fn scheme(&self, name: &str) -> Option<String> {
        let key = match name {
            "tx1" => "dk1",
            "bg1" => "lt1",
            "tx2" => "dk2",
            "bg2" => "lt2",
            other => other,
        };
        self.colors
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
    }

    fn color_of(&self, fill: &El) -> Option<String> {
        let c = fill.els().next()?;
        match c.local() {
            "srgbClr" => c.get("val").map(str::to_ascii_uppercase),
            "sysClr" => c.get("lastClr").map(str::to_ascii_uppercase),
            "schemeClr" => self.scheme(c.get("val")?),
            _ => None,
        }
    }

    fn font_of(&self, face: &str) -> Option<String> {
        match face {
            "+mj-lt" => self.major.clone(),
            "+mn-lt" => self.minor.clone(),
            "+mj-ea" => self.scripts[0].clone(),
            "+mj-cs" => self.scripts[1].clone(),
            "+mn-ea" => self.scripts[2].clone(),
            "+mn-cs" => self.scripts[3].clone(),
            f if f.starts_with('+') => None,
            f => Some(f.to_string()),
        }
    }

    /// `major` or `minor` when `face` is a theme font reference.
    fn theme_kind(face: &str) -> Option<&'static str> {
        match face.get(..4) {
            Some("+mj-") => Some("major"),
            Some("+mn-") => Some("minor"),
            _ => None,
        }
    }
}

/// One run's resolved character format; `props` is its rPr (or the paragraph's endParaRPr)
/// and `chain` the level styles.
fn resolve_run(props: Option<&El>, chain: &[El], theme: &Theme) -> FormatReadout {
    let layers: Vec<&El> = props
        .into_iter()
        .chain(chain.iter().filter_map(|l| l.child("defRPr")))
        .collect();
    let attr = |k: &str| layers.iter().find_map(|l| l.get(k));
    let on = |k: &str| matches!(attr(k), Some("1" | "true"));
    let fill = layers.iter().find_map(|l| {
        l.els().find(|c| {
            matches!(
                c.local(),
                "noFill" | "solidFill" | "gradFill" | "blipFill" | "pattFill" | "grpFill"
            )
        })
    });
    let face = layers
        .iter()
        .find_map(|l| l.child("latin").and_then(|f| f.get("typeface")));
    FormatReadout {
        bold: Some(on("b")),
        italic: Some(on("i")),
        underline: Some(attr("u").is_some_and(|u| u != "none")),
        strike: Some(attr("strike").is_some_and(|s| s != "noStrike")),
        size: Some(
            attr("sz")
                .and_then(|s| s.parse::<f32>().ok())
                .unwrap_or(1800.0)
                / 100.0,
        ),
        color: fill
            .filter(|f| f.local() == "solidFill")
            .and_then(|f| theme.color_of(f)),
        font: face.and_then(|f| theme.font_of(f)),
        theme_font: face.and_then(Theme::theme_kind).map(str::to_string),
        ..Default::default()
    }
}

/// Keeps a property only where both readouts agree.
fn meet(a: FormatReadout, b: FormatReadout) -> FormatReadout {
    fn m<T: PartialEq>(a: Option<T>, b: Option<T>) -> Option<T> {
        if a == b {
            a
        } else {
            None
        }
    }
    FormatReadout {
        bold: m(a.bold, b.bold),
        italic: m(a.italic, b.italic),
        underline: m(a.underline, b.underline),
        strike: m(a.strike, b.strike),
        size: m(a.size, b.size),
        color: m(a.color, b.color),
        font: m(a.font, b.font),
        theme_font: m(a.theme_font, b.theme_font),
        ..a
    }
}

/// The format of `from..to` of paragraph `para` (a collapsed range reads the character before
/// the caret, the first character at the start), resolved through styles; alignment, bullet and
/// level are the paragraph's.
pub fn read_format(
    input: &[u8],
    slide: usize,
    shape_id: u32,
    para: usize,
    from: usize,
    to: usize,
) -> Result<FormatReadout, ParaError> {
    read_format_at(input, &Target::shape(slide, shape_id, para), from, to)
}

/// [`read_format`] of any [`Target`] (a table cell's or a group child's paragraph).
pub fn read_format_at(
    input: &[u8],
    t: &Target,
    from: usize,
    to: usize,
) -> Result<FormatReadout, ParaError> {
    let mut deck = Deck::open(input.to_vec())?;
    let loc = locate_at(&mut deck, t)?;
    let p = {
        let root = &deck.doc(&loc.part)?.root;
        let shape = at(sp_tree(root)?, &loc.path).ok_or(ParaRefusal::NotFound)?;
        cell_para(shape, t.cell, t.para)
            .cloned()
            .unwrap_or_else(|| El::new("a:p"))
    };
    let its = text_items(&p, t.slide)?;
    let level = level_of(&p).unwrap_or(0);
    let chain = cascade(&mut deck, &loc, level)?;
    let theme = theme_of(&mut deck, &loc);

    // The items the range covers (a caret: the character before it, or the first).
    let total: usize = its.iter().map(|i| i.chars()).sum();
    let (a, b) = if from < to {
        (from.min(total), to.min(total))
    } else {
        (from.min(total), from.min(total))
    };
    let mut picked: Vec<usize> = vec![];
    let mut start = 0usize;
    for (k, it) in its.iter().enumerate() {
        let n = it.chars();
        let hit = if a < b {
            a < start + n && b > start
        } else if a == 0 {
            k == 0
        } else {
            a > start && a <= start + n
        };
        if hit && n > 0 {
            picked.push(k);
        }
        start += n;
    }
    let mut out: Option<FormatReadout> = None;
    for k in &picked {
        let r = resolve_run(its[*k].rpr.as_ref(), &chain, &theme);
        out = Some(match out {
            Some(o) => meet(o, r),
            None => r,
        });
    }
    let mut out = out.unwrap_or_else(|| resolve_run(p.child("endParaRPr"), &chain, &theme));

    let ppr = p.child("pPr");
    let layers: Vec<&El> = ppr.into_iter().chain(chain.iter()).collect();
    out.align = Some(
        layers
            .iter()
            .find_map(|l| l.get("algn"))
            .and_then(algn_name)
            .unwrap_or("left")
            .to_string(),
    );
    out.bullet = Some(
        layers
            .iter()
            .find_map(|l| {
                l.els().find_map(|c| match c.local() {
                    "buNone" => Some(false),
                    "buChar" | "buAutoNum" | "buBlip" => Some(true),
                    _ => None,
                })
            })
            .unwrap_or(false),
    );
    out.level = Some(level as u8);
    out.theme_major = theme.major.clone();
    out.theme_minor = theme.minor.clone();
    Ok(out)
}

#[cfg(test)]
#[path = "format_edit_tests.rs"]
mod tests;
