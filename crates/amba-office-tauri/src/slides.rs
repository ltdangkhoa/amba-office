//! What the page reads of a deck: its slides, the format of a text, its layouts, a chart's data
//! and a table's grid, and the PDF of its slides or notes; and a new deck.
//!
//! The slides are counted from 0 where they are drawn and from 1 everywhere else, as in
//! `amba_office_session`.

use std::path::Path;

use amba_office::edit_pptx::edit_pptx_bytes;
use amba_office::numfmt::{Locale, NumberLocale};
use amba_office::pptx::{apply::Inputs, neutral};
use amba_office_session::deck_objects::{ChartRead, TableGrid};
use amba_office_session::deck_slides::{apply_slide_ops, SlideEditOp, SlideLayouts};
use amba_office_session::deck_text::{is_text_refusal, FormatReadout, TextTarget};
use amba_office_session::deck_view::DeckLayout;
use amba_office_session::pdf::{collect_missing_scripts, DeckPdfOptions, PdfOptions};
use amba_office_session::{
    Actor, DeckLocale, DeckOptions, EditedDeck, Precondition, SessionError, Version, WriteMeta,
};
use serde::Deserialize;
use tauri::ipc::Response;
use tauri::{Runtime, WebviewWindow};

use crate::edits::TOOL;
use crate::error::{Kind, OfficeError};
use crate::files::{name_of, FileInfo};
use crate::pages::Page;
use crate::printing::{save_pdf, Pdf};
use crate::views::shown;
use crate::xlsx_copy::{not_made, place};
use crate::{blocking, dialogs, App, Office, Result};

/// A paragraph of a slide.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Paragraph {
    /// The slide, from 1.
    pub slide: usize,
    /// The shape that holds the text, or the table.
    pub shape_id: u32,
    /// The table cell (row, column), from 0.
    pub cell: Option<(usize, usize)>,
    /// The paragraph in that text, from 0.
    pub para: usize,
}

impl From<Paragraph> for TextTarget {
    fn from(p: Paragraph) -> TextTarget {
        TextTarget {
            slide: p.slide,
            shape_id: p.shape_id,
            cell: p.cell,
            para: p.para,
        }
    }
}

/// What the PDF of a deck holds.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DeckJob {
    /// A page of notes for each slide instead of the slide alone.
    pub notes: bool,
    /// The slides, from 1, in this order; all of them when left out.
    pub slides: Option<Vec<u32>>,
    pub include_hidden: bool,
}

/// The error for `e`, which came from the text of a slide. The session gives a refusal as an
/// invalid call; the slide editor reads it as a refusal with its reason.
pub(crate) fn text_error(e: SessionError) -> OfficeError {
    let e = OfficeError::from(e);
    if e.kind != Kind::Invalid || !is_text_refusal(&e.code) {
        return e;
    }
    OfficeError::refused(e.code, e.message, None)
}

/// The person who looks, as the page says it: the language of the labels of what is drawn as a
/// stand-in, and the signs of the numbers on charts.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Reader {
    #[serde(default)]
    language: String,
    numbers: Option<NumberLocale>,
}

impl Reader {
    /// `said`, or the locale of the calls that name none.
    fn or_usual(s: &Office, said: Option<Reader>) -> Reader {
        said.unwrap_or_else(|| match s.locale(None) {
            Locale::EnUs => Reader::default(),
            usual => Reader {
                language: usual.tag().into(),
                numbers: Some(usual.numbers()),
            },
        })
    }
}

impl<'a> From<&'a Reader> for DeckLocale<'a> {
    fn from(r: &'a Reader) -> DeckLocale<'a> {
        DeckLocale {
            language: &r.language,
            numbers: r.numbers,
        }
    }
}

/// `locale`, in English when it names no language.
fn spoken<'a>(locale: impl Into<DeckLocale<'a>>) -> DeckLocale<'a> {
    let locale = locale.into();
    match locale.language.trim() {
        "" => DeckLocale {
            language: "en",
            ..locale
        },
        _ => locale,
    }
}

