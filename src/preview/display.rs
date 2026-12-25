//! Pages for a viewer that draws them itself: a page as an AMBD display list
//! ([`crate::display::codec`]) with the fonts it uses, the page sizes before any layout, a
//! workbook's visible sheets, and the bytes of each font for the host's `FontFace`.

use super::render::{self, Laid, LETTER};
use super::{forget_partial, guard, guarded, info, kind, page_list, Document, Error, Kind};
use crate::display::{Affine, DisplayList, Item};
use crate::text::{FaceId, FontLibrary};

/// One page as a display list for a canvas painter: what [`Document::page_display`] and
/// [`Document::sheet_page_display`] return.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq)]
pub struct PageDisplay {
    /// The display list encoded with [`crate::display::codec::encode`]: the `AMBD` magic,
    /// then the format version as a little-endian `u16`, the lowest that holds the page and
    /// never above [`crate::display::codec::VERSION`]. A painter refuses a version above the
    /// newest it reads.
    pub ambd: Vec<u8>,
    /// Page width in points.
    pub width: f32,
    /// Page height in points.
    pub height: f32,
    /// [`Document::simplified`] after this call: something was left out or drawn as a
    /// stand-in so far.
    pub simplified: bool,
    /// The distinct fonts the page's glyph runs use, in order of first use. Register each
    /// before painting (see [`FontUse`]).
    pub fonts: Vec<FontUse>,
}

/// A font a page's text is drawn with, as a canvas painter names it in its CSS font string
/// (`[italic ]<weight> <size>px "<family>"`): family, weight and style.
///
/// The host loads [`Document::font_data`] for it and registers the face under exactly
/// [`FontUse::family`], with `weight` [`FontUse::weight`] and style `italic` when
/// [`FontUse::italic`] is set, `normal` otherwise. Two runs that a painter names alike share
/// one `FontUse`.
///
/// It serialises with serde as camelCase JSON, `{"family", "weight", "italic",
/// "syntheticBold", "syntheticItalic", "face"}`, the shape of the `fonts` entries of
/// [`Document::sheet_drawings_json`]; such an entry deserialises back into the `FontUse`, so a
/// host that only kept the JSON passes it to [`Document::font_data`] as is. `face` is the
/// face's index in the document's font library; without it (or with one that names another
/// face) `font_data` finds the face by family, weight and style.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FontUse {
    /// The CSS family name.
    pub family: String,
    /// The CSS weight (700 for bold, else the face's own weight).
    pub weight: u16,
    /// Whether the text is drawn italic.
    pub italic: bool,
    /// The face has no bold: the bytes are a lighter face that the layout emboldens. A host
    /// that registers them at the face's own weight instead lets the browser synthesise bold.
    pub synthetic_bold: bool,
    /// The face has no italic: the bytes are an upright face that the layout slants. A host
    /// that registers them as `normal` instead lets the browser synthesise the slant.
    pub synthetic_italic: bool,
    /// The face the layout used, in the document's font library.
    #[serde(default = "no_face")]
    pub(super) face: FaceId,
}

/// The `face` of a deserialised [`FontUse`] that has none: no face, so
/// [`Document::font_data`] finds one by name.
fn no_face() -> FaceId {
    FaceId(u32::MAX)
}

/// The page sizes of a document, known before any page is laid out: what
/// [`Document::page_sizes`] returns. Sizes are in points.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq)]
pub struct PageSizes {
    /// The page count, when known.
    pub count: Option<usize>,
    /// Whether `count` is exact (laid out or counted) rather than the count the saving
    /// application stored.
    pub count_exact: bool,
    /// The size of every page not in `sizes`.
    pub default: (f32, f32),
    /// Exact sizes, page by page; empty means every page is `default`.
    pub sizes: Vec<(f32, f32)>,
}

/// A visible worksheet of a workbook: what [`Document::sheets`] lists.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq)]
pub struct SheetInfo {
    /// The tab name.
    pub name: String,
    /// Its printed pages (a sheet that prints nothing has one blank page; 0 only with
    /// [`SheetInfo::pages_error`]).
    pub pages: usize,
    /// Its paper in points, orientation applied (Letter for a sheet that prints nothing or
    /// cannot be planned).
    pub page_size: (f32, f32),
    /// Why the sheet cannot be planned (for example a print area that would print more
    /// than 5,000 pages); `pages` is 0 then. `None` for a sheet that plans.
    pub pages_error: Option<Error>,
}

