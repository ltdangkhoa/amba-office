//! What the page reads of a text document: its layout, its pages, and the format at the caret.
//!
//! A paragraph is named by its number and by the text the page read, as in
//! `amba_office_session::document_text`. `target` names a header, a footer, a text box or a note
//! whose paragraphs are counted instead of the body's.

use std::path::Path;
use std::time::Duration;

use amba_office_session::document_format::{FormatReadout, PageReadout};
use amba_office_session::document_text::{scope_of, within, ParaTarget, ParagraphCheck, Span};
use amba_office_session::page_layout::PageLayout;
use amba_office_session::pdf::{collect_missing_scripts, PdfOptions};
use amba_office_session::{LayoutAsk, PageUpdate, SessionError, ShownLayout, Version};
use serde::Serialize;
use tauri::ipc::Response;
use tauri::{Runtime, WebviewWindow};

use crate::printing::{save_pdf, Pdf};
use crate::views::shown;
use crate::{blocking, dialogs, App, Office, Result};

/// How long after a typed text its layout is prepared. While the person types on, the next text
/// has then changed the file, and nothing is done for the one before.
const PREPARE_AFTER: Duration = Duration::from_millis(150);

/// The pages a viewer holds, and what it shows of them.
#[derive(Debug, Clone, Copy, Default)]
pub struct View {
    /// Tracked changes are shown.
    pub markup: bool,
    /// Only the first pages are laid out.
    pub partial: bool,
    /// It edits on the pages, so the layout has text lines and a number that names it.
    pub lines: bool,
}

/// An answer that holds for one version of the file.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Checked<T> {
    pub file_version: String,
    #[serde(flatten)]
    pub found: T,
}

/// The text a selection leaves when it is deleted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Joined {
    pub text: String,
}

/// The pages of the file `id`. With `first`, a document that is not laid out yet answers with
/// that many pages, and [`update`] brings the rest. `lines`: as in [`View`].
pub fn layout(
    s: &Office,
    id: &str,
    markup: bool,
    first: Option<u32>,
    lines: bool,
) -> Result<PageLayout> {
    let t = s.files.target(id)?;
    let ask = LayoutAsk::new(markup).with_updates();
    let ask = if lines { ask.with_lines() } else { ask };
    let ask = first.map_or(ask, |pages| ask.first(pages));
    let layout = s.session.document_layout(&t, &ask)?;
    shown(s, id, &t, &layout.file_version);
    Ok(layout)
}

/// Saves the document as the PDF `to`, page for page as the page shows it. `language`: a tag such
/// as `vi`, for programs that read the text aloud.
pub fn export(
    s: &Office,
    id: &str,
    markup: bool,
    language: Option<&str>,
    to: &Path,
) -> Result<Pdf> {
    let t = s.files.target(id)?;
    let title = t.path.file_stem().unwrap_or_default().to_string_lossy();
    let mut options = PdfOptions::default().with_title(title);
    if let Some(language) = language.filter(|l| !l.trim().is_empty()) {
        options = options.with_lang(language);
    }
    save_pdf(s, to, || {
        let make = || s.session.document_pdf(&t, markup, &options);
        let (pdf, missing) = collect_missing_scripts(make);
        Ok((pdf?, missing))
    })
}

/// What changed since the layout of `held` that the page has.
pub fn update(s: &Office, id: &str, held: &str, view: View) -> Result<PageUpdate> {
    let t = s.files.target(id)?;
    let held = ShownLayout::new(held, view.markup).partial(view.partial);
    let held = if view.lines { held.with_lines() } else { held };
    Ok(s.session.document_update(&t, &held)?)
}

/// Page `page`, from 0, as an encoded drawing; with `lines`, the links between its text lines and
/// the lines in front. `version` can be the layout's `seen`: that layout and no other.
pub fn page(
    s: &Office,
    id: &str,
    page: u32,
    version: &str,
    markup: bool,
    lines: bool,
) -> Result<Vec<u8>> {
    let t = s.files.target(id)?;
    let held = ShownLayout::new(version, markup);
    let page = if lines {
        s.session.document_page_with_links(&t, page, &held)
    } else {
        s.session.document_page(&t, page, &held)
    };
    Ok(page?.into_bytes())
}

/// The format at a caret or over a selection.
pub fn format(
    s: &Office,
    id: &str,
    range: &Span,
    target: &Option<ParaTarget>,
) -> Result<FormatReadout> {
    let t = s.files.target(id)?;
    let format = within(&scope_of(target), || s.session.document_format(&t, range));
    Ok(format?)
}

/// The page of `section`, from 1, or of the last one.
pub fn page_setup(
    s: &Office,
    id: &str,
    section: Option<usize>,
    version: &str,
) -> Result<PageReadout> {
    let t = s.files.target(id)?;
    let setup = s.session.document_page_setup(&t, section)?;
    // After the read, so an answer of a file that was replaced meanwhile is not given.
    let now = Version::of_file(&t.path).ok();
    if now.as_ref().map(Version::as_str) != Some(version) {
        return Err(SessionError::conflict(now, "the document changed since it was read").into());
    }
    Ok(setup)
}

