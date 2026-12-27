//! Itemising and shaping: NFC text, per-grapheme font choice with fallback, rustybuzz
//! shaping, and the split into atoms (the smallest unbreakable pieces: whole graphemes, or a
//! ligature spanning several), each tagged with its UAX #14 break opportunity.

use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use rustybuzz::ttf_parser::{self, Tag};
use unicode_linebreak::BreakOpportunity;
use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;

use super::fonts::{FaceId, FontLibrary, Metrics, ResolvedFont};
use super::model::{Paragraph, RunStyle};
use super::script::{paragraph_hint, scripts_for};
use super::{turn, TextError};

/// A font used by a paragraph, with its parsed face (variations applied).
pub(crate) struct FontEntry<'a> {
    pub resolved: ResolvedFont,
    pub face: Rc<rustybuzz::Face<'a>>,
}

impl FontEntry<'_> {
    pub fn metrics(&self, size: f32) -> Metrics {
        Metrics::of(&self.face, size)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AtomKind {
    Text,
    Space,
    Tab,
    Newline,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Brk {
    None,
    Allowed,
    Mandatory,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct AGlyph {
    pub id: u16,
    /// Pen x within the atom, offsets included.
    pub dx: f32,
    /// y-down offset from the baseline.
    pub dy: f32,
    pub advance: f32,
    pub cluster: usize,
}

#[derive(Clone, Debug)]
pub(crate) struct Atom {
    pub range: Range<usize>,
    pub run: usize,
    pub font: usize,
    pub size: f32,
    /// Baseline shift, positive upward.
    pub rise: f32,
    pub kind: AtomKind,
    pub brk: Brk,
    pub width: f32,
    pub glyphs: Vec<AGlyph>,
    /// Byte offsets (absolute) of the grapheme starts inside the atom.
    pub graphemes: Vec<usize>,
}

/// A paragraph ready for line breaking.
pub(crate) struct Prepared<'a> {
    pub text: String,
    pub run_ranges: Vec<Range<usize>>,
    pub styles: Vec<RunStyle>,
    pub fonts: Vec<FontEntry<'a>>,
    pub atoms: Vec<Atom>,
    /// Font entry and run used for an empty line at the end (or an empty paragraph).
    pub end_font: usize,
    /// Each run's own font entry (before per-character fallback): line heights use its
    /// metrics, so a fallback face for a few characters does not make the line taller (as
    /// Word lays out).
    pub run_fonts: Vec<usize>,
    pub end_run: Option<usize>,
}

/// The opened faces of a library, for many paragraphs in a row. To open one for shaping reads its
/// whole substitution and positioning tables, which takes longer than to shape a short text.
pub(crate) struct Faces<'a> {
    lib: &'a FontLibrary,
    /// For shaping, by face and weight (its bits).
    shaping: HashMap<(FaceId, Option<u32>), Rc<rustybuzz::Face<'a>>>,
    /// Only to look characters up.
    plain: HashMap<FaceId, Option<ttf_parser::Face<'a>>>,
}

impl<'a> Faces<'a> {
    pub fn new(lib: &'a FontLibrary) -> Self {
        Self {
            lib,
            shaping: HashMap::new(),
            plain: HashMap::new(),
        }
    }

    pub fn library(&self) -> &'a FontLibrary {
        self.lib
    }

    fn shaping(&mut self, id: FaceId, wght: Option<f32>) -> Option<Rc<rustybuzz::Face<'a>>> {
        let key = (id, wght.map(f32::to_bits));
        if let Some(face) = self.shaping.get(&key) {
            return Some(face.clone());
        }
        let face = Rc::new(self.lib.face(id, wght)?);
        self.shaping.insert(key, face.clone());
        Some(face)
    }

    fn covers(&mut self, face: FaceId, g: &str) -> bool {
        let lib = self.lib;
        let open = || {
            let (data, index) = lib.face_data(face)?;
            ttf_parser::Face::parse(data, index).ok()
        };
        let Some(f) = self.plain.entry(face).or_insert_with(open).as_ref() else {
            return false;
        };
        g.chars()
            .filter(|c| !is_ignorable(*c))
            .all(|c| f.glyph_index(c).is_some())
    }
}

