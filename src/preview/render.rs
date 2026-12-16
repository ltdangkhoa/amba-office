//! Laying out what a preview draws: the first pages of a Word document, the first slides of a
//! deck, the first printed pages of a workbook's first sheet.

use std::collections::HashMap;
use std::ops::{Deref, Range};
use std::sync::{Arc, Mutex};

use super::{Error, Format, Limit, Limits};
use crate::display::{DisplayList, DisplayListBuilder};
use crate::docx_layout::{layout_docx_shared, LayoutError, LayoutOptions, PagedDocument};
use crate::pptx_layout::{layout_pptx_shared, SlideDeck, SlideError, SlideOptions};
use crate::text::FontLibrary;
use crate::xlsx::print::{sheet_plan, workbook_page, PrintOptions, SheetSelection};
use crate::xlsx::view::{SheetKind, SheetState, ViewWorkbook};

/// US Letter, in points: the blank page of a document or sheet drawn without fonts.
pub(super) const LETTER: (f32, f32) = (612.0, 792.0);
/// A 16:9 slide, in points.
const WIDE_SLIDE: (f32, f32) = (960.0, 540.0);

/// What a document has laid out so far.
#[derive(Default)]
pub(super) enum Laid {
    /// Nothing yet.
    #[default]
    None,
    /// Word pages: the layout, whether it holds every page, and whether it was laid out
    /// from the head of a long document (first page only, [`word`]).
    Word(Box<PagedDocument>, bool, bool),
    /// Slides: the deck and whether it holds every slide.
    Deck(Box<SlideDeck>, bool),
    /// A workbook opened for printing, and whether its sheets are capped at
    /// [`Limits::max_thumb_cells`] (thumbnail only).
    Book(Box<Book>, bool),
}

/// How one worksheet prints: its page count and paper in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Planned {
    pub pages: usize,
    pub paper: (f32, f32),
}

/// A workbook opened for printing, with the print plans found so far (by tab index), so
/// paging through a sheet plans it once. A capped workbook (thumbnail) caches no plan.
pub(super) struct Book {
    wb: ViewWorkbook,
    capped: bool,
    plans: Mutex<HashMap<usize, Planned>>,
}

impl Deref for Book {
    type Target = ViewWorkbook;
    fn deref(&self) -> &ViewWorkbook {
        &self.wb
    }
}

impl Book {
    /// A fully read workbook (no cell cap) with no plan yet.
    pub(super) fn new(wb: ViewWorkbook) -> Book {
        Book {
            wb,
            capped: false,
            plans: Mutex::new(HashMap::new()),
        }
    }

    /// The cached plan of tab `index`, if planned already.
    pub(super) fn cached(&self, index: usize) -> Option<Planned> {
        let plans = self.plans.lock().unwrap_or_else(|p| p.into_inner());
        plans.get(&index).copied()
    }
}

/// A white page of `size` with nothing on it.
pub(super) fn blank(size: (f32, f32)) -> DisplayList {
    DisplayListBuilder::new(size.0, size.1).finish()
}

/// The blank page size of a format (no fonts, or nothing to print).
pub(super) fn blank_size(format: Format) -> (f32, f32) {
    match format {
        Format::Pptx | Format::Ppt => WIDE_SLIDE,
        _ => LETTER,
    }
}

fn layout_error(e: LayoutError) -> Error {
    match e {
        LayoutError::Package(m) => package_error(m),
        LayoutError::Text(t) => Error::Corrupt(t.to_string()),
    }
}

fn slide_error(e: SlideError) -> Error {
    match e {
        SlideError::Package(m) => package_error(m),
        SlideError::Text(t) => Error::Corrupt(t.to_string()),
    }
}

/// A reader's message as an error: zip limits are `TooLarge`, anything else `Corrupt`.
pub(super) fn package_error(m: String) -> Error {
    if m.contains(crate::zip_limits::LimitError::TOO_LARGE) {
        Error::TooLarge(Limit::Package)
    } else {
        Error::Corrupt(m)
    }
}