impl Document {
    /// Page `index` (0-based) as an AMBD display list for a canvas painter: the same pages,
    /// errors, limits, deadline and cancel behaviour as [`Document::render_page`] (a Word
    /// document is laid out up to page `index` only; a workbook's pages are the printed pages
    /// of its first visible worksheet), without drawing pixels.
    pub fn page_display(&mut self, index: usize) -> Result<PageDisplay, Error> {
        self.display(0, index)
    }

    /// Printed page `index` of visible worksheet `sheet`, an index into
    /// [`Document::sheets`], as [`Document::page_display`] returns it.
    /// [`Error::OutOfRange`] past the last sheet or page; [`Error::Unsupported`] for a file
    /// that is not a workbook. The workbook is read once and each sheet planned once per
    /// document, so paging through a sheet only draws.
    pub fn sheet_page_display(&mut self, sheet: usize, index: usize) -> Result<PageDisplay, Error> {
        if kind(self.format) != Kind::Sheet {
            return Err(Error::Unsupported(self.format));
        }
        self.display(sheet, index)
    }

    /// A workbook's visible worksheets in tab order, with their printed page counts (hidden
    /// sheets and chart sheets are left out). Plans every visible sheet, so it reads every
    /// one in full: a tab strip takes [`Document::sheet_names`] instead and asks
    /// [`Document::sheet_page_count`] for the sheet it shows. A sheet that cannot be planned
    /// (a print area that would print more than 5,000 pages, a damaged part) is listed with
    /// [`SheetInfo::pages_error`] set and `pages` 0; it never fails the list. Plans are kept
    /// for [`Document::sheet_page_display`] and the calls that follow. Honours the limits, the
    /// deadline and the [`super::Cancel`] token (a stopped call fails as a whole).
    /// [`Error::Unsupported`] for a file that is not a workbook.
    pub fn sheets(&mut self) -> Result<Vec<SheetInfo>, Error> {
        let names = self.sheet_names()?;
        let mut out = Vec::with_capacity(names.len());
        for (sheet, name) in names.into_iter().enumerate() {
            let info = match self.sheet_plan(sheet) {
                Ok(plan) => SheetInfo {
                    name,
                    pages: plan.pages.max(1),
                    page_size: if plan.pages == 0 { LETTER } else { plan.paper },
                    pages_error: None,
                },
                Err(e @ (Error::Timeout | Error::Cancelled)) => return Err(e),
                Err(e) => SheetInfo {
                    name,
                    pages: 0,
                    page_size: LETTER,
                    pages_error: Some(e),
                },
            };
            out.push(info);
        }
        Ok(out)
    }

    /// The names of a workbook's visible worksheets in tab order (hidden sheets and chart
    /// sheets are left out), the indexes every grid and sheet page call takes. Cheap: opens
    /// the workbook (its sheet list, shared strings and styles) and reads no sheet.
    /// [`Error::Unsupported`] for a file that is not a workbook.
    pub fn sheet_names(&mut self) -> Result<Vec<String>, Error> {
        if kind(self.format) != Kind::Sheet {
            return Err(Error::Unsupported(self.format));
        }
        let limits = self.limits.clone();
        let Document { package, laid, .. } = self;
        let out = guarded(&limits, || {
            let book = render::book(laid, package, &limits, false)?;
            Ok(render::visible_sheets(book)
                .into_iter()
                .map(|(_, n)| n)
                .collect())
        });
        forget_partial(laid, &out);
        out
    }

    /// The printed pages of visible worksheet `sheet` (as [`SheetInfo::pages`]: a sheet that
    /// prints nothing has one blank page), planned on the first call and kept. A sheet that
    /// cannot be planned returns its error (`Corrupt` for a print area of more than 5,000
    /// pages), kept as well. [`Error::OutOfRange`] past the last visible sheet,
    /// [`Error::Unsupported`] for a file that is not a workbook.
    pub fn sheet_page_count(&mut self, sheet: usize) -> Result<usize, Error> {
        self.sheet_plan(sheet).map(|p| p.pages.max(1))
    }

    /// How visible sheet `sheet` prints: kept, else planned and kept.
    fn sheet_plan(&mut self, sheet: usize) -> Result<render::Planned, Error> {
        if kind(self.format) != Kind::Sheet {
            return Err(Error::Unsupported(self.format));
        }
        if let Some(plan) = self.grid.plan(sheet) {
            super::grid_cache::stopped(&self.limits)?;
            return plan;
        }
        let limits = self.limits.clone();
        let Document { package, laid, .. } = self;
        let out = guarded(&limits, || {
            let book = render::book(laid, package, &limits, false)?;
            let (index, _) = render::visible_sheets(book)
                .into_iter()
                .nth(sheet)
                .ok_or(Error::OutOfRange)?;
            render::sheet_plan_of(book, index)
        });
        forget_partial(laid, &out);
        self.grid.keep_plan(sheet, &out);
        out
    }