pub(crate) fn is_ignorable(c: char) -> bool {
    matches!(c as u32,
        0x00AD | 0x034F | 0x061C | 0x115F..=0x1160 | 0x17B4..=0x17B5 | 0x180B..=0x180F
        | 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x206F | 0xFE00..=0xFE0F | 0xFEFF
        | 0xE0000..=0xE0FFF)
        || c.is_control()
}

pub(crate) fn is_newline(g: &str) -> bool {
    matches!(
        g,
        "\n" | "\r\n" | "\r" | "\u{2028}" | "\u{2029}" | "\u{85}" | "\u{b}" | "\u{c}"
    )
}

/// Spaces that separate words (stretched by justification, excluded at line ends).
/// No-break spaces (U+00A0, U+2007, U+202F) are text.
pub(crate) fn is_space(s: &str) -> bool {
    !s.is_empty()
        && s.chars().all(|c| matches!(c, ' ' | '\u{1680}' | '\u{2000}'..='\u{2006}' | '\u{2008}'..='\u{200A}' | '\u{205F}' | '\u{3000}'))
}

pub(crate) fn prepare<'a>(
    faces: &mut Faces<'a>,
    para: &Paragraph,
) -> Result<Prepared<'a>, TextError> {
    let lib = faces.library();
    if lib.is_empty() {
        return Err(TextError::NoFonts);
    }
    let mut text = String::new();
    let mut run_ranges = Vec::with_capacity(para.runs.len());
    for run in &para.runs {
        let start = text.len();
        text.extend(run.text.nfc());
        run_ranges.push(start..text.len());
    }
    let styles: Vec<RunStyle> = para.runs.iter().map(|r| r.style.clone()).collect();
    let breaks: HashMap<usize, BreakOpportunity> = unicode_linebreak::linebreaks(&text).collect();

    let mut fonts: Vec<FontEntry<'a>> = Vec::new();
    let entry_of = |faces: &mut Faces<'a>,
                    fonts: &mut Vec<FontEntry<'a>>,
                    r: ResolvedFont|
     -> Result<usize, TextError> {
        if let Some(i) = fonts.iter().position(|e| e.resolved == r) {
            return Ok(i);
        }
        let face = faces
            .shaping(r.face, r.wght)
            .ok_or(TextError::BadFont(r.face))?;
        fonts.push(FontEntry { resolved: r, face });
        Ok(fonts.len() - 1)
    };

    let han_hint = paragraph_hint(&text);
    let mut atoms = Vec::new();
    let mut end_font = None;
    let mut end_run = None;
    let mut run_fonts = Vec::with_capacity(styles.len());
    for (ri, style) in styles.iter().enumerate() {
        let primary = lib
            .resolve(&style.family, style.bold, style.italic)
            .ok_or(TextError::NoFonts)?;
        let primary_face = primary.face;
        let primary_idx = entry_of(faces, &mut fonts, primary)?;
        run_fonts.push(primary_idx);
        if ri == 0 || !run_ranges[ri].is_empty() {
            end_font = Some(primary_idx);
            end_run = Some(ri);
        }
        let range = run_ranges[ri].clone();
        if range.is_empty() {
            continue;
        }
        let size = style.effective_size();
        let rise = style.rise();
        let mut chain: Option<Vec<FaceId>> = None;
        let mut fallback_memo: HashMap<&str, usize> = HashMap::new();
        // (entry, kind, graphemes) segments
        let mut segs: Vec<(usize, AtomKind, Range<usize>)> = Vec::new();
        let run_text = &text[range.clone()];
        for (off, g) in run_text.grapheme_indices(true) {
            let abs = range.start + off;
            let (font, kind) = if g == "\t" {
                (primary_idx, AtomKind::Tab)
            } else if is_newline(g) {
                (primary_idx, AtomKind::Newline)
            } else if is_space(g) || faces.covers(primary_face, g) {
                (primary_idx, AtomKind::Text)
            } else if let Some(&f) = fallback_memo.get(g) {
                (f, AtomKind::Text)
            } else {
                let chain = chain.get_or_insert_with(|| {
                    lib.fallback_chain(primary_face, style.bold, style.italic)
                });
                let first: String = g.chars().take(1).collect();
                // Bundled and caller faces first, then the installed faces listed for the
                // character's script (never every system face).
                let script_face = || {
                    let c = g.chars().find(|c| !is_ignorable(*c))?;
                    let scripts = scripts_for(c, han_hint, style.east_asian_lang.as_deref());
                    lib.script_fallback(g, &scripts, style.bold, style.italic)
                };
                let face = chain
                    .iter()
                    .copied()
                    .find(|&f| faces.covers(f, g))
                    .or_else(script_face)
                    .or_else(|| chain.iter().copied().find(|&f| faces.covers(f, &first)))
                    .unwrap_or(primary_face);
                let f = if face == primary_face {
                    primary_idx
                } else {
                    entry_of(
                        faces,
                        &mut fonts,
                        lib.style_face(face, style.bold, style.italic),
                    )?
                };
                fallback_memo.insert(g, f);
                (f, AtomKind::Text)
            };
            match segs.last_mut() {
                Some((sf, AtomKind::Text, r)) if *sf == font && kind == AtomKind::Text => {
                    r.end = abs + g.len()
                }
                _ => segs.push((font, kind, abs..abs + g.len())),
            }
        }
        for (font, kind, r) in segs {
            match kind {
                AtomKind::Text => {
                    for part in turn::parts(&text[r.clone()]) {
                        shape_item(
                            &text,
                            r.start + part.start..r.start + part.end,
                            &fonts[font],
                            font,
                            ri,
                            style,
                            size,
                            rise,
                            &breaks,
                            &mut atoms,
                        );
                    }
                }
                _ => atoms.push(Atom {
                    range: r.clone(),
                    run: ri,
                    font,
                    size,
                    rise,
                    kind,
                    brk: if kind == AtomKind::Newline {
                        Brk::Mandatory
                    } else {
                        brk_at(&breaks, r.end)
                    },
                    width: 0.0,
                    glyphs: Vec::new(),
                    graphemes: vec![r.start],
                }),
            }
        }
    }
    let end_font = match end_font {
        Some(f) => f,
        None => {
            let d = RunStyle::default();
            let r = lib
                .resolve(&d.family, false, false)
                .ok_or(TextError::NoFonts)?;
            entry_of(faces, &mut fonts, r)?
        }
    };
    Ok(Prepared {
        text,
        run_ranges,
        styles,
        fonts,
        atoms,
        end_font,
        end_run,
        run_fonts,
    })
}