/// Whether a paragraph can be typed in: refused as the edit would be.
pub fn check_paragraph(
    s: &Office,
    id: &str,
    paragraph: u32,
    expected: &str,
    base: &str,
    target: &Option<ParaTarget>,
) -> Result<Checked<ParagraphCheck>> {
    let t = s.files.target(id)?;
    let version = Version::from(base);
    let found = within(&scope_of(target), || {
        s.session.check_paragraph(&t, paragraph, expected, &version)
    });
    Ok(Checked {
        file_version: base.into(),
        found: found?,
    })
}

/// Whether a selection can be deleted, and the text that would be left.
pub fn check_range(s: &Office, id: &str, range: &Span, base: &str) -> Result<Checked<Joined>> {
    let t = s.files.target(id)?;
    let text = s
        .session
        .check_text_range(&t, range, &Version::from(base))?;
    Ok(Checked {
        file_version: base.into(),
        found: Joined { text },
    })
}

/// Lays the file `id` out in `version`, which typing just gave it, before the page asks. Blocks,
/// also for the pause.
pub fn prepare(s: &Office, id: &str, version: &str) {
    std::thread::sleep(PREPARE_AFTER);
    if let Ok(t) = s.files.target(id) {
        s.session.prepare_document(&t, &Version::from(version));
    }
}

#[tauri::command(async, rename = "word_layout")]
pub async fn word_layout_command(
    app: App<'_>,
    id: String,
    markup: Option<bool>,
    first_pages: Option<u32>,
    lines: Option<bool>,
) -> Result<PageLayout> {
    let (markup, lines) = (markup.unwrap_or_default(), lines.unwrap_or_default());
    blocking(app, move |s| layout(s, &id, markup, first_pages, lines)).await
}

/// `None` when the person cancelled the save dialog.
#[tauri::command(async, rename = "word_export_pdf")]
pub async fn word_export_pdf_command<R: Runtime>(
    app: App<'_>,
    window: WebviewWindow<R>,
    id: String,
    markup: bool,
    language: Option<String>,
) -> Result<Option<Pdf>> {
    blocking(app, move |s| {
        let source = s.files.target(&id)?;
        let to = dialogs::save(&window, &source.path, "pdf", "")?;
        to.map(|to| export(s, &id, markup, language.as_deref(), &to))
            .transpose()
    })
    .await
}

#[tauri::command(async, rename = "word_layout_update")]
pub async fn word_layout_update_command(
    app: App<'_>,
    id: String,
    base: String,
    base_partial: Option<bool>,
    markup: Option<bool>,
    lines: Option<bool>,
) -> Result<PageUpdate> {
    let view = View {
        markup: markup.unwrap_or_default(),
        partial: base_partial.unwrap_or_default(),
        lines: lines.unwrap_or_default(),
    };
    blocking(app, move |s| update(s, &id, &base, view)).await
}

/// The drawing as bytes, not JSON.
#[tauri::command(async, rename = "word_page")]
pub async fn word_page_command(
    app: App<'_>,
    id: String,
    page: u32,
    version: String,
    markup: Option<bool>,
    lines: Option<bool>,
) -> Result<Response> {
    let (markup, lines) = (markup.unwrap_or_default(), lines.unwrap_or_default());
    let bytes = blocking(app, move |s| {
        self::page(s, &id, page, &version, markup, lines)
    });
    bytes.await.map(Response::new)
}

#[tauri::command(async, rename = "word_format")]
pub async fn word_format_command(
    app: App<'_>,
    id: String,
    range: Span,
    target: Option<ParaTarget>,
) -> Result<FormatReadout> {
    blocking(app, move |s| format(s, &id, &range, &target)).await
}

#[tauri::command(async, rename = "word_page_setup")]
pub async fn word_page_setup_command(
    app: App<'_>,
    id: String,
    section: Option<usize>,
    version: String,
) -> Result<PageReadout> {
    blocking(app, move |s| page_setup(s, &id, section, &version)).await
}

#[tauri::command(async, rename = "word_check_paragraph")]
pub async fn word_check_paragraph_command(
    app: App<'_>,
    id: String,
    paragraph: u32,
    expected: String,
    base: String,
    target: Option<ParaTarget>,
) -> Result<Checked<ParagraphCheck>> {
    blocking(app, move |s| {
        check_paragraph(s, &id, paragraph, &expected, &base, &target)
    })
    .await
}

#[tauri::command(async, rename = "word_check_range")]
pub async fn word_check_range_command(
    app: App<'_>,
    id: String,
    range: Span,
    base: String,
) -> Result<Checked<Joined>> {
    blocking(app, move |s| check_range(s, &id, &range, &base)).await
}