pub fn layout<'a>(s: &Office, id: &str, locale: impl Into<DeckLocale<'a>>) -> Result<DeckLayout> {
    let t = s.files.target(id)?;
    let layout = s.session.deck_layout_with_lines(&t, spoken(locale))?;
    shown(s, id, &t, &layout.file_version);
    Ok(layout)
}

/// The first `slides` slides of a deck that is not drawn yet; the page then asks for the whole
/// [`layout`].
pub fn first_slides<'a>(
    s: &Office,
    id: &str,
    slides: u32,
    locale: impl Into<DeckLocale<'a>>,
) -> Result<DeckLayout> {
    let t = s.files.target(id)?;
    let session = &s.session;
    let layout = session.deck_layout_first(&t, slides, true, spoken(locale))?;
    shown(s, id, &t, &layout.file_version);
    Ok(layout)
}

/// Slide `slide`, from 0, as an encoded drawing.
pub fn slide<'a>(
    s: &Office,
    id: &str,
    slide: u32,
    version: &str,
    locale: impl Into<DeckLocale<'a>>,
) -> Result<Vec<u8>> {
    let t = s.files.target(id)?;
    let held = Version::from(version);
    Ok(s.session.deck_slide(&t, slide, &held, spoken(locale))?)
}

/// The deck's layouts, and which one each slide has.
pub fn layouts(s: &Office, id: &str) -> Result<SlideLayouts> {
    Ok(s.session.slide_layouts(&s.files.target(id)?)?)
}

pub fn chart(s: &Office, id: &str, slide: usize, shape_id: u32) -> Result<ChartRead> {
    let t = s.files.target(id)?;
    Ok(s.session.slide_chart(&t, slide, shape_id)?)
}

pub fn table(s: &Office, id: &str, slide: usize, shape_id: u32) -> Result<TableGrid> {
    let t = s.files.target(id)?;
    Ok(s.session.slide_table(&t, slide, shape_id)?)
}

/// The format of the characters `from..to`, or at the caret when they are none.
pub fn format(
    s: &Office,
    id: &str,
    at: Paragraph,
    from: usize,
    to: usize,
) -> Result<FormatReadout> {
    let t = s.files.target(id)?;
    let format = s.session.slide_format(&t, &at.into(), (from, to));
    format.map_err(text_error)
}

/// Writes the PDF of the deck `id` to `to`, which the person chose.
pub fn export<'a>(
    s: &Office,
    id: &str,
    job: &DeckJob,
    locale: impl Into<DeckLocale<'a>>,
    to: &Path,
) -> Result<Pdf> {
    let t = s.files.target(id)?;
    let locale = spoken(locale);
    let title = t.path.file_stem().unwrap_or_default().to_string_lossy();
    let options = DeckPdfOptions {
        slides: job.slides.clone(),
        include_hidden: job.include_hidden,
        notes_pages: job.notes,
        pdf: PdfOptions::default()
            .with_title(title)
            .with_lang(locale.language),
        locale: locale.language.into(),
        numbers: locale.numbers,
    };
    save_pdf(s, to, || {
        let (pdf, missing) = collect_missing_scripts(|| s.session.deck_pdf(&t, &options));
        Ok((pdf?, missing))
    })
}

/// Makes the deck `to` with one empty slide, no title and no author, and opens it. A file that exists is never written
/// over.
pub fn new_deck(s: &Office, to: &Path) -> Result<FileInfo> {
    let to = place(to, "pptx")?;
    let _running = s.writes.begin();
    let failed = |m: String| OfficeError::failed("internal", m);
    let template = neutral::template_bytes().map_err(failed)?;
    let empty = edit_pptx_bytes(&template, &[], &Inputs::default(), true).map_err(failed)?;
    let meta = WriteMeta::new(&Actor::Owner, TOOL);
    let new = Precondition::MustNotExist;
    // Not those of the template, nor its program.
    let options = DeckOptions::default().with_title_and_author("", "");
    let write = |deck: &[u8]| -> std::result::Result<EditedDeck, SessionError> {
        let first = apply_slide_ops(deck, &[SlideEditOp::Add { after: 0 }]);
        let first = first.map_err(|m| SessionError::invalid("edit", m))?;
        Ok(first.deck)
    };
    let done = s
        .session
        .write_deck_from(&to, &empty.bytes, &new, options, &meta, write);
    done.map_err(not_made)?;
    s.files.add_any(&to.path)
}