    /// The page sizes, cheaply and without layout, so a viewer can size its scroll area
    /// before any page loads. A Word document gives its first section's page size and the
    /// page count the saving application stored, if any (not exact), or every page's exact
    /// size once a call laid it out in full ([`Document::page_count`]). A deck gives its
    /// slide size and exact slide count. A workbook gives the paper of its first visible
    /// worksheet, with its exact page count once that sheet was planned
    /// ([`Document::sheets`], [`Document::page_display`]); else `count` is `None`.
    pub fn page_sizes(&mut self) -> Result<PageSizes, Error> {
        let limits = self.limits.clone();
        let (format, package) = (self.format, self.package.clone());
        let (fonts, laid) = (&self.fonts, &self.laid);
        guarded(&limits, || {
            let sizes = |count, count_exact, default| PageSizes {
                count,
                count_exact,
                default,
                sizes: Vec::new(),
            };
            if fonts.is_empty() {
                return Ok(sizes(Some(1), true, render::blank_size(format)));
            }
            let k = kind(format);
            let planned = match laid {
                Laid::Book(book, _) => first_planned(book),
                _ => None,
            };
            match (k, laid, planned) {
                (Kind::Word, Laid::Word(doc, true, _), _) => {
                    let all: Vec<_> = doc
                        .pages
                        .iter()
                        .map(|p| (p.list.width, p.list.height))
                        .collect();
                    let default = all.first().copied().unwrap_or(LETTER);
                    Ok(PageSizes {
                        sizes: all,
                        ..sizes(Some(doc.pages.len()), true, default)
                    })
                }
                (Kind::Slides, _, _) => {
                    let (count, size) = render::presentation(&package, &limits)?;
                    Ok(sizes(Some(count), true, size))
                }
                (Kind::Sheet, _, Some(p)) => {
                    let paper = if p.pages == 0 { LETTER } else { p.paper };
                    Ok(sizes(Some(p.pages.max(1)), true, paper))
                }
                _ => {
                    let info = info::read(&package, k, &limits)?;
                    let default = info.page_size_pt.unwrap_or(LETTER);
                    let count = (k == Kind::Word && info.pages_stored)
                        .then_some(info.pages)
                        .flatten();
                    Ok(sizes(count, false, default))
                }
            }
        })
    }

    /// The bytes of the font file the layout used for `font` (from this document's
    /// [`PageDisplay::fonts`]), for the host's `FontFace`: register them as [`FontUse`] says.
    /// Bundled faces are single-face files. A face loaded from a collection (`.ttc`, whose
    /// bytes start with `ttcf`) returns the whole collection; a host that cannot load one
    /// leaves the family to its own fallback. `None` when the face's bytes cannot be read.
    pub fn font_data(&self, font: &FontUse) -> Option<Vec<u8>> {
        let lib = &self.fonts;
        // A grid's font ([`Document::sheet_fonts`]) is named as the cell style names it and
        // drawn with the face the library resolves for that name.
        let resolved = || {
            lib.resolve(&font.family, font.weight >= 600, font.italic)
                .is_some_and(|r| r.face == font.face)
        };
        let face = match lib.face_info(font.face) {
            Some(info) if info.family == font.family || resolved() => font.face,
            _ => face_named(lib, font)?,
        };
        lib.face_data(face).map(|(data, _)| data.to_vec())
    }

    /// The plain text of page `index` (the pages of [`Document::page_display`], with its
    /// errors, limits, deadline and cancel behaviour): the text of the page's glyph runs in
    /// paint order, a newline between lines, a space between runs of one line that a gap or a
    /// clip boundary separates (cells of a printed row), never inside a word split into runs
    /// by a font change. For a viewer's find, without the display list.
    pub fn page_text(&mut self, index: usize) -> Result<String, Error> {
        self.text(0, index)
    }

    /// [`Document::page_text`] of printed page `index` of visible worksheet `sheet`, the
    /// page [`Document::sheet_page_display`] returns. [`Error::Unsupported`] for a file that
    /// is not a workbook.
    pub fn sheet_page_text(&mut self, sheet: usize, index: usize) -> Result<String, Error> {
        if kind(self.format) != Kind::Sheet {
            return Err(Error::Unsupported(self.format));
        }
        self.text(sheet, index)
    }

