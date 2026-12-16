# Integrating amba-office

This guide shows how to use the crate in your own program. Everything here uses only the
public API, the same API the AMBA desktop app uses.

## Add the crate

```toml
[dependencies]
amba-office = "0.5"
serde_json = "1" # op batches are JSON values
```

## Four examples

Each example is short, needs no input file (except the legacy one) and prints what it did.
Run them from the crate directory:

| Example | What it shows | Run |
|---|---|---|
| [`edit_xlsx.rs`](../examples/edit_xlsx.rs) | Open or create a workbook, set cells and a formula, run the gate, save, read the value back | `cargo run --example edit_xlsx -- [IN.xlsx] [OUT.xlsx]` |
| [`docx_tracked_edit.rs`](../examples/docx_tracked_edit.rs) | Insert a paragraph as a tracked change, check it with the gate, save | `cargo run --example docx_tracked_edit -- [IN.docx] [OUT.docx] [AUTHOR]` |
| [`to_pdf.rs`](../examples/to_pdf.rs) | Render a `.docx` or `.pptx` to PDF with the bundled fonts | `cargo run --example to_pdf -- [IN.docx\|IN.pptx] [OUT.pdf]` |
| [`legacy_roundtrip.rs`](../examples/legacy_roundtrip.rs) | Edit an `.xls` or `.doc` and save it back in the same binary format | `cargo run --example legacy_roundtrip -- IN.xls\|IN.doc [OUT]` |

The test `tests/examples_run.rs` runs all four on every CI run, so they stay correct.

## The model: edit, gate, save

1. **Edit in memory.** Send an op batch (a JSON array) to the engine of the format:
   `edit::edit_xlsx_bytes`, `edit_docx::edit_docx_bytes` or `edit_pptx::edit_pptx_bytes`.
   The engine parses only the parts the ops touch and copies every other zip entry raw. It
   returns the new bytes and a *scope*: what the batch said it would change.
2. **Gate.** Check the output with `gate::verify_xlsx_edit`, `gate_docx::verify_docx_edit`
   or `gate_pptx::verify_pptx_edit`. The gate compares the output with the original plus the
   scope. It fails if the file does not open, is not well formed, or changed anything outside
   the scope. With tracked changes, it also checks that "accept all" gives the untracked edit.
3. **Save.** Write the bytes only when the report says `ok`. Writing atomically, keeping
   revisions and locking files are your program's job.

Legacy binary files follow the same model with one more step. `edit::edit_xls_bytes` and
`edit_docx::edit_doc_with` convert the file to an in-memory xlsx or docx twin, edit and gate
the twin, write only the declared change back into the original binary, and check that
with a second gate (`gate_bin`). Tracked changes cannot be saved into a `.doc` yet; save a
`.docx` copy instead.

Tracked changes in docx are written with the author `gate_docx::REVISION_AUTHOR` (`"AMBA"`)
by default. To write them under your own name, call `edit_docx::edit_docx_bytes_as` or
`edit_full_as` with `tracked_by: Some("Your Name")`. The author must be non-empty after
trimming, at most 255 characters and free of control characters (`gate_docx::check_author`).
The edit's scope records the author, and the gate rejects new revisions by anyone else.

## Errors

- Edit engines return `Result<_, String>` (`opc::EResult`). The message is plain English and
  safe to show or log.
- Gates do not fail with an error. They return a report: `ok`, `problems` (at most 20 lines)
  and what changed.
- Binary saves return `xls::SaveError` or `doc::SaveError` with a stable `code`
  (`gate_rejected`, `gate_bin_rejected`, `doc_revision_unsupported`, ...) and a `reason`.
- Readers and layout return typed errors (`doc::DocError`, `docx_layout::LayoutError`,
  `pptx_layout::pdf::DeckPdfError`, ...) that implement `std::error::Error`.

## Limits

Every path that opens a zip package checks it against `zip_limits::Limits`. The defaults are
for a desktop program: 10,000 entries, 256 MB per entry, 1 GB in all, and at most 200:1
compression for an entry over 1 MB. A package over a limit fails with an error that starts
with `package_too_large`. For untrusted input, lower the limits and open with
`open_with_limits` (`docx::Document`, `xlsx::Workbook`, `pptx::Deck`, `opc::Parts`) or
`ViewWorkbook::from_bytes_with_limits`. Compound files (`.xls`, `.doc`, `.ppt`) have their
own `cfb::Limits`. Malformed files return errors; the readers are fuzzed (`fuzz/`).

## Preview in a file browser

