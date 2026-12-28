//! The studio's side of the tests in the running app: fixtures, answers for the dialogs, another
//! program's changes, and faults. Debug builds only. Every command refuses outside a QA run,
//! whose files are all in a scratch folder.

use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{mpsc, Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use amba_office::numfmt::Locale;
use amba_office::verifier::{checks, model_doc, model_xlsx, package};
use amba_office::xlsx::format::{cell_format, CellFormat};
use amba_office::xlsx::style_table::Border;
use amba_office::xlsx::view::ViewWorkbook;
use amba_office_qa::perf::{core_memory, MemReport};
use amba_office_qa::readers::{self, CellReaders};
use amba_office_qa::{config, enabled, inside, refuse, RELAUNCH_EXIT};
use amba_office_session::{
    legacy_sheet, lock, Actor, Amendment, BusyGuard, BusyPhase, Hash, Holder, NewRevision,
    RevisionId, RevisionInfo, RevisionStore, StoreError,
};
use amba_office_tauri::qa::{self as plugin, Hooks};
use amba_office_tauri::OfficeExt;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::ipc::Response;
use tauri::{AppHandle, Manager, WebviewWindow};

type Answer<T> = Result<T, String>;

/// The page comes from the server of the run, never from the port the studio is started on.
pub fn own_page_server(mut context: tauri::Context) -> tauri::Context {
    amba_office_qa::override_dev_url(&mut context, &[1420, 1421, 1450]);
    context
}

/// The app of a run stays in the background.
pub fn before_run(mut app: tauri::App) -> tauri::App {
    amba_office_qa::window::before_run(&mut app);
    app
}

/// What the next calls of the app do differently.
#[derive(Default)]
struct Faults {
    /// Answers for the dialogs, in order. `None` cancels.
    dialogs: VecDeque<Option<Vec<PathBuf>>>,
    /// The links that were opened: none of them reaches a browser.
    opened: Vec<String>,
    /// Files somebody else is working on.
    held: HashSet<PathBuf>,
    /// The next write ends the app between the undo copy and the new file.
    crash: bool,
    /// Closing the window ends the app with the code that asks for a relaunch.
    relaunch: bool,
}

static FAULTS: LazyLock<Mutex<Faults>> = LazyLock::new(Mutex::default);

fn faults() -> MutexGuard<'static, Faults> {
    FAULTS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A path of the work folder.
fn at(path: &str) -> Answer<PathBuf> {
    inside(&config()?.work_dir, path)
}

fn text(e: impl std::fmt::Display) -> String {
    format!("qa: {e}")
}

// ─── What the app and the plugin ask ───

/// The plugin asks here in a QA run, and outside of it goes on as it does without this.
pub(crate) fn hook() {
    plugin::set(Hooks {
        dialog,
        opened,
        ports: with_faults,
        tile: amba_office_qa::perf::record_tile,
    });
}

pub(crate) fn log_level(usual: tracing::Level) -> tracing::Level {
    if enabled() {
        tracing::Level::INFO
    } else {
        usual
    }
}

/// The page of a QA run comes from its own server.
pub(crate) fn own_page(url: &tauri::Url) -> bool {
    enabled() && url.scheme() == "http" && url.host_str() == Some("127.0.0.1")
}

/// The window of a QA run: never shown, and its page keeps nothing for the person's own studio.
pub(crate) fn hidden<'a>(
    app: &AppHandle,
    window: tauri::WebviewWindowBuilder<'a, tauri::Wry, AppHandle>,
) -> tauri::WebviewWindowBuilder<'a, tauri::Wry, AppHandle> {
    let window = amba_office_qa::window::builder(app, window);
    if !enabled() {
        return window;
    }
    let window = window.incognito(true);
    match std::env::var("STUDIO_QA_WINDOW") {
        Ok(size) => {
            let (w, h) = window_size(&size).expect("STUDIO_QA_WINDOW is not a size as 754x733");
            window.inner_size(w, h)
        }
        Err(_) => window,
    }
}

/// `754x733`, in points.
fn window_size(text: &str) -> Option<(f64, f64)> {
    let (w, h) = text.split_once('x')?;
    let points = |n: &str| n.parse::<u16>().ok().filter(|n| *n >= 100).map(f64::from);
    Some((points(w)?, points(h)?))
}