    /// Page `index` of visible sheet `sheet` (0 for other formats) as plain text.
    fn text(&mut self, sheet: usize, index: usize) -> Result<String, Error> {
        let limits = self.limits.clone();
        let Document {
            format,
            package,
            fonts,
            laid,
            simplified,
            ..
        } = self;
        let format = *format;
        let out = guarded(&limits, || {
            let list = page_list(
                format,
                package,
                fonts,
                &limits,
                laid,
                simplified,
                Some(index),
                sheet,
            )?;
            Ok(text_of(&list, fonts))
        });
        forget_partial(laid, &out);
        out
    }

    /// Page `index` of visible sheet `sheet` (0 for other formats) as a [`PageDisplay`].
    fn display(&mut self, sheet: usize, index: usize) -> Result<PageDisplay, Error> {
        let limits = self.limits.clone();
        let Document {
            format,
            package,
            fonts,
            laid,
            simplified,
            ..
        } = self;
        let format = *format;
        let out = guarded(&limits, || {
            let list = page_list(
                format,
                package,
                fonts,
                &limits,
                laid,
                simplified,
                Some(index),
                sheet,
            )?;
            if guard::expired() {
                return Err(Error::Timeout);
            }
            Ok(PageDisplay {
                ambd: crate::display::codec::encode(&list),
                width: list.width,
                height: list.height,
                simplified: *simplified,
                fonts: fonts_used(&list, fonts),
            })
        });
        forget_partial(laid, &out);
        out
    }
}

/// Gap between two runs of one line, in em of the larger size, above which a space separates
/// them: below the 3 pt between neighbouring printed cells at common sizes (a number ends
/// 1.5 pt before its cell's edge, the next cell starts 1.5 pt after it).
const CELL_GAP: f32 = 0.1;
/// [`CELL_GAP`] between a letter and a letter or digit, which may be a word split into runs
/// by a font change (the TS page text model estimates advances, so both keep this margin).
const WORD_GAP: f32 = 0.25;

/// The gap in em above which runs ending in `last` and starting with `next` are separated.
fn gap_limit(last: &str, next: &str) -> f32 {
    let (Some(a), Some(b)) = (last.chars().next_back(), next.chars().next()) else {
        return CELL_GAP;
    };
    let letter = |c: char| c.is_alphabetic();
    let word = |c: char| c.is_alphanumeric();
    if word(a) && word(b) && (letter(a) || letter(b)) {
        WORD_GAP
    } else {
        CELL_GAP
    }
}

/// The text of `list`'s glyph runs in paint order (see [`Document::page_text`]). A run
/// starts a new line when its baseline moves by half a line or it starts left of where the
/// previous run ended; positions are compared on the page, transforms applied. On one line a
/// space separates runs that a clip boundary separates (a printed cell that clips its text,
/// which may start left of the previous cell's end) or that a gap above [`gap_limit`]
/// separates. A run ends after its last glyph's advance in
/// the face of `fonts` it was laid out with (half an em when the face cannot be read).
pub(super) fn text_of(list: &DisplayList, fonts: &FontLibrary) -> String {
    let mut out = String::new();
    // Transform and whether the push was a clip.
    let mut stack: Vec<(Affine, bool)> = Vec::new();
    let mut ctm = Affine::IDENTITY;
    // Changes whenever a clip starts or ends.
    let mut clips = 0u32;
    let mut faces = Faces::new(list, fonts);
    // Baseline y, end x, size and clip count of the previous run, on the page.
    let mut prev: Option<(f32, f32, f32, u32)> = None;
    for item in &list.items {
        let run = match item {
            Item::PushTransform(t) => {
                stack.push((ctm, false));
                ctm = ctm.then_after(*t);
                continue;
            }
            Item::PushClip(_) => {
                stack.push((ctm, true));
                clips = clips.wrapping_add(1);
                continue;
            }
            Item::PushOpacity(_) => {
                stack.push((ctm, false));
                continue;
            }
            Item::Pop => {
                let (m, clip) = stack.pop().unwrap_or((Affine::IDENTITY, false));
                ctm = m;
                if clip {
                    clips = clips.wrapping_add(1);
                }
                continue;
            }
            Item::Glyphs(run) if !run.text.is_empty() => run,
            _ => continue,
        };
        let scale = (ctm.a * ctm.d - ctm.b * ctm.c).abs().sqrt();
        let size = (run.size * scale).max(0.01);
        let (x, y) = ctm.apply(run.x, run.y);
        // Of text drawn from right to left the last glyph is the leftmost one.
        let advance = match run.glyphs.iter().max_by(|a, b| a.x.total_cmp(&b.x)) {
            Some(g) => g.x + faces.advance(run, g.id).unwrap_or(run.size * 0.5),
            None => run.size * 0.5,
        };
        let end = ctm.apply(run.x + advance, run.y).0;
        if let Some((py, pend, psize, pclips)) = prev {
            let line = size.max(psize);
            if (y - py).abs() > line * 0.5 || x < pend - line {
                out.push('\n');
            } else if (pclips != clips || x - pend > line * gap_limit(&out, &run.text))
                && !out.ends_with(char::is_whitespace)
                && !run.text.starts_with(char::is_whitespace)
            {
                out.push(' ');
            }
        }
        out.push_str(&run.text);
        prev = Some((y, end.max(x), size, clips));
    }
    out
}