/// Word pages laid out up to `pages` (at most `limits.max_pages`), reusing `laid` when it
/// already holds them. One page (a thumbnail) of a long document is laid out from the head
/// of its body only; that layout serves later thumbnails, never more pages.
pub(super) fn word<'a>(
    laid: &'a mut Laid,
    package: &Arc<[u8]>,
    fonts: &FontLibrary,
    limits: &Limits,
    pages: usize,
) -> Result<(&'a PagedDocument, bool), Error> {
    let want = pages.clamp(1, limits.max_pages.max(1));
    let enough = match laid {
        Laid::Word(doc, complete, cut) => {
            (*complete || doc.pages.len() >= want) && (!*cut || want == 1)
        }
        _ => false,
    };
    if !enough {
        let options = LayoutOptions {
            max_pages: want,
            hit_regions: false,
            ..LayoutOptions::default()
        };
        let (doc, cut) =
            layout_docx_shared(package.clone(), fonts, &options, &limits.zip, want == 1)
                .map_err(layout_error)?;
        let complete = !doc.truncated && !cut;
        *laid = Laid::Word(Box::new(doc), complete, cut);
    }
    match laid {
        Laid::Word(doc, complete, _) => Ok((doc, *complete)),
        _ => Err(Error::Corrupt("layout cache".into())),
    }
}

/// Slides drawn up to `slides` (at most `limits.max_pages`), reusing `laid`.
pub(super) fn deck<'a>(
    laid: &'a mut Laid,
    package: &Arc<[u8]>,
    fonts: &FontLibrary,
    limits: &Limits,
    slides: usize,
) -> Result<(&'a SlideDeck, bool), Error> {
    let want = slides.clamp(1, limits.max_pages.max(1));
    let enough = match laid {
        Laid::Deck(deck, complete) => *complete || deck.slides.len() >= want,
        _ => false,
    };
    if !enough {
        let options = SlideOptions {
            max_slides: want,
            hit_regions: false,
            ..SlideOptions::default()
        };
        let deck = layout_pptx_shared(package.clone(), fonts, &options, &limits.zip)
            .map_err(slide_error)?;
        let complete = !deck.truncated;
        *laid = Laid::Deck(Box::new(deck), complete);
    }
    match laid {
        Laid::Deck(deck, complete) => Ok((deck, *complete)),
        _ => Err(Error::Corrupt("layout cache".into())),
    }
}

/// The workbook, opened once. With `thumb`, its sheets keep at most
/// [`Limits::max_thumb_cells`] cells (page 1 only); a full open serves both.
pub(super) fn book<'a>(
    laid: &'a mut Laid,
    package: &Arc<[u8]>,
    limits: &Limits,
    thumb: bool,
) -> Result<&'a Book, Error> {
    let reuse = match laid {
        Laid::Book(_, capped) => thumb || !*capped,
        _ => false,
    };
    if !reuse {
        let mut wb = ViewWorkbook::from_shared_with_limits(package.clone(), &limits.zip)
            .map_err(package_error)?;
        if thumb {
            wb = wb.with_cell_cap(limits.max_thumb_cells.max(1));
        }
        let book = Book {
            wb,
            capped: thumb,
            plans: Mutex::new(HashMap::new()),
        };
        *laid = Laid::Book(Box::new(book), thumb);
    }
    match laid {
        Laid::Book(wb, _) => Ok(wb),
        _ => Err(Error::Corrupt("layout cache".into())),
    }
}

/// Print settings of a preview: the file's own, with a fixed date for `&D` / `&T` (no clock
/// or time zone read).
fn print_options() -> PrintOptions {
    PrintOptions {
        now: super::guard::today().and_hms_opt(0, 0, 0),
        ..PrintOptions::default()
    }
}

/// The visible worksheets in tab order: tab index and name (hidden sheets and chart sheets
/// are left out).
pub(super) fn visible_sheets(wb: &ViewWorkbook) -> Vec<(usize, String)> {
    wb.sheets()
        .iter()
        .enumerate()
        .filter(|(_, s)| s.state == SheetState::Visible && s.kind == SheetKind::Worksheet)
        .map(|(i, s)| (i, s.name.clone()))
        .collect()
}

/// How tab `index` prints, planned once per fully read workbook.
pub(super) fn sheet_plan_of(book: &Book, index: usize) -> Result<Planned, Error> {
    if let Some(p) = book.cached(index) {
        return Ok(p);
    }
    let plan = sheet_plan(book, index, &print_options()).map_err(package_error)?;
    let planned = Planned {
        pages: plan.pages.len(),
        paper: (plan.paper_width, plan.paper_height),
    };
    if !book.capped {
        let mut plans = book.plans.lock().unwrap_or_else(|p| p.into_inner());
        plans.insert(index, planned);
    }
    Ok(planned)
}