/// The answer of a dialog in a QA run, which never shows one. `None` outside of it.
fn dialog() -> Option<Answer<Vec<PathBuf>>> {
    if !enabled() {
        return None;
    }
    let next = faults().dialogs.pop_front();
    let answer = next.map_or_else(|| refuse("no answer for this dialog"), Ok);
    Some(answer.map(Option::unwrap_or_default))
}

/// Whether a link was kept for the scenario instead of opened: always so in a QA run.
fn opened(url: &tauri::Url) -> bool {
    if enabled() {
        faults().opened.push(url.to_string());
    }
    enabled()
}

/// The window is closed and every write has ended.
pub(crate) fn closed() {
    if faults().relaunch {
        std::process::exit(RELAUNCH_EXIT);
    }
}

/// The store and the guard of the session, with the faults of a QA run.
fn with_faults(
    store: Arc<dyn RevisionStore>,
    guard: Arc<dyn BusyGuard>,
) -> (Arc<dyn RevisionStore>, Arc<dyn BusyGuard>) {
    if !enabled() {
        return (store, guard);
    }
    (Arc::new(CrashingStore(store)), Arc::new(HeldFiles(guard)))
}

struct HeldFiles(Arc<dyn BusyGuard>);

impl BusyGuard for HeldFiles {
    fn check(&self, file: &Path, actor: &Actor, phase: BusyPhase) -> Result<(), Holder> {
        if faults().held.contains(file) {
            return Err(Holder::named("QA"));
        }
        self.0.check(file, actor, phase)
    }
}

struct CrashingStore(Arc<dyn RevisionStore>);

impl RevisionStore for CrashingStore {
    fn record(&self, r: NewRevision<'_>) -> Result<Option<RevisionId>, StoreError> {
        let id = self.0.record(r)?;
        if faults().crash {
            // As a crash: nothing after this line runs, no temporary file is removed.
            std::process::exit(RELAUNCH_EXIT);
        }
        Ok(id)
    }

    fn abandon(&self, key: &str, id: &RevisionId) -> Result<(), StoreError> {
        self.0.abandon(key, id)
    }

    fn info(&self, key: &str, id: &RevisionId) -> Result<RevisionInfo, StoreError> {
        self.0.info(key, id)
    }

    fn snapshot(&self, key: &str, id: &RevisionId) -> Result<Vec<u8>, StoreError> {
        self.0.snapshot(key, id)
    }

    fn bytes_with_hash(&self, key: &str, hash: &Hash) -> Result<Option<Vec<u8>>, StoreError> {
        self.0.bytes_with_hash(key, hash)
    }

    fn can_amend(&self) -> bool {
        self.0.can_amend()
    }

    fn amend(&self, amendment: Amendment<'_>) -> Result<(), StoreError> {
        self.0.amend(amendment)
    }
}

// ─── What a scenario asks ───

/// Writes the synthetic fixture `kind` to `path`.
#[tauri::command(async)]
pub(crate) fn qa_fixture(kind: String, path: String) -> Answer<String> {
    let work_dir = config()?.work_dir;
    let path = inside(&work_dir, &path)?;
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(text)?;
    }
    match amba_office_qa::fixtures::write(&kind, &path) {
        Some(written) => written?,
        None => return refuse(&format!("no fixture {kind}")),
    }
    amba_office_qa::fixtures::write_reference(&kind, Path::new(&work_dir))?;
    Ok(path.to_string_lossy().into_owned())
}

/// Writes the report and ends the app.
#[tauri::command(async)]
pub(crate) fn qa_finish(app: AppHandle, report: Value, code: i32) -> Answer<()> {
    config()?;
    faults().held.clear();
    amba_office_qa::finish(&app, &report, code)
}

/// The memory of this process. The web view's processes are not counted.
#[tauri::command(async)]
pub(crate) fn qa_memory(app: AppHandle) -> Answer<MemReport> {
    config()?;
    Ok(MemReport {
        windows: Some(app.webview_windows().len()),
        ..core_memory()
    })
}

/// The PDF of every sheet of an open file, by its own page setup, without a dialog and a file.
#[tauri::command(async)]
pub(crate) fn qa_pdf_bytes(app: AppHandle, id: String, locale: Locale) -> Answer<Response> {
    config()?;
    let pdf = plugin::pdf_bytes(&app.office(), &id, locale);
    pdf.map(Response::new).map_err(|e| text(e.message))
}

