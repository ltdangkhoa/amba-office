//! Laying out what a preview draws: the first pages of a Word document, the first slides of a
//! deck, the first printed pages of a workbook's first sheet.

use std::ops::Range;
use std::sync::Arc;

use super::{Error, Format, Limit, Limits};
use crate::display::{DisplayList, DisplayListBuilder};
use crate::docx_layout::{layout_docx_limited, LayoutError, LayoutOptions, PagedDocument};
use crate::pptx_layout::{layout_pptx_limited, SlideDeck, SlideError, SlideOptions};
use crate::text::FontLibrary;
use crate::xlsx::print::{sheet_plan, workbook_page, PrintOptions, SheetSelection};
use crate::xlsx::view::{SheetKind, SheetState, ViewWorkbook};

/// US Letter, in points: the blank page of a document or sheet drawn without fonts.
const LETTER: (f32, f32) = (612.0, 792.0);
/// A 16:9 slide, in points.
const WIDE_SLIDE: (f32, f32) = (960.0, 540.0);

/// What a document has laid out so far.
#[derive(Default)]
pub(super) enum Laid {
    /// Nothing yet.
    #[default]
    None,
    /// Word pages: the layout and whether it holds every page.
    Word(Box<PagedDocument>, bool),
    /// Slides: the deck and whether it holds every slide.
    Deck(Box<SlideDeck>, bool),
    /// A workbook opened for printing.
    Book(Box<ViewWorkbook>),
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
/// already holds them.
pub(super) fn word<'a>(
    laid: &'a mut Laid,
    package: &[u8],
    fonts: &FontLibrary,
    limits: &Limits,
    pages: usize,
) -> Result<(&'a PagedDocument, bool), Error> {
    let want = pages.clamp(1, limits.max_pages.max(1));
    let enough = match laid {
        Laid::Word(doc, complete) => *complete || doc.pages.len() >= want,
        _ => false,
    };
    if !enough {
        let options = LayoutOptions {
            max_pages: want,
            hit_regions: false,
            ..LayoutOptions::default()
        };
        let doc =
            layout_docx_limited(package, fonts, &options, &limits.zip).map_err(layout_error)?;
        let complete = !doc.truncated;
        *laid = Laid::Word(Box::new(doc), complete);
    }
    match laid {
        Laid::Word(doc, complete) => Ok((doc, *complete)),
        _ => Err(Error::Corrupt("layout cache".into())),
    }
}

/// Slides drawn up to `slides` (at most `limits.max_pages`), reusing `laid`.
pub(super) fn deck<'a>(
    laid: &'a mut Laid,
    package: &[u8],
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
        let deck =
            layout_pptx_limited(package, fonts, &options, &limits.zip).map_err(slide_error)?;
        let complete = !deck.truncated;
        *laid = Laid::Deck(Box::new(deck), complete);
    }
    match laid {
        Laid::Deck(deck, complete) => Ok((deck, *complete)),
        _ => Err(Error::Corrupt("layout cache".into())),
    }
}

/// The workbook, opened once.
pub(super) fn book<'a>(
    laid: &'a mut Laid,
    package: &[u8],
    limits: &Limits,
) -> Result<&'a ViewWorkbook, Error> {
    if !matches!(laid, Laid::Book(_)) {
        let wb = ViewWorkbook::from_bytes_with_limits(package.to_vec(), &limits.zip)
            .map_err(package_error)?;
        *laid = Laid::Book(Box::new(wb));
    }
    match laid {
        Laid::Book(wb) => Ok(wb),
        _ => Err(Error::Corrupt("layout cache".into())),
    }
}

/// Print settings of a preview: the file's own, with a fixed date for `&D` / `&T` (no clock
/// or time zone read).
fn print_options() -> PrintOptions {
    PrintOptions {
        now: chrono::NaiveDate::from_ymd_opt(2000, 1, 1).and_then(|d| d.and_hms_opt(0, 0, 0)),
        ..PrintOptions::default()
    }
}

/// The first visible worksheet's tab name, if any.
fn first_sheet(wb: &ViewWorkbook) -> Option<String> {
    wb.sheets()
        .iter()
        .find(|s| s.state == SheetState::Visible && s.kind == SheetKind::Worksheet)
        .map(|s| s.name.clone())
}

/// The printed pages `range` of the first visible worksheet (clamped to the pages it has),
/// and how many pages it prints. Blank Letter pages when it prints nothing.
pub(super) fn sheet_pages(
    wb: &ViewWorkbook,
    fonts: &FontLibrary,
    limits: &Limits,
    range: Range<usize>,
) -> Result<(Vec<DisplayList>, usize), Error> {
    let Some(name) = first_sheet(wb) else {
        return Ok((vec![blank(LETTER)], 0));
    };
    let opts = print_options();
    let index = wb
        .sheet_index(&name)
        .ok_or_else(|| Error::Corrupt("sheet vanished".into()))?;
    let total = sheet_plan(wb, index, &opts)
        .map_err(package_error)?
        .pages
        .len();
    if super::guard::expired() {
        return Err(Error::Timeout);
    }
    if total == 0 {
        return Ok((vec![blank(LETTER)], 0));
    }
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
        out.push(workbook_page(wb, &selection, &opts, fonts, page).map_err(package_error)?);
    }
    Ok((out, total))
}

/// The package's slide count, read from `ppt/presentation.xml` without drawing a slide.
pub(super) fn slide_count(package: &[u8], limits: &Limits) -> Result<usize, Error> {
    let mut parts = crate::opc::Parts::open_with_limits(package.to_vec(), &limits.zip)
        .map_err(package_error)?;
    let main = parts
        .rels_of("")
        .map_err(package_error)?
        .into_iter()
        .find(|r| r.kind == "officeDocument" && !r.external)
        .map(|r| r.target.trim_start_matches('/').to_string())
        .unwrap_or_else(|| "ppt/presentation.xml".into());
    let raw = parts.read_raw(&main).map_err(package_error)?;
    let doc = crate::verifier::xml::parse(&raw).map_err(Error::Corrupt)?;
    Ok(doc
        .root
        .els()
        .filter(|e| e.local() == "sldIdLst")
        .flat_map(|l| l.els().filter(|e| e.local() == "sldId"))
        .count())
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