/// The printed pages `range` of visible worksheet `sheet` (0 is the first; clamped to the
/// pages it has), and how many pages it prints. Blank Letter pages when it prints nothing or
/// the workbook has no visible worksheet; [`Error::OutOfRange`] for a `sheet` past the last
/// one (but the first).
pub(super) fn sheet_pages(
    book: &Book,
    sheet: usize,
    fonts: &FontLibrary,
    limits: &Limits,
    range: Range<usize>,
) -> Result<(Vec<DisplayList>, usize), Error> {
    let Some((index, name)) = visible_sheets(book).into_iter().nth(sheet) else {
        return if sheet == 0 {
            Ok((vec![blank(LETTER)], 0))
        } else {
            Err(Error::OutOfRange)
        };
    };
    let total = sheet_plan_of(book, index)?.pages;
    if super::guard::expired() {
        return Err(Error::Timeout);
    }
    if total == 0 {
        return Ok((vec![blank(LETTER)], 0));
    }
    let opts = print_options();
    let end = range
        .end
        .min(total)
        .min(range.start + limits.max_pages.max(1));
    let selection = SheetSelection::Named(vec![name]);
    let mut out = Vec::new();
    for page in range.start..end {
        if super::guard::expired() {
            return Err(Error::Timeout);
        }
        out.push(workbook_page(book, &selection, &opts, fonts, page).map_err(package_error)?);
    }
    Ok((out, total))
}

/// The package's slide count and slide size in points, read from `ppt/presentation.xml`
/// without drawing a slide (the size is the layout's 16:9 default when the file names none).
pub(super) fn presentation(
    package: &Arc<[u8]>,
    limits: &Limits,
) -> Result<(usize, (f32, f32)), Error> {
    let mut parts =
        crate::opc::Parts::open_shared(package.clone(), &limits.zip).map_err(package_error)?;
    let main = parts
        .rels_of("")
        .map_err(package_error)?
        .into_iter()
        .find(|r| r.kind == "officeDocument" && !r.external)
        .map(|r| r.target.trim_start_matches('/').to_string())
        .unwrap_or_else(|| "ppt/presentation.xml".into());
    let raw = parts.read_raw(&main).map_err(package_error)?;
    let doc = crate::verifier::xml::parse(&raw).map_err(Error::Corrupt)?;
    let count = doc
        .root
        .els()
        .filter(|e| e.local() == "sldIdLst")
        .flat_map(|l| l.els().filter(|e| e.local() == "sldId"))
        .count();
    // EMU per point; the layout's own defaults when `sldSz` is missing or not a number.
    let dim = |k: &str, d: f64| {
        let v = doc
            .root
            .child("sldSz")
            .and_then(|s| s.get(k))
            .and_then(|v| v.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(d);
        (v / 12_700.0) as f32
    };
    Ok((count, (dim("cx", 12_192_000.0), dim("cy", 6_858_000.0))))
}

/// Whether the package holds content the preview leaves out or draws as a stand-in, judged
/// from its part names: charts and diagrams in Word, video and audio, embedded objects.
pub(super) fn skips_by_name(package: &[u8], format: Format) -> bool {
    let Ok(zip) = zip::ZipArchive::new(std::io::Cursor::new(package)) else {
        return false;
    };
    let found = zip.file_names().any(|n| {
        let Ok(n) = n.map(|n| n.to_ascii_lowercase()) else {
            return false;
        };
        let media = n.contains("/media/")
            && [
                ".mp4", ".mov", ".wmv", ".avi", ".m4v", ".mp3", ".wav", ".m4a", ".wma",
            ]
            .iter()
            .any(|e| n.ends_with(e));
        let word = format == Format::Docx
            && (n.starts_with("word/charts/") || n.starts_with("word/diagrams/"));
        media || word || n.contains("/embeddings/oleobject")
    });
    found
}

/// The font library every preview without its own uses: the faces compiled into the crate
/// (empty without the `fallback-fonts` and `bundled-fonts` features).
pub(super) fn default_fonts() -> Arc<FontLibrary> {
    static FONTS: std::sync::OnceLock<Arc<FontLibrary>> = std::sync::OnceLock::new();
    FONTS
        .get_or_init(|| Arc::new(FontLibrary::bundled()))
        .clone()
}