#[tauri::command(async, rename = "deck_layout")]
pub async fn deck_layout_command(
    app: App<'_>,
    id: String,
    locale: Option<Reader>,
    first: Option<u32>,
) -> Result<DeckLayout> {
    blocking(app, move |s| {
        let locale = Reader::or_usual(s, locale);
        match first {
            Some(slides) => first_slides(s, &id, slides, &locale),
            None => layout(s, &id, &locale),
        }
    })
    .await
}

/// The drawing as bytes, not JSON.
#[tauri::command(async, rename = "deck_slide")]
pub async fn deck_slide_command(
    app: App<'_>,
    id: String,
    slide: u32,
    version: String,
    locale: Option<Reader>,
) -> Result<Response> {
    let bytes = blocking(app, move |s| {
        let locale = Reader::or_usual(s, locale);
        self::slide(s, &id, slide, &version, &locale)
    });
    bytes.await.map(Response::new)
}

#[tauri::command(async, rename = "deck_layouts")]
pub async fn deck_layouts_command(app: App<'_>, id: String) -> Result<SlideLayouts> {
    blocking(app, move |s| layouts(s, &id)).await
}

#[tauri::command(async, rename = "deck_chart")]
pub async fn deck_chart_command(
    app: App<'_>,
    id: String,
    slide: usize,
    shape_id: u32,
) -> Result<ChartRead> {
    blocking(app, move |s| chart(s, &id, slide, shape_id)).await
}

#[tauri::command(async, rename = "deck_table")]
pub async fn deck_table_command(
    app: App<'_>,
    id: String,
    slide: usize,
    shape_id: u32,
) -> Result<TableGrid> {
    blocking(app, move |s| table(s, &id, slide, shape_id)).await
}

#[tauri::command(async, rename = "deck_format")]
pub async fn deck_format_command(
    app: App<'_>,
    id: String,
    at: Paragraph,
    from: usize,
    to: usize,
) -> Result<FormatReadout> {
    blocking(app, move |s| format(s, &id, at, from, to)).await
}

/// `None` when the person cancelled the save dialog.
#[tauri::command(async, rename = "deck_export_pdf")]
pub async fn deck_export_pdf_command<R: Runtime>(
    app: App<'_>,
    window: WebviewWindow<R>,
    id: String,
    job: DeckJob,
    locale: Option<Reader>,
) -> Result<Option<Pdf>> {
    blocking(app, move |s| {
        let source = s.files.target(&id)?;
        let mark = if job.notes { "-notes" } else { "" };
        let to = dialogs::save(&window, &source.path, "pdf", mark)?;
        let locale = Reader::or_usual(s, locale);
        to.map(|to| export(s, &id, &job, &locale, &to)).transpose()
    })
    .await
}

/// `None` when the person cancelled the save dialog. `name`: what the dialog offers, without an
/// ending.
#[tauri::command(async, rename = "new_deck")]
pub async fn new_deck_command<R: Runtime>(
    app: App<'_>,
    window: WebviewWindow<R>,
    page: Page,
    name: String,
) -> Result<Option<FileInfo>> {
    blocking(app, move |s| {
        // A name, whatever the page sends: never a folder.
        let name = name_of(Some(Path::new(&name)));
        let to = dialogs::save_new(&window, &name, "pptx")?;
        to.map(|to| s.hold(&page, new_deck(s, &to)?)).transpose()
    })
    .await
}