`preview` turns the bytes of an Office file into a thumbnail (straight RGBA) or a PDF, without
paths, threads, network, processes, file writes or environment variables, and without panics:
every failure is a `preview::Error`. Open once, then ask:

```rust,no_run
use amba_office::preview::{Document, Limits};
use std::time::Duration;

fn thumbnail(bytes: &[u8], name: &str) -> Result<(u32, u32, Vec<u8>, bool), String> {
    let limits = Limits::default().with_timeout(Duration::from_secs(2));
    let mut doc = Document::open(bytes, Some(name), &limits).map_err(|e| e.to_string())?;
    let t = doc.thumbnail(256).map_err(|e| e.to_string())?;
    // `t.source` is `Embedded` (the file's own thumbnail) or `Rendered` (drawn here).
    Ok((t.width, t.height, t.rgba, doc.simplified()))
}
```

- `Document::open(bytes, name_hint, &limits)` reads the format from the content (`sniff`);
  the name only decides an encrypted package. It checks the package against the limits and
  lays nothing out. A binary file (`legacy`) is converted to its OOXML twin here.
- `thumbnail(max_px)`: the embedded `docProps/thumbnail.jpeg`/`.png` when its long side is at
  least `min(max_px, 256)` (scaled down, never up) and it is not one flat colour (a
  template's blank placeholder), else page 1, slide 1 or the first printed page of the first
  visible worksheet. Only that page is laid out: a 300-page document costs one page, a very
  long Word body is read only up to its first 2 MB of XML, and a workbook only up to
  `Limits::max_thumb_cells` cells (10,000 by default) of its first sheet.
- `page_count()`: pages (a full layout, capped by `Limits::max_pages`), slides (counted from
  the presentation part, nothing drawn) or sheets.
- `render_page(index, max_px)`: page, slide or printed sheet page `index` (0-based), always
  drawn (`ThumbSource::Rendered`, never the embedded thumbnail). A Word document is laid out
  only up to that page. `OutOfRange` past the last page; for a workbook `index` counts the
  printed pages of its first visible sheet (as `to_pdf` does), read in full:
  `Limits::max_thumb_cells` applies to `thumbnail` only.
- `info()`: title, subject, author, last modified by, created and modified (as stored),
  application, the first page's size in points and, when known without layout, a page
  count: slides counted, else app.xml's stored `Pages` (`pages_stored` true; it may be stale,
  `page_count()` is exact). Reads only `docProps/core.xml`, `docProps/app.xml` and the main
  part (a workbook's first visible sheet streamed to its `pageSetup`); lays nothing out.
- `to_pdf(Some(0..10))` (feature `pdf`): those pages with a text layer (ToUnicode), so text
  can be selected and searched in a PDF viewer.
- `simplified()`: something was drawn as a stand-in or left out (charts or SmartArt as boxes,
  video, embedded objects, tracked changes shown as final, what a binary conversion
  dropped, no font).
- Errors: `Encrypted` (no password is ever tried), `Unsupported(format)`, `Corrupt(why)`,
  `TooLarge(which_limit)`, `Timeout`, `OutOfRange`, `Cancelled`.

### A preview pane

A pane shows the file's facts at once (no layout) and then the page the user pages to:

```rust,no_run
use amba_office::preview::{Document, Error, Info, Limits, Thumbnail};
use std::time::Duration;

struct Pane {
    doc: Document,
}

impl Pane {
    fn open(bytes: &[u8], name: &str) -> Result<(Pane, Info), Error> {
        let mut doc = Document::open(bytes, Some(name), &Limits::page())?;
        // Title, author, dates, page size, and the slide count or the stored page count.
        let info = doc.info()?;
        Ok((Pane { doc }, info))
    }

    /// Page `index` (0-based) for a pane `px` pixels tall; `None` past the last page.
    fn page(&mut self, index: usize, px: u32) -> Result<Option<Thumbnail>, Error> {
        self.doc
            .set_deadline(std::time::Instant::now().checked_add(Duration::from_secs(5)));
        match self.doc.render_page(index, px) {
            Ok(t) => Ok(Some(t)),
            Err(Error::OutOfRange) => Ok(None),
            Err(e) => Err(e),
        }
    }
}
```

Layouts are kept between calls, so paging forward through a Word document lays out each page
once. `Info::page_size_pt` sizes the pane before the first page is drawn.

### Limits and deadline

`Limits::default()` suits thumbnails: 128 MB input; zip packages of at most 10,000 entries,
64 MB per part (256 MB per streamed worksheet), 512 MB in all and a 200:1 ratio; XML nested
at most 256 deep; 1,000 pages; 16 megapixels per image. `Limits::page()` is larger, for a
preview pane. The deadline (`with_timeout`, `with_deadline`) is checked between zip parts, XML
elements, Word paragraphs, slides, worksheet rows and the records of a binary file; once it
passes the call returns `Timeout`, never a partial image. Output pixels are checked before
the buffer is allocated. `Document::set_deadline` gives each later call its own deadline.

### Cancel

A tile that scrolls out of view drops its work: give the call a `Cancel` token and cancel it
from any thread. The call stops at its next check (the same points as the deadline) and
returns `Error::Cancelled`. The document stays usable; the next call takes a fresh token.

```rust,no_run
use amba_office::preview::{Cancel, Document, Error, Limits};

struct Tile {
    cancel: Cancel,
}

impl Tile {
    /// On the worker thread.
    fn render(&self, bytes: &[u8]) -> Result<Option<Vec<u8>>, Error> {
        let limits = Limits::default().with_cancel(&self.cancel);
        let mut doc = Document::open(bytes, None, &limits)?;
        match doc.thumbnail(256) {
            Ok(t) => Ok(Some(t.rgba)),
            Err(Error::Cancelled) => Ok(None), // scrolled away: nothing to show
            Err(e) => Err(e),
        }
    }

    /// On the UI thread, when the tile leaves the viewport.
    fn scrolled_away(&self) {
        self.cancel.cancel();
    }
}
```

Reusing an open `Document` for the next request: `doc.set_cancel(Some(&Cancel::new()))`.

### In a Tauri command

The work is synchronous and CPU-bound. Run it on the blocking pool, never on the async
runtime:

```rust,ignore
#[tauri::command(async)]
async fn office_thumbnail(bytes: Vec<u8>, name: String) -> Result<Vec<u8>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let limits = Limits::default().with_timeout(std::time::Duration::from_secs(2));
        let mut doc = Document::open_with_fonts(&bytes, Some(&name), &limits, fonts())
            .map_err(|e| e.to_string())?;
        let t = doc.thumbnail(256).map_err(|e| e.to_string())?;
        // Encode t.rgba as you like (JPEG with `image`), or use t.to_png().
        t.to_png().map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}
```

### Fonts

Text needs faces. Pick one:

- **`fallback-fonts`** (default): Noto Sans and Fira Mono are compiled in (+1.0 MB compressed).
  `Document::open` uses them, plus the metric twins with `bundled-fonts`.
- **System fonts**: build one library at start-up and share it; every document then takes an
  `Arc` clone (`FontLibrary` is `Send + Sync`):

  ```rust,ignore
  use amba_office::preview::{Document, FontLibrary};
  use std::sync::{Arc, OnceLock};

  fn fonts() -> Arc<FontLibrary> {
      static FONTS: OnceLock<Arc<FontLibrary>> = OnceLock::new();
      FONTS
          .get_or_init(|| {
              let mut lib = FontLibrary::bundled(); // empty without the font features
              lib.load_system_fonts();
              Arc::new(lib)
          })
          .clone()
  }
  ```

  `load_system_fonts` lists the faces of the OS font directories once (about 0.16 s cold on a
  Mac, see `BENCH.md`); a face's file is read the first time text is laid out in it. What it
  reads (fontdb 0.16):
  - Windows: `%SYSTEMROOT%\Fonts` (else `C:\Windows\Fonts`) and, from `%USERPROFILE%`,
    `AppData\Local\Microsoft\Windows\Fonts` and `AppData\Roaming\Microsoft\Windows\Fonts`.
    Environment variables: `SYSTEMROOT`, `USERPROFILE`.
  - macOS: `/Library/Fonts`, `/System/Library/Fonts`, `/System/Library/AssetsV2/com_apple_MobileAsset_Font*`,
    `/Network/Library/Fonts`, `$HOME/Library/Fonts`. Environment variable: `HOME`.
  - Linux (fontconfig on, the default of cosmic-text): the `<dir>` entries of
    `$FONTCONFIG_FILE`, else `$XDG_CONFIG_HOME/fontconfig/fonts.conf` (default
    `$HOME/.config/...`), `/etc/fonts/local.conf` and `/etc/fonts/fonts.conf`. Environment
    variables: `HOME`, `FONTCONFIG_FILE`, `XDG_CONFIG_HOME`.
  The crate itself never calls it.
- **Your own bytes**: `FontLibrary::add_font_data(bytes)` for each face you ship or read
  yourself, then `Document::open_with_fonts`.

With no face at all, pages still render (blank, `simplified()` is true); nothing panics.

Hosts without bundled faces (`default-features = false`, system fonts only): the default
fallback (Noto Sans) and the metric twins (Carlito, Caladea, Liberation) are usually not
installed, so a family that is not loaded resolves, in order, to the Office family its twin
stands for (Carlito → Calibri, Caladea → Cambria, Liberation Sans → Arial, …), then to a
common system family of its class (sans: Arial, Helvetica Neue, Helvetica, Segoe UI,
Liberation Sans, DejaVu Sans, Noto Sans; serif: Times New Roman, Times, Liberation Serif,
DejaVu Serif; mono: Courier New, Courier, Menlo, Consolas, Liberation Mono, DejaVu Sans
Mono), then to the first loaded face that draws Latin letters and is not a symbol, emoji or
last-resort face. With bundled faces nothing changes: the bundled fallback is found first.

Memory mapping: `memmap2` is in the dependency tree through fontdb (cosmic-text). It is used
only while `load_system_fonts` scans font files. The bytes path (`Document::open`,
`thumbnail`, `to_pdf` on `&[u8]`) never maps or opens a file; a system face found by the scan
is read with `std::fs::read` when first used.

### Size

Measured on aarch64-apple-darwin, release with `lto = true`, `codegen-units = 1`, `strip`,
`panic = "abort"`, added to a small host (image, quick-xml, zip 4.6), compressed with `xz -9`
as a proxy for an NSIS/LZMA installer:

| Build | Added to the host (xz) |
|---|---:|
| `default-features = false, features = ["pdf"]`, OOXML only, system fonts (measured 2026-12-15: host 0.37 MB, host + preview 1.90 MB) | **+1.53 MB** |
| Everything except `bundled-fonts` (`fallback-fonts`, `pdf`, `legacy`; spike) | +2.77 MB |
| of which `fallback-fonts` (Noto Sans, Fira Mono) | ≈ 1.01 MB |
| of which `pdf` (lopdf, allsorts, the PDF writer) | ≈ 0.36 MB |
| of which `legacy` (`.doc`, `.ppt`, `.xls`, `.xlsb`) | ≈ 0.30 MB |
| `bundled-fonts` on top | +2.33 MB |

The crate uses zip 9; a host on zip 4.6 links both (about 0.05–0.08 MB). Gating the edit and
gate side saves nothing: link-time optimisation already drops what a preview does not call.

## Features

| Feature | Default | What it adds |
|---|---|---|
| `bundled-fonts` | yes | Metric twins of Calibri, Cambria, Arial, Times New Roman and Courier New (about 7 MB). `text::FontLibrary::bundled()` lays out text in those families with Office's widths. |
| `fallback-fonts` | yes | Noto Sans and Fira Mono (about 2.2 MB): the faces every missing family falls back to. Without it the library starts empty and the host adds faces (see [Fonts](#fonts)). |
| `pdf` | yes | PDF output (`display::pdf`, `PagedDocument::to_pdf`, `pptx_layout::pdf`, sheet PDFs, `preview::Document::to_pdf`) and its dependencies lopdf and allsorts. |
| `legacy` | yes | The binary formats `.doc`, `.ppt`, `.xls` and `.xlsb`: `doc`, `ppt`, `xls`, `xlsb`, `offcrypto`, `odraw`, the binary gates and the edit entry points for them. |
| `test-support` | no | Test helpers for the AMBA app. Do not use it. |

`default-features = false` with `bundled-fonts` off but `fallback-fonts` on behaves as
before: those families fall back to Noto Sans, so pages and PDFs still render, with different
line breaks. Turning `pdf` or `legacy` off removes those modules and their dependencies;
everything else (editing, gates, the xlsx view, page layout, PNG rendering) is unchanged. The
build is pure Rust in every combination: the crate pulls in no C library (no C zlib).

## Stability

The [feature matrix](FEATURES.md#stability) labels each area:

- **stable**: xlsx read, streaming view, number formats, styles and tiles; gated in-place
  edits of xlsx, docx and pptx.
- **preview**: legacy `.xls` and `.doc` (read, edit, save), PDF output.
- **experimental**: legacy `.ppt`, `.xlsb`, `.ods`, recalculation, docx and pptx page layout.

Before 1.0 a minor release may break the API ([POLICY.md](POLICY.md)). Items marked
`#[doc(hidden)]` are internal and can change at any time.