/// The faces of a list's fonts, parsed on first use, for glyph advances.
struct Faces<'a> {
    list: &'a DisplayList,
    fonts: &'a FontLibrary,
    parsed: std::collections::HashMap<u32, Option<ttf_parser::Face<'a>>>,
}

impl<'a> Faces<'a> {
    fn new(list: &'a DisplayList, fonts: &'a FontLibrary) -> Self {
        Faces {
            list,
            fonts,
            parsed: std::collections::HashMap::new(),
        }
    }

    /// The advance of glyph `id` of `run`'s face at the run's size, letter spacing included.
    fn advance(&mut self, run: &crate::display::GlyphRun, id: u16) -> Option<f32> {
        let font = self.list.fonts.get(run.font.0 as usize)?;
        let fonts = self.fonts;
        let face = self
            .parsed
            .entry(font.face.0)
            .or_insert_with(|| {
                let (data, index) = fonts.face_data(font.face)?;
                ttf_parser::Face::parse(data, index).ok()
            })
            .as_ref()?;
        let units = face.glyph_hor_advance(ttf_parser::GlyphId(id))?;
        let em = f32::from(face.units_per_em().max(1));
        Some(f32::from(units) * run.size / em + run.letter_spacing)
    }
}

/// The plan of a workbook's first visible worksheet, if already made.
fn first_planned(book: &render::Book) -> Option<render::Planned> {
    match render::visible_sheets(book).first() {
        Some((index, _)) => book.cached(*index),
        None => Some(render::Planned {
            pages: 0,
            paper: LETTER,
        }),
    }
}

/// The distinct fonts of `list`'s glyph runs, keyed as a painter names them. When faces share
/// a name, a real face beats a synthesised style and a single-face file beats a collection.
pub(super) fn fonts_used(list: &DisplayList, lib: &FontLibrary) -> Vec<FontUse> {
    let mut out: Vec<(FontUse, u8)> = Vec::new();
    for item in &list.items {
        let Item::Glyphs(run) = item else { continue };
        let Some(f) = list.fonts.get(run.font.0 as usize) else {
            continue;
        };
        let rank = u8::from(f.synthetic_bold || f.synthetic_italic) * 2
            + u8::from(in_collection(lib, f.face));
        let font = FontUse {
            family: f.family.clone(),
            weight: f.weight,
            italic: f.italic,
            synthetic_bold: f.synthetic_bold,
            synthetic_italic: f.synthetic_italic,
            face: f.face,
        };
        let same = |u: &FontUse| (&u.family, u.weight, u.italic) == (&f.family, f.weight, f.italic);
        match out.iter_mut().find(|(u, _)| same(u)) {
            Some(slot) if rank < slot.1 => *slot = (font, rank),
            Some(_) => {}
            None => out.push((font, rank)),
        }
    }
    out.into_iter().map(|(u, _)| u).collect()
}

/// Whether `face` comes from a font collection.
fn in_collection(lib: &FontLibrary, face: FaceId) -> bool {
    lib.face_data(face)
        .is_some_and(|(data, index)| index > 0 || data.starts_with(b"ttcf"))
}

/// The library's best face for `font` by name: of its family (case-insensitive), bundled or
/// supplied before system faces, then the matching style, then the closest weight.
fn face_named(lib: &FontLibrary, font: &FontUse) -> Option<FaceId> {
    (0..lib.len() as u32)
        .map(FaceId)
        .filter_map(|id| lib.face_info(id).map(|i| (id, i)))
        .filter(|(_, i)| i.family.eq_ignore_ascii_case(&font.family))
        .min_by_key(|(id, i)| {
            (
                i.system,
                i.italic != font.italic,
                (i32::from(i.weight) - i32::from(font.weight)).abs(),
                id.0,
            )
        })
        .map(|(id, _)| id)
}