/// Queues the answer of the next dialog: the chosen paths, or `null` for Cancel.
#[tauri::command]
pub(crate) fn qa_dialog_answer(paths: Option<Vec<String>>) -> Answer<()> {
    config()?;
    let paths = paths.map(|p| p.iter().map(|p| at(p)).collect::<Answer<Vec<_>>>());
    faults().dialogs.push_back(paths.transpose()?);
    Ok(())
}

/// The links opened since the last call.
#[tauri::command]
pub(crate) fn qa_opened_links() -> Answer<Vec<String>> {
    config()?;
    Ok(std::mem::take(&mut faults().opened))
}

/// The id of a file, which then counts as open for the Rust side only.
#[tauri::command(async)]
pub(crate) fn qa_target(app: AppHandle, path: String) -> Answer<String> {
    let mut opened = app.office().open(&[at(&path)?]);
    match opened.failed.pop() {
        Some(f) => Err(text(f.error.message)),
        None => Ok(opened.files.remove(0).id),
    }
}

/// Another program copies over, moves or removes a file. It is really another one: the change
/// does not come from this process.
#[tauri::command(async)]
pub(crate) fn qa_outside(what: String, from: String, to: Option<String>) -> Answer<()> {
    let from = at(&from)?;
    let to = to.as_deref().map(at).transpose()?;
    let (unix, windows) = match (what.as_str(), &to) {
        ("copy", Some(_)) => ("/bin/cp", "copy /y"),
        ("move", Some(_)) => ("/bin/mv", "move /y"),
        ("remove", None) => ("/bin/rm", "del"),
        _ => return refuse("copy and move take two paths, remove one"),
    };
    let mut program = if cfg!(windows) {
        let mut cmd = Command::new("cmd");
        cmd.arg("/c").args(windows.split(' '));
        cmd
    } else {
        Command::new(unix)
    };
    let done = program.arg(from).args(to).status().map_err(text)?;
    if done.success() {
        Ok(())
    } else {
        refuse(&format!("{what} failed: {done}"))
    }
}

/// Writes the document at `from`, changed by the engine's `ops`, to `to`. The open file is left alone:
/// [`qa_outside`] puts the new one in its place, as another program does.
#[tauri::command(async)]
pub(crate) fn qa_word_ops(from: String, to: String, ops: Value) -> Answer<()> {
    let (from, to) = (at(&from)?, at(&to)?);
    let ops = amba_office::docx::ops::parse_ops(&ops).map_err(text)?;
    let before = std::fs::read(from).map_err(text)?;
    let edited =
        amba_office::edit_docx::edit_docx_bytes(&before, &ops, false, None, false).map_err(text)?;
    std::fs::write(to, edited.bytes).map_err(text)
}

/// Takes the right to write into a folder away, or gives it back. Its files stay writable.
#[tauri::command(async)]
pub(crate) fn qa_lock_folder(path: String, locked: bool) -> Answer<()> {
    let path = at(&path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if locked { 0o555 } else { 0o755 };
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).map_err(text)
    }
    #[cfg(not(unix))]
    {
        let _ = (path, locked);
        refuse("folders are locked on macOS only")
    }
}

/// The names in a folder of the work folder, hidden ones too.
#[tauri::command(async)]
pub(crate) fn qa_list(path: String) -> Answer<Vec<String>> {
    names(&at(&path)?)
}

fn names(folder: &Path) -> Answer<Vec<String>> {
    let entries = std::fs::read_dir(folder).map_err(text)?.flatten();
    let mut names: Vec<_> = entries
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    Ok(names)
}

/// The names of the undo copies of the file at `path`. The file need not be there.
#[tauri::command(async)]
pub(crate) fn qa_revisions(app: AppHandle, path: String) -> Answer<Vec<String>> {
    let key = plugin::store_key(&at(&path)?);
    let store = app.path().app_data_dir().map_err(text)?.join("revisions");
    let folder = store.join(key);
    if folder.is_dir() {
        names(&folder)
    } else {
        Ok(Vec::new())
    }
}

/// Somebody else begins, or stops, to work on a file.
#[tauri::command]
pub(crate) fn qa_hold(path: String, busy: bool) -> Answer<()> {
    let path = at(&path)?;
    if busy {
        faults().held.insert(path);
    } else {
        faults().held.remove(&path);
    }
    Ok(())
}

/// Longest time a file is locked, and the longest wait for a write that still has it.
const LOCK_AT_MOST: Duration = Duration::from_secs(40);
const LOCK_WAIT: Duration = Duration::from_secs(2);