fn brk_at(breaks: &HashMap<usize, BreakOpportunity>, at: usize) -> Brk {
    match breaks.get(&at) {
        Some(BreakOpportunity::Mandatory) => Brk::Mandatory,
        Some(BreakOpportunity::Allowed) => Brk::Allowed,
        None => Brk::None,
    }
}

/// Shapes `text` with `entry` at `size`: glyphs from left to right with pen positions from 0, and
/// clusters relative to `text`. The clusters of right-to-left text go down.
pub(crate) fn shape_glyphs(
    entry: &FontEntry<'_>,
    text: &str,
    size: f32,
    style: &RunStyle,
) -> Vec<AGlyph> {
    let mut buf = rustybuzz::UnicodeBuffer::new();
    buf.push_str(text);
    // Text of a right-to-left script gets the direction of its script. Shaped left to right, its
    // glyphs would come in an order that follows neither direction.
    if !turn::has_letters(text) {
        buf.set_direction(rustybuzz::Direction::LeftToRight);
    }
    if let Some(lang) = style
        .lang
        .as_deref()
        .and_then(|l| l.parse::<rustybuzz::Language>().ok())
    {
        buf.set_language(lang);
    }
    buf.guess_segment_properties();
    let mut features: Vec<rustybuzz::Feature> = if style.letter_spacing != 0.0 {
        [b"liga", b"clig"]
            .iter()
            .map(|t| rustybuzz::Feature::new(Tag::from_bytes(t), 0, ..))
            .collect()
    } else {
        Vec::new()
    };
    if !style.kerning {
        features.push(rustybuzz::Feature::new(Tag::from_bytes(b"kern"), 0, ..));
    }
    let out = rustybuzz::shape(&entry.face, &features, buf);
    let k = size / entry.face.units_per_em() as f32;
    let mut pen = 0.0f32;
    out.glyph_infos()
        .iter()
        .zip(out.glyph_positions())
        .map(|(info, pos)| {
            let g = AGlyph {
                id: info.glyph_id as u16,
                dx: pen + pos.x_offset as f32 * k,
                dy: -(pos.y_offset as f32) * k,
                advance: pos.x_advance as f32 * k,
                cluster: info.cluster as usize,
            };
            pen += g.advance;
            g
        })
        .collect()
}