/// Takes the lock that every write of the session waits for, and lets it go after `ms`. Resolves once
/// it is held. Unlike with [`qa_hold`] a write waits for a moment before it is answered `busy`.
#[tauri::command(async)]
pub(crate) fn qa_lock_file(path: String, ms: u64) -> Answer<()> {
    let (path, time) = (at(&path)?, Duration::from_millis(ms));
    if time.is_zero() || time > LOCK_AT_MOST {
        return refuse(&format!("a file is not locked for {ms} ms"));
    }
    let (tell, held) = mpsc::channel();
    // The lock stays on the thread that took it.
    std::thread::spawn(move || {
        let got = lock::lock_within(&path, LOCK_WAIT);
        let _ = tell.send(got.as_ref().map(|_| ()).map_err(text));
        if got.is_ok() {
            std::thread::sleep(time);
        }
    });
    held.recv().map_err(text)?
}

/// Whether a write, or [`qa_lock_file`], has the file right now.
#[tauri::command(async)]
pub(crate) fn qa_file_locked(path: String) -> Answer<bool> {
    Ok(lock::is_locked(&at(&path)?))
}

/// The next write ends the app after the undo copy is kept and before the file is replaced.
#[tauri::command]
pub(crate) fn qa_crash_next_write() -> Answer<()> {
    config()?;
    faults().crash = true;
    Ok(())
}

/// Closes the window as its button does. With `relaunch` the app then ends with the code that
/// asks the runner to start it again.
#[tauri::command(async)]
pub(crate) fn qa_close_window(window: WebviewWindow, relaunch: bool) -> Answer<()> {
    config()?;
    faults().relaunch = relaunch;
    window.close().map_err(text)
}

/// A part of a file on the disk as text, or `null` when it has none. A binary file is read through the
/// package the app shows it as.
#[tauri::command(async)]
pub(crate) fn qa_zip_part(path: String, part: String) -> Answer<Option<String>> {
    let path = at(&path)?;
    let bytes = std::fs::read(&path).map_err(text)?;
    let ext = path.extension().unwrap_or_default().to_string_lossy();
    amba_office_qa::package::part_text(&ext, bytes, &part, |ext, bytes| match ext {
        "doc" => amba_office::doc::convert(bytes)
            .map(|c| c.docx)
            .map_err(text),
        "ppt" => amba_office::ppt::to_pptx(bytes).map_err(text),
        _ => legacy_sheet::to_xlsx(ext, bytes).map_err(text),
    })
}

/// A program that makes an `.xlsx` or `.ods` of another file, `program from to`, when the person who
/// starts the run names one in `STUDIO_QA_CONVERTER`.
fn converter() -> Answer<String> {
    let given = std::env::var("STUDIO_QA_CONVERTER").unwrap_or_default();
    if given.is_empty() {
        return refuse("no converter in STUDIO_QA_CONVERTER");
    }
    Ok(given)
}

/// Whether [`converter`] has one: without it the page skips the steps that need a second reader.
#[tauri::command]
pub(crate) fn qa_has_converter() -> Answer<bool> {
    config()?;
    Ok(converter().is_ok())
}

/// The cells of an `.xlsb` on the disk as readers other than the studio's see them.
#[tauri::command(async)]
pub(crate) fn qa_xlsb_readers(path: String, cells: Vec<String>) -> Answer<CellReaders> {
    let given = converter();
    let program = given.as_deref().map_err(Clone::clone);
    readers::read_xlsb(&at(&path)?, &cells, program)
}

/// The same for an `.xlsx`.
#[tauri::command(async)]
pub(crate) fn qa_xlsx_readers(path: String, cells: Vec<String>) -> Answer<CellReaders> {
    let given = converter();
    let program = given.as_deref().map_err(Clone::clone);
    readers::read_xlsx(&at(&path)?, &cells, program)
}

/// The format of a cell of a file on the disk.
#[tauri::command(async)]
pub(crate) fn qa_cell_format(
    path: String,
    sheet: String,
    row: u32,
    col: u32,
    locale: Locale,
) -> Answer<CellFormat> {
    let path = at(&path)?;
    let mut bytes = std::fs::read(&path).map_err(text)?;
    let ext = path.extension().unwrap_or_default().to_string_lossy();
    if matches!(&*ext, "xls" | "xlsb") {
        bytes = legacy_sheet::to_xlsx(&ext, &bytes).map_err(text)?;
    }
    let book = ViewWorkbook::from_bytes(bytes).map_err(text)?;
    cell_format(&book, &sheet, row, col, locale).map_err(text)
}

/// A cell to read back, 0-based.
#[derive(Debug, Deserialize)]
pub(crate) struct CellProbe {
    sheet: String,
    row: u32,
    col: u32,
}

/// The format and the lines of a cell, or why they cannot be read.
#[derive(Serialize)]
pub(crate) struct ProbedCell {
    sheet: String,
    row: u32,
    col: u32,
    format: Option<CellFormat>,
    border: Option<Border>,
    error: Option<String>,
}

/// What the office verifier says about a package, and the cells that were asked for.
#[derive(Default, Serialize)]
pub(crate) struct OfficeCheck {
    /// Empty when the file is sound.
    problems: Vec<String>,
    notes: Vec<String>,
    cells: Vec<ProbedCell>,
}

/// The cells of a book, read as the grid paints them.
fn probed(book: &ViewWorkbook, cells: Vec<CellProbe>) -> Answer<Vec<ProbedCell>> {
    let looks = book.style_table(Locale::EnUs).map_err(text)?;
    let read = |CellProbe { sheet, row, col }: CellProbe| {
        let found = cell_format(book, &sheet, row, col, Locale::EnUs).and_then(|format| {
            let style = book.sheet(&sheet)?.cell(row, col).map_or(0, |c| c.style);
            Ok((format, looks.style(style).border))
        });
        let (format, border, error) = match found {
            Ok((format, border)) => (Some(format), Some(border), None),
            Err(e) => (None, None, Some(e.to_string())),
        };
        ProbedCell {
            sheet,
            row,
            col,
            format,
            border,
            error,
        }
    };
    Ok(cells.into_iter().map(read).collect())
}

/// Checks the parts of an Office file on the disk and reads it anew; of a workbook also `cells`.
#[tauri::command(async)]
pub(crate) fn qa_office_check(path: String, cells: Vec<CellProbe>) -> Answer<OfficeCheck> {
    let path = at(&path)?;
    let bytes = std::fs::read(&path).map_err(text)?;
    let format = path.extension().unwrap_or_default().to_string_lossy();
    checked(&format.to_ascii_lowercase(), bytes, cells)
}

fn checked(format: &str, bytes: Vec<u8>, cells: Vec<CellProbe>) -> Answer<OfficeCheck> {
    let mut out = OfficeCheck::default();
    match package::read_all(&bytes) {
        Ok(parts) => {
            out.problems = checks::package_issues(&parts);
            let model = match format {
                "docx" => model_doc::load_docx(&parts).map(drop),
                "pptx" => model_doc::load_pptx(&parts).map(drop),
                _ => model_xlsx::load(&parts).map(drop),
            };
            if let Err(e) = model {
                out.problems.push(format!("{format} model: {e}"));
            }
        }
        Err(e) => out.problems.push(format!("not a package: {e}")),
    }
    if matches!(format, "docx" | "pptx") {
        return Ok(out);
    }
    match ViewWorkbook::from_bytes(bytes) {
        Ok(book) => {
            out.notes.push(format!("{} sheets", book.sheets().len()));
            if !cells.is_empty() {
                out.cells = probed(&book, cells)?;
            }
        }
        Err(e) => out.problems.push(format!("does not open: {e}")),
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_office_file_is_checked_as_what_its_name_says() {
        let dir = std::env::temp_dir().join(format!("studio-qa-check-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bytes = |kind: &str| {
            let path = dir.join(kind);
            amba_office_qa::fixtures::write(kind, &path)
                .unwrap()
                .unwrap();
            std::fs::read(path).unwrap()
        };
        let kinds = [
            ("docx", "edit-docx"),
            ("pptx", "deck-pptx"),
            ("xlsx", "grid-xlsx"),
        ];
        let files = kinds.map(|(format, kind)| (format, bytes(kind)));
        let _ = std::fs::remove_dir_all(&dir);
        for (format, _) in &files {
            for (kind, file) in &files {
                let problems = checked(format, file.clone(), vec![]).unwrap().problems;
                assert_eq!(
                    problems.is_empty(),
                    format == kind,
                    "{kind} as {format}: {problems:?}"
                );
            }
            assert!(!checked(format, b"text".to_vec(), vec![])
                .unwrap()
                .problems
                .is_empty());
        }
    }
}