#[cfg(test)]
thread_local! {
    /// How often [`shape_item`] looked at a letter to find those of an atom.
    pub(super) static LOOKED_AT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[allow(clippy::too_many_arguments)]
fn shape_item(
    text: &str,
    range: Range<usize>,
    entry: &FontEntry<'_>,
    font: usize,
    run: usize,
    style: &RunStyle,
    size: f32,
    rise: f32,
    breaks: &HashMap<usize, BreakOpportunity>,
    atoms: &mut Vec<Atom>,
) {
    let item = &text[range.clone()];
    let glyphs = shape_glyphs(entry, item, size, style);
    let graphemes: Vec<usize> = item.grapheme_indices(true).map(|(o, _)| o).collect();
    let mut clusters: Vec<usize> = glyphs.iter().map(|g| g.cluster).collect();
    clusters.sort_unstable();
    clusters.dedup();
    // Atom starts: grapheme starts that are also cluster starts (a ligature or a cluster
    // spanning several graphemes keeps them in one atom).
    let mut starts: Vec<usize> = graphemes
        .iter()
        .copied()
        .filter(|g| *g == 0 || clusters.binary_search(g).is_ok())
        .collect();
    if starts.first() != Some(&0) {
        starts.insert(0, 0);
    }
    let turned = matches!(glyphs.as_slice(), [a, .., b] if a.cluster > b.cluster);
    let mut gi = if turned { glyphs.len() } else { 0 };
    let mut pen = 0.0f32; // advances of the glyphs before the atom's
    let mut pens = Vec::new();
    if turned {
        pens.extend(glyphs.iter().scan(0.0f32, |x, g| {
            *x += g.advance;
            Some(*x - g.advance)
        }));
    }
    let mut next = 0; // graphemes given to an atom so far
    for (k, &s) in starts.iter().enumerate() {
        let e = starts.get(k + 1).copied().unwrap_or(item.len());
        let from = gi;
        let own = if turned {
            while gi > 0 && glyphs[gi - 1].cluster < e {
                gi -= 1;
            }
            pen = pens.get(gi).copied().unwrap_or(0.0);
            gi..from
        } else {
            while gi < glyphs.len() && glyphs[gi].cluster < e {
                gi += 1;
            }
            from..gi
        };
        let base = pen;
        let mut ag = Vec::new();
        for g in &glyphs[own] {
            ag.push(AGlyph {
                dx: g.dx - base,
                cluster: g.cluster + range.start,
                ..*g
            });
            pen += g.advance;
        }
        let own = graphemes[next..].iter().take_while(|g| {
            #[cfg(test)]
            LOOKED_AT.set(LOOKED_AT.get() + 1);
            **g < e
        });
        let gr: Vec<usize> = own.map(|g| g + range.start).collect();
        next += gr.len();
        let mut width: f32 = ag.iter().map(|g| g.advance).sum();
        if style.letter_spacing != 0.0 {
            let extra = style.letter_spacing * gr.len() as f32;
            if let Some(last) = ag.last_mut() {
                last.advance += extra;
            }
            width += extra;
        }
        let abs = range.start + s..range.start + e;
        let kind = if is_space(&text[abs.clone()]) {
            AtomKind::Space
        } else {
            AtomKind::Text
        };
        atoms.push(Atom {
            brk: brk_at(breaks, abs.end),
            range: abs,
            run,
            font,
            size,
            rise,
            kind,
            width,
            glyphs: ag,
            graphemes: gr,
        });
    }
}
